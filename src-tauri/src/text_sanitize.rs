//! Shared output sanitization for benchmark scorers.
//!
//! Gemma 4 models emit `<|channel>...<channel|>` thinking-channel control
//! tokens at the start of responses. The app strips these before any text
//! reaches the user (see `llm::strip_thinking_channel_tags` in the binary
//! crate), so benchmark scorers must score the stripped form to evaluate
//! what users actually see.

const CHANNEL_OPEN: &str = "<|channel>";
const CHANNEL_CLOSE: &str = "<channel|>";

/// Strip Gemma 4 `<|channel>...<channel|>` thinking-channel control tokens.
///
/// Handles the observed patterns:
/// - `<|channel>thought\n<channel|>content` → `content`
/// - `<|channel>thought<channel|>content`   → `content` (no newline)
/// - Multiple `<|channel>...<channel|>` pairs → all stripped
/// - Standalone `<channel|>` without opener   → stripped
/// - Opener without closer → stripped to end of its line
pub fn strip_channel_tags(text: &str) -> String {
    let mut result = text.to_string();
    loop {
        let Some(open_start) = result.find(CHANNEL_OPEN) else {
            break;
        };
        let search_from = open_start + CHANNEL_OPEN.len();
        if let Some(close_rel) = result[search_from..].find(CHANNEL_CLOSE) {
            let close_end = search_from + close_rel + CHANNEL_CLOSE.len();
            result.replace_range(open_start..close_end, "");
        } else {
            let eol = result[search_from..]
                .find('\n')
                .map(|p| search_from + p + 1)
                .unwrap_or(result.len());
            result.replace_range(open_start..eol, "");
            break;
        }
    }
    result = result.replace(CHANNEL_CLOSE, "");
    result.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_standard_thought_prefix() {
        assert_eq!(
            strip_channel_tags("<|channel>thought\n<channel|>## Catch-up\nText."),
            "## Catch-up\nText."
        );
    }

    #[test]
    fn strips_orphaned_close_tag() {
        assert_eq!(strip_channel_tags("<channel|>Clean text."), "Clean text.");
    }

    #[test]
    fn strips_unclosed_opener_to_end_of_line() {
        let stripped = strip_channel_tags("<|channel>thought\nRemaining content");
        assert_eq!(stripped, "Remaining content");
    }

    #[test]
    fn preserves_clean_text() {
        assert_eq!(strip_channel_tags("No tags here."), "No tags here.");
    }
}
