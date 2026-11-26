use anyhow::{anyhow, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Clone, PartialEq)]
struct CliConfig {
    input_path: String,
    out_path: String,
    models_dir: String,
    candidate_id: String,
    num_threads: i32,
    chunk_ms: usize,
    rolling_context_seconds: Option<f64>,
    rolling_step_seconds: Option<f64>,
    dual_commit_candidate_id: Option<String>,
    vad_min_silence_seconds: f32,
    vad_min_speech_seconds: f32,
    vad_max_speech_seconds: f32,
}

#[derive(Debug, Serialize)]
struct TranscriptSegment {
    start: f64,
    end: f64,
    text: String,
}

#[derive(Debug, Serialize)]
struct TranscriptArtifact {
    input_path: String,
    model: String,
    duration_seconds: f64,
    elapsed_ms: u128,
    real_time_factor: f64,
    segment_count: usize,
    segments: Vec<TranscriptSegment>,
}

#[derive(Debug, Clone)]
struct PendingReplaySegment {
    start: f64,
    end: f64,
    text: String,
    emit_time: f64,
    lag: f64,
}

impl PendingReplaySegment {
    fn word_count(&self) -> usize {
        self.text.split_whitespace().count()
    }
}

#[derive(Default)]
struct ReplayCommitMerger {
    pending: Option<PendingReplaySegment>,
    emitted_any: bool,
}

impl ReplayCommitMerger {
    fn push(&mut self, segment: PendingReplaySegment) -> Vec<PendingReplaySegment> {
        let Some(pending) = self.pending.take() else {
            if !self.emitted_any {
                self.emitted_any = true;
                return vec![segment];
            }
            if segment.word_count() < 4 {
                self.pending = Some(segment);
                return Vec::new();
            }
            self.emitted_any = true;
            return vec![segment];
        };

        self.emitted_any = true;
        vec![PendingReplaySegment {
            start: pending.start,
            end: segment.end,
            text: join_replay_text(&pending.text, &segment.text),
            emit_time: segment.emit_time,
            lag: segment.lag,
        }]
    }

    fn flush(&mut self) -> Option<PendingReplaySegment> {
        let segment = self.pending.take();
        if segment.is_some() {
            self.emitted_any = true;
        }
        segment
    }
}

fn join_replay_text(left: &str, right: &str) -> String {
    match (left.trim(), right.trim()) {
        ("", right) => right.to_string(),
        (left, "") => left.to_string(),
        (left, right) => format!("{left} {right}"),
    }
}

#[derive(Debug, Serialize)]
struct LiveMetrics {
    candidate_id: String,
    chunk_ms: usize,
    first_partial_at_seconds: Option<f64>,
    first_commit_at_seconds: Option<f64>,
    partial_update_count: usize,
    commit_count: usize,
    average_commit_lag_seconds: f64,
    max_commit_lag_seconds: f64,
    partial_churn_ratio: f64,
}

#[derive(Debug, Serialize)]
struct DualLaneMetrics {
    speculative_candidate_id: String,
    committed_candidate_id: String,
    chunk_ms: usize,
    first_speculative_at_seconds: Option<f64>,
    first_committed_at_seconds: Option<f64>,
    speculative_update_count: usize,
    committed_count: usize,
    average_commit_lag_seconds: f64,
    max_commit_lag_seconds: f64,
    speculative_churn_ratio: f64,
}

