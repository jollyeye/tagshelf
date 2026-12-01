// TagShelf 3: the native window around tagshelf-core.
// No console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tagshelf_core::server::Shell;
use tagshelf_core::{call_instance, Options, Started};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, DragDropEvent, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};

/// Lets the core open windows (it runs on other threads; windows are made on the main thread).
struct TauriShell {
    app: OnceLock<AppHandle>,
}

impl Shell for TauriShell {
    fn open_window(&self, url: &str) {
        if let Some(app) = self.app.get() {
            let (a, u) = (app.clone(), url.to_string());
            let _ = app.run_on_main_thread(move || show_main(&a, &u));
        }
    }
    fn open_popup(&self, url: &str) {
        if let Some(app) = self.app.get() {
            let (a, u) = (app.clone(), url.to_string());
            let _ = app.run_on_main_thread(move || show_popup(&a, &u));
        }
    }
    fn native_drag(&self) -> bool {
        cfg!(windows)
    }
    fn custom_frame(&self) -> bool {
        true
    }
    /// Another window with its own tabs.
    fn new_window(&self, url: &str) -> bool {
        let Some(app) = self.app.get() else { return false };
        let (a, u) = (app.clone(), url.to_string());
        let _ = app.run_on_main_thread(move || {
            let n = NEXT_WINDOW.fetch_add(1, Ordering::SeqCst);
            build_window(&a, &format!("w{n}"), &u, 1300.0, 850.0);
        });
        true
    }
    /// The page draws the title bar (tabs and window buttons): it asks for these.
    fn window_do(&self, label: &str, action: &str, arg: &str) {
        let Some(app) = self.app.get() else { return };
        let (a, l, act, arg) = (app.clone(), label.to_string(), action.to_string(), arg.to_string());
        let _ = app.run_on_main_thread(move || {
            let Some(w) = a.get_webview_window(&l) else { return };
            match act.as_str() {
                "minimize" => {
                    let _ = w.minimize();
                }
                "maximize" => {
                    if w.is_maximized().unwrap_or(false) {
                        let _ = w.unmaximize();
                    } else {
                        let _ = w.maximize();
                    }
                }
                "close" => {
                    let _ = w.close();
                }
                "drag" => {
                    let _ = w.start_dragging();
                }
                "title" => {
                    let _ = w.set_title(&arg);
                }
                "focus" => {
                    let _ = w.set_focus();
                }
                // "<size>:<base64 RGBA>": the active tab's icon, for the taskbar and Alt+Tab
                "icon" => {
                    if let Some((n, data)) = arg.split_once(':') {
                        let n: u32 = n.parse().unwrap_or(0);
                        if let Some(px) = b64_decode(data) {
                            if n > 0 && n <= 256 && px.len() == (n * n * 4) as usize {
                                let _ = w.set_icon(tauri::image::Image::new_owned(px, n, n));
                            }
                        }
                    }
                }
                _ => {}
            }
        });
    }
    /// A real Windows drag (to Explorer, the desktop, a browser...): runs on the window's thread while
    /// the mouse button is held.
    fn start_drag(&self, paths: Vec<String>) {
        if let Some(app) = self.app.get() {
            let _ = app.run_on_main_thread(move || {
                tagshelf_core::platform::start_drag(&paths);
            });
        }
    }
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let b: Vec<u8> = s.bytes().filter(|c| *c != b'=' && !c.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(b.len() * 3 / 4);
    for chunk in b.chunks(4) {
        let mut acc = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            acc |= val(*c)? << (18 - 6 * i);
        }
        let bytes = [(acc >> 16) as u8, (acc >> 8) as u8, acc as u8];
        out.extend_from_slice(&bytes[..chunk.len().saturating_sub(1)]);
    }
    Some(out)
}

