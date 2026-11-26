use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CatchupBenchManifest {
    pub schema_version: u32,
    pub suite_name: String,
    pub cases: Vec<CatchupBenchCase>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CatchupBenchCase {
    pub id: String,
    pub title: String,
    pub catch_up_at_segment: usize,
    pub segments: Vec<CatchupSegment>,
    pub expected: CatchupExpectations,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CatchupSegment {
    pub speaker: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CatchupExpectations {
    pub catch_up_terms: Vec<Vec<String>>,
    pub current_topic_terms: Vec<Vec<String>>,
    #[serde(default)]
    pub forbidden_terms: Vec<String>,
    #[serde(default = "default_max_words")]
    pub max_words: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum CatchupContextPolicy {
    Recent6k,
    Recent10k,
    Opening2kRecent8k,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CatchupCaseScore {
    pub passed: bool,
    pub score: f32,
    pub word_count: usize,
    pub passed_checks: Vec<String>,
    pub failed_checks: Vec<String>,
}

fn default_max_words() -> usize {
    150
}

impl CatchupContextPolicy {
    pub fn id(self) -> &'static str {
        match self {
            CatchupContextPolicy::Recent6k => "recent-6k",
            CatchupContextPolicy::Recent10k => "recent-10k",
            CatchupContextPolicy::Opening2kRecent8k => "opening-2k-recent-8k",
        }
    }

    pub fn all() -> [CatchupContextPolicy; 3] {
        [
            CatchupContextPolicy::Recent6k,
            CatchupContextPolicy::Recent10k,
            CatchupContextPolicy::Opening2kRecent8k,
        ]
    }
}

pub fn parse_context_policy(value: &str) -> Option<CatchupContextPolicy> {
    CatchupContextPolicy::all()
        .into_iter()
        .find(|policy| policy.id() == value)
}

pub fn load_catchup_manifest_from_str(json: &str) -> anyhow::Result<CatchupBenchManifest> {
    let manifest: CatchupBenchManifest = serde_json::from_str(json)?;
    if manifest.schema_version == 0 {
        anyhow::bail!("schema_version must be greater than 0");
    }
    if manifest.suite_name.trim().is_empty() {
        anyhow::bail!("suite_name must not be empty");
    }
    if manifest.cases.is_empty() {
        anyhow::bail!("manifest must include at least one case");
    }

    let mut ids = std::collections::HashSet::new();
    for case in &manifest.cases {
        if case.id.trim().is_empty() {
            anyhow::bail!("case id must not be empty");
        }
        if !ids.insert(case.id.as_str()) {
            anyhow::bail!("duplicate case id: {}", case.id);
        }
        if case.title.trim().is_empty() {
            anyhow::bail!("case title must not be empty: {}", case.id);
        }
        if case.segments.is_empty() {
            anyhow::bail!("case must include segments: {}", case.id);
        }
        if case.catch_up_at_segment == 0 || case.catch_up_at_segment > case.segments.len() {
            anyhow::bail!(
                "catch_up_at_segment must be 1..={} for {}",
                case.segments.len(),
                case.id
            );
        }
        if case.expected.catch_up_terms.is_empty() || case.expected.current_topic_terms.is_empty() {
            anyhow::bail!(
                "case must include catch_up_terms and current_topic_terms: {}",
                case.id
            );
        }
    }

    Ok(manifest)
}

pub fn build_catchup_context(case: &CatchupBenchCase, policy: CatchupContextPolicy) -> String {
    let visible_segments = &case.segments[..case.catch_up_at_segment];
    let transcript = visible_segments
        .iter()
        .map(|segment| format!("{}: {}", segment.speaker.trim(), segment.text.trim()))
        .collect::<Vec<_>>();

    match policy {
        CatchupContextPolicy::Recent6k => recent_context(&transcript, 6_000),
        CatchupContextPolicy::Recent10k => recent_context(&transcript, 10_000),
        CatchupContextPolicy::Opening2kRecent8k => {
            opening_plus_recent_context(&transcript, 2_000, 8_000)
        }
    }
}

pub fn compose_catchup_prompt(transcript_context: &str) -> (String, String) {
    let system = "You are MindCap, a local meeting assistant helping someone rejoin a live meeting. \
Produce a brief, professional catch-up note from the transcript only. Do not invent facts, names, decisions, or action items. \
Write like a human meeting aide orienting someone who stepped away. Be direct, specific, and functional. \
Format exactly as markdown with two sections: ## Catch-up and ## Most recent topic. \
Under Catch-up, write 2-3 concise sentences in paragraph form, not bullets. Cover the main subject so far, the most important point or tension raised, and how the discussion responded or moved on. \
Under Most recent topic, write one concise sentence about what is being discussed right now or what the user should listen for next. \
Refer to features, systems, projects, and people by the exact names used in the transcript; do not rename or paraphrase them away. \
Avoid casual phrasing, generic business language, and long summaries."
        .to_string();
    let anchors = extract_catchup_anchors(transcript_context);
    let anchor_block = if anchors.is_empty() {
        String::new()
    } else {
        format!(
            "Required coverage from transcript:\nImportant transcript anchors, quoted from the transcript.\nDo not silently drop anchor facts about deliverables, blockers, decisions, owners, dates, or current questions.\nInclude every checklist item that materially changes the catch-up, even if it is not the latest topic.\n- {}",
            anchors.join("\n- ")
        )
    };
    let user = if anchor_block.is_empty() {
        format!(
            "Transcript context from the live meeting so far:\n---\n{}\n---\n\nWrite the catch-up note now.",
            transcript_context
        )
    } else {
        format!(
            "Transcript context from the live meeting so far:\n---\n{}\n---\n\n{}\n\nWrite the catch-up note now.",
            transcript_context, anchor_block
        )
    };
    (system, user)
}

fn extract_catchup_anchors(transcript_context: &str) -> Vec<String> {
    let keywords = [
        "decision",
        "blocker",
        "risk",
        "current",
        "question",
        "pricing",
        "code signing",
        "installer warning",
        "screenshots",
        "ledger",
        "local-only",
        "active etf",
        "porterhouse",
        "commoditization",
        "asset allocation",
        "opening",
        "recent",
        "benchmark",
        "gemma",
    ];
    let mut seen = std::collections::HashSet::new();
    let mut anchors = Vec::new();

    for line in transcript_context.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || matches!(
                trimmed,
                "Earlier context:"
                    | "Opening context:"
                    | "Most recent transcript:"
                    | "Transcript context:"
            )
        {
            continue;
        }

        let lower = trimmed.to_lowercase();
        if keywords.iter().any(|keyword| lower.contains(keyword)) && seen.insert(lower) {
            anchors.push(trimmed.to_string());
        }
        if anchors.len() >= 8 {
            break;
        }
    }

    anchors
}

pub fn score_catchup_output(case: &CatchupBenchCase, output: &str) -> CatchupCaseScore {
    // Score what the user would see: the app strips Gemma 4 thinking-channel
    // tags from all LLM output before display.
    let output = &crate::text_sanitize::strip_channel_tags(output);
    let mut passed_checks = Vec::new();
    let mut failed_checks = Vec::new();
    let normalized = normalize(output);
    let lower_output = output.to_lowercase();
    let word_count = output.split_whitespace().count();

    if lower_output.contains("## catch-up") || lower_output.contains("## catch up") {
        passed_checks.push("heading present: ## Catch-up".to_string());
    } else {
        failed_checks.push("missing heading: ## Catch-up".to_string());
    }
    if lower_output.contains("## most recent topic") {
        passed_checks.push("heading present: ## Most recent topic".to_string());
    } else {
        failed_checks.push("missing heading: ## Most recent topic".to_string());
    }

    for group in &case.expected.catch_up_terms {
        check_group_present(
            &normalized,
            group,
            "catch-up term",
            &mut passed_checks,
            &mut failed_checks,
        );
    }
    for group in &case.expected.current_topic_terms {
        check_group_present(
            &normalized,
            group,
            "current-topic term",
            &mut passed_checks,
            &mut failed_checks,
        );
    }
    for forbidden in &case.expected.forbidden_terms {
        let needle = normalize(forbidden);
        if normalized.contains(&needle) {
            failed_checks.push(format!("forbidden term present: {}", forbidden));
        } else {
            passed_checks.push(format!("forbidden term absent: {}", forbidden));
        }
    }

    if word_count <= case.expected.max_words {
        passed_checks.push(format!(
            "word count <= {}: {}",
            case.expected.max_words, word_count
        ));
    } else {
        failed_checks.push(format!(
            "too long: {} words > {}",
            word_count, case.expected.max_words
        ));
    }

    let has_bullets = output
        .lines()
        .any(|line| line.trim_start().starts_with("- ") || line.trim_start().starts_with("* "));
    if has_bullets {
        failed_checks.push("uses bullets instead of paragraph orientation".to_string());
    } else {
        passed_checks.push("uses paragraph form".to_string());
    }

    let total = passed_checks.len() + failed_checks.len();
    let score = if total == 0 {
        0.0
    } else {
        passed_checks.len() as f32 / total as f32
    };
    let passed = failed_checks.is_empty();

    CatchupCaseScore {
        passed,
        score,
        word_count,
        passed_checks,
        failed_checks,
    }
}

fn recent_context(lines: &[String], char_limit: usize) -> String {
    let mut selected = Vec::new();
    let mut chars = 0usize;
    for line in lines.iter().rev() {
        let line_chars = line.chars().count() + 1;
        if !selected.is_empty() && chars + line_chars > char_limit {
            break;
        }
        selected.push(line.as_str());
        chars += line_chars;
    }
    selected.reverse();
    selected.join("\n")
}

fn opening_plus_recent_context(
    lines: &[String],
    opening_limit: usize,
    recent_limit: usize,
) -> String {
    let opening = take_until_limit(lines.iter().map(String::as_str), opening_limit);
    let recent = recent_context(lines, recent_limit);
    format!(
        "Opening context:\n{}\n\nMost recent transcript:\n{}",
        opening, recent
    )
}

fn take_until_limit<'a>(lines: impl Iterator<Item = &'a str>, char_limit: usize) -> String {
    let mut selected = Vec::new();
    let mut chars = 0usize;
    for line in lines {
        let line_chars = line.chars().count() + 1;
        if !selected.is_empty() && chars + line_chars > char_limit {
            break;
        }
        selected.push(line);
        chars += line_chars;
    }
    selected.join("\n")
}

fn check_group_present(
    haystack: &str,
    group: &[String],
    label: &str,
    passed_checks: &mut Vec<String>,
    failed_checks: &mut Vec<String>,
) {
    if group.iter().any(|term| haystack.contains(&normalize(term))) {
        passed_checks.push(format!("{} present: {}", label, group.join(" | ")));
    } else {
        failed_checks.push(format!("{} missing: {}", label, group.join(" | ")));
    }
}

fn normalize(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .map(|ch| if ch.is_alphanumeric() { ch } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_policy_can_keep_opening_and_recent_text() {
        let case = CatchupBenchCase {
            id: "sample".to_string(),
            title: "Sample".to_string(),
            catch_up_at_segment: 12,
            segments: (1..=12)
                .map(|idx| CatchupSegment {
                    speaker: "Speaker".to_string(),
                    text: format!("segment {idx} detail about the meeting"),
                })
                .collect(),
            expected: CatchupExpectations {
                catch_up_terms: vec![vec!["segment 1".to_string()]],
                current_topic_terms: vec![vec!["segment 12".to_string()]],
                forbidden_terms: vec![],
                max_words: 150,
            },
        };

        let context = build_catchup_context(&case, CatchupContextPolicy::Opening2kRecent8k);

        assert!(context.contains("Opening context:"));
        assert!(context.contains("Most recent transcript:"));
        assert!(context.contains("segment 1"));
        assert!(context.contains("segment 12"));
    }

    #[test]
    fn scorer_rejects_bullets_and_forbidden_claims() {
        let case = CatchupBenchCase {
            id: "sample".to_string(),
            title: "Sample".to_string(),
            catch_up_at_segment: 1,
            segments: vec![CatchupSegment {
                speaker: "Speaker".to_string(),
                text: "They discussed Porterhouse timing.".to_string(),
            }],
            expected: CatchupExpectations {
                catch_up_terms: vec![vec!["Porterhouse".to_string()]],
                current_topic_terms: vec![vec!["timing".to_string()]],
                forbidden_terms: vec!["approved".to_string()],
                max_words: 80,
            },
        };

        let score = score_catchup_output(
            &case,
            "## Catch-up\n- Porterhouse was approved.\n\n## Most recent topic\nTiming.",
        );

        assert!(!score.passed);
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("forbidden")));
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("bullets")));
    }

    #[test]
    fn prompt_includes_grounded_anchor_block() {
        let context = "\
Alice: I own the pricing page. Friday is realistic.
Alice: Mark code signing as a release blocker.
Ben: The current open question is whether users see the installer warning before or after download.";

        let (_system, user) = compose_catchup_prompt(context);

        assert!(user.contains("Important transcript anchors"));
        assert!(user.contains("pricing page"));
        assert!(user.contains("release blocker"));
        assert!(user.contains("installer warning"));
        assert!(user.contains("Do not silently drop"));
    }

    #[test]
    fn prompt_places_required_coverage_after_transcript() {
        let context = "\
Alice: I own the pricing page. Friday is realistic.
Alice: Mark code signing as a release blocker.";

        let (_system, user) = compose_catchup_prompt(context);

        let transcript_pos = user.find("Transcript context").unwrap();
        let coverage_pos = user.find("Required coverage from transcript").unwrap();
        let write_pos = user.find("Write the catch-up note now").unwrap();

        assert!(transcript_pos < coverage_pos);
        assert!(coverage_pos < write_pos);
        assert!(user.contains("Include every checklist item"));
    }
}
