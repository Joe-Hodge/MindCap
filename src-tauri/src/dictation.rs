use anyhow::{anyhow, Result};
use arboard::Clipboard;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};
use hound::{WavSpec, WavWriter};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

const TARGET_SAMPLE_RATE: u32 = 16000;

pub struct DictationEngine {
    mic_path: Option<PathBuf>,
    stop_tx: Option<std::sync::mpsc::Sender<()>>,
    worker: Option<thread::JoinHandle<Result<()>>>,
}

impl DictationEngine {
    pub fn new() -> Self {
        Self {
            mic_path: None,
            stop_tx: None,
            worker: None,
        }
    }

    pub fn start(&mut self, app_data: &Path) -> Result<()> {
        let recordings_dir = app_data.join("recordings");
        std::fs::create_dir_all(&recordings_dir)?;

        let session_id = chrono::Utc::now()
            .format("dictation_%Y%m%d_%H%M%S")
            .to_string();
        let mic_path = recordings_dir.join(format!("{}.wav", session_id));
        self.mic_path = Some(mic_path.clone());

        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        self.stop_tx = Some(stop_tx);

        let (init_tx, init_rx) = std::sync::mpsc::channel();

        let worker = thread::spawn(move || -> Result<()> {
            let host = cpal::default_host();
            let mic_device = match host.default_input_device() {
                Some(d) => d,
                None => {
                    let _ = init_tx.send(Err(anyhow!("No default microphone found")));
                    return Ok(());
                }
            };

            let mic_config = match mic_device.default_input_config() {
                Ok(c) => c,
                Err(e) => {
                    let _ = init_tx.send(Err(anyhow!("Config error: {}", e)));
                    return Ok(());
                }
            };

            let mic_channels = mic_config.channels();
            let mic_sample_rate = mic_config.sample_rate().0;

            let spec = WavSpec {
                channels: 1,
                sample_rate: TARGET_SAMPLE_RATE,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };

            let mic_w = match WavWriter::create(&mic_path, spec) {
                Ok(w) => w,
                Err(e) => {
                    let _ = init_tx.send(Err(anyhow!("Wav error: {}", e)));
                    return Ok(());
                }
            };
            let mic_writer = Arc::new(Mutex::new(mic_w));
            let mic_writer_clone = mic_writer.clone();

            let mic_stream = match mic_config.sample_format() {
                cpal::SampleFormat::F32 => {
                    match mic_device.build_input_stream(
                        &mic_config.into(),
                        move |data: &[f32], _: &_| {
                            let resampled = resample_f32(data, mic_channels, mic_sample_rate);
                            if let Ok(mut w) = mic_writer_clone.lock() {
                                for &s in &resampled {
                                    let s = s.clamp(-1.0, 1.0);
                                    let _ = w.write_sample((s * 32767.0) as i16);
                                }
                            }
                        },
                        |err| log::error!("Dictation mic error: {}", err),
                        None,
                    ) {
                        Ok(s) => s,
                        Err(e) => {
                            let _ = init_tx.send(Err(anyhow!("Stream err: {}", e)));
                            return Ok(());
                        }
                    }
                }
                cpal::SampleFormat::I16 => {
                    match mic_device.build_input_stream(
                        &mic_config.into(),
                        move |data: &[i16], _: &_| {
                            let resampled = resample_i16(data, mic_channels, mic_sample_rate);
                            if let Ok(mut w) = mic_writer_clone.lock() {
                                for &s in &resampled {
                                    let s = s.clamp(-1.0, 1.0);
                                    let _ = w.write_sample((s * 32767.0) as i16);
                                }
                            }
                        },
                        |err| log::error!("Dictation mic error: {}", err),
                        None,
                    ) {
                        Ok(s) => s,
                        Err(e) => {
                            let _ = init_tx.send(Err(anyhow!("Stream err: {}", e)));
                            return Ok(());
                        }
                    }
                }
                _ => {
                    let _ = init_tx.send(Err(anyhow!("Unsupported format")));
                    return Ok(());
                }
            };

            if let Err(e) = mic_stream.play() {
                let _ = init_tx.send(Err(anyhow!("Play err: {}", e)));
                return Ok(());
            }

            let _ = init_tx.send(Ok(()));

            // Wait for stop
            let _ = stop_rx.recv();
            // Drop stream
            drop(mic_stream);

            if let Ok(w) = Arc::try_unwrap(mic_writer) {
                if let Ok(inner) = w.into_inner() {
                    let _ = inner.finalize();
                }
            }
            Ok(())
        });

        match init_rx.recv() {
            Ok(Ok(())) => {
                self.worker = Some(worker);
                Ok(())
            }
            Ok(Err(e)) => Err(e),
            Err(_) => Err(anyhow!("Audio thread died")),
        }
    }