/// A JavaScript string literal.
fn js_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Files dragged over / dropped on the main window (from Explorer, or TagShelf's own drag): the page
/// gets their paths and the mouse position, and moves or copies them into the folder under the mouse.
fn forward_drag(window: &tauri::Window, ev: &DragDropEvent) {
    if window.label() == "popup" {
        return;
    }
    let Some(wv) = window.app_handle().get_webview_window(window.label()) else { return };
    let scale = window.scale_factor().unwrap_or(1.0);
    let list = |paths: &Vec<std::path::PathBuf>| format!("[{}]", paths.iter().map(|p| js_str(&p.to_string_lossy())).collect::<Vec<_>>().join(","));
    let js = match ev {
        DragDropEvent::Enter { paths, position } => format!("window.tsNativeDrag&&tsNativeDrag('over',{},{},{})", list(paths), position.x / scale, position.y / scale),
        DragDropEvent::Over { position } => format!("window.tsNativeDrag&&tsNativeDrag('over',null,{},{})", position.x / scale, position.y / scale),
        DragDropEvent::Drop { paths, position } => format!("window.tsNativeDrag&&tsNativeDrag('drop',{},{},{})", list(paths), position.x / scale, position.y / scale),
        DragDropEvent::Leave => "window.tsNativeDrag&&tsNativeDrag('leave',null,0,0)".to_string(),
        _ => return,
    };
    let _ = wv.eval(&js);
}

static NEXT_WINDOW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(2);

fn show_main(app: &AppHandle, url: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    build_window(app, "main", url, 1500.0, 920.0);
}

/// A TagShelf window: no Windows title bar (the page shows its tabs and the window buttons there);
/// the page learns its window's name from `w=`. Windows drag and drop stays on: files dropped here
/// arrive with their paths (forward_drag).
fn build_window(app: &AppHandle, label: &str, url: &str, w: f64, h: f64) {
    let full = format!("{url}&w={label}");
    let Ok(u) = full.parse() else { return };
    let _ = WebviewWindowBuilder::new(app, label, WebviewUrl::External(u))
        .title("TagShelf")
        .inner_size(w, h)
        .min_inner_size(900.0, 560.0)
        .decorations(false)
        .focused(true)
        .build();
}

fn show_popup(app: &AppHandle, url: &str) {
    if let Some(w) = app.get_webview_window("popup") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    let Ok(u) = url.parse() else { return };
    let _ = WebviewWindowBuilder::new(app, "popup", WebviewUrl::External(u))
        .title("TagShelf - new downloads")
        .inner_size(640.0, 860.0)
        .min_inner_size(480.0, 560.0)
        .focused(true)
        .disable_drag_drop_handler()
        .build();
}

fn main() {
    let mut data_dir = None;
    let mut background = false;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].trim_start_matches('-');
        match a.split_once('=') {
            Some(("data", v)) => data_dir = Some(v.to_string()),
            _ if a == "data" => {
                i += 1;
                data_dir = args.get(i).cloned();
            }
            _ if a == "background" => background = true,
            _ => {}
        }
        i += 1;
    }

    let shell = Arc::new(TauriShell { app: OnceLock::new() });
    let srv = match tagshelf_core::start(Options { data_dir, port: 47821, background }, shell.clone()) {
        Ok(Started::Running(s)) => s,
        Ok(Started::Existing(inst)) => {
            // already running (maybe only in the tray): bring its window up and leave
            if !background {
                call_instance(&inst, "POST", "/api/show", Duration::from_secs(3));
            }
            return;
        }
        Err(e) => {
            eprintln!("TagShelf could not start: {e}");
            std::process::exit(1);
        }
    };

    let url = srv.url();
    let srv_exit = srv.clone();
    let srv_keep = srv.clone();
    let app = tauri::Builder::default()
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(ev) = event {
                forward_drag(window, ev);
            }
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            let _ = shell.app.set(handle.clone());

            // notification-area icon: click = open, right-click = menu
            let open = MenuItem::with_id(app, "open", "Open TagShelf", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Quit TagShelf", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &sep, &quit])?;
            let (u1, u2, s1) = (url.clone(), url.clone(), srv.clone());
            let mut tray = TrayIconBuilder::with_id("tray")
                .tooltip("TagShelf - click to open, right-click for the menu")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, ev| match ev.id().as_ref() {
                    "open" => show_main(app, &u1),
                    "quit" => s1.request_quit(),
                    _ => {}
                })
                .on_tray_icon_event(move |tray, ev| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                        show_main(tray.app_handle(), &u2);
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            if !background {
                show_main(&handle, &url);
            }

            // "Quit TagShelf" (from the window, the tray or a second start with --quit)
            let s2 = srv.clone();
            std::thread::spawn(move || {
                while !s2.quit.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(200));
                }
                handle.exit(0);
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("TagShelf could not start its window");

    app.run(move |_app, event| match event {
        // the last window was closed: keep running in the tray if catching downloads is on
        RunEvent::ExitRequested { api, code: None, .. } => {
            if srv_keep.background_mode() {
                api.prevent_exit();
            }
        }
        RunEvent::Exit => tagshelf_core::shutdown(&srv_exit),
        _ => {}
    });
}
