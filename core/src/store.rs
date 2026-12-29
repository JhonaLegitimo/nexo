//! La carpeta de notas: un archivo `.canvas` por tablero.
//!
//! El título del tablero es el nombre del archivo. Se guarda de forma
//! atómica (archivo temporal + renombrar) y lo borrado va a `.papelera/`.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::canvas::CanvasDoc;
use crate::{BoardInfo, NexoError};

const EXT: &str = "canvas";
const TRASH: &str = ".papelera";
/// Tablero que se crea la primera vez y recibe las ideas rápidas.
pub const INBOX: &str = "Bandeja";

/// Huella de un archivo en disco, para notar cambios hechos fuera de Nexo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

impl FileStamp {
    fn of(path: &Path) -> std::io::Result<FileStamp> {
        let meta = fs::metadata(path)?;
        Ok(FileStamp { modified: meta.modified().ok(), len: meta.len() })
    }

    pub fn modified_ms(&self) -> i64 {
        self.modified
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone)]
pub struct BoardFile {
    pub id: String,
    pub title: String,
    pub stamp: FileStamp,
}

impl BoardFile {
    pub fn info(&self) -> BoardInfo {
        BoardInfo {
            id: self.id.clone(),
            title: self.title.clone(),
            modified_ms: self.stamp.modified_ms(),
        }
    }
}

pub enum WriteOutcome {
    Saved(FileStamp),
    /// El archivo cambió fuera de Nexo: nuestra versión se guardó aparte.
    Conflict { copy_id: String },
}

