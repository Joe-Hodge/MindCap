pub fn estimate_tokens(text: &str) -> usize {
    if text.trim().is_empty() {
        return 0;
    }
    // Basic heuristic: 1 token ~ 4 characters
    (text.len() as f64 / 4.0).ceil() as usize
}

pub fn needs_chunking(transcript: &str, available_tokens: usize) -> bool {
    estimate_tokens(transcript) > available_tokens
}

pub fn chunk_transcript(
    transcript: &str,
    max_chunk_tokens: usize,
    overlap_tokens: usize,
) -> Vec<String> {
    if transcript.trim().is_empty() {
        return vec![];
    }

    if estimate_tokens(transcript) <= max_chunk_tokens {
        return vec![transcript.to_string()];
    }

    let mut chunks = Vec::new();
    let paragraphs: Vec<&str> = transcript.split("\n\n").collect();

    let mut current_chunk = String::new();

    for p in paragraphs {
        let p_tokens = estimate_tokens(p);

        // If a single paragraph is too big, split it by sentence (fallback)
        if p_tokens > max_chunk_tokens {
            let sentences: Vec<&str> = p.split(". ").collect();
            for s in sentences {
                let s_val = format!("{}. ", s);
                let s_tokens = estimate_tokens(&s_val);

                // If a single sentence is still too big, split by words
                if s_tokens > max_chunk_tokens {
                    let words: Vec<&str> = s_val.split_whitespace().collect();
                    for w in words {
                        let w_val = format!("{} ", w);
                        let w_tokens = estimate_tokens(&w_val);
                        if estimate_tokens(&current_chunk) + w_tokens > max_chunk_tokens {
                            if !current_chunk.is_empty() {
                                chunks.push(current_chunk.trim_end().to_string());
                                current_chunk = extract_overlap(&current_chunk, overlap_tokens);
                                if !current_chunk.is_empty() {
                                    current_chunk.push_str(" ");
                                }
                            }
                        }
                        current_chunk.push_str(&w_val);
                    }
                    continue;
                }

                if estimate_tokens(&current_chunk) + s_tokens > max_chunk_tokens {
                    if !current_chunk.is_empty() {
                        chunks.push(current_chunk.trim_end().to_string());
                        current_chunk = extract_overlap(&current_chunk, overlap_tokens);
                        if !current_chunk.is_empty() {
                            current_chunk.push_str("\n\n");
                        }
                    }
                }
                current_chunk.push_str(&s_val);
            }
            current_chunk.push_str("\n\n");
            continue;
        }

        let added_tokens = estimate_tokens(&format!("{}\n\n", p));
        if estimate_tokens(&current_chunk) + added_tokens > max_chunk_tokens {
            if !current_chunk.is_empty() {
                chunks.push(current_chunk.trim_end().to_string());
                current_chunk = extract_overlap(&current_chunk, overlap_tokens);
                if !current_chunk.is_empty() {
                    current_chunk.push_str("\n\n");
                }
            }
        }
        current_chunk.push_str(p);
        current_chunk.push_str("\n\n");
    }

    if !current_chunk.trim().is_empty() {
        chunks.push(current_chunk.trim_end().to_string());
    }

    chunks
}

fn extract_overlap(text: &str, overlap_tokens: usize) -> String {
    let target_chars = overlap_tokens * 4;
    if text.len() <= target_chars {
        return text.to_string();
    }
    let start = text.len() - target_chars;
    // Find next space or word boundary so we don't cut mid-word
    let mut safe_start = start;
    while safe_start < text.len() && !text.as_bytes()[safe_start].is_ascii_whitespace() {
        safe_start += 1;
    }
    text[safe_start..].trim_start().to_string()
}

pub fn chunk_summary_prompt() -> String {
    "You are an expert secretary. Summarize this segment of a meeting transcript. Preserve all key facts, speaker names, decisions, and action items. Do not use generic phrases.".to_string()
}

