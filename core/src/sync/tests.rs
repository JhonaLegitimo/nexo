use super::*;
use crate::Op;
use files::Change;
use tempfile::TempDir;

#[tokio::test]
#[ignore = "npm run integration desde cloudflare/ inicia un Worker y dos sesiones locales"]
async fn miniflare_bridge() {
    use tokio::time::{sleep, Duration};
    use tokio_tungstenite::{connect_async, tungstenite::client::IntoClientRequest};
    async fn attach(app: Arc<NexoCore>, key: &str) -> tokio::task::JoinHandle<()> {
        let port = std::env::var("NEXO_TEST_PORT")
            .unwrap()
            .parse::<u16>()
            .unwrap();
        let mut req = format!("ws://127.0.0.1:{port}/sync")
            .into_client_request()
            .unwrap();
        let token = std::env::var(key).unwrap();
        req.headers_mut()
            .insert("Authorization", format!("Bearer {token}").parse().unwrap());
        let (mut web, _) = connect_async(req).await.unwrap();
        tokio::spawn(async move { transport::local_session(&mut web, &app).await })
    }
    async fn until(f: impl Fn() -> bool) {
        for _ in 0..300 {
            if f() {
                return;
            }
            sleep(Duration::from_millis(20)).await;
        }
        panic!("Se agotó el tiempo de sincronización");
    }
    let (_first, a) = new();
    let (_second, b) = new();
    let id = add(&a, "Enlace de prueba");
    let client_a = attach(a.clone(), "NEXO_TEST_A").await;
    until(|| a.sync_status().phase == "online").await;
    let client_b = attach(b.clone(), "NEXO_TEST_B").await;
    until(|| texts(&b, INBOX) == ["Enlace de prueba"]).await;
    b.apply(
        INBOX.into(),
        Op::Cut {
            expected: [(id, "Enlace de prueba".into())].into(),
        },
        None,
    )
    .unwrap();
    b.flush();
    until(|| texts(&a, INBOX).is_empty()).await;
    let one = add(&a, "1");
    let two = add(&a, "2");
    until(|| texts(&b, INBOX) == ["1", "2"]).await;
    client_b.abort();
    let _ = client_b.await;
    edit(&b, &two, "dos");
    edit(&a, &one, "uno");
    until(|| a.pending().unwrap().is_empty()).await;
    let client_b = attach(b.clone(), "NEXO_TEST_B").await;
    until(|| texts(&a, INBOX) == ["uno", "dos"] && texts(&b, INBOX) == ["uno", "dos"]).await;
    a.rename_board(INBOX.into(), "Compartido".into()).unwrap();
    until(|| {
        b.list_boards()
            .unwrap()
            .iter()
            .any(|b| b.id == "Compartido")
    })
    .await;
    assert_eq!(texts(&b, "Compartido"), ["uno", "dos"]);
    b.trash_board("Compartido".into()).unwrap();
    until(|| a.list_boards().unwrap().is_empty()).await;
    assert!(!client_a.is_finished() && !client_b.is_finished());
    client_a.abort();
    client_b.abort();
}

const SERVER: &str = "https://test.example";
const INBOX: &str = "Bandeja";
fn new() -> (TempDir, Arc<NexoCore>) {
    let dir = tempfile::tempdir().unwrap();
    let app = NexoCore::new(dir.path().display().to_string()).unwrap();
    (dir, app)
}
fn add(app: &NexoCore, text: &str) -> String {
    let result = app
        .apply(
            INBOX.into(),
            Op::AddCard {
                x: 10.,
                y: 20.,
                width: 260.,
                height: 100.,
                text: text.into(),
                color: None,
            },
            None,
        )
        .unwrap();
    assert!(app.save_pending());
    result.created[0].clone()
}
fn edit(app: &NexoCore, id: &str, text: &str) {
    app.apply(
        INBOX.into(),
        Op::SetText {
            id: id.into(),
            text: text.into(),
        },
        None,
    )
    .unwrap();
    assert!(app.save_pending());
}
fn publish(app: &NexoCore, rev: u64) -> Change {
    let mut changes = app.pending().unwrap();
    assert_eq!(changes.len(), 1);
    let mut c = changes.pop().unwrap();
    app.acknowledge(c.clone(), rev).unwrap();
    c.rev = rev;
    c
}
fn take(app: &NexoCore, change: &Change) {
    assert!(app.receive(change).unwrap());
    app.checkpoint(change.rev).unwrap();
}
fn texts(app: &NexoCore, board: &str) -> Vec<String> {
    app.open_board(board.into())
        .unwrap()
        .cards
        .into_iter()
        .map(|c| c.text)
        .collect()
}

