use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AsrTranscriptArtifact {
    #[serde(default)]
    pub input_path: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub duration_seconds: f64,
    #[serde(default)]
    pub elapsed_ms: u128,
    #[serde(default)]
    pub real_time_factor: f64,
    #[serde(default)]
    pub segment_count: usize,
    #[serde(default)]
    pub segments: Vec<AsrTranscriptSegment>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AsrTranscriptSegment {
    #[serde(default)]
    pub start: f64,
    #[serde(default)]
    pub end: f64,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct EditScore {
    pub reference_items: usize,
    pub candidate_items: usize,
    pub substitutions: usize,
    pub deletions: usize,
    pub insertions: usize,
    pub error_count: usize,
    pub rate: f64,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct TranscriptScoreSummary {
    pub word: EditScore,
    pub content_word: EditScore,
    pub character: EditScore,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AsrRunScore {
    pub candidate_id: String,
    pub reference_path: String,
    pub candidate_path: String,
    pub reference_model: String,
    pub candidate_model: String,
    pub duration_seconds: f64,
    pub candidate_elapsed_ms: u128,
    pub candidate_real_time_factor: f64,
    pub score: TranscriptScoreSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_score: Option<ContextScoreSummary>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AsrContextPacket {
    pub id: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub terms: Vec<ContextTerm>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ContextTerm {
    pub text: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct ContextTermScore {
    pub text: String,
    pub kind: String,
    pub reference_mentions: usize,
    pub candidate_mentions: usize,
    pub correct: bool,
    pub missed: bool,
    pub hallucinated: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct ContextScoreSummary {
    pub packet_id: String,
    pub term_count: usize,
    pub spoken_term_count: usize,
    pub correct_spoken_terms: usize,
    pub missed_spoken_terms: usize,
    pub hallucinated_unspoken_terms: usize,
    pub reference_mention_count: usize,
    pub candidate_mention_count: usize,
    pub matched_mention_count: usize,
    pub overmention_count: usize,
    pub spoken_term_recall: f64,
    pub mention_recall: f64,
    pub hallucination_rate: f64,
    pub terms: Vec<ContextTermScore>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AmiWord {
    pub speaker: String,
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub is_punctuation: bool,
}

impl AmiWord {
    #[cfg(test)]
    fn word(speaker: &str, start: f64, end: f64, text: &str) -> Self {
        Self {
            speaker: speaker.to_string(),
            start,
            end,
            text: text.to_string(),
            is_punctuation: false,
        }
    }

    #[cfg(test)]
    fn punct(speaker: &str, time: f64, text: &str) -> Self {
        Self {
            speaker: speaker.to_string(),
            start: time,
            end: time,
            text: text.to_string(),
            is_punctuation: true,
        }
    }
}

pub fn normalize_words(text: &str) -> Vec<String> {
    let mut normalized = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '\'' {
            normalized.push(ch.to_ascii_lowercase());
        } else {
            normalized.push(' ');
        }
    }
    normalized
        .split_whitespace()
        .map(ToString::to_string)
        .collect()
}

pub fn normalize_content_words(text: &str) -> Vec<String> {
    normalize_words(&strip_speaker_labels(text))
        .into_iter()
        .filter(|word| !is_content_filler(word))
        .collect()
}

pub fn normalize_chars(text: &str) -> Vec<char> {
    let words = normalize_words(text);
    words.join(" ").chars().collect()
}

pub fn word_error_rate(reference: &str, candidate: &str) -> EditScore {
    let reference = normalize_words(reference);
    let candidate = normalize_words(candidate);
    edit_score(&reference, &candidate)
}

pub fn content_word_error_rate(reference: &str, candidate: &str) -> EditScore {
    let reference = normalize_content_words(reference);
    let candidate = normalize_content_words(candidate);
    edit_score(&reference, &candidate)
}

pub fn character_error_rate(reference: &str, candidate: &str) -> EditScore {
    let reference = normalize_chars(reference);
    let candidate = normalize_chars(candidate);
    edit_score(&reference, &candidate)
}

pub fn score_transcripts(reference: &str, candidate: &str) -> TranscriptScoreSummary {
    TranscriptScoreSummary {
        word: word_error_rate(reference, candidate),
        content_word: content_word_error_rate(reference, candidate),
        character: character_error_rate(reference, candidate),
    }
}

pub fn score_transcript_artifacts(
    candidate_id: &str,
    reference_path: &Path,
    candidate_path: &Path,
) -> anyhow::Result<AsrRunScore> {
    let reference = load_artifact(reference_path)?;
    let candidate = load_artifact(candidate_path)?;
    let reference_text = transcript_text(&reference);
    let candidate_text = transcript_text(&candidate);
    let score = score_transcripts(&reference_text, &candidate_text);

    Ok(AsrRunScore {
        candidate_id: candidate_id.to_string(),
        reference_path: reference_path.display().to_string(),
        candidate_path: candidate_path.display().to_string(),
        reference_model: reference.model,
        candidate_model: candidate.model,
        duration_seconds: reference.duration_seconds.max(candidate.duration_seconds),
        candidate_elapsed_ms: candidate.elapsed_ms,
        candidate_real_time_factor: candidate.real_time_factor,
        score,
        context_score: None,
    })
}

pub fn score_transcript_artifacts_with_context(
    candidate_id: &str,
    reference_path: &Path,
    candidate_path: &Path,
    context_path: Option<&Path>,
) -> anyhow::Result<AsrRunScore> {
    let mut score = score_transcript_artifacts(candidate_id, reference_path, candidate_path)?;
    if let Some(context_path) = context_path {
        let context = load_context_packet(context_path)?;
        let reference = load_artifact(reference_path)?;
        let candidate = load_artifact(candidate_path)?;
        score.context_score = Some(score_context_packet(
            &context,
            &transcript_text(&reference),
            &transcript_text(&candidate),
        ));
    }
    Ok(score)
}

pub fn load_artifact(path: &Path) -> anyhow::Result<AsrTranscriptArtifact> {
    let text = std::fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

pub fn load_context_packet(path: &Path) -> anyhow::Result<AsrContextPacket> {
    let text = std::fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

pub fn transcript_text(artifact: &AsrTranscriptArtifact) -> String {
    artifact
        .segments
        .iter()
        .map(|segment| segment.text.trim())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn score_context_packet(
    context: &AsrContextPacket,
    reference_text: &str,
    candidate_text: &str,
) -> ContextScoreSummary {
    let reference_words = normalize_words(reference_text);
    let candidate_words = normalize_words(candidate_text);
    let mut terms = Vec::new();

    for term in &context.terms {
        let reference_mentions = count_context_mentions(term, &reference_words);
        let candidate_mentions = count_context_mentions(term, &candidate_words);
        let correct = reference_mentions > 0 && candidate_mentions > 0;
        let missed = reference_mentions > 0 && candidate_mentions == 0;
        let hallucinated = reference_mentions == 0 && candidate_mentions > 0;
        terms.push(ContextTermScore {
            text: term.text.clone(),
            kind: term.kind.clone(),
            reference_mentions,
            candidate_mentions,
            correct,
            missed,
            hallucinated,
        });
    }

    let spoken_term_count = terms
        .iter()
        .filter(|term| term.reference_mentions > 0)
        .count();
    let correct_spoken_terms = terms.iter().filter(|term| term.correct).count();
    let missed_spoken_terms = terms.iter().filter(|term| term.missed).count();
    let hallucinated_unspoken_terms = terms.iter().filter(|term| term.hallucinated).count();
    let unspoken_term_count = terms.len().saturating_sub(spoken_term_count);
    let reference_mention_count = terms.iter().map(|term| term.reference_mentions).sum();
    let candidate_mention_count = terms.iter().map(|term| term.candidate_mentions).sum();
    let matched_mention_count = terms
        .iter()
        .map(|term| term.reference_mentions.min(term.candidate_mentions))
        .sum();
    let overmention_count = terms
        .iter()
        .map(|term| {
            term.candidate_mentions
                .saturating_sub(term.reference_mentions)
        })
        .sum();

    ContextScoreSummary {
        packet_id: context.id.clone(),
        term_count: terms.len(),
        spoken_term_count,
        correct_spoken_terms,
        missed_spoken_terms,
        hallucinated_unspoken_terms,
        reference_mention_count,
        candidate_mention_count,
        matched_mention_count,
        overmention_count,
        spoken_term_recall: if spoken_term_count == 0 {
            0.0
        } else {
            correct_spoken_terms as f64 / spoken_term_count as f64
        },
        mention_recall: if reference_mention_count == 0 {
            0.0
        } else {
            matched_mention_count as f64 / reference_mention_count as f64
        },
        hallucination_rate: if unspoken_term_count == 0 {
            0.0
        } else {
            hallucinated_unspoken_terms as f64 / unspoken_term_count as f64
        },
        terms,
    }
}

pub fn parse_ami_words_xml(speaker: &str, xml: &str) -> anyhow::Result<Vec<AmiWord>> {
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut words = Vec::new();
    let mut current: Option<AmiWord> = None;

    loop {
        match reader.read_event()? {
            quick_xml::events::Event::Start(event) if event.name().as_ref() == b"w" => {
                let mut start = 0.0;
                let mut end = 0.0;
                let mut is_punctuation = false;
                for attr in event.attributes() {
                    let attr = attr?;
                    let key = attr.key.as_ref();
                    let value = attr
                        .decode_and_unescape_value(reader.decoder())?
                        .into_owned();
                    match key {
                        b"starttime" => start = value.parse::<f64>()?,
                        b"endtime" => end = value.parse::<f64>()?,
                        b"punc" => is_punctuation = value == "true",
                        _ => {}
                    }
                }
                current = Some(AmiWord {
                    speaker: speaker.to_string(),
                    start,
                    end,
                    text: String::new(),
                    is_punctuation,
                });
            }
            quick_xml::events::Event::Text(text) => {
                if let Some(word) = current.as_mut() {
                    word.text.push_str(&text.decode()?.into_owned());
                }
            }
            quick_xml::events::Event::End(event) if event.name().as_ref() == b"w" => {
                if let Some(word) = current.take() {
                    if !word.text.trim().is_empty() {
                        words.push(word);
                    }
                }
            }
            quick_xml::events::Event::Eof => break,
            _ => {}
        }
    }

    Ok(words)
}

pub fn build_ami_segments(
    mut words: Vec<AmiWord>,
    max_gap_seconds: f64,
) -> Vec<AsrTranscriptSegment> {
    words.sort_by(|a, b| {
        a.start
            .partial_cmp(&b.start)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.speaker.cmp(&b.speaker))
    });

    let mut segments = Vec::new();
    let mut current_speaker = String::new();
    let mut current_text = String::new();
    let mut current_start = 0.0;
    let mut current_end = 0.0;

    for word in words {
        let starts_new = current_text.is_empty()
            || word.speaker != current_speaker
            || (!word.is_punctuation && word.start - current_end > max_gap_seconds);

        if starts_new && !current_text.is_empty() {
            segments.push(AsrTranscriptSegment {
                start: current_start,
                end: current_end,
                text: format!("{}: {}", current_speaker, current_text.trim()),
            });
            current_text.clear();
        }

        if current_text.is_empty() {
            current_speaker = word.speaker.clone();
            current_start = word.start;
            current_end = word.end;
        }

        append_ami_token(&mut current_text, &word);
        current_end = current_end.max(word.end);
    }

    if !current_text.is_empty() {
        segments.push(AsrTranscriptSegment {
            start: current_start,
            end: current_end,
            text: format!("{}: {}", current_speaker, current_text.trim()),
        });
    }

    segments
}

fn append_ami_token(text: &mut String, word: &AmiWord) {
    if word.is_punctuation || matches!(word.text.as_str(), "." | "," | "?" | "!" | ":" | ";") {
        text.push_str(word.text.trim());
        return;
    }
    if !text.is_empty() {
        text.push(' ');
    }
    text.push_str(word.text.trim());
}

fn strip_speaker_labels(text: &str) -> String {
    text.lines()
        .map(strip_speaker_labels_from_line)
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_speaker_labels_from_line(line: &str) -> String {
    line.split_whitespace()
        .filter(|token| {
            if !token.ends_with(':') {
                return true;
            }
            let label = token.trim_end_matches(':');
            !(label.eq_ignore_ascii_case("speaker")
                || (label.len() == 1 && label.chars().all(|ch| ch.is_ascii_alphabetic()))
                || label.to_ascii_lowercase().starts_with("speaker"))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn count_context_mentions(term: &ContextTerm, words: &[String]) -> usize {
    let mut count = 0;
    let mut variants = Vec::with_capacity(term.aliases.len() + 1);
    variants.push(term.text.as_str());
    variants.extend(term.aliases.iter().map(String::as_str));

    for variant in variants {
        let phrase = normalize_words(variant);
        if phrase.is_empty() || phrase.len() > words.len() {
            continue;
        }
        count += words
            .windows(phrase.len())
            .filter(|window| *window == phrase.as_slice())
            .count();
    }
    count
}

fn is_content_filler(word: &str) -> bool {
    matches!(
        word,
        "um" | "uh" | "uhh" | "er" | "erm" | "mm" | "hmm" | "mhm" | "mmhmm"
    )
}

fn edit_score<T>(reference: &[T], candidate: &[T]) -> EditScore
where
    T: Eq,
{
    #[derive(Clone, Copy)]
    struct Cell {
        cost: usize,
        substitutions: usize,
        deletions: usize,
        insertions: usize,
    }

    impl Cell {
        fn with_substitution(self) -> Self {
            Self {
                cost: self.cost + 1,
                substitutions: self.substitutions + 1,
                deletions: self.deletions,
                insertions: self.insertions,
            }
        }

        fn with_deletion(self) -> Self {
            Self {
                cost: self.cost + 1,
                substitutions: self.substitutions,
                deletions: self.deletions + 1,
                insertions: self.insertions,
            }
        }

        fn with_insertion(self) -> Self {
            Self {
                cost: self.cost + 1,
                substitutions: self.substitutions,
                deletions: self.deletions,
                insertions: self.insertions + 1,
            }
        }
    }

    fn choose_best(a: Cell, b: Cell, c: Cell) -> Cell {
        let mut best = a;
        for candidate in [b, c] {
            if candidate.cost < best.cost
                || (candidate.cost == best.cost
                    && (candidate.substitutions < best.substitutions
                        || (candidate.substitutions == best.substitutions
                            && candidate.deletions < best.deletions)))
            {
                best = candidate;
            }
        }
        best
    }

    let m = reference.len();
    let n = candidate.len();
    let mut previous = Vec::with_capacity(n + 1);
    previous.push(Cell {
        cost: 0,
        substitutions: 0,
        deletions: 0,
        insertions: 0,
    });
    for j in 1..=n {
        previous.push(previous[j - 1].with_insertion());
    }

    for i in 1..=m {
        let mut current = Vec::with_capacity(n + 1);
        current.push(previous[0].with_deletion());
        for j in 1..=n {
            let cell = if reference[i - 1] == candidate[j - 1] {
                previous[j - 1]
            } else {
                choose_best(
                    previous[j - 1].with_substitution(),
                    previous[j].with_deletion(),
                    current[j - 1].with_insertion(),
                )
            };
            current.push(cell);
        }
        previous = current;
    }

    let result = previous[n];
    EditScore {
        reference_items: m,
        candidate_items: n,
        substitutions: result.substitutions,
        deletions: result.deletions,
        insertions: result.insertions,
        error_count: result.cost,
        rate: if m == 0 {
            if n == 0 {
                0.0
            } else {
                1.0
            }
        } else {
            result.cost as f64 / m as f64
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_words_for_asr_scoring() {
        let words = normalize_words("Hello, WORLD! It's 2026.");
        assert_eq!(words, vec!["hello", "world", "it's", "2026"]);
    }

    #[test]
    fn computes_word_error_rate_with_edit_breakdown() {
        let score = word_error_rate("the quick brown fox", "the quick blue fox jumps");
        assert_eq!(score.reference_items, 4);
        assert_eq!(score.substitutions, 1);
        assert_eq!(score.deletions, 0);
        assert_eq!(score.insertions, 1);
        assert!((score.rate - 0.5).abs() < 0.0001);
    }

    #[test]
    fn scores_identical_transcripts_as_perfect() {
        let summary = score_transcripts(
            "Scott: Data centers are changing the power grid.",
            "Scott: Data centers are changing the power grid.",
        );
        assert_eq!(summary.word.error_count, 0);
        assert_eq!(summary.character.error_count, 0);
        assert_eq!(summary.word.rate, 0.0);
        assert_eq!(summary.content_word.rate, 0.0);
        assert_eq!(summary.character.rate, 0.0);
    }

    #[test]
    fn content_word_error_ignores_speaker_labels_and_fillers() {
        let summary = score_transcripts(
            "A: Um, hello world. B: Uh, yes.",
            "Speaker: hello world. Speaker: yes.",
        );

        assert!(summary.word.rate > 0.0);
        assert_eq!(summary.content_word.rate, 0.0);
    }

    #[test]
    fn scores_context_terms_for_recall_and_hallucination() {
        let context = AsrContextPacket {
            id: "meeting-context".to_string(),
            description: "Test meeting vocabulary".to_string(),
            terms: vec![
                ContextTerm {
                    text: "Ernest Henry".to_string(),
                    kind: "site".to_string(),
                    aliases: vec!["Earnest Henry".to_string()],
                },
                ContextTerm {
                    text: "AISC".to_string(),
                    kind: "metric".to_string(),
                    aliases: vec!["all in sustaining cost".to_string()],
                },
                ContextTerm {
                    text: "Glencore".to_string(),
                    kind: "company".to_string(),
                    aliases: vec![],
                },
            ],
        };

        let score = score_context_packet(
            &context,
            "The Ernest Henry mine lowered all in sustaining cost.",
            "The Earnest Henry mine lowered AISC. Glencore was mentioned.",
        );

        assert_eq!(score.packet_id, "meeting-context");
        assert_eq!(score.term_count, 3);
        assert_eq!(score.spoken_term_count, 2);
        assert_eq!(score.correct_spoken_terms, 2);
        assert_eq!(score.missed_spoken_terms, 0);
        assert_eq!(score.hallucinated_unspoken_terms, 1);
        assert_eq!(score.reference_mention_count, 2);
        assert_eq!(score.candidate_mention_count, 3);
        assert_eq!(score.matched_mention_count, 2);
        assert_eq!(score.overmention_count, 1);
        assert_eq!(score.spoken_term_recall, 1.0);
        assert_eq!(score.mention_recall, 1.0);
        assert!((score.hallucination_rate - 1.0).abs() < 0.0001);

        let glencore = score
            .terms
            .iter()
            .find(|term| term.text == "Glencore")
            .expect("Glencore should be scored");
        assert!(glencore.hallucinated);
    }

    #[test]
    fn parses_ami_words_xml_with_punctuation() {
        let xml = r#"<?xml version="1.0" encoding="ISO-8859-1"?>
<nite:root xmlns:nite="http://nite.sourceforge.net/">
  <w nite:id="x.words0" starttime="1.0" endtime="1.2">Hello</w>
  <w nite:id="x.words1" starttime="1.2" endtime="1.2" punc="true">,</w>
  <w nite:id="x.words2" starttime="1.3" endtime="1.5">world</w>
  <w nite:id="x.words3" starttime="1.5" endtime="1.5" punc="true">.</w>
</nite:root>"#;

        let words = parse_ami_words_xml("A", xml).expect("xml should parse");

        assert_eq!(words.len(), 4);
        assert_eq!(words[0].speaker, "A");
        assert_eq!(words[0].text, "Hello");
        assert!(!words[0].is_punctuation);
        assert_eq!(words[1].text, ",");
        assert!(words[1].is_punctuation);
    }

    #[test]
    fn builds_ami_segments_grouped_by_speaker_and_gap() {
        let words = vec![
            AmiWord::word("A", 1.0, 1.2, "Hello"),
            AmiWord::punct("A", 1.2, ","),
            AmiWord::word("A", 1.3, 1.5, "world"),
            AmiWord::punct("A", 1.5, "."),
            AmiWord::word("B", 1.6, 1.8, "Yes"),
            AmiWord::punct("B", 1.8, "."),
        ];

        let segments = build_ami_segments(words, 1.0);

        assert_eq!(segments.len(), 2);
        assert_eq!(segments[0].text, "A: Hello, world.");
        assert_eq!(segments[0].start, 1.0);
        assert_eq!(segments[0].end, 1.5);
        assert_eq!(segments[1].text, "B: Yes.");
    }
}
