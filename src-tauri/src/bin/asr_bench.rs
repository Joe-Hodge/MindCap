use mindcap_lib::asr_bench;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    reference_path: String,
    candidate_path: String,
    candidate_id: String,
    out_dir: String,
    context_path: Option<String>,
}

#[derive(Debug, Serialize)]
struct ScoreArtifact {
    generated_at: String,
    score: asr_bench::AsrRunScore,
}

fn parse_args_from<I, S>(args: I) -> Result<CliConfig, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let args: Vec<String> = args.into_iter().map(Into::into).collect();
    let mut reference_path = String::new();
    let mut candidate_path = String::new();
    let mut candidate_id = String::new();
    let mut out_dir = "../benchmarks/asr/results/local-run".to_string();
    let mut context_path = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--reference" => {
                i += 1;
                reference_path = args.get(i).ok_or("--reference requires a path")?.clone();
            }
            "--candidate" => {
                i += 1;
                candidate_path = args.get(i).ok_or("--candidate requires a path")?.clone();
            }
            "--candidate-id" => {
                i += 1;
                candidate_id = args.get(i).ok_or("--candidate-id requires an id")?.clone();
            }
            "--out" => {
                i += 1;
                out_dir = args.get(i).ok_or("--out requires a directory")?.clone();
            }
            "--context" => {
                i += 1;
                context_path = Some(args.get(i).ok_or("--context requires a path")?.clone());
            }
            "--help" | "-h" => return Err(usage()),
            unknown => return Err(format!("Unknown argument: {}\n\n{}", unknown, usage())),
        }
        i += 1;
    }

    if reference_path.trim().is_empty() {
        return Err("--reference is required".to_string());
    }
    if candidate_path.trim().is_empty() {
        return Err("--candidate is required".to_string());
    }
    if candidate_id.trim().is_empty() {
        candidate_id = Path::new(&candidate_path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| "local-asr-candidate".to_string());
    }

    Ok(CliConfig {
        reference_path,
        candidate_path,
        candidate_id,
        out_dir,
        context_path,
    })
}

fn usage() -> String {
    "Usage: cargo run --bin asr_bench -- --reference <reference.json> --candidate <candidate.json> [--candidate-id <id>] [--out <dir>] [--context <context.json>]".to_string()
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{err:#}");
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let config = parse_args_from(std::env::args()).map_err(anyhow::Error::msg)?;
    let score = asr_bench::score_transcript_artifacts_with_context(
        &config.candidate_id,
        Path::new(&config.reference_path),
        Path::new(&config.candidate_path),
        config.context_path.as_deref().map(Path::new),
    )?;

    let out_dir = PathBuf::from(&config.out_dir);
    std::fs::create_dir_all(&out_dir)?;
    let artifact = ScoreArtifact {
        generated_at: chrono::Utc::now().to_rfc3339(),
        score,
    };

    std::fs::write(
        out_dir.join("scores.json"),
        serde_json::to_string_pretty(&artifact)?,
    )?;
    std::fs::write(
        out_dir.join("summary.md"),
        render_markdown_summary(&artifact),
    )?;
    println!(
        "ASR score written to {} (WER {:.3}, content WER {:.3}, CER {:.3})",
        out_dir.display(),
        artifact.score.score.word.rate,
        artifact.score.score.content_word.rate,
        artifact.score.score.character.rate
    );
    Ok(())
}

fn render_markdown_summary(artifact: &ScoreArtifact) -> String {
    let score = &artifact.score;
    let mut summary = format!(
        "# ASR Benchmark Summary\n\n- Candidate: `{}`\n- Reference model: `{}`\n- Candidate model: `{}`\n- Duration: {:.1}s\n- Candidate RTF: {:.3}\n\n| Metric | Rate | Errors | Sub | Del | Ins |\n|---|---:|---:|---:|---:|---:|\n| WER | {:.4} | {} | {} | {} | {} |\n| Content WER | {:.4} | {} | {} | {} | {} |\n| CER | {:.4} | {} | {} | {} | {} |\n",
        score.candidate_id,
        score.reference_model,
        score.candidate_model,
        score.duration_seconds,
        score.candidate_real_time_factor,
        score.score.word.rate,
        score.score.word.error_count,
        score.score.word.substitutions,
        score.score.word.deletions,
        score.score.word.insertions,
        score.score.content_word.rate,
        score.score.content_word.error_count,
        score.score.content_word.substitutions,
        score.score.content_word.deletions,
        score.score.content_word.insertions,
        score.score.character.rate,
        score.score.character.error_count,
        score.score.character.substitutions,
        score.score.character.deletions,
        score.score.character.insertions,
    );

    if let Some(context_score) = &score.context_score {
        summary.push_str(&format!(
            "\n## Context Score\n\n- Context packet: `{}`\n- Spoken term recall: {:.3} ({}/{})\n- Hallucinated unspoken terms: {} / {}\n",
            context_score.packet_id,
            context_score.spoken_term_recall,
            context_score.correct_spoken_terms,
            context_score.spoken_term_count,
            context_score.hallucinated_unspoken_terms,
            context_score.term_count.saturating_sub(context_score.spoken_term_count),
        ));
        summary.push_str(&format!(
            "- Mention recall: {:.3} ({}/{})\n- Over-mentioned context terms: {}\n\n",
            context_score.mention_recall,
            context_score.matched_mention_count,
            context_score.reference_mention_count,
            context_score.overmention_count,
        ));
        summary.push_str("| Term | Kind | Ref | Cand | Status |\n|---|---|---:|---:|---|\n");

        for term in &context_score.terms {
            let status = if term.hallucinated {
                "hallucinated"
            } else if term.missed {
                "missed"
            } else if term.correct {
                "correct"
            } else {
                "not spoken"
            };
            summary.push_str(&format!(
                "| {} | {} | {} | {} | {} |\n",
                term.text, term.kind, term.reference_mentions, term.candidate_mentions, status
            ));
        }
    }

    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_accepts_reference_candidate_and_output() {
        let config = parse_args_from([
            "asr_bench",
            "--reference",
            "../benchmarks/asr/ref.json",
            "--candidate",
            "../benchmarks/asr/cand.json",
            "--candidate-id",
            "zipformer-current",
            "--out",
            "../benchmarks/asr/results/run",
        ])
        .expect("valid args should parse");

        assert_eq!(config.reference_path, "../benchmarks/asr/ref.json");
        assert_eq!(config.candidate_path, "../benchmarks/asr/cand.json");
        assert_eq!(config.candidate_id, "zipformer-current");
        assert_eq!(config.out_dir, "../benchmarks/asr/results/run");
        assert_eq!(config.context_path, None);
    }

    #[test]
    fn parse_args_accepts_context_packet() {
        let config = parse_args_from([
            "asr_bench",
            "--reference",
            "../benchmarks/asr/ref.json",
            "--candidate",
            "../benchmarks/asr/cand.json",
            "--context",
            "../benchmarks/asr/context.json",
        ])
        .expect("valid args should parse");

        assert_eq!(
            config.context_path,
            Some("../benchmarks/asr/context.json".to_string())
        );
    }
}
