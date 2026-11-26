use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter};
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct WhisperOffsets {
    #[serde(default)]
    pub from: i64,
    #[serde(default)]
    pub to: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct WhisperToken {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub offsets: WhisperOffsets,
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub p: f64,
    #[serde(default)]
    pub word: Option<String>,
    #[serde(default)]
    pub start: Option<f64>,
    #[serde(default)]
    pub end: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct WhisperSegment {
    #[serde(default)]
    pub offsets: WhisperOffsets,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub tokens: Option<serde_json::Value>,
    #[serde(default)]
    pub words: Option<Vec<WhisperToken>>,
    #[serde(default)]
    pub start: Option<f64>,
    #[serde(default)]
    pub end: Option<f64>,
    pub speaker: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct WhisperResult {
    pub text: Option<String>,
    #[serde(alias = "transcription")]
    pub segments: Vec<WhisperSegment>,
}

impl WhisperResult {
    pub fn format_transcript(&self) -> String {
        let mut merged_blocks = Vec::new();
        let mut current_speaker = String::new();
        let mut current_text = String::new();

        for seg in &self.segments {
            let spk = seg.speaker.clone().unwrap_or_else(|| "Speaker".to_string());

            if spk == current_speaker {
                if !current_text.is_empty() && !current_text.ends_with(' ') {
                    current_text.push(' ');
                }
                current_text.push_str(seg.text.trim());
            } else {
                if !current_speaker.is_empty() && !current_text.is_empty() {
                    merged_blocks.push(format!("{}: {}", current_speaker, current_text.trim()));
                }
                current_speaker = spk;
                current_text = seg.text.trim().to_string();
            }
        }
        if !current_speaker.is_empty() && !current_text.is_empty() {
            merged_blocks.push(format!("{}: {}", current_speaker, current_text.trim()));
        }

        merged_blocks.join("\n\n")
    }
}

// ─── Live Transcription (Stream) ─────────────────────────

/// Encode an i16 PCM buffer into a complete WAV byte vector in memory.
#[cfg(test)]
fn encode_wav_buffer(samples: &[i16]) -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    {
        let mut writer = hound::WavWriter::new(&mut cursor, spec).unwrap();
        for &sample in samples {
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
    }
    cursor.into_inner()
}

struct SafeRecognizer(sherpa_onnx::OnlineRecognizer);
unsafe impl Send for SafeRecognizer {}
unsafe impl Sync for SafeRecognizer {}

struct SafeStream(sherpa_onnx::OnlineStream);
unsafe impl Send for SafeStream {}
unsafe impl Sync for SafeStream {}

// ─── Retroactive Transcription (Post-Recording) ─────────

pub struct MultimodalEngine;

fn get_worker_paths() -> Result<(PathBuf, PathBuf)> {
    let mut exe_dir = std::env::current_exe()?;
    exe_dir.pop();

    // Worker binary: built by cargo alongside the main exe
    let worker_exe = resolve_sibling_binary(&exe_dir, "mindcap-asr-worker.exe")
        .ok_or_else(|| anyhow!("mindcap-asr-worker.exe not found near {:?}", exe_dir))?;

    // parakeet.dll: staged by build.rs next to the exe
    let dll_path = resolve_sibling_binary(&exe_dir, "parakeet.dll")
        .ok_or_else(|| anyhow!("parakeet.dll not found near {:?}. Ensure DLLs are staged in src-tauri/ and rebuild.", exe_dir))?;

    Ok((worker_exe, dll_path))
}

/// Search for a file next to the executable, in the parent dir, and in deps/.
/// Covers `cargo run` (target/debug/) and release bundle layouts.
fn resolve_sibling_binary(exe_dir: &std::path::Path, name: &str) -> Option<PathBuf> {
    // 1. Same directory as the executable (release + bundled builds)
    let candidate = exe_dir.join(name);
    if candidate.exists() {
        return Some(candidate);
    }
    // 2. Parent directory (some cargo layouts put bins one level up)
    if let Some(parent) = exe_dir.parent() {
        let candidate = parent.join(name);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    // 3. deps/ subdirectory (cargo puts dependency binaries here)
    let candidate = exe_dir.join("deps").join(name);
    if candidate.exists() {
        return Some(candidate);
    }
    None
}

impl MultimodalEngine {
    async fn transcribe_via_parakeet_worker(
        app: &AppHandle,
        audio_path: &std::path::Path,
    ) -> Result<WhisperResult> {
        use tauri::Manager;
        let state = app.state::<crate::AppState>();
        let pipeline_start = std::time::Instant::now();

        let (worker_exe, dll_path) = get_worker_paths()?;
        log::info!("[retro] Worker binary: {:?}", worker_exe);
        log::info!("[retro] parakeet.dll: {:?}", dll_path);

        let app_data = crate::storage::app_data_dir()?;
        let models_dir = crate::storage::models_dir(&app_data);

        let model_path = models_dir.join("tdt-0.6b-v2-q8_0.gguf");
        if !model_path.exists() {
            return Err(anyhow!(
                "Parakeet GGUF model not found at {:?}. Download it to the models directory.",
                model_path
            ));
        }

        log::info!("[scheduler] Querying scheduler to start parakeet ASR...");
        let guard = crate::scheduler::GpuScheduler::start_asr(&state).await?;

        let temp_dir = app_data.join("recordings").join("chunks_temp");
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir)?;

        log::info!("[retro] Segmenting audio path: {:?}", audio_path);
        let chunks_info = crate::segmenter::segment_audio(audio_path, &temp_dir, 45.0, 5.0)?;
        log::info!("[retro] Segmented into {} chunks", chunks_info.len());

        // Resolve the directory containing parakeet.dll so the worker can find
        // GGML backend DLLs (ggml.dll, ggml-cuda.dll, etc.) at runtime.
        let dll_dir = dll_path.parent().unwrap_or(std::path::Path::new("."));
        let mut path_val = std::env::var("PATH").unwrap_or_default();
        // Prepend the DLL directory (and its bin/ subdirectory) to PATH
        let dll_dir_str = dll_dir.to_string_lossy();
        path_val = format!("{};{}\\bin;{}", dll_dir_str, dll_dir_str, path_val);

        // Clone values for the spawn_blocking closure
        let worker_exe_c = worker_exe.clone();
        let dll_path_c = dll_path.clone();
        let model_path_c = model_path.clone();
        let chunks_info_c = chunks_info.clone();
        let app_c = app.clone();

        let worker_result = tokio::task::spawn_blocking(move || -> Result<(Vec<crate::segmenter::ChunkResult>, Vec<f64>, f64)> {
            use std::process::{Command, Stdio};
            use std::io::{Write, BufRead};

            let mut cmd = Command::new(&worker_exe_c);
            cmd.arg(&dll_path_c)
               .arg(&model_path_c)
               .stdin(Stdio::piped())
               .stdout(Stdio::piped())
               .stderr(Stdio::inherit())
               .env("PATH", &path_val);

            log::info!("[retro] Spawning ASR worker process: {:?}", worker_exe_c);
            let init_start = std::time::Instant::now();
            let mut child = cmd.spawn().map_err(|e| anyhow!("Failed to spawn worker process: {}", e))?;

            let mut stdout = std::io::BufReader::new(
                child.stdout.take().ok_or_else(|| anyhow!("Failed to open worker stdout"))?
            );
            let mut stdin = child.stdin.take().ok_or_else(|| anyhow!("Failed to open worker stdin"))?;

            // Read ready signal with timeout (model loading can take a while)
            let mut ready_line = String::new();
            stdout.read_line(&mut ready_line)?;
            let init_elapsed = init_start.elapsed();

            if ready_line.is_empty() {
                return Err(anyhow!("Worker process exited without producing output"));
            }
            let ready_val: serde_json::Value = serde_json::from_str(&ready_line)
                .map_err(|e| anyhow!("Failed to parse worker ready response '{}': {}", ready_line.trim(), e))?;
            if ready_val["status"] != "ready" {
                let msg = ready_val["message"].as_str().unwrap_or("Unknown error");
                return Err(anyhow!("Worker failed to initialize: {}", msg));
            }
            log::info!(
                "[retro] ASR worker ready in {:.1}s — ABI version: {}",
                init_elapsed.as_secs_f64(),
                ready_val["abi_version"]
            );

            let mut chunk_results = Vec::new();
            let mut chunk_offsets = Vec::new();
            let mut total_audio_secs = 0.0f64;

            for (i, (chunk_path, start_time, end_time)) in chunks_info_c.iter().enumerate() {
                let progress = (i as f64 / chunks_info_c.len() as f64) * 100.0;
                let _ = app_c.emit("transcription-progress", serde_json::json!({
                    "stage": "running",
                    "percent": progress as u32,
                    "message": format!("Transcribing segment {} of {}", i + 1, chunks_info_c.len())
                }));

                let cmd_json = serde_json::json!({
                    "command": "transcribe_path_json",
                    "wav_path": chunk_path.to_string_lossy().to_string(),
                    "decoder": 0
                });

                let chunk_start = std::time::Instant::now();
                writeln!(stdin, "{}", cmd_json.to_string())?;
                stdin.flush()?;

                let mut response_line = String::new();
                stdout.read_line(&mut response_line)?;
                let chunk_elapsed = chunk_start.elapsed();

                if response_line.is_empty() {
                    return Err(anyhow!("Worker process died during chunk {}", i));
                }

                let resp: serde_json::Value = serde_json::from_str(&response_line)
                    .map_err(|e| anyhow!("Failed to parse worker response for chunk {}: {}", i, e))?;

                if resp["status"] == "success" {
                    let result_str = resp["result_json"].as_str()
                        .ok_or_else(|| anyhow!("Missing result_json in chunk {} response", i))?;
                    let chunk_res: crate::segmenter::ChunkResult = serde_json::from_str(result_str)?;

                    let chunk_audio_secs = end_time - start_time;
                    total_audio_secs += chunk_audio_secs;
                    let chunk_rtf = chunk_elapsed.as_secs_f64() / chunk_audio_secs;
                    log::info!(
                        "[retro] Chunk {}/{}: {:.1}s audio → {:.2}s wall-clock (RTF {:.4}), {} words",
                        i + 1, chunks_info_c.len(),
                        chunk_audio_secs, chunk_elapsed.as_secs_f64(),
                        chunk_rtf, chunk_res.words.len()
                    );

                    chunk_results.push(chunk_res);
                    chunk_offsets.push(*start_time);
                } else {
                    let err_msg = resp["message"].as_str().unwrap_or("Unknown error");
                    return Err(anyhow!("Worker transcription failed on chunk {}: {}", i, err_msg));
                }
            }

            // Clean shutdown
            log::info!("[retro] Sending exit command to worker...");
            let exit_cmd = serde_json::json!({ "command": "exit" });
            let _ = writeln!(stdin, "{}", exit_cmd.to_string());
            let _ = stdin.flush();
            let _ = child.wait();

            Ok((chunk_results, chunk_offsets, total_audio_secs))
        }).await??;

        let (chunk_results, chunk_offsets, total_audio_secs) = worker_result;

        log::info!("[retro] Stitching {} chunk transcripts...", chunk_results.len());
        let stitched = crate::segmenter::stitch_transcripts(&chunk_results, &chunk_offsets, 5.0)?;
        let _ = std::fs::remove_dir_all(&temp_dir);

        // Build segments from stitched words (sentence boundaries or every 15 words)
        let mut segments = Vec::new();
        let mut current_words = Vec::new();

        for w in &stitched.words {
            current_words.push(w.w.clone());

            let has_sentence_end = w.w.ends_with('.') || w.w.ends_with('?') || w.w.ends_with('!');
            if has_sentence_end || current_words.len() >= 15 {
                let seg_text = current_words.join(" ");
                let start_time = stitched.words[stitched.words.len() - current_words.len()].start;
                let end_time = w.end;

                segments.push(WhisperSegment {
                    start: Some(start_time),
                    end: Some(end_time),
                    text: seg_text,
                    speaker: None,
                    ..Default::default()
                });

                current_words.clear();
            }
        }

        if !current_words.is_empty() {
            let seg_text = current_words.join(" ");
            let start_time = stitched.words[stitched.words.len() - current_words.len()].start;
            let end_time = stitched.words.last().unwrap().end;

            segments.push(WhisperSegment {
                start: Some(start_time),
                end: Some(end_time),
                text: seg_text,
                speaker: None,
                ..Default::default()
            });
        }

        let pipeline_elapsed = pipeline_start.elapsed();
        let overall_rtf = if total_audio_secs > 0.0 {
            pipeline_elapsed.as_secs_f64() / total_audio_secs
        } else {
            0.0
        };
        log::info!(
            "[retro] parakeet.cpp pipeline complete: {:.1}s audio → {:.2}s total (RTF {:.4}), {} segments, {} chars",
            total_audio_secs, pipeline_elapsed.as_secs_f64(), overall_rtf,
            segments.len(), stitched.text.len()
        );

        log::info!("[scheduler] Finishing ASR job and releasing scheduler lock...");
        guard.finish(&state).await?;

        Ok(WhisperResult {
            text: Some(stitched.text),
            segments,
        })
    }

    /// Retroactive transcription: tries parakeet.cpp GGUF engine first (GPU-accelerated),
    /// falls back to Cohere Transcribe (ONNX/CPU), then Zipformer (ONNX/CPU).
    pub async fn transcribe_retroactive(
        app: &AppHandle,
        audio_path: PathBuf,
    ) -> Result<WhisperResult> {
        log::info!("Retroactive transcription started for {:?}", audio_path);

        match Self::transcribe_via_parakeet_worker(app, &audio_path).await {
            Ok(result) => {
                log::info!("[retro] parakeet.cpp worker ASR successful!");
                return Ok(result);
            }
            Err(e) => {
                log::warn!("[retro] parakeet.cpp worker path failed or unavailable: {}. Falling back to Cohere/Zipformer CPU.", e);
            }
        }

        // Read the WAV file and decode PCM samples
        let audio_bytes = tokio::fs::read(&audio_path).await?;
        let cursor = std::io::Cursor::new(&audio_bytes);
        let reader =
            hound::WavReader::new(cursor).map_err(|e| anyhow!("Failed to read WAV: {}", e))?;

        let spec = reader.spec();
        let sample_rate = spec.sample_rate;
        let channels = spec.channels as usize;

        // Collect all samples as i16
        let all_samples: Vec<i16> = if spec.sample_format == hound::SampleFormat::Float {
            let mut reader = hound::WavReader::new(std::io::Cursor::new(&audio_bytes))?;
            reader
                .samples::<f32>()
                .filter_map(|s| s.ok())
                .map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16)
                .collect()
        } else {
            let mut reader = hound::WavReader::new(std::io::Cursor::new(&audio_bytes))?;
            reader.samples::<i16>().filter_map(|s| s.ok()).collect()
        };

        // Convert to mono if needed
        let mono_samples: Vec<i16> = if channels > 1 {
            all_samples
                .chunks(channels)
                .map(|frame| {
                    let sum: i32 = frame.iter().map(|&s| s as i32).sum();
                    (sum / channels as i32) as i16
                })
                .collect()
        } else {
            all_samples
        };

        // Resample to 16kHz if needed
        let samples_16k = if sample_rate != 16000 {
            let mono_f32: Vec<f32> = mono_samples.iter().map(|&s| s as f32 / 32768.0).collect();
            let ratio = sample_rate as f32 / 16000.0;
            let out_len = (mono_f32.len() as f32 / ratio).ceil() as usize;
            let mut resampled = Vec::with_capacity(out_len);
            for i in 0..out_len {
                let in_idx = i as f32 * ratio;
                let idx_floor = in_idx.floor() as usize;
                let idx_ceil = (idx_floor + 1).min(mono_f32.len() - 1);
                let weight = in_idx - idx_floor as f32;
                let sample = mono_f32[idx_floor] * (1.0 - weight) + mono_f32[idx_ceil] * weight;
                resampled.push((sample.clamp(-1.0, 1.0) * 32767.0) as i16);
            }
            resampled
        } else {
            mono_samples
        };

        let total_duration_s = samples_16k.len() as f64 / 16000.0;
        log::info!(
            "[retro] Total audio: {:.1}s ({} samples at 16kHz)",
            total_duration_s,
            samples_16k.len()
        );

        // Chunk into smaller segments to report fast progress
        let chunk_size = 16000 * 2; // 2 seconds per chunk
        let chunks: Vec<&[i16]> = samples_16k.chunks(chunk_size).collect();
        let total_chunks = chunks.len();

        log::info!("[retro] Processing {} chunks for fast ASR", total_chunks);
        let _ = app.emit(
            "transcription-progress",
            serde_json::json!({
                "stage": "running",
                "percent": 0,
                "message": "Preparing audio"
            }),
        );

        let app_data =
            crate::storage::app_data_dir().map_err(|e| anyhow!("Failed to get app_data: {}", e))?;
        let model_dir = crate::storage::models_dir(&app_data);

        // === Cohere Transcribe (preferred) or Zipformer fallback ===
        let cohere_dir = model_dir.join("cohere-transcribe");
        let cohere_encoder = cohere_dir.join("encoder.int8.onnx");
        let cohere_decoder = cohere_dir.join("decoder.int8.onnx");
        let cohere_tokens = cohere_dir.join("tokens.txt");
        let vad_model = model_dir.join("silero_vad.onnx");

        if cohere_encoder.exists()
            && cohere_decoder.exists()
            && cohere_tokens.exists()
            && vad_model.exists()
        {
            // ──── COHERE TRANSCRIBE PATH (high accuracy offline) ────
            log::info!("[retro] Using Cohere for retroactive ASR");

            let app_clone = app.clone();

            // Re-bind locally for async move
            let vad_model_path = vad_model.to_string_lossy().into_owned();
            let cohere_encoder_p = cohere_encoder.to_string_lossy().into_owned();
            let cohere_decoder_p = cohere_decoder.to_string_lossy().into_owned();
            let tokens_p = cohere_tokens.to_string_lossy().into_owned();

            let result_tuple =
                tokio::task::spawn_blocking(move || -> Result<(Vec<WhisperSegment>, String)> {
                    // 1. Create VAD
                    let vad_config = sherpa_onnx::VadModelConfig {
                        silero_vad: sherpa_onnx::SileroVadModelConfig {
                            model: Some(vad_model_path),
                            threshold: 0.3,
                            min_silence_duration: 0.5,
                            min_speech_duration: 0.25,
                            max_speech_duration: 30.0,
                            ..Default::default()
                        },
                        sample_rate: 16000,
                        num_threads: 1,
                        provider: Some("cpu".to_string()),
                        debug: false,
                        ..Default::default()
                    };

                    let vad = sherpa_onnx::VoiceActivityDetector::create(&vad_config, 30.0)
                        .ok_or_else(|| anyhow!("Failed to create VAD for Cohere retro pipeline"))?;

                    // 2. Create Cohere Recognizer
                    let mut recognizer_config = sherpa_onnx::OfflineRecognizerConfig::default();
                    recognizer_config.model_config.cohere_transcribe =
                        sherpa_onnx::OfflineCohereTranscribeModelConfig {
                            encoder: Some(cohere_encoder_p),
                            decoder: Some(cohere_decoder_p),
                            use_punct: true,
                            use_itn: true,
                            ..Default::default()
                        };
                    recognizer_config.model_config.tokens = Some(tokens_p);
                    recognizer_config.model_config.num_threads = 4;
                    recognizer_config.model_config.provider = Some("cpu".to_string());

                    let recognizer = sherpa_onnx::OfflineRecognizer::create(&recognizer_config)
                        .ok_or_else(|| anyhow!("Failed to create Cohere Transcribe recognizer"))?;

                    // Decode segments iteratively alongside VAD feeding to prevent C++ buffer overflows
                    let mut all_segments = Vec::new();
                    let mut full_text = String::new();
                    let window_size = 512;
                    let mut f32_window = Vec::with_capacity(window_size);
                    let total_samples = samples_16k.len();

                    for (i, &sample) in samples_16k.iter().enumerate() {
                        f32_window.push(sample as f32 / 32768.0);

                        if f32_window.len() == window_size {
                            vad.accept_waveform(&f32_window);

                            while !vad.is_empty() {
                                if let Some(speech) = vad.front() {
                                    let start_sec = speech.start() as f64 / 16000.0;
                                    let speech_samples = speech.samples();
                                    let duration_sec = speech_samples.len() as f64 / 16000.0;

                                    let stream = recognizer.create_stream();
                                    stream.set_option("language", "en"); // Cohere specific
                                    stream.accept_waveform(16000, speech_samples);
                                    recognizer.decode(&stream);

                                    if let Some(result) = stream.get_result() {
                                        let text = result.text.trim().to_string();
                                        if !text.is_empty() {
                                            if !full_text.is_empty() {
                                                full_text.push(' ');
                                            }
                                            full_text.push_str(&text);

                                            all_segments.push(WhisperSegment {
                                                start: Some(start_sec),
                                                end: Some(start_sec + duration_sec),
                                                text: text.clone(),
                                                ..Default::default()
                                            });
                                        }
                                    }

                                    let progress = (i as f64 / total_samples as f64) * 100.0;
                                    let _ = app_clone.emit(
                                        "transcription-progress",
                                        serde_json::json!({
                                            "stage": "running",
                                            "percent": progress as u32,
                                            "message": "Processing audio"
                                        }),
                                    );
                                }
                                vad.pop();
                            }

                            f32_window.clear();
                        }
                    }

                    if !f32_window.is_empty() {
                        vad.accept_waveform(&f32_window);
                    }
                    vad.flush();

                    // Process any final remaining segments after flush
                    while !vad.is_empty() {
                        if let Some(speech) = vad.front() {
                            let start_sec = speech.start() as f64 / 16000.0;
                            let speech_samples = speech.samples();
                            let duration_sec = speech_samples.len() as f64 / 16000.0;

                            let stream = recognizer.create_stream();
                            stream.set_option("language", "en");
                            stream.accept_waveform(16000, speech_samples);
                            recognizer.decode(&stream);

                            if let Some(result) = stream.get_result() {
                                let text = result.text.trim().to_string();
                                if !text.is_empty() {
                                    if !full_text.is_empty() {
                                        full_text.push(' ');
                                    }
                                    full_text.push_str(&text);

                                    all_segments.push(WhisperSegment {
                                        start: Some(start_sec),
                                        end: Some(start_sec + duration_sec),
                                        text: text.clone(),
                                        ..Default::default()
                                    });
                                }
                            }
                        }
                        vad.pop();
                    }

                    Ok((all_segments, full_text))
                })
                .await??;

            log::info!(
                "[retro] Cohere Transcribe complete: {} segments, {} chars",
                result_tuple.0.len(),
                result_tuple.1.len()
            );

            Ok(WhisperResult {
                text: Some(result_tuple.1),
                segments: result_tuple.0,
            })
        } else {
            // ──── ZIPFORMER FALLBACK (if Cohere Transcribe not installed) ────
            log::warn!("[retro] Cohere Transcribe not found — falling back to Zipformer");

            let encoder_path = model_dir
                .join("encoder-epoch-99-avg-1.onnx")
                .to_string_lossy()
                .into_owned();
            let decoder_path = model_dir
                .join("decoder-epoch-99-avg-1.onnx")
                .to_string_lossy()
                .into_owned();
            let joiner_path = model_dir
                .join("joiner-epoch-99-avg-1.onnx")
                .to_string_lossy()
                .into_owned();
            let tokens_path = model_dir.join("tokens.txt").to_string_lossy().into_owned();

            let mut config = sherpa_onnx::OnlineRecognizerConfig::default();
            config.model_config.transducer.encoder = Some(encoder_path);
            config.model_config.transducer.decoder = Some(decoder_path);
            config.model_config.transducer.joiner = Some(joiner_path);
            config.model_config.tokens = Some(tokens_path);
            config.model_config.num_threads = 4;
            config.model_config.provider = Some("cpu".to_string());
            config.decoding_method = Some("greedy_search".to_string());
            config.enable_endpoint = true;
            config.rule1_min_trailing_silence = 2.4;
            config.rule2_min_trailing_silence = 1.2;
            config.rule3_min_utterance_length = 20.0;

            let recognizer = SafeRecognizer(
                sherpa_onnx::OnlineRecognizer::create(&config)
                    .ok_or_else(|| anyhow!("Failed to create Zipformer fallback recognizer"))?,
            );

            // Initialize punctuation model for clean output
            let punct_model_path = model_dir.join("punct-model.int8.onnx");
            let punct_vocab_path = model_dir.join("punct-bpe.vocab");
            let punctuation = if punct_model_path.exists() && punct_vocab_path.exists() {
                let punct_config = sherpa_onnx::OnlinePunctuationConfig {
                    model: sherpa_onnx::OnlinePunctuationModelConfig {
                        cnn_bilstm: Some(punct_model_path.to_string_lossy().into_owned()),
                        bpe_vocab: Some(punct_vocab_path.to_string_lossy().into_owned()),
                        num_threads: 2,
                        provider: Some("cpu".to_string()),
                        debug: false,
                        ..Default::default()
                    },
                };
                sherpa_onnx::OnlinePunctuation::create(&punct_config)
            } else {
                None
            };

            let chunk_size = 16000 * 2;
            let chunks: Vec<&[i16]> = samples_16k.chunks(chunk_size).collect();
            let total_chunks = chunks.len();

            let stream = SafeStream(recognizer.0.create_stream());
            let mut all_segments: Vec<WhisperSegment> = Vec::new();
            let mut full_text = String::new();
            let mut segment_start_chunk = 0;

            for (i, chunk) in chunks.iter().enumerate() {
                let chunk_f32: Vec<f32> = chunk.iter().map(|&s| s as f32 / 32768.0).collect();
                stream.0.accept_waveform(16000, &chunk_f32);

                while recognizer.0.is_ready(&stream.0) {
                    recognizer.0.decode(&stream.0);
                }

                let current_text = match recognizer.0.get_result(&stream.0) {
                    Some(result) => result.text.trim().to_string(),
                    None => continue,
                };

                let progress_percent = (i as f64 / total_chunks as f64) * 100.0;
                let _ = app.emit(
                    "transcription-progress",
                    serde_json::json!({
                        "stage": "running",
                        "percent": std::cmp::min(100, progress_percent as u32),
                        "message": "Processing audio"
                    }),
                );

                if recognizer.0.is_endpoint(&stream.0) {
                    if !current_text.is_empty() {
                        let lowercased = current_text.to_lowercase();
                        let segment_text = if let Some(ref punct) = punctuation {
                            punct
                                .add_punctuation(&lowercased)
                                .unwrap_or_else(|| lowercased.clone())
                        } else {
                            lowercased
                        };

                        let end_chunk = i + 1;
                        if !full_text.is_empty() {
                            full_text.push(' ');
                        }
                        full_text.push_str(&segment_text);

                        all_segments.push(WhisperSegment {
                            start: Some((segment_start_chunk * 2) as f64),
                            end: Some((end_chunk * 2) as f64),
                            text: segment_text,
                            ..Default::default()
                        });
                    }
                    recognizer.0.reset(&stream.0);
                    segment_start_chunk = i + 1;
                }
            }

            // Tail
            stream.0.input_finished();
            while recognizer.0.is_ready(&stream.0) {
                recognizer.0.decode(&stream.0);
            }
            if let Some(result) = recognizer.0.get_result(&stream.0) {
                let tail_text = result.text.trim().to_string();
                if !tail_text.is_empty() {
                    let lowercased = tail_text.to_lowercase();
                    let segment_text = if let Some(ref punct) = punctuation {
                        punct
                            .add_punctuation(&lowercased)
                            .unwrap_or_else(|| lowercased.clone())
                    } else {
                        lowercased
                    };
                    if !full_text.is_empty() {
                        full_text.push(' ');
                    }
                    full_text.push_str(&segment_text);
                    all_segments.push(WhisperSegment {
                        start: Some((segment_start_chunk * 2) as f64),
                        end: Some((total_chunks * 2) as f64 + 2.0),
                        text: segment_text,
                        ..Default::default()
                    });
                }
            }

            log::info!(
                "[retro] Zipformer fallback complete: {} segments, {} chars",
                all_segments.len(),
                full_text.len()
            );

            Ok(WhisperResult {
                text: Some(full_text),
                segments: all_segments,
            })
        }
    }
}

// ─── Tests ──────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// 1. Transcription Formatting Rules
    #[test]
    fn test_transcript_formatting_standard() {
        let result = WhisperResult {
            text: None,
            segments: vec![
                WhisperSegment {
                    speaker: Some("Speaker 1".to_string()),
                    text: "Hello everyone,".to_string(),
                    ..Default::default()
                },
                WhisperSegment {
                    speaker: Some("Speaker 1".to_string()),
                    text: " welcome to the meeting.".to_string(),
                    ..Default::default()
                },
            ],
        };

        let formatted = result.format_transcript();
        assert_eq!(
            formatted,
            "Speaker 1: Hello everyone, welcome to the meeting."
        );
    }

    #[test]
    fn test_transcript_formatting_interleaved() {
        let result = WhisperResult {
            text: None,
            segments: vec![
                WhisperSegment {
                    speaker: Some("Speaker A".to_string()),
                    text: "How are you?".to_string(),
                    ..Default::default()
                },
                WhisperSegment {
                    speaker: Some("Speaker B".to_string()),
                    text: "I am doing well, thanks.".to_string(),
                    ..Default::default()
                },
                WhisperSegment {
                    speaker: Some("Speaker A".to_string()),
                    text: "Glad to hear it.".to_string(),
                    ..Default::default()
                },
            ],
        };

        let formatted = result.format_transcript();
        let expected = "Speaker A: How are you?\n\nSpeaker B: I am doing well, thanks.\n\nSpeaker A: Glad to hear it.";
        assert_eq!(formatted, expected);
    }

    #[test]
    fn test_transcript_formatting_missing_speakers() {
        let result = WhisperResult {
            text: None,
            segments: vec![
                WhisperSegment {
                    speaker: None,
                    text: "Testing".to_string(),
                    ..Default::default()
                },
                WhisperSegment {
                    speaker: None,
                    text: " 1 2 3.".to_string(),
                    ..Default::default()
                },
            ],
        };

        let formatted = result.format_transcript();
        assert_eq!(formatted, "Speaker: Testing 1 2 3.");
    }

    /// 2. WAV Buffer Encoding Validation
    #[test]
    fn test_encode_wav_buffer_format() {
        // Create 3 seconds of 16kHz silence (48,000 samples)
        let samples = vec![0i16; 48000];

        let encoded_bytes = encode_wav_buffer(&samples);

        // Assert header length and basic validity by reverse-parsing with hound
        let cursor = std::io::Cursor::new(encoded_bytes);
        let reader = hound::WavReader::new(cursor).expect("Failed to parse output as WAV");

        let spec = reader.spec();
        assert_eq!(spec.channels, 1, "Must be mono");
        assert_eq!(spec.sample_rate, 16000, "Must be 16kHz");
        assert_eq!(spec.bits_per_sample, 16, "Must be 16-bit PCM");

        assert_eq!(
            reader.len(),
            48000,
            "WAV payload should contain exactly 48,000 samples"
        );
    }

    // Integration tests removed as Ollama dependency was dropped
}
