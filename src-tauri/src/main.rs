// mindcap-v2/src-tauri/src/main.rs
//
// This is the core application entry point.
// We declare our isolated modules here. Worker agents will fill them in.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use axum::{extract::State, Json};
use std::sync::{Arc, Mutex};
use tauri::Manager;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tokio::sync::Mutex as AsyncMutex;

// Module Declarations (Worker agents will implement these files)
mod audio;
mod chunker;
mod commands;
mod context_engine;
mod demo;
mod diarization;
mod dictation;
mod downloader;
mod extractor;
mod import;
mod inference;
mod journal_store;
mod ledger;
mod llm;
#[cfg(windows)]
mod meeting_detector;
mod memory;
pub mod model_manager;
pub mod model_registry;
mod recovery;
mod segmenter;
mod scheduler;
mod session_store;
mod storage;
mod stt;
mod sysinfo;
mod tray;
mod usage;

#[derive(serde::Deserialize)]
pub struct SyncNoteRequest {
    text: String,
}

async fn sync_note_handler(
    State(app): State<tauri::AppHandle>,
    Json(payload): Json<SyncNoteRequest>,
) -> &'static str {
    let id = uuid::Uuid::new_v4().to_string();
    let state = app.state::<AppState>();
    let store = state.store.lock().unwrap();
    if store.create(&id, "Mobile Dictation", "Dictation").is_ok() {
        let _ = store.update_notes(&id, &payload.text);
    }
    "ok"
}

/// The global application state holds long-lived concurrency handles.
/// We use `Arc<Mutex<T>>` so we can share it safely with Tokio's async threads.
pub struct AppState {
    pub is_recording: AsyncMutex<bool>,
    pub current_session_id: AsyncMutex<Option<String>>,
    pub recording_start_time: AsyncMutex<Option<f64>>,
    pub store: Mutex<session_store::SessionStore>,
    pub audio_engine: AsyncMutex<Option<audio::AudioEngine>>,
    pub stream_transcriber: AsyncMutex<Option<stt::StreamingSttEngine>>,
    pub is_dictating: AsyncMutex<bool>,
    pub dictation_engine: AsyncMutex<Option<dictation::DictationEngine>>,
    /// JoinHandle for the audio→STT bridge task. Await before creating new recognizer.
    pub bridge_handle: AsyncMutex<Option<tokio::task::JoinHandle<()>>>,
    /// JoinHandle for the live STT blocking thread. Await before creating new recognizer.
    pub live_stt_handle: AsyncMutex<Option<tokio::task::JoinHandle<()>>>,
    pub accumulated_transcript: Arc<AsyncMutex<Vec<String>>>,
    pub ledger_enabled: AsyncMutex<bool>,
    pub ledger_handle: AsyncMutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    pub meeting_context_enabled: AsyncMutex<bool>,
    pub meeting_context_handle: AsyncMutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    pub llm_model: AsyncMutex<Option<std::sync::Arc<crate::llm::LlamaShared>>>,
    pub semantic_embedder: std::sync::Arc<
        tauri::async_runtime::Mutex<Option<crate::memory::embedder::SemanticEmbedder>>,
    >,
}

fn setup_logging(app_data: &std::path::Path) {
    let log_dir = app_data.join("logs");
    let _ = std::fs::create_dir_all(&log_dir);
    let log_file = log_dir.join("mindcap_v2.log");

    let result = fern::Dispatch::new()
        .format(|out, message, record| {
            out.finish(format_args!(
                "[{}][{}][{}] {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                record.level(),
                record.target(),
                message
            ))
        })
        .level(log::LevelFilter::Info)
        .chain(std::io::stdout())
        .chain(fern::log_file(&log_file).expect("Failed to open log file"))
        .apply();

    if let Err(e) = result {
        eprintln!("Failed to initialize logger: {}", e);
    }
}

