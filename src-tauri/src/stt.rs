use serde_json::json;
use sherpa_onnx::{OfflineRecognizer, OnlineRecognizer};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, Mutex};

const PARAKEET_V2_DIR: &str = "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8";
const LIVE_STT_MODEL_LABEL: &str = "parakeet-tdt-0.6b-v2";
const LIVE_STT_PROVIDER: &str = "cuda";
const LIVE_VAD_MIN_SILENCE_SECONDS: f32 = 0.60;
const LIVE_VAD_MIN_SPEECH_SECONDS: f32 = 0.25;
const LIVE_VAD_MAX_SPEECH_SECONDS: f32 = 20.0;

struct SafeOfflineRecognizer(OfflineRecognizer);
unsafe impl Send for SafeOfflineRecognizer {}
unsafe impl Sync for SafeOfflineRecognizer {}

struct SafeOnlineRecognizer(OnlineRecognizer);
unsafe impl Send for SafeOnlineRecognizer {}
unsafe impl Sync for SafeOnlineRecognizer {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpeculativeModel {
    Nemotron,
    Zipformer,
}

/// Live committed ASR using Parakeet v2 over VAD speech segments.
///
/// This intentionally emits only committed, punctuated transcript segments. The old
/// low-quality Zipformer partial text is not shown as live transcript output.
pub struct StreamingSttEngine {
    recognizer: Arc<Mutex<SafeOfflineRecognizer>>,
    speculative_recognizer: Option<Arc<Mutex<SafeOnlineRecognizer>>>,
    speculative_model: Option<SpeculativeModel>,
    models_dir: PathBuf,
}

impl StreamingSttEngine {
    pub fn new(models_dir: &Path) -> anyhow::Result<Self> {
        let parakeet_dir = models_dir.join(PARAKEET_V2_DIR);
        require_files(&[
            parakeet_dir.join("encoder.int8.onnx"),
            parakeet_dir.join("decoder.int8.onnx"),
            parakeet_dir.join("joiner.int8.onnx"),
            parakeet_dir.join("tokens.txt"),
            models_dir.join("silero_vad.onnx"),
        ])?;

        let mut config = sherpa_onnx::OfflineRecognizerConfig::default();
        config.model_config.transducer = sherpa_onnx::OfflineTransducerModelConfig {
            encoder: Some(path_string(parakeet_dir.join("encoder.int8.onnx"))),
            decoder: Some(path_string(parakeet_dir.join("decoder.int8.onnx"))),
            joiner: Some(path_string(parakeet_dir.join("joiner.int8.onnx"))),
        };
        config.model_config.tokens = Some(path_string(parakeet_dir.join("tokens.txt")));
        config.model_config.model_type = Some("nemo_transducer".to_string());
        config.model_config.num_threads = 4;
        config.model_config.provider = Some(LIVE_STT_PROVIDER.to_string());

        let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
            anyhow::anyhow!(
                "Failed to create Parakeet v2 live STT recognizer from {}",
                parakeet_dir.display()
            )
        })?;

        log::info!(
            "[stt] Loaded live ASR model {} from {}",
            LIVE_STT_MODEL_LABEL,
            parakeet_dir.display()
        );
        log::info!("[stt] Live ASR provider: {}", LIVE_STT_PROVIDER);

        let (speculative_recognizer, speculative_model) = create_speculative_recognizer(models_dir)
            .map(|(recognizer, model)| {
                (
                    Some(Arc::new(Mutex::new(SafeOnlineRecognizer(recognizer)))),
                    Some(model),
                )
            })
            .unwrap_or_else(|err| {
                log::warn!("[stt] Speculative streaming lane unavailable: {err:#}");
                (None, None)
            });