enum CandidateKind {
    ZipformerOnline,
    NemotronOnline,
    VadWindowedNemoTransducer { dir: &'static str },
    VadWindowedSenseVoice,
}

struct CandidateSpec {
    id: &'static str,
    model_label: &'static str,
    kind: CandidateKind,
}

const CANDIDATES: &[CandidateSpec] = &[
    CandidateSpec {
        id: "zipformer-current-live",
        model_label: "sherpa-onnx/current-zipformer-live",
        kind: CandidateKind::ZipformerOnline,
    },
    CandidateSpec {
        id: "nemotron-speech-streaming-06b-int8",
        model_label: "sherpa-onnx/nemotron-speech-streaming-en-0.6b-int8-2026-01-14",
        kind: CandidateKind::NemotronOnline,
    },
    CandidateSpec {
        id: "parakeet-tdt-06b-v2-int8",
        model_label: "sherpa-onnx/nemo-parakeet-tdt-0.6b-v2-int8",
        kind: CandidateKind::VadWindowedNemoTransducer {
            dir: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8",
        },
    },
    CandidateSpec {
        id: "parakeet-tdt-06b-v3-int8",
        model_label: "sherpa-onnx/nemo-parakeet-tdt-0.6b-v3-int8",
        kind: CandidateKind::VadWindowedNemoTransducer {
            dir: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
        },
    },
    CandidateSpec {
        id: "sensevoice-zh-en-ja-ko-yue-2024-07-17-int8",
        model_label: "sherpa-onnx/sense-voice-zh-en-ja-ko-yue-2024-07-17-int8",
        kind: CandidateKind::VadWindowedSenseVoice,
    },
];

fn parse_args_from<I, S>(args: I) -> std::result::Result<CliConfig, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let args: Vec<String> = args.into_iter().map(Into::into).collect();
    let mut input_path = String::new();
    let mut out_path = String::new();
    let mut models_dir = dirs::data_dir()
        .map(|p| {
            p.join("MindCap")
                .join("models")
                .to_string_lossy()
                .to_string()
        })
        .unwrap_or_else(|| "../Models".to_string());
    let mut candidate_id = String::new();
    let mut num_threads = 4;
    let mut chunk_ms = 320;
    let mut rolling_context_seconds = None;
    let mut rolling_step_seconds = None;
    let mut dual_commit_candidate_id = None;
    let mut vad_min_silence_seconds = 0.5;
    let mut vad_min_speech_seconds = 0.25;
    let mut vad_max_speech_seconds = 30.0;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--input" => {
                i += 1;
                input_path = args.get(i).ok_or("--input requires a path")?.clone();
            }
            "--out" => {
                i += 1;
                out_path = args.get(i).ok_or("--out requires a path")?.clone();
            }
            "--models-dir" => {
                i += 1;
                models_dir = args.get(i).ok_or("--models-dir requires a path")?.clone();
            }
            "--candidate" => {
                i += 1;
                candidate_id = args.get(i).ok_or("--candidate requires an id")?.clone();
            }
            "--num-threads" => {
                i += 1;
                num_threads = args
                    .get(i)
                    .ok_or("--num-threads requires a number")?
                    .parse()
                    .map_err(|_| "--num-threads must be an integer".to_string())?;
            }
            "--chunk-ms" => {
                i += 1;
                chunk_ms = args
                    .get(i)
                    .ok_or("--chunk-ms requires a number")?
                    .parse()
                    .map_err(|_| "--chunk-ms must be an integer".to_string())?;
            }
            "--rolling-context-seconds" => {
                i += 1;
                rolling_context_seconds = Some(
                    args.get(i)
                        .ok_or("--rolling-context-seconds requires a number")?
                        .parse()
                        .map_err(|_| "--rolling-context-seconds must be a number".to_string())?,
                );
            }
            "--rolling-step-seconds" => {
                i += 1;
                rolling_step_seconds = Some(
                    args.get(i)
                        .ok_or("--rolling-step-seconds requires a number")?
                        .parse()
                        .map_err(|_| "--rolling-step-seconds must be a number".to_string())?,
                );
            }
            "--dual-commit-candidate" => {
                i += 1;
                dual_commit_candidate_id = Some(
                    args.get(i)
                        .ok_or("--dual-commit-candidate requires an id")?
                        .clone(),
                );
            }
            "--vad-min-silence-seconds" => {
                i += 1;
                vad_min_silence_seconds = args
                    .get(i)
                    .ok_or("--vad-min-silence-seconds requires a number")?
                    .parse()
                    .map_err(|_| "--vad-min-silence-seconds must be a number".to_string())?;
            }
            "--vad-min-speech-seconds" => {
                i += 1;
                vad_min_speech_seconds = args
                    .get(i)
                    .ok_or("--vad-min-speech-seconds requires a number")?
                    .parse()
                    .map_err(|_| "--vad-min-speech-seconds must be a number".to_string())?;
            }
            "--vad-max-speech-seconds" => {
                i += 1;
                vad_max_speech_seconds = args
                    .get(i)
                    .ok_or("--vad-max-speech-seconds requires a number")?
                    .parse()
                    .map_err(|_| "--vad-max-speech-seconds must be a number".to_string())?;
            }
            "--help" | "-h" => return Err(usage()),
            unknown => return Err(format!("Unknown argument: {unknown}\n\n{}", usage())),
        }
        i += 1;
    }

    if input_path.trim().is_empty() {
        return Err("--input is required".to_string());
    }
    if out_path.trim().is_empty() {
        return Err("--out is required".to_string());
    }
    if candidate_id.trim().is_empty() {
        return Err("--candidate is required".to_string());
    }
    if num_threads < 1 {
        return Err("--num-threads must be at least 1".to_string());
    }
    if chunk_ms == 0 {
        return Err("--chunk-ms must be positive".to_string());
    }
    if let Some(context) = rolling_context_seconds {
        if context <= 0.0 {
            return Err("--rolling-context-seconds must be positive".to_string());
        }
    }
    if let Some(step) = rolling_step_seconds {
        if step <= 0.0 {
            return Err("--rolling-step-seconds must be positive".to_string());
        }
    }
    if vad_min_silence_seconds <= 0.0 {
        return Err("--vad-min-silence-seconds must be positive".to_string());
    }
    if vad_min_speech_seconds <= 0.0 {
        return Err("--vad-min-speech-seconds must be positive".to_string());
    }
    if vad_max_speech_seconds <= vad_min_speech_seconds {
        return Err(
            "--vad-max-speech-seconds must be greater than --vad-min-speech-seconds".to_string(),
        );
    }

    Ok(CliConfig {
        input_path,
        out_path,
        models_dir,
        candidate_id,
        num_threads,
        chunk_ms,
        rolling_context_seconds,
        rolling_step_seconds,
        dual_commit_candidate_id,
        vad_min_silence_seconds,
        vad_min_speech_seconds,
        vad_max_speech_seconds,
    })
}