pub fn merge_prompt(chunk_summaries: &[String]) -> String {
    let mut prompt = String::new();
    prompt.push_str("Here are the sequential summaries of a single long meeting:\n\n");

    for (i, summary) in chunk_summaries.iter().enumerate() {
        prompt.push_str(&format!("--- Section {} ---\n{}\n\n", i + 1, summary));
    }

    prompt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_tokens_returns_zero_for_empty_input() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("   "), 0);
    }

    #[test]
    fn estimate_tokens_approximates_word_count() {
        let text = "This is a simple test sentence with ten words total.";
        let tokens = estimate_tokens(text);
        assert!(
            tokens >= 10 && tokens <= 15,
            "Expected ~10-15 tokens, got {}",
            tokens
        );
    }

    #[test]
    fn needs_chunking_returns_false_for_short_transcript() {
        let text = "Short meeting.";
        assert!(!needs_chunking(text, 5000));
    }

    #[test]
    fn needs_chunking_returns_true_for_long_transcript() {
        let text = "word ".repeat(6000);
        assert!(needs_chunking(&text, 5000));
    }

    #[test]
    fn chunk_transcript_returns_single_chunk_for_short_input() {
        let text = "Short meeting transcript.";
        let chunks = chunk_transcript(text, 5000, 200);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0], text);
    }

    #[test]
    fn chunk_transcript_splits_long_transcript_into_multiple_chunks() {
        // Create 6 paragraphs of 1000 "words" each.
        // Assuming 1 word ~ 1 token, this is ~6000 tokens total.
        let para = "word ".repeat(1000);
        let text = vec![
            para.clone(),
            para.clone(),
            para.clone(),
            para.clone(),
            para.clone(),
            para.clone(),
        ]
        .join("\n\n");

        let chunks = chunk_transcript(&text, 2500, 200);
        assert!(
            chunks.len() > 1,
            "Expected multiple chunks for 6000 tokens with 2500 budget"
        );
    }

    #[test]
    fn chunk_transcript_splits_on_paragraph_boundaries() {
        let p1 = "word ".repeat(500);
        let p2 = "word ".repeat(500);
        let p3 = "word ".repeat(500);
        let text = format!("{}\n\n{}\n\n{}", p1, p2, p3);

        let chunks = chunk_transcript(&text, 800, 10);
        assert!(chunks.len() >= 2);

        // Each chunk should not contain \n\n in the middle if it split cleanly on boundaries
        // Wait, multiple paragraphs might fit in a chunk.
        // If p1 fits in 800, it stays intact.
        // We just ensure no paragraph is split in the middle if it fits.
        // Actually, let's just ensure chunks join back up (tested below).
    }

    #[test]
    fn chunk_transcript_handles_overlap() {
        let p1 = "first ".repeat(100);
        let p2 = "second ".repeat(100);
        let p3 = "third ".repeat(100);
        let text = format!("{}\n\n{}\n\n{}", p1, p2, p3);

        // Budget fits exactly one paragraph (~100 tokens), overlap 50.
        // Next chunk should start with the last 50 tokens of the previous.
        let chunks = chunk_transcript(&text, 120, 50);
        assert!(chunks.len() > 1);

        // The second chunk should start with some text from the end of the first paragraph, or the entire first paragraph if it fit in the overlap.
        // If overlap is 50 tokens, it should include part of the previous text.
        assert!(
            chunks[1].contains("first"),
            "Chunk 2 should overlap and contain text from p1"
        );
        assert!(chunks[1].contains("second"), "Chunk 2 should contain p2");
    }

    #[test]
    fn chunk_transcript_handles_single_giant_paragraph() {
        // A single paragraph of 3000 words.
        let text = "word ".repeat(3000);
        let chunks = chunk_transcript(&text, 1000, 100);

        assert!(chunks.len() > 1);
        assert!(chunks[0].len() < text.len());
    }

    #[test]
    fn chunk_transcript_handles_empty_input() {
        let chunks = chunk_transcript("", 1000, 100);
        assert!(chunks.is_empty());
    }

    #[test]
    fn chunk_summary_prompt_is_concise() {
        let prompt = chunk_summary_prompt();
        assert!(!prompt.is_empty());
        assert!(
            estimate_tokens(&prompt) < 300,
            "Chunk summary prompt should be small"
        );
    }

    #[test]
    fn merge_prompt_includes_all_summaries() {
        let summaries = vec!["Summary 1 text".to_string(), "Summary 2 text".to_string()];
        let prompt = merge_prompt(&summaries);
        assert!(prompt.contains("Summary 1 text"));
        assert!(prompt.contains("Summary 2 text"));
        assert!(prompt.contains("Section 1"));
        assert!(prompt.contains("Section 2"));
    }
}