        Ok(Self {
            recognizer: Arc::new(Mutex::new(SafeOfflineRecognizer(recognizer))),
            speculative_recognizer,
            speculative_model,
            models_dir: models_dir.to_path_buf(),
        })
    }

    /// Spawns a dedicated thread to process an incoming audio stream and emit committed text.
    ///
    /// Returns a `JoinHandle` that resolves when the blocking thread has fully exited
    /// and the recognizer lock is released. Callers must await this handle before
    /// creating another Sherpa-ONNX instance to avoid ONNX Runtime conflicts.
    pub fn start_streaming(
        &self,
        app: AppHandle,
        mut audio_rx: mpsc::Receiver<(String, Vec<i16>)>,
        diarization_tx: Option<mpsc::Sender<crate::extractor::DiarizationJob>>,
        accumulated_transcript: Arc<Mutex<Vec<String>>>,
    ) -> tokio::task::JoinHandle<()> {
        let recognizer = self.recognizer.clone();
        let speculative_recognizer = self.speculative_recognizer.clone();
        let speculative_model = self.speculative_model;
        let models_dir = self.models_dir.clone();

        tokio::task::spawn_blocking(move || {
            let recognizer_guard = recognizer.blocking_lock();
            let speculative_guard = speculative_recognizer
                .as_ref()
                .map(|recognizer| recognizer.blocking_lock());
            let speculative_stream = speculative_guard
                .as_ref()
                .map(|recognizer| recognizer.0.create_stream());
            let mut speculative_state = SpeculativeState::default();
            let mut committed_merger = CommittedSegmentMerger::default();
            let vad = match create_live_vad(&models_dir) {
                Ok(vad) => vad,
                Err(err) => {
                    log::error!("[stt] Failed to create live VAD: {err:#}");
                    let _ = app.emit(
                        "live-debug-log",
                        format!("STT ERROR: failed to create live VAD: {err:#}"),
                    );
                    return;
                }
            };

            while let Some((source, samples)) = audio_rx.blocking_recv() {
                let samples_f32 = samples
                    .iter()
                    .map(|&sample| sample as f32 / 32768.0)
                    .collect::<Vec<_>>();

                vad.accept_waveform(&samples_f32);
                if let (Some(guard), Some(stream), Some(model)) = (
                    speculative_guard.as_ref(),
                    speculative_stream.as_ref(),
                    speculative_model,
                ) {
                    process_speculative_chunk(
                        &guard.0,
                        stream,
                        &app,
                        &source,
                        &samples_f32,
                        model,
                        &mut speculative_state,
                    );
                }
                drain_committed_segments(
                    &vad,
                    &recognizer_guard.0,
                    &app,
                    &source,
                    &samples_f32,
                    &diarization_tx,
                    &accumulated_transcript,
                    &mut committed_merger,
                );
            }

            vad.flush();
            drain_committed_segments(
                &vad,
                &recognizer_guard.0,
                &app,
                "sys",
                &[],
                &diarization_tx,
                &accumulated_transcript,
                &mut committed_merger,
            );
            if let Some(segment) = committed_merger.flush() {
                emit_committed_segment(
                    &app,
                    &segment.source,
                    &segment.text,
                    &[],
                    &diarization_tx,
                    &accumulated_transcript,
                    segment.speech_start_seconds,
                    segment.speech_end_seconds,
                    segment.decode_ms,
                );
            }

            log::info!("[stt] Parakeet v2 live STT thread exiting");
        })
    }
}

#[derive(Default)]
struct SpeculativeState {
    last_text: String,
}

#[derive(Debug, Clone)]
struct PendingCommittedSegment {
    source: String,
    text: String,
    speech_start_seconds: f64,
    speech_end_seconds: f64,
    decode_ms: u128,
}

impl PendingCommittedSegment {
    fn new(
        source: &str,
        text: &str,
        speech_start_seconds: f64,
        speech_end_seconds: f64,
        decode_ms: u128,
    ) -> Self {
        Self {
            source: source.to_string(),
            text: text.trim().to_string(),
            speech_start_seconds,
            speech_end_seconds,
            decode_ms,
        }
    }

    fn word_count(&self) -> usize {
        self.text.split_whitespace().count()
    }
}

