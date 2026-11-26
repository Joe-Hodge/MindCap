use anyhow::{bail, Context, Result};
use chrono::{Duration, NaiveDate, Utc};
use rusqlite::{params, Connection};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

const DEMO_FIXTURE_JSON: &str = include_str!("../../demo/fixtures/demo-profile.json");
const DEMO_APP_EXE: &str = "mindcap-demo-fixture";
const DEMO_MODEL: &str = "gemma-4-E4B-it-Q4_K_M.gguf";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DemoProfile {
    schema_version: u32,
    project: String,
    people: Vec<DemoPerson>,
    sessions: Vec<DemoSession>,
    action_items: Vec<DemoActionItem>,
    captures: Vec<DemoCapture>,
    context_events: Vec<DemoContextEvent>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DemoPerson {
    id: String,
    name: String,
    notes: String,
    first_seen_offset_days: i64,
    last_seen_offset_days: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DemoSession {
    id: String,
    title: String,
    date_offset_days: i64,
    meeting_type: String,
    duration_secs: f32,
    labels: Vec<String>,
    attendees: Vec<String>,
    transcript: String,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DemoActionItem {
    id: String,
    session_id: String,
    assignee: String,
    text: String,
    status: String,
    due_offset_days: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DemoCapture {
    id: String,
    date_offset_days: i64,
    time: String,
    app_exe: String,
    window_title: String,
    text_content: String,
    session_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DemoContextEvent {
    id: String,
    date_offset_days: i64,
    time: String,
    event_type: String,
    session_id: String,
    app_exe: String,
    window_title: String,
    summary: String,
    entities: Vec<String>,
}

pub fn is_demo_mode() -> bool {
    std::env::var("MINDCAP_DEMO_MODE").as_deref() == Ok("1")
}

pub fn seed_demo_profile(conn: &mut Connection, app_data: &Path) -> Result<()> {
    seed_demo_profile_from_str(conn, app_data, DEMO_FIXTURE_JSON, is_demo_mode())
}

fn seed_demo_profile_from_str(
    conn: &mut Connection,
    app_data: &Path,
    fixture_json: &str,
    demo_mode: bool,
) -> Result<()> {
    if !demo_mode {
        return Ok(());
    }

    let fixture: DemoProfile = serde_json::from_str(fixture_json)
        .context("failed to parse the tracked MindCap demo fixture")?;
    validate_fixture(&fixture)?;

    let today = Utc::now().date_naive();
    let tx = conn.transaction()?;

    // Remove only rows carrying the demo markers. In particular, never clear the database.
    tx.execute(
        "DELETE FROM action_items WHERE session_id LIKE 'demo-%'",
        [],
    )?;
    tx.execute(
        "DELETE FROM interactions WHERE session_id LIKE 'demo-%'",
        [],
    )?;
    tx.execute(
        "INSERT INTO context_events_fts(
            context_events_fts, rowid, event_type, window_title, summary, entities_json
         )
         SELECT 'delete', id, event_type, window_title, summary, entities_json
         FROM context_events WHERE app_exe = ?1",
        [DEMO_APP_EXE],
    )?;
    tx.execute(
        "DELETE FROM context_events WHERE app_exe = ?1",
        [DEMO_APP_EXE],
    )?;
    tx.execute(
        "INSERT INTO captures_fts(captures_fts, rowid, window_title, text_content)
         SELECT 'delete', id, window_title, text_content
         FROM captures WHERE content_hash LIKE 'demo:%'",
        [],
    )?;
    tx.execute("DELETE FROM captures WHERE content_hash LIKE 'demo:%'", [])?;
    tx.execute(
        "DELETE FROM session_content WHERE session_id LIKE 'demo-%'",
        [],
    )?;
    tx.execute("DELETE FROM sessions WHERE id LIKE 'demo-%'", [])?;
    tx.execute(
        "DELETE FROM people
         WHERE name IN ('Maya Chen', 'Daniel Ortiz', 'Priya Nair')
           AND voice_profile_id LIKE 'demo:%'",
        [],
    )?;

    let mut person_ids = HashMap::new();
    for person in &fixture.people {
        let first_seen = date_at(today, person.first_seen_offset_days);
        let last_seen = date_at(today, person.last_seen_offset_days);
        tx.execute(
            "INSERT INTO people (name, voice_profile_id, first_seen, last_seen, notes)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(name) DO NOTHING",
            params![
                person.name,
                format!("demo:{}", person.id),
                first_seen,
                last_seen,
                person.notes
            ],
        )?;
        let person_id: i64 = tx.query_row(
            "SELECT id FROM people WHERE name = ?1",
            [&person.name],
            |row| row.get(0),
        )?;
        person_ids.insert(person.name.clone(), person_id);
    }

    for session in &fixture.sessions {
        let date = timestamp_at(today, session.date_offset_days, "09:00:00Z");
        let labels = serde_json::to_string(&session.labels)?;
        tx.execute(
            "INSERT INTO sessions (
                id, title, date, duration_secs, meeting_type, audio_file, video_file,
                has_note, has_transcript, is_starred, labels, user_note, unconfirmed_speakers
             ) VALUES (?1, ?2, ?3, ?4, ?5, '', '', ?6, 1, 0, ?7, NULL, NULL)",
            params![
                session.id,
                session.title,
                date,
                session.duration_secs,
                session.meeting_type,
                session.notes.is_some(),
                labels
            ],
        )?;
        tx.execute(
            "INSERT INTO session_content (session_id, transcript, notes) VALUES (?1, ?2, ?3)",
            params![session.id, session.transcript, session.notes],
        )?;

        for attendee in &session.attendees {
            let person_id = person_ids
                .get(attendee)
                .with_context(|| format!("unknown demo attendee: {attendee}"))?;
            tx.execute(
                "INSERT INTO interactions (person_id, session_id, role) VALUES (?1, ?2, 'participant')",
                params![person_id, session.id],
            )?;
        }
    }

    for action in &fixture.action_items {
        let person_id = person_ids
            .get(&action.assignee)
            .with_context(|| format!("unknown demo action owner: {}", action.assignee))?;
        let created_at = timestamp_at(today, action.due_offset_days, "08:00:00Z");
        let due_date = date_at(today, action.due_offset_days);
        tx.execute(
            "INSERT INTO action_items (session_id, person_id, text, status, due_date, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                action.session_id,
                person_id,
                action.text,
                action.status,
                due_date,
                created_at
            ],
        )?;
    }

    let mut capture_ids = HashMap::new();
    for capture in &fixture.captures {
        let timestamp = timestamp_at(today, capture.date_offset_days, &capture.time);
        tx.execute(
            "INSERT INTO captures (
                timestamp, app_exe, window_title, text_content, content_hash, duration_secs, session_id
             ) VALUES (?1, ?2, ?3, ?4, ?5, 10, ?6)",
            params![
                timestamp,
                capture.app_exe,
                capture.window_title,
                capture.text_content,
                format!("demo:{}", capture.id),
                capture.session_id
            ],
        )?;
        capture_ids.insert(capture.id.clone(), tx.last_insert_rowid());
    }

    for event in &fixture.context_events {
        let timestamp = timestamp_at(today, event.date_offset_days, &event.time);
        let entities = serde_json::to_string(&event.entities)?;
        let source_capture_id = capture_ids
            .get(&event.id.replace("event", "capture"))
            .copied()
            .or_else(|| capture_ids.values().next().copied());
        tx.execute(
            "INSERT INTO context_events (
                timestamp, event_type, session_id, app_exe, window_title, summary,
                entities_json, source_capture_id
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                timestamp,
                event.event_type,
                event.session_id,
                event.app_exe,
                event.window_title,
                event.summary,
                entities,
                source_capture_id
            ],
        )?;
    }

    tx.commit()?;

    // The current detail and chat paths read transcript/notes artifacts. Keep those
    // artifacts inside the already-isolated profile and use only demo IDs.
    for session in &fixture.sessions {
        crate::storage::write_transcript(app_data, &session.id, &session.transcript)?;
        match &session.notes {
            Some(notes) => crate::storage::write_notes(app_data, &session.id, notes)?,
            None => {
                let notes_path = crate::storage::notes_path(app_data, &session.id);
                if notes_path.exists() {
                    fs::remove_file(notes_path)?;
                }
            }
        }
    }

    write_demo_config(app_data)?;
    Ok(())
}