fn usage() -> String {
    let ids = CANDIDATES
        .iter()
        .map(|c| c.id)
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Usage: cargo run --bin asr_live_replay -- --input <wav> --out <output.md> --candidate <id> [--dual-commit-candidate <id>] [--chunk-ms <ms>] [--rolling-context-seconds <s>] [--rolling-step-seconds <s>] [--vad-min-silence-seconds <s>] [--vad-min-speech-seconds <s>] [--vad-max-speech-seconds <s>] [--models-dir <dir>] [--num-threads <n>]\nCandidates: {ids}"
    )
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let config = parse_args_from(std::env::args()).map_err(|e| anyhow!(e))?;
    let candidate = CANDIDATES
        .iter()
        .find(|c| c.id == config.candidate_id)
        .ok_or_else(|| anyhow!("unknown candidate: {}\n\n{}", config.candidate_id, usage()))?;

    let (samples, duration_seconds) = read_wav_as_16k_mono_f32(Path::new(&config.input_path))?;
    if let Some(commit_candidate_id) = config.dual_commit_candidate_id.clone() {
        return run_dual_lane(
            config,
            candidate,
            &commit_candidate_id,
            samples,
            duration_seconds,
        );
    }
    let started = Instant::now();
    let (segments, metrics) = if let Some(context_seconds) = config.rolling_context_seconds {
        replay_rolling_window(
            candidate,
            Path::new(&config.models_dir),
            config.num_threads,
            config.chunk_ms,
            context_seconds,
            config
                .rolling_step_seconds
                .unwrap_or(context_seconds.min(5.0)),
            &samples,
        )?
    } else {
        match &candidate.kind {
            CandidateKind::ZipformerOnline | CandidateKind::NemotronOnline => replay_online(
                candidate,
                Path::new(&config.models_dir),
                config.num_threads,
                config.chunk_ms,
                &samples,
            )?,
            CandidateKind::VadWindowedNemoTransducer { .. }
            | CandidateKind::VadWindowedSenseVoice => replay_vad_windowed(
                candidate,
                Path::new(&config.models_dir),
                config.num_threads,
                config.chunk_ms,
                config.vad_min_silence_seconds,
                config.vad_min_speech_seconds,
                config.vad_max_speech_seconds,
                &samples,
            )?,
        }
    };
    let elapsed_ms = started.elapsed().as_millis();
    let real_time_factor = if duration_seconds > 0.0 {
        elapsed_ms as f64 / 1000.0 / duration_seconds
    } else {
        0.0
    };
    let artifact = TranscriptArtifact {
        input_path: config.input_path.clone(),
        model: candidate.model_label.to_string(),
        duration_seconds,
        elapsed_ms,
        real_time_factor,
        segment_count: segments.len(),
        segments,
    };
    write_outputs(Path::new(&config.out_path), &artifact, &metrics)?;
    eprintln!(
        "live replay wrote {} commits to {} in {:.1}s (RTF {:.3})",
        artifact.segment_count,
        config.out_path,
        elapsed_ms as f64 / 1000.0,
        real_time_factor
    );
    Ok(())
}

fn run_dual_lane(
    config: CliConfig,
    speculative_candidate: &CandidateSpec,
    commit_candidate_id: &str,
    samples: Vec<f32>,
    duration_seconds: f64,
) -> Result<()> {
    let commit_candidate = CANDIDATES
        .iter()
        .find(|candidate| candidate.id == commit_candidate_id)
        .ok_or_else(|| anyhow!("unknown commit candidate: {commit_candidate_id}"))?;

    let started = Instant::now();
    let (speculative_segments, speculative_metrics) = match speculative_candidate.kind {
        CandidateKind::ZipformerOnline | CandidateKind::NemotronOnline => replay_online(
            speculative_candidate,
            Path::new(&config.models_dir),
            config.num_threads,
            config.chunk_ms,
            &samples,
        )?,
        _ => {
            return Err(anyhow!(
                "{} cannot be the speculative lane because it is not online",
                speculative_candidate.id
            ))
        }
    };
    let (committed_segments, committed_metrics) = match commit_candidate.kind {
        CandidateKind::VadWindowedNemoTransducer { .. } | CandidateKind::VadWindowedSenseVoice => {
            replay_vad_windowed(
                commit_candidate,
                Path::new(&config.models_dir),
                config.num_threads,
                config.chunk_ms,
                config.vad_min_silence_seconds,
                config.vad_min_speech_seconds,
                config.vad_max_speech_seconds,
                &samples,
            )?
        }
        _ => {
            return Err(anyhow!(
                "{} cannot be the committed lane because it is not VAD-windowed",
                commit_candidate.id
            ))
        }
    };
    let elapsed_ms = started.elapsed().as_millis();
    let real_time_factor = if duration_seconds > 0.0 {
        elapsed_ms as f64 / 1000.0 / duration_seconds
    } else {
        0.0
    };

    let speculative_artifact = TranscriptArtifact {
        input_path: config.input_path.clone(),
        model: format!("speculative/{}", speculative_candidate.model_label),
        duration_seconds,
        elapsed_ms,
        real_time_factor,
        segment_count: speculative_segments.len(),
        segments: speculative_segments,
    };
    let committed_artifact = TranscriptArtifact {
        input_path: config.input_path.clone(),
        model: format!("committed/{}", commit_candidate.model_label),
        duration_seconds,
        elapsed_ms,
        real_time_factor,
        segment_count: committed_segments.len(),
        segments: committed_segments,
    };
    let dual_metrics = DualLaneMetrics {
        speculative_candidate_id: speculative_candidate.id.to_string(),
        committed_candidate_id: commit_candidate.id.to_string(),
        chunk_ms: config.chunk_ms,
        first_speculative_at_seconds: speculative_metrics.first_partial_at_seconds,
        first_committed_at_seconds: committed_metrics.first_commit_at_seconds,
        speculative_update_count: speculative_metrics.partial_update_count,
        committed_count: committed_metrics.commit_count,
        average_commit_lag_seconds: committed_metrics.average_commit_lag_seconds,
        max_commit_lag_seconds: committed_metrics.max_commit_lag_seconds,
        speculative_churn_ratio: speculative_metrics.partial_churn_ratio,
    };

    write_dual_outputs(
        Path::new(&config.out_path),
        &speculative_artifact,
        &committed_artifact,
        &dual_metrics,
    )?;
    eprintln!(
        "dual replay wrote {} speculative and {} committed segments to {} in {:.1}s (RTF {:.3})",
        speculative_artifact.segment_count,
        committed_artifact.segment_count,
        config.out_path,
        elapsed_ms as f64 / 1000.0,
        real_time_factor
    );
    Ok(())
}

