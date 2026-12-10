//! The Tauri shell and the command layer. Every request from the web view
//! arrives here as a typed value, is checked (including that every file it
//! names was picked or dropped by the person in this session), and only then
//! reaches framelark-core. The page itself has no file system, shell or
//! network access.

mod commands;
mod grants;

use framelark_core::engine::Engine;
use framelark_core::log::Logger;
use framelark_core::runner::{CancelToken, Journal};
use framelark_core::store::AppDirs;
use grants::Grants;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use tauri::{Emitter, Manager};

pub struct AppState {
    pub dirs: AppDirs,
    pub logger: Logger,
    pub journal: Journal,
    pub engine: RwLock<Option<Engine>>,
    pub engine_error: RwLock<Option<framelark_core::error::AppError>>,
    pub grants: Mutex<Grants>,
    pub jobs: Mutex<HashMap<String, CancelToken>>,
    pub crashed_last_time: bool,
    pub partials_cleaned: usize,
}

pub type State = Arc<AppState>;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data = app.path().app_data_dir().expect("app data dir");
            let dirs = AppDirs::new(data)?;
            let logger = Logger::new(dirs.logs_dir());
            let crashed = dirs.begin_session();
            // Leftovers from a crash: temp files and half-written exports.
            dirs.clean_temp();
            let journal = Journal::new(dirs.journal_file());
            let cleaned = journal.recover();
            logger.log(&format!("start crashed_last_time={crashed} partials_cleaned={cleaned}"));
            let state: State = Arc::new(AppState {
                dirs,
                logger,
                journal,
                engine: RwLock::new(None),
                engine_error: RwLock::new(None),
                grants: Mutex::new(Grants::default()),
                jobs: Mutex::new(HashMap::new()),
                crashed_last_time: crashed,
                partials_cleaned: cleaned,
            });
            // Our private temp folder can be shown in the page (previews,
            // rendered captions); nothing else until the person picks it.
            let _ = app.asset_protocol_scope().allow_directory(state.dirs.temp_root(), true);
            app.manage(state.clone());

            // Finding encoders takes a second or two: do it off the UI thread
            // so the window is usable at once.
            let resource_dir = app.path().resource_dir().ok();
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                match Engine::locate(resource_dir.as_deref()) {
                    Ok(mut e) => {
                        let _ = e.detect_capabilities();
                        let st = state.dirs.temp_root().join("selftest");
                        e.caps.upscaler_available = framelark_core::upscale::self_test(&e, &st);
                        let _ = std::fs::remove_dir_all(&st);
                        state.logger.log(&format!(
                            "engine ready ffmpeg={} encoders={} ai={}",
                            e.caps.ffmpeg_version,
                            e.caps.video_encoders.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(","),
                            e.caps.upscaler_available
                        ));
                        *state.engine.write().unwrap() = Some(e);
                    }
                    Err(err) => {
                        state.logger.log(&format!("engine missing code={:?}", err.code));
                        *state.engine_error.write().unwrap() = Some(err);
                    }
                }
                let _ = handle.emit("engine-ready", ());
            });
            Ok(())
        })
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) => {
                // Dropped files are granted here, in Rust, from the real OS
                // event; the page cannot fake a drop to gain access.
                let app = window.app_handle().clone();
                let paths = paths.clone();
                std::thread::spawn(move || commands::handle_drop(&app, paths));
            }
            tauri::WindowEvent::Destroyed => {
                if let Some(state) = window.app_handle().try_state::<State>() {
                    for c in state.jobs.lock().unwrap().values() {
                        c.cancel();
                    }
                    state.logger.log("exit");
                    state.dirs.end_session();
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::pick_videos,
            commands::pick_images,
            commands::pick_output_file,
            commands::pick_output_folder,
            commands::probe_granted,
            commands::estimate_job,
            commands::start_job,
            commands::cancel_job,
            commands::save_caption_png,
            commands::preview_proxy,
            commands::thumbnail,
            commands::upscale_targets,
            commands::upscale_preview,
            commands::save_recovery,
            commands::clear_recovery,
            commands::save_project,
            commands::open_project,
            commands::get_settings,
            commands::set_settings,
            commands::clear_logs,
            commands::sticker_paths,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            // Last resort: there is no window to show the error in.
            eprintln!("Framelark could not start: {e}");
            std::process::exit(1);
        });
}
