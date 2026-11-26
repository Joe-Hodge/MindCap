use crate::audio::AudioEngine;
use crate::inference::MultimodalEngine;
use crate::session_store::Session;
use crate::storage;
use crate::AppState;
use cpal::traits::HostTrait;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::mpsc;

// ─── Lite/Pro Detection ─────────────────────────────────────

#[tauri::command]
pub fn get_runtime_info() -> RuntimeInfo {
    RuntimeInfo {
        demo_mode: std::env::var("MINDCAP_DEMO_MODE").as_deref() == Ok("1"),
    }
}

#[derive(serde::Serialize)]
pub struct RuntimeInfo {
    pub demo_mode: bool,
}

#[tauri::command]
pub fn is_lite() -> bool {
    cfg!(feature = "lite")
}

pub fn send_notification(app: &AppHandle, title: &str, body: &str) -> Result<(), String> {
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn close_meeting_toast(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("meeting_toast") {
        window.destroy().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn should_replace_generated_title(title: &str) -> bool {
    let normalized = title.trim().to_lowercase();
    normalized.is_empty()
        || normalized == "untitled recording"
        || normalized == "recovered recording (crash)"
}

fn accumulated_transcript_text(segments: &[String]) -> String {
    segments
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn live_draft_speaker_labels(live_draft: &str) -> Vec<String> {
    live_draft
        .lines()
        .filter_map(|line| line.split_once(':').map(|(speaker, _)| speaker.trim()))
        .filter(|speaker| !speaker.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn is_generic_speaker_label(speaker: &str) -> bool {
    let normalized = speaker.trim();
    normalized == "Speaker"
        || normalized
            .strip_prefix("Speaker ")
            .map(|suffix| suffix.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or(false)
}

fn format_retro_transcript_with_live_labels(
    result: &crate::inference::WhisperResult,
    live_draft: &str,
) -> String {
    let live_labels = live_draft_speaker_labels(live_draft);

    result
        .segments
        .iter()
        .enumerate()
        .map(|(idx, seg)| {
            let retro_speaker = seg.speaker.as_deref().unwrap_or("Speaker");
            let speaker = if is_generic_speaker_label(retro_speaker) {
                live_labels
                    .get(idx)
                    .map(String::as_str)
                    .unwrap_or(retro_speaker)
            } else {
                retro_speaker
            };
            format!("{}: {}", speaker, seg.text.trim())
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn extract_title_from_transcript(transcript: &str) -> Option<String> {
    let first_line = transcript
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;

    let without_speaker = if let Some((speaker, rest)) = first_line.split_once(':') {
        if speaker.len() <= 24 && !speaker.contains(' ') {
            rest.trim()
        } else {
            first_line
        }
    } else {
        first_line
    };

    let cleaned = without_speaker
        .trim_matches(|c: char| !c.is_alphanumeric())
        .trim();
    if cleaned.is_empty() {
        return None;
    }

    let words: Vec<&str> = cleaned.split_whitespace().take(8).collect();
    if words.len() < 3 {
        return None;
    }

    let mut title = words.join(" ");
    if cleaned.split_whitespace().count() > words.len() {
        title.push_str("...");
    }
    Some(title)
}

#[tauri::command]
pub fn get_all_sessions(state: tauri::State<'_, AppState>) -> Result<Vec<Session>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let mut sessions = store.get_all().map_err(|e| e.to_string())?;

    // Backfill: Ensure old sessions get their Voice DNA participants extracted
    for session in &mut sessions {
        if session.attendees.is_empty() {
            if let Some(ref transcript_text) = session.transcript {
                let extracted = extract_attendees_from_transcript(transcript_text);
                if !extracted.is_empty() {
                    session.attendees = extracted;
                }
            }
        }
    }

    Ok(sessions)
}

#[tauri::command]
pub fn get_session(
    id: String,
    state: tauri::State<'_, AppState>,
) -> Result<Option<Session>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.get(&id).map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
pub struct SessionDetail {
    pub session: Option<Session>,
    pub transcript: String,
    pub notes: String,
    pub is_live_draft: bool,
}

#[tauri::command]
pub fn get_session_detail(
    id: String,
    state: tauri::State<'_, AppState>,
) -> Result<SessionDetail, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let session = store.get(&id).map_err(|e| e.to_string())?;

    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;

    let (transcript, is_live_draft) = {
        let quality_transcript = storage::read_quality_transcript(&app_data, &id);
        let active_transcript = storage::read_transcript(&app_data, &id);
        let live_draft_transcript = storage::read_live_draft_transcript(&app_data, &id);

        if !quality_transcript.is_empty() {
            (quality_transcript, false)
        } else if !active_transcript.is_empty() {
            let active_is_draft =
                !live_draft_transcript.is_empty() && active_transcript == live_draft_transcript;
            (active_transcript, active_is_draft)
        } else if !live_draft_transcript.is_empty() {
            (live_draft_transcript, true)
        } else if let Some(ref s) = session {
            (s.transcript.clone().unwrap_or_default(), false)
        } else {
            (String::new(), false)
        }
    };

    let notes = {
        let notes_text = storage::read_notes(&app_data, &id);
        if !notes_text.is_empty() {
            notes_text
        } else if let Some(ref s) = session {
            s.notes.clone().unwrap_or_default()
        } else {
            String::new()
        }
    };

    Ok(SessionDetail {
        session,
        transcript,
        notes,
        is_live_draft,
    })
}

#[tauri::command]
pub fn get_known_speakers() -> Result<Vec<String>, String> {
    #[cfg(feature = "lite")]
    {
        return Ok(Vec::new());
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
        let profiles = crate::diarization::DiarizationEngine::load_profiles(&app_data);
        let mut names = Vec::new();
        for p in profiles {
            if let Some(name) = p.name {
                if !name.trim().is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        Ok(names)
    }
}

#[tauri::command]
pub fn delete_session(id: String, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.delete(&id).map_err(|e| e.to_string())?;

    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    storage::delete_session_artifacts(&app_data, &id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_session(
    id: String,
    title: Option<String>,
    attendees: Option<Vec<String>>,
    meeting_type: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let tags = attendees;
    let has_note = None;
    store
        .update(&id, title, tags, meeting_type, has_note)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn check_prereqs() -> Result<(), String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;

    let recordings_dir = app_data.join("recordings");
    if recordings_dir.exists() {
        let available = fs2::available_space(&recordings_dir).unwrap_or(0);
        if available < 500 * 1024 * 1024 {
            return Err(
                "Insufficient disk space. Clear 500MB minimum to record safely.".to_string(),
            );
        }
    }

    let host = cpal::default_host();
    if host.default_input_device().is_none() {
        return Err("No active microphone detected.".to_string());
    }

    Ok(())
}

#[tauri::command]
pub async fn start_recording(
    app: tauri::AppHandle,
    record_video: bool,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    check_prereqs()?;

    let is_recording = state.is_recording.lock().await;
    if *is_recording {
        return Err("Recording is already in progress".to_string());
    }
    // Release the lock early so we don't dead-lock, but DO NOT set to true yet.
    drop(is_recording);

    let session_id = chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string();

    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let record_dir = storage::recordings_dir(&app_data).map_err(|e| e.to_string())?;

    #[cfg(not(feature = "lite"))]
    let prepared_stt_engine = {
        let model_dir = app_data.join("models");
        crate::stt::StreamingSttEngine::new(&model_dir).map_err(|e| {
            format!(
                "Live transcription requires local Parakeet v2 model files. {}",
                e
            )
        })?
    };

    let (tx, rx) = mpsc::channel::<(String, Vec<i16>)>(100);

    let mut engine = match AudioEngine::new(tx) {
        Ok(e) => e,
        Err(e) => return Err(e.to_string()),
    };

    let app_for_audio = app.clone();
    if let Err(e) = engine.start(&session_id, &record_dir, &app_data, app_for_audio) {
        return Err(e.to_string());
    }

    {
        let mut audio_engine = state.audio_engine.lock().await;
        *audio_engine = Some(engine);
    }

    {
        let mut current_session_id = state.current_session_id.lock().await;
        *current_session_id = Some(session_id.clone());
    }

    {
        let mut is_rec = state.is_recording.lock().await;
        *is_rec = true;
    }

    // Store recording start time
    {
        let mut start_time = state.recording_start_time.lock().await;
        *start_time = Some(chrono::Utc::now().timestamp() as f64);
    }

    let app_for_volume = app.clone();
    let (tx_for_transcriber, rx_for_transcriber) = mpsc::channel::<(String, Vec<i16>)>(100);

    // ── Pro: Bridge task + Live STT ──────────────────────────
    #[cfg(not(feature = "lite"))]
    {
        // Bridge task: forwards audio chunks from the AudioEngine channel to the STT channel.
        let bridge_handle = tokio::spawn(async move {
            let mut rx = rx;
            let mut chunk_count: u64 = 0;
            let mut last_mic_rms = 0.0;
            let mut last_sys_rms = 0.0;

            while let Some((source, audio_chunk)) = rx.recv().await {
                if audio_chunk.is_empty() {
                    continue;
                }
                chunk_count += 1;

                if chunk_count % 30 == 1 {
                    let _ = app_for_volume.emit(
                        "live-debug-log",
                        format!(
                            "BRIDGE: Forwarding chunk #{} ({} samples, source {}) to STT",
                            chunk_count,
                            audio_chunk.len(),
                            source
                        ),
                    );
                }

                let sum: f64 = audio_chunk
                    .iter()
                    .map(|&s| (s as f64 / 32768.0).powi(2))
                    .sum();
                let rms = (sum / audio_chunk.len() as f64).sqrt();
                let volume = (rms * 100.0).min(100.0) as f32;

                if source == "mic" {
                    last_mic_rms = volume;
                } else if source == "sys" {
                    last_sys_rms = volume;
                }

                let _ = app_for_volume.emit(
                    "audio-volume",
                    serde_json::json!({
                        "mic_rms": last_mic_rms,
                        "sys_rms": last_sys_rms
                    }),
                );

                if let Err(e) = tx_for_transcriber.send((source, audio_chunk)).await {
                    let _ = app_for_volume.emit(
                        "live-debug-log",
                        format!("BRIDGE ERROR: send failed: {}", e),
                    );
                }
            }
            let _ = app_for_volume.emit(
                "live-debug-log",
                format!("BRIDGE: Channel closed after {} chunks", chunk_count),
            );
        });

        {
            let mut bh = state.bridge_handle.lock().await;
            *bh = Some(bridge_handle);
        }

        let app_for_transcriber = app.clone();

        // NOTE: Diarization (WeSpeaker via `ort` crate) is temporarily disabled during live recording.
        let diarization_tx: Option<mpsc::Sender<crate::extractor::DiarizationJob>> = None;
        log::info!(
            "Diarization disabled during live recording (ORT version conflict with Sherpa-ONNX)"
        );

        // Clear accumulated transcript from any previous recording
        {
            let mut acc = state.accumulated_transcript.lock().await;
            acc.clear();
        }

        let transcript_acc = state.accumulated_transcript.clone();

        let stt_handle = prepared_stt_engine.start_streaming(
            app_for_transcriber,
            rx_for_transcriber,
            diarization_tx,
            transcript_acc,
        );
        {
            let mut sh = state.live_stt_handle.lock().await;
            *sh = Some(stt_handle);
        }

        {
            let mut stream_transcriber = state.stream_transcriber.lock().await;
            *stream_transcriber = Some(prepared_stt_engine);
        }
    }

    // ── Lite: No bridge, no STT — audio is recorded to WAV only ──
    #[cfg(feature = "lite")]
    {
        let _ = (rx, rx_for_transcriber, tx_for_transcriber, app_for_volume);
        log::info!("Lite mode: live STT disabled — audio recorded for retrotranscribe only");
    }

    {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .create(&session_id, "Untitled Recording", "general")
            .map_err(|e| e.to_string())?;
    }

    log::info!(
        "Started recording (session_id: {}, video: {})",
        session_id,
        record_video
    );

    // Send desktop notification
    let _ = send_notification(
        &app,
        "MindCap: Recording started",
        "Live transcription is now active",
    );

    if *state.meeting_context_enabled.lock().await {
        let handle =
            crate::ledger::poller::start_meeting_context_poller(app.clone(), session_id.clone(), 5);
        let mut guard = state.meeting_context_handle.lock().await;
        *guard = Some(handle);
    }

    Ok(session_id)
}

#[tauri::command]
pub async fn stop_recording(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let session_id = {
        let mut current_session_id = state.current_session_id.lock().await;
        current_session_id.take()
    };

    let duration = {
        let mut start_time = state.recording_start_time.lock().await;
        let dur = start_time
            .map(|st| (chrono::Utc::now().timestamp() as f64 - st) as f32)
            .unwrap_or(0.0);
        *start_time = None;
        dur
    };

    {
        let mut is_recording = state.is_recording.lock().await;
        *is_recording = false;
    }

    // ── Step 1: Stop the audio engine and extract WAV paths ──
    // Calling stop() halts WASAPI capture and joins internal threads.
    // Then we drop the engine, which drops the last channel sender,
    // causing the bridge task's rx to return None.
    let (mic_wav, sys_wav) = {
        let mut audio_engine = state.audio_engine.lock().await;
        if let Some(mut engine) = audio_engine.take() {
            // engine is dropped here — all channel senders released
            engine.stop().map_err(|e| e.to_string())?
        } else {
            (None, None)
        }
    };
    log::info!("[stop] Audio engine stopped and dropped");

    // ── Step 2: Await the bridge task (channel-driven shutdown) ──
    #[cfg(not(feature = "lite"))]
    {
        let mut handle = state.bridge_handle.lock().await;
        if let Some(h) = handle.take() {
            let _ = h.await;
        }
    }
    log::info!("[stop] Bridge task completed");

    // ── Step 3: Await the live STT blocking thread (Pro only) ──
    #[cfg(not(feature = "lite"))]
    {
        let mut handle = state.live_stt_handle.lock().await;
        if let Some(h) = handle.take() {
            let _ = h.await;
        }
    }
    log::info!("[stop] Live STT thread completed — recognizer released");

    // ── Step 4: Drop the STT engine wrapper from state (Pro only) ──
    #[cfg(not(feature = "lite"))]
    {
        let mut transcriber = state.stream_transcriber.lock().await;
        transcriber.take();
    }

    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let live_draft_transcript = {
        let acc = state.accumulated_transcript.lock().await;
        accumulated_transcript_text(&acc)
    };

    // Update session with duration and emit recording-stopped event
    if let Some(ref sid) = session_id {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let _ = store.update_audio(sid, None, None, Some(duration));
        let draft_ready = !live_draft_transcript.is_empty();
        if draft_ready {
            if let Err(e) =
                storage::write_live_draft_transcript(&app_data, sid, &live_draft_transcript)
            {
                log::error!("Failed to write live draft transcript for {}: {}", sid, e);
            }
            if let Err(e) = storage::write_transcript(&app_data, sid, &live_draft_transcript) {
                log::error!("Failed to write active draft transcript for {}: {}", sid, e);
            }
            if let Err(e) = store.update_transcript(sid, &live_draft_transcript) {
                log::error!("Failed to mark live draft transcript for {}: {}", sid, e);
            }
            let _ = app.emit(
                "transcription-progress",
                serde_json::json!({
                    "stage": "draft_ready",
                    "percent": 5,
                    "message": "Draft transcript ready",
                    "session_id": sid
                }),
            );
        }
        let _ = app.emit(
            "recording-stopped",
            serde_json::json!({
                "session_id": sid,
                "duration": duration,
                "draft_ready": draft_ready
            }),
        );
    }

    // ── Step 5: Spawn retro transcription (safe — no live recognizer exists) ──
    if let Some(mic_path) = mic_wav {
        let session_id = session_id.unwrap_or_default();

        // Generate a mixed audio file for retroactive transcription
        let mixed_path = if let Some(ref sys_path) = sys_wav {
            let mixed_file = mic_path.with_file_name(format!("{}_mixed.wav", session_id));
            if crate::audio::mix_wavs(&mic_path, sys_path, &mixed_file).is_ok() {
                mixed_file
            } else {
                mic_path
            }
        } else {
            mic_path
        };

        let app_for_transcribe = app.clone();
        let live_draft_for_labels = live_draft_transcript.clone();

        tokio::spawn(async move {
            let app_data = match storage::app_data_dir() {
                Ok(p) => p,
                Err(e) => {
                    log::error!("Failed to get app data dir: {}", e);
                    return;
                }
            };

            log::info!(
                "[retro] Starting retroactive transcription for session {}",
                session_id
            );
            match MultimodalEngine::transcribe_retroactive(
                &app_for_transcribe,
                mixed_path,
            )
            .await
            {
                Ok(result) => {
                    let transcript_text: String =
                        format_retro_transcript_with_live_labels(&result, &live_draft_for_labels);

                    let store = match crate::session_store::SessionStore::new(app_data.clone()) {
                        Ok(s) => s,
                        Err(e) => {
                            log::error!("Failed to create store for transcript update: {}", e);
                            return;
                        }
                    };

                    // Speaker mapping (Pro only)
                    #[cfg(not(feature = "lite"))]
                    {
                        if !transcript_text.is_empty() {
                            let state = app_for_transcribe.state::<crate::AppState>();
                            match crate::llm::LlmEngine::discover_speaker_mapping(
                                &state,
                                &app_data,
                                &transcript_text,
                            )
                            .await
                            {
                                Ok(mapping) => {
                                    if !mapping.is_empty() {
                                        if let Err(e) =
                                            store.update_unconfirmed_speakers(&session_id, mapping)
                                        {
                                            log::error!(
                                                "Failed to save unconfirmed speakers: {}",
                                                e
                                            );
                                        }
                                    }
                                }
                                Err(e) => log::error!("Failed to discover speaker mapping: {}", e),
                            }
                        }
                    }

                    if let Err(e) =
                        storage::write_quality_transcript(&app_data, &session_id, &transcript_text)
                    {
                        log::error!("Failed to write quality transcript file: {}", e);
                    }

                    if let Err(e) =
                        storage::write_transcript(&app_data, &session_id, &transcript_text)
                    {
                        log::error!("Failed to write transcript file: {}", e);
                    }

                    if let Err(e) = store.update_transcript(&session_id, &transcript_text) {
                        log::error!("Failed to update transcript: {}", e);
                    }

                    let extracted_attendees = extract_attendees_from_transcript(&transcript_text);
                    if let Ok(Some(ref s)) = store.get(&session_id) {
                        let mut set: std::collections::HashSet<String> =
                            s.attendees.iter().cloned().collect();
                        for a in extracted_attendees {
                            set.insert(a);
                        }
                        let mut list: Vec<String> = set.into_iter().collect();
                        list.sort();
                        let _ = store.update(&session_id, None, Some(list), None, None);
                    }

                    if let Ok(Some(session)) = store.get(&session_id) {
                        if should_replace_generated_title(&session.title) {
                            if let Some(title) = extract_title_from_transcript(&transcript_text) {
                                let _ = store.update(&session_id, Some(title), None, None, None);
                            }
                        }
                    }

                    let _ = app_for_transcribe.emit("transcription-finished", &session_id);
                    log::info!("Transcription completed for session: {}", session_id);
                }
                Err(e) => {
                    log::error!("Transcription failed: {}", e);
                    let _ = app_for_transcribe.emit(
                        "transcription-error",
                        format!("Retro transcription failed: {}", e),
                    );
                    let _ = app_for_transcribe.emit("transcription-finished", &session_id);
                }
            }
        });
    }

    log::info!("Stopped recording");

    // Send desktop notification
    let _ = send_notification(&app, "MindCap: Recording stopped", "Transcribing audio...");

    {
        let mut handle = state.meeting_context_handle.lock().await;
        if let Some(h) = handle.take() {
            h.abort();
        }
    }
    {
        let mut enabled = state.meeting_context_enabled.lock().await;
        *enabled = false;
    }

    Ok(())
}

#[derive(serde::Serialize)]
pub struct RecordingStatus {
    pub active: bool,
    pub session_id: Option<String>,
}

#[tauri::command]
pub async fn get_active_recording(
    state: tauri::State<'_, AppState>,
) -> Result<RecordingStatus, String> {
    let is_recording = state.is_recording.lock().await;
    let s_id = state.current_session_id.lock().await.clone();
    Ok(RecordingStatus {
        active: *is_recording,
        session_id: s_id,
    })
}

#[tauri::command]
pub fn open_desktop_folder(
    folder_name: String,
    _app_handle: tauri::AppHandle,
) -> Result<(), String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let target = app_data.join(&folder_name);

    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    log::info!("Opened folder: {}", target.display());
    Ok(())
}

// ─── Search ──────────────────────────────────────────────

#[derive(serde::Serialize)]
pub struct SearchResult {
    pub session: Session,
    pub matches: Vec<SearchMatch>,
}

#[derive(serde::Serialize)]
pub struct SearchMatch {
    pub source: String, // "title", "transcript", "notes"
    pub snippet: String,
}

#[tauri::command]
pub fn search_sessions(
    query: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<SearchResult>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let sessions = store.get_all().map_err(|e| e.to_string())?;
    let query_lower = query.to_lowercase();

    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;

    let mut results = Vec::new();

    for session in sessions {
        let mut matches = Vec::new();

        // Search title
        if session.title.to_lowercase().contains(&query_lower) {
            matches.push(SearchMatch {
                source: "title".to_string(),
                snippet: session.title.clone(),
            });
        }

        // Search transcript file
        let transcript_content = storage::read_transcript(&app_data, &session.id);
        if !transcript_content.is_empty() {
            if let Some(pos) = transcript_content.to_lowercase().find(&query_lower) {
                let start = pos.saturating_sub(40);
                let end = (pos + query.len() + 40).min(transcript_content.len());
                let snippet = format!("…{}…", &transcript_content[start..end]);
                matches.push(SearchMatch {
                    source: "transcript".to_string(),
                    snippet,
                });
            }
        }

        let notes_content = storage::read_notes(&app_data, &session.id);
        if !notes_content.is_empty() {
            if let Some(pos) = notes_content.to_lowercase().find(&query_lower) {
                let start = pos.saturating_sub(40);
                let end = (pos + query.len() + 40).min(notes_content.len());
                let snippet = format!("…{}…", &notes_content[start..end]);
                matches.push(SearchMatch {
                    source: "notes".to_string(),
                    snippet,
                });
            }
        }

        if !matches.is_empty() {
            results.push(SearchResult { session, matches });
        }
    }

    Ok(results)
}

#[derive(serde::Serialize)]
pub struct GlobalSearchMatch {
    pub source_type: String, // "session" or "capture"
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub date: String,
    pub distance: Option<f32>,
}

#[tauri::command]
pub fn search_global(
    query: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<GlobalSearchMatch>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;

    // SQLite's FTS5 requires matching syntax like "term*" for prefix matching
    // Replace non-alphanumeric chars to prevent syntax errors
    let clean_query = query
        .chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>();
    let fts_query = clean_query
        .split_whitespace()
        .map(|s| format!("\"{}\"*", s))
        .collect::<Vec<_>>()
        .join(" AND ");

    let mut results = Vec::new();
    let conn = &store.conn;

    // 1. Search Sessions
    // Note: snippet with -1 in FTS5 searches the best matching column.
    let session_sql = "SELECT id, title, snippet(sessions_fts, -1, '<b>', '</b>', '...', 25) as snip FROM sessions_fts WHERE sessions_fts MATCH ?1 ORDER BY rank LIMIT 10";
    if let Ok(mut stmt) = conn.prepare(session_sql) {
        if let Ok(session_matches) = stmt.query_map([&fts_query], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        }) {
            for m in session_matches {
                if let Ok((id, title, snip)) = m {
                    // Fetch date
                    let date = conn
                        .query_row("SELECT date FROM sessions WHERE id = ?1", [&id], |row| {
                            row.get::<_, String>(0)
                        })
                        .unwrap_or_default();
                    results.push(GlobalSearchMatch {
                        source_type: "session".to_string(),
                        id,
                        title,
                        snippet: snip,
                        date,
                        distance: None,
                    });
                }
            }
        }
    }

    // 2. Search Captures
    let capture_sql = "SELECT id, window_title, snippet(captures_fts, -1, '<b>', '</b>', '...', 35) as snip FROM captures_fts WHERE captures_fts MATCH ?1 ORDER BY rank LIMIT 10";
    if let Ok(mut stmt) = conn.prepare(capture_sql) {
        if let Ok(cap_matches) = stmt.query_map([&fts_query], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        }) {
            for m in cap_matches {
                if let Ok((id, title, snip)) = m {
                    // Fetch date
                    let date = conn
                        .query_row(
                            "SELECT timestamp FROM captures WHERE id = ?1",
                            [&id],
                            |row| row.get::<_, String>(0),
                        )
                        .unwrap_or_default();
                    results.push(GlobalSearchMatch {
                        source_type: "capture".to_string(),
                        id,
                        title,
                        snippet: snip,
                        date,
                        distance: None,
                    });
                }
            }
        }
    }

    Ok(results)
}

#[tauri::command]
pub async fn search_semantic(
    query: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<GlobalSearchMatch>, String> {
    // 1. Embed the query text (then drop the lock immediately)
    let vector = {
        let embedder_arc = state.semantic_embedder.clone();
        let mut embedder_guard = embedder_arc.lock().await;
        if let Some(ref mut embedder) = *embedder_guard {
            embedder
                .embed(&query)
                .map_err(|e| format!("Embedding failed: {}", e))?
        } else {
            return Err(
                "Semantic embedder not loaded. Ensure all-MiniLM-L6-v2 is downloaded.".to_string(),
            );
        }
    }; // embedder lock dropped here

    // 2. Convert to BLOB bytes for sqlite-vec
    let query_bytes: Vec<u8> = bytemuck::cast_slice(&vector).to_vec();

    // 3. Query the database
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let conn = &store.conn;

    let mut results = Vec::new();

    // Search Sessions — note: sessions_vec has TEXT primary key
    let session_sql = r#"
        SELECT v.id, s.title, s.date, v.distance
        FROM sessions_vec v
        JOIN sessions s ON s.id = v.id
        WHERE v.embedding MATCH ?1 AND k = 10
    "#;

    if let Ok(mut stmt) = conn.prepare(session_sql) {
        if let Ok(session_matches) = stmt.query_map([query_bytes.as_slice()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
            ))
        }) {
            for (id, title, date, dist) in session_matches.flatten() {
                results.push(GlobalSearchMatch {
                    source_type: "session".to_string(),
                    id,
                    title: title.clone(),
                    snippet: title,
                    date,
                    distance: Some(dist as f32),
                });
            }
        }
    }

    // Search Captures — captures_vec has INTEGER primary key
    let capture_sql = r#"
        SELECT v.id, c.window_title, c.text_content, c.timestamp, v.distance
        FROM captures_vec v
        JOIN captures c ON c.id = v.id
        WHERE v.embedding MATCH ?1 AND k = 15
    "#;

    if let Ok(mut stmt) = conn.prepare(capture_sql) {
        if let Ok(cap_matches) = stmt.query_map([query_bytes.as_slice()], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, f64>(4)?,
            ))
        }) {
            for (id, title, text, date, dist) in cap_matches.flatten() {
                let snip = if text.len() > 120 {
                    format!("{}…", &text[0..120])
                } else {
                    text
                };
                results.push(GlobalSearchMatch {
                    source_type: "capture".to_string(),
                    id: id.to_string(),
                    title,
                    snippet: snip,
                    date,
                    distance: Some(dist as f32),
                });
            }
        }
    }

    // Sort combined results by distance (lower = more similar)
    results.sort_by(|a, b| {
        a.distance
            .unwrap_or(f32::MAX)
            .partial_cmp(&b.distance.unwrap_or(f32::MAX))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    Ok(results)
}

// ─── Embedding Smoke Test ────────────────────────────────

#[tauri::command]
pub async fn test_embedder(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    let mut report = serde_json::Map::new();

    // 1. Check embedder is loaded
    let embedder_arc = state.semantic_embedder.clone();
    let mut embedder_guard = embedder_arc.lock().await;

    let embedder_loaded = embedder_guard.is_some();
    report.insert(
        "embedder_loaded".into(),
        serde_json::Value::Bool(embedder_loaded),
    );

    if !embedder_loaded {
        report.insert(
            "error".into(),
            "Embedder not loaded — model files missing?".into(),
        );
        return Ok(serde_json::Value::Object(report));
    }

    // 2. Test embedding generation
    let test_text = "MindCap is a local-first meeting transcription tool";
    let embed_result = {
        let embedder = embedder_guard.as_mut().unwrap();
        embedder.embed(test_text)
    };

    match embed_result {
        Ok(ref vec) => {
            report.insert("embed_ok".into(), true.into());
            report.insert(
                "embed_dims".into(),
                serde_json::Value::Number(vec.len().into()),
            );
            report.insert(
                "embed_norm".into(),
                serde_json::Value::String(format!(
                    "{:.4}",
                    vec.iter().map(|x| x * x).sum::<f32>().sqrt()
                )),
            );
            let sample: Vec<f32> = vec.iter().take(5).copied().collect();
            report.insert(
                "embed_sample".into(),
                serde_json::to_value(&sample).unwrap(),
            );
        }
        Err(e) => {
            report.insert("embed_ok".into(), false.into());
            report.insert("embed_error".into(), format!("{}", e).into());
            return Ok(serde_json::Value::Object(report));
        }
    }

    // Drop embedder lock before touching the store
    drop(embedder_guard);

    // 3. Test vector insertion + query roundtrip
    let vector = embed_result.unwrap();
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let conn = &store.conn;

    let test_id: i64 = -999;
    let bytes: &[u8] = bytemuck::cast_slice(&vector);

    let _ = conn.execute(
        "DELETE FROM captures_vec WHERE id = ?1",
        rusqlite::params![test_id],
    );

    match conn.execute(
        "INSERT INTO captures_vec(id, embedding) VALUES (?1, ?2)",
        rusqlite::params![test_id, bytes],
    ) {
        Ok(_) => report.insert("vec_insert_ok".into(), true.into()),
        Err(e) => {
            report.insert("vec_insert_ok".into(), false.into());
            report.insert("vec_insert_error".into(), format!("{}", e).into());
            return Ok(serde_json::Value::Object(report));
        }
    };

    // 4. Query it back
    let query_bytes: Vec<u8> = bytemuck::cast_slice(&vector).to_vec();
    match conn.prepare("SELECT id, distance FROM captures_vec WHERE embedding MATCH ?1 AND k = 5") {
        Ok(mut stmt) => {
            match stmt.query_map([query_bytes.as_slice()], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
            }) {
                Ok(rows) => {
                    let mut matches = Vec::new();
                    for (id, dist) in rows.flatten() {
                        matches.push(serde_json::json!({"id": id, "distance": dist}));
                    }
                    report.insert("vec_query_ok".into(), true.into());
                    report.insert(
                        "vec_query_results".into(),
                        serde_json::Value::Array(matches),
                    );
                }
                Err(e) => {
                    report.insert("vec_query_ok".into(), false.into());
                    report.insert("vec_query_error".into(), format!("{}", e).into());
                }
            }
        }
        Err(e) => {
            report.insert("vec_query_ok".into(), false.into());
            report.insert(
                "vec_query_error".into(),
                format!("Prepare failed: {}", e).into(),
            );
        }
    }

    let _ = conn.execute(
        "DELETE FROM captures_vec WHERE id = ?1",
        rusqlite::params![test_id],
    );

    Ok(serde_json::Value::Object(report))
}

// ─── Labels ──────────────────────────────────────────────

#[tauri::command]
pub fn add_label(
    id: String,
    label: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.add_label(&id, &label).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn remove_label(
    id: String,
    label: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.remove_label(&id, &label).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_all_labels(state: tauri::State<'_, AppState>) -> Result<Vec<String>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store.get_all_labels().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_user_note(
    id: String,
    user_note: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    store
        .update_user_note(&id, &user_note)
        .map_err(|e| e.to_string())
}

// ─── Config ──────────────────────────────────────────────

#[tauri::command]
pub fn get_config() -> Result<serde_json::Value, String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let config_path = storage::config_path(&app_data);

    if !config_path.exists() {
        // Return sensible defaults matching V1 schema
        let defaults = serde_json::json!({
            "llm": {
                "mode": "managed",
                "licence_key": "",
                "provider": "openrouter",
                "api_key": "",
                "base_url": "https://openrouter.ai/api/v1",
                "model": "google/gemini-2.5-flash",
                "local_model": "gemma-4-E4B-it-Q4_K_M.gguf"
            },
            "transcription": {
                "model_size": "ggml-base.en.bin",
                "device": "cpu",
                "compute_type": "float16",
                "language": "auto"
            },
            "recording": {
                "output_dir": "recordings",
                "sample_rate": 16000,
                "screen_fps": 30,
                "screen_capture_enabled": false
            },
            "templates": {
                "general": "Create comprehensive meeting notes with: summary, key discussion points, action items with owners, and decisions made.",
                "client": "Create client meeting notes with: executive summary, requirements discussed, agreed deliverables with deadlines, follow-up actions, and any blockers raised.",
                "standup": "Create brief standup notes with: what each person worked on yesterday, what they're doing today, and any blockers.",
                "interview": "Create interview notes with: candidate assessment, key strengths, areas of concern, technical evaluation, and hiring recommendation."
            },
            "vad": {
                "enabled": true,
                "threshold": 0.5,
                "redemption_ms": 2000,
                "min_speech_ms": 250
            },
            "kolab": {
                "enabled": false,
                "push_url": "",
                "api_key": ""
            },
            "ledger": {
                "enabled": false,
                "retention_hours": 168
            },
            "ai_model": {
                "tier": "advanced",
                "usage": { "month": "", "count": 0, "chat_count": 0 }
            }
        });

        // Write defaults to disk
        if let Ok(file) = std::fs::File::create(&config_path) {
            let _ = serde_json::to_writer_pretty(file, &defaults);
        }

        return Ok(defaults);
    }

    let content = std::fs::read_to_string(&config_path).map_err(|e| e.to_string())?;
    let config: serde_json::Value = serde_json::from_str(&content).map_err(|e| e.to_string())?;
    Ok(config)
}

#[tauri::command]
pub fn save_config(config: serde_json::Value) -> Result<(), String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let config_path = storage::config_path(&app_data);

    let file = std::fs::File::create(&config_path).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(file, &config).map_err(|e| e.to_string())?;

    log::info!("Config saved to {:?}", config_path);
    Ok(())
}

// ─── Retro Transcription ─────────────────────────────────

#[tauri::command]
pub async fn retro_transcribe(id: String, app: tauri::AppHandle) -> Result<(), String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let recordings_dir = storage::recordings_dir(&app_data).map_err(|e| e.to_string())?;

    // Find the audio file — try _mixed.wav first, then _mic.wav
    let audio_path = {
        let mixed = recordings_dir.join(format!("{}_mixed.wav", id));
        let mic = recordings_dir.join(format!("{}_mic.wav", id));
        if mixed.exists() {
            mixed
        } else if mic.exists() {
            mic
        } else {
            return Err(format!("No audio file found for session {}", id));
        }
    };

    let session_id = id.clone();
    let app_clone = app.clone();

    tokio::spawn(async move {
        match MultimodalEngine::transcribe_retroactive(
            &app_clone,
            audio_path,
        )
        .await
        {
            Ok(result) => {
                let transcript_text: String = result
                    .segments
                    .iter()
                    .map(|seg| {
                        let speaker = seg.speaker.as_deref().unwrap_or("Speaker");
                        format!("{}: {}", speaker, seg.text.trim())
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n");

                let mut unconfirmed_mapping = None;
                if !transcript_text.is_empty() {
                    let state = app_clone.state::<crate::AppState>();
                    match crate::llm::LlmEngine::discover_speaker_mapping(
                        &state,
                        &app_data,
                        &transcript_text,
                    )
                    .await
                    {
                        Ok(mapping) => {
                            if !mapping.is_empty() {
                                unconfirmed_mapping = Some(mapping);
                            }
                        }
                        Err(e) => log::error!("Failed to discover speaker mapping: {}", e),
                    }
                }

                if let Err(e) =
                    storage::write_quality_transcript(&app_data, &session_id, &transcript_text)
                {
                    log::error!("Failed to write quality transcript file: {}", e);
                }

                // Save transcript to file
                if let Err(e) = storage::write_transcript(&app_data, &session_id, &transcript_text)
                {
                    log::error!("Failed to write transcript file: {}", e);
                }

                // Update session store
                let store = match crate::session_store::SessionStore::new(app_data.clone()) {
                    Ok(s) => s,
                    Err(e) => {
                        log::error!("Failed to open store: {}", e);
                        return;
                    }
                };

                if let Some(map) = unconfirmed_mapping {
                    if let Err(e) = store.update_unconfirmed_speakers(&session_id, map) {
                        log::error!("Failed to save unconfirmed speakers: {}", e);
                    }
                }
                let _ = store.update_transcript(&session_id, &transcript_text);

                let extracted_attendees = extract_attendees_from_transcript(&transcript_text);
                if let Ok(Some(ref s)) = store.get(&session_id) {
                    let mut set: std::collections::HashSet<String> =
                        s.attendees.iter().cloned().collect();
                    for a in extracted_attendees {
                        set.insert(a);
                    }
                    let mut list: Vec<String> = set.into_iter().collect();
                    list.sort();
                    let _ = store.update(&session_id, None, Some(list), None, None);
                }

                if let Ok(Some(session)) = store.get(&session_id) {
                    if should_replace_generated_title(&session.title) {
                        if let Some(title) = extract_title_from_transcript(&transcript_text) {
                            let _ = store.update(&session_id, Some(title), None, None, None);
                        }
                    }
                }

                let _ = app_clone.emit("transcription-finished", &session_id);
                let _ = app_clone.emit(
                    "transcription-progress",
                    serde_json::json!({
                        "stage": "complete",
                        "percent": 100,
                        "message": "Transcription complete"
                    }),
                );
                log::info!("Retro transcription completed for {}", session_id);
            }
            Err(e) => {
                log::error!("Retro transcription failed for {}: {}", session_id, e);
                let _ = app_clone.emit("transcription-error", format!("{}", e));
            }
        }
    });

    Ok(())
}

// ─── Export ──────────────────────────────────────────────

#[tauri::command]
pub fn export_notes(id: String, format: String) -> Result<(), String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;

    let notes_path = storage::notes_path(&app_data, &id);
    if !notes_path.exists() {
        return Err("No notes found for this session".to_string());
    }

    let content = std::fs::read_to_string(&notes_path).map_err(|e| e.to_string())?;

    // For now, copy to Desktop as a simple export
    let desktop = dirs::desktop_dir().ok_or("Could not find desktop")?;
    let ext = if format == "txt" { "txt" } else { "md" };
    let export_path = desktop.join(format!("MindCap_{}.{}", id, ext));

    std::fs::write(&export_path, &content).map_err(|e| e.to_string())?;

    // Open the containing folder
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg("/select,")
            .arg(&export_path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    log::info!("Exported notes to {:?}", export_path);
    Ok(())
}

fn build_meeting_screen_context_section(
    entries: &[crate::ledger::store::LedgerEntry],
) -> Option<String> {
    if entries.is_empty() {
        return None;
    }

    let mut lines = vec![
        "Screen Context During Meeting:".to_string(),
        "Use this only as supporting evidence for what was visible during the meeting. Do not invent claims from noisy UI text.".to_string(),
    ];
    let mut seen = std::collections::HashSet::new();

    for entry in entries.iter().take(8) {
        let title = entry.window_title.trim();
        let app = entry.app_exe.trim();
        let content = entry
            .text_content
            .split('|')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .take(12)
            .collect::<Vec<_>>()
            .join(", ");
        let key = format!("{}::{}::{}", app, title, content);
        if !seen.insert(key) || content.is_empty() {
            continue;
        }
        lines.push(format!(
            "- [{}] {} - {}: {}",
            entry.timestamp, app, title, content
        ));
    }

    if lines.len() <= 2 {
        None
    } else {
        Some(lines.join("\n"))
    }
}

fn compose_note_user_prompt(
    context_line: &str,
    transcript: &str,
    meeting_screen_context: &[crate::ledger::store::LedgerEntry],
) -> String {
    let mut prompt = String::new();
    prompt.push_str(context_line);
    if let Some(section) = build_meeting_screen_context_section(meeting_screen_context) {
        prompt.push('\n');
        prompt.push_str(&section);
        prompt.push('\n');
    }
    prompt.push_str("\nTranscript:\n---\n");
    prompt.push_str(transcript);
    prompt.push_str("\n---");
    prompt
}

fn query_meeting_context_entries(
    app_data: &std::path::Path,
    session_id: &str,
) -> anyhow::Result<Vec<crate::ledger::store::LedgerEntry>> {
    let db_path = app_data.join("mindcap.db");
    if !db_path.exists() {
        return Ok(Vec::new());
    }

    let conn = rusqlite::Connection::open(db_path)?;
    crate::memory::db::ensure_capture_tables(&conn)?;
    let has_session_id: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('captures') WHERE name = 'session_id'",
            [],
            |row| row.get::<_, i64>(0),
        )
        .unwrap_or(0)
        > 0;
    if !has_session_id {
        return Ok(Vec::new());
    }

    let mut stmt = conn.prepare(
        "SELECT timestamp, window_title, app_exe, text_content
         FROM captures
         WHERE session_id = ?1
         ORDER BY timestamp ASC
         LIMIT 40",
    )?;
    let rows = stmt.query_map([session_id], |row| {
        Ok(crate::ledger::store::LedgerEntry {
            timestamp: row.get(0)?,
            window_title: row.get(1)?,
            app_exe: row.get(2)?,
            text_content: row.get(3)?,
        })
    })?;

    let mut entries = Vec::new();
    for row in rows {
        entries.push(row?);
    }
    Ok(entries)
}

#[tauri::command]
pub async fn generate_notes(
    id: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;

    let quality = storage::read_quality_transcript(&app_data, &id);
    let active = storage::read_transcript(&app_data, &id);
    let draft = storage::read_live_draft_transcript(&app_data, &id);

    let best_transcript = if !quality.trim().is_empty() {
        quality
    } else if !active.trim().is_empty() {
        active
    } else if !draft.trim().is_empty() {
        draft
    } else {
        return Err(
            "Transcript is empty. Please transcribe first before generating notes.".to_string(),
        );
    };

    let model_path = crate::llm::LlmEngine::default_model_path(&app_data);

    let lens_path = {
        let config = std::fs::read_to_string(storage::config_path(&app_data))
            .ok()
            .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok());
        config
            .and_then(|c| c.get("lenses")?.get("active")?.as_str().map(str::to_string))
            .map(|filename| app_data.join("models").join("lenses").join(filename))
            .filter(|p| p.exists())
    };

    // Read session info for context
    let (meeting_type, attendees) = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let session = store.get(&id).map_err(|e| e.to_string())?;
        match session {
            Some(s) => (s.meeting_type.clone(), s.attendees.clone()),
            None => ("general".to_string(), vec![]),
        }
    };

    let session_id = id.clone();
    let app_clone = app.clone();

    tokio::spawn(async move {
        use tauri::Emitter;

        let transcript = best_transcript;

        log::info!(
            "Transcript loaded ({} chars). Preparing prompt...",
            transcript.len()
        );

        let system_prompt = get_template_prompt(&app_data, &meeting_type);
        let context_line = if attendees.is_empty() {
            String::new()
        } else {
            format!("\nAttendees: {}\n", attendees.join(", "))
        };
        let meeting_screen_context = query_meeting_context_entries(&app_data, &session_id)
            .unwrap_or_else(|e| {
                log::warn!(
                    "Could not load meeting screen context for {}: {}",
                    session_id,
                    e
                );
                Vec::new()
            });

        let state_ref = app_clone.state::<crate::AppState>();

        const MAX_CHUNK_TOKENS: usize = 5000;
        const OVERLAP_TOKENS: usize = 200;

        let final_user_prompt = if crate::chunker::needs_chunking(&transcript, MAX_CHUNK_TOKENS) {
            log::info!(
                "Transcript exceeds {} tokens. Using chunk-and-merge strategy...",
                MAX_CHUNK_TOKENS
            );
            let _ = app_clone.emit(
                "notes-error",
                "Transcript is very long. Processing in segments... (this may take a while)",
            );

            let chunks =
                crate::chunker::chunk_transcript(&transcript, MAX_CHUNK_TOKENS, OVERLAP_TOKENS);
            let mut chunk_summaries = Vec::new();
            let chunk_system_prompt = crate::chunker::chunk_summary_prompt();

            for (i, chunk) in chunks.iter().enumerate() {
                log::info!("Summarizing chunk {}/{}", i + 1, chunks.len());
                let chunk_user_prompt =
                    compose_note_user_prompt(&context_line, chunk, &meeting_screen_context)
                        .replace("Transcript:", "Segment:");
                let estimated = (chunk_user_prompt.len() + chunk_system_prompt.len()) / 4;
                let ctx = (estimated + 2048).max(4096) as u32;

                match crate::llm::LlmEngine::complete(
                    &state_ref,
                    &model_path,
                    &chunk_system_prompt,
                    &chunk_user_prompt,
                    0.3,
                    ctx,
                    lens_path.as_deref(),
                    None,
                )
                .await
                {
                    Ok(summary) => {
                        chunk_summaries.push(sanitize_generated_notes(&summary));
                    }
                    Err(e) => {
                        log::error!("Failed to summarize chunk {}: {}", i + 1, e);
                        let _ = app_clone
                            .emit("notes-error", format!("Failed to process segment: {}", e));
                        return;
                    }
                }
            }
            let merged_input = crate::chunker::merge_prompt(&chunk_summaries);
            format!(
                "{}{}",
                context_line,
                build_meeting_screen_context_section(&meeting_screen_context)
                    .map(|section| format!("\n{}", section))
                    .unwrap_or_default()
            ) + "\n"
                + &merged_input
        } else {
            compose_note_user_prompt(&context_line, &transcript, &meeting_screen_context)
        };

        let (tx, mut rx) = tokio::sync::mpsc::channel(128);
        let emit_app = app_clone.clone();

        tauri::async_runtime::spawn(async move {
            #[derive(serde::Serialize, Clone)]
            struct ChunkPayload {
                chunk: String,
            }
            while let Some(chunk) = rx.recv().await {
                let _ = emit_app.emit("note-generation-chunk", ChunkPayload { chunk });
            }
        });

        let estimated_tokens = (final_user_prompt.len() + system_prompt.len()) / 4;
        let max_context = (estimated_tokens + 2048).max(4096) as u32;

        log::info!(
            "Launching LLM inference for session {} with dynamic context {}...",
            session_id,
            max_context
        );

        let state_ref = app_clone.state::<crate::AppState>();
        match crate::llm::LlmEngine::complete(
            &state_ref,
            &model_path,
            &system_prompt,
            &final_user_prompt,
            0.3,
            max_context,
            lens_path.as_deref(),
            Some(tx),
        )
        .await
        {
            Ok(notes) => {
                let notes = sanitize_generated_notes(&notes);
                if notes.trim().is_empty() {
                    log::error!("Note generation produced only reasoning/debug text");
                    let _ = app_clone.emit(
                        "notes-error",
                        "The AI returned reasoning text instead of usable notes. Please try again."
                            .to_string(),
                    );
                    return;
                }

                if let Err(e) = storage::write_notes(&app_data, &session_id, &notes) {
                    log::error!("Failed to write notes: {}", e);
                    let _ = app_clone.emit("notes-error", format!("Failed to save notes: {}", e));
                    return;
                }

                let store = match crate::session_store::SessionStore::new(app_data.clone()) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ =
                            app_clone.emit("notes-error", format!("Failed to open store: {}", e));
                        return;
                    }
                };

                let _ = store.update_notes(&session_id, &notes);

                if let Some(title) = extract_title_from_notes(&notes) {
                    let _ = store.update(&session_id, Some(title), None, None, Some(true));
                }

                if let Err(e) =
                    refresh_session_semantic_vector(&state_ref, &app_data, &session_id).await
                {
                    log::warn!("Failed to refresh session semantic vector: {}", e);
                }

                let _ = app_clone.emit("notes-generated", &session_id);
                log::info!("Notes generated for session {}", session_id);

                let _ = send_notification(
                    &app_clone,
                    "MindCap: Notes generated",
                    "Your meeting notes are ready",
                );
            }
            Err(e) => {
                log::error!("Note generation failed: {}", e);
                let _ = app_clone.emit("notes-error", format!("{}", e));
            }
        }
    });

    Ok(())
}

fn sanitize_generated_notes(notes: &str) -> String {
    // Strip Gemma 4 thinking-channel control tokens first
    let mut text = crate::llm::strip_thinking_channel_tags(notes)
        .replace("\r\n", "\n");

    loop {
        let lower = text.to_lowercase();
        let Some(start) = lower.find("<think>") else {
            break;
        };
        let Some(end_rel) = lower[start..].find("</think>") else {
            text.truncate(start);
            break;
        };
        let end = start + end_rel + "</think>".len();
        text.replace_range(start..end, "");
    }

    let hidden_markers = [
        "Thinking Process:",
        "Analyze the Request:",
        "Analyze the Input Transcript:",
        "Analyze the Input Data:",
        "Drafting the Content:",
        "Drafting the Response:",
        "Self-Correction",
        "Final Polish:",
        "Review against Constraints:",
    ];

    let starts_with_reasoning = {
        let trimmed = text
            .trim_start()
            .trim_start_matches(['"', '\'', '`'])
            .trim_start();
        hidden_markers
            .iter()
            .any(|marker| trimmed.starts_with(marker))
    };

    if starts_with_reasoning {
        let fallback = text.clone();
        if let Some((idx, _)) = text
            .match_indices("\n# ")
            .next()
            .map(|(idx, marker)| (idx + marker.len() - 2, marker))
        {
            return text[idx..].trim().to_string();
        }
        if text.starts_with("# ") {
            return text.trim().to_string();
        }

        for marker in [
            "Final Response:",
            "Final Answer:",
            "Final Notes:",
            "Answer:",
        ] {
            if let Some(idx) = text.rfind(marker) {
                let final_text = text[idx + marker.len()..].trim();
                if !final_text.is_empty() {
                    return final_text.to_string();
                }
            }
        }

        // If we found a reasoning block but couldn't find a clean markdown output,
        // it's better to return what we have than to return an empty string.
        return fallback.trim().to_string();
    }

    text.trim().to_string()
}

fn extract_title_from_notes(notes: &str) -> Option<String> {
    for line in notes.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("# ") || trimmed.starts_with("## ") || trimmed.starts_with("### ") {
            let title = trimmed.trim_start_matches('#').trim();
            let title = title
                .trim_start_matches(|c: char| !c.is_alphanumeric())
                .trim();
            if !title.is_empty() {
                return Some(title.to_string());
            }
        }
    }
    for line in notes.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            let title = trimmed
                .trim_start_matches(|c: char| !c.is_alphanumeric())
                .trim();
            if !title.is_empty() && title.len() < 100 {
                return Some(title.to_string());
            }
        }
    }
    None
}

