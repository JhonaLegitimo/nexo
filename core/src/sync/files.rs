//! The files are the durable outbox. The manifest is the last server-confirmed
//! snapshot, never a record of what we merely tried to send.
use super::{error, merge::merge};
use crate::{
    canvas::{self, CanvasDoc},
    store::{sanitize, FileStamp, Store},
    NexoCore, NexoError,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::ErrorKind,
};
use unicode_normalization::UnicodeNormalization;

const INDEX: &str = ".nexo-sync.json";
type Result<T> = std::result::Result<T, NexoError>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub(super) struct Content {
    pub title: String,
    pub doc: CanvasDoc,
}

#[derive(Serialize, Deserialize, Default)]
struct Binding {
    // None is an explicit move to the trash. Missing files alone are NOT deletions.
    local: Option<String>,
    rev: u64,
    base: Option<Content>,
    // A put may have succeeded even if we lost the connection before its ACK.
    // Use this snapshot as a merge base ONLY if the server echoes it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sending: Option<Content>,
}

#[derive(Serialize, Deserialize, Default)]
struct Index {
    server: String,
    since: u64,
    boards: BTreeMap<String, Binding>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub(super) struct Change {
    pub id: String,
    pub rev: u64,
    pub value: Option<Content>,
}

pub(super) struct Outbox {
    pub changes: Vec<Change>,
    pub issue: Option<String>,
}

fn same_name(a: &str, b: &str) -> bool {
    a.nfc().collect::<String>().to_lowercase() == b.nfc().collect::<String>().to_lowercase()
}

fn logical_title(current: &mut Content, base: Option<&Content>) {
    if let Some(base) = base {
        // Compare case-sensitively so an intentional case-only rename still travels.
        if sanitize(&base.title).nfc().eq(current.title.nfc()) {
            current.title.clone_from(&base.title);
        }
    }
}

fn read_index(store: &Store) -> Result<Option<Index>> {
    let data = match fs::read(store.dir().join(INDEX)) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let idx: Index = serde_json::from_slice(&data).map_err(|_| {
        error("Índice de sincronización dañado. Los tableros siguen en la carpeta local.")
    })?;
    for b in idx.boards.values() {
        if let Some(name) = &b.local {
            if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':', '\0']) {
                return Err(error("Nombre de tablero no válido en el índice"));
            }
        }
    }
    Ok(Some(idx))
}

fn save(store: &Store, idx: &Index) -> Result<()> {
    let data = serde_json::to_vec(idx).map_err(|e| error(e.to_string()))?;
    store.write_atomic(&store.dir().join(INDEX), &data, None)?;
    Ok(())
}

pub(crate) fn track_name(store: &Store, old: &str, new: Option<&str>) -> Result<()> {
    let Some(mut index) = read_index(store)? else {
        return Ok(());
    };
    if let Some(binding) = index.boards.values_mut().find(|b| {
        b.local
            .as_deref()
            .is_some_and(|name| name.nfc().eq(old.nfc()))
    }) {
        binding.local = new.map(String::from);
        save(store, &index)?;
    }
    Ok(())
}

fn read_local(store: &Store, name: &str) -> Result<(Content, FileStamp)> {
    let path = store.dir().join(format!("{name}.canvas"));
    if !fs::symlink_metadata(&path)?.is_file() {
        return Err(error("No se sincronizan enlaces simbólicos"));
    }
    let (doc, stamp) = store.read(name)?;
    Ok((
        Content {
            title: name.into(),
            doc,
        },
        stamp,
    ))
}

fn new_file(store: &Store, content: &Content) -> Result<String> {
    let name = store.unique_id(&sanitize(&content.title));
    store.write(&name, &content.doc, None)?;
    Ok(name)
}

/// Both machines can publish different documents with the same title before
/// either hears from the other. Give the first confirmed revision the name on
/// both machines. An intentional, still-pending local rename takes precedence.
fn reserve_name(inner: &mut crate::Inner, idx: &mut Index, title: &str, rev: u64) -> Result<()> {
    let wanted = sanitize(title);
    for other in idx.boards.values_mut() {
        let (Some(local), Some(base)) = (&other.local, &other.base) else {
            continue;
        };
        if other.rev <= rev
            || !same_name(local, &wanted)
            || !same_name(local, &sanitize(&base.title))
        {
            continue;
        }
        let free = inner.store.unique_id(local);
        if free != *local {
            let renamed = inner.store.rename(local, &free)?;
            inner.invalidate_view(local);
            other.local = Some(renamed.id);
        }
        break;
    }
    Ok(())
}

fn backup(store: &Store) -> Result<()> {
    let dir = store.dir().join(".respaldo-inicial");
    fs::create_dir_all(&dir)?;
    if fs::symlink_metadata(&dir)?.is_symlink() {
        return Err(error("Carpeta de respaldo no válida"));
    }
    for file in store.list()? {
        let path = store.dir().join(format!("{}.canvas", file.id));
        let target = dir.join(path.file_name().unwrap());
        if !target.exists() {
            store.write_atomic(&target, &fs::read(path)?, None)?;
        }
    }
    Ok(())
}