#[derive(Default)]
struct CommittedSegmentMerger {
    pending: Option<PendingCommittedSegment>,
    emitted_any: bool,
}

impl CommittedSegmentMerger {
    fn push(&mut self, segment: PendingCommittedSegment) -> Vec<PendingCommittedSegment> {
        let Some(pending) = self.pending.take() else {
            if !self.emitted_any {
                self.emitted_any = true;
                return vec![segment];
            }
            if should_hold_committed_fragment(&segment) {
                self.pending = Some(segment);
                return Vec::new();
            }
            self.emitted_any = true;
            return vec![segment];
        };

        if pending.source != segment.source {
            let mut emitted = vec![pending];
            self.emitted_any = true;
            if should_hold_committed_fragment(&segment) {
                self.pending = Some(segment);
            } else {
                emitted.push(segment);
            }
            return emitted;
        }

        self.emitted_any = true;
        vec![PendingCommittedSegment {
            source: segment.source,
            text: join_committed_text(&pending.text, &segment.text),
            speech_start_seconds: pending.speech_start_seconds,
            speech_end_seconds: segment.speech_end_seconds,
            decode_ms: pending.decode_ms + segment.decode_ms,
        }]
    }

    fn flush(&mut self) -> Option<PendingCommittedSegment> {
        let segment = self.pending.take();
        if segment.is_some() {
            self.emitted_any = true;
        }
        segment
    }
}

fn should_hold_committed_fragment(segment: &PendingCommittedSegment) -> bool {
    segment.word_count() < 4
}

fn join_committed_text(left: &str, right: &str) -> String {
    match (left.trim(), right.trim()) {
        ("", right) => right.to_string(),
        (left, "") => left.to_string(),
        (left, right) => format!("{left} {right}"),
    }
}

#[cfg(test)]
mod committed_merge_tests {
    use super::*;

    #[test]
    fn committed_merger_holds_short_fragment_until_next_segment() {
        let mut merger = CommittedSegmentMerger::default();
        assert_eq!(
            merger
                .push(PendingCommittedSegment::new("mic", "Okay", 0.1, 0.4, 5))
                .len(),
            1
        );
        let first = PendingCommittedSegment::new("mic", "And um", 1.0, 1.8, 12);
        let second = PendingCommittedSegment::new("mic", "this is the actual point.", 2.0, 4.0, 30);

        assert!(merger.push(first).is_empty());
        let emitted = merger.push(second);

        assert_eq!(emitted.len(), 1);
        assert_eq!(emitted[0].text, "And um this is the actual point.");
        assert_eq!(emitted[0].speech_start_seconds, 1.0);
        assert_eq!(emitted[0].speech_end_seconds, 4.0);
    }

    #[test]
    fn committed_merger_flushes_pending_when_source_changes() {
        let mut merger = CommittedSegmentMerger::default();
        assert_eq!(
            merger
                .push(PendingCommittedSegment::new(
                    "mic",
                    "This starts the transcript.",
                    0.1,
                    0.8,
                    8
                ))
                .len(),
            1
        );
        let first = PendingCommittedSegment::new("mic", "Yes", 1.0, 1.4, 10);
        let second =
            PendingCommittedSegment::new("sys", "we should continue with the plan.", 1.6, 3.0, 20);

        assert!(merger.push(first).is_empty());
        let emitted = merger.push(second);

        assert_eq!(emitted.len(), 2);
        assert_eq!(emitted[0].source, "mic");
        assert_eq!(emitted[0].text, "Yes");
        assert_eq!(emitted[1].source, "sys");
        assert_eq!(emitted[1].text, "we should continue with the plan.");
    }
}

