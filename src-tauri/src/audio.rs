use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use hound::{WavSpec, WavWriter};
use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use tauri::Emitter;
use tokio::sync::mpsc as tokio_mpsc;

#[cfg(target_os = "windows")]
extern "system" {
    fn QueryPerformanceCounter(lpPerformanceCount: *mut i64) -> i32;
    fn QueryPerformanceFrequency(lpFrequency: *mut i64) -> i32;
}


const TARGET_SAMPLE_RATE: u32 = 16000;
const SPEECH_PEAK_THRESHOLD: f32 = 0.008;
const HANGOVER_TICKS: usize = 30;
const MIC_ACTIVE_THRESHOLD: f32 = SPEECH_PEAK_THRESHOLD * 0.5;
const SYSTEM_DOMINANCE_RATIO: f32 = 2.5;

struct MixerState {
    mic_buf: Vec<f32>,
    sys_buf: Vec<f32>,
    mic_samples: u64,
    sys_samples: u64,
}

#[derive(serde::Serialize)]
pub struct SessionManifest {
    pub session_id: String,
    pub sample_rate: u32,
    pub mic_samples: u64,
    pub sys_samples: u64,
    pub mic_qpc_start: i64,
    pub sys_qpc_start: i64,
    pub qpc_frequency: i64,
}


struct VadState {
    hangover: usize,
}

impl VadState {
    fn process(
        &mut self,
        resampled_f32: Vec<f32>,
        mic_rms: f32,
        sys_rms: f32,
        live_tx: &tokio_mpsc::Sender<(String, Vec<i16>)>,
        _app: &tauri::AppHandle,
        _stream_name: &str,
    ) {
        let max_amp = resampled_f32
            .iter()
            .map(|s| s.abs())
            .fold(0.0_f32, f32::max);

        let mut is_speech = false;
        if max_amp > SPEECH_PEAK_THRESHOLD {
            self.hangover = HANGOVER_TICKS;
            is_speech = true;
        } else if self.hangover > 0 {
            self.hangover -= 1;
            is_speech = true;
        }

        if is_speech {
            let i16_chunk: Vec<i16> = resampled_f32
                .into_iter()
                .map(|s| {
                    let s = s.clamp(-1.0, 1.0);
                    (s * 32767.0) as i16
                })
                .collect();
            let source = classify_dominant_source(mic_rms, sys_rms).to_string();
            let _ = live_tx.try_send((source, i16_chunk));
        }
    }
}

fn classify_dominant_source(mic_rms: f32, sys_rms: f32) -> &'static str {
    if mic_rms > MIC_ACTIVE_THRESHOLD && sys_rms < mic_rms * SYSTEM_DOMINANCE_RATIO {
        "mic"
    } else {
        "sys"
    }
}

pub struct AudioEngine {
    live_tx: tokio_mpsc::Sender<(String, Vec<i16>)>,
    mic_path: Option<PathBuf>,
    sys_path: Option<PathBuf>,
    stop_tx: Option<std_mpsc::Sender<()>>,
    worker: Option<thread::JoinHandle<Result<()>>>,
}

impl AudioEngine {
    pub fn new(live_tx: tokio_mpsc::Sender<(String, Vec<i16>)>) -> Result<Self> {
        Ok(Self {
            live_tx,
            mic_path: None,
            sys_path: None,
            stop_tx: None,
            worker: None,
        })
    }