fn replay_online(
    candidate: &CandidateSpec,
    models_dir: &Path,
    num_threads: i32,
    chunk_ms: usize,
    samples: &[f32],
) -> Result<(Vec<TranscriptSegment>, LiveMetrics)> {
    let recognizer = create_online_recognizer(candidate, models_dir, num_threads)?;
    let punctuation = create_punctuation(models_dir);
    let stream = recognizer.create_stream();
    let chunk_samples = 16000 * chunk_ms / 1000;
    let mut last_text = String::new();
    let mut last_commit_end = 0.0;
    let mut segments = Vec::new();
    let mut first_partial = None;
    let mut first_commit = None;
    let mut partial_updates = 0usize;
    let mut churn_edits = 0usize;
    let mut lag_sum = 0.0;
    let mut max_lag = 0.0f64;

    for (chunk_index, chunk) in samples.chunks(chunk_samples.max(1)).enumerate() {
        let audio_time = ((chunk_index * chunk_samples) + chunk.len()) as f64 / 16000.0;
        stream.accept_waveform(16000, chunk);
        while recognizer.is_ready(&stream) {
            recognizer.decode(&stream);
        }
        if let Some(result) = recognizer.get_result(&stream) {
            let current = result.text.trim().to_string();
            if !current.is_empty() && current != last_text {
                first_partial.get_or_insert(audio_time);
                partial_updates += 1;
                churn_edits += word_edit_distance(&last_text, &current);
                last_text = current;
            }
        }
        if recognizer.is_endpoint(&stream) && !last_text.is_empty() {
            let text = punctuate_if_available(&punctuation, &last_text);
            first_commit.get_or_insert(audio_time);
            let lag = chunk_ms as f64 / 1000.0;
            lag_sum += lag;
            max_lag = max_lag.max(lag);
            segments.push(TranscriptSegment {
                start: last_commit_end,
                end: audio_time,
                text,
            });
            last_commit_end = audio_time;
            recognizer.reset(&stream);
            last_text.clear();
        }
    }

    stream.input_finished();
    while recognizer.is_ready(&stream) {
        recognizer.decode(&stream);
    }
    if let Some(result) = recognizer.get_result(&stream) {
        let text = result.text.trim();
        if !text.is_empty() {
            let end = samples.len() as f64 / 16000.0;
            first_commit.get_or_insert(end);
            segments.push(TranscriptSegment {
                start: last_commit_end,
                end,
                text: punctuate_if_available(&punctuation, text),
            });
            let lag = chunk_ms as f64 / 1000.0;
            lag_sum += lag;
            max_lag = max_lag.max(lag);
        }
    }

    let metrics = build_metrics(
        candidate.id,
        chunk_ms,
        first_partial,
        first_commit,
        partial_updates,
        segments.len(),
        lag_sum,
        max_lag,
        churn_edits,
        &segments,
    );
    Ok((segments, metrics))
}

fn replay_vad_windowed(
    candidate: &CandidateSpec,
    models_dir: &Path,
    num_threads: i32,
    chunk_ms: usize,
    vad_min_silence_seconds: f32,
    vad_min_speech_seconds: f32,
    vad_max_speech_seconds: f32,
    samples: &[f32],
) -> Result<(Vec<TranscriptSegment>, LiveMetrics)> {
    let recognizer = create_offline_recognizer(candidate, models_dir, num_threads)?;
    let vad_model = models_dir.join("silero_vad.onnx");
    require_files(&[vad_model.clone()])?;
    let vad_config = sherpa_onnx::VadModelConfig {
        silero_vad: sherpa_onnx::SileroVadModelConfig {
            model: Some(path_string(vad_model)),
            threshold: 0.3,
            min_silence_duration: vad_min_silence_seconds,
            min_speech_duration: vad_min_speech_seconds,
            max_speech_duration: vad_max_speech_seconds,
            ..Default::default()
        },
        sample_rate: 16000,
        num_threads: 1,
        provider: Some("cpu".to_string()),
        debug: false,
        ..Default::default()
    };
    let vad_buffer_seconds = vad_max_speech_seconds.max(30.0);
    let vad = sherpa_onnx::VoiceActivityDetector::create(&vad_config, vad_buffer_seconds)
        .ok_or_else(|| anyhow!("failed to create Silero VAD"))?;

    let chunk_samples = 16000 * chunk_ms / 1000;
    let mut segments = Vec::new();
    let mut first_commit = None;
    let mut lag_sum = 0.0;
    let mut max_lag = 0.0f64;
    let mut merger = ReplayCommitMerger::default();

    for (chunk_index, chunk) in samples.chunks(chunk_samples.max(1)).enumerate() {
        let audio_time = ((chunk_index * chunk_samples) + chunk.len()) as f64 / 16000.0;
        vad.accept_waveform(chunk);
        drain_vad_live(
            &vad,
            &recognizer,
            audio_time,
            &mut segments,
            &mut first_commit,
            &mut lag_sum,
            &mut max_lag,
            &mut merger,
        )?;
    }
    vad.flush();
    let audio_time = samples.len() as f64 / 16000.0;
    drain_vad_live(
        &vad,
        &recognizer,
        audio_time,
        &mut segments,
        &mut first_commit,
        &mut lag_sum,
        &mut max_lag,
        &mut merger,
    )?;
    if let Some(segment) = merger.flush() {
        push_replay_segment(
            segment,
            &mut segments,
            &mut first_commit,
            &mut lag_sum,
            &mut max_lag,
        );
    }

    let metrics = build_metrics(
        candidate.id,
        chunk_ms,
        None,
        first_commit,
        0,
        segments.len(),
        lag_sum,
        max_lag,
        0,
        &segments,
    );
    Ok((segments, metrics))
}

