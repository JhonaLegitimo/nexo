//! Pruebas de la API que usa la interfaz, contra una carpeta temporal.

use std::fs;
use std::sync::Arc;

use nexo_core::{NexoCore, Op};

fn open() -> (tempfile::TempDir, Arc<NexoCore>) {
    let dir = tempfile::tempdir().unwrap();
    let core = NexoCore::new(dir.path().display().to_string()).unwrap();
    (dir, core)
}

fn add(core: &NexoCore, board: &str, x: f64, text: &str) -> String {
    let op = Op::AddCard { x, y: 0.0, width: 0.0, height: 0.0, text: text.into(), color: None };
    core.apply(board.into(), op, None).unwrap().created[0].clone()
}

#[test]
fn first_launch_has_an_inbox() {
    let (dir, core) = open();
    let boards = core.list_boards().unwrap();
    assert_eq!(boards.len(), 1);
    assert_eq!(boards[0].title, "Bandeja");
    assert!(dir.path().join("Bandeja.canvas").is_file());
}

#[test]
fn edits_are_saved_as_json_canvas() {
    let (dir, core) = open();
    let a = add(&core, "Bandeja", 0.0, "Acción principal");
    let b = add(&core, "Bandeja", 400.0, "Siguiente paso");
    core.apply("Bandeja".into(), Op::Connect { from: a.clone(), to: b.clone(), label: None }, None)
        .unwrap();
    assert!(core.has_unsaved());
    let reports = core.flush();
    assert_eq!(reports.len(), 1);
    assert!(reports[0].saved);
    assert!(!core.has_unsaved());

    let raw: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.path().join("Bandeja.canvas")).unwrap()).unwrap();
    assert_eq!(raw["nodes"][0]["type"], "text");
    assert_eq!(raw["nodes"][0]["text"], "Acción principal");
    assert_eq!(raw["edges"][0]["fromNode"], a.as_str());
    assert_eq!(raw["edges"][0]["toNode"], b.as_str());
    assert_eq!(raw["edges"][0]["fromSide"], "right");

    // Otro proceso que abre la carpeta ve lo mismo.
    let again = NexoCore::new(dir.path().display().to_string()).unwrap();
    let snap = again.open_board("Bandeja".into()).unwrap();
    assert_eq!(snap.cards.len(), 2);
    assert_eq!(snap.arrows.len(), 1);
}

#[test]
fn obsidian_fields_survive_an_edit() {
    let (dir, core) = open();
    fs::write(
        dir.path().join("Obsidian.canvas"),
        r##"{"nodes":[{"id":"g","type":"group","x":0,"y":0,"width":500,"height":300,"label":"Fase","background":"fondo.png"},{"id":"f","type":"file","file":"Plan.md","subpath":"#Meta","x":20,"y":40,"width":200,"height":100}],"edges":[],"metadata":{"frontmatter":{"tags":["x"]}}}"##,
    )
    .unwrap();
    add(&core, "Obsidian", 600.0, "nueva");
    core.flush();
    let raw: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.path().join("Obsidian.canvas")).unwrap()).unwrap();
    assert_eq!(raw["nodes"][0]["background"], "fondo.png");
    assert_eq!(raw["nodes"][1]["subpath"], "#Meta");
    assert_eq!(raw["metadata"]["frontmatter"]["tags"][0], "x");
    assert_eq!(raw["nodes"].as_array().unwrap().len(), 3);
}

