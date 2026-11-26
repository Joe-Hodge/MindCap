use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::DialogExt;

pub async fn import_file(app: &AppHandle) -> Result<String, String> {
    let app_data = crate::storage::app_data_dir().map_err(|e| e.to_string())?;
    let recordings_dir = crate::storage::recordings_dir(&app_data).map_err(|e| e.to_string())?;

    let file_path = app
        .dialog()
        .file()
        .add_filter(
            "Media Files",
            &["mp3", "mp4", "wav", "m4a", "ogg", "flac", "webm", "mov"],
        )
        .add_filter("Audio Files", &["mp3", "wav", "m4a", "ogg", "flac"])
        .set_title("Import Audio/Video File")
        .blocking_pick_file();

    let selected_path = match file_path {
        Some(path) => path,
        None => return Err("No file selected".to_string()),
    };

    let selected_path_str = selected_path.to_string();
    let file_name = std::path::Path::new(&selected_path_str)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("imported_file");

    let session_id = format!("import_{}", chrono::Utc::now().format("%Y%m%d_%H%M%S"));
    let output_wav = recordings_dir.join(format!("{}_mixed.wav", session_id));

    // Emit initial progress
    let _ = app.emit(
        "import-progress",
        serde_json::json!({
            "stage": "preparing",
            "percent": 0,
            "message": "Preparing to import..."
        }),
    );

    if which::which("ffmpeg").is_err() {
        return Err(
            "FFmpeg not found. Please install FFmpeg and ensure it's in your PATH.".to_string(),
        );
    }

    // Create session early so user sees it in the list
    let store = match crate::session_store::SessionStore::new(app_data.clone()) {
        Ok(s) => s,
        Err(e) => return Err(format!("Failed to create session store: {}", e)),
    };

    store
        .create(&session_id, file_name, "general")
        .map_err(|e| e.to_string())?;

    let _ = app.emit(
        "import-progress",
        serde_json::json!({
            "stage": "converting",
            "percent": 5,
            "message": "Converting audio format..."
        }),
    );

    // Run FFmpeg with progress reporting
    let mut ffmpeg_cmd = Command::new("ffmpeg");
    ffmpeg_cmd
        .args([
            "-y",
            "-i",
            &selected_path_str,
            "-af",
            "loudnorm,aresample=16000",
            "-ac",
            "1",
            "-progress",
            "pipe:1",   // Output progress to stdout
            "-nostats", // Don't output stats to stderr
            output_wav.to_str().unwrap(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = ffmpeg_cmd
        .spawn()
        .map_err(|e| format!("Failed to start FFmpeg: {}", e))?;

    // Read FFmpeg progress
    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        let mut last_percent = 5u32;
        let mut last_emit_time = std::time::Instant::now();

        for line in reader.lines().map_while(Result::ok) {
            // Parse progress lines like "out_time_us=1234567890000" (microseconds!)
            if line.starts_with("out_time_us=") {
                if let Some(time_str) = line.split('=').nth(1) {
                    if let Ok(time_us) = time_str.parse::<i64>() {
                        // Convert microseconds to seconds
                        let time_seconds = time_us / 1_000_000;
                        let minutes = time_seconds / 60;
                        let seconds = time_seconds % 60;

                        // Estimate progress (assuming 45 minute file = 2700 seconds)
                        // Maps 0-2700 seconds to 5-40% progress
                        let estimated_percent = ((time_seconds as f64 / 2700.0) * 35.0) as u32 + 5;
                        let clamped_percent = estimated_percent.clamp(5, 40);

                        // Emit every 2 seconds or when percent changes by 5%
                        if clamped_percent > last_percent || last_emit_time.elapsed().as_secs() >= 2
                        {
                            last_percent = clamped_percent;
                            last_emit_time = std::time::Instant::now();
                            let _ = app.emit("import-progress", serde_json::json!({
                                    "stage": "converting",
                                    "percent": clamped_percent,
                                    "message": format!("Converting audio... ({}:{:02} processed)", minutes, seconds)
                                }));
                        }
                    }
                }
            }
        }
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Failed to run FFmpeg: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // Clean up the session we created
        let _ = store.delete(&session_id);
        return Err(format!("FFmpeg failed: {}", stderr));
    }

    let _ = store.update_audio(
        &session_id,
        Some(output_wav.to_string_lossy().to_string()),
        None,
        None,
    );

    let _ = app.emit("import-progress", serde_json::json!({
        "stage": "transcribing",
        "percent": 45,
        "message": "Transcribing with AI..."
    }));

    // Run transcription — the parakeet worker emits transcription-progress events
    // which the frontend bridges into the import progress bar.
    let result: anyhow::Result<crate::inference::WhisperResult> =
        crate::inference::MultimodalEngine::transcribe_retroactive(
            app,
            output_wav.clone(),
        )
        .await;

    match result {
        Ok(transcription_result) => {
            let transcript_text = transcription_result.format_transcript();

            if !transcript_text.is_empty() {
                crate::storage::write_transcript(&app_data, &session_id, &transcript_text)
                    .map_err(|e| e.to_string())?;
                store
                    .update_transcript(&session_id, &transcript_text)
                    .map_err(|e| e.to_string())?;
            }

            let _ = app.emit(
                "import-progress",
                serde_json::json!({
                    "stage": "complete",
                    "percent": 100,
                    "message": "Import complete!"
                }),
            );

            Ok(session_id)
        }
        Err(e) => {
            // Clean up the orphaned session on transcription failure
            let _ = store.delete(&session_id);

            let _ = app.emit(
                "import-progress",
                serde_json::json!({
                    "stage": "error",
                    "percent": 0,
                    "message": format!("Transcription failed: {}", e)
                }),
            );
            Err(format!("Transcription failed: {}", e))
        }
    }
}

// Helper function to get audio file duration using ffprobe if available, or estimate from file size
#[allow(dead_code)]
fn get_audio_duration(path: &std::path::Path) -> Option<u64> {
    // Try ffprobe first
    if let Ok(output) = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            path.to_str()?,
        ])
        .output()
    {
        if output.status.success() {
            let duration_str = String::from_utf8_lossy(&output.stdout);
            if let Ok(duration_secs) = duration_str.trim().parse::<f64>() {
                return Some(duration_secs as u64);
            }
        }
    }

    // Fallback: estimate based on file size (rough approximation for 16kHz mono WAV)
    if let Ok(metadata) = std::fs::metadata(path) {
        let file_size = metadata.len();
        // 16kHz mono WAV = 32000 bytes per second (16-bit samples)
        let estimated_secs = file_size / 32000;
        return Some(estimated_secs);
    }

    None
}