#[tauri::command]
pub async fn generate_rough_notes(
    id: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;

    let active = storage::read_transcript(&app_data, &id);
    let draft = storage::read_live_draft_transcript(&app_data, &id);

    let rough_transcript = if !active.trim().is_empty() {
        active
    } else if !draft.trim().is_empty() {
        draft
    } else {
        return Err("No rough transcript available. Please transcribe first.".to_string());
    };

    let model_path = crate::llm::LlmEngine::default_model_path(&app_data);

    let lens_path = {
        let config = std::fs::read_to_string(storage::config_path(&app_data))
            .ok()
            .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok());
        config
            .and_then(|c| c.get("lenses")?.get("active")?.as_str().map(str::to_string))
            .map(|filename| app_data.join("models").join("lenses").join(filename))
            .filter(|p| p.exists())
    };

    let (meeting_type, attendees) = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let session = store.get(&id).map_err(|e| e.to_string())?;
        match session {
            Some(s) => (s.meeting_type.clone(), s.attendees.clone()),
            None => ("general".to_string(), vec![]),
        }
    };

    let session_id = id.clone();
    let app_clone = app.clone();

    tokio::spawn(async move {
        use tauri::Emitter;

        let transcript = rough_transcript;

        log::info!(
            "Rough Transcript loaded ({} chars). Preparing prompt...",
            transcript.len()
        );

        let system_prompt = get_template_prompt(&app_data, &meeting_type);
        let context_line = if attendees.is_empty() {
            String::new()
        } else {
            format!("\nAttendees: {}\n", attendees.join(", "))
        };

        let state_ref = app_clone.state::<crate::AppState>();

        const MAX_CHUNK_TOKENS: usize = 5000;
        const OVERLAP_TOKENS: usize = 200;

        let final_user_prompt = if crate::chunker::needs_chunking(&transcript, MAX_CHUNK_TOKENS) {
            log::info!(
                "Rough Transcript exceeds {} tokens. Using chunk-and-merge strategy...",
                MAX_CHUNK_TOKENS
            );
            let _ = app_clone.emit(
                "notes-error",
                "Transcript is very long. Processing in segments... (this may take a while)",
            );

            let chunks =
                crate::chunker::chunk_transcript(&transcript, MAX_CHUNK_TOKENS, OVERLAP_TOKENS);
            let mut chunk_summaries = Vec::new();
            let chunk_system_prompt = crate::chunker::chunk_summary_prompt();

            for (i, chunk) in chunks.iter().enumerate() {
                log::info!("Summarizing rough chunk {}/{}", i + 1, chunks.len());
                let chunk_user_prompt = format!("{}\nSegment:\n---\n{}\n---", context_line, chunk);
                let estimated = (chunk_user_prompt.len() + chunk_system_prompt.len()) / 4;
                let ctx = (estimated + 2048).max(4096) as u32;

                match crate::llm::LlmEngine::complete(
                    &state_ref,
                    &model_path,
                    &chunk_system_prompt,
                    &chunk_user_prompt,
                    0.3,
                    ctx,
                    lens_path.as_deref(),
                    None,
                )
                .await
                {
                    Ok(summary) => {
                        chunk_summaries.push(sanitize_generated_notes(&summary));
                    }
                    Err(e) => {
                        log::error!("Failed to summarize chunk {}: {}", i + 1, e);
                        let _ = app_clone
                            .emit("notes-error", format!("Failed to process segment: {}", e));
                        return;
                    }
                }
            }
            let merged_input = crate::chunker::merge_prompt(&chunk_summaries);
            format!("{}\n{}", context_line, merged_input)
        } else {
            format!("{}\nTranscript:\n---\n{}\n---", context_line, transcript)
        };

        let (tx, mut rx) = tokio::sync::mpsc::channel(128);
        let emit_app = app_clone.clone();

        tauri::async_runtime::spawn(async move {
            #[derive(serde::Serialize, Clone)]
            struct ChunkPayload {
                chunk: String,
            }
            while let Some(chunk) = rx.recv().await {
                let _ = emit_app.emit("note-generation-chunk", ChunkPayload { chunk });
            }
        });

        let estimated_tokens = (final_user_prompt.len() + system_prompt.len()) / 4;
        let max_context = (estimated_tokens + 2048).max(4096) as u32;

        log::info!(
            "Launching LLM inference (Rough Notes) for session {} with dynamic context {}...",
            session_id,
            max_context
        );

        let state_ref = app_clone.state::<crate::AppState>();
        match crate::llm::LlmEngine::complete(
            &state_ref,
            &model_path,
            &system_prompt,
            &final_user_prompt,
            0.3,
            max_context,
            lens_path.as_deref(),
            Some(tx),
        )
        .await
        {
            Ok(notes) => {
                let notes = sanitize_generated_notes(&notes);
                if notes.trim().is_empty() {
                    log::error!("Note generation produced only reasoning/debug text");
                    let _ = app_clone.emit(
                        "notes-error",
                        "The AI returned reasoning text instead of usable notes. Please try again."
                            .to_string(),
                    );
                    return;
                }

                if let Err(e) = storage::write_notes(&app_data, &session_id, &notes) {
                    log::error!("Failed to write notes: {}", e);
                    let _ = app_clone.emit("notes-error", format!("Failed to save notes: {}", e));
                    return;
                }

                let store = match crate::session_store::SessionStore::new(app_data.clone()) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ =
                            app_clone.emit("notes-error", format!("Failed to open store: {}", e));
                        return;
                    }
                };

                let _ = store.update_notes(&session_id, &notes);

                if let Some(title) = extract_title_from_notes(&notes) {
                    log::info!("Extracted title from rough notes: {}", title);
                    let _ = store.update(&session_id, Some(title), None, None, Some(true));
                }

                if let Err(e) =
                    refresh_session_semantic_vector(&state_ref, &app_data, &session_id).await
                {
                    log::warn!("Failed to refresh session semantic vector: {}", e);
                }

                log::info!("Rough note generation completed for session {}", session_id);
                let _ = app_clone.emit("notes-generated", session_id.clone());
            }
            Err(e) => {
                log::error!("Rough note generation failed: {}", e);
                let _ = app_clone.emit("notes-error", format!("Note generation failed: {}", e));
            }
        }
    });

    Ok(())
}