fn replay_rolling_window(
    candidate: &CandidateSpec,
    models_dir: &Path,
    num_threads: i32,
    chunk_ms: usize,
    context_seconds: f64,
    step_seconds: f64,
    samples: &[f32],
) -> Result<(Vec<TranscriptSegment>, LiveMetrics)> {
    match candidate.kind {
        CandidateKind::VadWindowedNemoTransducer { .. } | CandidateKind::VadWindowedSenseVoice => {}
        _ => {
            return Err(anyhow!(
                "{} cannot run rolling-window replay because it is not an offline candidate",
                candidate.id
            ))
        }
    }

    let recognizer = create_offline_recognizer(candidate, models_dir, num_threads)?;
    let step_samples = ((step_seconds * 16000.0).round() as usize).max(1);
    let context_samples = ((context_seconds * 16000.0).round() as usize).max(step_samples);
    let duration_seconds = samples.len() as f64 / 16000.0;

    let mut committed_text = String::new();
    let mut segments = Vec::new();
    let mut first_commit = None;
    let mut lag_sum = 0.0;
    let mut max_lag = 0.0f64;
    let mut last_emit_time = 0.0f64;

    let mut end_sample = step_samples.min(samples.len());
    while end_sample <= samples.len() {
        let start_sample = end_sample.saturating_sub(context_samples);
        let audio_time = end_sample as f64 / 16000.0;
        let decode_started = Instant::now();
        let text = transcribe_offline_window(&recognizer, &samples[start_sample..end_sample])?;
        let decode_elapsed = decode_started.elapsed().as_secs_f64();
        let novel = append_novel_rolling_text(&mut committed_text, &text);

        if !novel.is_empty() {
            let emit_time = audio_time + decode_elapsed;
            first_commit.get_or_insert(emit_time);
            lag_sum += decode_elapsed;
            max_lag = max_lag.max(decode_elapsed);
            segments.push(TranscriptSegment {
                start: last_emit_time,
                end: audio_time.min(duration_seconds),
                text: novel,
            });
            last_emit_time = audio_time.min(duration_seconds);
        }

        if end_sample == samples.len() {
            break;
        }
        end_sample = (end_sample + step_samples).min(samples.len());
    }

    let metrics = build_metrics(
        candidate.id,
        chunk_ms,
        None,
        first_commit,
        0,
        segments.len(),
        lag_sum,
        max_lag,
        0,
        &segments,
    );
    Ok((segments, metrics))
}

fn transcribe_offline_window(
    recognizer: &sherpa_onnx::OfflineRecognizer,
    samples: &[f32],
) -> Result<String> {
    let stream = recognizer.create_stream();
    stream.accept_waveform(16000, samples);
    recognizer.decode(&stream);
    Ok(stream
        .get_result()
        .map(|result| result.text.trim().to_string())
        .unwrap_or_default())
}

#[allow(clippy::too_many_arguments)]
fn drain_vad_live(
    vad: &sherpa_onnx::VoiceActivityDetector,
    recognizer: &sherpa_onnx::OfflineRecognizer,
    audio_time: f64,
    segments: &mut Vec<TranscriptSegment>,
    first_commit: &mut Option<f64>,
    lag_sum: &mut f64,
    max_lag: &mut f64,
    merger: &mut ReplayCommitMerger,
) -> Result<()> {
    while !vad.is_empty() {
        if let Some(speech) = vad.front() {
            let decode_started = Instant::now();
            let start = speech.start() as f64 / 16000.0;
            let speech_samples = speech.samples();
            let end = start + speech_samples.len() as f64 / 16000.0;
            let stream = recognizer.create_stream();
            stream.accept_waveform(16000, speech_samples);
            recognizer.decode(&stream);
            let decode_elapsed = decode_started.elapsed().as_secs_f64();
            let emit_time = audio_time + decode_elapsed;
            let lag = (emit_time - end).max(0.0);
            if let Some(result) = stream.get_result() {
                let text = result.text.trim().to_string();
                if !text.is_empty() {
                    let segment = PendingReplaySegment {
                        start,
                        end,
                        text,
                        emit_time,
                        lag,
                    };
                    for segment in merger.push(segment) {
                        push_replay_segment(segment, segments, first_commit, lag_sum, max_lag);
                    }
                }
            }
        }
        vad.pop();
    }
    Ok(())
}

fn push_replay_segment(
    segment: PendingReplaySegment,
    segments: &mut Vec<TranscriptSegment>,
    first_commit: &mut Option<f64>,
    lag_sum: &mut f64,
    max_lag: &mut f64,
) {
    first_commit.get_or_insert(segment.emit_time);
    *lag_sum += segment.lag;
    *max_lag = (*max_lag).max(segment.lag);
    segments.push(TranscriptSegment {
        start: segment.start,
        end: segment.end,
        text: segment.text,
    });
}

