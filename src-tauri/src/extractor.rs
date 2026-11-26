// extractor.rs — ONNX speaker embedding worker
//
// Runs in a dedicated tokio task. Receives PCM audio via mpsc channel,
// extracts 80-bin Fbank features using kaldi-native-fbank's OnlineFeature,
// runs WeSpeaker ResNet34 ONNX inference to get a 256-d speaker embedding,
// and returns the identified speaker via a oneshot channel.
//
// This module is entirely decoupled from STT — it runs in ~20ms while
// Whisper takes ~400ms+. The oneshot channel synchronises them cleanly.

// Live Voice DNA is currently parked because the ORT runtime conflicts with
// Sherpa-ONNX during recording. Keep this worker compiled for the planned
// reactivation path without surfacing dead-code warnings on every Pro build.
#![allow(dead_code)]

use crate::diarization::DiarizationEngine;
use kaldi_native_fbank::online::FeatureComputer;
use kaldi_native_fbank::{FbankComputer, FbankOptions, OnlineFeature};
use ndarray::Array3;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;
use std::path::PathBuf;
use tokio::sync::{mpsc, oneshot};

/// A unit of work for the diarization worker.
pub struct DiarizationJob {
    /// ~2 seconds of 16kHz mono f32 PCM from the system audio lookback buffer.
    pub pcm_data: Vec<f32>,
    /// Oneshot return channel — the speaker label is sent back here.
    pub result_tx: oneshot::Sender<String>,
}

/// Spawn and run the diarization worker as an async task.
/// This function blocks on the mpsc receiver and processes jobs sequentially.
/// It is designed to be called with `tokio::spawn(async move { ... })`.
pub async fn run_diarization_worker(
    mut rx: mpsc::Receiver<DiarizationJob>,
    model_path: PathBuf,
    app_data: PathBuf,
) {
    // Load persisted speaker profiles
    let persisted = DiarizationEngine::load_named_profiles(&app_data);
    let profile_count = persisted.len();
    log::info!(
        "Diarization worker starting (model: {:?}, {} persisted profiles)",
        model_path,
        profile_count
    );

    // Initialize ONNX session — pinned to 1 thread to avoid starving Whisper
    let mut session = {
        let builder = match Session::builder() {
            Ok(b) => b,
            Err(e) => {
                log::error!("Failed to create ONNX session builder: {}", e);
                return;
            }
        };
        let builder = match builder.with_optimization_level(GraphOptimizationLevel::Level3) {
            Ok(b) => b,
            Err(e) => {
                log::error!("Failed to set ONNX optimization level: {}", e);
                return;
            }
        };
        let mut builder = match builder.with_intra_threads(1) {
            Ok(b) => b,
            Err(e) => {
                log::error!("Failed to set ONNX intra threads: {}", e);
                return;
            }
        };
        match builder.commit_from_file(&model_path) {
            Ok(s) => s,
            Err(e) => {
                log::error!("Failed to load ONNX model: {}", e);
                return;
            }
        }
    };

    // Log input/output tensor names for debugging
    for input in session.inputs().iter() {
        log::info!("ONNX input: name='{}'", input.name());
    }
    for output in session.outputs().iter() {
        log::info!("ONNX output: name='{}'", output.name());
    }

    let mut engine = DiarizationEngine::new(persisted);

    let mut last_sync = std::time::Instant::now();

    // Process jobs from the STT pipeline
    while let Some(job) = rx.recv().await {
        let prev_count = engine.profiles.len();

        if last_sync.elapsed().as_secs() >= 5 {
            let existing = DiarizationEngine::load_named_profiles(&app_data);
            for profile in &mut engine.profiles {
                if let Some(disk_p) = existing.iter().find(|e| {
                    e.id == profile.id
                        || existing
                            .iter()
                            .any(|e| e.name.as_ref() == Some(&profile.id))
                }) {
                    if disk_p.name.is_some() {
                        profile.name = disk_p.name.clone();
                    }
                }
            }
            last_sync = std::time::Instant::now();
        }

        let speaker = match extract_and_classify(&mut session, &mut engine, &job.pcm_data) {
            Ok(name) => name,
            Err(e) => {
                log::warn!("Diarization failed for chunk: {}", e);
                "Unknown".to_string()
            }
        };

        if engine.profiles.len() > prev_count {
            engine.save_profiles(&app_data);
        }

        // Send result back — if the receiver was dropped (STT cancelled), we just ignore
        let _ = job.result_tx.send(speaker);
    }

    // Worker shutting down — persist profiles
    engine.save_profiles(&app_data);
    log::info!(
        "Diarization worker stopped, {} profiles saved",
        engine.profiles.len()
    );
}

