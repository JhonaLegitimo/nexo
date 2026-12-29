//! Núcleo de Nexo: tableros de ideas con tarjetas y flechas.
//!
//! Cada tablero es un archivo JSON Canvas (`.canvas`) en una carpeta normal,
//! así que también se puede abrir con Obsidian. Este crate guarda, deshace,
//! busca, ordena y convierte listas en tarjetas; la interfaz (Swift/AppKit)
//! lo usa a través de UniFFI.

mod board;
mod canvas;
mod geometry;
mod layout;
mod paste;
mod search;
mod store;
mod sync;
pub use sync::{LinkRequest, SyncStatus};

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

pub use board::{estimate_height, Arrow, BoardDelta, Card, HeightFit, Op};
pub use canvas::{EndKind, Side};
pub use search::SearchHit;

use board::Board;
use store::{FileStamp, Store, WriteOutcome};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum NexoError {
    #[error("Error de archivo: {msg}")]
    Io { msg: String },
    #[error("No se pudo leer «{board}»: {msg}")]
    Parse { board: String, msg: String },
    #[error("No existe: {what}")]
    NotFound { what: String },
}

impl From<std::io::Error> for NexoError {
    fn from(e: std::io::Error) -> Self {
        NexoError::Io { msg: e.to_string() }
    }
}

#[derive(Debug, Clone, PartialEq, uniffi::Record, serde::Serialize)]
pub struct BoardInfo {
    pub id: String,
    pub title: String,
    pub modified_ms: i64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record, serde::Serialize)]
pub struct BoardSnapshot {
    pub info: BoardInfo,
    pub cards: Vec<Card>,
    pub arrows: Vec<Arrow>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record, serde::Serialize)]
pub struct SaveReport {
    pub board: String,
    pub saved: bool,
    /// Si el archivo cambió fuera de Nexo, tu versión quedó en este tablero.
    pub conflict_copy: Option<String>,
    pub error: Option<String>,
}

struct Loaded {
    board: Board,
    stamp: Option<FileStamp>,
    // A client can still be displaying this revision between a remote write
    // and its next UI refresh. A late edit must get its own file.
    superseded: bool,
}

struct Inner {
    store: Store,
    loaded: HashMap<String, Loaded>,
    search: search::SearchCache,
}

// Límite blando compartido. Se conserva al menos el último paso incluso
// si una sola operación (por ejemplo, pegar una lista enorme) lo supera.
const HISTORY_BUDGET: usize = 32 * 1024 * 1024;

impl Inner {
    fn trim_history(&mut self, budget: usize) {
        let mut bytes: usize = self.loaded.values().map(|l| l.board.history_bytes()).sum();
        while bytes > budget {
            let Some(oldest) = self.loaded.values_mut().filter(|l| l.board.oldest_step().is_some())
                .min_by_key(|l| l.board.oldest_step()) else { break };
            if bytes == oldest.board.history_bytes() && oldest.board.history_len() == 1 {
                break;
            }
            bytes -= oldest.board.discard_oldest();
        }
    }

    fn ensure_loaded(&mut self, id: &str) -> Result<&mut Loaded, NexoError> {
        if !self.loaded.contains_key(id) {
            let (doc, stamp) = self.store.read(id)?;
            self.search.forget(id);
            self.loaded
                .insert(id.to_string(), Loaded { board: Board::new(doc), stamp: Some(stamp), superseded: false });
        }
        Ok(self.loaded.get_mut(id).expect("recién cargado"))
    }

    fn snapshot(&self, id: &str) -> Result<BoardSnapshot, NexoError> {
        let loaded = self
            .loaded
            .get(id)
            .ok_or_else(|| NexoError::NotFound { what: id.to_string() })?;
        Ok(BoardSnapshot {
            info: self.store.info(id)?,
            cards: loaded.board.cards(),
            arrows: loaded.board.arrows(),
        })
    }