fn create_online_recognizer(
    candidate: &CandidateSpec,
    models_dir: &Path,
    num_threads: i32,
) -> Result<sherpa_onnx::OnlineRecognizer> {
    let mut config = sherpa_onnx::OnlineRecognizerConfig::default();
    match &candidate.kind {
        CandidateKind::ZipformerOnline => {
            require_files(&[
                models_dir.join("encoder-epoch-99-avg-1.onnx"),
                models_dir.join("decoder-epoch-99-avg-1.onnx"),
                models_dir.join("joiner-epoch-99-avg-1.onnx"),
                models_dir.join("tokens.txt"),
            ])?;
            config.model_config.transducer = sherpa_onnx::OnlineTransducerModelConfig {
                encoder: Some(path_string(models_dir.join("encoder-epoch-99-avg-1.onnx"))),
                decoder: Some(path_string(models_dir.join("decoder-epoch-99-avg-1.onnx"))),
                joiner: Some(path_string(models_dir.join("joiner-epoch-99-avg-1.onnx"))),
            };
            config.model_config.tokens = Some(path_string(models_dir.join("tokens.txt")));
            config.enable_endpoint = true;
            config.rule1_min_trailing_silence = 2.4;
            config.rule2_min_trailing_silence = 1.2;
            config.rule3_min_utterance_length = 20.0;
        }
        CandidateKind::NemotronOnline => {
            let dir =
                models_dir.join("sherpa-onnx-nemotron-speech-streaming-en-0.6b-int8-2026-01-14");
            require_files(&[
                dir.join("encoder.int8.onnx"),
                dir.join("decoder.int8.onnx"),
                dir.join("joiner.int8.onnx"),
                dir.join("tokens.txt"),
            ])?;
            config.model_config.transducer = sherpa_onnx::OnlineTransducerModelConfig {
                encoder: Some(path_string(dir.join("encoder.int8.onnx"))),
                decoder: Some(path_string(dir.join("decoder.int8.onnx"))),
                joiner: Some(path_string(dir.join("joiner.int8.onnx"))),
            };
            config.model_config.tokens = Some(path_string(dir.join("tokens.txt")));
            config.model_config.model_type = Some("nemo_transducer".to_string());
            config.enable_endpoint = true;
            config.rule1_min_trailing_silence = 1.2;
            config.rule2_min_trailing_silence = 0.8;
            config.rule3_min_utterance_length = 20.0;
        }
        _ => return Err(anyhow!("{} is not an online candidate", candidate.id)),
    }
    config.model_config.num_threads = num_threads;
    config.model_config.provider = Some("cpu".to_string());
    config.decoding_method = Some("greedy_search".to_string());
    sherpa_onnx::OnlineRecognizer::create(&config)
        .ok_or_else(|| anyhow!("failed to create online recognizer for {}", candidate.id))
}

fn create_offline_recognizer(
    candidate: &CandidateSpec,
    models_dir: &Path,
    num_threads: i32,
) -> Result<sherpa_onnx::OfflineRecognizer> {
    let mut config = sherpa_onnx::OfflineRecognizerConfig::default();
    match &candidate.kind {
        CandidateKind::VadWindowedNemoTransducer { dir } => {
            let dir = models_dir.join(dir);
            require_files(&[
                dir.join("encoder.int8.onnx"),
                dir.join("decoder.int8.onnx"),
                dir.join("joiner.int8.onnx"),
                dir.join("tokens.txt"),
            ])?;
            config.model_config.transducer = sherpa_onnx::OfflineTransducerModelConfig {
                encoder: Some(path_string(dir.join("encoder.int8.onnx"))),
                decoder: Some(path_string(dir.join("decoder.int8.onnx"))),
                joiner: Some(path_string(dir.join("joiner.int8.onnx"))),
            };
            config.model_config.tokens = Some(path_string(dir.join("tokens.txt")));
            config.model_config.model_type = Some("nemo_transducer".to_string());
        }
        CandidateKind::VadWindowedSenseVoice => {
            let dir = models_dir.join("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17");
            require_files(&[dir.join("model.int8.onnx"), dir.join("tokens.txt")])?;
            config.model_config.sense_voice = sherpa_onnx::OfflineSenseVoiceModelConfig {
                model: Some(path_string(dir.join("model.int8.onnx"))),
                language: Some("en".to_string()),
                use_itn: true,
            };
            config.model_config.tokens = Some(path_string(dir.join("tokens.txt")));
        }
        _ => return Err(anyhow!("{} is not a VAD-windowed candidate", candidate.id)),
    }
    config.model_config.num_threads = num_threads;
    config.model_config.provider = Some("cpu".to_string());
    sherpa_onnx::OfflineRecognizer::create(&config)
        .ok_or_else(|| anyhow!("failed to create offline recognizer for {}", candidate.id))
}

fn create_punctuation(models_dir: &Path) -> Option<sherpa_onnx::OnlinePunctuation> {
    let model = models_dir.join("punct-model.int8.onnx");
    let vocab = models_dir.join("punct-bpe.vocab");
    if !model.exists() || !vocab.exists() {
        return None;
    }
    let config = sherpa_onnx::OnlinePunctuationConfig {
        model: sherpa_onnx::OnlinePunctuationModelConfig {
            cnn_bilstm: Some(path_string(model)),
            bpe_vocab: Some(path_string(vocab)),
            num_threads: 2,
            provider: Some("cpu".to_string()),
            debug: false,
            ..Default::default()
        },
    };
    sherpa_onnx::OnlinePunctuation::create(&config)
}

fn punctuate_if_available(
    punctuation: &Option<sherpa_onnx::OnlinePunctuation>,
    text: &str,
) -> String {
    let lower = text.to_lowercase();
    punctuation
        .as_ref()
        .and_then(|p| p.add_punctuation(&lower))
        .unwrap_or(lower)
}

#[allow(clippy::too_many_arguments)]
fn build_metrics(
    candidate_id: &str,
    chunk_ms: usize,
    first_partial: Option<f64>,
    first_commit: Option<f64>,
    partial_updates: usize,
    commit_count: usize,
    lag_sum: f64,
    max_lag: f64,
    churn_edits: usize,
    segments: &[TranscriptSegment],
) -> LiveMetrics {
    let final_words = segments
        .iter()
        .flat_map(|s| s.text.split_whitespace())
        .count()
        .max(1);
    LiveMetrics {
        candidate_id: candidate_id.to_string(),
        chunk_ms,
        first_partial_at_seconds: first_partial,
        first_commit_at_seconds: first_commit,
        partial_update_count: partial_updates,
        commit_count,
        average_commit_lag_seconds: if commit_count > 0 {
            lag_sum / commit_count as f64
        } else {
            0.0
        },
        max_commit_lag_seconds: max_lag,
        partial_churn_ratio: churn_edits as f64 / final_words as f64,
    }
}

