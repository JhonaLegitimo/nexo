#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod panel;
mod preview;
use nexo_core::{NexoCore, Op};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc, Mutex,
    },
};
use tauri::{AppHandle, Manager, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

#[derive(Serialize, Deserialize, Clone)]
struct Preferences {
    folder: String,
    shortcut: String,
    corner: u8,
}
struct Desktop {
    core: Arc<NexoCore>,
    settings: Preferences,
    path: PathBuf,
    corner: Arc<AtomicU8>,
    notice: String,
}
type Shared = Mutex<Desktop>;
type Result<T> = std::result::Result<T, String>;
fn msg(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Desktop {
    fn open(app: &AppHandle) -> Result<Self> {
        let config = match option_env!("NEXO_TEST_PROFILE") {
            Some(test) => PathBuf::from(test),
            None => app.path().app_config_dir().map_err(msg)?,
        };
        std::fs::create_dir_all(&config).map_err(msg)?;
        let path = config.join("panel.json");
        let settings: Preferences = if path.exists() {
            serde_json::from_slice(&std::fs::read(&path).map_err(msg)?).map_err(msg)?
        } else {
            Preferences {
                folder: option_env!("NEXO_TEST_PROFILE")
                    .map(PathBuf::from)
                    .unwrap_or(app.path().home_dir().map_err(msg)?)
                    .join("Nexo")
                    .display()
                    .to_string(),
                shortcut: "Ctrl+Alt+N".into(),
                corner: 4,
            }
        };
        let core = NexoCore::new(settings.folder.clone()).map_err(msg)?;
        let mut notice = String::new();
        if app
            .global_shortcut()
            .register(settings.shortcut.as_str())
            .is_err()
        {
            notice = "El atajo está ocupado. Elige otro en Ajustes.".into();
        }
        if let Err(e) = core.clone().resume_sync() {
            notice = e.to_string();
        }
        let corner = Arc::new(AtomicU8::new(settings.corner));
        panel::corner_watcher(app.clone(), corner.clone());
        Ok(Self {
            core,
            settings,
            path,
            corner,
            notice,
        })
    }
    fn save(&self) -> Result<()> {
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&self.settings).map_err(msg)?).map_err(msg)?;
        std::fs::rename(tmp, &self.path).map_err(msg)
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Action {
    Init,
    List,
    Open {
        board: String,
    },
    Create {
        title: String,
    },
    Rename {
        board: String,
        title: String,
    },
    Trash {
        board: String,
    },
    Apply {
        board: String,
        op: Op,
        group: Option<String>,
    },
    Undo {
        board: String,
    },
    Redo {
        board: String,
    },
    Flush,
    Search {
        query: String,
    },
    Editing {
        active: bool,
    },
    Options {
        shortcut: String,
        corner: u8,
    },
    Folder,
    Reveal {
        trash: bool,
    },
    Link {
        server: String,
    },
    Confirm,
    Disconnect,
    Sync,
    Scan,
    Status,
    Quit,
    Hide,
    OpenLink {
        url: String,
    },
    RevealFile {
        file: String,
    },
}

fn valid(board: String) -> Result<String> {
    if board.is_empty() || board.starts_with('.') || board.contains(['/', '\\', ':', '\0']) {
        Err("Nombre de tablero no válido".into())
    } else {
        Ok(board)
    }
}

fn dispatch(app: AppHandle, action: Action) -> Result<Value> {
    use Action::*;
    let state = app.state::<Shared>();
    let core = state.lock().unwrap().core.clone();
    Ok(match action {
        Init => {
            let mut d = state.lock().unwrap();
            json!({"settings":d.settings,"notice":std::mem::take(&mut d.notice),"sync":core.sync_status()})
        }
        List => json!(core.list_boards().map_err(msg)?),
        Open { board } => {
            let name = valid(board)?;
            core.refresh_from_disk(name.clone()).map_err(msg)?;
            json!(core.open_board(name).map_err(msg)?)
        }
        Create { title } => json!(core.create_board(title).map_err(msg)?),
        Rename { board, title } => json!(core.rename_board(valid(board)?, title).map_err(msg)?),
        Trash { board } => {
            core.trash_board(valid(board)?).map_err(msg)?;
            Value::Null
        }
        Apply { board, op, group } => json!(core.apply(valid(board)?, op, group).map_err(msg)?),
        Undo { board } => json!(core.undo(valid(board)?).map_err(msg)?),
        Redo { board } => json!(core.redo(valid(board)?).map_err(msg)?),
        Flush => json!(core.flush()),
        Editing { active } => {
            core.set_editing(active);
            Value::Null
        }
        Search { query } => json!(core.search(query, 80)),
        Options { shortcut, corner } => {
            if corner > 4 || !shortcut.contains('+') {
                return Err("Atajo o esquina no válidos".into());
            }
            let mut d = state.lock().unwrap();
            let old = d.settings.shortcut.clone();
            if old != shortcut || !app.global_shortcut().is_registered(shortcut.as_str()) {
                app.global_shortcut()
                    .register(shortcut.as_str())
                    .map_err(|_| "El atajo no está disponible. Elige otro.")?;
                if old != shortcut {
                    let _ = app.global_shortcut().unregister(old.as_str());
                }
            }
            d.settings.shortcut = shortcut;
            d.settings.corner = corner;
            d.corner.store(corner, Ordering::Relaxed);
            d.save()?;
            json!(d.settings)
        }
        Folder => {
            let Some(folder) = app
                .dialog()
                .file()
                .set_directory(core.data_dir())
                .blocking_pick_folder()
            else {
                return Ok(Value::Null);
            };
            let folder = folder.into_path().map_err(msg)?.display().to_string();
            if folder == core.data_dir() {
                return Ok(Value::Null);
            }
            if let Some(err) = core.flush().into_iter().find_map(|r| r.error) {
                return Err(err);
            }
            let next = NexoCore::new(folder.clone()).map_err(msg)?;
            let mut d = state.lock().unwrap();
            let old = std::mem::replace(&mut d.settings.folder, folder);
            if let Err(error) = d.save() {
                d.settings.folder = old;
                return Err(error);
            }
            d.core = next.clone();
            if let Err(e) = next.resume_sync() {
                d.notice = e.to_string();
            }
            json!(d.settings)
        }
        Reveal { trash } => {
            let mut path = PathBuf::from(core.data_dir());
            if trash {
                path.push(".papelera");
                std::fs::create_dir_all(&path).map_err(msg)?;
            }
            open::that_detached(path).map_err(msg)?;
            Value::Null
        }
        RevealFile { file } => {
            let base = std::fs::canonicalize(core.data_dir()).map_err(msg)?;
            let path = base.join(file).canonicalize().map_err(msg)?;
            if !path.starts_with(&base) || !path.is_file() {
                return Err("El archivo no está disponible en esta carpeta".into());
            }
            std::process::Command::new("explorer.exe")
                .arg("/select,")
                .arg(path)
                .spawn()
                .map_err(msg)?;
            Value::Null
        }
        OpenLink { url } => {
            if !url.starts_with("https://") && !url.starts_with("http://") {
                return Err("Solo se admiten enlaces web".into());
            }
            open::that_detached(url).map_err(msg)?;
            Value::Null
        }
        Link { server } => {
            let link = core.prepare_link(server).map_err(msg)?;
            open::that_detached(link.url).map_err(msg)?;
            json!(link.fingerprint)
        }
        Confirm => {
            core.confirm_link().map_err(msg)?;
            Value::Null
        }
        Disconnect => {
            core.disconnect_sync().map_err(msg)?;
            Value::Null
        }
        Status => json!(core.sync_status()),
        Scan => {
            core.scan_for_changes();
            Value::Null
        }
        Sync => {
            core.sync_now();
            Value::Null
        }
        Quit | Hide => {
            if let Some(err) = core.flush().into_iter().find_map(|r| r.error) {
                return Err(err);
            }
            core.trim_memory();
            if matches!(action, Quit) {
                app.exit(0);
            } else if let Some(panel) = app.get_webview_window("main") {
                panel::hide(&panel);
            }
            Value::Null
        }
    })
}

#[tauri::command]
async fn request(app: AppHandle, action: Action) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || dispatch(app, action))
        .await
        .map_err(msg)?
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            panel::show(app, false)
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .arg("--hidden")
                .build(),
        )
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _, event| {
                    if event.state == ShortcutState::Pressed {
                        panel::show(app, true);
                    }
                })
                .build(),
        )
        .setup(|app| {
            let state = Desktop::open(app.handle()).map_err(std::io::Error::other)?;
            app.manage(Mutex::new(state));
            panel::tray(app.handle())?;
            if !std::env::args().any(|a| a == "--hidden") {
                panel::show(app.handle(), false);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if let Some(panel) = window.get_webview_window("main") {
                    panel::hide(&panel);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![request])
        .run(tauri::generate_context!())
        .expect("No se pudo iniciar Nexo");
}
