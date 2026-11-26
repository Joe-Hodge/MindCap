use mindcap_lib::asr_bench;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    meeting_id: String,
    words_dir: String,
    audio_path: String,
    out_path: String,
}

fn parse_args_from<I, S>(args: I) -> Result<CliConfig, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let args: Vec<String> = args.into_iter().map(Into::into).collect();
    let mut meeting_id = String::new();
    let mut words_dir = String::new();
    let mut audio_path = String::new();
    let mut out_path = String::new();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--meeting-id" => {
                i += 1;
                meeting_id = args.get(i).ok_or("--meeting-id requires an id")?.clone();
            }
            "--words-dir" => {
                i += 1;
                words_dir = args.get(i).ok_or("--words-dir requires a path")?.clone();
            }
            "--audio" => {
                i += 1;
                audio_path = args.get(i).ok_or("--audio requires a path")?.clone();
            }
            "--out" => {
                i += 1;
                out_path = args.get(i).ok_or("--out requires a path")?.clone();
            }
            "--help" | "-h" => return Err(usage()),
            unknown => return Err(format!("Unknown argument: {}\n\n{}", unknown, usage())),
        }
        i += 1;
    }

    if meeting_id.trim().is_empty() {
        return Err("--meeting-id is required".to_string());
    }
    if words_dir.trim().is_empty() {
        return Err("--words-dir is required".to_string());
    }
    if audio_path.trim().is_empty() {
        return Err("--audio is required".to_string());
    }
    if out_path.trim().is_empty() {
        return Err("--out is required".to_string());
    }

    Ok(CliConfig {
        meeting_id,
        words_dir,
        audio_path,
        out_path,
    })
}

fn usage() -> String {
    "Usage: cargo run --bin asr_ingest_ami -- --meeting-id <ES2002a> --words-dir <words> --audio <audio_16k_mono.wav> --out <reference_ami.json>".to_string()
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{err:#}");
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let config = parse_args_from(std::env::args()).map_err(anyhow::Error::msg)?;
    let (duration_seconds, _) = read_wav_duration(Path::new(&config.audio_path))?;
    let words = load_meeting_words(&config.meeting_id, Path::new(&config.words_dir))?;
    let segments = asr_bench::build_ami_segments(words, 1.0);
    let artifact = asr_bench::AsrTranscriptArtifact {
        input_path: config.audio_path.clone(),
        model: "ami/manual-word-reference".to_string(),
        duration_seconds,
        elapsed_ms: 0,
        real_time_factor: 0.0,
        segment_count: segments.len(),
        segments,
    };

    write_artifact(Path::new(&config.out_path), &artifact)?;
    println!(
        "AMI reference written to {} ({} segments)",
        config.out_path, artifact.segment_count
    );
    Ok(())
}

fn load_meeting_words(
    meeting_id: &str,
    words_dir: &Path,
) -> anyhow::Result<Vec<asr_bench::AmiWord>> {
    let mut words = Vec::new();
    for speaker in ["A", "B", "C", "D"] {
        let path = words_dir.join(format!("{meeting_id}.{speaker}.words.xml"));
        if !path.exists() {
            continue;
        }
        let bytes = std::fs::read(&path)?;
        let (text, _, _) = encoding_rs::WINDOWS_1252.decode(&bytes);
        words.extend(asr_bench::parse_ami_words_xml(speaker, &text)?);
    }
    Ok(words)
}

fn read_wav_duration(path: &Path) -> anyhow::Result<(f64, hound::WavSpec)> {
    let reader = hound::WavReader::open(path)?;
    let spec = reader.spec();
    let frames = reader.duration() as f64 / spec.channels as f64;
    Ok((frames / spec.sample_rate as f64, spec))
}

fn write_artifact(path: &Path, artifact: &asr_bench::AsrTranscriptArtifact) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(artifact)?)?;
    let md_path = markdown_path(path);
    let mut md = String::new();
    md.push_str("# AMI Manual Reference Transcript\n\n");
    md.push_str(&format!(
        "- Model: {}\n- Duration: {:.1}s\n- Segments: {}\n\n",
        artifact.model, artifact.duration_seconds, artifact.segment_count
    ));
    for segment in &artifact.segments {
        md.push_str(&format!(
            "**{}** ({:.2}-{:.2})\n{}\n\n",
            speaker_label(&segment.text),
            segment.start,
            segment.end,
            segment.text
        ));
    }
    std::fs::write(md_path, md)?;
    Ok(())
}

fn markdown_path(path: &Path) -> PathBuf {
    path.with_extension("md")
}

fn speaker_label(text: &str) -> &str {
    text.split(':').next().unwrap_or("Speaker")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_accepts_meeting_words_and_output_paths() {
        let config = parse_args_from([
            "asr_ingest_ami",
            "--meeting-id",
            "ES2002a",
            "--words-dir",
            "../benchmarks/asr/fixtures/ami/manual_annotations/words",
            "--audio",
            "../benchmarks/asr/fixtures/ami/ES2002a/audio_16k_mono.wav",
            "--out",
            "../benchmarks/asr/fixtures/ami/ES2002a/reference_ami.json",
        ])
        .expect("valid args should parse");

        assert_eq!(config.meeting_id, "ES2002a");
        assert_eq!(
            config.words_dir,
            "../benchmarks/asr/fixtures/ami/manual_annotations/words"
        );
        assert_eq!(
            config.audio_path,
            "../benchmarks/asr/fixtures/ami/ES2002a/audio_16k_mono.wav"
        );
        assert_eq!(
            config.out_path,
            "../benchmarks/asr/fixtures/ami/ES2002a/reference_ami.json"
        );
    }
}
