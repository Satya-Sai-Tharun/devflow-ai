//! The desktop app: the window, and the engine behind it. No rules of its own.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod follow;

use std::sync::Arc;

use devflow_engine::paths::DataDir;
use devflow_engine::{Engine, EngineOptions, Scope};
use tauri::{Manager, RunEvent, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

fn main() {
    let app = commands::register(tauri::Builder::default())
        // Has to be the first plugin. A second start shows the window that runs.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        // Closing pauses what runs, so the user is asked first.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && let Some(engine) = window.try_state::<Arc<Engine>>()
                && let Some(question) = commands::closing_question(engine.working())
            {
                api.prevent_close();
                let asked = window.clone();
                window
                    .dialog()
                    .message(question)
                    .buttons(MessageDialogButtons::OkCancelCustom(
                        "Close".into(),
                        "Keep open".into(),
                    ))
                    .show(move |close| {
                        // `destroy` closes without asking again.
                        if close {
                            let _ = asked.destroy();
                        }
                    });
            }
        })
        .setup(|app| {
            let engine = tauri::async_runtime::block_on(open())?;
            app.manage(engine);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the window could not be opened");
    app.run(|app, event| {
        if let RunEvent::Exit = event
            && let Some(engine) = app.try_state::<Arc<Engine>>()
        {
            // Ends the commands and marks what ran as interrupted.
            tauri::async_runtime::block_on(engine.shutdown());
        }
    });
}

/// The same engine and data as the command line. Its log lasts as long as the app.
async fn open() -> Result<Arc<Engine>, Box<dyn std::error::Error>> {
    let data_dir = DataDir::resolve().map_err(|e| e.message)?;
    let log = devflow_engine::logging::init_logging(&data_dir).map_err(|e| e.message)?;
    std::mem::forget(log);
    let (keys, providers) = devflow_engine::system::keys_and_providers().map_err(|e| e.message)?;
    let engine = Engine::open(EngineOptions {
        data_dir,
        keys,
        providers,
    })
    .await
    .map_err(|e| e.message)?;
    engine.start(Scope::All);
    Ok(engine)
}
