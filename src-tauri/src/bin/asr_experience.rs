use mindcap_lib::asr_experience::{self, ExperienceScore};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
struct CandidateSpec {
    label: String,
    score_path: String,
    transcript_path: String,
    live_path: Option<String>,
    dual_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliConfig {
    fixture_id: String,
    out_dir: String,
    candidates: Vec<CandidateSpec>,
}

#[derive(Debug, Serialize)]
struct ExperienceScorecard {
    generated_at: String,
    fixture_id: String,
    candidates: Vec<ExperienceScore>,
}

fn parse_args_from<I, S>(args: I) -> Result<CliConfig, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let args: Vec<String> = args.into_iter().map(Into::into).collect();
    let mut fixture_id = String::new();
    let mut out_dir = "../benchmarks/asr/results/experience/local-run".to_string();
    let mut candidates = Vec::new();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--fixture-id" => {
                i += 1;
                fixture_id = args.get(i).ok_or("--fixture-id requires a value")?.clone();
            }
            "--out" => {
                i += 1;
                out_dir = args.get(i).ok_or("--out requires a directory")?.clone();
            }
            "--candidate" => {
                i += 1;
                candidates.push(parse_candidate_spec(
                    args.get(i).ok_or("--candidate requires a spec")?,
                )?);
            }
            "--help" | "-h" => return Err(usage()),
            unknown => return Err(format!("Unknown argument: {}\n\n{}", unknown, usage())),
        }
        i += 1;
    }

    if fixture_id.trim().is_empty() {
        return Err("--fixture-id is required".to_string());
    }
    if candidates.is_empty() {
        return Err("At least one --candidate is required".to_string());
    }

    Ok(CliConfig {
        fixture_id,
        out_dir,
        candidates,
    })
}

fn parse_candidate_spec(spec: &str) -> Result<CandidateSpec, String> {
    let parts: Vec<&str> = spec.split('|').collect();
    if parts.len() < 3 || parts.len() > 5 {
        return Err(format!(
            "Invalid candidate spec `{}`. Expected label|scores.json|transcript.json[|live.json][|dual.json]",
            spec
        ));
    }
    Ok(CandidateSpec {
        label: parts[0].to_string(),
        score_path: parts[1].to_string(),
        transcript_path: parts[2].to_string(),
        live_path: parts
            .get(3)
            .filter(|value| !value.is_empty())
            .map(|value| value.to_string()),
        dual_path: parts
            .get(4)
            .filter(|value| !value.is_empty())
            .map(|value| value.to_string()),
    })
}

fn usage() -> String {
    "Usage: cargo run --bin asr_experience -- --fixture-id <id> --candidate \"label|scores.json|transcript.json[|live.json][|dual.json]\" [--candidate ...] [--out <dir>]".to_string()
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{err:#}");
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let config = parse_args_from(std::env::args()).map_err(anyhow::Error::msg)?;
    let mut candidates = Vec::new();
    for spec in &config.candidates {
        let input = asr_experience::load_experience_candidate(
            Path::new(&spec.score_path),
            Path::new(&spec.transcript_path),
            spec.live_path.as_deref().map(Path::new),
            spec.dual_path.as_deref().map(Path::new),
        )?;
        let mut score = asr_experience::score_experience_candidate(input);
        score.candidate_id = spec.label.clone();
        candidates.push(score);
    }

    candidates.sort_by(|a, b| {
        b.overall_score
            .partial_cmp(&a.overall_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let scorecard = ExperienceScorecard {
        generated_at: chrono::Utc::now().to_rfc3339(),
        fixture_id: config.fixture_id,
        candidates,
    };

    let out_dir = PathBuf::from(&config.out_dir);
    std::fs::create_dir_all(&out_dir)?;
    std::fs::write(
        out_dir.join("scorecard.json"),
        serde_json::to_string_pretty(&scorecard)?,
    )?;
    std::fs::write(
        out_dir.join("summary.md"),
        render_markdown_summary(&scorecard),
    )?;
    println!(
        "ASR experience scorecard written to {} ({} candidates)",
        out_dir.display(),
        scorecard.candidates.len()
    );
    Ok(())
}

fn render_markdown_summary(scorecard: &ExperienceScorecard) -> String {
    let mut markdown = format!(
        "# ASR Experience Scorecard\n\n- Fixture: `{}`\n- Generated: `{}`\n\n| Rank | Candidate | Decision | Overall | Quality | Latency | Trust | Runtime | Catch Up | Content WER | First usable | Avg lag | Churn |\n|---:|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n",
        scorecard.fixture_id, scorecard.generated_at
    );

    for (index, candidate) in scorecard.candidates.iter().enumerate() {
        markdown.push_str(&format!(
            "| {} | `{}` | {:?} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.3} | {} | {} | {} |\n",
            index + 1,
            candidate.candidate_id,
            candidate.decision,
            candidate.overall_score,
            candidate.quality_score,
            candidate.latency_score,
            candidate.trust_score,
            candidate.runtime_score,
            candidate.catch_up_proxy_score,
            candidate.content_wer,
            format_optional(candidate.first_usable_text_seconds),
            format_optional(candidate.average_commit_lag_seconds),
            format_optional(candidate.speculative_churn_ratio),
        ));
    }

    markdown.push_str("\n## Candidate Notes\n\n");
    for candidate in &scorecard.candidates {
        markdown.push_str(&format!(
            "### `{}`\n\n- Decision: `{:?}`\n- Average words per commit: {:.1}\n- Too-short fragment rate: {:.3}\n- Huge block rate: {:.3}\n",
            candidate.candidate_id,
            candidate.decision,
            candidate.chunk.average_words_per_commit,
            candidate.chunk.too_short_fragment_rate,
            candidate.chunk.huge_block_rate,
        ));
        if candidate.notes.is_empty() {
            markdown.push_str("- Notes: none\n\n");
        } else {
            for note in &candidate.notes {
                markdown.push_str(&format!("- {}\n", note));
            }
            markdown.push('\n');
        }
    }

    markdown
}

fn format_optional(value: Option<f64>) -> String {
    value
        .map(|value| format!("{:.2}", value))
        .unwrap_or_else(|| "n/a".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_candidate_accepts_score_transcript_and_live_paths() {
        let spec = parse_candidate_spec("parakeet|scores.json|transcript.json|live.json")
            .expect("candidate spec should parse");

        assert_eq!(spec.label, "parakeet");
        assert_eq!(spec.score_path, "scores.json");
        assert_eq!(spec.transcript_path, "transcript.json");
        assert_eq!(spec.live_path, Some("live.json".to_string()));
        assert_eq!(spec.dual_path, None);
    }

    #[test]
    fn parse_args_accepts_multiple_candidates() {
        let config = parse_args_from([
            "asr_experience",
            "--fixture-id",
            "ami-slice",
            "--candidate",
            "parakeet|p-score.json|p.json|p.live.json",
            "--candidate",
            "dual|d-score.json|d.json||d.dual.json",
            "--out",
            "results/experience",
        ])
        .expect("valid args should parse");

        assert_eq!(config.fixture_id, "ami-slice");
        assert_eq!(config.out_dir, "results/experience");
        assert_eq!(config.candidates.len(), 2);
        assert_eq!(
            config.candidates[1].dual_path,
            Some("d.dual.json".to_string())
        );
    }
}
