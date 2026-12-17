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

use std::collections::HashMap;
use std::path::PathBuf;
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

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BoardInfo {
    pub id: String,
    pub title: String,
    pub modified_ms: i64,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BoardSnapshot {
    pub info: BoardInfo,
    pub cards: Vec<Card>,
    pub arrows: Vec<Arrow>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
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
}

struct Inner {
    store: Store,
    loaded: HashMap<String, Loaded>,
    search: search::SearchCache,
}

impl Inner {
    fn ensure_loaded(&mut self, id: &str) -> Result<&mut Loaded, NexoError> {
        if !self.loaded.contains_key(id) {
            let (doc, stamp) = self.store.read(id)?;
            self.search.forget(id);
            self.loaded
                .insert(id.to_string(), Loaded { board: Board::new(doc), stamp: Some(stamp) });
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
        match self.store.write(id, &loaded.board.doc, loaded.stamp.as_ref()) {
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
    inner: Mutex<Inner>,
}

impl NexoCore {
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
        Ok(self.lock().store.create(&title)?.info())
    }

    pub fn rename_board(&self, board: String, title: String) -> Result<BoardInfo, NexoError> {
        let mut inner = self.lock();
        inner.flush_one(&board);
        let file = inner.store.rename(&board, &title)?;
        if let Some(mut loaded) = inner.loaded.remove(&board) {
            loaded.stamp = inner.store.stamp(&file.id);
            inner.loaded.insert(file.id.clone(), loaded);
        }
        inner.search.forget(&board);
        Ok(file.info())
    }

    /// Mueve el tablero a la papelera de la carpeta (`.papelera/`).
    pub fn trash_board(&self, board: String) -> Result<(), NexoError> {
        let mut inner = self.lock();
        inner.loaded.remove(&board);
        inner.search.forget(&board);
        inner.store.trash(&board)
    }

    pub fn open_board(&self, board: String) -> Result<BoardSnapshot, NexoError> {
        let mut inner = self.lock();
        inner.ensure_loaded(&board)?;
        inner.snapshot(&board)
    }

    /// Guarda y suelta el tablero de la memoria.
    pub fn close_board(&self, board: String) -> Option<SaveReport> {
        let mut inner = self.lock();
        let report = inner.flush_one(&board);
        if report.as_ref().is_none_or(|r| r.saved) {
            inner.loaded.remove(&board);
        }
        report
    }

    /// Al liberar el panel, descarta la caché de búsqueda y los tableros
    /// de solo lectura. Conserva los cambios pendientes y el historial vivo.
    pub fn trim_memory(&self) {
        let mut inner = self.lock();
        inner.search = Default::default();
        inner.loaded.retain(|_, loaded| {
            let board = &loaded.board;
            board.dirty || board.can_undo() || board.can_redo()
        });
    }

    /// Aplica una operación. Las que comparten `group` se deshacen juntas.
    pub fn apply(&self, board: String, op: Op, group: Option<String>) -> Result<BoardDelta, NexoError> {
        let mut inner = self.lock();
        inner.ensure_loaded(&board)?.board.apply(op, group)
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

    /// Busca en todos los tableros, sin acentos ni mayúsculas.
    pub fn search(&self, query: String, limit: u32) -> Vec<SearchHit> {
        let mut guard = self.lock();
        let inner = &mut *guard;
        inner.search.search(&inner.store, &inner.loaded, &query, limit.max(1) as usize)
    }

    /// Guarda todo lo pendiente.
    pub fn flush(&self) -> Vec<SaveReport> {
        let mut inner = self.lock();
        let dirty: Vec<String> = inner
            .loaded
            .iter()
            .filter(|(_, l)| l.board.dirty)
            .map(|(id, _)| id.clone())
            .collect();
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
        inner.loaded.insert(board.clone(), Loaded { board: Board::new(doc), stamp: Some(stamp) });
        inner.search.forget(&board);
        Ok(Some(inner.snapshot(&board)?))
    }
}