    fn flush_one(&mut self, id: &str) -> Option<SaveReport> {
        let loaded = self.loaded.get_mut(id)?;
        if !loaded.board.dirty {
            return None;
        }
        let report = |saved: bool, conflict_copy: Option<String>, error: Option<String>| SaveReport {
            board: id.to_string(),
            saved,
            conflict_copy,
            error,
        };
        let result = if loaded.superseded {
            self.store.write_conflict(id, &loaded.board.doc)
        } else {
            self.store.write(id, &loaded.board.doc, loaded.stamp.as_ref())
        };
        match result {
            Ok(WriteOutcome::Saved(stamp)) => {
                loaded.stamp = Some(stamp);
                loaded.board.dirty = false;
                Some(report(true, None, None))
            }
            Ok(WriteOutcome::Conflict { copy_id }) => {
                // Se queda la versión de disco; la nuestra está en la copia.
                self.loaded.remove(id);
                self.search.forget(id);
                Some(report(true, Some(copy_id), None))
            }
            Err(e) => Some(report(false, None, Some(e.to_string()))),
        }
    }
}

/// Punto de entrada para la interfaz. Seguro entre hilos.
#[derive(uniffi::Object)]
pub struct NexoCore {
    cloud: sync::Cloud,
    inner: Mutex<Inner>,
    writer: Mutex<()>,
    search_epoch: AtomicU64,
}

