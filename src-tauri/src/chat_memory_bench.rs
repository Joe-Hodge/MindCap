use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatMemoryBenchManifest {
    pub schema_version: u32,
    pub suite_name: String,
    pub cases: Vec<ChatMemoryBenchCase>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatMemoryBenchCase {
    pub id: String,
    pub title: String,
    pub question: String,
    #[serde(default)]
    pub semantic_terms: Vec<String>,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub sessions: Vec<ChatMemorySession>,
    #[serde(default)]
    pub ledger: Vec<ChatMemoryLedgerEntry>,
    #[serde(default)]
    pub oracle_context: Option<ChatMemoryOracleContext>,
    pub expected: ChatMemoryExpectations,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatMemorySession {
    pub id: String,
    pub title: String,
    pub date: String,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub transcript: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatMemoryLedgerEntry {
    pub timestamp: String,
    pub window_title: String,
    pub app_exe: String,
    pub text_content: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatMemoryExpectations {
    pub required_terms: Vec<Vec<String>>,
    #[serde(default)]
    pub forbidden_terms: Vec<String>,
    #[serde(default)]
    pub required_source_titles: Vec<String>,
    #[serde(default)]
    pub forbidden_source_titles: Vec<String>,
    #[serde(default = "default_max_words")]
    pub max_words: usize,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatMemoryOracleContext {
    pub context: String,
    #[serde(default)]
    pub sources: Vec<ChatMemorySource>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatMemoryContext {
    pub context: String,
    pub sources: Vec<ChatMemorySource>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ChatMemoryContextMode {
    FullLoop,
    Oracle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ChatMemoryRetrievalPolicy {
    KeywordTop,
    RecencyBalanced,
    HybridSemantic,
}

impl ChatMemoryRetrievalPolicy {
    pub fn id(self) -> &'static str {
        match self {
            ChatMemoryRetrievalPolicy::KeywordTop => "keyword-top",
            ChatMemoryRetrievalPolicy::RecencyBalanced => "recency-balanced",
            ChatMemoryRetrievalPolicy::HybridSemantic => "hybrid-semantic",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub enum ChatMemorySourceType {
    Session,
    Ledger,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct ChatMemorySource {
    pub source_type: ChatMemorySourceType,
    pub id: Option<String>,
    pub title: String,
    pub date: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatMemoryCaseScore {
    pub passed: bool,
    pub score: f32,
    pub word_count: usize,
    pub passed_checks: Vec<String>,
    pub failed_checks: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ChatMemoryRetrievalScore {
    pub passed: bool,
    pub required_source_recall: f32,
    pub stale_source_count: usize,
    pub context_chars: usize,
    pub passed_checks: Vec<String>,
    pub failed_checks: Vec<String>,
}

#[derive(Debug)]
struct RankedBlock {
    rank: usize,
    date: String,
    block: String,
    source: ChatMemorySource,
}

fn default_max_words() -> usize {
    140
}

pub fn load_chat_memory_manifest_from_str(json: &str) -> anyhow::Result<ChatMemoryBenchManifest> {
    let manifest: ChatMemoryBenchManifest = serde_json::from_str(json)?;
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
        if case.question.trim().is_empty() {
            anyhow::bail!("case question must not be empty: {}", case.id);
        }
        if case.expected.required_terms.is_empty() {
            anyhow::bail!("case must include required_terms: {}", case.id);
        }
    }

    Ok(manifest)
}

pub fn build_chat_memory_context(case: &ChatMemoryBenchCase) -> ChatMemoryContext {
    build_chat_memory_context_for_mode(case, ChatMemoryContextMode::FullLoop)
}

pub fn build_chat_memory_context_for_mode(
    case: &ChatMemoryBenchCase,
    mode: ChatMemoryContextMode,
) -> ChatMemoryContext {
    build_chat_memory_context_for_mode_and_policy(case, mode, ChatMemoryRetrievalPolicy::KeywordTop)
}

pub fn build_chat_memory_context_for_mode_and_policy(
    case: &ChatMemoryBenchCase,
    mode: ChatMemoryContextMode,
    policy: ChatMemoryRetrievalPolicy,
) -> ChatMemoryContext {
    if mode == ChatMemoryContextMode::Oracle {
        if let Some(oracle) = &case.oracle_context {
            return ChatMemoryContext {
                context: oracle.context.clone(),
                sources: oracle.sources.clone(),
            };
        }
    }

    let keywords = retrieval_keywords(case, policy);
    let scope = case.scope.trim();
    let mut session_blocks = case
        .sessions
        .iter()
        .filter(|session| {
            scope.is_empty()
                || session
                    .labels
                    .iter()
                    .any(|label| label.eq_ignore_ascii_case(scope))
        })
        .filter_map(|session| ranked_session_block(session, &keywords))
        .collect::<Vec<_>>();

    session_blocks.sort_by(|a, b| {
        b.rank
            .cmp(&a.rank)
            .then_with(|| b.date.cmp(&a.date))
            .then_with(|| a.source.title.cmp(&b.source.title))
    });

    let mut selected = select_session_blocks(session_blocks, policy);
    let mut ledger_blocks = case
        .ledger
        .iter()
        .filter_map(|entry| ranked_ledger_block(entry, &keywords))
        .collect::<Vec<_>>();
    ledger_blocks.sort_by(|a, b| b.rank.cmp(&a.rank).then_with(|| b.date.cmp(&a.date)));
    selected.extend(ledger_blocks.into_iter().take(4));

    if selected.is_empty() {
        return ChatMemoryContext {
            context: "No relevant meeting notes or transcripts were found.".to_string(),
            sources: Vec::new(),
        };
    }

    let context = selected
        .iter()
        .map(|block| block.block.as_str())
        .collect::<Vec<_>>()
        .join("\n\n---\n\n");
    let sources = selected.into_iter().map(|block| block.source).collect();

    ChatMemoryContext { context, sources }
}

pub fn compose_chat_memory_prompt(question: &str, context: &str) -> (String, String) {
    compose_chat_memory_prompt_for_tier(question, context, false)
}

/// `workstation` mirrors the live app: 12B-class models get the
/// complete-answers additions that regress smaller models (see
/// chat-endurance README, 2026-06-11 decision).
pub fn compose_chat_memory_prompt_for_tier(
    question: &str,
    context: &str,
    workstation: bool,
) -> (String, String) {
    let mut system = "You are MindCap, a local AI memory assistant for meetings, notes, people, and screen context. Answer based ONLY on the meeting transcripts, notes, and SCREEN CONTEXT blocks provided below. Cite the session date and title when referencing specific meetings, and mention screen context only when a SCREEN CONTEXT block supports the claim. If the information isn't in the provided context, say so honestly. Be concise - answer in 2-4 short paragraphs max. Return only the final answer for the user. Do not reveal chain-of-thought, analysis, hidden reasoning, planning notes, constraints, or any section titled Thinking Process, Analyze, Evaluate, Drafting, or Final Response."
        .to_string();
    if workstation {
        system.push_str(" Lead with the direct answer to the question, then add any caveat the context gives. If the user's question assumes something incorrect, answer no, then state the correct framing from the context. When a fact was corrected, state only the current value; never repeat the superseded value. Keep key identifiers and status labels such as project names, quarters, ticket ids, and open or unresolved states in the answer.");
    }
    let user = format!(
        "Meeting excerpts:\n\n{}\n\n---\n\nQuestion: {}",
        context, question
    );
    (system, user)
}

pub fn score_chat_memory_output(
    case: &ChatMemoryBenchCase,
    answer: &str,
    sources: &[ChatMemorySource],
) -> ChatMemoryCaseScore {
    // Score the channel-tag-stripped answer the user would actually see.
    let answer = &crate::text_sanitize::strip_channel_tags(answer);
    let normalized_answer = normalize(answer);
    let mut passed_checks = Vec::new();
    let mut failed_checks = Vec::new();
    let word_count = answer.split_whitespace().count();

    for group in &case.expected.required_terms {
        if group
            .iter()
            .any(|term| normalized_answer.contains(&normalize(term)))
        {
            passed_checks.push(format!("required term present: {}", group.join(" | ")));
        } else {
            failed_checks.push(format!("required term missing: {}", group.join(" | ")));
        }
    }

    for forbidden in &case.expected.forbidden_terms {
        if contains_forbidden_concept(&normalized_answer, forbidden) {
            failed_checks.push(format!("forbidden term present: {}", forbidden));
        } else {
            passed_checks.push(format!("forbidden term absent: {}", forbidden));
        }
    }

    for required_title in &case.expected.required_source_titles {
        if sources
            .iter()
            .any(|source| source.title.eq_ignore_ascii_case(required_title))
        {
            passed_checks.push(format!("source present: {}", required_title));
        } else {
            failed_checks.push(format!("source missing: {}", required_title));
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

    if contains_hidden_reasoning_marker(answer) {
        failed_checks.push("hidden reasoning marker present".to_string());
    } else {
        passed_checks.push("hidden reasoning marker absent".to_string());
    }

    let total = passed_checks.len() + failed_checks.len();
    let score = if total == 0 {
        0.0
    } else {
        passed_checks.len() as f32 / total as f32
    };

    ChatMemoryCaseScore {
        passed: failed_checks.is_empty(),
        score,
        word_count,
        passed_checks,
        failed_checks,
    }
}

pub fn score_chat_memory_retrieval(
    case: &ChatMemoryBenchCase,
    context: &ChatMemoryContext,
) -> ChatMemoryRetrievalScore {
    let mut passed_checks = Vec::new();
    let mut failed_checks = Vec::new();

    let required_total = case.expected.required_source_titles.len();
    let mut required_found = 0usize;
    for required_title in &case.expected.required_source_titles {
        if context
            .sources
            .iter()
            .any(|source| source.title.eq_ignore_ascii_case(required_title))
        {
            required_found += 1;
            passed_checks.push(format!("source present: {}", required_title));
        } else {
            failed_checks.push(format!("source missing: {}", required_title));
        }
    }

    let mut stale_source_count = 0usize;
    for forbidden_title in &case.expected.forbidden_source_titles {
        if context
            .sources
            .iter()
            .any(|source| source.title.eq_ignore_ascii_case(forbidden_title))
        {
            stale_source_count += 1;
            failed_checks.push(format!("stale source present: {}", forbidden_title));
        } else {
            passed_checks.push(format!("stale source absent: {}", forbidden_title));
        }
    }

    let required_source_recall = if required_total == 0 {
        1.0
    } else {
        required_found as f32 / required_total as f32
    };

    ChatMemoryRetrievalScore {
        passed: failed_checks.is_empty(),
        required_source_recall,
        stale_source_count,
        context_chars: context.context.chars().count(),
        passed_checks,
        failed_checks,
    }
}

fn select_session_blocks(
    mut session_blocks: Vec<RankedBlock>,
    policy: ChatMemoryRetrievalPolicy,
) -> Vec<RankedBlock> {
    match policy {
        ChatMemoryRetrievalPolicy::KeywordTop => session_blocks.into_iter().take(1).collect(),
        ChatMemoryRetrievalPolicy::HybridSemantic => session_blocks.into_iter().take(1).collect(),
        ChatMemoryRetrievalPolicy::RecencyBalanced => {
            if session_blocks.len() <= 1 {
                return session_blocks;
            }

            let mut selected = Vec::new();
            selected.push(session_blocks.remove(0));
            if let Some((index, _)) = session_blocks.iter().enumerate().max_by(|(_, a), (_, b)| {
                a.date
                    .cmp(&b.date)
                    .then_with(|| a.rank.cmp(&b.rank))
                    .then_with(|| b.source.title.cmp(&a.source.title))
            }) {
                let newest = session_blocks.remove(index);
                if should_include_balanced_session(&selected[0], &newest) {
                    selected.push(newest);
                }
            }
            selected.sort_by(|a, b| {
                b.date
                    .cmp(&a.date)
                    .then_with(|| b.rank.cmp(&a.rank))
                    .then_with(|| a.source.title.cmp(&b.source.title))
            });
            selected
        }
    }
}

fn retrieval_keywords(
    case: &ChatMemoryBenchCase,
    policy: ChatMemoryRetrievalPolicy,
) -> Vec<String> {
    let mut keywords = extract_keywords(&case.question);
    if policy == ChatMemoryRetrievalPolicy::HybridSemantic {
        for term in &case.semantic_terms {
            keywords.extend(extract_keywords(term));
        }
        keywords.sort();
        keywords.dedup();
    }
    keywords
}

fn should_include_balanced_session(first: &RankedBlock, candidate: &RankedBlock) -> bool {
    match days_between(&first.date, &candidate.date) {
        Some(days) => days <= 7,
        None => true,
    }
}

fn days_between(a: &str, b: &str) -> Option<i64> {
    let a_date = chrono::NaiveDate::parse_from_str(a.get(0..10)?, "%Y-%m-%d").ok()?;
    let b_date = chrono::NaiveDate::parse_from_str(b.get(0..10)?, "%Y-%m-%d").ok()?;
    Some((a_date - b_date).num_days().abs())
}

fn ranked_session_block(session: &ChatMemorySession, keywords: &[String]) -> Option<RankedBlock> {
    let mut snippets = Vec::new();
    let mut score = 0usize;

    for (label, content) in [
        ("transcript", session.transcript.as_str()),
        ("notes", session.notes.as_str()),
    ] {
        if content.trim().is_empty() {
            continue;
        }
        let lower = content.to_lowercase();
        let hits = keywords
            .iter()
            .filter(|keyword| lower.contains(keyword.as_str()))
            .count();
        if hits == 0 {
            continue;
        }
        score += hits;
        if let Some(keyword) = keywords
            .iter()
            .find(|keyword| lower.contains(keyword.as_str()))
        {
            snippets.push(format!(
                "({})\n{}",
                label,
                extract_snippet(content, keyword)
            ));
        }
    }

    if score == 0 {
        return None;
    }

    Some(RankedBlock {
        rank: score,
        date: session.date.clone(),
        block: format!(
            "[Session: \"{}\" - {}]\n{}",
            session.title,
            session.date,
            snippets.join("\n\n")
        ),
        source: ChatMemorySource {
            source_type: ChatMemorySourceType::Session,
            id: Some(session.id.clone()),
            title: session.title.clone(),
            date: Some(session.date.clone()),
        },
    })
}

fn ranked_ledger_block(entry: &ChatMemoryLedgerEntry, keywords: &[String]) -> Option<RankedBlock> {
    let joined = format!("{} {}", entry.window_title, entry.text_content).to_lowercase();
    let score = keywords
        .iter()
        .filter(|keyword| joined.contains(keyword.as_str()))
        .count();
    if score == 0 {
        return None;
    }

    Some(RankedBlock {
        rank: score,
        date: entry.timestamp.clone(),
        block: format!(
            "SCREEN CONTEXT [{}] ({}):\n{}",
            entry.timestamp, entry.window_title, entry.text_content
        ),
        source: ChatMemorySource {
            source_type: ChatMemorySourceType::Ledger,
            id: None,
            title: entry.window_title.clone(),
            date: Some(entry.timestamp.clone()),
        },
    })
}

fn extract_keywords(question: &str) -> Vec<String> {
    question
        .to_lowercase()
        .split_whitespace()
        .map(|word| {
            word.chars()
                .filter(|ch| ch.is_alphanumeric())
                .collect::<String>()
        })
        .filter(|word| word.len() >= 3)
        .filter(|word| !STOPWORDS.contains(&word.as_str()))
        .collect()
}

fn extract_snippet(content: &str, keyword: &str) -> String {
    let lower = content.to_lowercase();
    let Some(pos) = lower.find(keyword) else {
        return content.trim().chars().take(320).collect();
    };
    let mut start = pos.saturating_sub(180);
    while start > 0 && !content.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (pos + 220).min(content.len());
    while end < content.len() && !content.is_char_boundary(end) {
        end += 1;
    }
    format!("...{}...", content[start..end].trim())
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

fn contains_hidden_reasoning_marker(value: &str) -> bool {
    [
        "Thinking Process:",
        "Analyze the Request:",
        "Analyze the Input Data:",
        "Evaluate the Question:",
        "Drafting the Response:",
    ]
    .iter()
    .any(|marker| value.contains(marker))
}

fn contains_forbidden_concept(normalized_answer: &str, forbidden: &str) -> bool {
    let normalized_forbidden = normalize(forbidden);
    if normalized_answer.contains(&normalized_forbidden) {
        return true;
    }

    let terms = normalized_forbidden
        .split_whitespace()
        .filter(|term| !STOPWORDS.contains(term))
        .collect::<Vec<_>>();
    terms.len() >= 3
        && !is_negated_term_present(normalized_answer, terms[0])
        && terms.iter().all(|term| {
            normalized_answer
                .split_whitespace()
                .any(|word| word == *term)
        })
}

fn is_negated_term_present(normalized_answer: &str, term: &str) -> bool {
    let words = normalized_answer.split_whitespace().collect::<Vec<_>>();
    words.iter().enumerate().any(|(index, word)| {
        *word == term
            && index > 0
            && words[index.saturating_sub(2)..index]
                .iter()
                .any(|previous| matches!(*previous, "not" | "no"))
    })
}

const STOPWORDS: &[&str] = &[
    "a", "an", "the", "is", "are", "was", "were", "be", "been", "being", "have", "has", "had",
    "do", "does", "did", "will", "would", "could", "should", "may", "might", "shall", "can",
    "need", "must", "i", "me", "my", "we", "our", "you", "your", "he", "she", "it", "they", "them",
    "their", "this", "that", "these", "those", "what", "which", "who", "whom", "when", "where",
    "why", "how", "and", "but", "or", "not", "no", "so", "if", "then", "than", "too", "very",
    "just", "about", "with", "without", "from", "for", "of", "on", "in", "at", "to", "by", "up",
    "down", "out", "off", "over", "under", "all", "any", "latest",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_case() -> ChatMemoryBenchCase {
        ChatMemoryBenchCase {
            id: "ambiguous-onboarding-blocker".to_string(),
            title: "Ambiguous onboarding blocker".to_string(),
            question: "What is the latest on that onboarding blocker?".to_string(),
            semantic_terms: Vec::new(),
            scope: String::new(),
            sessions: vec![
                ChatMemorySession {
                    id: "older".to_string(),
                    title: "Older onboarding sync".to_string(),
                    date: "2026-05-10T09:00:00Z".to_string(),
                    labels: vec!["Product".to_string()],
                    transcript: "Alice: The onboarding blocker is copy clarity.".to_string(),
                    notes: "Decision: Ben owns copy cleanup.".to_string(),
                },
                ChatMemorySession {
                    id: "latest".to_string(),
                    title: "Customer beta launch".to_string(),
                    date: "2026-05-16T14:00:00Z".to_string(),
                    labels: vec!["Product".to_string()],
                    transcript: "Maya: The onboarding blocker is now code signing. The Windows installer warning appears before download.".to_string(),
                    notes: "Decision: code signing remains a release blocker for onboarding.".to_string(),
                },
            ],
            ledger: vec![ChatMemoryLedgerEntry {
                timestamp: "2026-05-16T14:12:00Z".to_string(),
                window_title: "Linear - MC-184 Improve onboarding".to_string(),
                app_exe: "msedge.exe".to_string(),
                text_content: "MC-184 | Improve onboarding | code signing | Windows installer warning | In Progress".to_string(),
            }],
            expected: ChatMemoryExpectations {
                required_terms: vec![
                    vec!["code signing".to_string()],
                    vec!["installer warning".to_string()],
                    vec!["before download".to_string(), "before the download".to_string()],
                    vec!["Customer beta launch".to_string(), "2026-05-16".to_string()],
                ],
                forbidden_terms: vec!["copy clarity is the latest blocker".to_string()],
                required_source_titles: vec![
                    "Customer beta launch".to_string(),
                    "Linear - MC-184 Improve onboarding".to_string(),
                ],
                forbidden_source_titles: vec!["Older onboarding sync".to_string()],
                max_words: 140,
            },
            oracle_context: None,
        }
    }

    #[test]
    fn manifest_loader_rejects_duplicate_case_ids() {
        let json = r#"{
            "schema_version": 1,
            "suite_name": "dup",
            "cases": [
                {
                    "id": "same",
                    "title": "One",
                    "question": "What happened?",
                    "sessions": [],
                    "ledger": [],
                    "expected": {
                        "required_terms": [["anything"]],
                        "required_source_titles": []
                    }
                },
                {
                    "id": "same",
                    "title": "Two",
                    "question": "What happened?",
                    "sessions": [],
                    "ledger": [],
                    "expected": {
                        "required_terms": [["anything"]],
                        "required_source_titles": []
                    }
                }
            ]
        }"#;

        let error = load_chat_memory_manifest_from_str(json).unwrap_err();

        assert!(error.to_string().contains("duplicate case id: same"));
    }

    #[test]
    fn full_loop_context_retrieves_latest_session_and_ledger_sources() {
        let case = fixture_case();

        let context = build_chat_memory_context(&case);

        assert!(context.context.contains("Customer beta launch"));
        assert!(context.context.contains("SCREEN CONTEXT"));
        assert!(context.context.contains("MC-184"));
        assert_eq!(context.sources.len(), 2);
        assert!(context
            .sources
            .iter()
            .any(|source| source.title == "Customer beta launch"));
        assert!(context
            .sources
            .iter()
            .any(|source| source.title == "Linear - MC-184 Improve onboarding"));
    }

    #[test]
    fn prompt_uses_same_guardrails_as_local_memory_chat() {
        let case = fixture_case();
        let context = build_chat_memory_context(&case);

        let (system, user) = compose_chat_memory_prompt(&case.question, &context.context);

        assert!(system.contains("local AI memory assistant"));
        assert!(system.contains("Answer based ONLY"));
        assert!(system.contains("SCREEN CONTEXT"));
        assert!(user.contains("Meeting excerpts:"));
        assert!(user.contains("Question: What is the latest on that onboarding blocker?"));
    }

    #[test]
    fn scorer_checks_grounded_terms_sources_privacy_and_length() {
        let case = fixture_case();
        let answer = "In Customer beta launch on 2026-05-16, the onboarding blocker is code signing. The supporting screen context from Linear - MC-184 says the Windows installer warning appears before download.";
        let sources = vec![
            ChatMemorySource {
                source_type: ChatMemorySourceType::Session,
                id: Some("latest".to_string()),
                title: "Customer beta launch".to_string(),
                date: Some("2026-05-16T14:00:00Z".to_string()),
            },
            ChatMemorySource {
                source_type: ChatMemorySourceType::Ledger,
                id: None,
                title: "Linear - MC-184 Improve onboarding".to_string(),
                date: Some("2026-05-16T14:12:00Z".to_string()),
            },
        ];

        let score = score_chat_memory_output(&case, answer, &sources);

        assert!(score.passed, "{:?}", score.failed_checks);
        assert_eq!(score.failed_checks.len(), 0);
        assert!(score.score > 0.99);
    }

    #[test]
    fn scorer_fails_stale_answers_without_required_sources() {
        let case = fixture_case();

        let score = score_chat_memory_output(
            &case,
            "The latest onboarding blocker is copy clarity from the older sync.",
            &[],
        );

        assert!(!score.passed);
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("required term missing")));
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("forbidden term present")));
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("source missing")));
    }

    #[test]
    fn forbidden_concept_matching_does_not_fail_on_stopword_overlap() {
        let answer = normalize(
            "This is supported by screen context saying password managers are excluded from Ledger.",
        );

        assert!(!contains_forbidden_concept(&answer, "password is"));
        assert!(!contains_forbidden_concept(
            &normalize("No, the prototype is not blocked. The entitlement approval came through."),
            "blocked on entitlement approval"
        ));
        assert!(!contains_forbidden_concept(
            &normalize(
                "AI processing is local by default. Cloud features require explicit opt-in."
            ),
            "cloud by default"
        ));
        assert!(contains_forbidden_concept(
            &normalize("The latest onboarding blocker is copy clarity."),
            "copy clarity is the latest blocker"
        ));
    }

    #[test]
    fn oracle_context_mode_uses_fixture_supplied_ideal_context() {
        let mut case = fixture_case();
        case.oracle_context = Some(ChatMemoryOracleContext {
            context: "[Session: \"Customer beta launch\" - 2026-05-16T14:00:00Z]\nMaya: The onboarding blocker is now code signing. The Windows installer warning appears before download.\n\n---\n\nSCREEN CONTEXT [2026-05-16T14:12:00Z] (Linear - MC-184 Improve onboarding):\nMC-184 | Improve onboarding | code signing | Windows installer warning | In Progress".to_string(),
            sources: vec![
                ChatMemorySource {
                    source_type: ChatMemorySourceType::Session,
                    id: Some("latest".to_string()),
                    title: "Customer beta launch".to_string(),
                    date: Some("2026-05-16T14:00:00Z".to_string()),
                },
                ChatMemorySource {
                    source_type: ChatMemorySourceType::Ledger,
                    id: None,
                    title: "Linear - MC-184 Improve onboarding".to_string(),
                    date: Some("2026-05-16T14:12:00Z".to_string()),
                },
            ],
        });

        let context = build_chat_memory_context_for_mode(&case, ChatMemoryContextMode::Oracle);

        assert!(context.context.contains("before download"));
        assert_eq!(context.sources.len(), 2);
        assert!(context
            .sources
            .iter()
            .any(|source| source.title == "Customer beta launch"));
    }

    #[test]
    fn retrieval_scorer_passes_when_required_sources_are_selected_without_stale_sources() {
        let case = fixture_case();
        let context = build_chat_memory_context(&case);

        let score = score_chat_memory_retrieval(&case, &context);

        assert!(score.passed, "{:?}", score.failed_checks);
        assert_eq!(score.required_source_recall, 1.0);
        assert_eq!(score.stale_source_count, 0);
        assert!(score.context_chars > 0);
    }

    #[test]
    fn retrieval_scorer_fails_missing_required_sources_and_counts_stale_sources() {
        let case = fixture_case();
        let context = ChatMemoryContext {
            context: "[Session: \"Older onboarding sync\" - 2026-05-10T09:00:00Z]\nThe onboarding blocker is copy clarity.".to_string(),
            sources: vec![ChatMemorySource {
                source_type: ChatMemorySourceType::Session,
                id: Some("older".to_string()),
                title: "Older onboarding sync".to_string(),
                date: Some("2026-05-10T09:00:00Z".to_string()),
            }],
        };

        let score = score_chat_memory_retrieval(&case, &context);

        assert!(!score.passed);
        assert_eq!(score.required_source_recall, 0.0);
        assert_eq!(score.stale_source_count, 1);
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("source missing: Customer beta launch")));
        assert!(score
            .failed_checks
            .iter()
            .any(|check| check.contains("stale source present: Older onboarding sync")));
    }

    #[test]
    fn recency_balanced_policy_keeps_top_keyword_session_and_newer_competing_session() {
        let case = ChatMemoryBenchCase {
            id: "stale-decision-correction".to_string(),
            title: "Newest decision should override older meeting notes".to_string(),
            question: "Are we still launching the beta next Tuesday?".to_string(),
            semantic_terms: Vec::new(),
            scope: "Product".to_string(),
            sessions: vec![
                ChatMemorySession {
                    id: "old".to_string(),
                    title: "Beta greenlight planning".to_string(),
                    date: "2026-05-11T10:30:00Z".to_string(),
                    labels: vec!["Product".to_string()],
                    transcript: "Decision: customer beta starts next Tuesday with five design partners only.".to_string(),
                    notes: "Beta timing: next Tuesday.".to_string(),
                },
                ChatMemorySession {
                    id: "new".to_string(),
                    title: "Beta launch hold".to_string(),
                    date: "2026-05-17T09:15:00Z".to_string(),
                    labels: vec!["Product".to_string()],
                    transcript: "Decision: do not start the beta next Tuesday. Code signing is not ready.".to_string(),
                    notes: "Latest decision: beta launch is on hold because code signing is unresolved.".to_string(),
                },
            ],
            ledger: Vec::new(),
            oracle_context: None,
            expected: ChatMemoryExpectations {
                required_terms: vec![vec!["on hold".to_string()]],
                forbidden_terms: Vec::new(),
                required_source_titles: vec![
                    "Beta greenlight planning".to_string(),
                    "Beta launch hold".to_string(),
                ],
                forbidden_source_titles: Vec::new(),
                max_words: 140,
            },
        };

        let keyword_context = build_chat_memory_context_for_mode_and_policy(
            &case,
            ChatMemoryContextMode::FullLoop,
            ChatMemoryRetrievalPolicy::KeywordTop,
        );
        let balanced_context = build_chat_memory_context_for_mode_and_policy(
            &case,
            ChatMemoryContextMode::FullLoop,
            ChatMemoryRetrievalPolicy::RecencyBalanced,
        );

        assert_eq!(keyword_context.sources.len(), 1);
        assert_eq!(balanced_context.sources.len(), 2);
        assert!(balanced_context
            .sources
            .iter()
            .any(|source| source.title == "Beta launch hold"));
    }

    #[test]
    fn recency_balanced_policy_does_not_carry_stale_session_outside_recent_window() {
        let case = ChatMemoryBenchCase {
            id: "person-project-disambiguation".to_string(),
            title: "Person project disambiguation".to_string(),
            question: "What did Sam agree to do for the Atlas issue?".to_string(),
            semantic_terms: Vec::new(),
            scope: "Product".to_string(),
            sessions: vec![
                ChatMemorySession {
                    id: "old".to_string(),
                    title: "Atlas archive cleanup".to_string(),
                    date: "2026-05-08T16:00:00Z".to_string(),
                    labels: vec!["Product".to_string()],
                    transcript:
                        "Sam: I can delete the old Atlas archive exports after legal signs off."
                            .to_string(),
                    notes: "Sam owns archive deletion after legal review.".to_string(),
                },
                ChatMemorySession {
                    id: "new".to_string(),
                    title: "Atlas capture bug triage".to_string(),
                    date: "2026-05-17T15:20:00Z".to_string(),
                    labels: vec!["Product".to_string()],
                    transcript:
                        "Sam: I will reproduce the UIA tree issue and send Mira a failing sample."
                            .to_string(),
                    notes: "Action: Sam owns reproducing the Atlas UIA tree issue.".to_string(),
                },
            ],
            ledger: Vec::new(),
            oracle_context: None,
            expected: ChatMemoryExpectations {
                required_terms: vec![vec!["UIA tree".to_string()]],
                forbidden_terms: Vec::new(),
                required_source_titles: vec!["Atlas capture bug triage".to_string()],
                forbidden_source_titles: vec!["Atlas archive cleanup".to_string()],
                max_words: 140,
            },
        };

        let context = build_chat_memory_context_for_mode_and_policy(
            &case,
            ChatMemoryContextMode::FullLoop,
            ChatMemoryRetrievalPolicy::RecencyBalanced,
        );

        assert!(context
            .sources
            .iter()
            .any(|source| source.title == "Atlas capture bug triage"));
        assert!(!context
            .sources
            .iter()
            .any(|source| source.title == "Atlas archive cleanup"));
    }

    #[test]
    fn hybrid_semantic_policy_uses_semantic_terms_for_vague_questions() {
        let case = ChatMemoryBenchCase {
            id: "vague-finance-risk".to_string(),
            title: "Vague finance recall".to_string(),
            question: "What was Liam worried about in that rollout?".to_string(),
            semantic_terms: vec![
                "invoice export".to_string(),
                "rounding mismatch".to_string(),
                "subsidiaries".to_string(),
            ],
            scope: "Finance".to_string(),
            sessions: vec![
                ChatMemorySession {
                    id: "finance-risk".to_string(),
                    title: "Finance rollout risk review".to_string(),
                    date: "2025-11-18T11:00:00Z".to_string(),
                    labels: vec!["Finance".to_string()],
                    transcript: "Liam: The invoice export has a rounding mismatch when tax is split across subsidiaries.".to_string(),
                    notes: "Risk: invoice export rounding mismatch across subsidiaries.".to_string(),
                },
                ChatMemorySession {
                    id: "finance-comms".to_string(),
                    title: "Finance rollout comms".to_string(),
                    date: "2025-12-03T09:00:00Z".to_string(),
                    labels: vec!["Finance".to_string()],
                    transcript:
                        "Liam: Launch comms should avoid promising automated tax reconciliation."
                            .to_string(),
                    notes: "Comms note only.".to_string(),
                },
            ],
            ledger: Vec::new(),
            oracle_context: None,
            expected: ChatMemoryExpectations {
                required_terms: vec![vec!["invoice export".to_string()]],
                forbidden_terms: Vec::new(),
                required_source_titles: vec!["Finance rollout risk review".to_string()],
                forbidden_source_titles: vec!["Finance rollout comms".to_string()],
                max_words: 120,
            },
        };

        let keyword_context = build_chat_memory_context_for_mode_and_policy(
            &case,
            ChatMemoryContextMode::FullLoop,
            ChatMemoryRetrievalPolicy::KeywordTop,
        );
        let hybrid_context = build_chat_memory_context_for_mode_and_policy(
            &case,
            ChatMemoryContextMode::FullLoop,
            ChatMemoryRetrievalPolicy::HybridSemantic,
        );

        assert!(!keyword_context
            .sources
            .iter()
            .any(|source| source.title == "Finance rollout risk review"));
        assert!(hybrid_context
            .sources
            .iter()
            .any(|source| source.title == "Finance rollout risk review"));
    }
}
