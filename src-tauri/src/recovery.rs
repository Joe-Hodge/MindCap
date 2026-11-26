use crate::inference::MultimodalEngine;
use crate::session_store::{Session, SessionStore};
use std::fs;
use std::path::Path;
use tauri::{AppHandle, Emitter};

pub fn scan_recordings_for_crashes(
    app_data: &Path,
    store: &SessionStore,
    app: &AppHandle,
) -> Vec<String> {
    let recordings_dir = app_data.join("recordings");
    if !recordings_dir.exists() {
        return vec![];
    }

    let mut recovered_sessions = vec![];

    if let Ok(entries) = fs::read_dir(&recordings_dir) {
        for entry in entries.flatten() {
            let file_name = entry.file_name();
            let file_name_str = file_name.to_string_lossy();

            if (file_name_str.ends_with("_mixed.wav")
                || file_name_str.ends_with("_mic.wav")
                || file_name_str.ends_with("_sys.wav"))
                && !file_name_str.contains("tmp")
                && !file_name_str.contains("import")
            {
                let timestamp = file_name_str
                    .trim_end_matches("_mixed.wav")
                    .trim_end_matches("_mic.wav")
                    .trim_end_matches("_sys.wav")
                    .trim_end_matches(".wav");

                let id_matches =
                    timestamp.len() >= 15 && timestamp.chars().take(8).all(|c| c.is_ascii_digit());

                if id_matches {
                    let existing = store.get(timestamp).ok().flatten();
                    if existing.is_none() {
                        log::warn!("Found orphan recording: {} - recovering session", timestamp);

                        let recovered_wav = {
                            let mixed = recordings_dir.join(format!("{}_mixed.wav", timestamp));
                            let mic = recordings_dir.join(format!("{}_mic.wav", timestamp));
                            if mixed.exists() {
                                mixed
                            } else {
                                mic
                            }
                        };

                        if recovered_wav.exists() {
                            let app_clone = app.clone();
                            let timestamp_clone = timestamp.to_string();
                            let app_data_clone = app_data.to_path_buf();

                            std::thread::spawn(move || {
                                let rt = tokio::runtime::Runtime::new().unwrap();
                                rt.block_on(async {
                                    match MultimodalEngine::transcribe_retroactive(
                                        &app_clone,
                                        recovered_wav.clone(),
                                    )
                                    .await
                                    {
                                        Ok(result) => {
                                            let transcript_text = result.format_transcript();

                                            let _ = crate::storage::write_transcript(
                                                &app_data_clone,
                                                &timestamp_clone,
                                                &transcript_text,
                                            );

                                            let store: Option<SessionStore> =
                                                SessionStore::new(app_data_clone.clone()).ok();

                                            if let Some(s) = store {
                                                let _ = s.update_transcript(
                                                    &timestamp_clone,
                                                    &transcript_text,
                                                );
                                            }

                                            let _ = app_clone
                                                .emit("recording-recovered", &timestamp_clone);
                                        }
                                        Err(e) => {
                                            log::error!(
                                                "Failed to transcribe recovered recording: {}",
                                                e
                                            );
                                        }
                                    }
                                });
                            });
                        }

                        let session = Session {
                            id: timestamp.to_string(),
                            title: "Recovered Recording (Crash)".to_string(),
                            date: chrono::Utc::now().to_rfc3339(),
                            duration: 0.0,
                            labels: vec!["recovered".to_string()],
                            attendees: vec![],
                            notes: None,
                            meeting_type: "general".to_string(),
                            audio_file: {
                                let mixed = recordings_dir.join(format!("{}_mixed.wav", timestamp));
                                if mixed.exists() {
                                    mixed.to_string_lossy().to_string()
                                } else {
                                    recordings_dir
                                        .join(format!("{}_mic.wav", timestamp))
                                        .to_string_lossy()
                                        .to_string()
                                }
                            },
                            video_file: String::new(),
                            has_note: false,
                            has_transcript: false,
                            transcript: None,
                            is_stared: false,
                            user_note: None,
                            unconfirmed_speakers: None,
                        };

                        if store.insert(session).is_ok() {
                            recovered_sessions.push(timestamp.to_string());
                        }
                    }
                }
            }
        }
    }

    if !recovered_sessions.is_empty() {
        let _ = app.emit("crash-recovery-complete", &recovered_sessions);
    }

    recovered_sessions
}