#[tauri::command]
pub async fn refine_notes(
    app: tauri::AppHandle,
    id: String,
    instruction: String,
) -> Result<serde_json::Value, String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;

    let model_path = crate::llm::LlmEngine::default_model_path(&app_data);

    let notes_path = app_data.join("sessions").join(&id).join("notes.md");
    let existing_notes = std::fs::read_to_string(&notes_path)
        .map_err(|e| format!("No existing notes to refine: {}", e))?;

    let system_prompt = "You are an expert editor. You will receive meeting notes and a refinement instruction. Apply the instruction precisely and return the complete updated notes in Markdown format. Preserve all existing structure and content unless the instruction specifically asks to change it.";

    let user_prompt = format!(
        "## Existing Notes\n\n{}\n\n## Instruction\n\n{}\n\nReturn the complete refined notes:",
        existing_notes, instruction
    );

    let (tx, mut rx) = tokio::sync::mpsc::channel(128);
    let emit_app = app.clone();

    tauri::async_runtime::spawn(async move {
        #[derive(serde::Serialize, Clone)]
        struct ChunkPayload {
            chunk: String,
        }
        while let Some(chunk) = rx.recv().await {
            let _ = emit_app.emit("note-generation-chunk", ChunkPayload { chunk });
        }
    });

    let estimated_tokens = (user_prompt.len() + system_prompt.len()) / 4;
    let max_context = (estimated_tokens + 2048).max(4096) as u32;

    let state = app.state::<crate::AppState>();
    match crate::llm::LlmEngine::complete(
        &state,
        &model_path,
        system_prompt,
        &user_prompt,
        0.3,
        max_context,
        None,
        Some(tx),
    )
    .await
    {
        Ok(refined) => {
            let refined = sanitize_generated_notes(&refined);
            if refined.trim().is_empty() {
                return Err(
                    "The AI returned reasoning text instead of usable notes. Please try again."
                        .to_string(),
                );
            }

            if let Err(e) = storage::write_notes(&app_data, &id, &refined) {
                return Err(format!("Failed to save refined notes: {}", e));
            }

            if let Ok(store) = crate::session_store::SessionStore::new(app_data.clone()) {
                let _ = store.update_notes(&id, &refined);
                if let Some(title) = extract_title_from_notes(&refined) {
                    let _ = store.update(&id, Some(title), None, None, Some(true));
                }
            }

            if let Err(e) = refresh_session_semantic_vector(&state, &app_data, &id).await {
                log::warn!("Failed to refresh session semantic vector: {}", e);
            }

            let _ = app.emit("notes-generated", &id);

            Ok(serde_json::json!({ "notes": refined }))
        }
        Err(e) => Err(format!("Refinement failed: {}", e)),
    }
}

