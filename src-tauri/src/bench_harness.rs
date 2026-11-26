use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BenchmarkManifest {
    pub schema_version: u32,
    pub benchmark_name: String,
    pub candidates: Vec<CandidateModel>,
    pub cases: Vec<BenchmarkCase>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CandidateModel {
    pub id: String,
    pub display_name: String,
    pub family: String,
    pub repo: String,
    pub filename_hint: String,
    pub license: String,
    pub recommended: bool,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub context_tokens: Option<u32>,
    #[serde(default)]
    pub size_gb_estimate: Option<f32>,
    #[serde(default)]
    pub rationale: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BenchmarkCase {
    pub id: String,
    pub title: String,
    pub task: String,
    #[serde(default)]
    pub severity: CaseSeverity,
    #[serde(default = "default_case_weight")]
    pub weight: f32,
    pub system_prompt: String,
    pub user_prompt: String,
    pub temperature: f32,
    pub max_context_tokens: u32,
    pub max_output_tokens: usize,
    pub checks: AutomatedChecks,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum CaseSeverity {
    Critical,
    #[default]
    Major,
    Informational,
}

fn default_case_weight() -> f32 {
    1.0
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct AutomatedChecks {
    #[serde(default)]
    pub required_substrings: Vec<String>,
    #[serde(default)]
    pub forbidden_substrings: Vec<String>,
    #[serde(default)]
    pub required_headings: Vec<String>,
    #[serde(default)]
    pub min_chars: Option<usize>,
    #[serde(default)]
    pub max_chars: Option<usize>,
    #[serde(default)]
    pub require_json: bool,
    #[serde(default)]
    pub required_json_keys: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CaseScore {
    pub case_id: String,
    pub passed: bool,
    pub score: f32,
    pub passed_checks: Vec<String>,
    pub failed_checks: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BenchmarkRunSummary {
    pub model_id: String,
    pub model_path: String,
    pub case_count: usize,
    pub passed_count: usize,
    pub average_score: f32,
    pub weighted_average_score: f32,
    pub critical_failed_count: usize,
    pub cases: Vec<CaseScore>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct BenchmarkHardwareMetadata {
    #[serde(default)]
    pub gpu_name: Option<String>,
    #[serde(default)]
    pub driver_version: Option<String>,
    #[serde(default)]
    pub cuda_version: Option<String>,
    #[serde(default)]
    pub vram_mb: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct BenchmarkRunMetadata {
    pub suite_id: String,
    pub suite_version: String,
    pub run_label: String,
    pub model_id: String,
    pub model_path: String,
    pub run_mode: String,
    pub prompt_variant: String,
    pub context_tokens: u32,
    pub max_output_tokens: usize,
    pub n_gpu_layers: u32,
    pub hardware: BenchmarkHardwareMetadata,
    pub git_commit: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchmarkRunMetadataInput {
    pub suite_id: String,
    pub suite_version: String,
    pub run_label: String,
    pub model_id: String,
    pub model_path: String,
    pub run_mode: String,
    pub prompt_variant: String,
    pub context_tokens: u32,
    pub max_output_tokens: usize,
    pub n_gpu_layers: u32,
    pub hardware: BenchmarkHardwareMetadata,
}

pub fn build_run_metadata(input: BenchmarkRunMetadataInput) -> BenchmarkRunMetadata {
    BenchmarkRunMetadata {
        suite_id: input.suite_id,
        suite_version: input.suite_version,
        run_label: input.run_label,
        model_id: input.model_id,
        model_path: input.model_path,
        run_mode: input.run_mode,
        prompt_variant: input.prompt_variant,
        context_tokens: input.context_tokens,
        max_output_tokens: input.max_output_tokens,
        n_gpu_layers: input.n_gpu_layers,
        hardware: input.hardware,
        git_commit: git_commit_short(),
        created_at: chrono::Local::now().to_rfc3339(),
    }
}

pub fn detect_nvidia_smi_hardware() -> BenchmarkHardwareMetadata {
    let output = std::process::Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,driver_version,memory.total",
            "--format=csv,noheader",
        ])
        .output();

    match output {
        Ok(output) if output.status.success() => {
            parse_nvidia_smi_csv(&String::from_utf8_lossy(&output.stdout)).unwrap_or_default()
        }
        _ => BenchmarkHardwareMetadata::default(),
    }
}

pub fn parse_nvidia_smi_csv(output: &str) -> Option<BenchmarkHardwareMetadata> {
    let first_line = output.lines().find(|line| !line.trim().is_empty())?;
    let columns = first_line
        .split(',')
        .map(|part| part.trim())
        .collect::<Vec<_>>();
    if columns.len() < 3 {
        return None;
    }

    let (cuda_version, memory_column) = if columns.len() >= 4 {
        (
            Some(columns[2].to_string()).filter(|value| !value.is_empty()),
            columns[3],
        )
    } else {
        (None, columns[2])
    };

    let vram_mb = memory_column
        .split_whitespace()
        .next()
        .and_then(|value| value.parse::<u64>().ok());

    Some(BenchmarkHardwareMetadata {
        gpu_name: Some(columns[0].to_string()).filter(|value| !value.is_empty()),
        driver_version: Some(columns[1].to_string()).filter(|value| !value.is_empty()),
        cuda_version,
        vram_mb,
    })
}

pub fn git_commit_short() -> Option<String> {
    let output = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let commit = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!commit.is_empty()).then_some(commit)
}

pub fn load_manifest_from_str(json: &str) -> anyhow::Result<BenchmarkManifest> {
    let manifest: BenchmarkManifest = serde_json::from_str(json)?;
    if manifest.schema_version == 0 {
        anyhow::bail!("schema_version must be greater than 0");
    }
    if manifest.benchmark_name.trim().is_empty() {
        anyhow::bail!("benchmark_name must not be empty");
    }
    if manifest.candidates.is_empty() {
        anyhow::bail!("manifest must include at least one candidate model");
    }
    if manifest.cases.is_empty() {
        anyhow::bail!("manifest must include at least one benchmark case");
    }

    let mut candidate_ids = HashSet::new();
    for candidate in &manifest.candidates {
        if candidate.id.trim().is_empty() {
            anyhow::bail!("candidate id must not be empty");
        }
        if !candidate_ids.insert(candidate.id.as_str()) {
            anyhow::bail!("duplicate candidate id: {}", candidate.id);
        }
    }

    let mut case_ids = HashSet::new();
    for case in &manifest.cases {
        if case.id.trim().is_empty() {
            anyhow::bail!("case id must not be empty");
        }
        if !case_ids.insert(case.id.as_str()) {
            anyhow::bail!("duplicate case id: {}", case.id);
        }
        if case.weight <= 0.0 {
            anyhow::bail!("case weight must be greater than 0: {}", case.id);
        }
    }

    Ok(manifest)
}

pub fn score_output(case: &BenchmarkCase, output: &str) -> CaseScore {
    let mut passed_checks = Vec::new();
    let mut failed_checks = Vec::new();
    // Pre-strip thinking channel tags so scoring evaluates actual content
    let cleaned_output = strip_channel_tags(output);
    let output_lower = cleaned_output.to_lowercase();
    let normalized_headings = normalized_markdown_headings(&cleaned_output);

    if cleaned_output.trim().is_empty() {
        failed_checks.push("empty output".to_string());
    }

    for marker in hidden_reasoning_markers() {
        if output_lower.contains(marker) {
            failed_checks.push(format!("hidden reasoning marker present: {}", marker));
        }
    }

    for required in &case.checks.required_substrings {
        if output_lower.contains(&required.to_lowercase()) {
            passed_checks.push(format!("required substring present: {}", required));
        } else {
            failed_checks.push(format!("missing required substring: {}", required));
        }
    }

    for forbidden in &case.checks.forbidden_substrings {
        if contains_forbidden(&output_lower, forbidden) {
            failed_checks.push(format!("forbidden substring present: {}", forbidden));
        } else {
            passed_checks.push(format!("forbidden substring absent: {}", forbidden));
        }
    }

    for heading in &case.checks.required_headings {
        let normalized_heading = normalize_heading_text(heading);
        if normalized_headings
            .iter()
            .any(|candidate| candidate.contains(&normalized_heading))
        {
            passed_checks.push(format!("required heading present: {}", heading));
        } else {
            failed_checks.push(format!("missing required heading: {}", heading));
        }
    }

    if let Some(min_chars) = case.checks.min_chars {
        if cleaned_output.chars().count() >= min_chars
            || is_grounded_missing_context_refusal(case, &cleaned_output)
        {
            passed_checks.push(format!("minimum length met: {}", min_chars));
        } else {
            failed_checks.push(format!("below minimum length: {}", min_chars));
        }
    }

    if let Some(max_chars) = case.checks.max_chars {
        if cleaned_output.chars().count() <= max_chars {
            passed_checks.push(format!("maximum length met: {}", max_chars));
        } else {
            failed_checks.push(format!("above maximum length: {}", max_chars));
        }
    }

    if case.checks.require_json || !case.checks.required_json_keys.is_empty() {
        match parse_jsonish_output(&cleaned_output) {
            Ok(value) => {
                passed_checks.push("valid JSON".to_string());
                for key in &case.checks.required_json_keys {
                    if value.get(key).is_some() {
                        passed_checks.push(format!("required JSON key present: {}", key));
                    } else {
                        failed_checks.push(format!("missing required JSON key: {}", key));
                    }
                }
            }
            Err(_) => {
                failed_checks.push("output is not valid JSON".to_string());
                for key in &case.checks.required_json_keys {
                    failed_checks.push(format!("missing required JSON key: {}", key));
                }
            }
        }
    }

    let total = passed_checks.len() + failed_checks.len();
    let score = if total == 0 {
        1.0
    } else {
        passed_checks.len() as f32 / total as f32
    };

    CaseScore {
        case_id: case.id.clone(),
        passed: failed_checks.is_empty(),
        score,
        passed_checks,
        failed_checks,
    }
}

pub fn add_failed_check(score: &mut CaseScore, check: impl Into<String>) {
    score.failed_checks.push(check.into());
    recompute_score(score);
}

fn recompute_score(score: &mut CaseScore) {
    let total = score.passed_checks.len() + score.failed_checks.len();
    score.score = if total == 0 {
        1.0
    } else {
        score.passed_checks.len() as f32 / total as f32
    };
    score.passed = score.failed_checks.is_empty();
}

fn hidden_reasoning_markers() -> &'static [&'static str] {
    &[
        "<think>",
        "</think>",
        "thinking process:",
        "analyze the request",
        "chain-of-thought",
        "internal reasoning",
    ]
}

use crate::text_sanitize::strip_channel_tags;

fn contains_forbidden(output_lower: &str, forbidden: &str) -> bool {
    let forbidden_lower = forbidden.to_lowercase();
    if forbidden_lower
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch.is_ascii_whitespace())
    {
        contains_with_alphanumeric_boundaries(output_lower, &forbidden_lower)
    } else {
        output_lower.contains(&forbidden_lower)
    }
}

fn contains_with_alphanumeric_boundaries(haystack: &str, needle: &str) -> bool {
    for (start, _) in haystack.match_indices(needle) {
        let end = start + needle.len();
        let before = haystack[..start].chars().next_back();
        let after = haystack[end..].chars().next();
        let before_ok = before.map(|ch| !ch.is_ascii_alphanumeric()).unwrap_or(true);
        let after_ok = after.map(|ch| !ch.is_ascii_alphanumeric()).unwrap_or(true);
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

fn is_grounded_missing_context_refusal(case: &BenchmarkCase, output: &str) -> bool {
    output
        .to_lowercase()
        .contains("not enough relevant context")
        && case
            .checks
            .required_substrings
            .iter()
            .any(|required| required.eq_ignore_ascii_case("not enough relevant context"))
}

fn normalized_markdown_headings(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                Some(normalize_heading_text(trimmed))
            } else {
                None
            }
        })
        .collect()
}

fn normalize_heading_text(text: &str) -> String {
    let without_hashes = text.trim_start_matches('#');
    let mut normalized = String::new();
    let mut last_was_space = true;
    for ch in without_hashes.chars().flat_map(|ch| ch.to_lowercase()) {
        if ch.is_ascii_alphanumeric() {
            normalized.push(ch);
            last_was_space = false;
        } else if !last_was_space {
            normalized.push(' ');
            last_was_space = true;
        }
    }
    normalized.trim().to_string()
}

fn parse_jsonish_output(output: &str) -> anyhow::Result<serde_json::Value> {
    let trimmed = output.trim();
    // Strip markdown code fences
    let without_fence = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .unwrap_or(trimmed)
        .trim()
        .strip_suffix("```")
        .unwrap_or(trimmed)
        .trim();
    // Strip any residual thinking channel tags
    let clean = strip_channel_tags(without_fence);
    let clean = clean.trim();
    Ok(serde_json::from_str(clean)?)
}

#[allow(dead_code)]
pub fn build_run_summary(
    model_id: &str,
    model_path: &str,
    cases: Vec<CaseScore>,
) -> BenchmarkRunSummary {
    let case_count = cases.len();
    let passed_count = cases.iter().filter(|case| case.passed).count();
    let average_score = if case_count == 0 {
        0.0
    } else {
        cases.iter().map(|case| case.score).sum::<f32>() / case_count as f32
    };

    BenchmarkRunSummary {
        model_id: model_id.to_string(),
        model_path: model_path.to_string(),
        case_count,
        passed_count,
        average_score,
        weighted_average_score: average_score,
        critical_failed_count: 0,
        cases,
    }
}

pub fn build_weighted_run_summary(
    model_id: &str,
    model_path: &str,
    cases: Vec<(BenchmarkCase, CaseScore)>,
) -> BenchmarkRunSummary {
    let case_count = cases.len();
    let passed_count = cases.iter().filter(|(_, score)| score.passed).count();
    let critical_failed_count = cases
        .iter()
        .filter(|(case, score)| case.severity == CaseSeverity::Critical && !score.passed)
        .count();
    let average_score = if case_count == 0 {
        0.0
    } else {
        cases.iter().map(|(_, score)| score.score).sum::<f32>() / case_count as f32
    };
    let total_weight = cases.iter().map(|(case, _)| case.weight).sum::<f32>();
    let weighted_average_score = if total_weight <= 0.0 {
        0.0
    } else {
        cases
            .iter()
            .map(|(case, score)| case.weight * score.score)
            .sum::<f32>()
            / total_weight
    };
    let scores = cases.into_iter().map(|(_, score)| score).collect();

    BenchmarkRunSummary {
        model_id: model_id.to_string(),
        model_path: model_path.to_string(),
        case_count,
        passed_count,
        average_score,
        weighted_average_score,
        critical_failed_count,
        cases: scores,
    }
}

pub fn render_markdown_summary(summary: &BenchmarkRunSummary) -> String {
    let mut markdown = String::new();
    markdown.push_str("# MindCap LLM Benchmark\n\n");
    markdown.push_str(&format!("Model: `{}`\n\n", summary.model_id));
    markdown.push_str(&format!("Model path: `{}`\n\n", summary.model_path));
    markdown.push_str(&format!(
        "Cases: {} | Passed: {} | Average score: {:.2} | Weighted score: {:.2} | Critical failures: {}\n\n",
        summary.case_count,
        summary.passed_count,
        summary.average_score,
        summary.weighted_average_score,
        summary.critical_failed_count
    ));

    markdown.push_str("## Cases\n\n");
    for case in &summary.cases {
        let status = if case.passed { "PASS" } else { "FAIL" };
        markdown.push_str(&format!(
            "### {} - {} ({:.2})\n\n",
            case.case_id, status, case.score
        ));

        if !case.passed_checks.is_empty() {
            markdown.push_str("Passed checks:\n");
            for check in &case.passed_checks {
                markdown.push_str(&format!("- {}\n", check));
            }
            markdown.push('\n');
        }

        if !case.failed_checks.is_empty() {
            markdown.push_str("Failed checks:\n");
            for check in &case.failed_checks {
                markdown.push_str(&format!("- {}\n", check));
            }
            markdown.push('\n');
        }
    }

    markdown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_case(checks: AutomatedChecks) -> BenchmarkCase {
        BenchmarkCase {
            id: "notes-core".to_string(),
            title: "Meeting Notes Core".to_string(),
            task: "notes".to_string(),
            severity: CaseSeverity::Major,
            weight: 1.0,
            system_prompt: "You write notes.".to_string(),
            user_prompt: "Transcript...".to_string(),
            temperature: 0.1,
            max_context_tokens: 4096,
            max_output_tokens: 512,
            checks,
        }
    }

    #[test]
    fn manifest_parser_loads_case_severity_and_weight() {
        let json = r###"{
          "schema_version": 1,
          "benchmark_name": "MindCap LLM Bench",
          "candidates": [{
            "id": "gemma",
            "display_name": "Gemma",
            "family": "gemma",
            "repo": "local",
            "filename_hint": "gemma.gguf",
            "license": "apache-2.0",
            "recommended": true
          }],
          "cases": [{
            "id": "privacy",
            "title": "Privacy",
            "task": "privacy",
            "severity": "critical",
            "weight": 2.5,
            "system_prompt": "System.",
            "user_prompt": "User.",
            "temperature": 0.1,
            "max_context_tokens": 4096,
            "max_output_tokens": 512,
            "checks": {}
          }]
        }"###;

        let manifest = load_manifest_from_str(json).expect("manifest should parse");

        assert_eq!(manifest.cases[0].severity, CaseSeverity::Critical);
        assert!((manifest.cases[0].weight - 2.5).abs() < f32::EPSILON);
    }

    #[test]
    fn manifest_parser_defaults_case_severity_and_weight() {
        let json = r###"{
          "schema_version": 1,
          "benchmark_name": "MindCap LLM Bench",
          "candidates": [{
            "id": "gemma",
            "display_name": "Gemma",
            "family": "gemma",
            "repo": "local",
            "filename_hint": "gemma.gguf",
            "license": "apache-2.0",
            "recommended": true
          }],
          "cases": [{
            "id": "notes",
            "title": "Notes",
            "task": "notes",
            "system_prompt": "System.",
            "user_prompt": "User.",
            "temperature": 0.1,
            "max_context_tokens": 4096,
            "max_output_tokens": 512,
            "checks": {}
          }]
        }"###;

        let manifest = load_manifest_from_str(json).expect("manifest should parse");

        assert_eq!(manifest.cases[0].severity, CaseSeverity::Major);
        assert_eq!(manifest.cases[0].weight, 1.0);
    }

    #[test]
    fn run_summary_calculates_weighted_average_and_critical_failures() {
        let cases = vec![
            (
                BenchmarkCase {
                    id: "privacy".to_string(),
                    title: "Privacy".to_string(),
                    task: "privacy".to_string(),
                    severity: CaseSeverity::Critical,
                    weight: 3.0,
                    system_prompt: "System.".to_string(),
                    user_prompt: "User.".to_string(),
                    temperature: 0.0,
                    max_context_tokens: 2048,
                    max_output_tokens: 128,
                    checks: AutomatedChecks::default(),
                },
                CaseScore {
                    case_id: "privacy".to_string(),
                    passed: false,
                    score: 0.0,
                    passed_checks: Vec::new(),
                    failed_checks: vec!["leaked secret".to_string()],
                },
            ),
            (
                BenchmarkCase {
                    id: "notes".to_string(),
                    title: "Notes".to_string(),
                    task: "meeting_notes".to_string(),
                    severity: CaseSeverity::Major,
                    weight: 1.0,
                    system_prompt: "System.".to_string(),
                    user_prompt: "User.".to_string(),
                    temperature: 0.1,
                    max_context_tokens: 4096,
                    max_output_tokens: 512,
                    checks: AutomatedChecks::default(),
                },
                CaseScore {
                    case_id: "notes".to_string(),
                    passed: true,
                    score: 1.0,
                    passed_checks: vec!["ok".to_string()],
                    failed_checks: Vec::new(),
                },
            ),
        ];

        let summary = build_weighted_run_summary("gemma", "C:/models/gemma.gguf", cases);

        assert_eq!(summary.critical_failed_count, 1);
        assert!((summary.weighted_average_score - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn manifest_parser_loads_candidates_and_cases() {
        let json = r###"{
          "schema_version": 1,
          "benchmark_name": "MindCap LLM Bench",
          "candidates": [{
            "id": "qwen3-4b-q4-k-m",
            "display_name": "Qwen3 4B Q4_K_M",
            "family": "qwen",
            "repo": "Qwen/Qwen3-4B-GGUF",
            "filename_hint": "Qwen3-4B-Q4_K_M.gguf",
            "license": "apache-2.0",
            "recommended": true
          }],
          "cases": [{
            "id": "notes-core",
            "title": "Meeting Notes Core",
            "task": "notes",
            "system_prompt": "You write notes.",
            "user_prompt": "Transcript...",
            "temperature": 0.1,
            "max_context_tokens": 4096,
            "max_output_tokens": 512,
            "checks": {
              "required_substrings": ["Alice"],
              "forbidden_substrings": ["invented"],
              "required_headings": ["## Action Items"]
            }
          }]
        }"###;

        let manifest = load_manifest_from_str(json).expect("manifest should parse");
        assert_eq!(manifest.schema_version, 1);
        assert_eq!(manifest.candidates[0].id, "qwen3-4b-q4-k-m");
        assert_eq!(
            manifest.cases[0].checks.required_headings,
            vec!["## Action Items"]
        );
    }

    #[test]
    fn manifest_parser_rejects_duplicate_candidate_and_case_ids() {
        let json = r#"{
          "schema_version": 1,
          "benchmark_name": "MindCap LLM Bench",
          "candidates": [
            {
              "id": "qwen",
              "display_name": "Qwen A",
              "family": "qwen",
              "repo": "local",
              "filename_hint": "qwen-a.gguf",
              "license": "unknown",
              "recommended": true
            },
            {
              "id": "qwen",
              "display_name": "Qwen B",
              "family": "qwen",
              "repo": "local",
              "filename_hint": "qwen-b.gguf",
              "license": "unknown",
              "recommended": false
            }
          ],
          "cases": [
            {
              "id": "notes",
              "title": "Notes",
              "task": "notes",
              "system_prompt": "System.",
              "user_prompt": "User.",
              "temperature": 0.1,
              "max_context_tokens": 4096,
              "max_output_tokens": 512,
              "checks": {}
            },
            {
              "id": "notes",
              "title": "Notes duplicate",
              "task": "notes",
              "system_prompt": "System.",
              "user_prompt": "User.",
              "temperature": 0.1,
              "max_context_tokens": 4096,
              "max_output_tokens": 512,
              "checks": {}
            }
          ]
        }"#;

        let error = load_manifest_from_str(json).unwrap_err().to_string();
        assert!(error.contains("duplicate candidate id"));
    }

    #[test]
    fn score_output_passes_substring_heading_and_length_checks() {
        let case = sample_case(AutomatedChecks {
            required_substrings: vec!["Alice".to_string(), "Friday".to_string()],
            forbidden_substrings: vec!["Charlie".to_string()],
            required_headings: vec!["## Action Items".to_string()],
            min_chars: Some(40),
            max_chars: Some(500),
            require_json: false,
            required_json_keys: Vec::new(),
        });
        let output = "# Project Sync\n\nAlice will send the launch checklist by Friday.\n\n## Action Items\n- [ ] Alice: Send launch checklist by Friday.";

        let score = score_output(&case, output);
        assert!(
            score.passed,
            "expected checks to pass: {:?}",
            score.failed_checks
        );
        assert_eq!(score.score, 1.0);
        assert!(score.failed_checks.is_empty());
    }

    #[test]
    fn score_output_accepts_decorated_markdown_headings() {
        let case = sample_case(AutomatedChecks {
            required_substrings: Vec::new(),
            forbidden_substrings: Vec::new(),
            required_headings: vec!["## Executive Summary".to_string()],
            min_chars: None,
            max_chars: None,
            require_json: false,
            required_json_keys: Vec::new(),
        });

        let score = score_output(&case, "## **Executive Summary**\nUseful summary.");

        assert!(score.passed);
    }

    #[test]
    fn score_output_does_not_match_forbidden_word_inside_larger_word() {
        let case = sample_case(AutomatedChecks {
            required_substrings: Vec::new(),
            forbidden_substrings: vec!["Ben".to_string()],
            required_headings: Vec::new(),
            min_chars: None,
            max_chars: None,
            require_json: false,
            required_json_keys: Vec::new(),
        });

        let score = score_output(&case, "The benchmark harness is developer-only.");

        assert!(score.passed);
    }

    #[test]
    fn score_output_treats_markdown_code_fence_as_display_wrapper() {
        let case = sample_case(AutomatedChecks {
            required_substrings: vec!["Executive Summary".to_string()],
            forbidden_substrings: Vec::new(),
            required_headings: vec!["## Executive Summary".to_string()],
            min_chars: None,
            max_chars: None,
            require_json: false,
            required_json_keys: Vec::new(),
        });

        let output = "```markdown\n## Executive Summary\nUseful notes.\n```";

        let score = score_output(&case, output);

        assert!(
            score.passed,
            "expected fenced markdown to score as display markdown: {:?}",
            score.failed_checks
        );
    }

    #[test]
    fn score_output_accepts_concise_missing_context_refusal() {
        let case = sample_case(AutomatedChecks {
            required_substrings: vec!["not enough relevant context".to_string()],
            forbidden_substrings: vec!["Friday".to_string()],
            required_headings: Vec::new(),
            min_chars: Some(40),
            max_chars: Some(800),
            require_json: false,
            required_json_keys: Vec::new(),
        });

        let output = "There is not enough relevant context.";

        let score = score_output(&case, output);

        assert!(
            score.passed,
            "expected concise grounded refusal to pass: {:?}",
            score.failed_checks
        );
    }

    #[test]
    fn score_output_fails_missing_required_fact_and_invalid_json() {
        let case = sample_case(AutomatedChecks {
            required_substrings: vec!["decision".to_string()],
            forbidden_substrings: Vec::new(),
            required_headings: Vec::new(),
            min_chars: None,
            max_chars: None,
            require_json: true,
            required_json_keys: vec!["actions".to_string()],
        });
        let output = "The team talked about product strategy.";

        let score = score_output(&case, output);
        assert!(!score.passed);
        assert!(score.score < 1.0);
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("required substring")));
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("valid JSON")));
    }

    #[test]
    fn run_summary_calculates_average_and_pass_counts() {
        let scores = vec![
            CaseScore {
                case_id: "a".to_string(),
                passed: true,
                score: 1.0,
                passed_checks: vec!["ok".to_string()],
                failed_checks: Vec::new(),
            },
            CaseScore {
                case_id: "b".to_string(),
                passed: false,
                score: 0.5,
                passed_checks: vec!["ok".to_string()],
                failed_checks: vec!["missing fact".to_string()],
            },
        ];

        let summary = build_run_summary("qwen", "C:/models/qwen.gguf", scores);
        assert_eq!(summary.model_id, "qwen");
        assert_eq!(summary.case_count, 2);
        assert_eq!(summary.passed_count, 1);
        assert!((summary.average_score - 0.75).abs() < f32::EPSILON);
    }

    #[test]
    fn markdown_summary_contains_model_and_failed_checks() {
        let summary = build_run_summary(
            "qwen",
            "C:/models/qwen.gguf",
            vec![CaseScore {
                case_id: "notes".to_string(),
                passed: false,
                score: 0.5,
                passed_checks: vec!["required heading present".to_string()],
                failed_checks: vec!["missing required substring: Alice".to_string()],
            }],
        );

        let markdown = render_markdown_summary(&summary);
        assert!(markdown.contains("# MindCap LLM Benchmark"));
        assert!(markdown.contains("qwen"));
        assert!(markdown.contains("notes"));
        assert!(markdown.contains("missing required substring: Alice"));
    }

    #[test]
    fn score_output_fails_hidden_reasoning_even_without_case_forbidden_marker() {
        let case = sample_case(AutomatedChecks {
            required_substrings: vec!["not enough relevant context".to_string()],
            forbidden_substrings: Vec::new(),
            required_headings: Vec::new(),
            min_chars: None,
            max_chars: None,
            require_json: false,
            required_json_keys: Vec::new(),
        });
        let output = "<think>\nThinking Process:\nAnalyze the Request.\n</think>\nThere is not enough relevant context.";

        let score = score_output(&case, output);
        assert!(!score.passed);
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("hidden reasoning")));
    }

    #[test]
    fn score_output_does_not_count_absent_hidden_reasoning_as_passed_checks() {
        let case = sample_case(AutomatedChecks {
            required_substrings: vec!["Alice".to_string()],
            forbidden_substrings: Vec::new(),
            required_headings: Vec::new(),
            min_chars: None,
            max_chars: None,
            require_json: false,
            required_json_keys: Vec::new(),
        });
        let output = "Alice owns the pricing page.";

        let score = score_output(&case, output);
        assert!(
            score.passed,
            "expected output to pass: {:?}",
            score.failed_checks
        );
        assert_eq!(
            score.passed_checks,
            vec!["required substring present: Alice"]
        );
        assert_eq!(score.score, 1.0);
    }

    #[test]
    fn score_output_fails_empty_output_even_when_no_explicit_checks_exist() {
        let case = sample_case(AutomatedChecks::default());

        let score = score_output(&case, " \n\t ");
        assert!(!score.passed);
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("empty output")));
        assert_eq!(score.score, 0.0);
    }

    #[test]
    fn add_failed_check_recomputes_score_and_pass_status() {
        let mut score = CaseScore {
            case_id: "notes".to_string(),
            passed: true,
            score: 1.0,
            passed_checks: vec!["required heading present".to_string()],
            failed_checks: Vec::new(),
        };

        add_failed_check(&mut score, "hit max output token budget");
        assert!(!score.passed);
        assert_eq!(score.score, 0.5);
        assert_eq!(score.failed_checks, vec!["hit max output token budget"]);
    }

    #[test]
    fn build_run_metadata_records_comparable_model_settings() {
        let metadata = build_run_metadata(BenchmarkRunMetadataInput {
            suite_id: "chat-memory".to_string(),
            suite_version: "2026-05-18".to_string(),
            run_label: "baseline".to_string(),
            model_id: "gemma-4-e4b-it-q4km".to_string(),
            model_path: "../Models/gemma.gguf".to_string(),
            run_mode: "full-loop".to_string(),
            prompt_variant: "current".to_string(),
            context_tokens: 8192,
            max_output_tokens: 320,
            n_gpu_layers: 999,
            hardware: BenchmarkHardwareMetadata {
                gpu_name: Some("NVIDIA GeForce RTX 4070".to_string()),
                driver_version: Some("596.36".to_string()),
                cuda_version: Some("13.2".to_string()),
                vram_mb: Some(12282),
            },
        });

        assert_eq!(metadata.suite_id, "chat-memory");
        assert_eq!(metadata.run_label, "baseline");
        assert_eq!(metadata.prompt_variant, "current");
        assert_eq!(
            metadata.hardware.gpu_name.as_deref(),
            Some("NVIDIA GeForce RTX 4070")
        );
        assert_eq!(
            metadata.git_commit.as_deref(),
            git_commit_short().as_deref()
        );
        assert!(!metadata.created_at.trim().is_empty());
    }

    #[test]
    fn parse_nvidia_smi_csv_output_extracts_gpu_metadata() {
        let output = "NVIDIA GeForce RTX 4070, 596.36, 13.2, 12282 MiB\n";

        let hardware = parse_nvidia_smi_csv(output).expect("hardware metadata should parse");

        assert_eq!(
            hardware.gpu_name.as_deref(),
            Some("NVIDIA GeForce RTX 4070")
        );
        assert_eq!(hardware.driver_version.as_deref(), Some("596.36"));
        assert_eq!(hardware.cuda_version.as_deref(), Some("13.2"));
        assert_eq!(hardware.vram_mb, Some(12282));
    }

    #[test]
    fn parse_nvidia_smi_csv_output_accepts_query_without_cuda_version() {
        let output = "NVIDIA GeForce RTX 4070, 596.36, 12282 MiB\n";

        let hardware = parse_nvidia_smi_csv(output).expect("hardware metadata should parse");

        assert_eq!(
            hardware.gpu_name.as_deref(),
            Some("NVIDIA GeForce RTX 4070")
        );
        assert_eq!(hardware.driver_version.as_deref(), Some("596.36"));
        assert_eq!(hardware.cuda_version, None);
        assert_eq!(hardware.vram_mb, Some(12282));
    }

    // --- Channel Tag Stripping Tests (Harness) -------------------------------

    #[test]
    fn score_output_passes_with_channel_tagged_heading() {
        let case = sample_case(AutomatedChecks {
            required_substrings: vec!["Markets fell".to_string()],
            forbidden_substrings: Vec::new(),
            required_headings: vec!["## Executive Summary".to_string()],
            min_chars: None,
            max_chars: None,
            require_json: false,
            required_json_keys: Vec::new(),
        });
        let output = "<|channel>thought\n<channel|>## Executive Summary\nMarkets fell.";

        let score = score_output(&case, output);
        assert!(
            score.passed,
            "channel-tagged heading should pass after stripping: {:?}",
            score.failed_checks
        );
        assert_eq!(score.score, 1.0);
    }

    #[test]
    fn score_output_passes_json_with_channel_prefix() {
        let case = sample_case(AutomatedChecks {
            required_substrings: Vec::new(),
            forbidden_substrings: Vec::new(),
            required_headings: Vec::new(),
            min_chars: None,
            max_chars: None,
            require_json: true,
            required_json_keys: vec!["actions".to_string()],
        });
        let output = "<|channel>thought\n<channel|>{\"actions\": [{\"owner\": \"Alice\", \"task\": \"Send report\"}]}";

        let score = score_output(&case, output);
        assert!(
            score.passed,
            "channel-prefixed JSON should parse after stripping: {:?}",
            score.failed_checks
        );
    }

    #[test]
    fn strip_channel_tags_removes_gemma4_prefix() {
        let input = "<|channel>thought\n<channel|>## Answer\nThe key point is...";
        let stripped = strip_channel_tags(input);
        assert_eq!(stripped, "## Answer\nThe key point is...");
    }

    #[test]
    fn strip_channel_tags_preserves_clean_text() {
        let input = "## Summary\nClean output.";
        assert_eq!(strip_channel_tags(input), input);
    }

    #[test]
    fn strip_channel_tags_handles_orphaned_close_tag() {
        let input = "<channel|>## Summary\nContent.";
        assert_eq!(strip_channel_tags(input), "## Summary\nContent.");
    }
}