fn validate_fixture(fixture: &DemoProfile) -> Result<()> {
    if fixture.schema_version != 1 {
        bail!(
            "unsupported demo fixture schema version: {}",
            fixture.schema_version
        );
    }
    if fixture.project != "Northstar Release" {
        bail!("demo fixture project marker must be Northstar Release");
    }
    if fixture.sessions.len() != 4 {
        bail!("demo fixture must contain exactly four sessions");
    }
    let mut session_ids = HashSet::new();
    for session in &fixture.sessions {
        if !session.id.starts_with("demo-") || !session_ids.insert(&session.id) {
            bail!("demo session IDs must be unique and start with demo-");
        }
    }
    for person in &fixture.people {
        if !person.id.starts_with("demo-") {
            bail!("demo people IDs must start with demo-");
        }
    }
    let mut action_ids = HashSet::new();
    for action in &fixture.action_items {
        if !action.id.starts_with("demo-") || !action_ids.insert(&action.id) {
            bail!("demo action IDs must be unique and start with demo-");
        }
    }
    for capture in &fixture.captures {
        if !capture.id.starts_with("demo-") || capture.app_exe != DEMO_APP_EXE {
            bail!("demo captures must use the audited demo marker");
        }
    }
    for event in &fixture.context_events {
        if !event.id.starts_with("demo-") || event.app_exe != DEMO_APP_EXE {
            bail!("demo context events must use the audited demo marker");
        }
    }
    Ok(())
}

