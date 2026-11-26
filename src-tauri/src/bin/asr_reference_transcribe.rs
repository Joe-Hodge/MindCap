use anyhow::{anyhow, Result};
use serde::Serialize;
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    input_path: String,
    out_path: String,
    models_dir: String,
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
            "--help" | "-h" => return Err(usage()),
            unknown => return Err(format!("Unknown argument: {}\n\n{}", unknown, usage())),
        }
        i += 1;
    }

    if input_path.trim().is_empty() {
        return Err("--input is required".to_string());
    }
    if out_path.trim().is_empty() {
        return Err("--out is required".to_string());
    }

    Ok(CliConfig {
        input_path,
        out_path,
        models_dir,
    })
}

fn usage() -> String {
    "Usage: cargo run --bin asr_reference_transcribe -- --input <wav> --out <output.md> [--models-dir <dir>]".to_string()
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let config = parse_args_from(std::env::args()).map_err(|e| anyhow!(e))?;
    let started = Instant::now();
    let (samples, duration_seconds) = read_wav_as_16k_mono_f32(Path::new(&config.input_path))?;
    let segments = transcribe_with_cohere(Path::new(&config.models_dir), &samples)?;
    let elapsed_ms = started.elapsed().as_millis();
    let real_time_factor = if duration_seconds > 0.0 {
        elapsed_ms as f64 / 1000.0 / duration_seconds
    } else {
        0.0
    };

    let artifact = TranscriptArtifact {
        input_path: config.input_path.clone(),
        model: "sherpa-onnx/cohere-transcribe-int8+silero-vad".to_string(),
        duration_seconds,
        elapsed_ms,
        real_time_factor,
        segment_count: segments.len(),
        segments,
    };

    write_artifact(Path::new(&config.out_path), &artifact)?;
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

fn transcribe_with_cohere(models_dir: &Path, samples: &[f32]) -> Result<Vec<TranscriptSegment>> {
    let cohere_dir = models_dir.join("cohere-transcribe");
    let encoder = cohere_dir.join("encoder.int8.onnx");
    let decoder = cohere_dir.join("decoder.int8.onnx");
    let tokens = cohere_dir.join("tokens.txt");
    let vad_model = models_dir.join("silero_vad.onnx");

    for path in [&encoder, &decoder, &tokens, &vad_model] {
        if !path.exists() {
            return Err(anyhow!("missing required model file: {}", path.display()));
        }
    }

    let vad_config = sherpa_onnx::VadModelConfig {
        silero_vad: sherpa_onnx::SileroVadModelConfig {
            model: Some(vad_model.to_string_lossy().into_owned()),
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

    let mut recognizer_config = sherpa_onnx::OfflineRecognizerConfig::default();
    recognizer_config.model_config.cohere_transcribe =
        sherpa_onnx::OfflineCohereTranscribeModelConfig {
            encoder: Some(encoder.to_string_lossy().into_owned()),
            decoder: Some(decoder.to_string_lossy().into_owned()),
            use_punct: true,
            use_itn: true,
            ..Default::default()
        };
    recognizer_config.model_config.tokens = Some(tokens.to_string_lossy().into_owned());
    recognizer_config.model_config.num_threads = 4;
    recognizer_config.model_config.provider = Some("cpu".to_string());

    let recognizer = sherpa_onnx::OfflineRecognizer::create(&recognizer_config)
        .ok_or_else(|| anyhow!("failed to create Cohere Transcribe recognizer"))?;

    let mut segments = Vec::new();
    for window in samples.chunks(512) {
        vad.accept_waveform(window);
        drain_vad(&vad, &recognizer, &mut segments)?;
    }
    vad.flush();
    drain_vad(&vad, &recognizer, &mut segments)?;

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
            stream.set_option("language", "en");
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

fn write_artifact(path: &Path, artifact: &TranscriptArtifact) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json_path = path.with_extension("json");
    std::fs::write(&json_path, serde_json::to_string_pretty(artifact)?)?;

    let mut md = String::new();
    md.push_str("# Cohere Reference Transcript\n\n");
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
            "**Speaker** ({:.2}-{:.2})\n{}\n\n",
            segment.start, segment.end, segment.text
        ));
    }
    std::fs::write(path, md)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_accepts_required_paths() {
        let config = parse_args_from([
            "asr_reference_transcribe",
            "--input",
            "../benchmarks/asr/fixtures/example/audio_16k_mono.wav",
            "--out",
            "../benchmarks/asr/fixtures/example/reference_cohere.md",
            "--models-dir",
            "../Models",
        ])
        .expect("valid args should parse");

        assert_eq!(
            config.input_path,
            "../benchmarks/asr/fixtures/example/audio_16k_mono.wav"
        );
        assert_eq!(
            config.out_path,
            "../benchmarks/asr/fixtures/example/reference_cohere.md"
        );
        assert_eq!(config.models_dir, "../Models");
    }
}