#[test]
fn two_offline_edits_merge_once_after_restart() {
    let (_first, a) = new();
    let (second, b) = new();
    let i = add(&a, "uno");
    let j = add(&a, "dos");
    a.cursor(SERVER).unwrap();
    b.cursor(SERVER).unwrap();
    take(&b, &publish(&a, 1));
    assert!(b.pending().unwrap().is_empty());
    edit(&a, &i, "A");
    edit(&b, &j, "B");
    drop(b);
    let b = NexoCore::new(second.path().display().to_string()).unwrap();
    assert_eq!(b.cursor(SERVER).unwrap(), 1);
    take(&b, &publish(&a, 2));
    assert_eq!(texts(&b, INBOX), ["A", "B"]);
    take(&a, &publish(&b, 3));
    assert_eq!(texts(&a, INBOX), ["A", "B"]);
    assert!(a.pending().unwrap().is_empty());
    assert!(b.pending().unwrap().is_empty());
    assert_eq!(a.sync_status().conflicts, 0);
}

#[test]
fn cut_stops_if_one_of_the_copied_notes_changed() {
    let (_dir, app) = new();
    let i = add(&app, "original");
    let j = add(&app, "otra");
    let op = Op::Cut {
        expected: [(i.clone(), "original".into()), (j, "otra".into())].into(),
    };
    edit(&app, &i, "más reciente");
    assert!(app.apply(INBOX.into(), op, None).is_err());
    assert_eq!(texts(&app, INBOX), ["más reciente", "otra"]);
}

#[test]
fn cut_vs_edit_preserves_edited_copy_in_either_order() {
    for cut_on_first in [true, false] {
        let (_first, a) = new();
        let (_second, b) = new();
        let i = add(&a, "origen");
        a.cursor(SERVER).unwrap();
        b.cursor(SERVER).unwrap();
        take(&b, &publish(&a, 1));
        let (cut, other) = if cut_on_first { (&a, &b) } else { (&b, &a) };
        cut.apply(
            INBOX.into(),
            Op::Delete {
                ids: vec![i.clone()],
            },
            None,
        )
        .unwrap();
        cut.flush();
        edit(other, &i, "recuperar");
        let incoming = publish(&a, 2);
        take(&b, &incoming);
        take(&b, &incoming);
        assert!(texts(&b, INBOX).is_empty());
        assert_eq!(b.list_boards().unwrap().len(), 2);
        assert_eq!(texts(&b, "Conflicto 2 · Bandeja"), ["recuperar"]);
        assert_eq!(b.sync_status().conflicts, 1);
    }
}

#[test]
fn rename_trash_and_recreate_are_distinct() {
    let (_first, a) = new();
    let (second, b) = new();
    add(&a, "texto");
    a.cursor(SERVER).unwrap();
    b.cursor(SERVER).unwrap();
    let seed = publish(&a, 1);
    take(&b, &seed);
    a.rename_board(INBOX.into(), "Plan".into()).unwrap();
    let rename = publish(&a, 2);
    assert_eq!(seed.id, rename.id);
    take(&b, &rename);
    assert_eq!(texts(&b, "Plan"), ["texto"]);
    a.trash_board("Plan".into()).unwrap();
    let remove = publish(&a, 3);
    assert!(remove.value.is_none());
    take(&b, &remove);
    assert!(second.path().join(".papelera/Plan.canvas").exists());
    assert!(b.pending().unwrap().is_empty());
    a.create_board("Plan".into()).unwrap();
    assert_ne!(publish(&a, 4).id, seed.id);
}

