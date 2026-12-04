//! The argos window: a client of argosd. It keeps one connection to the background process and
//! passes what the page asks and what the sessions send; it never owns a session.

#[cfg(target_os = "linux")]
pub mod appimage;
pub mod client;
pub mod commands;
#[cfg(windows)]
mod contas;
pub mod drops;
pub mod duckos;
#[cfg(target_os = "macos")]
pub mod install;
pub mod menu;
pub mod picture;

use std::sync::{Arc, Mutex, OnceLock};

use argos_core::install::{Heard, Item, Update, this_build};
use commands::Hub;
use serde_json::{Value, json};
use tauri::menu::MenuItem;
use tauri::{AppHandle, Emitter, Manager, Wry};

/// A `show` from the background process (`argosd show`, from the Hoje or the Janus island): the
/// window comes to the front before the page chooses the session.
fn front(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// The page hears a drop from here, with staged files already copied.
pub const DROPPED_EVENT: &str = "argos://dropped";

fn dragged(window: &tauri::Window, drag: &tauri::DragDropEvent, home: &std::path::Path) {
    use argos_core::drop::{Received, log_line};
    let now = drops::seconds(std::time::SystemTime::now());
    match drag {
        tauri::DragDropEvent::Enter { paths, .. } => {
            let seen = Received {
                files: paths.len(),
                ..Received::default()
            };
            drops::note(home, &log_line(now, "enter", Some(seen)));
        }
        tauri::DragDropEvent::Drop { paths, .. } => {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let (paste, got) = drops::receive(paths, home, &std::env::temp_dir(), stamp);
            drops::note(home, &log_line(now, "drop", Some(got)));
            let _ = window.emit(DROPPED_EVENT, paste);
        }
        tauri::DragDropEvent::Leave => drops::note(home, &log_line(now, "leave", None)),
        _ => {}
    }
}

/// Starts argosd from beside this program, detached (the `--argosd` of the Run key, on Windows).
#[cfg(windows)]
pub fn start_argosd() {
    client::kickstart();
}

/// The window's `--contas` on Windows: the accounts proxy, when it lies beside the window and this
/// account has its queue (`contas`).
#[cfg(windows)]
pub fn start_proxy() {
    contas::start();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // The socket by the background process's own rule: `ARGOS_HOME`, or `~/.argos`.
    let paths = argosd::Paths::from_env().expect("argos precisa de HOME");
    let sock = argosd::socket_path(&paths.home);
    let hub = Arc::new(Hub::default());
    let events = Arc::clone(&hub);
    let app: Arc<OnceLock<AppHandle>> = Arc::new(OnceLock::new());
    let shown = Arc::clone(&app);
    let installed = paths.home == paths.user_home.join(".argos");
    // A packaged window installs what is missing before it looks for argosd (plan of the Mac
    // installer, part 3); a window with no argosd inside, or on another ARGOS_HOME, does nothing.
    #[cfg(target_os = "macos")]
    let (packaged, said, place) = if installed {
        let launched = install::first_launch(&paths.user_home);
        (launched.packaged, launched.said, launched.place)
    } else {
        (false, None, argos_core::install::Place::Drag)
    };
    #[cfg(not(target_os = "macos"))]
    let (packaged, said, place): (bool, Option<String>, argos_core::install::Place) =
        (false, None, argos_core::install::Place::Drag);
    let heard = Mutex::new(Heard::new(packaged.then(this_build), said.clone()));
    // The app menu's update item: only in an installed package, on while the update line is.
    let offered = argos_core::install::upgrade_item(packaged, place, Update::Same) != Item::Hidden;
    // And the remove item, right below it: on wherever it shows.
    let removable = argos_core::install::remove_item(packaged, place) != Item::Hidden;
    let upgrade_item: Arc<OnceLock<MenuItem<Wry>>> = Arc::new(OnceLock::new());
    let toggled = Arc::clone(&upgrade_item);
    // Every argosd message passes here, the output of every session included, and each
    // set_enabled waits for the main thread: the menu is asked only for a change.
    let item_state = argos_core::install::ItemState::default();
    // The Sessões item of the pause says what a press does now: it follows each pause message (rare:
    // one after the hello and one at each change). What the last one said is kept for the item found
    // after it, in `setup`.
    #[cfg(target_os = "macos")]
    let pause_item: Arc<OnceLock<MenuItem<Wry>>> = Arc::new(OnceLock::new());
    #[cfg(target_os = "macos")]
    let pause_words = Arc::clone(&pause_item);
    #[cfg(target_os = "macos")]
    let paused = Arc::new(std::sync::atomic::AtomicBool::new(false));
    #[cfg(target_os = "macos")]
    let paused_heard = Arc::clone(&paused);
    if let Some(line) = said {
        events.emit(json!({"kind": "install", "text": line}));
    }
    let emit = move |event: Value| {
        let kind = event
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if kind == "show"
            && let Some(app) = shown.get()
        {
            front(app);
        }
        // The link going takes the pause with it: the next connection's hello says it anew.
        #[cfg(target_os = "macos")]
        if kind == "pause" || kind == "disconnected" {
            let holds = event.get("since").is_some_and(|since| !since.is_null());
            paused_heard.store(holds, std::sync::atomic::Ordering::SeqCst);
            if let Some(item) = pause_words.get() {
                let _ = item.set_text(menu::pause_label(holds));
            }
        }
        // The rail's install line follows the build this connection's argosd says it is.
        let (change, offers) = {
            let mut heard = heard.lock().unwrap_or_else(|e| e.into_inner());
            let change = match kind {
                "connected" => {
                    heard.connected();
                    None
                }
                "build" => {
                    if let Some(build) = event.get("build").and_then(Value::as_str) {
                        heard.build(build);
                    }
                    return;
                }
                "sessions" => {
                    let open = event
                        .get("sessions")
                        .and_then(Value::as_array)
                        .map_or(0, |all| {
                            all.iter()
                                .filter(|s| s.get("open").and_then(Value::as_bool) == Some(true))
                                .count()
                        });
                    heard.sessions(open)
                }
                "disconnected" => heard.disconnected(),
                _ => None,
            };
            (change, heard.offers_update())
        };
        if let Some(item) = toggled.get()
            && item_state.changed(offers)
        {
            let _ = item.set_enabled(offers);
        }
        events.emit(event);
        if let Some(line) = change {
            events.emit(json!({"kind": "install", "text": line}));
        }
    };
    // Only the installed background process is started through launchd; a window on another
    // `ARGOS_HOME` (make dev, with make dev-daemon) waits for its own.
    let supervisor = if installed {
        client::supervise(sock, emit)
    } else {
        client::supervise_with(sock, emit, || {})
    };
    let home = paths.home.clone();
    let swept = home.clone();
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    let user_home = paths.user_home.clone();
    tauri::Builder::default()
        .setup(move |built| {
            let _ = app.set(built.handle().clone());
            drops::sweep(&swept);
            if offered && let Some(item) = menu::add_upgrade(built.handle()) {
                let _ = upgrade_item.set(item);
            }
            if removable {
                let _ = menu::add_remove(built.handle());
            }
            #[cfg(target_os = "macos")]
            if let Some(item) = menu::pause_item(built.handle()) {
                // In place first, so a message from here on sets the words itself.
                let _ = pause_item.set(item.clone());
                let holds = paused.load(std::sync::atomic::Ordering::SeqCst);
                let _ = item.set_text(menu::pause_label(holds));
            }
            Ok(())
        })
        // A drop is received here, before the page: a file the system only staged for the drag
        // is copied at this moment, and the page pastes what `argos://dropped` says.
        .on_window_event(move |window, event| {
            if let tauri::WindowEvent::DragDrop(drag) = event {
                dragged(window, drag, &home);
            }
        })
        .manage(commands::DropHome(paths.home.clone()))
        .plugin(tauri_plugin_dialog::init())
        // Cmd+1…9 and Cmd+N also as menu accelerators: they work with the keyboard in the reading
        // column's duck-os page, whose keys the window's page never sees.
        .menu(menu::build)
        .on_menu_event(move |app, event| {
            let id = event.id().as_ref();
            // His update: only from the native menu, never from the page.
            #[cfg(target_os = "macos")]
            if id == menu::UPGRADE {
                let home = user_home.clone();
                std::thread::spawn(move || install::upgrade(&home));
                return;
            }
            // His removal: the same, and the window quits once argosd is gone.
            #[cfg(target_os = "macos")]
            if id == menu::REMOVE {
                let home = user_home.clone();
                let app = app.clone();
                std::thread::spawn(move || {
                    if install::remove(&home) {
                        app.exit(0);
                    }
                });
                return;
            }
            menu::on_event(app, id);
        })
        .manage(hub)
        .manage(supervisor)
        .invoke_handler(tauri::generate_handler![
            commands::subscribe,
            commands::events,
            commands::request,
            commands::send,
            commands::written,
            commands::duckos_up,
            commands::open_link,
            commands::picture,
            commands::document,
            commands::panorama,
            commands::session_lines,
            commands::note_drop,
            commands::renderer,
            commands::page_stats,
            commands::attention,
            commands::edition
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