fn word_edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<&str> = a.split_whitespace().collect();
    let b: Vec<&str> = b.split_whitespace().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0; b.len() + 1];
    for (i, aw) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, bw) in b.iter().enumerate() {
            curr[j + 1] = if aw == bw {
                prev[j]
            } else {
                1 + prev[j].min(prev[j + 1]).min(curr[j])
            };
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}

fn append_novel_rolling_text(committed: &mut String, rolling_text: &str) -> String {
    let candidate_words = rolling_text
        .split_whitespace()
        .filter(|word| !word.trim().is_empty())
        .collect::<Vec<_>>();
    if candidate_words.is_empty() {
        return String::new();
    }

    let committed_words = committed
        .split_whitespace()
        .filter(|word| !word.trim().is_empty())
        .collect::<Vec<_>>();
    let max_overlap = committed_words.len().min(candidate_words.len());
    let mut append_from = 0usize;
    for len in (1..=max_overlap).rev() {
        let committed_suffix = &committed_words[committed_words.len() - len..];
        if let Some(candidate_start) =
            find_word_window(candidate_words.as_slice(), committed_suffix)
        {
            append_from = candidate_start + len;
            break;
        }
    }

    let novel = candidate_words[append_from..].join(" ");
    if !novel.is_empty() {
        if !committed.trim().is_empty() {
            committed.push(' ');
        }
        committed.push_str(&novel);
    }
    novel
}

fn find_word_window(haystack: &[&str], needle: &[&str]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| words_equal_normalized(window, needle))
}

fn words_equal_normalized(left: &[&str], right: &[&str]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right.iter())
            .all(|(a, b)| normalize_overlap_word(a) == normalize_overlap_word(b))
}

fn normalize_overlap_word(word: &str) -> String {
    word.chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '\'')
        .flat_map(char::to_lowercase)
        .collect()
}

fn read_wav_as_16k_mono_f32(path: &Path) -> Result<(Vec<f32>, f64)> {
    let mut reader = hound::WavReader::open(path)?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.sample_rate != 16000 {
        return Err(anyhow!(
            "expected 16 kHz mono WAV, got {} Hz / {} channel(s): {}",
            spec.sample_rate,
            spec.channels,
            path.display()
        ));
    }
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<std::result::Result<Vec<_>, _>>()?,
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .map(|s| s.map(|v| v as f32 / 32768.0))
            .collect::<std::result::Result<Vec<_>, _>>()?,
    };
    Ok((samples.clone(), samples.len() as f64 / 16000.0))
}

fn write_outputs(path: &Path, artifact: &TranscriptArtifact, metrics: &LiveMetrics) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(
        path.with_extension("json"),
        serde_json::to_string_pretty(artifact)?,
    )?;
    std::fs::write(
        path.with_file_name(format!(
            "{}.live.json",
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("candidate")
        )),
        serde_json::to_string_pretty(metrics)?,
    )?;
    let mut md = String::new();
    md.push_str("# ASR Live Replay Transcript\n\n");
    md.push_str(&format!("- Model: {}\n", artifact.model));
    md.push_str(&format!(
        "- Duration: {:.1}s\n- Elapsed: {:.1}s\n- RTF: {:.3}\n- Commits: {}\n",
        artifact.duration_seconds,
        artifact.elapsed_ms as f64 / 1000.0,
        artifact.real_time_factor,
        artifact.segment_count
    ));
    md.push_str(&format!(
        "- First partial: {:?}\n- First commit: {:?}\n- Average commit lag: {:.3}s\n\n",
        metrics.first_partial_at_seconds,
        metrics.first_commit_at_seconds,
        metrics.average_commit_lag_seconds
    ));
    for segment in &artifact.segments {
        md.push_str(&format!(
            "**Live** ({:.2}-{:.2})\n{}\n\n",
            segment.start, segment.end, segment.text
        ));
    }
    std::fs::write(path, md)?;
    Ok(())
}

fn write_dual_outputs(
    path: &Path,
    speculative: &TranscriptArtifact,
    committed: &TranscriptArtifact,
    metrics: &DualLaneMetrics,
) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("dual_candidate");
    let speculative_path = path.with_file_name(format!("{stem}.speculative.json"));
    let committed_path = path.with_file_name(format!("{stem}.committed.json"));
    let metrics_path = path.with_file_name(format!("{stem}.dual.json"));

    std::fs::write(
        &speculative_path,
        serde_json::to_string_pretty(speculative)?,
    )?;
    std::fs::write(&committed_path, serde_json::to_string_pretty(committed)?)?;
    std::fs::write(&metrics_path, serde_json::to_string_pretty(metrics)?)?;

    let mut md = String::new();
    md.push_str("# ASR Dual-Lane Replay\n\n");
    md.push_str(&format!(
        "- Speculative: {}\n- Committed: {}\n",
        metrics.speculative_candidate_id, metrics.committed_candidate_id
    ));
    md.push_str(&format!(
        "- First speculative: {:?}\n- First committed: {:?}\n- Average commit lag: {:.3}s\n- Speculative churn: {:.3}\n\n",
        metrics.first_speculative_at_seconds,
        metrics.first_committed_at_seconds,
        metrics.average_commit_lag_seconds,
        metrics.speculative_churn_ratio
    ));
    md.push_str("## Committed Transcript\n\n");
    for segment in &committed.segments {
        md.push_str(&format!(
            "**Committed** ({:.2}-{:.2})\n{}\n\n",
            segment.start, segment.end, segment.text
        ));
    }
    md.push_str("## Speculative Transcript\n\n");
    for segment in &speculative.segments {
        md.push_str(&format!(
            "**Speculative** ({:.2}-{:.2})\n{}\n\n",
            segment.start, segment.end, segment.text
        ));
    }
    std::fs::write(path, md)?;
    Ok(())
}