impl NexoCore {
    // Los cambios de nombre, la papelera y el cierre esperan al escritor,
    // pero las ediciones normales solo toman el bloqueo corto del documento.
    fn writer(&self) -> MutexGuard<'_, ()> {
        self.writer.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save_snapshots(&self, write: impl Fn(&Store, &str, &canvas::CanvasDoc, Option<&FileStamp>)
        -> Result<Option<FileStamp>, NexoError>) -> bool
    {
        let _writer = self.writer();
        let (store, dirty) = {
            let inner = self.lock();
            let ids: Vec<_> = inner.loaded.iter().filter(|(_, l)| l.board.dirty)
                .map(|(id, _)| id.clone()).collect();
            (inner.store.clone(), ids)
        };
        let mut ok = true;
        for id in dirty {
            let (doc, stamp, revision) = {
                let inner = self.lock();
                let Some(l) = inner.loaded.get(&id) else { continue };
                if l.superseded {
                    ok = false;
                    continue;
                }
                (l.board.doc.clone(), l.stamp, l.board.revision)
            };
            match write(&store, &id, &doc, stamp.as_ref()) {
                Ok(Some(new_stamp)) => {
                    if let Some(l) = self.lock().loaded.get_mut(&id) {
                        l.stamp = Some(new_stamp);
                        // Una edición durante la escritura requiere otro guardado.
                        l.board.dirty = l.board.revision != revision;
                    }
                }
                Ok(None) | Err(_) => ok = false,
            }
        }
        ok
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[uniffi::export]
impl NexoCore {
    /// Abre (o crea) la carpeta de notas.
    #[uniffi::constructor]
    pub fn new(data_dir: String) -> Result<Arc<Self>, NexoError> {
        let store = Store::open(PathBuf::from(data_dir))?;
        Ok(Arc::new(NexoCore {
            cloud: Default::default(),
            writer: Mutex::new(()),
            search_epoch: AtomicU64::new(0),
            inner: Mutex::new(Inner { store, loaded: HashMap::new(), search: Default::default() }),
        }))
    }

    pub fn data_dir(&self) -> String {
        self.lock().store.dir().display().to_string()
    }

    /// Tableros, del más reciente al más antiguo.
    pub fn list_boards(&self) -> Result<Vec<BoardInfo>, NexoError> {
        Ok(self.lock().store.list()?.iter().map(|f| f.info()).collect())
    }

    pub fn create_board(&self, title: String) -> Result<BoardInfo, NexoError> {
        let _writer = self.writer();
        let info = self.lock().store.create(&title)?.info();
        self.cloud.changed();
        Ok(info)
    }

    pub fn rename_board(&self, board: String, title: String) -> Result<BoardInfo, NexoError> {
        let _writer = self.writer();
        let mut inner = self.lock();
        if let Some(error) = inner.flush_one(&board).and_then(|r| r.error) {
            return Err(NexoError::Io { msg: error });
        }
        let file = inner.store.rename(&board, &title)?;
        if let Some(mut loaded) = inner.loaded.remove(&board) {
            loaded.stamp = inner.store.stamp(&file.id);
            inner.loaded.insert(file.id.clone(), loaded);
        }
        inner.search.forget(&board);
        self.cloud.changed();
        sync::track_name(&inner.store, &board, Some(&file.id))?;
        Ok(file.info())
    }

    /// Mueve el tablero a la papelera de la carpeta (`.papelera/`).
    pub fn trash_board(&self, board: String) -> Result<(), NexoError> {
        let _writer = self.writer();
        let mut inner = self.lock();
        if let Some(error) = inner.flush_one(&board).and_then(|r| r.error) {
            return Err(NexoError::Io { msg: error });
        }
        inner.store.trash(&board)?;
        inner.loaded.remove(&board);
        inner.search.forget(&board);
        self.cloud.changed();
        sync::track_name(&inner.store, &board, None)
    }

    pub fn open_board(&self, board: String) -> Result<BoardSnapshot, NexoError> {
        let mut inner = self.lock();
        if inner.loaded.get(&board).is_some_and(|l| l.superseded && !l.board.dirty) {
            inner.loaded.remove(&board);
        }
        inner.ensure_loaded(&board)?;
        inner.snapshot(&board)
    }

    /// Guarda y suelta el tablero de la memoria.
    pub fn close_board(&self, board: String) -> Option<SaveReport> {
        let _writer = self.writer();
        let mut inner = self.lock();
        let report = inner.flush_one(&board);
        if report.is_some() { self.cloud.changed(); }
        if report.as_ref().is_none_or(|r| r.saved) {
            inner.loaded.remove(&board);
        }
        report
    }

    /// Al liberar el panel, descarta la caché de búsqueda y los tableros
    /// de solo lectura. Conserva los cambios pendientes y el historial vivo.
    pub fn trim_memory(&self) {
        let mut inner = self.lock();
        self.cancel_search();
        inner.search = Default::default();
        inner.loaded.retain(|_, loaded| {
            let board = &loaded.board;
            board.dirty || board.can_undo() || board.can_redo()
        });
    }

    /// Aplica una operación. Las que comparten `group` se deshacen juntas.
    pub fn apply(&self, board: String, op: Op, group: Option<String>) -> Result<BoardDelta, NexoError> {
        let mut inner = self.lock();
        if inner.loaded.get(&board).is_some_and(|l| l.superseded && !l.board.dirty) {
            if matches!(op, Op::Cut { .. } | Op::Delete { .. }) {
                return Err(NexoError::Io { msg: "El tablero cambió en otro equipo. Revisa la selección antes de quitarla.".into() });
            }
            if !self.cloud.busy() {
                inner.loaded.remove(&board);
            }
        }
        let delta = inner.ensure_loaded(&board)?.board.apply(op, group)?;
        inner.trim_history(HISTORY_BUDGET);
        Ok(delta)
    }

    /// Ajusta alturas al contenido medido por la interfaz (sin deshacer).
    pub fn fit_heights(&self, board: String, fits: Vec<HeightFit>) -> Result<BoardDelta, NexoError> {
        let mut inner = self.lock();
        Ok(inner.ensure_loaded(&board)?.board.fit_heights(&fits))
    }

    pub fn undo(&self, board: String) -> Result<Option<BoardDelta>, NexoError> {
        let mut inner = self.lock();
        Ok(inner.ensure_loaded(&board)?.board.undo())
    }

    pub fn redo(&self, board: String) -> Result<Option<BoardDelta>, NexoError> {
        let mut inner = self.lock();
        Ok(inner.ensure_loaded(&board)?.board.redo())
    }

    pub fn can_undo(&self, board: String) -> bool {
        self.lock().loaded.get(&board).is_some_and(|l| l.board.can_undo())
    }

    pub fn can_redo(&self, board: String) -> bool {
        self.lock().loaded.get(&board).is_some_and(|l| l.board.can_redo())
    }

    pub fn cancel_search(&self) {
        self.search_epoch.fetch_add(1, Ordering::Relaxed);
    }

    /// La lectura de disco y la búsqueda no bloquean las ediciones. Para
    /// cada tablero abierto se comparte la versión con los cambios pendientes.
    pub fn search(&self, query: String, limit: u32) -> Vec<SearchHit> {
        let epoch = self.search_epoch.load(Ordering::Relaxed);
        let cancelled = || self.search_epoch.load(Ordering::Relaxed) != epoch;
        let (store, mut cache) = {
            let mut inner = self.lock();
            (inner.store.clone(), std::mem::take(&mut inner.search))
        };
        let live = |id: &str| self.lock().loaded.get(id)
            .filter(|l| !l.superseded || l.board.dirty).map(|l| Arc::clone(&l.board.doc));
        let hits = cache.search(&store, live, cancelled, &query, limit.max(1) as usize);
        let mut inner = self.lock();
        if cancelled() {
            return Vec::new();
        }
        inner.search = cache;
        hits
    }

    /// Guarda las versiones pendientes en la cola de escritura. Devuelve false
    /// si la interfaz debe resolver un conflicto o mostrar un error con flush().
    pub fn save_pending(&self) -> bool {
        let ok = self.save_snapshots(Store::save_if_current);
        self.cloud.changed();
        ok
    }

    /// Guarda todo lo pendiente.
    pub fn flush(&self) -> Vec<SaveReport> {
        let _writer = self.writer();
        let mut inner = self.lock();
        let dirty: Vec<String> = inner
            .loaded
            .iter()
            .filter(|(_, l)| l.board.dirty)
            .map(|(id, _)| id.clone())
            .collect();
        if !dirty.is_empty() { self.cloud.changed(); }
        dirty.iter().filter_map(|id| inner.flush_one(id)).collect()
    }

    pub fn has_unsaved(&self) -> bool {
        self.lock().loaded.values().any(|l| l.board.dirty)
    }

    /// Si el archivo cambió fuera de Nexo y no hay cambios sin guardar,
    /// lo vuelve a leer y devuelve el tablero nuevo.
    pub fn refresh_from_disk(&self, board: String) -> Result<Option<BoardSnapshot>, NexoError> {
        let mut inner = self.lock();
        let current = inner.store.stamp(&board);
        let Some(loaded) = inner.loaded.get(&board) else {
            return Ok(None);
        };
        if current.is_none() || current == loaded.stamp || loaded.board.dirty {
            return Ok(None);
        }
        let (doc, stamp) = inner.store.read(&board)?;
        inner.loaded.insert(board.clone(), Loaded { board: Board::new(doc), stamp: Some(stamp), superseded: false });
        inner.search.forget(&board);
        Ok(Some(inner.snapshot(&board)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_during_a_write_remain_dirty_with_the_new_stamp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().display().to_string();
        let core = NexoCore::new(path.clone()).unwrap();
        let board = "Bandeja".to_string();
        let op = Op::PasteList { text: "Primera".into(), x: 0., y: 0. };
        let delta = core.apply(board.clone(), op, None).unwrap();
        let id = delta.created[0].clone();
        assert!(core.save_snapshots(|store, name, doc, stamp| {
            // Si el escritor mantuviera el bloqueo de edición, esto no avanzaría.
            core.apply(name.into(), Op::SetText { id: id.clone(), text: "Final".into() }, None).unwrap();
            store.save_if_current(name, doc, stamp)
        }));
        let read = || NexoCore::new(path.clone()).unwrap().open_board(board.clone()).unwrap();
        assert_eq!(read().cards[0].text, "Primera");
        assert!(core.has_unsaved());
        assert!(core.save_pending());
        assert!(!core.has_unsaved());
        assert_eq!(read().cards[0].text, "Final");
        assert_eq!(core.list_boards().unwrap().len(), 1);
    }

    #[test]
    fn budget_is_shared_and_never_discards_unsaved_documents() {
        let dir = tempfile::tempdir().unwrap();
        let core = NexoCore::new(dir.path().display().to_string()).unwrap();
        let other = core.create_board("Otra".into()).unwrap().id;
        for id in ["Bandeja", &other] {
            core.apply(id.into(), Op::AddCard {
                x: 0., y: 0., width: 260., height: 40., text: "pendiente".into(), color: None,
            }, None).unwrap();
        }
        core.lock().trim_history(1);
        assert!(!core.can_undo("Bandeja".into()));
        assert!(core.can_undo(other));
        assert_eq!(core.open_board("Bandeja".into()).unwrap().cards[0].text, "pendiente");
        assert_eq!(core.flush().len(), 2);
    }
}
