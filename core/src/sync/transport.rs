use super::{files::Change, vault, Credential};
use crate::{NexoCore, NexoError};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use std::{
    sync::{atomic::Ordering, Arc, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    net::TcpStream,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{self, client::IntoClientRequest, Message},
    MaybeTlsStream, WebSocketStream,
};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
enum Failure {
    Offline,
    Auth,
    Local(String),
    Closed,
}
type Result<T> = std::result::Result<T, Failure>;
impl From<NexoError> for Failure {
    fn from(e: NexoError) -> Self {
        Self::Local(e.to_string())
    }
}
impl From<tungstenite::Error> for Failure {
    fn from(e: tungstenite::Error) -> Self {
        match e {
            tungstenite::Error::Http(response)
                if matches!(response.status().as_u16(), 401 | 403 | 302) =>
            {
                Self::Auth
            }
            tungstenite::Error::Http(response) => Self::Local(format!(
                "Servidor de Nexo: HTTP {}",
                response.status().as_u16()
            )),
            _ => Self::Offline,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Reply {
    Changed,
    Item { change: Change },
    Ready { seq: u64, expires: Option<u64> },
    Ack { id: String, rev: u64 },
    Stale,
    Error { message: String },
}

fn client(weak: &Weak<NexoCore>) -> Result<Arc<NexoCore>> {
    weak.upgrade().ok_or(Failure::Closed)
}

async fn read(socket: &mut Socket) -> Result<Reply> {
    loop {
        match socket.next().await.ok_or(Failure::Offline)?? {
            Message::Text(text) => {
                let reply = serde_json::from_str(&text)
                    .map_err(|_| Failure::Local("Protocolo incompatible".into()))?;
                return match reply {
                    Reply::Error { message } => Err(Failure::Local(message)),
                    data => Ok(data),
                };
            }
            Message::Close(Some(frame)) if u16::from(frame.code) == 4001 => {
                return Err(Failure::Auth)
            }
            Message::Close(_) => return Err(Failure::Offline),
            Message::Ping(_) => socket.flush().await?,
            _ => {}
        }
    }
}

async fn send(socket: &mut Socket, text: String) -> Result<()> {
    timeout(TIMEOUT, socket.send(Message::Text(text.into())))
        .await
        .map_err(|_| Failure::Offline)??;
    Ok(())
}

async fn response(socket: &mut Socket, refresh: &mut bool) -> Result<Reply> {
    loop {
        let reply = timeout(TIMEOUT, read(socket))
            .await
            .map_err(|_| Failure::Offline)??;
        if matches!(reply, Reply::Changed) {
            *refresh = true;
        } else {
            return Ok(reply);
        }
    }
}

async fn session(socket: &mut Socket, weak: &Weak<NexoCore>, server: &str) -> Result<()> {
    let wake = client(weak)?.cloud.wake.clone();
    let released = client(weak)?.cloud.released.clone();
    let mut refresh = true;
    let mut expiry = None;
    loop {
        refresh |= client(weak)?.cloud.refresh.swap(false, Ordering::AcqRel);
        client(weak)?.cloud.report("syncing", "Sincronizando…");
        if refresh {
            refresh = false;
            let since = client(weak)?.cursor(server)?;
            send(socket, json!({"type":"pull","since":since}).to_string()).await?;
            loop {
                match response(socket, &mut refresh).await? {
                    Reply::Item { change } => {
                        while !client(weak)?.receive(&change)? {
                            client(weak)?
                                .cloud
                                .report("waiting", "Actualización pendiente al terminar de editar");
                            released.notified().await;
                        }
                    }
                    Reply::Ready { seq, expires } => {
                        expiry = expires;
                        client(weak)?.checkpoint(seq)?;
                        break;
                    }
                    _ => return Err(Failure::Offline),
                }
            }
        }
        if refresh {
            continue;
        }
        let outbox = client(weak)?.outbox()?;
        let mut issue = outbox.issue;
        for change in outbox.changes {
            let packet = json!({"type":"put","change":change}).to_string();
            if packet.len() > 7_500_000 {
                let title = change.value.as_ref().map_or("Tablero", |v| &v.title);
                issue.get_or_insert_with(|| {
                    format!("«{title}» supera 7,5 MB. Divídelo para sincronizarlo.")
                });
                continue;
            }
            client(weak)?.sending(&change)?;
            send(socket, packet).await?;
            match response(socket, &mut refresh).await? {
                Reply::Ack { id, rev } if id == change.id => {
                    client(weak)?.acknowledge(change, rev)?
                }
                Reply::Stale => {
                    refresh = true;
                    break;
                }
                _ => return Err(Failure::Offline),
            }
            if refresh {
                break;
            }
        }
        if refresh {
            continue;
        }
        if let Some(issue) = issue {
            client(weak)?.cloud.report("error", &issue);
        } else {
            client(weak)?.cloud.report("online", "Sincronizado");
        }
        tokio::select! {
            _=session_end(expiry)=>return Err(Failure::Auth),
            _=wake.notified()=>{},
            incoming=read(socket)=>match incoming?{
                Reply::Changed=>refresh=true,
                _=>return Err(Failure::Offline)
            },
        }
    }
}

// Reflect an expired Access grant in the UI even when both devices are idle.
// No network request is needed. The Worker independently checks every message.
async fn session_end(expiry: Option<u64>) {
    if let Some(epoch) = expiry {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        sleep(Duration::from_secs(epoch).saturating_sub(now)).await;
    } else {
        std::future::pending::<()>().await;
    }
}

#[tokio::test]
async fn expired_grant_signals_the_native_client_without_traffic() {
    timeout(Duration::from_secs(1), session_end(Some(1)))
        .await
        .unwrap();
    let future = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 30;
    assert!(
        timeout(Duration::from_millis(10), session_end(Some(future)))
            .await
            .is_err()
    );
}

async fn connect(cred: &Credential) -> Result<Socket> {
    let url = format!("{}/sync", cred.server.replacen("https://", "wss://", 1));
    let mut req = url.into_client_request()?;
    let authorization = format!("Bearer {}", cred.token)
        .parse()
        .map_err(|_| Failure::Auth)?;
    req.headers_mut().insert("Authorization", authorization);
    let (socket, _) = timeout(TIMEOUT, connect_async(req))
        .await
        .map_err(|_| Failure::Offline)??;
    Ok(socket)
}

pub(super) async fn run(weak: Weak<NexoCore>, cred: Credential, mut remember: bool) {
    let mut wait = 2;
    loop {
        let result: Result<()> = async {
            let mut socket = connect(&cred).await?;
            if remember {
                let core = client(&weak)?;
                let json = serde_json::to_string(&cred).map_err(|_| Failure::Auth)?;
                vault(&core.data_dir())?.set_password(&json).map_err(|_| {
                    Failure::Local("No se pudo guardar el acceso en el llavero".into())
                })?;
                *core.cloud.pending.lock().unwrap() = None;
                remember = false;
            }
            wait = 2;
            session(&mut socket, &weak, &cred.server).await
        }
        .await;
        let Some(core) = weak.upgrade() else {
            return;
        };
        let wake = core.cloud.wake.clone();
        match result {
            Err(Failure::Auth) => {
                core.cloud.report(
                    "auth",
                    "Autoriza este equipo con tu correo y confirma la vinculación.",
                );
                return;
            }
            Err(Failure::Local(message)) => {
                core.cloud.report("error", &message);
                drop(core);
                wake.notified().await;
            }
            Err(Failure::Offline) => {
                core.cloud
                    .report("offline", "Sin conexión. Cambios guardados en este equipo.");
                drop(core);
                tokio::select! {
                    _ = sleep(Duration::from_secs(wait)) => {},
                    _ = wake.notified() => {},
                }
                wait = (wait * 2).min(120);
            }
            _ => return,
        }
    }
}

#[cfg(test)]
pub(super) async fn local_session(socket: &mut Socket, core: &Arc<NexoCore>) {
    session(socket, &Arc::downgrade(core), "https://test.example")
        .await
        .unwrap();
}