fn process_speculative_chunk(
    recognizer: &OnlineRecognizer,
    stream: &sherpa_onnx::OnlineStream,
    app: &AppHandle,
    source: &str,
    samples_f32: &[f32],
    model: SpeculativeModel,
    state: &mut SpeculativeState,
) {
    stream.accept_waveform(16000, samples_f32);
    while recognizer.is_ready(stream) {
        recognizer.decode(stream);
    }

    if let Some(result) = recognizer.get_result(stream) {
        let current_text = result.text.trim().to_string();
        if should_emit_speculative_text(&state.last_text, &current_text) {
            state.last_text = current_text.clone();
            let _ = app.emit(
                "transcript-speculative",
                json!({
                    "source": source,
                    "text": current_text,
                    "is_final": false,
                    "model": speculative_model_label(model),
                    "emitted_at_ms": now_epoch_ms()
                }),
            );
        }
    }

    if recognizer.is_endpoint(stream) {
        recognizer.reset(stream);
        state.last_text.clear();
    }
}

fn should_emit_speculative_text(previous: &str, current: &str) -> bool {
    !current.trim().is_empty() && current != previous
}

fn speculative_model_label(model: SpeculativeModel) -> &'static str {
    match model {
        SpeculativeModel::Nemotron => "nemotron-speech-streaming-0.6b",
        SpeculativeModel::Zipformer => "zipformer-current",
    }
}

fn create_speculative_recognizer(
    models_dir: &Path,
) -> anyhow::Result<(OnlineRecognizer, SpeculativeModel)> {
    if speculative_lane_disabled() {
        return Err(anyhow::anyhow!("disabled by MINDCAP_SPECULATIVE_STT=off"));
    }

    let requested = std::env::var("MINDCAP_SPECULATIVE_STT").unwrap_or_else(|_| "off".to_string());
    match requested.trim().to_lowercase().as_str() {
        "nemotron" => create_nemotron_recognizer(models_dir)
            .map(|recognizer| (recognizer, SpeculativeModel::Nemotron)),
        "zipformer" => create_zipformer_recognizer(models_dir)
            .map(|recognizer| (recognizer, SpeculativeModel::Zipformer)),
        "auto" | "" => create_nemotron_recognizer(models_dir)
            .map(|recognizer| (recognizer, SpeculativeModel::Nemotron))
            .or_else(|_| {
                create_zipformer_recognizer(models_dir)
                    .map(|recognizer| (recognizer, SpeculativeModel::Zipformer))
            }),
        other => Err(anyhow::anyhow!(
            "unknown MINDCAP_SPECULATIVE_STT value: {other}"
        )),
    }
}

fn speculative_lane_disabled() -> bool {
    std::env::var("MINDCAP_SPECULATIVE_STT")
        .map(|value| value.trim().eq_ignore_ascii_case("off"))
        .unwrap_or(false)
}

fn create_nemotron_recognizer(models_dir: &Path) -> anyhow::Result<OnlineRecognizer> {
    let dir = models_dir.join("sherpa-onnx-nemotron-speech-streaming-en-0.6b-int8-2026-01-14");
    require_files(&[
        dir.join("encoder.int8.onnx"),
        dir.join("decoder.int8.onnx"),
        dir.join("joiner.int8.onnx"),
        dir.join("tokens.txt"),
    ])?;

    let mut config = sherpa_onnx::OnlineRecognizerConfig::default();
    config.model_config.transducer = sherpa_onnx::OnlineTransducerModelConfig {
        encoder: Some(path_string(dir.join("encoder.int8.onnx"))),
        decoder: Some(path_string(dir.join("decoder.int8.onnx"))),
        joiner: Some(path_string(dir.join("joiner.int8.onnx"))),
    };
    config.model_config.tokens = Some(path_string(dir.join("tokens.txt")));
    config.model_config.model_type = Some("nemo_transducer".to_string());
    config.model_config.num_threads = 2;
    config.model_config.provider = Some("cpu".to_string());
    config.decoding_method = Some("greedy_search".to_string());
    config.enable_endpoint = true;
    config.rule1_min_trailing_silence = 1.2;
    config.rule2_min_trailing_silence = 0.8;
    config.rule3_min_utterance_length = 12.0;

    OnlineRecognizer::create(&config)
        .ok_or_else(|| anyhow::anyhow!("failed to create Nemotron speculative recognizer"))
}