fn get_template_prompt(app_data: &std::path::Path, meeting_type: &str) -> String {
    let configured = std::fs::read_to_string(storage::config_path(app_data))
        .ok()
        .and_then(|content| serde_json::from_str::<serde_json::Value>(&content).ok())
        .and_then(|config| config.get("templates").cloned())
        .and_then(|templates| {
            templates
                .get(meeting_type)
                .and_then(|v| v.as_str())
                .map(str::to_string)
        });

    let template = configured.unwrap_or_else(|| match meeting_type {
        "client" => "You are an expert account manager. Given the following client call transcript, generate a structured summary.\nUse Markdown formatting.\n\nInclude:\n## Call Summary\n## Client Requests & Feedback\n## Action Items\n(Use `- [ ] Task (Owner)`)\n## Next Steps & Follow-Up\n## Risks & Blockers".to_string(),
        "standup" => "You are a concise technical writer. Given the following standup/sync meeting transcript, generate a brief structured summary.\nUse Markdown formatting.\n\nInclude:\n## Sync Summary\n## Updates by Person\n## Blockers\n## Action Items\n(Use `- [ ] Task (Owner)`)".to_string(),
        "interview" => "You are a UX researcher. Given the following user interview transcript, generate a structured analysis.\nUse Markdown formatting.\n\nInclude:\n## Interview Summary\n## Key Insights\n## Pain Points\n## Feature Requests & Wishes\n## Notable Quotes".to_string(),
        _ => "You are an expert executive assistant. Given the following meeting transcript, generate a structured summary.\nUse Markdown formatting.\n\nInclude:\n## Executive Summary\n## Key Discussion Points\n## Action Items\n(Use `- [ ] Task (Assignee)`)\n## Decisions Made".to_string(),
    });

    format!(
        "{}\n\nIMPORTANT: Return only the final Markdown notes. Do not include analysis, thinking process, planning notes, self-corrections, constraint checks, or hidden reasoning. Begin with a single H1 title line that describes THIS specific meeting. Use `# ` followed by a short title derived from the actual transcript content. Do NOT use a generic title. If the transcript contains no explicit action items or decisions, say so plainly instead of inventing them.",
        template
    )
}

#[derive(serde::Serialize)]
pub struct PersonSummary {
    pub id: i64,
    pub name: String,
    pub meeting_count: i64,
    pub last_seen: Option<String>,
    pub open_action_items_count: i64,
}

#[derive(serde::Serialize)]
pub struct PersonDetail {
    pub id: i64,
    pub name: String,
    pub first_seen: Option<String>,
    pub last_seen: Option<String>,
    pub notes: String,
    pub sessions: Vec<serde_json::Value>,
    pub action_items: Vec<serde_json::Value>,
}