#[test]
fn first_link_preserves_local_board_and_backup() {
    let (_first, a) = new();
    let (second, b) = new();
    add(&a, "remoto");
    add(&b, "local");
    a.cursor(SERVER).unwrap();
    b.cursor(SERVER).unwrap();
    let remote = publish(&a, 1);
    b.set_editing(true);
    assert!(!b.receive(&remote).unwrap());
    b.set_editing(false);
    take(&b, &remote);
    assert_eq!(texts(&b, INBOX), ["local"]);
    assert_eq!(texts(&b, "Bandeja 2"), ["remoto"]);
    assert!(
        std::fs::read_to_string(second.path().join(".respaldo-inicial/Bandeja.canvas"))
            .unwrap()
            .contains("local")
    );
    assert!(b.cursor("https://another.example").is_err());
}

#[test]
fn edit_in_the_gap_before_ui_reload_is_saved_as_a_conflict() {
    let (_first, a) = new();
    let (_second, b) = new();
    let id = add(&a, "visible");
    a.cursor(SERVER).unwrap();
    b.cursor(SERVER).unwrap();
    take(&b, &publish(&a, 1));
    assert_eq!(texts(&b, INBOX), ["visible"]);
    edit(&a, &id, "remoto");
    take(&b, &publish(&a, 2));
    // The UI still shows the previous version.
    assert!(b
        .apply(
            INBOX.into(),
            Op::Cut {
                expected: [(id.clone(), "visible".into())].into()
            },
            None
        )
        .is_err());
    b.set_editing(true);
    b.apply(
        INBOX.into(),
        Op::SetText {
            id,
            text: "local".into(),
        },
        None,
    )
    .unwrap();
    assert!(!b.save_pending());
    let saved = b.flush().pop().unwrap();
    b.set_editing(false);
    assert!(saved.saved);
    assert_eq!(texts(&b, INBOX), ["remoto"]);
    assert_eq!(texts(&b, &saved.conflict_copy.unwrap()), ["local"]);
}

#[test]
fn simultaneous_different_inboxes_converge_without_rename_loops() {
    let (_first, a) = new();
    let (_second, b) = new();
    add(&a, "primera");
    add(&b, "segunda");
    a.cursor(SERVER).unwrap();
    b.cursor(SERVER).unwrap();
    let first = publish(&a, 1);
    let second = publish(&b, 2);
    assert_ne!(first.id, second.id);
    take(&b, &first);
    take(&a, &second);
    let mut revision = 2;
    for _ in 0..5 {
        for (source, dest) in [(&a, &b), (&b, &a)] {
            let Some(mut next) = source.pending().unwrap().into_iter().next() else {
                continue;
            };
            revision += 1;
            source.acknowledge(next.clone(), revision).unwrap();
            next.rev = revision;
            take(dest, &next);
        }
    }
    for c in [a, b] {
        assert!(c.pending().unwrap().is_empty());
        assert_eq!(c.list_boards().unwrap().len(), 2);
        assert_eq!(texts(&c, INBOX), ["primera"]);
        assert_eq!(texts(&c, "Bandeja 2"), ["segunda"]);
    }
}