fn create_zipformer_recognizer(models_dir: &Path) -> anyhow::Result<OnlineRecognizer> {
    require_files(&[
        models_dir.join("encoder-epoch-99-avg-1.onnx"),
        models_dir.join("decoder-epoch-99-avg-1.onnx"),
        models_dir.join("joiner-epoch-99-avg-1.onnx"),
        models_dir.join("tokens.txt"),
    ])?;

    let mut config = sherpa_onnx::OnlineRecognizerConfig::default();
    config.model_config.transducer = sherpa_onnx::OnlineTransducerModelConfig {
        encoder: Some(path_string(models_dir.join("encoder-epoch-99-avg-1.onnx"))),
        decoder: Some(path_string(models_dir.join("decoder-epoch-99-avg-1.onnx"))),
        joiner: Some(path_string(models_dir.join("joiner-epoch-99-avg-1.onnx"))),
    };
    config.model_config.tokens = Some(path_string(models_dir.join("tokens.txt")));
    config.model_config.num_threads = 2;
    config.model_config.provider = Some("cpu".to_string());
    config.decoding_method = Some("greedy_search".to_string());
    config.enable_endpoint = true;
    config.rule1_min_trailing_silence = 1.2;
    config.rule2_min_trailing_silence = 0.8;
    config.rule3_min_utterance_length = 12.0;

    OnlineRecognizer::create(&config)
        .ok_or_else(|| anyhow::anyhow!("failed to create Zipformer speculative recognizer"))
}

fn create_live_vad(models_dir: &Path) -> anyhow::Result<sherpa_onnx::VoiceActivityDetector> {
    let config = sherpa_onnx::VadModelConfig {
        silero_vad: sherpa_onnx::SileroVadModelConfig {
            model: Some(path_string(models_dir.join("silero_vad.onnx"))),
            threshold: 0.3,
            min_silence_duration: LIVE_VAD_MIN_SILENCE_SECONDS,
            min_speech_duration: LIVE_VAD_MIN_SPEECH_SECONDS,
            max_speech_duration: LIVE_VAD_MAX_SPEECH_SECONDS,
            ..Default::default()
        },
        sample_rate: 16000,
        num_threads: 1,
        provider: Some("cpu".to_string()),
        debug: false,
        ..Default::default()
    };

    sherpa_onnx::VoiceActivityDetector::create(&config, LIVE_VAD_MAX_SPEECH_SECONDS)
        .ok_or_else(|| anyhow::anyhow!("failed to create Silero VAD"))
}

#[allow(clippy::too_many_arguments)]
fn drain_committed_segments(
    vad: &sherpa_onnx::VoiceActivityDetector,
    recognizer: &OfflineRecognizer,
    app: &AppHandle,
    source: &str,
    source_samples: &[f32],
    diarization_tx: &Option<mpsc::Sender<crate::extractor::DiarizationJob>>,
    accumulated_transcript: &Arc<Mutex<Vec<String>>>,
    committed_merger: &mut CommittedSegmentMerger,
) {
    while !vad.is_empty() {
        if let Some(speech) = vad.front() {
            let speech_start_seconds = speech.start() as f64 / 16000.0;
            let speech_duration_seconds = speech.samples().len() as f64 / 16000.0;
            let speech_end_seconds = speech_start_seconds + speech_duration_seconds;
            let decode_started = Instant::now();
            let stream = recognizer.create_stream();
            stream.accept_waveform(16000, speech.samples());
            recognizer.decode(&stream);
            let decode_ms = decode_started.elapsed().as_millis();

            if let Some(result) = stream.get_result() {
                let final_text = result.text.trim().to_string();
                if !final_text.is_empty() {
                    let segment = PendingCommittedSegment::new(
                        source,
                        &final_text,
                        speech_start_seconds,
                        speech_end_seconds,
                        decode_ms,
                    );
                    for segment in committed_merger.push(segment) {
                        emit_committed_segment(
                            app,
                            &segment.source,
                            &segment.text,
                            source_samples,
                            diarization_tx,
                            accumulated_transcript,
                            segment.speech_start_seconds,
                            segment.speech_end_seconds,
                            segment.decode_ms,
                        );
                    }
                }
            }
        }
        vad.pop();
    }
}