fn date_at(today: NaiveDate, offset_days: i64) -> String {
    (today + Duration::days(offset_days))
        .format("%Y-%m-%d")
        .to_string()
}

fn timestamp_at(today: NaiveDate, offset_days: i64, time: &str) -> String {
    format!(
        "{}T{}",
        date_at(today, offset_days),
        time.trim_start_matches('T')
    )
}

fn write_demo_config(app_data: &Path) -> Result<()> {
    let config = serde_json::json!({
        "llm": {
            "mode": "managed",
            "provider": "local",
            "licence_key": "",
            "api_key": "",
            "base_url": "",
            "model": "",
            "local_model": DEMO_MODEL
        },
        "transcription": {
            "model_size": "sherpa-onnx/cohere-int8",
            "language": "auto",
            "device": "cuda",
            "compute_type": "float16"
        },
        "recording": {
            "screen_fps": 30,
            "screen_capture_enabled": false
        },
        "kolab": {
            "enabled": false,
            "push_url": "",
            "api_key": ""
        },
        "ledger": {
            "enabled": true,
            "retention_hours": 168
        },
        "demo": {
            "enabled": true,
            "fixture": "northstar-release"
        }
    });
    let path = crate::storage::config_path(app_data);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = fs::File::create(path)?;
    serde_json::to_writer_pretty(file, &config)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::db;
    use rusqlite::params;

    fn demo_connection() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().expect("temp dir");
        let conn = db::init_db(&dir.path().to_path_buf()).expect("init db");
        (dir, conn)
    }

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .expect("count rows")
    }

    #[test]
    fn seeding_creates_the_complete_northstar_profile() {
        let (dir, mut conn) = demo_connection();
        seed_demo_profile_from_str(&mut conn, dir.path(), DEMO_FIXTURE_JSON, true)
            .expect("seed demo profile");

        assert_eq!(count(&conn, "sessions"), 4);
        assert_eq!(count(&conn, "people"), 3);
        assert_eq!(count(&conn, "action_items"), 3);
        assert_eq!(count(&conn, "captures"), 4);
        assert_eq!(count(&conn, "context_events"), 4);
        assert_eq!(count(&conn, "captures_fts"), 4);
        assert_eq!(count(&conn, "context_events_fts"), 4);
        assert_eq!(count(&conn, "session_content"), 4);
        assert!(crate::storage::config_path(dir.path()).exists());
    }

    #[test]
    fn rerunning_seeding_is_idempotent_and_keeps_non_demo_rows() {
        let (dir, mut conn) = demo_connection();
        conn.execute(
            "INSERT INTO sessions (id, title, date) VALUES ('real-session', 'Preserved local row', '2026-01-01T09:00:00Z')",
            [],
        )
        .expect("insert preserved row");
        conn.execute(
            "INSERT INTO people (name, first_seen, last_seen, notes) VALUES ('Maya Chen', '2026-01-01', '2026-01-01', 'Existing local person')",
            [],
        )
        .expect("insert preserved person");
        let preserved_person_id = conn.last_insert_rowid();
        conn.execute(
            "INSERT INTO interactions (person_id, session_id, role) VALUES (?1, 'real-session', 'participant')",
            [preserved_person_id],
        )
        .expect("insert preserved interaction");

        seed_demo_profile_from_str(&mut conn, dir.path(), DEMO_FIXTURE_JSON, true)
            .expect("first seed");
        seed_demo_profile_from_str(&mut conn, dir.path(), DEMO_FIXTURE_JSON, true)
            .expect("second seed");

        assert_eq!(count(&conn, "sessions"), 5);
        assert_eq!(count(&conn, "people"), 3);
        assert_eq!(count(&conn, "action_items"), 3);
        assert_eq!(count(&conn, "captures"), 4);
        assert_eq!(count(&conn, "context_events"), 4);
        assert_eq!(count(&conn, "captures_fts"), 4);
        assert_eq!(count(&conn, "context_events_fts"), 4);
        assert_eq!(
            conn.query_row(
                "SELECT title FROM sessions WHERE id = 'real-session'",
                [],
                |row| row.get::<_, String>(0)
            )
            .expect("preserved row"),
            "Preserved local row"
        );
        assert_eq!(
            conn.query_row(
                "SELECT COUNT(*) FROM interactions WHERE session_id = 'real-session'",
                [],
                |row| row.get::<_, i64>(0)
            )
            .expect("preserved interaction"),
            1
        );
        assert_eq!(
            conn.query_row(
                "SELECT notes FROM people WHERE name = 'Maya Chen'",
                [],
                |row| row.get::<_, String>(0)
            )
            .expect("preserved person"),
            "Existing local person"
        );
    }

    #[test]
    fn seeded_profile_uses_demo_ids_and_contains_no_sensitive_markers() {
        let (dir, mut conn) = demo_connection();
        seed_demo_profile_from_str(&mut conn, dir.path(), DEMO_FIXTURE_JSON, true)
            .expect("seed demo profile");

        let mut stmt = conn
            .prepare("SELECT id || ' ' || title || ' ' || date FROM sessions")
            .expect("prepare session scan");
        let values: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .expect("scan sessions")
            .map(|row| row.expect("session row"))
            .collect();
        assert!(values.iter().all(|value| value.contains("demo-")));

        let mut stmt = conn
            .prepare("SELECT text_content || ' ' || window_title FROM captures")
            .expect("prepare capture scan");
        let capture_text: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .expect("scan captures")
            .map(|row| row.expect("capture row"))
            .collect();
        let all_text = capture_text.join(" ").to_lowercase();
        for forbidden in ["@", "api key", "credential", "password", "c:\\users\\"] {
            assert!(
                !all_text.contains(forbidden),
                "found forbidden marker: {forbidden}"
            );
        }
    }

    #[test]
    fn non_demo_mode_does_not_modify_the_database() {
        let (dir, mut conn) = demo_connection();
        conn.execute(
            "INSERT INTO sessions (id, title, date) VALUES (?1, ?2, ?3)",
            params![
                "real-session",
                "Preserved local row",
                "2026-01-01T09:00:00Z"
            ],
        )
        .expect("insert preserved row");

        seed_demo_profile_from_str(&mut conn, dir.path(), "not valid json", false)
            .expect("disabled demo mode is a no-op");

        assert_eq!(count(&conn, "sessions"), 1);
    }
}
