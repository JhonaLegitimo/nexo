use std::{
    sync::{
        atomic::{AtomicU8, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, WebviewWindow,
};
use windows::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    },
    System::Com::{CoCreateInstance, CLSCTX_ALL},
    UI::{
        Shell::{IVirtualDesktopManager, VirtualDesktopManager},
        WindowsAndMessaging::{GetCursorPos, GetForegroundWindow},
    },
};

// Tauri cannot pin a window to all desktops on Windows. Bring only our panel
// to the desktop of the current foreground window, without switching desktops.
fn follow_desktop(window: &WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else { return };
    // Runs on Tauri's COM-initialized main thread. The HWNDs are borrowed.
    unsafe {
        let manager: windows::core::Result<IVirtualDesktopManager> =
            CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL);
        let Ok(manager) = manager else { return };
        if manager
            .IsWindowOnCurrentVirtualDesktop(hwnd)
            .is_ok_and(|b| !b.as_bool())
        {
            if let Ok(desktop) = manager.GetWindowDesktopId(GetForegroundWindow()) {
                let _ = manager.MoveWindowToDesktop(hwnd, &desktop);
            }
        }
    }
}

pub fn show(app: &AppHandle, toggle: bool) {
    let Some(panel) = app.get_webview_window("main") else {
        return;
    };
    if toggle
        && panel.is_visible().unwrap_or(false)
        && panel.is_focused().unwrap_or(false)
        && !panel.is_minimized().unwrap_or(false)
    {
        hide(&panel);
        return;
    }
    follow_desktop(&panel);
    let _ = panel.unminimize();
    let _ = panel.show();
    let _ = panel.set_focus();
    let _ = panel.emit("panel-show", ());
}

pub fn hide(panel: &WebviewWindow) {
    let _ = panel.emit("panel-hide", ());
    let _ = panel.hide();
}

pub fn tray(app: &AppHandle) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "panel", "Abrir Nexo", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Ajustes…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Salir de Nexo", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &settings, &quit])?;
    TrayIconBuilder::new()
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("Nexo")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "panel" => show(app, false),
            "settings" => {
                show(app, false);
                let _ = app.emit("settings", ());
            }
            "quit" => {
                let _ = app.emit("exit-request", ());
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(w) = app.get_webview_window("main").filter(|w| {
                    w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false)
                }) {
                    hide(&w);
                } else {
                    show(app, false);
                }
            }
        })
        .build(app)?;
    Ok(())
}

fn at_corner(which: u8) -> Option<(HMONITOR, RECT)> {
    if which == 0 {
        return None;
    }
    let mut point = POINT::default();
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // Stack allocations outlive these synchronous Win32 calls.
    let monitor;
    unsafe {
        if GetCursorPos(&mut point).is_err() {
            return None;
        }
        monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
    }
    let r = info.rcMonitor;
    let x = if which == 1 || which == 3 {
        point.x - r.left
    } else {
        r.right - 1 - point.x
    };
    let y = if which <= 2 {
        point.y - r.top
    } else {
        r.bottom - 1 - point.y
    };
    ((0..=4).contains(&x) && (0..=4).contains(&y)).then_some((monitor, r))
}

pub fn corner_watcher(app: AppHandle, corner: Arc<AtomicU8>) {
    std::thread::spawn(move || {
        let mut entered = None;
        let mut fired = false;
        let mut preview = None;
        let mut location = None;
        let mut closing = false;
        loop {
            let which = corner.load(Ordering::Relaxed);
            let interval = if which == 0 {
                700
            } else if entered.is_some() {
                25
            } else {
                100
            };
            std::thread::sleep(Duration::from_millis(interval));
            let Some((monitor, area)) = at_corner(which) else {
                entered = None;
                preview = None;
                fired = false;
                location = None;
                continue;
            };
            if location != Some((which, monitor)) {
                location = Some((which, monitor));
                entered = Some(Instant::now());
                preview = None;
                fired = false;
                closing = app.get_webview_window("main").is_some_and(|w| {
                    w.is_visible().unwrap_or(false)
                        && !w.is_minimized().unwrap_or(false)
                        && w.is_focused().unwrap_or(false)
                });
            }
            if fired {
                continue;
            }
            let elapsed = entered
                .get_or_insert_with(Instant::now)
                .elapsed()
                .as_millis();
            if elapsed >= if closing { 150 } else { 1500 } {
                fired = true;
                preview = None;
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || show(&handle, closing));
            } else if !closing && elapsed >= 200 {
                if preview.is_none() {
                    preview = crate::preview::Preview::new(which, monitor, area);
                }
                if let Some(view) = &mut preview {
                    view.draw((elapsed - 200) as f32 / 1300.);
                }
            }
        }
    });
}
