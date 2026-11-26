use crate::asr_bench::{normalize_words, AsrRunScore, AsrTranscriptArtifact};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LiveExperienceInput {
    pub first_partial_at_seconds: Option<f64>,
    pub first_commit_at_seconds: Option<f64>,
    pub commit_count: usize,
    pub average_commit_lag_seconds: f64,
    pub max_commit_lag_seconds: f64,
    pub partial_churn_ratio: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DualExperienceInput {
    pub first_speculative_at_seconds: Option<f64>,
    pub first_committed_at_seconds: Option<f64>,
    pub speculative_update_count: usize,
    pub committed_count: usize,
    pub average_commit_lag_seconds: f64,
    pub max_commit_lag_seconds: f64,
    pub speculative_churn_ratio: f64,
}

#[derive(Debug, Clone)]
pub struct ExperienceCandidateInput {
    pub candidate_id: String,
    pub content_wer: f64,
    pub cer: f64,
    pub insertion_rate: f64,
    pub deletion_rate: f64,
    pub real_time_factor: f64,
    pub duration_seconds: f64,
    pub transcript_text: String,
    pub live: Option<LiveExperienceInput>,
    pub dual: Option<DualExperienceInput>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ExperienceDecision {
    Promote,
    Hold,
    HideSpeculative,
    Reject,
    ResearchOnly,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChunkExperienceScore {
    pub commit_count: usize,
    pub average_words_per_commit: f64,
    pub too_short_fragment_rate: f64,
    pub huge_block_rate: f64,
    pub score: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ExperienceScore {
    pub candidate_id: String,
    pub decision: ExperienceDecision,
    pub overall_score: f64,
    pub quality_score: f64,
    pub latency_score: f64,
    pub trust_score: f64,
    pub runtime_score: f64,
    pub catch_up_proxy_score: f64,
    pub content_wer: f64,
    pub cer: f64,
    pub insertion_rate: f64,
    pub deletion_rate: f64,
    pub real_time_factor: f64,
    pub first_usable_text_seconds: Option<f64>,
    pub first_committed_text_seconds: Option<f64>,
    pub average_commit_lag_seconds: Option<f64>,
    pub max_commit_lag_seconds: Option<f64>,
    pub speculative_churn_ratio: Option<f64>,
    pub chunk: ChunkExperienceScore,
    pub notes: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ScoreArtifact {
    score: AsrRunScore,
}

pub fn load_experience_candidate(
    score_path: &Path,
    transcript_path: &Path,
    live_path: Option<&Path>,
    dual_path: Option<&Path>,
) -> anyhow::Result<ExperienceCandidateInput> {
    let score_artifact: ScoreArtifact =
        serde_json::from_str(&std::fs::read_to_string(score_path)?)?;
    let transcript: AsrTranscriptArtifact =
        serde_json::from_str(&std::fs::read_to_string(transcript_path)?)?;
    let live = match live_path {
        Some(path) => Some(serde_json::from_str(&std::fs::read_to_string(path)?)?),
        None => None,
    };
    let dual = match dual_path {
        Some(path) => Some(serde_json::from_str(&std::fs::read_to_string(path)?)?),
        None => None,
    };

    let score = score_artifact.score;
    let content = &score.score.content_word;
    Ok(ExperienceCandidateInput {
        candidate_id: score.candidate_id,
        content_wer: content.rate,
        cer: score.score.character.rate,
        insertion_rate: rate(content.insertions, content.reference_items),
        deletion_rate: rate(content.deletions, content.reference_items),
        real_time_factor: score.candidate_real_time_factor,
        duration_seconds: score.duration_seconds,
        transcript_text: transcript
            .segments
            .iter()
            .map(|segment| segment.text.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        live,
        dual,
    })
}

pub fn score_experience_candidate(candidate: ExperienceCandidateInput) -> ExperienceScore {
    let first_committed = candidate
        .dual
        .as_ref()
        .and_then(|dual| dual.first_committed_at_seconds)
        .or_else(|| {
            candidate
                .live
                .as_ref()
                .and_then(|live| live.first_commit_at_seconds)
        });
    let first_speculative = candidate
        .dual
        .as_ref()
        .and_then(|dual| dual.first_speculative_at_seconds)
        .or_else(|| {
            candidate
                .live
                .as_ref()
                .and_then(|live| live.first_partial_at_seconds)
        });
    let average_lag = candidate
        .dual
        .as_ref()
        .map(|dual| dual.average_commit_lag_seconds)
        .or_else(|| {
            candidate
                .live
                .as_ref()
                .map(|live| live.average_commit_lag_seconds)
        });
    let max_lag = candidate
        .dual
        .as_ref()
        .map(|dual| dual.max_commit_lag_seconds)
        .or_else(|| {
            candidate
                .live
                .as_ref()
                .map(|live| live.max_commit_lag_seconds)
        });
    let churn = candidate
        .dual
        .as_ref()
        .map(|dual| dual.speculative_churn_ratio)
        .or_else(|| candidate.live.as_ref().map(|live| live.partial_churn_ratio));
    let commit_count = candidate
        .dual
        .as_ref()
        .map(|dual| dual.committed_count)
        .or_else(|| candidate.live.as_ref().map(|live| live.commit_count))
        .unwrap_or(0);

    let first_usable = first_committed.or(first_speculative);
    let quality_score = clamp_score(
        100.0
            - candidate.content_wer * 120.0
            - candidate.cer * 30.0
            - candidate.insertion_rate * 30.0
            - candidate.deletion_rate * 15.0,
    );
    let latency_score = latency_score(first_committed, average_lag, max_lag);
    let trust_score = trust_score(candidate.content_wer, candidate.insertion_rate, churn);
    let runtime_score = clamp_score(100.0 - candidate.real_time_factor * 160.0);
    let chunk = chunk_score(&candidate.transcript_text, commit_count);
    let catch_up_proxy_score = clamp_score(quality_score * 0.65 + chunk.score * 0.35);
    let overall_score = clamp_score(
        quality_score * 0.40
            + latency_score * 0.20
            + trust_score * 0.15
            + runtime_score * 0.10
            + chunk.score * 0.10
            + catch_up_proxy_score * 0.05,
    );

    let mut notes = Vec::new();
    if candidate.content_wer > 0.35 {
        notes.push("Transcript accuracy is below the visible committed-text bar.".to_string());
    }
    if let Some(churn) = churn {
        if churn > 0.8 {
            notes.push(
                "Speculative text churn is high enough to damage trust if shown.".to_string(),
            );
        }
    }
    if chunk.too_short_fragment_rate > 0.25 {
        notes.push("Commit pattern contains many short fragments.".to_string());
    }
    if first_committed.unwrap_or(f64::INFINITY) > 4.0 {
        notes.push("First committed text arrives too late for a premium live feel.".to_string());
    }

    let decision = decision_for(&candidate, overall_score, trust_score, churn);

    ExperienceScore {
        candidate_id: candidate.candidate_id,
        decision,
        overall_score,
        quality_score,
        latency_score,
        trust_score,
        runtime_score,
        catch_up_proxy_score,
        content_wer: candidate.content_wer,
        cer: candidate.cer,
        insertion_rate: candidate.insertion_rate,
        deletion_rate: candidate.deletion_rate,
        real_time_factor: candidate.real_time_factor,
        first_usable_text_seconds: first_usable,
        first_committed_text_seconds: first_committed,
        average_commit_lag_seconds: average_lag,
        max_commit_lag_seconds: max_lag,
        speculative_churn_ratio: churn,
        chunk,
        notes,
    }
}

fn decision_for(
    candidate: &ExperienceCandidateInput,
    overall_score: f64,
    trust_score: f64,
    churn: Option<f64>,
) -> ExperienceDecision {
    if churn.unwrap_or(0.0) > 0.8 && (candidate.content_wer > 0.35 || trust_score < 45.0) {
        return ExperienceDecision::HideSpeculative;
    }
    if candidate.content_wer > 0.55 || overall_score < 45.0 {
        return ExperienceDecision::Reject;
    }
    if overall_score >= 80.0 && candidate.content_wer <= 0.22 {
        return ExperienceDecision::Promote;
    }
    ExperienceDecision::Hold
}

fn chunk_score(transcript: &str, commit_count: usize) -> ChunkExperienceScore {
    let segments: Vec<&str> = transcript
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let words = normalize_words(transcript);
    let denominator = segments.len().max(1);
    let average_words_per_commit = words.len() as f64 / denominator as f64;
    let too_short_count = segments
        .iter()
        .filter(|segment| normalize_words(segment).len() < 4)
        .count();
    let huge_count = segments
        .iter()
        .filter(|segment| normalize_words(segment).len() > 70)
        .count();
    let segment_denominator = segments.len().max(1) as f64;
    let too_short_fragment_rate = too_short_count as f64 / segment_denominator;
    let huge_block_rate = huge_count as f64 / segment_denominator;
    let score = clamp_score(
        100.0
            - short_commit_penalty(average_words_per_commit)
            - too_short_fragment_rate * 45.0
            - huge_block_rate * 35.0,
    );

    ChunkExperienceScore {
        commit_count,
        average_words_per_commit,
        too_short_fragment_rate,
        huge_block_rate,
        score,
    }
}

fn short_commit_penalty(average_words_per_commit: f64) -> f64 {
    if average_words_per_commit >= 8.0 {
        0.0
    } else {
        (8.0 - average_words_per_commit) * 6.0
    }
}

fn latency_score(first_commit: Option<f64>, average_lag: Option<f64>, max_lag: Option<f64>) -> f64 {
    let first_penalty = match first_commit {
        Some(seconds) if seconds <= 1.5 => 0.0,
        Some(seconds) if seconds <= 3.0 => (seconds - 1.5) * 8.0,
        Some(seconds) => (12.0 + (seconds - 3.0) * 12.0).min(35.0),
        None => 55.0,
    };
    let avg_penalty = average_lag.unwrap_or(2.5) * 8.0;
    let max_penalty = max_lag.unwrap_or(5.0) * 3.0;
    clamp_score(100.0 - first_penalty - avg_penalty - max_penalty)
}

fn trust_score(content_wer: f64, insertion_rate: f64, churn: Option<f64>) -> f64 {
    clamp_score(100.0 - content_wer * 95.0 - insertion_rate * 90.0 - churn.unwrap_or(0.0) * 42.0)
}

fn rate(count: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        count as f64 / total as f64
    }
}

fn clamp_score(value: f64) -> f64 {
    value.clamp(0.0, 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_high_quality_committed_candidate_as_promote() {
        let candidate = ExperienceCandidateInput {
            candidate_id: "parakeet-v2-live".to_string(),
            content_wer: 0.18,
            cer: 0.16,
            insertion_rate: 0.02,
            deletion_rate: 0.08,
            real_time_factor: 0.05,
            duration_seconds: 250.0,
            transcript_text: "This is a usable committed transcript with enough words per block. The second block is also stable and readable.".to_string(),
            live: Some(LiveExperienceInput {
                first_partial_at_seconds: None,
                first_commit_at_seconds: Some(1.4),
                commit_count: 12,
                average_commit_lag_seconds: 0.7,
                max_commit_lag_seconds: 1.6,
                partial_churn_ratio: 0.0,
            }),
            dual: None,
        };

        let score = score_experience_candidate(candidate);

        assert_eq!(score.decision, ExperienceDecision::Promote);
        assert!(score.overall_score >= 80.0);
        assert!(score.chunk.average_words_per_commit > 5.0);
    }

    #[test]
    fn penalizes_fast_speculative_text_when_it_is_churny_and_inaccurate() {
        let candidate = ExperienceCandidateInput {
            candidate_id: "nemotron-speculative".to_string(),
            content_wer: 0.46,
            cer: 0.40,
            insertion_rate: 0.20,
            deletion_rate: 0.14,
            real_time_factor: 0.12,
            duration_seconds: 250.0,
            transcript_text: "rough partial transcript with visible unstable text".to_string(),
            live: Some(LiveExperienceInput {
                first_partial_at_seconds: Some(1.0),
                first_commit_at_seconds: Some(2.5),
                commit_count: 40,
                average_commit_lag_seconds: 0.3,
                max_commit_lag_seconds: 0.5,
                partial_churn_ratio: 1.1,
            }),
            dual: None,
        };

        let score = score_experience_candidate(candidate);

        assert_eq!(score.decision, ExperienceDecision::HideSpeculative);
        assert!(score.trust_score < 45.0);
    }
}