#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// Abre (o crea) la carpeta. Si no hay tableros, crea la Bandeja.
    pub fn open(dir: PathBuf) -> Result<Store, NexoError> {
        fs::create_dir_all(&dir)?;
        let store = Store { dir };
        // Deleting the last synced board is intentional, including after a restart.
        if store.list()?.is_empty() && !store.dir.join(".nexo-sync.json").exists() {
            store.create(INBOX)?;
        }
        Ok(store)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.{EXT}"))
    }

    /// Tableros, del más reciente al más antiguo.
    pub fn list(&self) -> Result<Vec<BoardFile>, NexoError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some(EXT) {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if stem.starts_with('.') {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            out.push(BoardFile {
                id: stem.to_string(),
                title: stem.to_string(),
                stamp: FileStamp { modified: meta.modified().ok(), len: meta.len() },
            });
        }
        out.sort_by(|a, b| {
            b.stamp
                .modified
                .cmp(&a.stamp.modified)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        Ok(out)
    }

    #[cfg(test)]
    pub fn exists(&self, id: &str) -> bool {
        self.path(id).is_file()
    }

    pub fn stamp(&self, id: &str) -> Option<FileStamp> {
        FileStamp::of(&self.path(id)).ok()
    }

    pub fn info(&self, id: &str) -> Result<BoardInfo, NexoError> {
        let stamp = self
            .stamp(id)
            .ok_or_else(|| NexoError::NotFound { what: id.to_string() })?;
        Ok(BoardFile { id: id.to_string(), title: id.to_string(), stamp }.info())
    }

    pub fn read(&self, id: &str) -> Result<(CanvasDoc, FileStamp), NexoError> {
        let path = self.path(id);
        let stamp = FileStamp::of(&path).map_err(|e| not_found_or_io(e, id))?;
        let text = fs::read_to_string(&path).map_err(|e| not_found_or_io(e, id))?;
        let doc = CanvasDoc::parse(&text).map_err(|e| NexoError::Parse {
            board: id.to_string(),
            msg: e.to_string(),
        })?;
        Ok((doc, stamp))
    }

    /// El trabajo lento se puede hacer en segundo plano sobre una copia del documento.
    /// Si cambió la versión de disco, el hilo de la interfaz resolverá el conflicto
    /// con la edición más reciente, no con la copia que se está escribiendo.
    pub fn save_if_current(&self, id: &str, doc: &CanvasDoc, expected: Option<&FileStamp>)
        -> Result<Option<FileStamp>, NexoError>
    {
        if expected.is_some() && self.stamp(id).as_ref() != expected {
            return Ok(None);
        }
        self.write_atomic(&self.path(id), doc.to_json().as_bytes(), expected)
    }

    pub fn write(&self, id: &str, doc: &CanvasDoc, expected: Option<&FileStamp>) -> Result<WriteOutcome, NexoError> {
        if let Some(stamp) = self.save_if_current(id, doc, expected)? {
            return Ok(WriteOutcome::Saved(stamp));
        }
        self.write_conflict(id, doc)
    }

    pub(crate) fn write_conflict(&self, id: &str, doc: &CanvasDoc) -> Result<WriteOutcome, NexoError> {
        let copy_id = self.unique_id(&format!("{id} (conflicto {})", today()));
        self.write_atomic(&self.path(&copy_id), doc.to_json().as_bytes(), None)?;
        Ok(WriteOutcome::Conflict { copy_id })
    }

    pub fn create(&self, title: &str) -> Result<BoardFile, NexoError> {
        let id = self.unique_id(&sanitize(title));
        let path = self.path(&id);
        let stamp = self.write_atomic(&path, CanvasDoc::default().to_json().as_bytes(), None)?
            .expect("sin versión previa");
        Ok(BoardFile { title: id.clone(), id, stamp })
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<BoardFile, NexoError> {
        let from = self.path(id);
        if !from.is_file() {
            return Err(NexoError::NotFound { what: id.to_string() });
        }
        let clean = sanitize(title);
        let new_id = if clean == id {
            return Ok(BoardFile { id: id.to_string(), title: id.to_string(), stamp: FileStamp::of(&from)? });
        } else if clean.to_lowercase() == id.to_lowercase() {
            clean // solo cambian mayúsculas: mismo archivo en APFS
        } else {
            self.unique_id(&clean)
        };
        let to = self.path(&new_id);
        fs::rename(&from, &to)?;
        Ok(BoardFile { title: new_id.clone(), id: new_id, stamp: FileStamp::of(&to)? })
    }

    /// Mueve el tablero a `.papelera/` (no se borra de verdad).
    pub fn trash(&self, id: &str) -> Result<(), NexoError> {
        let from = self.path(id);
        if !from.is_file() {
            return Err(NexoError::NotFound { what: id.to_string() });
        }
        let bin = self.dir.join(TRASH);
        fs::create_dir_all(&bin)?;
        let mut to = bin.join(format!("{id}.{EXT}"));
        let mut n = 2;
        while to.exists() {
            to = bin.join(format!("{id} ({n}).{EXT}"));
            n += 1;
        }
        fs::rename(&from, &to)?;
        Ok(())
    }

    pub(crate) fn unique_id(&self, base: &str) -> String {
        if !self.path(base).exists() {
            return base.to_string();
        }
        (2..)
            .map(|n| format!("{base} {n}"))
            .find(|c| !self.path(c).exists())
            .expect("siempre hay un nombre libre")
    }

    pub(crate) fn write_atomic(&self, path: &Path, bytes: &[u8], expected: Option<&FileStamp>)
        -> Result<Option<FileStamp>, NexoError>
    {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("tablero");
        let tmp = path.with_file_name(format!(".{name}.{:08x}.tmp", fastrand::u32(..)));
        let result = (|| -> std::io::Result<Option<FileStamp>> {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            let stamp = FileStamp::of(&tmp)?;
            // Otro editor pudo modificar el original mientras se serializaba
            // el documento o se sincronizaba el temporal con el disco.
            if expected.is_some() && FileStamp::of(path).ok().as_ref() != expected {
                return Ok(None);
            }
            fs::rename(&tmp, path)?;
            Ok(Some(stamp))
        })();
        if !matches!(result, Ok(Some(_))) {
            let _ = fs::remove_file(&tmp);
        }
        Ok(result?)
    }
}

fn not_found_or_io(e: std::io::Error, id: &str) -> NexoError {
    if e.kind() == ErrorKind::NotFound {
        NexoError::NotFound { what: id.to_string() }
    } else {
        e.into()
    }
}

/// Un título válido como nombre de archivo.
pub fn sanitize(title: &str) -> String {
    let replaced: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let joined = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = joined.trim_start_matches('.').trim();
    let mut limited: String = trimmed.chars().take(120).collect();
    while limited.len() > 208 { limited.pop(); }
    let limited = limited.trim_end_matches([' ', '.']);
    let stem = limited.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"].iter().any(|prefix|
            stem.strip_prefix(prefix).is_some_and(|n| n.chars().count() == 1 && "123456789¹²³".contains(n)));
    if limited.is_empty() {
        "Sin título".to_string()
    } else if reserved {
        format!("_{limited}")
    } else {
        limited.to_string()
    }
}

/// Fecha de hoy (UTC) como AAAA-MM-DD, sin dependencias de fechas.
fn today() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Algoritmo de Howard Hinnant: días desde 1970-01-01 a fecha civil.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_titles() {
        assert_eq!(sanitize("  Ideas: 2027/Q1  "), "Ideas- 2027-Q1");
        assert_eq!(sanitize("...oculto"), "oculto");
        assert_eq!(sanitize("   "), "Sin título");
        assert_eq!(sanitize("Línea\nnueva"), "Línea nueva");
        assert_eq!(sanitize("con.txt"), "_con.txt");
        assert_eq!(sanitize("LPT1"), "_LPT1");
        assert_eq!(sanitize("Final. "), "Final");
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_800), (2026, 12, 13));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    }

    #[test]
    fn stale_writer_discards_its_temporary_file_before_rename() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let stamp = store.stamp(INBOX).unwrap();
        let path = store.path(INBOX);
        fs::write(&path, "cambio externo").unwrap();
        let result = store.write_atomic(&path, b"version local", Some(&stamp)).unwrap();
        assert!(result.is_none());
        assert_eq!(fs::read_to_string(&path).unwrap(), "cambio externo");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn first_open_creates_inbox_and_trash_keeps_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let boards = store.list().unwrap();
        assert_eq!(boards.len(), 1);
        assert_eq!(boards[0].title, INBOX);

        let b = store.create("Ideas").unwrap();
        assert_eq!(store.create("Ideas").unwrap().id, "Ideas 2");
        let renamed = store.rename(&b.id, "ideas").unwrap();
        assert_eq!(renamed.id, "ideas");
        store.trash("ideas").unwrap();
        assert!(!store.exists("ideas"));
        assert!(dir.path().join(".papelera/ideas.canvas").is_file());
        // Los ocultos y la papelera no aparecen como tableros.
        assert_eq!(store.list().unwrap().len(), 2);
    }
}