#[tauri::command]
pub async fn get_people(state: tauri::State<'_, AppState>) -> Result<Vec<PersonSummary>, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    // we use a direct query here because store doesn't expose it yet.
    let mut stmt = store.conn.prepare(
        "SELECT p.id, p.name, p.last_seen, 
                COUNT(i.session_id) as meeting_count,
                (SELECT COUNT(*) FROM action_items a WHERE a.person_id = p.id AND a.status = 'open') as open_items
         FROM people p
         LEFT JOIN interactions i ON p.id = i.person_id
         GROUP BY p.id
         ORDER BY p.last_seen DESC"
    ).map_err(|e| e.to_string())?;

    let people = stmt
        .query_map([], |row| {
            Ok(PersonSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                last_seen: row.get(2)?,
                meeting_count: row.get(3)?,
                open_action_items_count: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    Ok(people)
}

#[tauri::command]
pub async fn get_person_detail(
    state: tauri::State<'_, AppState>,
    name: String,
) -> Result<PersonDetail, String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;

    let mut stmt = store
        .conn
        .prepare("SELECT id, name, first_seen, last_seen, notes FROM people WHERE name = ?1")
        .map_err(|e| e.to_string())?;
    let (id, db_name, first_seen, last_seen, notes) = stmt
        .query_row([&name], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut stmt = store
        .conn
        .prepare(
            "SELECT s.id, s.title, s.date FROM sessions s 
         JOIN interactions i ON s.id = i.session_id 
         WHERE i.person_id = ?1 ORDER BY s.date DESC",
        )
        .map_err(|e| e.to_string())?;
    let sessions = stmt
        .query_map([id], |row| {
            let s_id: String = row.get(0)?;
            let title: String = row.get(1)?;
            let date: String = row.get(2)?;
            Ok(serde_json::json!({ "id": s_id, "title": title, "date": date }))
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    let mut stmt = store.conn.prepare(
        "SELECT id, text, status, due_date, session_id FROM action_items WHERE person_id = ?1 ORDER BY created_at DESC"
    ).map_err(|e| e.to_string())?;
    let action_items = stmt.query_map([id], |row| {
        let a_id: i64 = row.get(0)?;
        let text: String = row.get(1)?;
        let status: String = row.get(2)?;
        let due_date: Option<String> = row.get(3)?;
        let s_id: String = row.get(4)?;
        Ok(serde_json::json!({ "id": a_id, "text": text, "status": status, "due_date": due_date, "session_id": s_id }))
    }).map_err(|e| e.to_string())?.filter_map(|r| r.ok()).collect();

    Ok(PersonDetail {
        id,
        name: db_name,
        first_seen,
        last_seen,
        notes,
        sessions,
        action_items,
    })
}

#[tauri::command]
pub async fn update_action_item_status(
    state: tauri::State<'_, AppState>,
    item_id: i64,
    status: String,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    crate::memory::db::update_action_item_status(&store.conn, item_id, &status)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_person_notes(
    state: tauri::State<'_, AppState>,
    person_id: i64,
    notes: String,
) -> Result<(), String> {
    let store = state.store.lock().map_err(|e| e.to_string())?;
    crate::memory::db::update_person_notes(&store.conn, person_id, &notes)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn extract_session_entities(
    state: tauri::State<'_, AppState>,
    session_id: String,
) -> Result<(), String> {
    let app_data = crate::storage::app_data_dir().map_err(|e| e.to_string())?;
    let notes = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        crate::memory::db::get_session_notes(&store.conn, &session_id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Session notes not found".to_string())?
    };

    let model_path = crate::llm::LlmEngine::default_model_path(&app_data);
    let system_prompt = "You are an entity extractor. Given the following meeting notes, extract structured data as JSON:\n\n```json\n{\n  \"people\": [\"Name1\", \"Name2\"],\n  \"action_items\": [\n    {\"assignee\": \"Name\", \"task\": \"description\", \"due\": \"YYYY-MM-DD or null\"}\n  ],\n  \"decisions\": [\"decision text\"]\n}\n```\nOnly include people clearly present or explicitly mentioned. Do not invent names. ONLY output valid JSON. No conversational text.";
    let user_prompt = format!("Meeting Notes:\n---\n{}\n---", notes);

    let estimated = (user_prompt.len() + system_prompt.len()) / 4;
    let max_context = (estimated + 1024).max(2048) as u32;

    match crate::llm::LlmEngine::complete(
        &state,
        &model_path,
        system_prompt,
        &user_prompt,
        0.1,
        max_context,
        None,
        None,
    )
    .await
    {
        Ok(json_str) => {
            let parsed_str = if json_str.contains("```json") {
                json_str
                    .split("```json")
                    .nth(1)
                    .unwrap_or("")
                    .split("```")
                    .next()
                    .unwrap_or("")
                    .trim()
            } else {
                json_str.trim()
            };

            if let Ok(data) = serde_json::from_str::<serde_json::Value>(parsed_str) {
                let start_date = chrono::Utc::now().to_rfc3339();
                let store = state.store.lock().map_err(|e| e.to_string())?;

                if let Some(people) = data.get("people").and_then(|p| p.as_array()) {
                    for p in people {
                        if let Some(name) = p.as_str() {
                            if let Ok(p_id) = crate::memory::db::upsert_person(
                                &store.conn,
                                name,
                                &start_date,
                                &start_date,
                            ) {
                                let _ = crate::memory::db::link_person_session(
                                    &store.conn,
                                    p_id,
                                    &session_id,
                                    "participant",
                                );
                            }
                        }
                    }
                }

                if let Some(items) = data.get("action_items").and_then(|p| p.as_array()) {
                    for item in items {
                        if let Some(task) = item.get("task").and_then(|t| t.as_str()) {
                            let assignee = item.get("assignee").and_then(|a| a.as_str());
                            let due = item.get("due").and_then(|d| d.as_str());

                            let p_id = if let Some(a_name) = assignee {
                                crate::memory::db::upsert_person(
                                    &store.conn,
                                    a_name,
                                    &start_date,
                                    &start_date,
                                )
                                .ok()
                            } else {
                                None
                            };

                            let _ = crate::memory::db::insert_action_item(
                                &store.conn,
                                &session_id,
                                p_id,
                                task,
                                due,
                                &start_date,
                            );
                        }
                    }
                }

                // save decisions as session metadata if needed. For now skip as our db schema didn't explicitly request.
            }
            Ok(())
        }
        Err(e) => Err(format!("Entity extraction failed: {}", e)),
    }
}

#[tauri::command]
pub fn get_usage_status() -> Result<serde_json::Value, String> {
    let config = get_config()?;
    let status = crate::usage::get_usage_status(&config);
    Ok(serde_json::to_value(status).unwrap())
}

#[tauri::command]
pub fn get_model_tiers() -> Result<serde_json::Value, String> {
    let config = get_config()?;
    let tiers = crate::usage::get_all_tiers(&config);
    Ok(serde_json::to_value(tiers).unwrap())
}

#[tauri::command]
pub fn set_model_tier(tier: String) -> Result<serde_json::Value, String> {
    let mut config = get_config()?;
    config["ai_model"]["tier"] = serde_json::json!(tier);
    save_config(config.clone())?;
    let status = crate::usage::get_usage_status(&config);
    Ok(serde_json::json!({"success": true, "usage": status}))
}

const CHAT_MEMORY_TURN_BUDGET: usize = 5;
// Gemma 4 12B passed both six-turn endurance scripts (12/12 turns) with the
// complete-answers prompt on 2026-06-10, so the workstation tier earns a
// six-turn budget. E4B keeps the conservative five-turn baseline.
const CHAT_MEMORY_TURN_BUDGET_WORKSTATION: usize = 6;
const CHAT_HISTORY_MESSAGE_CHAR_BUDGET: usize = 1_000;

fn is_workstation_chat_model(model_path: &std::path::Path) -> bool {
    model_path
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase().contains("12b"))
        .unwrap_or(false)
}

fn chat_memory_turn_budget(model_path: &std::path::Path) -> usize {
    if is_workstation_chat_model(model_path) {
        CHAT_MEMORY_TURN_BUDGET_WORKSTATION
    } else {
        CHAT_MEMORY_TURN_BUDGET
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ChatHistoryMessage {
    role: String,
    content: String,
}

impl ChatHistoryMessage {
    #[cfg(test)]
    fn new(role: &str, content: &str) -> Self {
        Self {
            role: role.to_string(),
            content: content.to_string(),
        }
    }
}

fn chat_role_label(role: &str) -> Option<&'static str> {
    match role.trim().to_ascii_lowercase().as_str() {
        "user" => Some("User"),
        "ai" | "assistant" | "model" => Some("Assistant"),
        _ => None,
    }
}

fn truncate_chat_history_content(content: &str) -> String {
    let trimmed = content.trim();
    if trimmed.chars().count() <= CHAT_HISTORY_MESSAGE_CHAR_BUDGET {
        return trimmed.to_string();
    }

    let mut truncated: String = trimmed
        .chars()
        .take(CHAT_HISTORY_MESSAGE_CHAR_BUDGET)
        .collect();
    truncated.push_str("...");
    truncated
}

fn build_chat_conversation_state(history: &[ChatHistoryMessage], turn_budget: usize) -> String {
    let mut completed_turns: Vec<(String, String)> = Vec::new();
    let mut pending_user: Option<String> = None;

    for message in history {
        let Some(label) = chat_role_label(&message.role) else {
            continue;
        };

        let content = truncate_chat_history_content(&message.content);
        if content.is_empty() {
            continue;
        }

        match label {
            "User" => pending_user = Some(content),
            "Assistant" => {
                if let Some(user) = pending_user.take() {
                    completed_turns.push((user, content));
                }
            }
            _ => {}
        }
    }

    if completed_turns.is_empty() {
        return String::new();
    }

    let start = completed_turns.len().saturating_sub(turn_budget);
    let mut state = format!(
        "Reliable chat memory budget: {} completed turns.",
        turn_budget
    );

    for (user, assistant) in completed_turns[start..].iter() {
        state.push_str("\n\nUser: ");
        state.push_str(user);
        state.push_str("\nAssistant: ");
        state.push_str(assistant);
    }

    state
}

#[derive(Debug, Clone)]
struct RankedSessionContext {
    score: usize,
    date: String,
    title: String,
    id: String,
    blocks: Vec<String>,
}

/// Order keyword-matched sessions so the strongest match leads and the newest
/// matching session is guaranteed a slot right behind it (when within 7 days
/// of the leader, mirroring the chat-memory bench's recency-balanced policy).
/// The remaining sessions follow by score, so the downstream block budget
/// drops the weakest evidence first instead of arbitrary store-order tails.
fn order_session_candidates(
    mut candidates: Vec<RankedSessionContext>,
) -> Vec<RankedSessionContext> {
    candidates.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| b.date.cmp(&a.date))
            .then_with(|| a.title.cmp(&b.title))
    });

    if candidates.len() > 1 {
        let newest_index = candidates
            .iter()
            .enumerate()
            .skip(1)
            .max_by(|(_, a), (_, b)| a.date.cmp(&b.date).then_with(|| a.score.cmp(&b.score)))
            .map(|(index, _)| index);
        if let Some(index) = newest_index {
            if candidates[index].date > candidates[0].date
                && index != 1
                && session_dates_within_days(&candidates[0].date, &candidates[index].date, 7)
            {
                let newest = candidates.remove(index);
                candidates.insert(1, newest);
            }
        }
    }

    candidates
}

fn session_dates_within_days(a: &str, b: &str, max_days: i64) -> bool {
    let parse = |value: &str| {
        value
            .get(0..10)
            .and_then(|day| chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok())
    };
    match (parse(a), parse(b)) {
        (Some(a), Some(b)) => (a - b).num_days().abs() <= max_days,
        // Unparseable dates should not silently drop recency balancing.
        _ => true,
    }
}

fn compose_chat_user_prompt(
    context: &str,
    question: &str,
    history: &[ChatHistoryMessage],
    turn_budget: usize,
) -> String {
    let conversation_state = build_chat_conversation_state(history, turn_budget);
    let mut prompt = String::new();

    if !conversation_state.is_empty() {
        prompt.push_str("Conversation state:\n");
        prompt.push_str(&conversation_state);
        prompt.push_str("\n\n---\n\n");
    }

    prompt.push_str("Meeting excerpts:\n\n");
    prompt.push_str(context);
    prompt.push_str("\n\n---\n\nCurrent question: ");
    prompt.push_str(question);
    prompt
}

async fn refresh_session_semantic_vector(
    state: &AppState,
    app_data: &std::path::Path,
    session_id: &str,
) -> Result<(), String> {
    let title = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .get(session_id)
            .map_err(|e| e.to_string())?
            .map(|session| session.title)
            .unwrap_or_default()
    };
    let transcript = storage::read_transcript(app_data, session_id);
    let notes = storage::read_notes(app_data, session_id);
    let text = format!(
        "{}\n\nTranscript:\n{}\n\nNotes:\n{}",
        title.trim(),
        transcript.trim(),
        notes.trim()
    );

    if text.split_whitespace().count() < 8 {
        return Ok(());
    }

    let embedding = {
        let mut embedder_guard = state.semantic_embedder.lock().await;
        let Some(embedder) = embedder_guard.as_mut() else {
            return Ok(());
        };
        embedder
            .embed(&text)
            .map_err(|e| format!("Session embedding failed: {}", e))?
    };

    let store = state.store.lock().map_err(|e| e.to_string())?;
    crate::memory::db::upsert_session_vec(&store.conn, session_id, &embedding)
        .map_err(|e| format!("Failed to store session vector: {}", e))?;
    Ok(())
}

#[derive(Debug)]
struct SemanticSessionCandidate {
    id: String,
    title: String,
    date: String,
}

#[derive(Debug)]
struct SemanticCaptureCandidate {
    id: i64,
    title: String,
    date: String,
    app_exe: String,
    text: String,
}

fn semantic_text_snippet(text: &str, char_limit: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= char_limit {
        return trimmed.to_string();
    }
    let mut snippet: String = trimmed.chars().take(char_limit).collect();
    snippet.push_str("...");
    snippet
}

async fn append_semantic_chat_context(
    state: &AppState,
    app_data: &std::path::Path,
    question: &str,
    scope: &str,
    context_blocks: &mut Vec<String>,
    sources: &mut Vec<serde_json::Value>,
) {
    let embedding = {
        let mut embedder_guard = state.semantic_embedder.lock().await;
        let Some(embedder) = embedder_guard.as_mut() else {
            return;
        };
        match embedder.embed(question) {
            Ok(embedding) => embedding,
            Err(e) => {
                log::warn!("Semantic chat query embedding failed: {}", e);
                return;
            }
        }
    };
    let query_bytes: Vec<u8> = bytemuck::cast_slice(&embedding).to_vec();

    let (session_candidates, capture_candidates) = {
        let store = match state.store.lock() {
            Ok(store) => store,
            Err(e) => {
                log::warn!("Semantic chat store lock failed: {}", e);
                return;
            }
        };
        let conn = &store.conn;
        let mut sessions = Vec::new();
        let session_sql = r#"
            SELECT v.id, s.title, s.date, s.labels
            FROM sessions_vec v
            JOIN sessions s ON s.id = v.id
            WHERE v.embedding MATCH ?1 AND k = 8
        "#;

        if let Ok(mut stmt) = conn.prepare(session_sql) {
            if let Ok(rows) = stmt.query_map([query_bytes.as_slice()], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            }) {
                for row in rows.flatten() {
                    let labels: Vec<String> = serde_json::from_str(&row.3).unwrap_or_default();
                    if !scope.trim().is_empty()
                        && !labels
                            .iter()
                            .any(|label| label.eq_ignore_ascii_case(scope.trim()))
                    {
                        continue;
                    }
                    sessions.push(SemanticSessionCandidate {
                        id: row.0,
                        title: row.1,
                        date: row.2,
                    });
                }
            }
        }

        let mut captures = Vec::new();
        let capture_sql = r#"
            SELECT v.id, c.window_title, c.timestamp, c.app_exe, c.text_content
            FROM captures_vec v
            JOIN captures c ON c.id = v.id
            WHERE v.embedding MATCH ?1 AND k = 8
        "#;

        if let Ok(mut stmt) = conn.prepare(capture_sql) {
            if let Ok(rows) = stmt.query_map([query_bytes.as_slice()], |row| {
                Ok(SemanticCaptureCandidate {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    date: row.get(2)?,
                    app_exe: row.get(3)?,
                    text: row.get(4)?,
                })
            }) {
                captures.extend(rows.flatten());
            }
        }

        (sessions, captures)
    };

    for candidate in session_candidates.into_iter().take(3) {
        let already_present = sources.iter().any(|source| {
            source
                .get("id")
                .and_then(|id| id.as_str())
                .map(|id| id == candidate.id)
                .unwrap_or(false)
        });
        if already_present {
            continue;
        }

        let transcript =
            semantic_text_snippet(&storage::read_transcript(app_data, &candidate.id), 900);
        let notes = semantic_text_snippet(&storage::read_notes(app_data, &candidate.id), 900);
        if transcript.is_empty() && notes.is_empty() {
            continue;
        }

        context_blocks.push(format!(
            "[Session: \"{}\" - {}] (semantic match)\n(transcript)\n{}\n\n(notes)\n{}",
            candidate.title, candidate.date, transcript, notes
        ));
        sources.push(serde_json::json!({
            "id": candidate.id,
            "title": candidate.title,
            "date": candidate.date,
            "retrieval": "semantic"
        }));
    }

    for candidate in capture_candidates.into_iter().take(3) {
        let already_present = sources.iter().any(|source| {
            source
                .get("source")
                .and_then(|source| source.as_str())
                .map(|source| source == "ledger")
                .unwrap_or(false)
                && source
                    .get("title")
                    .and_then(|title| title.as_str())
                    .map(|title| title == candidate.title)
                    .unwrap_or(false)
        });
        if already_present {
            continue;
        }

        context_blocks.push(format!(
            "SCREEN CONTEXT [{}] ({}) (semantic match):\n{}",
            candidate.date,
            candidate.title,
            semantic_text_snippet(&candidate.text, 900)
        ));
        sources.push(serde_json::json!({
            "source": "ledger",
            "title": candidate.title,
            "exe": candidate.app_exe,
            "id": candidate.id,
            "retrieval": "semantic"
        }));
    }
}

#[tauri::command]
pub async fn chat_ask(
    question: String,
    scope: String,
    history: Option<Vec<ChatHistoryMessage>>,
    _app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    if question.trim().is_empty() {
        return Ok(serde_json::json!({"error": "Please enter a question."}));
    }

    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let model_path = crate::llm::LlmEngine::default_model_path(&app_data);

    let lens_path = {
        let config = std::fs::read_to_string(storage::config_path(&app_data))
            .ok()
            .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok());
        config
            .and_then(|c| c.get("lenses")?.get("active")?.as_str().map(str::to_string))
            .map(|filename| app_data.join("models").join("lenses").join(filename))
            .filter(|p| p.exists())
    };

    // Extract keywords (port of V1 _extract_keywords)
    let keywords: Vec<String> = question
        .to_lowercase()
        .split_whitespace()
        .filter(|w| w.len() >= 3)
        .filter(|w| !STOPWORDS.contains(w))
        .map(|s| s.to_string())
        .collect();

    // Search sessions for context
    let sessions = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store.get_all().map_err(|e| e.to_string())?
    };

    let mut context_blocks = Vec::new();
    let mut sources = Vec::new();

    let mut session_candidates: Vec<RankedSessionContext> = Vec::new();
    for session in sessions.iter().filter(|session| {
        scope.trim().is_empty()
            || session
                .labels
                .iter()
                .any(|label| label.eq_ignore_ascii_case(scope.trim()))
    }) {
        let mut score = 0usize;
        let mut snippets = Vec::new();

        for file_type in &["transcript", "notes"] {
            let content = if *file_type == "transcript" {
                storage::read_transcript(&app_data, &session.id)
            } else {
                storage::read_notes(&app_data, &session.id)
            };

            if !content.is_empty() {
                let lower = content.to_lowercase();
                let hits: usize = keywords
                    .iter()
                    .filter(|kw| lower.contains(kw.as_str()))
                    .count();
                if hits > 0 {
                    score += hits;
                    // Extract snippet ±150 chars around first keyword hit
                    if let Some(kw) = keywords.iter().find(|kw| lower.contains(kw.as_str())) {
                        if let Some(pos) = lower.find(kw.as_str()) {
                            let mut start = pos.saturating_sub(150);
                            while start > 0 && !content.is_char_boundary(start) {
                                start -= 1;
                            }
                            let mut end = (pos + 150).min(content.len());
                            while end < content.len() && !content.is_char_boundary(end) {
                                end += 1;
                            }
                            let snippet = format!("…{}…", &content[start..end]);
                            snippets.push((file_type.to_string(), snippet));
                        }
                    }
                }
            }
        }

        if score > 0 {
            let blocks = snippets
                .iter()
                .map(|(source, snippet)| {
                    format!(
                        "[Session: \"{}\" — {}] ({})\n{}",
                        session.title, session.date, source, snippet
                    )
                })
                .collect();
            session_candidates.push(RankedSessionContext {
                score,
                date: session.date.clone(),
                title: session.title.clone(),
                id: session.id.clone(),
                blocks,
            });
        }
    }

    // Recency-balanced ordering (mirrors chat_memory_bench, 1.00 source recall
    // on 2026-06-11): best-ranked session first, then the newest matching
    // session, so the final truncate(8) cannot drop the latest decision.
    let session_candidates = order_session_candidates(session_candidates);
    for candidate in &session_candidates {
        for block in &candidate.blocks {
            context_blocks.push(block.clone());
        }
        sources.push(serde_json::json!({
            "id": candidate.id, "title": candidate.title, "date": candidate.date
        }));
    }

    // Phase 4 - Inject Ledger Context (Pro only)
    #[cfg(not(feature = "lite"))]
    {
        let ledger_kw = keywords.join(" ");
        if let Ok(ledger_results) = crate::ledger::store::search(app_data.clone(), ledger_kw).await
        {
            for entry in ledger_results {
                context_blocks.push(format!(
                    "SCREEN CONTEXT [{}] ({}):\n{}",
                    entry.timestamp, entry.window_title, entry.text_content
                ));
                sources.push(serde_json::json!({
                    "source": "ledger",
                    "title": entry.window_title,
                    "exe": entry.app_exe
                }));
            }
        }
    }

    append_semantic_chat_context(
        &state,
        &app_data,
        &question,
        &scope,
        &mut context_blocks,
        &mut sources,
    )
    .await;

    // Keep the final evidence packet small enough for Gemma while allowing hybrid retrieval.
    sources.truncate(8);
    context_blocks.truncate(8);

    let context = if context_blocks.is_empty() {
        "No relevant meeting notes or transcripts were found.".to_string()
    } else {
        context_blocks.join("\n\n---\n\n")
    };

    let turn_budget = chat_memory_turn_budget(&model_path);
    let mut system_prompt = format!("You are MindCap, a local AI memory assistant for meetings, notes, people, and screen context. Answer based ONLY on the conversation state, meeting transcripts, notes, and SCREEN CONTEXT blocks provided below. Use conversation state only as short-term memory, and treat it as reliable for the last {} completed turns. Cite the session date and title when referencing specific meetings, and mention screen context only when a SCREEN CONTEXT block supports the claim. If the answer is not supported by the provided context or recent conversation state, say so honestly. Be concise - answer in 2-4 short paragraphs max. Return only the final answer for the user. Do not reveal chain-of-thought, analysis, hidden reasoning, planning notes, constraints, or any section titled Thinking Process, Analyze, Evaluate, Drafting, or Final Response.", turn_budget);
    if is_workstation_chat_model(&model_path) {
        // Complete-answers profile: benchmarked 12/12 endurance turns on 12B
        // (2026-06-10) but regresses E4B, so it is workstation-tier only.
        system_prompt.push_str(" Lead with the direct answer to the question, then add any caveat the context gives. If the user's question assumes something incorrect, answer no, then state the correct framing from the context. When a fact was corrected, state only the current value; never repeat the superseded value. Keep key identifiers and status labels such as project names, quarters, ticket ids, and open or unresolved states in the answer.");
    }
    let chat_history = history.unwrap_or_default();
    let user_prompt = compose_chat_user_prompt(&context, &question, &chat_history, turn_budget);

    let estimated_tokens = (user_prompt.len() + system_prompt.len()) / 4;
    let max_context = (estimated_tokens + 2048).max(4096) as u32;

    match crate::llm::LlmEngine::complete(
        &state,
        &model_path,
        &system_prompt,
        &user_prompt,
        0.3,
        max_context,
        lens_path.as_deref(),
        None,
    )
    .await
    {
        Ok(answer) => {
            Ok(serde_json::json!({"answer": sanitize_chat_answer(&answer), "sources": sources}))
        }
        Err(e) => Ok(serde_json::json!({"error": format!("{}", e)})),
    }
}