    pub fn start(
        &mut self,
        session_id: &str,
        output_dir: &PathBuf,
        _app_data: &PathBuf,
        app: tauri::AppHandle,
    ) -> Result<()> {
        std::fs::create_dir_all(output_dir)?;

        let mic_path = output_dir.join(format!("{}_mic.wav", session_id));
        let sys_path = output_dir.join(format!("{}_sys.wav", session_id));

        self.mic_path = Some(mic_path.clone());
        self.sys_path = Some(sys_path.clone());

        let (stop_tx, stop_rx) = std_mpsc::channel();
        self.stop_tx = Some(stop_tx);

        let (init_tx, init_rx) = std_mpsc::channel();
        let live_tx_clone = self.live_tx.clone();

        let app_clone = app.clone();
        macro_rules! send_log {
            ($msg:expr) => {
                let _ = app_clone.emit("live-debug-log", $msg.to_string());
            };
        }

        macro_rules! check_init {
            ($e:expr) => {
                match $e {
                    Ok(val) => val,
                    Err(err) => {
                        let err_str = err.to_string();
                        send_log!(format!("ERROR: {}", err_str));
                        let _ = init_tx.send(Err(anyhow!(err_str)));
                        return Ok(());
                    }
                }
            };
            ($e:expr, $msg:expr) => {
                match $e {
                    Some(val) => val,
                    None => {
                        send_log!(format!("ERROR: {}", $msg));
                        let _ = init_tx.send(Err(anyhow!($msg)));
                        return Ok(());
                    }
                }
            };
        }

        let session_id_str = session_id.to_string();
        let manifest_path = output_dir.join(format!("{}_manifest.json", session_id));

        let worker = thread::spawn(move || -> Result<()> {
            let vad_state = Arc::new(Mutex::new(VadState { hangover: 0 }));

            let mixer_state = Arc::new(Mutex::new(MixerState {
                mic_buf: Vec::with_capacity(16000),
                sys_buf: Vec::with_capacity(16000),
                mic_samples: 0,
                sys_samples: 0,
            }));

            send_log!("Scanning for host and default devices...");
            let host = cpal::default_host();
            let mic_device =
                check_init!(host.default_input_device(), "No default microphone found");
            let sys_device = check_init!(
                host.default_output_device(),
                "No default output device found for loopback"
            );
            send_log!(format!(
                "Selected Mic: {}",
                mic_device.name().unwrap_or_else(|_| "Unknown".into())
            ));
            send_log!(format!(
                "Selected Sys: {}",
                sys_device.name().unwrap_or_else(|_| "Unknown".into())
            ));

            let spec = WavSpec {
                channels: 1,
                sample_rate: TARGET_SAMPLE_RATE,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };

            let mic_w = check_init!(WavWriter::create(&mic_path, spec));
            let sys_w = check_init!(WavWriter::create(&sys_path, spec));
            let mic_writer = Arc::new(Mutex::new(mic_w));
            let sys_writer = Arc::new(Mutex::new(sys_w));

            let mic_writer_clone = mic_writer.clone();
            let mic_config = check_init!(mic_device.default_input_config());
            let mic_channels = mic_config.channels();
            let mic_sample_rate = mic_config.sample_rate().0;

            let mixer_state_mic_1 = mixer_state.clone();
            let app_err_mic_1 = app_clone.clone();
            let app_vol_mic_1 = app_clone.clone();
            let mic_stream = match mic_config.sample_format() {
                cpal::SampleFormat::F32 => {
                    check_init!(mic_device.build_input_stream(
                        &mic_config.into(),
                        move |data: &[f32], _: &_| {
                            let resampled =
                                process_audio_chunk_f32(data, mic_channels, mic_sample_rate);

                            // Emit raw volume directly so UI meters are responsive immediately.
                            let sum: f64 = resampled.iter().map(|&s| (s as f64).powi(2)).sum();
                            let rms = (sum / resampled.len() as f64).sqrt() as f32;
                            let _ = app_vol_mic_1
                                .emit("audio-volume", serde_json::json!({ "mic_rms": rms }));

                            if let Ok(mut w) = mic_writer_clone.lock() {
                                for &s in &resampled {
                                    let s = s.clamp(-1.0, 1.0);
                                    let _ = w.write_sample((s * 32767.0) as i16);
                                }
                            }
                            if let Ok(mut state) = mixer_state_mic_1.lock() {
                                state.mic_samples += resampled.len() as u64;
                                state.mic_buf.extend_from_slice(&resampled);
                            }
                        },
                        move |err| {
                            let _ = app_err_mic_1
                                .emit("live-debug-log", format!("mic error (f32): {}", err));
                        },
                        None,
                    ))
                }
                cpal::SampleFormat::I16 => {
                    let app_err_mic_2 = app_clone.clone();
                    let app_vol_mic_2 = app_clone.clone();
                    let mixer_state_mic_2 = mixer_state.clone();
                    check_init!(mic_device.build_input_stream(
                        &mic_config.into(),
                        move |data: &[i16], _: &_| {
                            let resampled =
                                process_audio_chunk_i16_to_f32(data, mic_channels, mic_sample_rate);

                            let sum: f64 = resampled.iter().map(|&s| (s as f64).powi(2)).sum();
                            let rms = (sum / resampled.len() as f64).sqrt() as f32;
                            let _ = app_vol_mic_2
                                .emit("audio-volume", serde_json::json!({ "mic_rms": rms }));

                            if let Ok(mut w) = mic_writer_clone.lock() {
                                for &s in &resampled {
                                    let s = s.clamp(-1.0, 1.0);
                                    let _ = w.write_sample((s * 32767.0) as i16);
                                }
                            }
                            if let Ok(mut state) = mixer_state_mic_2.lock() {
                                state.mic_samples += resampled.len() as u64;
                                state.mic_buf.extend_from_slice(&resampled);
                            }
                        },
                        move |err| {
                            let _ = app_err_mic_2
                                .emit("live-debug-log", format!("mic error (i16): {}", err));
                        },
                        None,
                    ))
                }
                _ => {
                    let _ = init_tx.send(Err(anyhow!("Unsupported format")));
                    return Ok(());
                }
            };

            let sys_writer_clone = sys_writer.clone();
            let sys_config = check_init!(sys_device.default_output_config());
            let sys_channels = sys_config.channels();
            let sys_sample_rate = sys_config.sample_rate().0;

            let sys_stream = match sys_config.sample_format() {
                cpal::SampleFormat::F32 => {
                    let app_err_sys_1 = app_clone.clone();
                    let app_vol_sys_1 = app_clone.clone();
                    let mixer_state_sys_1 = mixer_state.clone();
                    check_init!(sys_device.build_input_stream(
                        &sys_config.into(),
                        move |data: &[f32], _: &_| {
                            let resampled =
                                process_audio_chunk_f32(data, sys_channels, sys_sample_rate);

                            let sum: f64 = resampled.iter().map(|&s| (s as f64).powi(2)).sum();
                            let rms = (sum / resampled.len() as f64).sqrt() as f32;
                            let _ = app_vol_sys_1
                                .emit("sys-volume", serde_json::json!({ "sys_rms": rms }));

                            if let Ok(mut w) = sys_writer_clone.lock() {
                                for &s in &resampled {
                                    let s = s.clamp(-1.0, 1.0);
                                    let _ = w.write_sample((s * 32767.0) as i16);
                                }
                            }

                            if let Ok(mut state) = mixer_state_sys_1.lock() {
                                state.sys_samples += resampled.len() as u64;
                                state.sys_buf.extend_from_slice(&resampled);
                            }
                        },
                        move |err| {
                            let _ =
                                app_err_sys_1.emit("live-debug-log", format!("sys error: {}", err));
                        },
                        None,
                    ))
                }
                cpal::SampleFormat::I16 => {
                    let app_err_sys_2 = app_clone.clone();
                    let app_vol_sys_2 = app_clone.clone();
                    let mixer_state_sys_2 = mixer_state.clone();
                    check_init!(sys_device.build_input_stream(
                        &sys_config.into(),
                        move |data: &[i16], _: &_| {
                            let resampled =
                                process_audio_chunk_i16_to_f32(data, sys_channels, sys_sample_rate);

                            let sum: f64 = resampled.iter().map(|&s| (s as f64).powi(2)).sum();
                            let rms = (sum / resampled.len() as f64).sqrt() as f32;
                            let _ = app_vol_sys_2
                                .emit("sys-volume", serde_json::json!({ "sys_rms": rms }));

                            if let Ok(mut w) = sys_writer_clone.lock() {
                                for &s in &resampled {
                                    let s = s.clamp(-1.0, 1.0);
                                    let _ = w.write_sample((s * 32767.0) as i16);
                                }
                            }

                            if let Ok(mut state) = mixer_state_sys_2.lock() {
                                state.sys_samples += resampled.len() as u64;
                                state.sys_buf.extend_from_slice(&resampled);
                            }
                        },
                        move |err| {
                            let _ =
                                app_err_sys_2.emit("live-debug-log", format!("sys error: {}", err));
                        },
                        None,
                    ))
                }
                _ => {
                    let _ = init_tx.send(Err(anyhow!("Unsupported format")));
                    return Ok(());
                }
            };

            let mut qpc_frequency = 0;
            let mut mic_qpc_start = 0;
            let mut sys_qpc_start = 0;

            #[cfg(target_os = "windows")]
            unsafe {
                QueryPerformanceFrequency(&mut qpc_frequency);
                QueryPerformanceCounter(&mut mic_qpc_start);
            }
            #[cfg(not(target_os = "windows"))]
            {
                qpc_frequency = 1_000_000_000;
                mic_qpc_start = chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0);
            }

            check_init!(mic_stream.play());
            send_log!("Mic stream `play()` called ok.");

            #[cfg(target_os = "windows")]
            unsafe {
                QueryPerformanceCounter(&mut sys_qpc_start);
            }
            #[cfg(not(target_os = "windows"))]
            {
                sys_qpc_start = chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0);
            }

            check_init!(sys_stream.play());
            send_log!("Sys stream `play()` called ok. Listening...");

            let (mix_stop_tx, mix_stop_rx) = std_mpsc::channel();
            let ticker_mixer = mixer_state.clone();
            let ticker_vad = vad_state.clone();
            let ticker_live_tx = live_tx_clone.clone();
            let ticker_app = app_clone.clone();

            let ticker_thread = thread::spawn(move || loop {
                if mix_stop_rx.try_recv().is_ok() {
                    break;
                }
                thread::sleep(std::time::Duration::from_millis(32));

                let mut chunk_to_vad = Vec::new();
                let mut mic_rms = 0.0;
                let mut sys_rms = 0.0;
                if let Ok(mut state) = ticker_mixer.lock() {
                    let take_len = state.mic_buf.len().max(state.sys_buf.len()).min(16000);
                    if take_len > 0 {
                        let mic_chunk: Vec<f32> = if state.mic_buf.len() >= take_len {
                            state.mic_buf.drain(..take_len).collect()
                        } else {
                            let mut c = state.mic_buf.drain(..).collect::<Vec<_>>();
                            c.resize(take_len, 0.0);
                            c
                        };
                        let sys_chunk: Vec<f32> = if state.sys_buf.len() >= take_len {
                            state.sys_buf.drain(..take_len).collect()
                        } else {
                            let mut c = state.sys_buf.drain(..).collect::<Vec<_>>();
                            c.resize(take_len, 0.0);
                            c
                        };
                        for i in 0..take_len {
                            chunk_to_vad.push((mic_chunk[i] + sys_chunk[i]) * 0.8);
                        }

                        mic_rms = (mic_chunk.iter().map(|x| x * x).sum::<f32>()
                            / mic_chunk.len() as f32)
                            .sqrt();
                        sys_rms = (sys_chunk.iter().map(|x| x * x).sum::<f32>()
                            / sys_chunk.len() as f32)
                            .sqrt();
                    }
                }

                if !chunk_to_vad.is_empty() {
                    if let Ok(mut vad) = ticker_vad.lock() {
                        vad.process(
                            chunk_to_vad,
                            mic_rms,
                            sys_rms,
                            &ticker_live_tx,
                            &ticker_app,
                            "MIXER",
                        );
                    }
                }
            });

            if init_tx.send(Ok(())).is_err() {
                return Ok(());
            }

            let _ = stop_rx.recv();
            let _ = mix_stop_tx.send(());
            let _ = ticker_thread.join();

            drop(mic_stream);
            drop(sys_stream);

            if let Ok(w) = Arc::try_unwrap(mic_writer) {
                if let Ok(inner) = w.into_inner() {
                    let _ = inner.finalize();
                }
            }
            if let Ok(w) = Arc::try_unwrap(sys_writer) {
                if let Ok(inner) = w.into_inner() {
                    let _ = inner.finalize();
                }
            }

            let (final_mic_samples, final_sys_samples) = if let Ok(state) = mixer_state.lock() {
                (state.mic_samples, state.sys_samples)
            } else {
                (0, 0)
            };

            let manifest = SessionManifest {
                session_id: session_id_str,
                sample_rate: TARGET_SAMPLE_RATE,
                mic_samples: final_mic_samples,
                sys_samples: final_sys_samples,
                mic_qpc_start,
                sys_qpc_start,
                qpc_frequency,
            };

            if let Ok(manifest_json) = serde_json::to_string_pretty(&manifest) {
                let _ = std::fs::write(&manifest_path, manifest_json);
            }

            Ok(())
        });

        match init_rx.recv() {
            Ok(Ok(())) => {
                self.worker = Some(worker);
                Ok(())
            }
            Ok(Err(e)) => Err(e),
            Err(_) => Err(anyhow!("Audio thread failed during initialization")),
        }
    }

    pub fn stop(&mut self) -> Result<(Option<PathBuf>, Option<PathBuf>)> {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        Ok((self.mic_path.take(), self.sys_path.take()))
    }
}

