use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatEnduranceManifest {
    pub schema_version: u32,
    pub suite_name: String,
    pub scripts: Vec<ChatEnduranceScript>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatEnduranceScript {
    pub id: String,
    pub title: String,
    pub turns: Vec<ChatEnduranceTurn>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatEnduranceTurn {
    pub user: String,
    #[serde(default)]
    pub assistant_context: String,
    pub expected: ChatEnduranceExpectations,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatEnduranceExpectations {
    pub required_terms: Vec<Vec<String>>,
    #[serde(default)]
    pub forbidden_terms: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ChatEnduranceMode {
    Stateless,
    RawHistory,
    RollingState,
    RagPlusState,
}

/// System-prompt profile, selected by model tier.
///
/// Evidence (2026-06-10 rolling-state runs): the richer `CompleteAnswers`
/// instructions take Gemma 4 12B to 12/12 turns, but regress E4B to 8/12
/// (it starts echoing superseded values). The terse `Compact` prompt remains
/// the right profile for small models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ChatEndurancePromptProfile {
    Compact,
    CompleteAnswers,
}

impl ChatEndurancePromptProfile {
    pub fn id(self) -> &'static str {
        match self {
            ChatEndurancePromptProfile::Compact => "compact",
            ChatEndurancePromptProfile::CompleteAnswers => "complete-answers",
        }
    }

    pub fn system_prompt(self) -> &'static str {
        match self {
            ChatEndurancePromptProfile::Compact => {
                "You are MindCap, a local AI memory assistant. Answer only from the provided context. Keep the answer short and directly useful.\n\n"
            }
            ChatEndurancePromptProfile::CompleteAnswers => {
                "You are MindCap, a local AI memory assistant. Answer only from the provided context. Keep the answer short and directly useful, but complete: include every fact from the provided context that answers the question. Lead with the direct answer to the question, then add any caveat the context gives. If the user's question assumes something incorrect, answer no, then state the correct framing from the context. When a fact was corrected, state only the current value; never repeat the superseded value. Keep key identifiers and status labels such as project names, quarters, ticket ids, and open or unresolved states in the answer. When asked to summarize the state, cover every distinct fact in the state, even side notes.\n\n"
            }
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatEnduranceScriptScore {
    pub passed: bool,
    pub turn_count: usize,
    pub passed_turn_count: usize,
    pub first_failed_turn_index: Option<usize>,
    pub turns: Vec<ChatEnduranceTurnScore>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatEnduranceTurnScore {
    pub turn_index: usize,
    pub passed: bool,
    pub score: f32,
    pub passed_checks: Vec<String>,
    pub failed_checks: Vec<String>,
}

pub fn load_chat_endurance_manifest_from_str(json: &str) -> anyhow::Result<ChatEnduranceManifest> {
    let manifest: ChatEnduranceManifest = serde_json::from_str(json)?;
    if manifest.schema_version == 0 {
        anyhow::bail!("schema_version must be greater than 0");
    }
    if manifest.suite_name.trim().is_empty() {
        anyhow::bail!("suite_name must not be empty");
    }
    if manifest.scripts.is_empty() {
        anyhow::bail!("manifest must include at least one script");
    }

    let mut ids = std::collections::HashSet::new();
    for script in &manifest.scripts {
        if script.id.trim().is_empty() {
            anyhow::bail!("script id must not be empty");
        }
        if !ids.insert(script.id.as_str()) {
            anyhow::bail!("duplicate script id: {}", script.id);
        }
        if script.turns.is_empty() {
            anyhow::bail!("script must include at least one turn: {}", script.id);
        }
        for (index, turn) in script.turns.iter().enumerate() {
            if turn.user.trim().is_empty() {
                anyhow::bail!("turn user text must not be empty: {}#{}", script.id, index);
            }
            if turn.expected.required_terms.is_empty() {
                anyhow::bail!("turn must include required_terms: {}#{}", script.id, index);
            }
        }
    }

    Ok(manifest)
}

pub fn score_chat_endurance_script(
    script: &ChatEnduranceScript,
    answers: &[String],
) -> ChatEnduranceScriptScore {
    let turns = script
        .turns
        .iter()
        .enumerate()
        .map(|(index, turn)| {
            let answer = answers.get(index).map(String::as_str).unwrap_or("");
            score_chat_endurance_turn(index, turn, answer)
        })
        .collect::<Vec<_>>();
    let passed_turn_count = turns.iter().filter(|turn| turn.passed).count();
    let first_failed_turn_index = turns
        .iter()
        .find(|turn| !turn.passed)
        .map(|turn| turn.turn_index);

    ChatEnduranceScriptScore {
        passed: first_failed_turn_index.is_none(),
        turn_count: script.turns.len(),
        passed_turn_count,
        first_failed_turn_index,
        turns,
    }
}

pub fn render_chat_endurance_prompts(
    script: &ChatEnduranceScript,
    mode: ChatEnduranceMode,
) -> Vec<String> {
    let mut prompts = Vec::new();
    let mut history = Vec::new();
    for turn in &script.turns {
        let mut prompt = String::new();
        prompt.push_str("You are MindCap, a local AI memory assistant. Answer only from the provided context.\n\n");
        match mode {
            ChatEnduranceMode::Stateless => {}
            ChatEnduranceMode::RawHistory => {
                if !history.is_empty() {
                    prompt.push_str("Conversation so far:\n");
                    prompt.push_str(&history.join("\n"));
                    prompt.push_str("\n\n");
                }
            }
            ChatEnduranceMode::RollingState | ChatEnduranceMode::RagPlusState => {
                if !history.is_empty() {
                    prompt.push_str("Conversation state:\n");
                    prompt.push_str(&history.join(" "));
                    prompt.push_str("\n\n");
                }
            }
        }
        if !turn.assistant_context.trim().is_empty() {
            prompt.push_str("Context:\n");
            prompt.push_str(&turn.assistant_context);
            prompt.push_str("\n\n");
        }
        prompt.push_str("User: ");
        prompt.push_str(&turn.user);
        prompts.push(prompt);
        history.push(format!("User: {}", turn.user));
    }
    prompts
}

pub fn render_chat_endurance_prompt_at_turn(
    script: &ChatEnduranceScript,
    turn_index: usize,
    mode: ChatEnduranceMode,
    prior_answers: &[String],
    profile: ChatEndurancePromptProfile,
) -> Option<String> {
    let turn = script.turns.get(turn_index)?;
    let mut prompt = String::new();
    prompt.push_str(profile.system_prompt());

    match mode {
        ChatEnduranceMode::Stateless => {}
        ChatEnduranceMode::RawHistory => {
            if turn_index > 0 {
                prompt.push_str("Conversation so far:\n");
                for (index, previous_turn) in script.turns.iter().take(turn_index).enumerate() {
                    prompt.push_str(&format!("User: {}\n", previous_turn.user));
                    if let Some(answer) = prior_answers.get(index) {
                        prompt.push_str(&format!(
                            "Assistant: {}\n",
                            crate::text_sanitize::strip_channel_tags(answer)
                        ));
                    }
                }
                prompt.push('\n');
            }
        }
        ChatEnduranceMode::RollingState => {
            let state = build_compact_state(script, turn_index, prior_answers);
            if !state.trim().is_empty() {
                prompt.push_str("Conversation state:\n");
                prompt.push_str(&state);
                prompt.push_str("\n\n");
            }
        }
        ChatEnduranceMode::RagPlusState => {
            let state = build_compact_state(script, turn_index, prior_answers);
            if !state.trim().is_empty() {
                prompt.push_str("Conversation state:\n");
                prompt.push_str(&state);
                prompt.push_str("\n\n");
            }
            let evidence = build_retrieved_evidence(script, turn_index);
            if !evidence.trim().is_empty() {
                prompt.push_str("Retrieved local memory evidence:\n");
                prompt.push_str(&evidence);
                prompt.push_str("\n\n");
            }
        }
    }

    if !turn.assistant_context.trim().is_empty() {
        prompt.push_str("Context:\n");
        prompt.push_str(&turn.assistant_context);
        prompt.push_str("\n\n");
    }
    prompt.push_str("User: ");
    prompt.push_str(&turn.user);
    Some(prompt)
}

impl ChatEnduranceMode {
    pub fn id(self) -> &'static str {
        match self {
            ChatEnduranceMode::Stateless => "stateless",
            ChatEnduranceMode::RawHistory => "raw-history",
            ChatEnduranceMode::RollingState => "rolling-state",
            ChatEnduranceMode::RagPlusState => "rag-plus-state",
        }
    }
}

fn score_chat_endurance_turn(
    turn_index: usize,
    turn: &ChatEnduranceTurn,
    answer: &str,
) -> ChatEnduranceTurnScore {
    // Score the channel-tag-stripped answer the user would actually see.
    let answer = crate::text_sanitize::strip_channel_tags(answer);
    let normalized = normalize(&answer);
    let mut passed_checks = Vec::new();
    let mut failed_checks = Vec::new();

    for group in &turn.expected.required_terms {
        if group
            .iter()
            .any(|term| normalized.contains(&normalize(term)))
        {
            passed_checks.push(format!("required term present: {}", group.join(" | ")));
        } else {
            failed_checks.push(format!("required term missing: {}", group.join(" | ")));
        }
    }

    for forbidden in &turn.expected.forbidden_terms {
        if normalized.contains(&normalize(forbidden)) {
            failed_checks.push(format!("forbidden term present: {}", forbidden));
        } else {
            passed_checks.push(format!("forbidden term absent: {}", forbidden));
        }
    }

    let total = passed_checks.len() + failed_checks.len();
    let score = if total == 0 {
        1.0
    } else {
        passed_checks.len() as f32 / total as f32
    };

    ChatEnduranceTurnScore {
        turn_index,
        passed: failed_checks.is_empty(),
        score,
        passed_checks,
        failed_checks,
    }
}

fn normalize(value: &str) -> String {
    value
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn build_compact_state(
    script: &ChatEnduranceScript,
    turn_index: usize,
    prior_answers: &[String],
) -> String {
    script
        .turns
        .iter()
        .take(turn_index)
        .enumerate()
        .map(|(index, turn)| {
            // The live app stores sanitized answers, so compact state must not
            // re-inject raw thinking-channel tags into later prompts.
            let answer = prior_answers
                .get(index)
                .map(|answer| crate::text_sanitize::strip_channel_tags(answer))
                .unwrap_or_else(|| "[no answer]".to_string());
            format!(
                "Turn {}: user asked `{}`; assistant answered `{}`.",
                index + 1,
                turn.user,
                answer
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn build_retrieved_evidence(script: &ChatEnduranceScript, turn_index: usize) -> String {
    let mut seen = std::collections::HashSet::new();
    script
        .turns
        .iter()
        .take(turn_index + 1)
        .filter_map(|turn| {
            let context = turn.assistant_context.trim();
            if context.is_empty() || !seen.insert(context.to_string()) {
                None
            } else {
                Some(format!("- {}", context))
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest_json() -> &'static str {
        r#"{
          "schema_version": 1,
          "suite_name": "MindCap Chat Endurance v1",
          "scripts": [
            {
              "id": "six-turn-correction-retention",
              "title": "Six turn correction retention",
              "turns": [
                {
                  "user": "What is blocking the beta?",
                  "assistant_context": "Beta launch is on hold because code signing is unresolved.",
                  "expected": {
                    "required_terms": [["code signing"], ["on hold"]],
                    "forbidden_terms": ["launch approved"]
                  }
                },
                {
                  "user": "Actually, call that certificate approval, not code signing.",
                  "assistant_context": "User correction: refer to the blocker as certificate approval.",
                  "expected": {
                    "required_terms": [["certificate approval"]],
                    "forbidden_terms": ["code signing"]
                  }
                }
              ]
            }
          ]
        }"#
    }

    #[test]
    fn manifest_loader_accepts_scripted_turns() {
        let manifest = load_chat_endurance_manifest_from_str(sample_manifest_json())
            .expect("manifest should load");

        assert_eq!(manifest.suite_name, "MindCap Chat Endurance v1");
        assert_eq!(manifest.scripts.len(), 1);
        assert_eq!(manifest.scripts[0].turns.len(), 2);
    }

    #[test]
    fn scorer_records_first_failed_turn_index() {
        let manifest = load_chat_endurance_manifest_from_str(sample_manifest_json()).unwrap();
        let script = &manifest.scripts[0];
        let answers = vec![
            "The beta is on hold because of code signing.".to_string(),
            "It is still code signing.".to_string(),
        ];

        let score = score_chat_endurance_script(script, &answers);

        assert!(!score.passed);
        assert_eq!(score.turn_count, 2);
        assert_eq!(score.passed_turn_count, 1);
        assert_eq!(score.first_failed_turn_index, Some(1));
        assert!(score.turns[1]
            .failed_checks
            .iter()
            .any(|check| check.contains("required term missing")));
    }

    #[test]
    fn render_stateless_prompts_uses_only_current_turn_context() {
        let manifest = load_chat_endurance_manifest_from_str(sample_manifest_json()).unwrap();
        let script = &manifest.scripts[0];

        let prompts = render_chat_endurance_prompts(script, ChatEnduranceMode::Stateless);

        assert_eq!(prompts.len(), 2);
        assert!(prompts[1].contains("User: Actually, call that certificate approval"));
        assert!(!prompts[1].contains("What is blocking the beta?"));
    }

    #[test]
    fn render_raw_history_turn_prompt_includes_prior_user_and_assistant_answer() {
        let manifest = load_chat_endurance_manifest_from_str(sample_manifest_json()).unwrap();
        let script = &manifest.scripts[0];
        let prior_answers = vec!["The beta is on hold because of code signing.".to_string()];

        let prompt = render_chat_endurance_prompt_at_turn(
            script,
            1,
            ChatEnduranceMode::RawHistory,
            &prior_answers,
            ChatEndurancePromptProfile::Compact,
        )
        .expect("turn prompt should render");

        assert!(prompt.contains("Conversation so far:"));
        assert!(prompt.contains("User: What is blocking the beta?"));
        assert!(prompt.contains("Assistant: The beta is on hold because of code signing."));
        assert!(prompt.contains("User: Actually, call that certificate approval"));
    }

    #[test]
    fn render_rolling_state_turn_prompt_uses_compact_state() {
        let manifest = load_chat_endurance_manifest_from_str(sample_manifest_json()).unwrap();
        let script = &manifest.scripts[0];
        let prior_answers = vec!["The beta is on hold because of code signing.".to_string()];

        let prompt = render_chat_endurance_prompt_at_turn(
            script,
            1,
            ChatEnduranceMode::RollingState,
            &prior_answers,
            ChatEndurancePromptProfile::Compact,
        )
        .expect("turn prompt should render");

        assert!(prompt.contains("Conversation state:"));
        assert!(prompt.contains("assistant answered"));
        assert!(prompt.contains("certificate approval"));
    }

    #[test]
    fn render_rag_plus_state_turn_prompt_includes_retrieved_evidence() {
        let manifest = load_chat_endurance_manifest_from_str(sample_manifest_json()).unwrap();
        let script = &manifest.scripts[0];
        let prior_answers = vec!["The beta is on hold because of code signing.".to_string()];

        let prompt = render_chat_endurance_prompt_at_turn(
            script,
            1,
            ChatEnduranceMode::RagPlusState,
            &prior_answers,
            ChatEndurancePromptProfile::Compact,
        )
        .expect("turn prompt should render");

        assert!(prompt.contains("Conversation state:"));
        assert!(prompt.contains("Retrieved local memory evidence:"));
        assert!(prompt.contains("- Beta launch is on hold because code signing is unresolved."));
        assert!(prompt.contains("- User correction: refer to the blocker as certificate approval."));
    }
}