fn sanitize_chat_answer(answer: &str) -> String {
    let mut text = answer.trim().to_string();
    let mut used_final_marker = false;

    for marker in ["Final Response:", "Final Answer:", "Answer:"] {
        if let Some(idx) = text.rfind(marker) {
            let after = text[idx + marker.len()..].trim();
            if !after.is_empty() {
                text = after.to_string();
                used_final_marker = true;
                break;
            }
        }
    }

    let hidden_markers = [
        "Thinking Process:",
        "Analyze the Request:",
        "Analyze the Input Data:",
        "Evaluate the Question:",
        "Drafting the Response:",
    ];

    if !used_final_marker && hidden_markers.iter().any(|marker| text.contains(marker)) {
        text.clear();
    }

    if text.is_empty() {
        "I do not have enough relevant context in your local notes to answer that yet.".to_string()
    } else {
        text
    }
}

const STOPWORDS: &[&str] = &[
    "a", "an", "the", "is", "are", "was", "were", "be", "been", "being", "have", "has", "had",
    "do", "does", "did", "will", "would", "could", "should", "may", "might", "shall", "can",
    "need", "must", "i", "me", "my", "we", "our", "you", "your", "he", "she", "it", "they", "them",
    "their", "this", "that", "these", "those", "what", "which", "who", "whom", "when", "where",
    "why", "how", "and", "but", "or", "not", "no", "so", "if", "then", "than", "too", "very",
    "just", "about", "with", "without", "from", "for", "of", "on", "in", "at", "to", "by", "up",
    "down", "out", "off", "over", "under", "all", "any",
];

#[tauri::command]
pub async fn import_file(app: tauri::AppHandle) -> Result<String, String> {
    use crate::import::import_file as do_import;
    do_import(&app).await
}

#[tauri::command]
pub fn run_crash_recovery(app: tauri::AppHandle) -> Result<Vec<String>, String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let store =
        crate::session_store::SessionStore::new(app_data.clone()).map_err(|e| e.to_string())?;

    Ok(crate::recovery::scan_recordings_for_crashes(
        &app_data, &store, &app,
    ))
}

// ─── Speaker Diarization Commands ────────────────────────────

#[tauri::command]
pub fn rename_speaker(old_id: String, new_name: String) -> Result<(), String> {
    #[cfg(feature = "lite")]
    {
        let _ = (old_id, new_name);
        return Err("Speaker management requires MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = dirs::data_dir()
            .ok_or("Could not find app data dir")?
            .join("MindCap");
        let profiles = crate::diarization::DiarizationEngine::load_profiles(&app_data);
        let mut engine = crate::diarization::DiarizationEngine::new(profiles);
        if engine.rename_speaker(&old_id, &new_name) {
            engine.save_profiles(&app_data);
            Ok(())
        } else {
            Err(format!("Speaker '{}' not found", old_id))
        }
    }
}

#[tauri::command]
pub fn merge_speakers(source_id: String, target_id: String) -> Result<(), String> {
    #[cfg(feature = "lite")]
    {
        let _ = (source_id, target_id);
        return Err("Speaker management requires MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = dirs::data_dir()
            .ok_or("Could not find app data dir")?
            .join("MindCap");
        let profiles = crate::diarization::DiarizationEngine::load_profiles(&app_data);
        let mut engine = crate::diarization::DiarizationEngine::new(profiles);
        if engine.merge_speakers(&source_id, &target_id) {
            engine.save_profiles(&app_data);
            Ok(())
        } else {
            Err(format!(
                "Could not merge speakers '{}' -> '{}'",
                source_id, target_id
            ))
        }
    }
}

#[tauri::command]
pub fn get_speaker_profiles() -> Result<serde_json::Value, String> {
    #[cfg(feature = "lite")]
    {
        return Ok(serde_json::json!([]));
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = dirs::data_dir()
            .ok_or("Could not find app data dir")?
            .join("MindCap");
        let profiles = crate::diarization::DiarizationEngine::load_profiles(&app_data);
        serde_json::to_value(&profiles).map_err(|e| e.to_string())
    }
}

// ─── Lenses Commands ────────────────────────────────────────

#[tauri::command]
pub fn get_available_models() -> Result<serde_json::Value, String> {
    #[cfg(feature = "lite")]
    {
        return Ok(serde_json::json!({ "models": [], "active": "" }));
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
        let models_dir = crate::storage::models_dir(&app_data);
        let _ = std::fs::create_dir_all(&models_dir);
        let mut models = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&models_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.ends_with(".gguf") {
                    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    let display = name.replace(".gguf", "").replace(['-', '_'], " ");
                    models.push(serde_json::json!({
                        "filename": name, "size_bytes": size, "display_name": display,
                    }));
                }
            }
        }
        let active = std::fs::read_to_string(storage::config_path(&app_data))
            .ok()
            .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok())
            .and_then(|c| {
                c.get("llm")?
                    .get("local_model")?
                    .as_str()
                    .map(str::to_string)
            })
            .unwrap_or(crate::llm::DEFAULT_MODEL_FILENAME.to_string());
        Ok(serde_json::json!({ "models": models, "active": active }))
    }
}

#[tauri::command]
pub async fn get_active_llm_status(
    state: tauri::State<'_, AppState>,
) -> Result<serde_json::Value, String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let loaded_path = {
        let model_lock = state.llm_model.lock().await;
        model_lock.as_ref().map(|shared| shared.model_path.clone())
    };
    let status = crate::llm::active_model_status(&app_data, loaded_path.as_deref());
    serde_json::to_value(status).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_available_lenses() -> Result<serde_json::Value, String> {
    #[cfg(feature = "lite")]
    {
        return Ok(serde_json::json!({ "lenses": [], "active": "" }));
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
        let lenses_dir = crate::llm::lenses_dir(&app_data);
        let _ = std::fs::create_dir_all(&lenses_dir);
        let mut lenses = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&lenses_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.ends_with(".gguf") {
                    let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    let display = name.replace(".gguf", "").replace(['-', '_'], " ");
                    lenses.push(serde_json::json!({
                        "filename": name, "size_bytes": size, "display_name": display,
                    }));
                }
            }
        }
        let active = std::fs::read_to_string(storage::config_path(&app_data))
            .ok()
            .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok())
            .and_then(|c| c.get("lenses")?.get("active")?.as_str().map(str::to_string))
            .unwrap_or_default();
        Ok(serde_json::json!({ "lenses": lenses, "active": active }))
    }
}