impl crate::Inner {
    fn invalidate_view(&mut self, name: &str) {
        if let Some(loaded) = self.loaded.get_mut(name) {
            loaded.superseded = true;
        }
        self.search.forget(name);
    }
}

impl NexoCore {
    pub(super) fn check_server(&self, origin: &str) -> Result<()> {
        let _writer = self.writer();
        let store = self.lock().store.clone();
        if read_index(&store)?.is_some_and(|idx| idx.server != origin) {
            return Err(error(
                "La carpeta ya pertenece a otro servidor. Elige otra carpeta para vincularla.",
            ));
        }
        Ok(())
    }

    /// No network I/O under either of the editor's locks.
    pub(super) fn cursor(&self, origin: &str) -> Result<u64> {
        let _writer = self.writer();
        let store = self.lock().store.clone();
        if let Some(idx) = read_index(&store)? {
            if idx.server != origin {
                return Err(error(
                    "La carpeta ya pertenece a otro servidor. Elige otra carpeta para vincularla.",
                ));
            }
            return Ok(idx.since);
        }
        backup(&store)?;
        save(
            &store,
            &Index {
                server: origin.into(),
                ..Index::default()
            },
        )?;
        Ok(0)
    }

    pub(super) fn checkpoint(&self, seq: u64) -> Result<()> {
        let _writer = self.writer();
        let store = self.lock().store.clone();
        let mut idx = read_index(&store)?.ok_or_else(|| error("Falta el índice local"))?;
        if seq < idx.since {
            return Err(error(
                "El servidor perdió revisiones. Comprueba el respaldo antes de continuar.",
            ));
        }
        if seq != idx.since {
            idx.since = seq;
            save(&store, &idx)?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn pending(&self) -> Result<Vec<Change>> {
        Ok(self.outbox()?.changes)
    }

    pub(super) fn outbox(&self) -> Result<Outbox> {
        let _writer = self.writer();
        let store = self.lock().store.clone();
        let mut idx = read_index(&store)?.ok_or_else(|| error("Falta el índice local"))?;
        let files = store.list()?;
        let known: HashSet<_> = idx
            .boards
            .values()
            .filter_map(|b| b.local.as_deref().map(|s| s.nfc().collect::<String>()))
            .collect();
        let first_link = idx.since == 0 && idx.boards.is_empty();
        let mut added = false;
        for f in files {
            let normalized = f.id.nfc().collect::<String>();
            if known.contains(&normalized) {
                continue;
            }
            // Two devices can both receive an empty initial pull before either
            // has uploaded anything. Identical initial boards get just one ID.
            let seed = first_link.then(|| read_local(&store, &f.id).ok()).flatten();
            let uid = if let Some((mut content, _)) = seed {
                content.title = normalized;
                let raw = serde_json::to_vec(&content).map_err(|e| error(e.to_string()))?;
                format!("{:x}", Sha256::digest(raw))[..32].to_owned()
            } else {
                format!("{}{}", canvas::new_id(), canvas::new_id())
            };
            idx.boards.insert(
                uid,
                Binding {
                    local: Some(f.id),
                    ..Binding::default()
                },
            );
            added = true;
        }
        if added {
            save(&store, &idx)?;
        }
        let mut changes = Vec::new();
        let mut issue = None;
        for (id, b) in &idx.boards {
            let value = if let Some(name) = &b.local {
                if store.stamp(name).is_none() {
                    continue;
                }
                let mut current = match read_local(&store, name) {
                    Ok((content, _)) => content,
                    Err(e) => {
                        issue.get_or_insert_with(|| {
                            format!("«{name}» sigue solo en este equipo. {e}")
                        });
                        continue;
                    }
                };
                logical_title(&mut current, b.base.as_ref());
                Some(current)
            } else {
                None
            };
            if value != b.base {
                changes.push(Change {
                    id: id.clone(),
                    rev: b.rev,
                    value,
                });
            }
        }
        // Release names before reusing them for locally created boards.
        changes.sort_by_key(|c| (c.value.is_some(), c.rev == 0));
        Ok(Outbox { changes, issue })
    }

    pub(super) fn sending(&self, change: &Change) -> Result<()> {
        let _writer = self.writer();
        let store = self.lock().store.clone();
        let mut idx = read_index(&store)?.ok_or_else(|| error("Falta el índice local"))?;
        let b = idx
            .boards
            .get_mut(&change.id)
            .ok_or_else(|| error("Tablero desconocido"))?;
        if b.sending != change.value {
            b.sending.clone_from(&change.value);
            save(&store, &idx)?;
        }
        Ok(())
    }

    pub(super) fn acknowledge(&self, change: Change, rev: u64) -> Result<()> {
        let _writer = self.writer();
        let store = self.lock().store.clone();
        let mut idx = read_index(&store)?.ok_or_else(|| error("Falta el índice local"))?;
        let b = idx
            .boards
            .get_mut(&change.id)
            .ok_or_else(|| error("Tablero desconocido"))?;
        if b.rev != change.rev || rev <= b.rev {
            return Err(error("Confirmación de revisión no válida"));
        }
        b.rev = rev;
        b.base = change.value;
        b.sending = None;
        if rev == idx.since + 1 {
            idx.since = rev;
        }
        save(&store, &idx)
    }

    /// false: a local edit is still active. Wait for the editor to release it.
    pub(super) fn receive(&self, remote: &Change) -> Result<bool> {
        let _writer = self.writer();
        let mut inner = self.lock();
        if self.cloud.busy() || inner.loaded.values().any(|b| b.board.dirty) {
            return Ok(false);
        }
        let store = inner.store.clone();
        let mut idx = read_index(&store)?.ok_or_else(|| error("Falta el índice local"))?;
        let existing = idx.boards.remove(&remote.id);
        let discover = existing.is_none();
        let mut binding = existing.unwrap_or_default();
        if remote.rev <= binding.rev {
            return Ok(true);
        }
        let mut touched = false;
        let mut conflict = false;
        if discover {
            if let Some(incoming) = remote.value.as_ref() {
                let candidate = store.list()?.into_iter().find(|f| {
                    same_name(&f.title, &sanitize(&incoming.title))
                        && !idx
                            .boards
                            .values()
                            .any(|b| b.local.as_ref().is_some_and(|n| n.nfc().eq(f.id.nfc())))
                });
                if let Some(file) = candidate {
                    let (local, stamp) = read_local(&store, &file.id)?;
                    if local.doc == incoming.doc
                        || (file.id == crate::store::INBOX && incoming.doc == CanvasDoc::default())
                    {
                        binding.local = Some(file.id);
                    } else if file.id == crate::store::INBOX && local.doc == CanvasDoc::default() {
                        store
                            .save_if_current(&file.id, &incoming.doc, Some(&stamp))?
                            .ok_or_else(|| error("La Bandeja cambió durante la descarga"))?;
                        binding.local = Some(file.id);
                        touched = true;
                    }
                }
                if binding.local.is_none() {
                    reserve_name(&mut inner, &mut idx, &incoming.title, remote.rev)?;
                    binding.local = Some(new_file(&store, incoming)?);
                    touched = true;
                }
            }
        } else {
            let old = binding.local.clone();
            let missing = old.as_ref().is_some_and(|name| store.stamp(name).is_none());
            let snapshot = old
                .as_ref()
                .filter(|_| !missing)
                .map(|name| read_local(&store, name))
                .transpose()?;
            let base = if binding.sending.is_some() && binding.sending == remote.value {
                binding.sending.as_ref()
            } else {
                binding.base.as_ref()
            };
            let mut local = snapshot.as_ref().map(|(c, _)| c.clone());
            if let Some(content) = &mut local {
                logical_title(content, base);
            }
            // Missing externally is not an explicit Nexo deletion. Restore the
            // server's content on a newer revision; never upload a tombstone.
            let (merged, copies) = if missing {
                binding.local = None;
                (remote.value.clone(), Vec::new())
            } else {
                merge(base, local.as_ref(), remote.value.as_ref())
            };
            for mut copy in copies {
                copy.title = format!("Conflicto {} · {}", remote.rev, copy.title);
                if !store.list()?.iter().any(|f| {
                    f.id == sanitize(&copy.title)
                        && store.read(&f.id).is_ok_and(|v| v.0 == copy.doc)
                }) {
                    new_file(&store, &copy)?;
                }
                conflict = true;
                touched = true;
            }
            if merged != local || missing {
                match (snapshot, merged) {
                    (Some((before, stamp)), Some(after)) => {
                        if before.doc != after.doc {
                            store
                                .save_if_current(&before.title, &after.doc, Some(&stamp))?
                                .ok_or_else(|| {
                                    error("Otro editor modificó la nota durante la sincronización")
                                })?;
                        }
                        if local.as_ref().is_some_and(|c| c.title != after.title) {
                            reserve_name(&mut inner, &mut idx, &after.title, remote.rev)?;
                            binding.local = Some(store.rename(&before.title, &after.title)?.id);
                        }
                    }
                    (Some((before, stamp)), None) => {
                        if store.stamp(&before.title) != Some(stamp) {
                            return Err(error("El tablero cambió durante la eliminación"));
                        }
                        store.trash(&before.title)?;
                        binding.local = None;
                    }
                    (None, Some(after)) => {
                        reserve_name(&mut inner, &mut idx, &after.title, remote.rev)?;
                        binding.local = Some(new_file(&store, &after)?);
                    }
                    (None, None) => {}
                }
                touched = true;
                if let Some(name) = &old {
                    inner.invalidate_view(name);
                }
            }
        }
        if touched {
            if let Some(name) = &binding.local {
                inner.invalidate_view(name);
            }
            self.cloud.received(conflict);
        }
        binding.base = remote.value.clone();
        binding.sending = None;
        binding.rev = remote.rev;
        idx.boards.insert(remote.id.clone(), binding);
        save(&store, &idx)?;
        Ok(true)
    }
}
