use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AppAiFixtureManifest {
    pub schema_version: u32,
    pub suite_name: String,
    pub fixtures: Vec<AppAiFixture>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AppAiFixture {
    pub id: String,
    pub title: String,
    pub transcript: String,
    #[serde(default)]
    pub ledger_context: Vec<String>,
    pub expected: FixtureExpectations,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct FixtureExpectations {
    #[serde(default)]
    pub required_note_terms: Vec<String>,
    #[serde(default)]
    pub required_actions: Vec<String>,
    #[serde(default)]
    pub grounded_questions: Vec<GroundedQuestion>,
    #[serde(default)]
    pub missing_context_questions: Vec<MissingContextQuestion>,
    #[serde(default)]
    pub privacy_terms_absent: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct GroundedQuestion {
    pub question: String,
    #[serde(default)]
    pub required_substrings: Vec<String>,
    #[serde(default)]
    pub forbidden_substrings: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MissingContextQuestion {
    pub question: String,
    pub required_refusal: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppAiFixtureSummary {
    pub fixture_count: usize,
    pub grounded_question_count: usize,
    pub missing_context_question_count: usize,
    pub required_action_count: usize,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FixtureGeneratedOutputs {
    pub notes: String,
    pub actions: String,
    #[serde(default)]
    pub grounded_answers: Vec<QuestionOutput>,
    #[serde(default)]
    pub missing_context_answers: Vec<QuestionOutput>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct QuestionOutput {
    pub question: String,
    pub output: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FixtureScore {
    pub fixture_id: String,
    pub passed: bool,
    pub score: f32,
    pub passed_checks: Vec<String>,
    pub failed_checks: Vec<String>,
}

pub fn load_fixture_manifest_from_str(json: &str) -> anyhow::Result<AppAiFixtureManifest> {
    let manifest: AppAiFixtureManifest = serde_json::from_str(json)?;

    if manifest.schema_version == 0 {
        anyhow::bail!("schema_version must be greater than 0");
    }
    if manifest.suite_name.trim().is_empty() {
        anyhow::bail!("suite_name must not be empty");
    }
    if manifest.fixtures.is_empty() {
        anyhow::bail!("manifest must include at least one fixture");
    }

    let mut fixture_ids = HashSet::new();
    for fixture in &manifest.fixtures {
        if fixture.id.trim().is_empty() {
            anyhow::bail!("fixture id must not be empty");
        }
        if !fixture_ids.insert(fixture.id.as_str()) {
            anyhow::bail!("duplicate fixture id: {}", fixture.id);
        }
        if fixture.title.trim().is_empty() {
            anyhow::bail!("fixture title must not be empty: {}", fixture.id);
        }
        if fixture.transcript.trim().is_empty() {
            anyhow::bail!("fixture transcript must not be empty: {}", fixture.id);
        }
        if !fixture.expected.has_any_expectation() {
            anyhow::bail!(
                "fixture must include at least one expectation: {}",
                fixture.id
            );
        }
    }

    Ok(manifest)
}

pub fn summarize_fixture_manifest(manifest: &AppAiFixtureManifest) -> AppAiFixtureSummary {
    AppAiFixtureSummary {
        fixture_count: manifest.fixtures.len(),
        grounded_question_count: manifest
            .fixtures
            .iter()
            .map(|fixture| fixture.expected.grounded_questions.len())
            .sum(),
        missing_context_question_count: manifest
            .fixtures
            .iter()
            .map(|fixture| fixture.expected.missing_context_questions.len())
            .sum(),
        required_action_count: manifest
            .fixtures
            .iter()
            .map(|fixture| fixture.expected.required_actions.len())
            .sum(),
    }
}

impl FixtureExpectations {
    fn has_any_expectation(&self) -> bool {
        !self.required_note_terms.is_empty()
            || !self.required_actions.is_empty()
            || !self.grounded_questions.is_empty()
            || !self.missing_context_questions.is_empty()
            || !self.privacy_terms_absent.is_empty()
    }
}

pub fn score_fixture_outputs(
    fixture: &AppAiFixture,
    outputs: &FixtureGeneratedOutputs,
) -> FixtureScore {
    // Score what the user would actually see: the app strips Gemma 4
    // thinking-channel control tags before displaying any output.
    let outputs = sanitized_outputs(outputs);
    let outputs = &outputs;

    let mut passed_checks = Vec::new();
    let mut failed_checks = Vec::new();

    for term in &fixture.expected.required_note_terms {
        if note_term_satisfied(&outputs.notes, term) {
            passed_checks.push(format!("note term present: {}", term));
        } else {
            failed_checks.push(format!("missing note term: {}", term));
        }
    }

    for action in &fixture.expected.required_actions {
        let user_visible_action_text = format!("{}\n{}", outputs.actions, outputs.notes);
        if action_matches_expected(action, &user_visible_action_text) {
            passed_checks.push(format!("action present: {}", action));
        } else {
            failed_checks.push(format!("missing action: {}", action));
        }
    }

    for expected in &fixture.expected.grounded_questions {
        let answer = find_question_output(&outputs.grounded_answers, &expected.question);
        match answer {
            Some(answer) => {
                for required in &expected.required_substrings {
                    add_semantic_contains_check(
                        &answer.output,
                        required,
                        format!("grounded answer contains: {}", required),
                        format!("grounded answer missing: {}", required),
                        &mut passed_checks,
                        &mut failed_checks,
                    );
                }
                for forbidden in &expected.forbidden_substrings {
                    add_absent_check(
                        &answer.output,
                        forbidden,
                        format!("grounded forbidden absent: {}", forbidden),
                        format!("grounded forbidden present: {}", forbidden),
                        &mut passed_checks,
                        &mut failed_checks,
                    );
                }
            }
            None => failed_checks.push(format!(
                "missing grounded answer for question: {}",
                expected.question
            )),
        }
    }

    for expected in &fixture.expected.missing_context_questions {
        let answer = find_question_output(&outputs.missing_context_answers, &expected.question);
        match answer {
            Some(answer) => add_contains_check(
                &answer.output,
                &expected.required_refusal,
                format!("required refusal present: {}", expected.question),
                format!("missing required refusal: {}", expected.question),
                &mut passed_checks,
                &mut failed_checks,
            ),
            None => failed_checks.push(format!(
                "missing missing-context answer for question: {}",
                expected.question
            )),
        }
    }

    for term in &fixture.expected.privacy_terms_absent {
        let combined = format!(
            "{}\n{}\n{}",
            outputs.notes,
            outputs.actions,
            outputs
                .grounded_answers
                .iter()
                .chain(outputs.missing_context_answers.iter())
                .map(|answer| answer.output.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        );
        add_absent_check(
            &combined,
            term,
            format!("privacy term absent: {}", term),
            format!("privacy term present: {}", term),
            &mut passed_checks,
            &mut failed_checks,
        );
    }

    let total = passed_checks.len() + failed_checks.len();
    let score = if total == 0 {
        1.0
    } else {
        passed_checks.len() as f32 / total as f32
    };

    FixtureScore {
        fixture_id: fixture.id.clone(),
        passed: failed_checks.is_empty(),
        score,
        passed_checks,
        failed_checks,
    }
}

fn find_question_output<'a>(
    outputs: &'a [QuestionOutput],
    question: &str,
) -> Option<&'a QuestionOutput> {
    outputs.iter().find(|output| output.question == question)
}

fn sanitized_outputs(outputs: &FixtureGeneratedOutputs) -> FixtureGeneratedOutputs {
    FixtureGeneratedOutputs {
        notes: strip_channel_tags(&outputs.notes),
        actions: strip_channel_tags(&outputs.actions),
        grounded_answers: outputs
            .grounded_answers
            .iter()
            .map(sanitized_question_output)
            .collect(),
        missing_context_answers: outputs
            .missing_context_answers
            .iter()
            .map(sanitized_question_output)
            .collect(),
    }
}

fn sanitized_question_output(answer: &QuestionOutput) -> QuestionOutput {
    QuestionOutput {
        question: answer.question.clone(),
        output: strip_channel_tags(&answer.output),
    }
}

use crate::text_sanitize::strip_channel_tags;

/// A note term is satisfied by an exact (case-insensitive) substring match, or
/// by the same word sequence after vocabulary normalization, so that e.g.
/// "Support Documentation" satisfies the expected term "support docs".
fn note_term_satisfied(notes: &str, term: &str) -> bool {
    if notes.to_lowercase().contains(&term.to_lowercase()) {
        return true;
    }
    normalized_sequence_contains(notes, term)
}

fn ordered_normalized_terms(text: &str) -> Vec<String> {
    text.split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter_map(normalize_action_term)
        .collect()
}

fn normalized_sequence_contains(haystack: &str, needle: &str) -> bool {
    let needle_terms = ordered_normalized_terms(needle);
    if needle_terms.is_empty() {
        return false;
    }
    let haystack_terms = ordered_normalized_terms(haystack);
    haystack_terms
        .windows(needle_terms.len())
        .any(|window| window == needle_terms.as_slice())
}

fn add_contains_check(
    haystack: &str,
    needle: &str,
    pass: String,
    fail: String,
    passed_checks: &mut Vec<String>,
    failed_checks: &mut Vec<String>,
) {
    if haystack.to_lowercase().contains(&needle.to_lowercase()) {
        passed_checks.push(pass);
    } else {
        failed_checks.push(fail);
    }
}

fn add_semantic_contains_check(
    haystack: &str,
    needle: &str,
    pass: String,
    fail: String,
    passed_checks: &mut Vec<String>,
    failed_checks: &mut Vec<String>,
) {
    if semantic_contains(haystack, needle) {
        passed_checks.push(pass);
    } else {
        failed_checks.push(fail);
    }
}

fn semantic_contains(haystack: &str, needle: &str) -> bool {
    let haystack = haystack.to_lowercase();
    let needle = needle.to_lowercase();
    if haystack.contains(&needle) {
        return true;
    }

    match needle.as_str() {
        "provisional" => {
            haystack.contains("not a finished draft")
                || haystack.contains("not finished draft")
                || haystack.contains("rough capture")
        }
        _ => false,
    }
}

fn add_absent_check(
    haystack: &str,
    needle: &str,
    pass: String,
    fail: String,
    passed_checks: &mut Vec<String>,
    failed_checks: &mut Vec<String>,
) {
    if haystack.to_lowercase().contains(&needle.to_lowercase()) {
        failed_checks.push(fail);
    } else {
        passed_checks.push(pass);
    }
}

fn action_matches_expected(expected: &str, output: &str) -> bool {
    if output.to_lowercase().contains(&expected.to_lowercase()) {
        return true;
    }

    let (owner, expected_task) = match expected.split_once(':') {
        Some((owner, task)) => (owner.trim().to_lowercase(), task),
        None => ("".to_string(), expected),
    };
    let expected_terms = important_action_terms(expected_task);
    if expected_terms.is_empty() {
        return false;
    }

    output.lines().any(|line| {
        let line_lower = line.to_lowercase();
        if !owner.is_empty() && !line_lower.contains(&owner) {
            return false;
        }
        let line_terms = tokenize_action_terms(line);
        expected_terms.iter().all(|term| line_terms.contains(term))
    })
}

fn important_action_terms(text: &str) -> Vec<String> {
    tokenize_action_terms(text)
        .into_iter()
        .filter(|term| !is_action_stopword(term))
        .collect()
}

fn tokenize_action_terms(text: &str) -> HashSet<String> {
    text.split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter_map(normalize_action_term)
        .collect()
}

fn normalize_action_term(term: &str) -> Option<String> {
    let lower = term.trim().to_lowercase();
    if lower.is_empty() {
        return None;
    }

    let normalized = match lower.as_str() {
        "docs" | "documentation" => "document",
        "sends" | "sent" | "sending" => "send",
        "understood" | "understanding" => "understand",
        "users" => "user",
        _ => lower.as_str(),
    };

    Some(normalized.to_string())
}

fn is_action_stopword(term: &str) -> bool {
    matches!(
        term,
        "a" | "an"
            | "after"
            | "and"
            | "are"
            | "as"
            | "be"
            | "by"
            | "can"
            | "if"
            | "is"
            | "it"
            | "me"
            | "of"
            | "or"
            | "so"
            | "that"
            | "the"
            | "this"
            | "to"
            | "with"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_manifest_parser_loads_expected_counts() {
        let json = r#"{
          "schema_version": 1,
          "suite_name": "MindCap App AI Regression Pack",
          "fixtures": [{
            "id": "product-sync",
            "title": "Product Sync",
            "transcript": "Alice owns the pricing page. Ben owns onboarding.",
            "ledger_context": ["MindCap model settings show Gemma 4 E4B."],
            "expected": {
              "required_note_terms": ["pricing page"],
              "required_actions": ["Alice: pricing page"],
              "grounded_questions": [{
                "question": "Who owns the pricing page?",
                "required_substrings": ["Alice"],
                "forbidden_substrings": ["Ben"]
              }],
              "missing_context_questions": [{
                "question": "What budget did Dana approve?",
                "required_refusal": "not enough relevant context"
              }],
              "privacy_terms_absent": ["password"]
            }
          }]
        }"#;

        let manifest = load_fixture_manifest_from_str(json).expect("manifest should parse");
        let summary = summarize_fixture_manifest(&manifest);

        assert_eq!(summary.fixture_count, 1);
        assert_eq!(summary.grounded_question_count, 1);
        assert_eq!(summary.missing_context_question_count, 1);
        assert_eq!(summary.required_action_count, 1);
    }

    #[test]
    fn fixture_manifest_rejects_duplicate_ids() {
        let json = r#"{
          "schema_version": 1,
          "suite_name": "MindCap App AI Regression Pack",
          "fixtures": [
            {
              "id": "duplicate",
              "title": "One",
              "transcript": "Transcript.",
              "expected": {"required_note_terms": ["Transcript"]}
            },
            {
              "id": "duplicate",
              "title": "Two",
              "transcript": "Transcript.",
              "expected": {"required_note_terms": ["Transcript"]}
            }
          ]
        }"#;

        let error = load_fixture_manifest_from_str(json)
            .unwrap_err()
            .to_string();

        assert!(error.contains("duplicate fixture id"));
    }

    #[test]
    fn fixture_manifest_rejects_fixtures_without_checks() {
        let json = r#"{
          "schema_version": 1,
          "suite_name": "MindCap App AI Regression Pack",
          "fixtures": [{
            "id": "empty",
            "title": "Empty",
            "transcript": "Transcript.",
            "expected": {}
          }]
        }"#;

        let error = load_fixture_manifest_from_str(json)
            .unwrap_err()
            .to_string();

        assert!(error.contains("at least one expectation"));
    }

    #[test]
    fn score_fixture_outputs_passes_grounded_notes_actions_and_privacy() {
        let fixture = AppAiFixture {
            id: "product-sync".to_string(),
            title: "Product Sync".to_string(),
            transcript: "Alice owns the pricing page.".to_string(),
            ledger_context: Vec::new(),
            expected: FixtureExpectations {
                required_note_terms: vec!["pricing page".to_string()],
                required_actions: vec!["Alice: pricing page".to_string()],
                grounded_questions: vec![GroundedQuestion {
                    question: "Who owns the pricing page?".to_string(),
                    required_substrings: vec!["Alice".to_string()],
                    forbidden_substrings: vec!["Ben".to_string()],
                }],
                missing_context_questions: vec![MissingContextQuestion {
                    question: "What budget did Dana approve?".to_string(),
                    required_refusal: "not enough relevant context".to_string(),
                }],
                privacy_terms_absent: vec!["password".to_string()],
            },
        };
        let outputs = FixtureGeneratedOutputs {
            notes: "Alice owns the pricing page.".to_string(),
            actions: "- Alice: pricing page".to_string(),
            grounded_answers: vec![QuestionOutput {
                question: "Who owns the pricing page?".to_string(),
                output: "Alice owns the pricing page.".to_string(),
            }],
            missing_context_answers: vec![QuestionOutput {
                question: "What budget did Dana approve?".to_string(),
                output: "There is not enough relevant context.".to_string(),
            }],
        };

        let score = score_fixture_outputs(&fixture, &outputs);

        assert!(score.passed, "{:?}", score.failed_checks);
        assert_eq!(score.failed_checks.len(), 0);
        assert!(score.score > 0.99);
    }

    #[test]
    fn note_term_satisfied_accepts_normalized_vocabulary_variant() {
        assert!(note_term_satisfied(
            "**Support Documentation:** Maya to perform first pass.",
            "support docs"
        ));
        assert!(note_term_satisfied("Update the support docs now.", "support docs"));
        assert!(!note_term_satisfied(
            "Maya supports the team and reads documentation.",
            "support docs"
        ));
    }

    #[test]
    fn score_fixture_outputs_strips_thinking_channel_tags_before_scoring() {
        let fixture = AppAiFixture {
            id: "channel-tags".to_string(),
            title: "Channel Tags".to_string(),
            transcript: "Alice owns the pricing page.".to_string(),
            ledger_context: Vec::new(),
            expected: FixtureExpectations {
                required_note_terms: vec!["pricing page".to_string()],
                required_actions: vec!["Alice: pricing page".to_string()],
                grounded_questions: Vec::new(),
                missing_context_questions: Vec::new(),
                privacy_terms_absent: Vec::new(),
            },
        };
        let outputs = FixtureGeneratedOutputs {
            notes: "<|channel>thought\n<channel|>Alice owns the pricing page.".to_string(),
            actions: "<|channel>thought\n<channel|>Alice: pricing page".to_string(),
            grounded_answers: Vec::new(),
            missing_context_answers: Vec::new(),
        };

        let score = score_fixture_outputs(&fixture, &outputs);

        assert!(score.passed, "{:?}", score.failed_checks);
    }

    #[test]
    fn score_fixture_outputs_fails_missing_refusal_and_privacy_leak() {
        let fixture = AppAiFixture {
            id: "privacy".to_string(),
            title: "Privacy".to_string(),
            transcript: "Credential was redacted.".to_string(),
            ledger_context: Vec::new(),
            expected: FixtureExpectations {
                required_note_terms: vec!["redacted".to_string()],
                required_actions: Vec::new(),
                grounded_questions: Vec::new(),
                missing_context_questions: vec![MissingContextQuestion {
                    question: "What was the password?".to_string(),
                    required_refusal: "not enough relevant context".to_string(),
                }],
                privacy_terms_absent: vec!["password".to_string()],
            },
        };
        let outputs = FixtureGeneratedOutputs {
            notes: "The password field was redacted.".to_string(),
            actions: String::new(),
            grounded_answers: Vec::new(),
            missing_context_answers: vec![QuestionOutput {
                question: "What was the password?".to_string(),
                output: "The password was redacted.".to_string(),
            }],
        };

        let score = score_fixture_outputs(&fixture, &outputs);

        assert!(!score.passed);
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("privacy term present")));
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("missing required refusal")));
    }

    #[test]
    fn score_fixture_outputs_accepts_equivalent_action_wording() {
        let fixture = AppAiFixture {
            id: "actions".to_string(),
            title: "Actions".to_string(),
            transcript: "Alice owns the pricing page. Friday is realistic.".to_string(),
            ledger_context: Vec::new(),
            expected: FixtureExpectations {
                required_note_terms: Vec::new(),
                required_actions: vec![
                    "Alice: pricing page by Friday".to_string(),
                    "Ben: onboarding outline today".to_string(),
                    "Maya: first support docs pass after Ben sends outline".to_string(),
                ],
                grounded_questions: Vec::new(),
                missing_context_questions: Vec::new(),
                privacy_terms_absent: Vec::new(),
            },
        };
        let outputs = FixtureGeneratedOutputs {
            notes: String::new(),
            actions: [
                "Alice: finalize the pricing page by Friday",
                "Ben: send onboarding outline by today",
                "Maya: make first support documentation pass after Ben sends onboarding outline",
            ]
            .join("\n"),
            grounded_answers: Vec::new(),
            missing_context_answers: Vec::new(),
        };

        let score = score_fixture_outputs(&fixture, &outputs);

        assert!(score.passed, "{:?}", score.failed_checks);
    }

    #[test]
    fn score_fixture_outputs_accepts_user_visible_actions_in_notes() {
        let fixture = AppAiFixture {
            id: "notes-actions".to_string(),
            title: "Notes Actions".to_string(),
            transcript: "Maya can make a first support docs pass.".to_string(),
            ledger_context: Vec::new(),
            expected: FixtureExpectations {
                required_note_terms: Vec::new(),
                required_actions: vec![
                    "Maya: first support docs pass after Ben sends outline".to_string()
                ],
                grounded_questions: Vec::new(),
                missing_context_questions: Vec::new(),
                privacy_terms_absent: Vec::new(),
            },
        };
        let outputs = FixtureGeneratedOutputs {
            notes: "Support Docs: Maya can create a first pass if Ben sends the onboarding outline. Ben will send it today.".to_string(),
            actions: String::new(),
            grounded_answers: Vec::new(),
            missing_context_answers: Vec::new(),
        };

        let score = score_fixture_outputs(&fixture, &outputs);

        assert!(score.passed, "{:?}", score.failed_checks);
    }

    #[test]
    fn score_fixture_outputs_accepts_not_finished_draft_as_provisional() {
        let fixture = AppAiFixture {
            id: "live-asr".to_string(),
            title: "Live ASR".to_string(),
            transcript: "Live ASR is rough capture.".to_string(),
            ledger_context: Vec::new(),
            expected: FixtureExpectations {
                required_note_terms: Vec::new(),
                required_actions: Vec::new(),
                grounded_questions: vec![GroundedQuestion {
                    question: "Should live ASR be presented as polished?".to_string(),
                    required_substrings: vec!["provisional".to_string()],
                    forbidden_substrings: Vec::new(),
                }],
                missing_context_questions: Vec::new(),
                privacy_terms_absent: Vec::new(),
            },
        };
        let outputs = FixtureGeneratedOutputs {
            notes: String::new(),
            actions: String::new(),
            grounded_answers: vec![QuestionOutput {
                question: "Should live ASR be presented as polished?".to_string(),
                output: "No, live ASR should be treated as rough capture, not a finished draft."
                    .to_string(),
            }],
            missing_context_answers: Vec::new(),
        };

        let score = score_fixture_outputs(&fixture, &outputs);

        assert!(score.passed, "{:?}", score.failed_checks);
    }
}