fn main() {
    let app_data = storage::app_data_dir().expect("Failed to initialize app data directory");

    setup_logging(&app_data);
    log::info!("MindCap v2 starting…");

    let mut conn =
        memory::db::init_db(&app_data).expect("Failed to initialize Unified Memory Engine db");
    if let Err(e) = memory::migrate::run_migration(&mut conn, &app_data) {
        log::error!("Failed to run database migration: {}", e);
    }
    if std::env::var("MINDCAP_DEMO_MODE").as_deref() == Ok("1") {
        demo::seed_demo_profile(&mut conn, &app_data)
            .expect("Failed to seed isolated MindCap demo profile");
    }
    drop(conn);

    let store = session_store::SessionStore::new(app_data.clone())
        .expect("Failed to initialize session store wrapper");

    let initial_ledger_enabled = {
        let mut enabled = false;
        let config_path = storage::config_path(&app_data);
        if let Ok(c) = std::fs::read_to_string(&config_path) {
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&c) {
                if let Some(ledger) = json.get("ledger") {
                    enabled = ledger
                        .get("enabled")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                }
            }
        }
        enabled
    };
    log::info!("Ledger initial enabled state: {}", initial_ledger_enabled);

    // 2. Initialize our shared concurrent state
    let state = AppState {
        is_recording: AsyncMutex::new(false),
        current_session_id: AsyncMutex::new(None),
        recording_start_time: AsyncMutex::new(None),
        store: Mutex::new(store),
        audio_engine: AsyncMutex::new(None),
        stream_transcriber: AsyncMutex::new(None),
        is_dictating: AsyncMutex::new(false),
        dictation_engine: AsyncMutex::new(None),
        bridge_handle: AsyncMutex::new(None),
        live_stt_handle: AsyncMutex::new(None),
        accumulated_transcript: Arc::new(AsyncMutex::new(Vec::new())),
        ledger_enabled: AsyncMutex::new(initial_ledger_enabled),
        ledger_handle: AsyncMutex::new(None),
        meeting_context_enabled: AsyncMutex::new(false),
        meeting_context_handle: AsyncMutex::new(None),
        llm_model: AsyncMutex::new(None),
        semantic_embedder: std::sync::Arc::new(tauri::async_runtime::Mutex::new(None)),
    };

    // 3. Build the Tauri application
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            commands::get_runtime_info,
            commands::get_all_sessions,
            commands::get_session,
            commands::get_session_detail,
            commands::get_known_speakers,
            commands::delete_session,
            commands::update_session,
            commands::start_recording,
            commands::stop_recording,
            commands::get_active_recording,
            commands::close_meeting_toast,
            commands::open_desktop_folder,
            commands::search_sessions,
            commands::add_label,
            commands::remove_label,
            commands::get_all_labels,
            commands::update_user_note,
            commands::get_config,
            commands::save_config,
            commands::retro_transcribe,
            commands::export_notes,
            commands::generate_notes,
            commands::generate_rough_notes,
            commands::refine_notes,
            commands::chat_ask,
            commands::get_usage_status,
            commands::get_model_tiers,
            commands::set_model_tier,
            commands::import_file,
            commands::run_crash_recovery,
            commands::is_lite,
            commands::rename_speaker,
            commands::merge_speakers,
            commands::get_speaker_profiles,
            commands::get_available_models,
            commands::get_active_llm_status,
            commands::get_available_lenses,
            commands::set_active_lens,
            commands::confirm_speaker_labels,
            sysinfo::get_hardware_profile,
            downloader::download_model,
            tray::update_tray_state,
            commands::get_journal,
            commands::save_journal,
            commands::append_block_to_today,
            commands::list_journal_dates,
            commands::generate_slides,
            commands::get_slides,
            commands::export_slides_html,
            commands::catch_me_up,
            commands::clear_ledger_data,
            commands::get_ledger_context,
            commands::get_ledger_status,
            commands::set_ledger_enabled,
            commands::capture_ledger_now,
            commands::get_ledger_timeline,
            commands::get_meeting_context_status,
            commands::set_meeting_context_enabled,
            commands::get_people,
            commands::get_person_detail,
            commands::update_action_item_status,
            commands::update_person_notes,
            commands::extract_session_entities,
            commands::search_global,
            commands::search_semantic,
            commands::test_embedder,
        ])
        .setup(move |app| {
            log::info!("MindCap v2 backend initialized.");

            // In dev mode, sync .gguf files from workspace Models/ folder into AppData
            #[cfg(debug_assertions)]
            {
                if let Ok(exe_path) = std::env::current_exe() {
                    // Walk up from target/debug/mindcap.exe to workspace root
                    let mut workspace_root = exe_path.clone();
                    for _ in 0..4 { workspace_root.pop(); }
                    let dev_models_dir = workspace_root.join("Models");
                    if dev_models_dir.exists() {
                        match crate::storage::sync_dev_models(&dev_models_dir, &app_data) {
                            Ok(0) => log::info!("Dev Models/ folder checked — all models already synced."),
                            Ok(n) => log::info!("Synced {} new model(s) from dev Models/ folder.", n),
                            Err(e) => log::warn!("Failed to sync dev models: {}", e),
                        }
                    }
                }
            }

            {
                let app_handle = app.handle().clone();
                let local_app_data = app_data.clone();
                tauri::async_runtime::spawn(async move {
                    let state = app_handle.state::<AppState>();
                    log::info!("Eagerly loading LLM for Pro tier...");
                    if let Err(e) = crate::llm::LlmEngine::ensure_loaded(&state, &local_app_data, 0.1).await {
                        log::error!("Failed to eager load LLM: {}", e);
                    }

                    // Load semantic embedder (all-MiniLM-L6-v2)
                    log::info!("Loading semantic embedder...");
                    match crate::memory::embedder::SemanticEmbedder::new(&local_app_data) {
                        Ok(embedder) => {
                            let mut guard = state.semantic_embedder.lock().await;
                            *guard = Some(embedder);
                            log::info!("Semantic embedder loaded successfully.");
                        }
                        Err(e) => {
                            log::warn!("Semantic embedder not available: {}. Vector search disabled.", e);
                        }
                    }
                });
            }

            // Start Local Sync Server
            let app_for_axum = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let router = axum::Router::new()
                    .route("/api/sync-note", axum::routing::post(sync_note_handler))
                    .with_state(app_for_axum);

                // Loopback only: the endpoint has no authentication.
                if let Ok(listener) = tokio::net::TcpListener::bind("127.0.0.1:3000").await {
                    log::info!("Local Sync Server listening on 127.0.0.1:3000");
                    let _ = axum::serve(listener, router).await;
                }
            });

            // Setup system tray
            if let Err(e) = tray::setup(app.handle()) {
                log::error!("Failed to setup system tray: {}", e);
            }

            #[cfg(windows)]
            meeting_detector::start_detector(app.handle().clone());

            ledger::poller::start_ledger_poller(app.handle().clone(), 10);

            // Register global shortcuts
            let app_handle = app.handle().clone();
            let global_shortcut = app.handle().global_shortcut();

            // Ctrl+Alt+Shift+R for start/stop recording toggle
            if let Ok(shortcut) = "Ctrl+Alt+Shift+R".parse::<Shortcut>() {
                let app_for_recording = app_handle.clone();
                let _ = global_shortcut.on_shortcut(shortcut, move |_app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        let app_clone = app_for_recording.clone();
                        tauri::async_runtime::spawn(async move {
                            let state = app_clone.state::<AppState>();
                            let is_recording = *state.is_recording.lock().await;

                            if is_recording {
                                let _ = commands::stop_recording(app_clone.clone(), state.clone()).await;
                            } else {
                                match commands::start_recording(app_clone.clone(), true, state.clone()).await {
                                    Ok(_) => {
                                        let _ = commands::send_notification(&app_clone, "MindCap: Recording started", "Live transcription is now active");
                                    }
                                    Err(e) => {
                                        log::error!("Failed to start recording from hotkey: {}", e);
                                    }
                                }
                            }
                        });
                    }
                });
            }

            // Ctrl+Alt+Shift+D to focus dashboard
            if let Ok(shortcut) = "Ctrl+Alt+Shift+D".parse::<Shortcut>() {
                let _ = global_shortcut.on_shortcut(shortcut, move |app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                });
            }

            // Ctrl+Alt+Shift+V for Global Dictation Mode
            let app_data_for_dictation = app_data.clone();
            if let Ok(shortcut) = "Ctrl+Alt+Shift+V".parse::<Shortcut>() {
                let app_for_dictation = app_handle.clone();
                let _ = global_shortcut.on_shortcut(shortcut, move |_app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        log::info!("Dictation hotkey (Ctrl+Alt+Shift+V) pressed!");
                        let app_clone = app_for_dictation.clone();
                        let app_data_clone = app_data_for_dictation.clone();

                        tauri::async_runtime::spawn(async move {
                            let state = app_clone.state::<AppState>();
                            let mut is_dict = state.is_dictating.lock().await;

                            // Don't dictate if currently recording a meeting
                            if *state.is_recording.lock().await {
                                log::info!("Dictation blocked: meeting recording in progress");
                                return;
                            }

                            if *is_dict {
                                // Stop dictating
                                log::info!("Stopping dictation...");
                                *is_dict = false;
                                let mut engine = state.dictation_engine.lock().await;
                                if let Some(mut e) = engine.take() {
                                    let _ = commands::send_notification(&app_clone, "MindCap Dictation", "Processing...");
                                    if let Err(err) = e.stop_and_process(&app_clone, &app_data_clone) {
                                        log::error!("Dictation stop error: {}", err);
                                    }
                                }
                            } else {
                                // Start dictating
                                log::info!("Starting dictation...");
                                *is_dict = true;
                                let mut engine = dictation::DictationEngine::new();
                                if let Err(err) = engine.start(&app_data_clone) {
                                    log::error!("Failed to start dictation: {}", err);
                                    *is_dict = false;
                                } else {
                                    let _ = commands::send_notification(&app_clone, "MindCap Dictation", "Listening... Press Ctrl+Alt+Shift+V to stop.");
                                    let mut global_engine = state.dictation_engine.lock().await;
                                    *global_engine = Some(engine);
                                    log::info!("Dictation engine started successfully");
                                }
                            }
                        });
                    }
                });
            }

            log::info!("Global shortcuts registered: Ctrl+Alt+Shift+R (record toggle), Ctrl+Alt+Shift+D (focus), Ctrl+Alt+Shift+V (dictate)");

            // Run crash recovery scan for orphaned recordings
            if let Ok(data) = storage::app_data_dir() {
                if let Ok(store) = session_store::SessionStore::new(data.clone()) {
                    let recovered = recovery::scan_recordings_for_crashes(&data, &store, app.handle());
                    if !recovered.is_empty() {
                        log::info!("Crash recovery: {} sessions recovered", recovered.len());
                    }
                }
            }

            Ok(())
        })
        .on_window_event(|window, event| if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            if window.label() == "main" {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
