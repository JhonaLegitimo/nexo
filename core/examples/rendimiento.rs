//! Mide la API que usa AppKit con un tablero temporal, sin tocar las notas del usuario.
//! cargo run --release -p nexo-core --example rendimiento

use std::time::Instant;

use nexo_core::{HeightFit, NexoCore, Op};

fn measure(name: &str, times: usize, mut run: impl FnMut()) {
    run();
    let mut samples = [0.0; 7];
    for sample in &mut samples {
        let start = Instant::now();
        for _ in 0..times {
            run();
        }
        *sample = start.elapsed().as_secs_f64() * 1e6 / times as f64;
    }
    samples.sort_by(f64::total_cmp);
    println!("{name:<30} {:>10.2} µs", samples[samples.len() / 2]);
}

fn main() {
    let dir = tempfile::tempdir().unwrap();
    let core = NexoCore::new(dir.path().display().to_string()).unwrap();
    let board = "Bandeja";
    let list = "- Acción principal\n".to_owned() + &"\t- Revisar la acción de mañana\n".repeat(9);
    let paste = Op::PasteList {
        text: list.repeat(200),
        x: 0.0,
        y: 0.0,
    };
    let delta = core.apply(board.into(), paste, None).unwrap();
    println!(
        "{} tarjetas, {} flechas. Mediana por operación.",
        delta.cards.len(),
        delta.arrows.len()
    );
    let id = delta.created.last().unwrap().clone();
    drop(delta);
    let mut i = 0;
    measure("Editar texto", 40, || {
        i += 1;
        let op = Op::SetText {
            id: id.clone(),
            text: format!("Acción {i}"),
        };
        core.apply(board.into(), op, Some("texto".into())).unwrap();
    });
    measure("Mover una tarjeta", 40, || {
        let op = Op::Move {
            ids: vec![id.clone()],
            dx: 1.0,
            dy: 1.0,
        };
        core.apply(board.into(), op, Some("mover".into())).unwrap();
    });
    let mut height = 60.0;
    measure("Ajustar una altura", 40, || {
        height = 140.0 - height;
        core.fit_heights(
            board.into(),
            vec![HeightFit {
                id: id.clone(),
                height,
            }],
        )
        .unwrap();
    });
    measure("Deshacer y rehacer", 40, || {
        core.undo(board.into()).unwrap().unwrap();
        core.redo(board.into()).unwrap().unwrap();
    });
    measure("Buscar 80 coincidencias", 20, || {
        assert_eq!(core.search("accion".into(), 80).len(), 80);
    });
    measure("Buscar sin coincidencias", 20, || {
        assert!(core.search("desconocido".into(), 80).is_empty());
    });
    measure("Añadir una tarjeta", 40, || {
        let op = Op::AddCard {
            x: 0.0,
            y: 0.0,
            width: 260.0,
            height: 40.0,
            text: "Idea".into(),
            color: None,
        };
        core.apply(board.into(), op, None).unwrap();
    });
}