fn require_files(paths: &[PathBuf]) -> Result<()> {
    for path in paths {
        if !path.exists() {
            return Err(anyhow!("missing required model file: {}", path.display()));
        }
    }
    Ok(())
}

fn path_string(path: PathBuf) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_accepts_live_replay_inputs() {
        let config = parse_args_from([
            "asr_live_replay",
            "--input",
            "../benchmarks/asr/fixtures/ami/ES2002a_slice_050_300/audio_16k_mono.wav",
            "--out",
            "../benchmarks/asr/fixtures/ami/ES2002a_slice_050_300/live_parakeet_v2.md",
            "--candidate",
            "parakeet-tdt-06b-v2-int8",
            "--chunk-ms",
            "160",
            "--num-threads",
            "6",
        ])
        .expect("valid args should parse");

        assert_eq!(config.candidate_id, "parakeet-tdt-06b-v2-int8");
        assert_eq!(config.chunk_ms, 160);
        assert_eq!(config.num_threads, 6);
        assert_eq!(config.vad_min_silence_seconds, 0.5);
        assert_eq!(config.vad_min_speech_seconds, 0.25);
        assert_eq!(config.vad_max_speech_seconds, 30.0);
        assert!(config.input_path.ends_with("audio_16k_mono.wav"));
    }

    #[test]
    fn parse_args_accepts_vad_tuning_inputs() {
        let config = parse_args_from([
            "asr_live_replay",
            "--input",
            "../benchmarks/asr/fixtures/ami/ES2002a_slice_050_300/audio_16k_mono.wav",
            "--out",
            "../benchmarks/asr/fixtures/ami/ES2002a_slice_050_300/live_parakeet_v2_app_vad.md",
            "--candidate",
            "parakeet-tdt-06b-v2-int8",
            "--vad-min-silence-seconds",
            "0.35",
            "--vad-min-speech-seconds",
            "0.25",
            "--vad-max-speech-seconds",
            "20",
        ])
        .expect("valid VAD tuning args should parse");

        assert_eq!(config.vad_min_silence_seconds, 0.35);
        assert_eq!(config.vad_min_speech_seconds, 0.25);
        assert_eq!(config.vad_max_speech_seconds, 20.0);
    }

    #[test]
    fn parse_args_accepts_rolling_window_inputs() {
        let config = parse_args_from([
            "asr_live_replay",
            "--input",
            "../benchmarks/asr/fixtures/ami/ES2002a_slice_050_300/audio_16k_mono.wav",
            "--out",
            "../benchmarks/asr/fixtures/ami/ES2002a_slice_050_300/live_parakeet_v2_rolling.md",
            "--candidate",
            "parakeet-tdt-06b-v2-int8",
            "--rolling-context-seconds",
            "20",
            "--rolling-step-seconds",
            "5",
        ])
        .expect("valid rolling args should parse");

        assert_eq!(config.rolling_context_seconds, Some(20.0));
        assert_eq!(config.rolling_step_seconds, Some(5.0));
    }

    #[test]
    fn parse_args_accepts_dual_lane_inputs() {
        let config = parse_args_from([
            "asr_live_replay",
            "--input",
            "../benchmarks/asr/fixtures/ami/ES2002a_slice_050_300/audio_16k_mono.wav",
            "--out",
            "../benchmarks/asr/fixtures/ami/ES2002a_slice_050_300/dual_nemotron_parakeet.md",
            "--candidate",
            "nemotron-speech-streaming-06b-int8",
            "--dual-commit-candidate",
            "parakeet-tdt-06b-v2-int8",
        ])
        .expect("valid dual-lane args should parse");

        assert_eq!(config.candidate_id, "nemotron-speech-streaming-06b-int8");
        assert_eq!(
            config.dual_commit_candidate_id.as_deref(),
            Some("parakeet-tdt-06b-v2-int8")
        );
    }

    #[test]
    fn rolling_text_append_uses_overlap_instead_of_duplicating_context() {
        let mut committed = String::from("we should talk about revenue growth");
        let appended =
            append_novel_rolling_text(&mut committed, "about revenue growth for the next quarter");

        assert_eq!(appended, "for the next quarter");
        assert_eq!(
            committed,
            "we should talk about revenue growth for the next quarter"
        );
    }

    #[test]
    fn rolling_text_append_matches_committed_suffix_inside_window_context() {
        let mut committed = String::from("we should talk about revenue growth");
        let appended = append_novel_rolling_text(
            &mut committed,
            "i think we should talk about revenue growth for next quarter",
        );

        assert_eq!(appended, "for next quarter");
        assert_eq!(
            committed,
            "we should talk about revenue growth for next quarter"
        );
    }

    #[test]
    fn replay_merger_holds_short_fragment_until_next_commit() {
        let mut merger = ReplayCommitMerger::default();
        assert_eq!(
            merger
                .push(PendingReplaySegment {
                    start: 0.1,
                    end: 0.4,
                    text: "Okay".to_string(),
                    emit_time: 0.6,
                    lag: 0.2,
                })
                .len(),
            1
        );
        let first = PendingReplaySegment {
            start: 1.0,
            end: 1.5,
            text: "And um".to_string(),
            emit_time: 1.8,
            lag: 0.3,
        };
        let second = PendingReplaySegment {
            start: 2.0,
            end: 4.0,
            text: "this is the actual point.".to_string(),
            emit_time: 4.2,
            lag: 0.2,
        };

        assert!(merger.push(first).is_empty());
        let emitted = merger.push(second);

        assert_eq!(emitted.len(), 1);
        assert_eq!(emitted[0].text, "And um this is the actual point.");
        assert_eq!(emitted[0].start, 1.0);
        assert_eq!(emitted[0].end, 4.0);
        assert_eq!(emitted[0].emit_time, 4.2);
    }
}
