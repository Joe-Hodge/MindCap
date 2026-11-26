use anyhow::{anyhow, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    input_path: String,
    out_path: String,
    models_dir: String,
    candidate_id: String,
    num_threads: i32,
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

enum CandidateKind {
    Qwen3,
    NemoTransducer {
        dir: &'static str,
        model: &'static str,
    },
    OnlineNemoTransducer {
        dir: &'static str,
        model: &'static str,
    },
    SenseVoice,
    FireRedCtc,
}

struct CandidateSpec {
    id: &'static str,
    model_label: &'static str,
    kind: CandidateKind,
}

const CANDIDATES: &[CandidateSpec] = &[
    CandidateSpec {
        id: "qwen3-asr-06b-int8",
        model_label: "sherpa-onnx/qwen3-asr-0.6b-int8",
        kind: CandidateKind::Qwen3,
    },
    CandidateSpec {
        id: "nemotron-speech-streaming-06b-int8",
        model_label: "sherpa-onnx/nemotron-speech-streaming-en-0.6b-int8-2026-01-14",
        kind: CandidateKind::OnlineNemoTransducer {
            dir: "sherpa-onnx-nemotron-speech-streaming-en-0.6b-int8-2026-01-14",
            model: "nemo_transducer",
        },
    },
    CandidateSpec {
        id: "parakeet-tdt-06b-v2-int8",
        model_label: "sherpa-onnx/nemo-parakeet-tdt-0.6b-v2-int8",
        kind: CandidateKind::NemoTransducer {
            dir: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8",
            model: "nemo_transducer",
        },
    },
    CandidateSpec {
        id: "parakeet-tdt-06b-v3-int8",
        model_label: "sherpa-onnx/nemo-parakeet-tdt-0.6b-v3-int8",
        kind: CandidateKind::NemoTransducer {
            dir: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
            model: "nemo_transducer",
        },
    },
    CandidateSpec {
        id: "sensevoice-zh-en-ja-ko-yue-2024-07-17-int8",
        model_label: "sherpa-onnx/sense-voice-zh-en-ja-ko-yue-2024-07-17-int8",
        kind: CandidateKind::SenseVoice,
    },
    CandidateSpec {
        id: "fire-red-asr2-ctc-zh-en-2026-02-25-int8",
        model_label: "sherpa-onnx/fire-red-asr2-ctc-zh_en-int8-2026-02-25",
        kind: CandidateKind::FireRedCtc,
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

    Ok(CliConfig {
        input_path,
        out_path,
        models_dir,
        candidate_id,
        num_threads,
    })
}

fn usage() -> String {
    let ids = CANDIDATES
        .iter()
        .map(|c| c.id)
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Usage: cargo run --bin asr_candidate_transcribe -- --input <wav> --out <output.md> --candidate <id> [--models-dir <dir>] [--num-threads <n>]\nCandidates: {ids}"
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

    let started = Instant::now();
    let (samples, duration_seconds) = read_wav_as_16k_mono_f32(Path::new(&config.input_path))?;
    let segments = match &candidate.kind {
        CandidateKind::OnlineNemoTransducer { .. } => transcribe_online_nemo(
            candidate,
            Path::new(&config.models_dir),
            config.num_threads,
            &samples,
        )?,
        _ => {
            let recognizer =
                create_recognizer(candidate, Path::new(&config.models_dir), config.num_threads)?;
            transcribe_vad_segments(Path::new(&config.models_dir), &recognizer, &samples)?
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

    write_artifact(Path::new(&config.out_path), candidate.id, &artifact)?;
    eprintln!(
        "wrote {} segments to {} in {:.1}s (RTF {:.3})",
        artifact.segment_count,
        config.out_path,
        elapsed_ms as f64 / 1000.0,
        real_time_factor
    );
    Ok(())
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
    let duration_seconds = samples.len() as f64 / 16000.0;
    Ok((samples, duration_seconds))
}

fn create_recognizer(
    candidate: &CandidateSpec,
    models_dir: &Path,
    num_threads: i32,
) -> Result<sherpa_onnx::OfflineRecognizer> {
    let mut config = sherpa_onnx::OfflineRecognizerConfig::default();
    config.model_config.num_threads = num_threads;
    config.model_config.provider = Some("cpu".to_string());
    config.model_config.debug = false;

    match &candidate.kind {
        CandidateKind::Qwen3 => {
            let dir = models_dir.join("sherpa-onnx-qwen3-asr-0.6b-int8");
            require_files(&[
                dir.join("conv_frontend.onnx"),
                dir.join("encoder.int8.onnx"),
                dir.join("decoder.int8.onnx"),
                dir.join("tokenizer"),
            ])?;
            config.model_config.qwen3_asr = sherpa_onnx::OfflineQwen3ASRModelConfig {
                conv_frontend: Some(path_string(dir.join("conv_frontend.onnx"))),
                encoder: Some(path_string(dir.join("encoder.int8.onnx"))),
                decoder: Some(path_string(dir.join("decoder.int8.onnx"))),
                tokenizer: Some(path_string(dir.join("tokenizer"))),
                max_total_len: 1024,
                max_new_tokens: 512,
                ..Default::default()
            };
            config.model_config.tokens = Some(String::new());
        }
        CandidateKind::NemoTransducer { dir, model } => {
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
            config.model_config.model_type = Some((*model).to_string());
        }
        CandidateKind::OnlineNemoTransducer { .. } => {
            return Err(anyhow!(
                "{} is an online model and must be created through OnlineRecognizer",
                candidate.id
            ));
        }
        CandidateKind::SenseVoice => {
            let dir = models_dir.join("sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17");
            require_files(&[dir.join("model.int8.onnx"), dir.join("tokens.txt")])?;
            config.model_config.sense_voice = sherpa_onnx::OfflineSenseVoiceModelConfig {
                model: Some(path_string(dir.join("model.int8.onnx"))),
                language: Some("en".to_string()),
                use_itn: true,
            };
            config.model_config.tokens = Some(path_string(dir.join("tokens.txt")));
        }
        CandidateKind::FireRedCtc => {
            let dir = models_dir.join("sherpa-onnx-fire-red-asr2-ctc-zh_en-int8-2026-02-25");
            require_files(&[dir.join("model.int8.onnx"), dir.join("tokens.txt")])?;
            config.model_config.fire_red_asr_ctc = sherpa_onnx::OfflineFireRedAsrCtcModelConfig {
                model: Some(path_string(dir.join("model.int8.onnx"))),
            };
            config.model_config.tokens = Some(path_string(dir.join("tokens.txt")));
        }
    }

    sherpa_onnx::OfflineRecognizer::create(&config)
        .ok_or_else(|| anyhow!("failed to create recognizer for {}", candidate.id))
}

fn transcribe_online_nemo(
    candidate: &CandidateSpec,
    models_dir: &Path,
    num_threads: i32,
    samples: &[f32],
) -> Result<Vec<TranscriptSegment>> {
    let CandidateKind::OnlineNemoTransducer { dir, model } = &candidate.kind else {
        return Err(anyhow!("candidate is not an online NeMo transducer"));
    };

    let dir = models_dir.join(dir);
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
    config.model_config.model_type = Some((*model).to_string());
    config.model_config.num_threads = num_threads;
    config.model_config.provider = Some("cpu".to_string());
    config.decoding_method = Some("greedy_search".to_string());

    let recognizer = sherpa_onnx::OnlineRecognizer::create(&config)
        .ok_or_else(|| anyhow!("failed to create online recognizer for {}", candidate.id))?;
    transcribe_online_vad_segments(models_dir, &recognizer, samples)
}

fn transcribe_online_vad_segments(
    models_dir: &Path,
    recognizer: &sherpa_onnx::OnlineRecognizer,
    samples: &[f32],
) -> Result<Vec<TranscriptSegment>> {
    let vad_model = models_dir.join("silero_vad.onnx");
    require_files(&[vad_model.clone()])?;

    let vad_config = sherpa_onnx::VadModelConfig {
        silero_vad: sherpa_onnx::SileroVadModelConfig {
            model: Some(path_string(vad_model)),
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
        .ok_or_else(|| anyhow!("failed to create Silero VAD"))?;

    let mut segments = Vec::new();
    for window in samples.chunks(512) {
        vad.accept_waveform(window);
        drain_online_vad(&vad, recognizer, &mut segments)?;
    }
    vad.flush();
    drain_online_vad(&vad, recognizer, &mut segments)?;
    Ok(segments)
}

fn drain_online_vad(
    vad: &sherpa_onnx::VoiceActivityDetector,
    recognizer: &sherpa_onnx::OnlineRecognizer,
    segments: &mut Vec<TranscriptSegment>,
) -> Result<()> {
    while !vad.is_empty() {
        if let Some(speech) = vad.front() {
            let start = speech.start() as f64 / 16000.0;
            let speech_samples = speech.samples();
            let end = start + speech_samples.len() as f64 / 16000.0;
            let stream = recognizer.create_stream();
            stream.accept_waveform(16000, speech_samples);
            stream.input_finished();
            while recognizer.is_ready(&stream) {
                recognizer.decode(&stream);
            }
            if let Some(result) = recognizer.get_result(&stream) {
                let text = result.text.trim().to_string();
                if !text.is_empty() {
                    segments.push(TranscriptSegment { start, end, text });
                }
            }
        }
        vad.pop();
    }
    Ok(())
}

fn transcribe_vad_segments(
    models_dir: &Path,
    recognizer: &sherpa_onnx::OfflineRecognizer,
    samples: &[f32],
) -> Result<Vec<TranscriptSegment>> {
    let vad_model = models_dir.join("silero_vad.onnx");
    require_files(&[vad_model.clone()])?;

    let vad_config = sherpa_onnx::VadModelConfig {
        silero_vad: sherpa_onnx::SileroVadModelConfig {
            model: Some(path_string(vad_model)),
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
        .ok_or_else(|| anyhow!("failed to create Silero VAD"))?;

    let mut segments = Vec::new();
    for window in samples.chunks(512) {
        vad.accept_waveform(window);
        drain_vad(&vad, recognizer, &mut segments)?;
    }
    vad.flush();
    drain_vad(&vad, recognizer, &mut segments)?;
    Ok(segments)
}

fn drain_vad(
    vad: &sherpa_onnx::VoiceActivityDetector,
    recognizer: &sherpa_onnx::OfflineRecognizer,
    segments: &mut Vec<TranscriptSegment>,
) -> Result<()> {
    while !vad.is_empty() {
        if let Some(speech) = vad.front() {
            let start = speech.start() as f64 / 16000.0;
            let speech_samples = speech.samples();
            let end = start + speech_samples.len() as f64 / 16000.0;
            let stream = recognizer.create_stream();
            stream.accept_waveform(16000, speech_samples);
            recognizer.decode(&stream);

            if let Some(result) = stream.get_result() {
                let text = result.text.trim().to_string();
                if !text.is_empty() {
                    segments.push(TranscriptSegment { start, end, text });
                }
            }
        }
        vad.pop();
    }
    Ok(())
}

fn write_artifact(path: &Path, candidate_id: &str, artifact: &TranscriptArtifact) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(
        path.with_extension("json"),
        serde_json::to_string_pretty(artifact)?,
    )?;

    let mut md = String::new();
    md.push_str("# ASR Candidate Transcript\n\n");
    md.push_str(&format!("- Candidate: `{candidate_id}`\n"));
    md.push_str(&format!("- Model: {}\n", artifact.model));
    md.push_str(&format!(
        "- Duration: {:.1}s\n- Elapsed: {:.1}s\n- RTF: {:.3}\n- Segments: {}\n\n",
        artifact.duration_seconds,
        artifact.elapsed_ms as f64 / 1000.0,
        artifact.real_time_factor,
        artifact.segment_count
    ));
    for segment in &artifact.segments {
        md.push_str(&format!(
            "**Candidate** ({:.2}-{:.2})\n{}\n\n",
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
    fn parse_args_accepts_candidate_transcribe_inputs() {
        let config = parse_args_from([
            "asr_candidate_transcribe",
            "--input",
            "../benchmarks/asr/fixtures/ami/ES2002a/audio_16k_mono.wav",
            "--out",
            "../benchmarks/asr/fixtures/ami/ES2002a/candidate_parakeet_v2.md",
            "--models-dir",
            "../Models",
            "--candidate",
            "parakeet-tdt-06b-v2-int8",
            "--num-threads",
            "6",
        ])
        .expect("valid args should parse");

        assert_eq!(config.candidate_id, "parakeet-tdt-06b-v2-int8");
        assert_eq!(config.num_threads, 6);
        assert!(config.input_path.ends_with("audio_16k_mono.wav"));
        assert!(config.out_path.ends_with("candidate_parakeet_v2.md"));
        assert_eq!(config.models_dir, "../Models");
    }
}