    pub fn stop_and_process(&mut self, app: &tauri::AppHandle, app_data: &Path) -> Result<()> {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }

        if let Some(path) = self.mic_path.take() {
            let app_data_clone = app_data.to_path_buf();
            let app_clone = app.clone();
            tokio::spawn(async move {
                if let Err(e) = run_whisper_and_paste(&path, &app_clone, &app_data_clone).await {
                    log::error!("Dictation processing failed: {}", e);
                }
                let _ = tokio::fs::remove_file(&path).await;
            });
        }

        Ok(())
    }
}

fn resample_f32(data: &[f32], channels: u16, sample_rate: u32) -> Vec<f32> {
    let frames = data.chunks(channels as usize);
    let mut mono_f32 = Vec::with_capacity(frames.len());

    for frame in frames {
        let sum: f32 = frame.iter().sum();
        let mono = sum / (channels as f32);
        mono_f32.push(mono);
    }
    resample_linear(&mono_f32, sample_rate as f32, TARGET_SAMPLE_RATE as f32)
}

fn resample_i16(data: &[i16], channels: u16, sample_rate: u32) -> Vec<f32> {
    let frames = data.chunks(channels as usize);
    let mut mono_f32 = Vec::with_capacity(frames.len());

    for frame in frames {
        let sum: f32 = frame.iter().map(|&s| s as f32 / 32768.0).sum();
        let mono = sum / (channels as f32);
        mono_f32.push(mono);
    }
    resample_linear(&mono_f32, sample_rate as f32, TARGET_SAMPLE_RATE as f32)
}

fn resample_linear(input: &[f32], in_rate: f32, out_rate: f32) -> Vec<f32> {
    if input.is_empty() {
        return Vec::new();
    }
    let ratio = in_rate / out_rate;
    let out_len = (input.len() as f32 / ratio).ceil() as usize;
    let mut output = Vec::with_capacity(out_len);

    for i in 0..out_len {
        let in_idx = i as f32 * ratio;
        let idx_floor = in_idx.floor() as usize;
        let idx_ceil = (idx_floor + 1).min(input.len() - 1);
        let weight = in_idx - idx_floor as f32;
        let sample1 = input[idx_floor];
        let sample2 = input[idx_ceil];
        output.push(sample1 * (1.0 - weight) + sample2 * weight);
    }
    output
}

async fn run_whisper_and_paste(
    wav_path: &Path,
    app: &tauri::AppHandle,
    _app_data: &Path,
) -> Result<()> {
    log::info!("DICTATION: Processing WAV at {:?}", wav_path);

    let metadata = tokio::fs::metadata(&wav_path).await?;
    log::info!("DICTATION: WAV file size = {} bytes", metadata.len());
    if metadata.len() < 1000 {
        return Err(anyhow!(
            "WAV file too small ({} bytes), probably silence",
            metadata.len()
        ));
    }

    log::info!("DICTATION: Extracting via Sherpa-ONNX Native STT...");
    let result = crate::inference::MultimodalEngine::transcribe_retroactive(
        app,
        wav_path.to_path_buf(),
    )
    .await?;

    let mut final_text = String::new();
    for seg in result.segments {
        final_text.push_str(&seg.text);
        final_text.push(' ');
    }

    let dictation_text = final_text.trim().to_string();
    if dictation_text.is_empty() {
        log::info!("DICTATION: No text produced, aborting paste");
        return Ok(());
    }

    let lower = dictation_text.to_lowercase();
    if lower.contains("[blank_audio]")
        || lower.contains("(silence)")
        || lower == "."
        || lower == "..."
    {
        log::info!("DICTATION: Hallucination detected, aborting paste");
        return Ok(());
    }

    log::info!("DICTATION: Copying to clipboard: '{}'", dictation_text);
    match Clipboard::new() {
        Ok(mut clipboard) => {
            if let Err(e) = clipboard.set_text(&dictation_text) {
                log::error!("DICTATION: Clipboard set_text failed: {}", e);
            }
        }
        Err(e) => {
            log::error!("DICTATION: Clipboard::new() failed: {}", e);
        }
    }

    tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;

    log::info!("DICTATION: Simulating Ctrl+V paste...");
    tokio::task::spawn_blocking(move || match Enigo::new(&Settings::default()) {
        Ok(mut enigo) => {
            let _ = enigo.key(Key::Control, Direction::Press);
            let _ = enigo.key(Key::Unicode('v'), Direction::Press);
            let _ = enigo.key(Key::Unicode('v'), Direction::Release);
            let _ = enigo.key(Key::Control, Direction::Release);
            log::info!("DICTATION: Ctrl+V simulated successfully");
        }
        Err(e) => {
            log::error!("DICTATION: Enigo::new() failed: {:?}", e);
        }
    })
    .await?;

    Ok(())
}