fn emit_committed_segment(
    app: &AppHandle,
    source: &str,
    final_text: &str,
    source_samples: &[f32],
    diarization_tx: &Option<mpsc::Sender<crate::extractor::DiarizationJob>>,
    accumulated_transcript: &Arc<Mutex<Vec<String>>>,
    speech_start_seconds: f64,
    speech_end_seconds: f64,
    decode_ms: u128,
) {
    log::info!(
        "[stt] {} committed segment ({}): {}",
        LIVE_STT_MODEL_LABEL,
        source,
        final_text
    );

    let _ = app.emit(
        "transcript-segment",
        json!({
            "source": source,
            "text": final_text,
            "is_final": true,
            "model": LIVE_STT_MODEL_LABEL,
            "speech_start_seconds": speech_start_seconds,
            "speech_end_seconds": speech_end_seconds,
            "decode_ms": decode_ms,
            "emitted_at_ms": now_epoch_ms()
        }),
    );

    let _ = app.emit(
        "live-debug-log",
        format!(
            "STT: committed {:.2}-{:.2}s from {} (decode {}ms, {} chars)",
            speech_start_seconds,
            speech_end_seconds,
            source,
            decode_ms,
            final_text.chars().count()
        ),
    );

    let mut acc = accumulated_transcript.blocking_lock();
    acc.push(format!(
        "{}: {}",
        if source == "mic" { "Me" } else { "Speaker" },
        final_text
    ));

    if let Some(ref d_tx) = diarization_tx {
        if source == "mic" && !source_samples.is_empty() {
            let (res_tx, _) = tokio::sync::oneshot::channel();
            let _ = d_tx.blocking_send(crate::extractor::DiarizationJob {
                pcm_data: source_samples.to_vec(),
                result_tx: res_tx,
            });
        }
    }
}

fn now_epoch_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default()
}

fn require_files(paths: &[PathBuf]) -> anyhow::Result<()> {
    for path in paths {
        if !path.exists() {
            return Err(anyhow::anyhow!(
                "missing required live STT model file: {}",
                path.display()
            ));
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
    fn parakeet_v2_live_model_files_are_resolved_under_models_dir() {
        let models_dir = PathBuf::from("C:/Users/example/AppData/Roaming/MindCap/models");
        let parakeet_dir = models_dir.join(PARAKEET_V2_DIR);

        assert_eq!(
            parakeet_dir.file_name().and_then(|name| name.to_str()),
            Some("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8")
        );
    }

    #[test]
    fn live_parakeet_uses_cuda_provider() {
        assert_eq!(LIVE_STT_PROVIDER, "cuda");
    }

    #[test]
    fn live_vad_uses_benchmarked_endpoint_policy() {
        assert_eq!(LIVE_VAD_MIN_SILENCE_SECONDS, 0.60);
        assert_eq!(LIVE_VAD_MIN_SPEECH_SECONDS, 0.25);
        assert_eq!(LIVE_VAD_MAX_SPEECH_SECONDS, 20.0);
    }

    #[test]
    fn speculative_text_emits_only_when_non_empty_and_changed() {
        assert!(!should_emit_speculative_text("", ""));
        assert!(should_emit_speculative_text("", "hello"));
        assert!(!should_emit_speculative_text("hello", "hello"));
        assert!(should_emit_speculative_text("hello", "hello world"));
    }

    #[test]
    fn speculative_models_have_stable_labels() {
        assert_eq!(
            speculative_model_label(SpeculativeModel::Nemotron),
            "nemotron-speech-streaming-0.6b"
        );
        assert_eq!(
            speculative_model_label(SpeculativeModel::Zipformer),
            "zipformer-current"
        );
    }
}
