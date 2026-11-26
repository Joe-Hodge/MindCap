#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ContextEvent {
    pub timestamp: String,
    pub event_type: String,
    pub session_id: Option<String>,
    pub app_exe: String,
    pub window_title: String,
    pub summary: String,
    pub entities: Vec<String>,
}

// Test-only convenience wrapper; production callers use the `_opt` variant.
#[allow(dead_code)]
pub fn normalize_capture_event(
    entry: &crate::ledger::store::LedgerEntry,
    session_id: Option<&str>,
) -> ContextEvent {
    normalize_capture_event_opt(entry, session_id)
        .expect("normalize_capture_event called for a sensitive capture")
}

pub fn normalize_capture_event_opt(
    entry: &crate::ledger::store::LedgerEntry,
    session_id: Option<&str>,
) -> Option<ContextEvent> {
    if is_sensitive_capture(entry) {
        return None;
    }

    let entities = extract_entities(&entry.text_content);
    let event_type = if entities
        .iter()
        .any(|entity| is_ticket_like_entity(entity.as_str()))
    {
        "ticket_viewed"
    } else {
        "document_viewed"
    };

    Some(ContextEvent {
        timestamp: entry.timestamp.clone(),
        event_type: event_type.to_string(),
        session_id: session_id.map(str::to_string),
        app_exe: entry.app_exe.clone(),
        window_title: entry.window_title.clone(),
        summary: summarize_capture_text(&entry.text_content),
        entities,
    })
}

fn is_sensitive_capture(entry: &crate::ledger::store::LedgerEntry) -> bool {
    let app = entry.app_exe.to_lowercase();
    let title = entry.window_title.to_lowercase();
    let text = entry.text_content.to_lowercase();

    app.contains("1password")
        || app.contains("bitwarden")
        || app.contains("keepass")
        || title.contains("password")
        || title.contains("login")
        || title.contains("authenticate")
        || title.contains("2fa")
        || text.contains("password")
        || text.contains("api key")
        || text.contains("sk-live-")
}

fn summarize_capture_text(text: &str) -> String {
    text.split('|')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .take(16)
        .collect::<Vec<_>>()
        .join(", ")
}

fn extract_entities(text: &str) -> Vec<String> {
    let mut entities = text
        .split(|c: char| c.is_whitespace() || matches!(c, '|' | ',' | ':' | ';' | '(' | ')'))
        .filter_map(|token| {
            let cleaned = token.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
            if is_ticket_like_entity(cleaned) {
                Some(cleaned.to_string())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();

    entities.sort();
    entities.dedup();
    entities
}

fn is_ticket_like_entity(entity: &str) -> bool {
    entity.len() >= 4
        && entity.contains('-')
        && entity.chars().any(|c| c.is_ascii_alphabetic())
        && entity.chars().any(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    #[test]
    fn normalizes_capture_into_ticket_viewed_event() {
        let entry = crate::ledger::store::LedgerEntry {
            timestamp: "2026-05-15T09:30:00+01:00".to_string(),
            window_title: "Linear - MC-184 Improve onboarding".to_string(),
            app_exe: "msedge.exe".to_string(),
            text_content: "MC-184 | Improve onboarding | Status In Progress | Assignee Joe"
                .to_string(),
        };

        let event = super::normalize_capture_event(&entry, Some("session-1"));

        assert_eq!(event.event_type, "ticket_viewed");
        assert_eq!(event.session_id.as_deref(), Some("session-1"));
        assert!(event.summary.contains("MC-184"));
        assert!(event.entities.iter().any(|entity| entity == "MC-184"));
    }

    #[test]
    fn excludes_sensitive_capture_from_context_events() {
        let entry = crate::ledger::store::LedgerEntry {
            timestamp: "2026-05-15T09:30:00+01:00".to_string(),
            window_title: "1Password - Login".to_string(),
            app_exe: "1password.exe".to_string(),
            text_content: "API key sk-live-secret-value | Password".to_string(),
        };

        let event = super::normalize_capture_event_opt(&entry, None);

        assert!(event.is_none());
    }
}