/// Extract Fbank features from PCM audio, run ONNX inference, and classify speaker.
pub fn extract_and_classify(
    session: &mut Session,
    engine: &mut DiarizationEngine,
    pcm_data: &[f32],
) -> Result<String, String> {
    if pcm_data.len() < 8000 {
        // Less than 0.5 seconds — too short for reliable embedding
        return Err("Audio chunk too short for embedding".to_string());
    }

    // 1. Compute 80-bin Fbank features using OnlineFeature
    let mut fbank_opts = FbankOptions::default();
    fbank_opts.mel_opts.num_bins = 80;

    let fbank_computer =
        FbankComputer::new(fbank_opts).map_err(|e| format!("FbankComputer init failed: {}", e))?;

    let mut online_fbank = OnlineFeature::new(FeatureComputer::Fbank(fbank_computer));
    online_fbank.accept_waveform(16000.0, pcm_data);
    online_fbank.input_finished();

    let num_frames = online_fbank.num_frames_ready();
    if num_frames == 0 {
        return Err("No fbank frames computed".to_string());
    }

    // 2. Build the feature matrix [1, num_frames, 80]
    let mut features_flat: Vec<f32> = Vec::with_capacity(num_frames * 80);
    for i in 0..num_frames {
        if let Some(frame) = online_fbank.get_frame(i) {
            // kaldi-native-fbank sometimes returns 81 elements (80 bins + energy).
            // We tightly slice the first 80 for the ONNX ResNet model.
            let bins = std::cmp::min(frame.len(), 80);
            features_flat.extend_from_slice(&frame[0..bins]);

            // Pad with zeros if unexpectedly smaller than 80
            if bins < 80 {
                features_flat.extend(std::iter::repeat_n(0.0, 80 - bins));
            }
        } else {
            return Err(format!("Missing frame {}", i));
        }
    }

    let input_array = Array3::from_shape_vec((1, num_frames, 80), features_flat)
        .map_err(|e| format!("Shape error: {}", e))?;

    // 3. Run ONNX inference
    //    Read tensor names before run() to avoid borrow conflicts
    let input_name = session
        .inputs()
        .first()
        .map(|i| i.name().to_string())
        .unwrap_or_else(|| "feats".to_string());

    let output_name = session
        .outputs()
        .first()
        .map(|o| o.name().to_string())
        .unwrap_or_else(|| "embs".to_string());

    // ort v2 API: Create a Tensor from the ndarray, then run inference
    let input_tensor = Tensor::from_array(input_array)
        .map_err(|e| format!("Failed to create input tensor: {}", e))?;

    let outputs = session
        .run(ort::inputs![input_name.as_str() => input_tensor])
        .map_err(|e| format!("ONNX inference failed: {}", e))?;

    // 4. Extract the embedding vector from the first output

    let embedding_tensor = outputs[output_name.as_str()]
        .try_extract_tensor::<f32>()
        .map_err(|e| format!("Failed to extract embedding tensor: {}", e))?;

    let embedding_vec: Vec<f32> = embedding_tensor.1.to_vec();

    if embedding_vec.is_empty() {
        return Err("Empty embedding vector".to_string());
    }

    // 5. Classify speaker using the clustering engine
    Ok(engine.process_embedding(embedding_vec))
}