#[test]
fn simultaneous_first_link_and_last_deletion_survive_restart() {
    let (_first, a) = new();
    let (second, b) = new();
    a.cursor(SERVER).unwrap();
    b.cursor(SERVER).unwrap();
    let seed = a.pending().unwrap().pop().unwrap();
    let same = b.pending().unwrap().pop().unwrap();
    assert_eq!(seed.id, same.id);
    b.sending(&same).unwrap();
    take(&b, &publish(&a, 1));
    assert!(b.pending().unwrap().is_empty());
    assert_eq!(b.list_boards().unwrap().len(), 1);
    a.trash_board(INBOX.into()).unwrap();
    take(&b, &publish(&a, 2));
    drop(b);
    let b = NexoCore::new(second.path().display().to_string()).unwrap();
    assert!(b.list_boards().unwrap().is_empty());
    assert!(b.pending().unwrap().is_empty());
    b.create_board(INBOX.into()).unwrap();
    assert_ne!(publish(&b, 3).id, seed.id);
}

#[test]
fn removing_a_file_outside_nexo_does_not_delete_it_on_other_devices() {
    let (_first, a) = new();
    let (second, b) = new();
    let id = add(&a, "a");
    a.cursor(SERVER).unwrap();
    b.cursor(SERVER).unwrap();
    take(&b, &publish(&a, 1));
    std::fs::remove_file(second.path().join("Bandeja.canvas")).unwrap();
    assert!(b.pending().unwrap().is_empty());
    edit(&a, &id, "b");
    take(&b, &publish(&a, 2));
    assert_eq!(texts(&b, INBOX), ["b"]);
    assert!(b.pending().unwrap().is_empty());
}

#[test]
fn imported_notes_without_ids_do_not_trigger_idle_uploads() {
    let (dir, app) = new();
    std::fs::write(
        dir.path().join("Bandeja.canvas"),
        br#"{"nodes":[{"text":"a"},{"text":"b"}]}"#,
    )
    .unwrap();
    app.cursor(SERVER).unwrap();
    publish(&app, 1);
    assert!(app.pending().unwrap().is_empty());
}

#[test]
fn lost_ack_then_more_work_and_restart_is_not_a_conflict() {
    for first_upload in [true, false] {
        let (dir, app) = new();
        let id = add(&app, "a");
        app.cursor(SERVER).unwrap();
        if !first_upload {
            publish(&app, 1);
            edit(&app, &id, "b");
        }
        let mut change = app.pending().unwrap().pop().unwrap();
        app.sending(&change).unwrap();
        change.rev += 1;
        edit(&app, &id, "última");
        drop(app);
        let app = NexoCore::new(dir.path().display().to_string()).unwrap();
        take(&app, &change);
        assert_eq!(texts(&app, INBOX), ["última"]);
        assert_eq!(app.sync_status().conflicts, 0);
        let next = publish(&app, change.rev + 1);
        assert_eq!(next.id, change.id);
        assert_eq!(
            next.value.unwrap().doc.nodes[0].text.as_deref(),
            Some("última")
        );
    }
}

#[test]
fn broken_import_does_not_block_other_boards() {
    let (dir, app) = new();
    add(&app, "guardar");
    std::fs::write(dir.path().join("Otro.canvas"), b"{").unwrap();
    app.cursor(SERVER).unwrap();
    let outbox = app.outbox().unwrap();
    assert_eq!(outbox.changes.len(), 1);
    assert!(outbox.issue.unwrap().contains("Otro"));
    publish(&app, 1);
    std::fs::write(
        dir.path().join("Otro.canvas"),
        br#"{"nodes":[],"edges":[]}"#,
    )
    .unwrap();
    assert!(app.outbox().unwrap().issue.is_none());
    assert_eq!(publish(&app, 2).value.unwrap().title, "Otro");
}

#[test]
fn empty_remote_inbox_adopts_existing_notes_and_keeps_its_id() {
    let (_first, a) = new();
    let (_second, b) = new();
    add(&b, "local");
    a.cursor(SERVER).unwrap();
    b.cursor(SERVER).unwrap();
    let seed = publish(&a, 1);
    take(&b, &seed);
    assert_eq!(b.list_boards().unwrap().len(), 1);
    let update = publish(&b, 2);
    assert_eq!(update.id, seed.id);
    take(&a, &update);
    assert_eq!(texts(&a, INBOX), ["local"]);
}