/// Converts interleaved f32 audio data to 16kHz mono f32.
fn process_audio_chunk_f32(data: &[f32], channels: u16, sample_rate: u32) -> Vec<f32> {
    let frames = data.chunks(channels as usize);
    let mut mono_f32 = Vec::with_capacity(frames.len());

    for frame in frames {
        let sum: f32 = frame.iter().sum();
        let mono = sum / (channels as f32);
        mono_f32.push(mono);
    }

    resample_linear(&mono_f32, sample_rate as f32, TARGET_SAMPLE_RATE as f32)
}

/// Converts interleaved i16 audio data to 16kHz mono f32.
fn process_audio_chunk_i16_to_f32(data: &[i16], channels: u16, sample_rate: u32) -> Vec<f32> {
    let frames = data.chunks(channels as usize);
    let mut mono_f32 = Vec::with_capacity(frames.len());

    for frame in frames {
        let sum: f32 = frame.iter().map(|&s| s as f32 / 32768.0).sum();
        let mono = sum / (channels as f32);
        mono_f32.push(mono);
    }

    resample_linear(&mono_f32, sample_rate as f32, TARGET_SAMPLE_RATE as f32)
}

/// Basic linear interpolating resampler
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
        let resampled = sample1 * (1.0 - weight) + sample2 * weight;
        output.push(resampled);
    }

    output
}

