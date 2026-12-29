//! One sync engine for AppKit (via UniFFI) and Tauri. Local mode never opens a socket.
mod files;
mod merge;
#[cfg(test)]
mod tests;
mod transport;

use crate::{NexoCore, NexoError};
pub(crate) use files::track_name;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tokio::sync::{oneshot, Notify};

fn error(message: impl Into<String>) -> NexoError {
    NexoError::Io {
        msg: message.into(),
    }
}

#[derive(Clone, Default, Serialize, uniffi::Record)]
pub struct SyncStatus {
    pub phase: String,
    pub message: String,
    pub server: String,
    pub generation: u64,
    pub conflicts: u64,
}

#[derive(Serialize, uniffi::Record)]
pub struct LinkRequest {
    pub url: String,
    pub fingerprint: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Credential {
    server: String,
    token: String,
}

fn origin(input: &str) -> Result<String, NexoError> {
    let url =
        url::Url::parse(input.trim()).map_err(|_| error("Escribe la URL HTTPS de tu Worker"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(error("Usa solo el origen HTTPS, sin rutas ni credenciales"));
    }
    Ok(url.origin().ascii_serialization())
}

impl Credential {
    fn new(server: &str) -> Result<Self, NexoError> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes)
            .map_err(|_| error("No se pudo generar la clave de este equipo"))?;
        Ok(Self {
            server: origin(server)?,
            token: bytes.iter().map(|b| format!("{b:02x}")).collect(),
        })
    }
    fn request(&self) -> LinkRequest {
        let challenge = format!("{:x}", Sha256::digest(self.token.as_bytes()));
        LinkRequest {
            url: format!("{}/login?device={challenge}", self.server),
            fingerprint: challenge[..8].to_uppercase(),
        }
    }
}

struct Running {
    cancel: oneshot::Sender<()>,
    thread: std::thread::JoinHandle<()>,
}

#[derive(Default)]
pub(crate) struct Cloud {
    status: Mutex<SyncStatus>,
    wake: Arc<Notify>,
    released: Arc<Notify>,
    refresh: AtomicBool,
    editing: AtomicBool,
    running: Mutex<Option<Running>>,
    pending: Mutex<Option<Credential>>,
}
impl Cloud {
    pub(crate) fn changed(&self) {
        self.wake.notify_one();
        self.released.notify_one();
    }
    pub(crate) fn busy(&self) -> bool {
        self.editing.load(Ordering::Acquire)
    }
    fn received(&self, conflict: bool) {
        let mut s = self.status.lock().unwrap();
        s.generation += 1;
        if conflict {
            s.conflicts += 1;
        }
    }
    fn report(&self, phase: &str, message: &str) {
        let mut s = self.status.lock().unwrap();
        s.phase = phase.into();
        s.message = message.into();
    }
    fn stop(&self) {
        if let Some(running) = self.running.lock().unwrap().take() {
            let _ = running.cancel.send(());
            // Finish any in-flight credential write before deleting or replacing it.
            let _ = running.thread.join();
        }
        self.refresh.store(false, Ordering::Release);
    }
}

fn vault(dir: &str) -> Result<keyring::Entry, NexoError> {
    let label = format!("{:x}", Sha256::digest(dir.as_bytes()));
    keyring::Entry::new("local.nexo.sync", &label)
        .map_err(|_| error("No se pudo abrir el almacén de credenciales"))
}

impl NexoCore {
    fn launch(self: Arc<Self>, cred: Credential, remember: bool) -> Result<(), NexoError> {
        let server = origin(&cred.server)?;
        self.check_server(&server)?;
        self.cloud.stop();
        let (tx, rx) = oneshot::channel();
        self.cloud.status.lock().unwrap().server = server;
        self.cloud.report("connecting", "Conectando…");
        let client = Arc::downgrade(&self);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let thread = std::thread::Builder::new()
            .name("nexo-sync".into())
            .spawn(move || {
                runtime.block_on(async move {
                    tokio::select! {biased;
                        _=rx=>{},
                        _=transport::run(client,cred,remember)=>{}
                    }
                });
            })?;
        *self.cloud.running.lock().unwrap() = Some(Running { cancel: tx, thread });
        Ok(())
    }
}

#[uniffi::export]
impl NexoCore {
    /// The random bearer key never leaves the native layer. The browser receives only its digest.
    pub fn prepare_link(&self, server: String) -> Result<LinkRequest, NexoError> {
        let cred = Credential::new(&server)?;
        self.check_server(&cred.server)?;
        let link = cred.request();
        *self.cloud.pending.lock().unwrap() = Some(cred);
        Ok(link)
    }

    pub fn confirm_link(self: Arc<Self>) -> Result<(), NexoError> {
        let cred = self
            .cloud
            .pending
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| error("Primero solicita el código de acceso"))?;
        self.launch(cred, true)
    }

    pub fn resume_sync(self: Arc<Self>) -> Result<(), NexoError> {
        match vault(&self.data_dir())?.get_password() {
            Ok(json) => {
                let cred = serde_json::from_str(&json)
                    .map_err(|_| error("Vuelve a vincular este equipo"))?;
                self.launch(cred, false)
            }
            Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(error(
                "No se pudo leer la credencial de Nexo. Revisa el acceso al llavero.",
            )),
        }
    }

    pub fn disconnect_sync(&self) -> Result<(), NexoError> {
        self.cloud.stop();
        *self.cloud.pending.lock().unwrap() = None;
        let mut status = self.cloud.status.lock().unwrap();
        status.phase = "local".into();
        status.message = "Solo en este equipo".into();
        status.server.clear();
        drop(status);
        match vault(&self.data_dir())?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(error("No se pudo borrar la credencial del equipo")),
        }
    }

    pub fn sync_status(&self) -> SyncStatus {
        let mut status = self.cloud.status.lock().unwrap().clone();
        if status.phase.is_empty() {
            status.phase = "local".into();
            status.message = "Solo en este equipo".into();
        }
        status
    }

    /// A remote reload must not interrupt typing, a drag, or a cut.
    pub fn set_editing(&self, editing: bool) {
        if self.cloud.editing.swap(editing, Ordering::AcqRel) && !editing {
            self.cloud.released.notify_one();
        }
    }

    pub fn sync_now(&self) {
        self.cloud.refresh.store(true, Ordering::Release);
        self.cloud.changed();
    }

    /// Re-scan the folder on panel activation, without sending an idle pull.
    pub fn scan_for_changes(&self) {
        self.cloud.changed();
    }
}