#[test]
fn outside_changes_create_a_conflict_copy() {
    let (dir, core) = open();
    core.open_board("Bandeja".into()).unwrap();
    add(&core, "Bandeja", 0.0, "mi versión");
    // Otra app escribe el archivo mientras tanto.
    fs::write(dir.path().join("Bandeja.canvas"), r#"{"nodes":[],"edges":[],"otra":"app"}"#).unwrap();
    let reports = core.flush();
    let copy = reports[0].conflict_copy.clone().expect("debe haber copia de conflicto");
    assert!(copy.starts_with("Bandeja (conflicto "));
    let theirs = fs::read_to_string(dir.path().join("Bandeja.canvas")).unwrap();
    assert!(theirs.contains("otra"));
    let mine = core.open_board(copy).unwrap();
    assert_eq!(mine.cards[0].text, "mi versión");
    // Al volver a abrir la Bandeja se ve la versión de disco.
    assert!(core.open_board("Bandeja".into()).unwrap().cards.is_empty());
}

#[test]
fn background_write_defers_conflict_without_discarding_new_edits() {
    let (dir, core) = open();
    let id = add(&core, "Bandeja", 0., "Primera");
    let original = dir.path().join("Bandeja.canvas");
    fs::write(&original, r#"{"nodes":[],"externo":true}"#).unwrap();
    assert!(!core.save_pending());
    assert!(core.has_unsaved());
    let op = Op::SetText { id, text: "Última".into() };
    core.apply("Bandeja".into(), op, None).unwrap();
    let copy = core.flush().pop().unwrap().conflict_copy.unwrap();
    assert!(fs::read_to_string(original).unwrap().contains("externo"));
    assert_eq!(core.open_board(copy).unwrap().cards[0].text, "Última");
    assert_eq!(core.list_boards().unwrap().len(), 2);
}

#[test]
fn refresh_picks_up_outside_changes_when_clean() {
    let (dir, core) = open();
    core.open_board("Bandeja".into()).unwrap();
    assert!(core.refresh_from_disk("Bandeja".into()).unwrap().is_none());
    fs::write(
        dir.path().join("Bandeja.canvas"),
        r#"{"nodes":[{"id":"x","type":"text","text":"desde Obsidian","x":0,"y":0,"width":200,"height":60}],"edges":[]}"#,
    )
    .unwrap();
    let snap = core.refresh_from_disk("Bandeja".into()).unwrap().expect("cambió");
    assert_eq!(snap.cards[0].text, "desde Obsidian");
}

#[test]
fn search_ignores_accents_and_case() {
    let (_dir, core) = open();
    core.create_board("Proyecto Ñandú".into()).unwrap();
    add(&core, "Proyecto Ñandú", 0.0, "Revisar la ACCIÓN de mañana");
    add(&core, "Bandeja", 0.0, "nada que ver");
    core.flush();
    core.close_board("Proyecto Ñandú".into());

    let hits = core.search("accion manana".into(), 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].board, "Proyecto Ñandú");
    assert!(hits[0].snippet.contains("ACCIÓN"));

    let titles = core.search("nandu".into(), 10);
    assert_eq!(titles[0].card, None);
    assert!(core.search("   ".into(), 10).is_empty());
}

#[test]
fn limited_search_keeps_titles_first_and_sees_live_edits() {
    let (_dir, core) = open();
    core.create_board("Mi acción".into()).unwrap();
    let a = add(&core, "Bandeja", 0.0, "Acción primera");
    let b = add(&core, "Bandeja", 400.0, "Acción segunda");
    core.close_board("Bandeja".into());

    let title = core.search("accion".into(), 1);
    assert_eq!(title.len(), 1);
    assert_eq!(title[0].board, "Mi acción");
    assert_eq!(title[0].card, None);
    let cached = core.search("accion".into(), 2);
    assert_eq!(cached.len(), 2);
    assert_eq!(cached[1].card.as_ref(), Some(&a));
    core.apply("Bandeja".into(), Op::SetText { id: a, text: "Otro texto".into() }, None).unwrap();
    let live = core.search("accion".into(), 2);
    assert_eq!(live.len(), 2);
    assert_eq!(live[1].card.as_ref(), Some(&b));
}

#[test]
fn trimming_releases_read_only_boards_and_keeps_history_and_pending_changes() {
    let (dir, core) = open();
    core.open_board("Bandeja".into()).unwrap();
    core.create_board("Guardado".into()).unwrap();
    add(&core, "Guardado", 0.0, "Paso deshacible");
    core.flush();
    core.create_board("Pendiente".into()).unwrap();
    add(&core, "Pendiente", 0.0, "Aún sin guardar");
    core.trim_memory();
    assert!(core.has_unsaved());
    assert!(core.can_undo("Guardado".into()));
    assert_eq!(core.open_board("Pendiente".into()).unwrap().cards[0].text, "Aún sin guardar");
    fs::write(
        dir.path().join("Bandeja.canvas"),
        r#"{"nodes":[{"id":"n","type":"text","text":"Actualizado"}]}"#,
    ).unwrap();
    assert_eq!(core.open_board("Bandeja".into()).unwrap().cards[0].text, "Actualizado");
}

#[test]
fn rename_and_trash_boards() {
    let (dir, core) = open();
    let info = core.create_board("Ideas sueltas".into()).unwrap();
    add(&core, &info.id, 0.0, "algo");
    let renamed = core.rename_board(info.id.clone(), "Ideas / 2027".into()).unwrap();
    assert_eq!(renamed.title, "Ideas - 2027");
    // Lo que no se había guardado se guardó antes de renombrar.
    let snap = core.open_board(renamed.id.clone()).unwrap();
    assert_eq!(snap.cards.len(), 1);
    core.trash_board(renamed.id.clone()).unwrap();
    assert!(dir.path().join(".papelera/Ideas - 2027.canvas").is_file());
    assert!(core.list_boards().unwrap().iter().all(|b| b.id != renamed.id));
}

#[test]
fn undo_through_the_api() {
    let (_dir, core) = open();
    let a = add(&core, "Bandeja", 0.0, "A");
    core.apply("Bandeja".into(), Op::AddConnected { from: a, text: "B".into() }, None).unwrap();
    assert!(core.can_undo("Bandeja".into()));
    let d = core.undo("Bandeja".into()).unwrap().unwrap();
    assert_eq!(d.removed_cards.len(), 1);
    assert_eq!(d.removed_arrows.len(), 1);
    assert!(core.can_redo("Bandeja".into()));
    let d = core.redo("Bandeja".into()).unwrap().unwrap();
    assert_eq!(d.cards.len(), 1);
    assert_eq!(d.arrows.len(), 1);
}