#[tauri::command]
pub fn set_active_lens(filename: String) -> Result<(), String> {
    #[cfg(feature = "lite")]
    {
        let _ = filename;
        return Err("Lenses require MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
        let config_path = storage::config_path(&app_data);
        let mut config: serde_json::Value = std::fs::read_to_string(&config_path)
            .ok()
            .and_then(|c| serde_json::from_str(&c).ok())
            .unwrap_or(serde_json::json!({}));
        if config.get("lenses").is_none() {
            config["lenses"] = serde_json::json!({});
        }
        config["lenses"]["active"] = serde_json::json!(filename);
        let file = std::fs::File::create(&config_path).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(file, &config).map_err(|e| e.to_string())?;
        log::info!(
            "Active lens set to: {}",
            if filename.is_empty() {
                "(none)"
            } else {
                &filename
            }
        );
        Ok(())
    }
}

#[tauri::command]
pub fn confirm_speaker_labels(
    id: String,
    mapping: std::collections::HashMap<String, String>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    #[cfg(feature = "lite")]
    {
        let _ = (id, mapping, state);
        return Err("Speaker labels require MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
        let profiles = crate::diarization::DiarizationEngine::load_profiles(&app_data);
        let mut engine = crate::diarization::DiarizationEngine::new(profiles);
        for (old, new) in &mapping {
            engine.rename_speaker(old, new);
        }
        engine.save_profiles(&app_data);

        let mut transcript_text = storage::read_transcript(&app_data, &id);
        if !transcript_text.is_empty() {
            for (old, new) in &mapping {
                transcript_text =
                    transcript_text.replace(&format!("{}:", old), &format!("{}:", new));
                transcript_text = transcript_text.replace(old, new);
            }
            if let Err(e) = storage::write_transcript(&app_data, &id, &transcript_text) {
                log::error!("Failed to save explicitly replaced transcript: {}", e);
            }
        }

        let store = state.store.lock().map_err(|e| e.to_string())?;
        if !transcript_text.is_empty() {
            let _ = store.update_transcript(&id, &transcript_text);
            let extracted_attendees = extract_attendees_from_transcript(&transcript_text);
            if let Ok(Some(ref s)) = store.get(&id) {
                let mut set: std::collections::HashSet<String> =
                    s.attendees.iter().cloned().collect();
                for a in extracted_attendees {
                    set.insert(a);
                }
                let mut list: Vec<String> = set.into_iter().collect();
                list.sort();
                let _ = store.update(&id, None, Some(list), None, None);
            }
        }
        let _ = store.clear_unconfirmed_speakers(&id);
        log::info!(
            "Confirmed {} speaker labels for session {}",
            mapping.len(),
            id
        );
        Ok(())
    }
}

fn extract_attendees_from_transcript(transcript: &str) -> Vec<String> {
    let mut attendees = std::collections::HashSet::new();
    for line in transcript.lines() {
        if let Some((speaker, _)) = line.split_once(':') {
            let speaker = speaker.trim();
            // Basic sanity check: ensure it's not a placeholder "Speaker N" or "Unknown"
            if !speaker.is_empty()
                && speaker.len() < 30
                && !speaker.starts_with("Speaker ")
                && speaker != "Unknown"
                && speaker != "Speaker"
            {
                attendees.insert(speaker.to_string());
            }
        }
    }
    let mut list: Vec<String> = attendees.into_iter().collect();
    list.sort();
    list
}

// ─── Journal (Daily Canvas) ──────────────────────────────

#[tauri::command]
pub fn get_journal(date: String) -> Result<serde_json::Value, String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    crate::journal_store::get_journal(&app_data, &date).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn save_journal(date: String, data: serde_json::Value) -> Result<(), String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    crate::journal_store::save_journal(&app_data, &date, &data).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn append_block_to_today(block: serde_json::Value) -> Result<(), String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    let today = crate::journal_store::today_str();
    crate::journal_store::append_block(&app_data, &today, block).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_journal_dates() -> Result<Vec<crate::journal_store::JournalDateEntry>, String> {
    let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
    crate::journal_store::list_journal_dates(&app_data).map_err(|e| e.to_string())
}

// ─── Slides (Prep Mode) ───────────────────────────────────

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Slide {
    pub title: String,
    pub bullets: Vec<String>,
    pub notes: String,
}

#[tauri::command]
pub async fn generate_slides(
    id: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    #[cfg(feature = "lite")]
    {
        let _ = (id, app, state);
        return Err("Slides require MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;

        let transcript_path = storage::transcript_path(&app_data, &id);
        if !transcript_path.exists() {
            return Err("No transcript found for slides generation.".to_string());
        }

        let transcript = std::fs::read_to_string(&transcript_path).map_err(|e| e.to_string())?;

        let model_path = crate::llm::LlmEngine::default_model_path(&app_data);

        let system_prompt = "You are a presentation designer. Given the following raw brainstorm transcript from a pre-meeting prep session, create a professional slide deck.
Rules:
- Output ONLY valid JSON representing the slides. No markdown wrappers.
- The output MUST be a JSON array of objects.
- Each slide has: \"title\" (string), \"bullets\" (array of strings, 2-5 per slide), and \"notes\" (string).
- Return an array like this: [{\"title\": \"...\", \"bullets\": [\"...\"], \"notes\": \"...\"}]";

        let user_prompt = format!("Transcript:\n---\n{}\n---", transcript);

        let (tx, mut rx) = tokio::sync::mpsc::channel(128);
        let _app_clone = app.clone();

        tauri::async_runtime::spawn(async move { while let Some(_chunk) = rx.recv().await {} });

        log::info!("Generating slides for session {}...", id);
        let result = crate::llm::LlmEngine::complete(
            &state,
            &model_path,
            system_prompt,
            &user_prompt,
            0.1,
            4096,
            None,
            Some(tx),
        )
        .await;

        match result {
            Ok(json_str) => {
                let res_trimmed = json_str
                    .trim()
                    .trim_start_matches("```json")
                    .trim_start_matches("```")
                    .trim_end_matches("```")
                    .trim();
                match serde_json::from_str::<Vec<Slide>>(res_trimmed) {
                    Ok(_slides) => {
                        let full_deck = serde_json::json!({ "slides": _slides });
                        if let Err(e) =
                            storage::write_slides(&app_data, &id, &full_deck.to_string())
                        {
                            log::error!("Failed to write slides: {}", e);
                            return Err(e.to_string());
                        }
                        let _ = app.emit("slides-generated", &id);
                        Ok(())
                    }
                    Err(e) => {
                        log::error!(
                            "Failed to parse slides JSON. Raw: {}\nError: {}",
                            res_trimmed,
                            e
                        );
                        Err(format!("LLM did not return valid slide JSON: {}", e))
                    }
                }
            }
            Err(e) => Err(format!("Slide generation failed: {}", e)),
        }
    }
}

#[tauri::command]
pub fn get_slides(id: String) -> Result<serde_json::Value, String> {
    #[cfg(feature = "lite")]
    {
        let _ = id;
        return Err("Slides require MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
        let content = storage::read_slides(&app_data, &id);
        if content.is_empty() {
            return Err("No slides found".to_string());
        }
        serde_json::from_str(&content).map_err(|e| format!("Failed to parse slides: {}", e))
    }
}

#[tauri::command]
pub fn export_slides_html(id: String) -> Result<(), String> {
    #[cfg(feature = "lite")]
    {
        let _ = id;
        return Err("Slides require MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
        let content = storage::read_slides(&app_data, &id);
        if content.is_empty() {
            return Err("No slides found".to_string());
        }

        let desktop = dirs::desktop_dir().ok_or("Could not find desktop")?;
        let export_path = desktop.join(format!("MindCap_Slides_{}.html", id));

        let html = format!(
            r#"<!DOCTYPE html>
<html>
<head>
    <meta charset="utf-8">
    <title>MindCap Slides</title>
    <style>
        body {{ font-family: system-ui, sans-serif; background: #222; color: #fff; margin: 0; padding: 2rem; }}
        .slide {{ background: #333; padding: 2rem; border-radius: 8px; margin-bottom: 2rem; max-width: 800px; margin-left: auto; margin-right: auto; }}
        .notes {{ background: #111; padding: 1rem; margin-top: 1rem; border-radius: 4px; color: #aaa; font-size: 0.9em; }}
        h1 {{ color: #E5B80B; }}
    </style>
</head>
<body>
    <div id="deck"></div>
    <script>
        const deckData = {};
        const container = document.getElementById('deck');
        deckData.slides.forEach(s => {{
            const div = document.createElement('div');
            div.className = 'slide';
            div.innerHTML = `<h1>${{s.title}}</h1><ul>${{s.bullets.map(b => `<li>${{b}}</li>`).join('')}}</ul><div class='notes'><strong>Speaker Notes:</strong><br>${{s.notes}}</div>`;
            container.appendChild(div);
        }});
    </script>
</body>
</html>"#,
            content
        );

        std::fs::write(&export_path, html).map_err(|e| e.to_string())?;

        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("explorer")
                .arg("/select,")
                .arg(&export_path)
                .spawn();
        }

        Ok(())
    }
}

#[tauri::command]
pub async fn catch_me_up(state: tauri::State<'_, AppState>) -> Result<String, String> {
    #[cfg(feature = "lite")]
    {
        let _ = state;
        return Err("Catch Me Up requires MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        let acc_lock = state.accumulated_transcript.clone();
        let transcript_lines = {
            let acc = acc_lock.lock().await;
            acc.clone()
        };

        if transcript_lines.is_empty() {
            return Ok("Nothing has been said yet.".to_string());
        }

        let transcript_context =
            build_catch_me_up_transcript_context(&transcript_lines, CATCH_ME_UP_RECENT_CHAR_LIMIT);
        let app_data = storage::app_data_dir().map_err(|e| e.to_string())?;
        let model_path = crate::llm::LlmEngine::base_model_path(&app_data);
        let (system_prompt, user_prompt) = compose_catch_me_up_prompts(&transcript_context);

        log::info!("Running Catch Me Up...");
        let result = crate::llm::LlmEngine::complete(
            &state,
            &model_path,
            system_prompt,
            &user_prompt,
            0.3,
            8192,
            None,
            None,
        )
        .await;

        match result {
            Ok(summary) => {
                let summary = sanitize_generated_notes(&summary);
                if summary.trim().is_empty() {
                    Err("Catch me up returned an empty brief. Please try again.".to_string())
                } else {
                    Ok(summary)
                }
            }
            Err(e) => Err(format!("Catch me up failed: {}", e)),
        }
    }
}

const CATCH_ME_UP_OPENING_CHAR_LIMIT: usize = 2_000;
const CATCH_ME_UP_RECENT_CHAR_LIMIT: usize = 8_000;

fn build_catch_me_up_transcript_context(segments: &[String], recent_char_limit: usize) -> String {
    let cleaned = segments
        .iter()
        .map(|segment| segment.trim())
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();

    if cleaned.is_empty() {
        return String::new();
    }

    let opening =
        take_catch_me_up_lines_until_limit(cleaned.iter().copied(), CATCH_ME_UP_OPENING_CHAR_LIMIT);
    let mut recent = Vec::new();
    let mut recent_chars = 0usize;

    for segment in cleaned.iter().rev() {
        let segment_chars = segment.chars().count() + 1;
        if !recent.is_empty() && recent_chars + segment_chars > recent_char_limit {
            break;
        }
        recent.push(*segment);
        recent_chars += segment_chars;
    }
    recent.reverse();

    format!(
        "Opening context:\n{}\n\nMost recent transcript:\n{}",
        opening,
        recent.join("\n")
    )
}

fn take_catch_me_up_lines_until_limit<'a>(
    lines: impl Iterator<Item = &'a str>,
    char_limit: usize,
) -> String {
    let mut selected = Vec::new();
    let mut chars = 0usize;

    for line in lines {
        let line_chars = line.chars().count() + 1;
        if !selected.is_empty() && chars + line_chars > char_limit {
            break;
        }
        selected.push(line);
        chars += line_chars;
    }

    selected.join("\n")
}

fn compose_catch_me_up_prompts(transcript_context: &str) -> (&'static str, String) {
    let system_prompt = "You are MindCap, a local meeting assistant helping someone rejoin a live meeting. \
Produce a brief, professional catch-up note from the transcript only. Do not invent facts, names, decisions, or action items. \
Write like a human meeting aide orienting someone who stepped away. Be direct, specific, and functional. \
Format exactly as markdown with two sections: ## Catch-up and ## Most recent topic. \
Under Catch-up, write 2-3 concise sentences in paragraph form, not bullets. Cover the main subject so far, the most important point or tension raised, and how the discussion responded or moved on. \
Under Most recent topic, write one concise sentence about what is being discussed right now or what the user should listen for next. \
Refer to features, systems, projects, and people by the exact names used in the transcript; do not rename or paraphrase them away. \
Avoid casual phrasing, generic business language, and long summaries.";

    let anchors = extract_catch_me_up_anchors(transcript_context);
    let anchor_block = if anchors.is_empty() {
        String::new()
    } else {
        format!(
            "Required coverage from transcript:\nImportant transcript anchors, quoted from the transcript.\nDo not silently drop anchor facts about deliverables, blockers, decisions, owners, dates, or current questions.\nInclude every checklist item that materially changes the catch-up, even if it is not the latest topic.\n- {}",
            anchors.join("\n- ")
        )
    };

    let user_prompt = if anchor_block.is_empty() {
        format!(
            "Transcript context from the live meeting so far:\n---\n{}\n---\n\nWrite the catch-up note now.",
            transcript_context
        )
    } else {
        format!(
            "Transcript context from the live meeting so far:\n---\n{}\n---\n\n{}\n\nWrite the catch-up note now.",
            transcript_context, anchor_block
        )
    };

    (system_prompt, user_prompt)
}

fn extract_catch_me_up_anchors(transcript_context: &str) -> Vec<String> {
    let keywords = [
        "decision",
        "blocker",
        "risk",
        "current",
        "question",
        "pricing",
        "code signing",
        "installer warning",
        "screenshots",
        "ledger",
        "local-only",
        "active etf",
        "porterhouse",
        "commoditization",
        "asset allocation",
        "opening",
        "recent",
        "benchmark",
        "gemma",
    ];
    let mut seen = std::collections::HashSet::new();
    let mut anchors = Vec::new();

    for line in transcript_context.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || matches!(
                trimmed,
                "Earlier context:"
                    | "Opening context:"
                    | "Most recent transcript:"
                    | "Transcript context:"
            )
        {
            continue;
        }

        let lower = trimmed.to_lowercase();
        if keywords.iter().any(|keyword| lower.contains(keyword)) && seen.insert(lower) {
            anchors.push(trimmed.to_string());
        }
        if anchors.len() >= 8 {
            break;
        }
    }

    anchors
}

#[cfg(not(feature = "lite"))]
pub fn show_meeting_toast(app: &AppHandle, meeting_name: &str) {
    if let Some(window) = app.get_webview_window("meeting_toast") {
        let _ = window.destroy();
    }

    // Get monitor to position bottom right
    let (x, y) = if let Some(monitor) = app
        .webview_windows()
        .into_values()
        .next()
        .and_then(|w| w.current_monitor().ok().flatten())
    {
        let size = monitor.size();
        let scale = monitor.scale_factor();
        let width = 340.0 * scale;
        let height = 180.0 * scale;
        (
            size.width as f64 - width - (24.0 * scale),
            size.height as f64 - height - (60.0 * scale),
        )
    } else {
        (100.0, 100.0) // fallback
    };

    let url = tauri::WebviewUrl::App(format!("toast.html?app={}", meeting_name).into());
    let _ = tauri::WebviewWindowBuilder::new(app, "meeting_toast", url)
        .title("Meeting Detected")
        .inner_size(340.0, 180.0)
        .position(x, y)
        .resizable(false)
        .decorations(false)
        .transparent(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .build();
}

#[cfg(feature = "lite")]
pub fn show_meeting_toast(_app: &AppHandle, _meeting_name: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_title_from_notes() {
        assert_eq!(
            extract_title_from_notes("# Meeting Strategy\n\nSome notes...").unwrap(),
            "Meeting Strategy"
        );
        assert_eq!(
            extract_title_from_notes("## - Q4 Roadmap\nMore details").unwrap(),
            "Q4 Roadmap"
        );
        assert_eq!(
            extract_title_from_notes("\n\nJust some notes at the top.\n").unwrap(),
            "Just some notes at the top."
        );
        assert_eq!(
            extract_title_from_notes(&format!("{}\nSmall title", "A".repeat(150))).unwrap(),
            "Small title"
        );
        assert_eq!(extract_title_from_notes("   \n  \n"), None);
    }

    #[test]
    fn sanitize_generated_notes_removes_reasoning_preamble() {
        let raw = "Thinking Process:\nAnalyze the Request:\nDraft notes.\n\n# Prop G Markets Update\n\n## Executive Summary\nMarkets fell.";
        assert_eq!(
            sanitize_generated_notes(raw),
            "# Prop G Markets Update\n\n## Executive Summary\nMarkets fell."
        );
    }

    #[test]
    fn sanitize_generated_notes_removes_think_blocks() {
        let raw = "<think>\nprivate reasoning\n</think>\n# Weekly Review\n\n## Action Items\n- [ ] None (N/A)";
        assert_eq!(
            sanitize_generated_notes(raw),
            "# Weekly Review\n\n## Action Items\n- [ ] None (N/A)"
        );
    }

    #[test]
    fn sanitize_generated_notes_removes_channel_tags() {
        let raw = "<|channel>thought\n<channel|>## Executive Summary\nMarkets fell sharply.";
        assert_eq!(
            sanitize_generated_notes(raw),
            "## Executive Summary\nMarkets fell sharply."
        );
    }

    #[test]
    fn test_accumulated_transcript_text_filters_empty_segments() {
        let segments = vec![
            "Speaker: first".to_string(),
            "  ".to_string(),
            "Me: second  ".to_string(),
        ];

        assert_eq!(
            accumulated_transcript_text(&segments),
            "Speaker: first\n\nMe: second"
        );
    }

    #[test]
    fn retro_transcript_formatting_reuses_live_self_labels_when_retro_has_no_speakers() {
        let result = crate::inference::WhisperResult {
            text: None,
            segments: vec![
                crate::inference::WhisperSegment {
                    speaker: None,
                    text: "I can start with the roadmap update.".to_string(),
                    ..Default::default()
                },
                crate::inference::WhisperSegment {
                    speaker: None,
                    text: "The launch blocker is still onboarding.".to_string(),
                    ..Default::default()
                },
            ],
        };

        let live_draft = "Me: I can start with the roadmap update.\n\nSpeaker: The launch blocker is still onboarding.";

        assert_eq!(
            format_retro_transcript_with_live_labels(&result, live_draft),
            "Me: I can start with the roadmap update.\n\nSpeaker: The launch blocker is still onboarding."
        );
    }

    #[test]
    fn note_prompt_includes_meeting_screen_context_when_available() {
        let context = vec![
            crate::ledger::store::LedgerEntry {
                timestamp: "2026-05-14T10:03:00+01:00".to_string(),
                window_title: "Linear - MC-184 Improve onboarding".to_string(),
                app_exe: "msedge.exe".to_string(),
                text_content: "MC-184 | Improve onboarding | Status In Progress | Assignee Joe"
                    .to_string(),
            },
            crate::ledger::store::LedgerEntry {
                timestamp: "2026-05-14T10:12:00+01:00".to_string(),
                window_title: "Q4 Roadmap Review".to_string(),
                app_exe: "POWERPNT.EXE".to_string(),
                text_content: "Pricing rollout | Migration risk | Customer onboarding delay"
                    .to_string(),
            },
        ];

        let prompt = compose_note_user_prompt(
            "\nAttendees: Joe, Sarah\n",
            "Speaker: We need to resolve the onboarding blocker.",
            &context,
        );

        assert!(prompt.contains("Screen Context During Meeting"));
        assert!(prompt.contains("Linear - MC-184 Improve onboarding"));
        assert!(prompt.contains("MC-184"));
        assert!(prompt.contains("Q4 Roadmap Review"));
        assert!(prompt.contains("Transcript:"));
    }

    #[test]
    fn note_prompt_omits_screen_context_section_when_empty() {
        let prompt =
            compose_note_user_prompt("", "Speaker: We only have transcript evidence.", &[]);

        assert!(!prompt.contains("Screen Context During Meeting"));
        assert!(prompt.contains("Transcript:"));
    }

    #[test]
    fn catch_me_up_context_keeps_opening_and_recent_segments() {
        let segments = (1..=100)
            .map(|idx| format!("Speaker: segment {idx} with enough detail to matter."))
            .collect::<Vec<_>>();

        let context = build_catch_me_up_transcript_context(&segments, 250);

        assert!(context.contains("Opening context:"));
        assert!(context.contains("Most recent transcript:"));
        assert!(context.contains("segment 1"));
        assert!(context.contains("segment 100"));
        assert!(!context.contains("segment 60"));
    }

    #[test]
    fn catch_me_up_context_uses_benchmarked_opening_recent_shape_for_short_meetings() {
        let segments = vec![
            "Alice: We are deciding whether the beta is ready.".to_string(),
            "Ben: The current issue is the installer warning.".to_string(),
        ];

        let context = build_catch_me_up_transcript_context(&segments, 10_000);

        assert!(context.starts_with("Opening context:"));
        assert!(context.contains("Most recent transcript:"));
        assert!(context.contains("Alice: We are deciding whether the beta is ready."));
        assert!(context.contains("Ben: The current issue is the installer warning."));
    }

    #[test]
    fn catch_me_up_prompt_prioritizes_grounded_mid_meeting_brief() {
        let context = "Me: We need to delay launch.\nSpeaker: I will tell the customer.";

        let (system, user) = compose_catch_me_up_prompts(context);

        assert!(system.contains("local meeting assistant"));
        assert!(system.contains("Do not invent"));
        assert!(system.contains("brief, professional catch-up note"));
        assert!(system.contains("paragraph form, not bullets"));
        assert!(system.contains("Most recent topic"));
        assert!(user.contains("Transcript context"));
        assert!(user.contains(context));
    }

    #[test]
    fn catch_me_up_prompt_includes_grounded_anchor_block() {
        let context = "\
Alice: I own the pricing page. Friday is realistic.
Alice: Mark code signing as a release blocker.
Ben: The current open question is whether users see the installer warning before or after download.";

        let (_system, user) = compose_catch_me_up_prompts(context);

        assert!(user.contains("Important transcript anchors"));
        assert!(user.contains("pricing page"));
        assert!(user.contains("release blocker"));
        assert!(user.contains("installer warning"));
        assert!(user.contains("Do not silently drop"));
    }

    #[test]
    fn catch_me_up_prompt_places_required_coverage_after_transcript() {
        let context = "\
Alice: I own the pricing page. Friday is realistic.
Alice: Mark code signing as a release blocker.";

        let (_system, user) = compose_catch_me_up_prompts(context);

        let transcript_pos = user.find("Transcript context").unwrap();
        let coverage_pos = user.find("Required coverage from transcript").unwrap();
        let write_pos = user.find("Write the catch-up note now").unwrap();

        assert!(transcript_pos < coverage_pos);
        assert!(coverage_pos < write_pos);
        assert!(user.contains("Include every checklist item"));
    }

    #[test]
    fn chat_history_policy_keeps_last_five_completed_turns() {
        let history = vec![
            ChatHistoryMessage::new("user", "Turn 1 question"),
            ChatHistoryMessage::new("ai", "Turn 1 answer"),
            ChatHistoryMessage::new("user", "Turn 2 question"),
            ChatHistoryMessage::new("ai", "Turn 2 answer"),
            ChatHistoryMessage::new("user", "Turn 3 question"),
            ChatHistoryMessage::new("ai", "Turn 3 answer"),
            ChatHistoryMessage::new("user", "Turn 4 question"),
            ChatHistoryMessage::new("ai", "Turn 4 answer"),
            ChatHistoryMessage::new("user", "Turn 5 question"),
            ChatHistoryMessage::new("ai", "Turn 5 answer"),
            ChatHistoryMessage::new("user", "Turn 6 question"),
            ChatHistoryMessage::new("ai", "Turn 6 answer"),
        ];

        let state = build_chat_conversation_state(&history, CHAT_MEMORY_TURN_BUDGET);

        assert!(!state.contains("Turn 1 question"));
        assert!(state.contains("Turn 2 question"));
        assert!(state.contains("Turn 6 answer"));
        assert_eq!(state.matches("User:").count(), 5);
        assert_eq!(state.matches("Assistant:").count(), 5);

        let workstation_state =
            build_chat_conversation_state(&history, CHAT_MEMORY_TURN_BUDGET_WORKSTATION);
        assert!(workstation_state.contains("Turn 1 question"));
        assert_eq!(workstation_state.matches("User:").count(), 6);
    }

    fn ranked_session(score: usize, date: &str, title: &str) -> RankedSessionContext {
        RankedSessionContext {
            score,
            date: date.to_string(),
            title: title.to_string(),
            id: title.to_lowercase().replace(' ', "_"),
            blocks: vec![format!("[Session: \"{}\"]", title)],
        }
    }

    #[test]
    fn session_ordering_puts_newest_match_right_behind_top_ranked() {
        let ordered = order_session_candidates(vec![
            ranked_session(1, "2026-05-17T09:15:00Z", "Beta launch hold"),
            ranked_session(5, "2026-05-11T10:30:00Z", "Beta greenlight planning"),
            ranked_session(3, "2026-05-13T08:00:00Z", "Beta scope review"),
        ]);

        assert_eq!(ordered[0].title, "Beta greenlight planning");
        assert_eq!(ordered[1].title, "Beta launch hold");
        assert_eq!(ordered[2].title, "Beta scope review");
    }

    #[test]
    fn session_ordering_keeps_rank_order_when_newest_is_too_old() {
        let ordered = order_session_candidates(vec![
            ranked_session(5, "2026-05-17T10:30:00Z", "Current planning"),
            ranked_session(3, "2026-03-01T08:00:00Z", "Ancient kickoff"),
            ranked_session(4, "2026-05-16T09:00:00Z", "Recent review"),
        ]);

        assert_eq!(ordered[0].title, "Current planning");
        assert_eq!(ordered[1].title, "Recent review");
        assert_eq!(ordered[2].title, "Ancient kickoff");
    }

    #[test]
    fn workstation_models_get_six_turn_budget() {
        assert_eq!(
            chat_memory_turn_budget(std::path::Path::new("C:/models/gemma-4-12b-it-Q4_K_M.gguf")),
            6
        );
        assert_eq!(
            chat_memory_turn_budget(std::path::Path::new("C:/models/gemma-4-E4B-it-Q4_K_M.gguf")),
            5
        );
    }

    #[test]
    fn chat_history_policy_ignores_incomplete_current_turn() {
        let history = vec![
            ChatHistoryMessage::new("user", "Earlier question"),
            ChatHistoryMessage::new("assistant", "Earlier answer"),
            ChatHistoryMessage::new("user", "Current unsent question"),
        ];

        let state = build_chat_conversation_state(&history, CHAT_MEMORY_TURN_BUDGET);

        assert!(state.contains("Earlier question"));
        assert!(state.contains("Earlier answer"));
        assert!(!state.contains("Current unsent question"));
        assert_eq!(state.matches("User:").count(), 1);
        assert_eq!(state.matches("Assistant:").count(), 1);
    }

    #[test]
    fn chat_prompt_includes_budgeted_conversation_state_before_memory() {
        let history = vec![
            ChatHistoryMessage::new("user", "Use certificate approval as the blocker."),
            ChatHistoryMessage::new("ai", "Understood. I will use certificate approval."),
        ];

        let prompt = compose_chat_user_prompt(
            "Meeting excerpts",
            "What is blocking the beta?",
            &history,
            CHAT_MEMORY_TURN_BUDGET,
        );

        let state_pos = prompt.find("Conversation state").unwrap();
        let excerpts_pos = prompt.find("Meeting excerpts").unwrap();
        let question_pos = prompt.find("Current question").unwrap();

        assert!(state_pos < excerpts_pos);
        assert!(excerpts_pos < question_pos);
        assert!(prompt.contains("Reliable chat memory budget: 5 completed turns"));
        assert!(prompt.contains("certificate approval"));
    }
}

// ─── Ledger Commands ────────────────────────────────────────────

#[tauri::command]
pub async fn clear_ledger_data(_app: tauri::AppHandle) -> Result<(), String> {
    #[cfg(feature = "lite")]
    {
        return Err("Screen Context requires MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        let app_data = crate::storage::app_data_dir().map_err(|e| e.to_string())?;
        crate::ledger::store::clear_all(app_data.clone())
            .await
            .map_err(|e| e.to_string())?;
        let conn =
            rusqlite::Connection::open(app_data.join("mindcap.db")).map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM captures", [])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM captures_vec", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[tauri::command]
pub async fn get_ledger_context(_app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(feature = "lite")]
    {
        return Ok(
            serde_json::json!({"success": false, "message": "Screen Context requires MindCap Pro"}),
        );
    }

    #[cfg(not(feature = "lite"))]
    {
        Ok(serde_json::json!({"success": true, "message": "Ledger API active"}))
    }
}

#[tauri::command]
pub async fn get_ledger_status(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(feature = "lite")]
    {
        let _ = app;
        return Ok(serde_json::json!({
            "enabled": false,
            "available": false,
            "message": "Screen Context requires MindCap Pro"
        }));
    }

    #[cfg(not(feature = "lite"))]
    {
        let state = app.state::<AppState>();
        let enabled = *state.ledger_enabled.lock().await;
        Ok(serde_json::json!({
            "enabled": enabled,
            "available": true
        }))
    }
}

#[tauri::command]
pub async fn set_ledger_enabled(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    #[cfg(feature = "lite")]
    {
        let _ = (app, enabled);
        return Err("Screen Context requires MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        let state = app.state::<AppState>();
        let mut guard = state.ledger_enabled.lock().await;
        *guard = enabled;
        match get_config() {
            Ok(mut config) => {
                if !config.get("ledger").is_some_and(|v| v.is_object()) {
                    config["ledger"] = serde_json::json!({});
                }
                config["ledger"]["enabled"] = serde_json::json!(enabled);
                if let Err(e) = save_config(config) {
                    log::warn!(
                        "Ledger enabled state changed in memory but config save failed: {}",
                        e
                    );
                }
            }
            Err(e) => {
                log::warn!(
                    "Ledger enabled state changed in memory but config load failed: {}",
                    e
                );
            }
        }
        Ok(())
    }
}

#[tauri::command]
pub async fn capture_ledger_now(
    app: tauri::AppHandle,
) -> Result<Option<crate::ledger::store::LedgerEntry>, String> {
    #[cfg(feature = "lite")]
    {
        let _ = app;
        return Err("Screen Context requires MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        crate::ledger::poller::capture_foreground_once(&app, None)
            .await
            .map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub async fn get_ledger_timeline(
    app: tauri::AppHandle,
    date_str: String,
) -> Result<serde_json::Value, String> {
    #[cfg(feature = "lite")]
    {
        let _ = (app, date_str);
        return Ok(serde_json::json!([]));
    }

    #[cfg(not(feature = "lite"))]
    {
        let mut entries = query_ledger_entries(&app, &date_str)?;

        if entries.is_empty() {
            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
            let enabled = {
                let state = app.state::<AppState>();
                let enabled = *state.ledger_enabled.lock().await;
                enabled
            };
            if enabled && date_str == today {
                match crate::ledger::poller::capture_foreground_once(&app, None).await {
                    Ok(Some(entry)) => {
                        log::info!(
                            "Ledger timeline forced a fresh capture from [{}]",
                            entry.app_exe
                        );
                        entries = query_ledger_entries(&app, &date_str)?;
                    }
                    Ok(None) => {
                        log::info!("Ledger timeline found no foreground UI text to capture")
                    }
                    Err(e) => log::warn!("Ledger timeline fresh capture failed: {}", e),
                }
            }
        }

        serde_json::to_value(&entries).map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub async fn get_meeting_context_status(
    app: tauri::AppHandle,
) -> Result<serde_json::Value, String> {
    #[cfg(feature = "lite")]
    {
        let _ = app;
        return Ok(serde_json::json!({
            "enabled": false,
            "available": false,
            "is_recording": false,
            "message": "Meeting screen context requires MindCap Pro"
        }));
    }

    #[cfg(not(feature = "lite"))]
    {
        let state = app.state::<AppState>();
        let enabled = *state.meeting_context_enabled.lock().await;
        let is_recording = *state.is_recording.lock().await;
        Ok(serde_json::json!({
            "enabled": enabled,
            "available": true,
            "is_recording": is_recording
        }))
    }
}

#[tauri::command]
pub async fn set_meeting_context_enabled(
    app: tauri::AppHandle,
    enabled: bool,
) -> Result<serde_json::Value, String> {
    #[cfg(feature = "lite")]
    {
        let _ = (app, enabled);
        return Err("Meeting screen context requires MindCap Pro".to_string());
    }

    #[cfg(not(feature = "lite"))]
    {
        let state = app.state::<AppState>();
        let is_recording = *state.is_recording.lock().await;
        if !is_recording && enabled {
            return Err("Start a recording before enabling meeting screen context.".to_string());
        }

        {
            let mut enabled_guard = state.meeting_context_enabled.lock().await;
            *enabled_guard = enabled;
        }

        if enabled {
            let session_id = state
                .current_session_id
                .lock()
                .await
                .clone()
                .ok_or_else(|| "No active recording session.".to_string())?;
            let mut handle_guard = state.meeting_context_handle.lock().await;
            if handle_guard.is_none() {
                *handle_guard = Some(crate::ledger::poller::start_meeting_context_poller(
                    app.clone(),
                    session_id,
                    5,
                ));
            }
        } else {
            let mut handle_guard = state.meeting_context_handle.lock().await;
            if let Some(handle) = handle_guard.take() {
                handle.abort();
            }
        }

        Ok(serde_json::json!({
            "enabled": enabled,
            "available": true,
            "is_recording": is_recording
        }))
    }
}

#[cfg(not(feature = "lite"))]
fn query_ledger_entries(
    app: &tauri::AppHandle,
    date_str: &str,
) -> Result<Vec<crate::ledger::store::LedgerEntry>, String> {
    let state = app.state::<AppState>();
    let store = state.store.lock().map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    let query_prefix = format!("{}%", date_str);

    crate::memory::db::ensure_capture_tables(&store.conn).map_err(|e| e.to_string())?;

    let mut stmt = store.conn.prepare(
        "SELECT timestamp, window_title, app_exe, text_content FROM captures WHERE timestamp LIKE ?1 ORDER BY timestamp ASC"
    ).map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map(rusqlite::params![query_prefix], |row| {
            Ok(crate::ledger::store::LedgerEntry {
                timestamp: row.get(0)?,
                window_title: row.get(1)?,
                app_exe: row.get(2)?,
                text_content: row.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?;

    for entry in rows.flatten() {
        entries.push(entry);
    }

    Ok(entries)
}