#[test]
fn two_changes_to_the_same_card_keep_a_recoverable_board() {
    let (_first, a) = new();
    let (_second, b) = new();
    let id = add(&a, "base");
    a.cursor(SERVER).unwrap();
    b.cursor(SERVER).unwrap();
    take(&b, &publish(&a, 1));
    edit(&a, &id, "confirmada");
    edit(&b, &id, "en viaje");
    take(&b, &publish(&a, 2));
    assert_eq!(texts(&b, INBOX), ["confirmada"]);
    assert_eq!(texts(&b, "Conflicto 2 · Bandeja"), ["en viaje"]);
    take(&a, &publish(&b, 3));
    assert_eq!(texts(&a, "Conflicto 2 · Bandeja"), ["en viaje"]);
    assert!(a.pending().unwrap().is_empty());
}

#[test]
fn change_during_request_survives_ack_and_duplicate_delivery() {
    let (_dir, app) = new();
    let id = add(&app, "primera");
    app.cursor(SERVER).unwrap();
    let mut pending = app.pending().unwrap().pop().unwrap();
    edit(&app, &id, "segunda");
    app.acknowledge(pending.clone(), 1).unwrap();
    pending.rev = 1;
    take(&app, &pending);
    assert_eq!(texts(&app, INBOX), ["segunda"]);
    assert_eq!(
        publish(&app, 2).value.unwrap().doc.nodes[0].text.as_deref(),
        Some("segunda")
    );
}

#[tokio::test]
async fn socket_handshake_no_echo_and_reconnect_on_stale() {
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{json, Value};
    use tokio_tungstenite::{accept_async, connect_async, tungstenite::Message};
    let (_dir, core) = new();
    add(&core, "test");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let client = async {
        let (mut socket, _) = connect_async(format!("ws://{addr}")).await.unwrap();
        transport::local_session(&mut socket, &core).await
    };
    let peer = async {
        let (stream, _) = listener.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        macro_rules! read {
            () => {
                serde_json::from_str::<Value>(
                    &ws.next().await.unwrap().unwrap().into_text().unwrap(),
                )
                .unwrap()
            };
        }
        macro_rules! send {
            ($v:expr) => {
                ws.send(Message::Text($v.to_string().into())).await.unwrap()
            };
        }
        assert_eq!(read!(), json!({"type":"pull","since":0}));
        send!(json!({"type":"ready","seq":0}));
        let put = read!();
        assert_eq!(put["type"], "put");
        send!(json!({"type":"stale"}));
        assert_eq!(read!()["type"], "pull");
        let mut change = put["change"].clone();
        change["rev"] = 1.into();
        send!(json!({"type":"item","change":change}));
        send!(json!({"type":"ready","seq":1}));
        send!(json!({"type":"changed"}));
        assert_eq!(read!(), json!({"type":"pull","since":1}));
        send!(json!({"type":"ready","seq":1}));
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(80), ws.next())
                .await
                .is_err()
        );
        assert_eq!(core.sync_status().phase, "online");
        assert!(core.pending().unwrap().is_empty());
        core.scan_for_changes();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(80), ws.next())
                .await
                .is_err()
        );
        core.sync_now();
        assert_eq!(read!(), json!({"type":"pull","since":1}));
        send!(json!({"type":"ready","seq":1}));
    };
    tokio::select! {
        _=client=>panic!("client exited early"),
        _=peer=>{},
        _=tokio::time::sleep(std::time::Duration::from_secs(4))=>panic!("timeout")
    }
}

#[test]
fn login_has_no_password_or_redirect() {
    let c = Credential::new("https://sync.example/").unwrap();
    assert!(!c.request().url.contains(&c.token));
    assert_eq!(c.request().fingerprint.len(), 8);
    for bad in [
        "http://example.org",
        "https://a@b.org",
        "https://example.org/path",
        "https://example.org?x=1",
    ] {
        assert!(origin(bad).is_err());
    }
}