/// Mixes two 16-bit 16kHz WAV files into a single WAV file
pub fn mix_wavs(path1: &PathBuf, path2: &PathBuf, out: &PathBuf) -> Result<()> {
    let mut r1 = hound::WavReader::open(path1)?;
    let mut r2 = hound::WavReader::open(path2)?;
    let spec = r1.spec();
    let mut w = hound::WavWriter::create(out, spec)?;

    let mut iter1 = r1.samples::<i16>();
    let mut iter2 = r2.samples::<i16>();

    loop {
        match (iter1.next(), iter2.next()) {
            (Some(Ok(s1)), Some(Ok(s2))) => {
                let m = (s1 as i32 + s2 as i32).clamp(-32768, 32767) as i16;
                w.write_sample(m)?;
            }
            (Some(Ok(s1)), None) => w.write_sample(s1)?,
            (None, Some(Ok(s2))) => w.write_sample(s2)?,
            _ => break,
        }
    }
    w.finalize()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_classification_keeps_active_microphone_as_self_with_background_system_audio() {
        assert_eq!(classify_dominant_source(0.012, 0.015), "mic");
    }

    #[test]
    fn source_classification_preserves_system_when_system_audio_dominates() {
        assert_eq!(classify_dominant_source(0.006, 0.040), "sys");
    }
}
