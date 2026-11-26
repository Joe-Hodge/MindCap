use crate::session_store::Session;
use rusqlite::{params, Connection, OptionalExtension, Result};
use std::path::PathBuf; // reuse the session struct for now

pub fn init_db(app_data: &PathBuf) -> Result<Connection> {
    unsafe {
        rusqlite::ffi::sqlite3_auto_extension(Some(std::mem::transmute(
            sqlite_vec::sqlite3_vec_init as *const (),
        )));
    }

    let db_path = app_data.join("mindcap.db");
    let conn = Connection::open(&db_path)?;

    // Enable WAL mode for better concurrency
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;",
    )?;

    // Create tables
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS sessions (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL DEFAULT '',
            date TEXT NOT NULL,
            duration_secs REAL DEFAULT 0,
            meeting_type TEXT DEFAULT '',
            audio_file TEXT DEFAULT '',
            video_file TEXT DEFAULT '',
            has_note INTEGER DEFAULT 0,
            has_transcript INTEGER DEFAULT 0,
            is_starred INTEGER DEFAULT 0,
            labels TEXT DEFAULT '[]',
            user_note TEXT,
            unconfirmed_speakers TEXT
        );

        CREATE TABLE IF NOT EXISTS session_content (
            session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
            transcript TEXT,
            notes TEXT
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS sessions_fts USING fts5(
            id UNINDEXED, 
            title, transcript, notes, user_note,
            content='', 
            content_rowid='rowid'
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS sessions_vec USING vec0(
            id TEXT PRIMARY KEY,
            embedding float[384]
        );

        CREATE TABLE IF NOT EXISTS captures (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            timestamp TEXT NOT NULL,
            app_exe TEXT NOT NULL,
            window_title TEXT NOT NULL,
            text_content TEXT NOT NULL,
            content_hash TEXT NOT NULL,
            duration_secs INTEGER DEFAULT 10,
            session_id TEXT
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS captures_fts USING fts5(
            id UNINDEXED,
            window_title, text_content,
            content='', content_rowid='id'
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS captures_vec USING vec0(
            id INTEGER PRIMARY KEY,
            embedding float[384]
        );

        CREATE TABLE IF NOT EXISTS context_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            timestamp TEXT NOT NULL,
            event_type TEXT NOT NULL,
            session_id TEXT,
            app_exe TEXT NOT NULL,
            window_title TEXT NOT NULL,
            summary TEXT NOT NULL,
            entities_json TEXT NOT NULL DEFAULT '[]',
            source_capture_id INTEGER,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS context_events_fts USING fts5(
            id UNINDEXED,
            event_type,
            window_title,
            summary,
            entities_json,
            content='',
            content_rowid='id'
        );
        
        -- Triggers for Captures FTS
        CREATE TRIGGER IF NOT EXISTS t_captures_ai AFTER INSERT ON captures BEGIN
            INSERT INTO captures_fts(rowid, id, window_title, text_content) 
            VALUES (new.id, new.id, new.window_title, new.text_content);
        END;

        CREATE TRIGGER IF NOT EXISTS t_context_events_ai AFTER INSERT ON context_events BEGIN
            INSERT INTO context_events_fts(rowid, id, event_type, window_title, summary, entities_json)
            VALUES (new.id, new.id, new.event_type, new.window_title, new.summary, new.entities_json);
        END;

        -- Triggers for Sessions FTS management
        CREATE TRIGGER IF NOT EXISTS t_sessions_ai AFTER INSERT ON sessions BEGIN
            INSERT INTO sessions_fts(rowid, id, title, user_note) 
            VALUES (new.rowid, new.id, new.title, new.user_note);
        END;

        CREATE TRIGGER IF NOT EXISTS t_sessions_au AFTER UPDATE ON sessions BEGIN
            UPDATE sessions_fts SET 
                title = new.title,
                user_note = new.user_note
            WHERE id = new.id;
        END;

        CREATE TRIGGER IF NOT EXISTS t_sessions_ad AFTER DELETE ON sessions BEGIN
            DELETE FROM sessions_fts WHERE id = old.id;
        END;

        CREATE TRIGGER IF NOT EXISTS t_session_content_ai AFTER INSERT ON session_content BEGIN
            UPDATE sessions_fts SET 
                transcript = new.transcript,
                notes = new.notes
            WHERE id = new.session_id;
        END;

        CREATE TRIGGER IF NOT EXISTS t_session_content_au AFTER UPDATE ON session_content BEGIN
            UPDATE sessions_fts SET 
                transcript = new.transcript,
                notes = new.notes
            WHERE id = new.session_id;
        END;
        
        -- Triggers for FTS tables
        CREATE TRIGGER IF NOT EXISTS t_captures_ai AFTER INSERT ON captures BEGIN
            INSERT INTO captures_fts(rowid, id, window_title, text_content) 
            VALUES (new.id, new.id, new.window_title, new.text_content);
        END;

        CREATE TABLE IF NOT EXISTS people (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE,
            voice_profile_id TEXT,
            first_seen TEXT,
            last_seen TEXT,
            notes TEXT DEFAULT ''
        );

        CREATE TABLE IF NOT EXISTS interactions (
            person_id INTEGER REFERENCES people(id) ON DELETE CASCADE,
            session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE,
            role TEXT DEFAULT 'participant',
            PRIMARY KEY (person_id, session_id)
        );

        CREATE TABLE IF NOT EXISTS action_items (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id TEXT REFERENCES sessions(id) ON DELETE CASCADE,
            person_id INTEGER REFERENCES people(id) ON DELETE SET NULL,
            text TEXT NOT NULL,
            status TEXT DEFAULT 'open',
            due_date TEXT,
            created_at TEXT NOT NULL
        );
        "#,
    )?;
    ensure_capture_column(&conn, "session_id", "TEXT")?;
    ensure_context_event_tables(&conn)?;

    Ok(conn)
}

pub fn ensure_capture_tables(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS captures (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            timestamp TEXT NOT NULL,
            app_exe TEXT NOT NULL,
            window_title TEXT NOT NULL,
            text_content TEXT NOT NULL,
            content_hash TEXT NOT NULL,
            duration_secs INTEGER DEFAULT 10,
            session_id TEXT
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS captures_fts USING fts5(
            id UNINDEXED,
            window_title, text_content,
            content='', content_rowid='id'
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS captures_vec USING vec0(
            id INTEGER PRIMARY KEY,
            embedding float[384]
        );

        CREATE TRIGGER IF NOT EXISTS t_captures_ai AFTER INSERT ON captures BEGIN
            INSERT INTO captures_fts(rowid, id, window_title, text_content)
            VALUES (new.id, new.id, new.window_title, new.text_content);
        END;
        "#,
    )?;
    ensure_capture_column(conn, "session_id", "TEXT")?;
    Ok(())
}

pub fn ensure_context_event_tables(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS context_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            timestamp TEXT NOT NULL,
            event_type TEXT NOT NULL,
            session_id TEXT,
            app_exe TEXT NOT NULL,
            window_title TEXT NOT NULL,
            summary TEXT NOT NULL,
            entities_json TEXT NOT NULL DEFAULT '[]',
            source_capture_id INTEGER,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE VIRTUAL TABLE IF NOT EXISTS context_events_fts USING fts5(
            id UNINDEXED,
            event_type,
            window_title,
            summary,
            entities_json,
            content='',
            content_rowid='id'
        );

        CREATE TRIGGER IF NOT EXISTS t_context_events_ai AFTER INSERT ON context_events BEGIN
            INSERT INTO context_events_fts(rowid, id, event_type, window_title, summary, entities_json)
            VALUES (new.id, new.id, new.event_type, new.window_title, new.summary, new.entities_json);
        END;
        "#,
    )?;
    Ok(())
}

fn ensure_capture_column(conn: &Connection, name: &str, sql_type: &str) -> Result<()> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('captures') WHERE name = ?1",
        [name],
        |row| row.get(0),
    )?;
    if exists == 0 {
        conn.execute(
            &format!("ALTER TABLE captures ADD COLUMN {} {}", name, sql_type),
            [],
        )?;
    }
    Ok(())
}

// Temporary shim functions mapping to old Session struct format
pub fn upsert_session(conn: &Connection, session: &Session) -> Result<()> {
    let unconfirmed = session
        .unconfirmed_speakers
        .as_ref()
        .and_then(|m| serde_json::to_string(m).ok());
    let labels = serde_json::to_string(&session.labels).unwrap_or_else(|_| "[]".to_string());

    conn.execute(
        r#"
        INSERT INTO sessions (
            id, title, date, duration_secs, meeting_type, audio_file, video_file,
            has_note, has_transcript, is_starred, labels, user_note, unconfirmed_speakers
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
        ON CONFLICT(id) DO UPDATE SET
            title=excluded.title,
            date=excluded.date,
            duration_secs=excluded.duration_secs,
            meeting_type=excluded.meeting_type,
            audio_file=excluded.audio_file,
            video_file=excluded.video_file,
            has_note=excluded.has_note,
            has_transcript=excluded.has_transcript,
            is_starred=excluded.is_starred,
            labels=excluded.labels,
            user_note=excluded.user_note,
            unconfirmed_speakers=excluded.unconfirmed_speakers;
        "#,
        params![
            session.id,
            session.title,
            session.date,
            session.duration,
            session.meeting_type,
            session.audio_file,
            session.video_file,
            session.has_note,
            session.has_transcript,
            session.is_stared,
            labels,
            session.user_note,
            unconfirmed
        ],
    )?;
    Ok(())
}

pub fn insert_capture_for_session(
    conn: &Connection,
    entry: &crate::ledger::store::LedgerEntry,
    session_id: Option<&str>,
) -> Result<i64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    ensure_capture_tables(conn)?;
    let mut hasher = DefaultHasher::new();
    entry.text_content.hash(&mut hasher);
    let hash = format!("{:x}", hasher.finish());
    conn.execute(
        "INSERT INTO captures (timestamp, app_exe, window_title, text_content, content_hash, session_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            entry.timestamp,
            entry.app_exe,
            entry.window_title,
            entry.text_content,
            hash,
            session_id
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn insert_capture_vec(conn: &Connection, id: i64, embedding: &[f32]) -> Result<()> {
    let bytes: &[u8] = bytemuck::cast_slice(embedding);
    conn.execute(
        "INSERT INTO captures_vec(id, embedding) VALUES (?1, ?2)",
        params![id, bytes],
    )?;
    Ok(())
}

pub fn upsert_session_vec(conn: &Connection, id: &str, embedding: &[f32]) -> Result<()> {
    let bytes: &[u8] = bytemuck::cast_slice(embedding);
    conn.execute("DELETE FROM sessions_vec WHERE id = ?1", params![id])?;
    conn.execute(
        "INSERT INTO sessions_vec(id, embedding) VALUES (?1, ?2)",
        params![id, bytes],
    )?;
    Ok(())
}

pub fn insert_context_event(
    conn: &Connection,
    event: &crate::context_engine::ContextEvent,
    source_capture_id: Option<i64>,
) -> Result<i64> {
    ensure_context_event_tables(conn)?;
    let entities_json = serde_json::to_string(&event.entities).unwrap_or_else(|_| "[]".to_string());
    conn.execute(
        "INSERT INTO context_events (
            timestamp, event_type, session_id, app_exe, window_title, summary, entities_json, source_capture_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            &event.timestamp,
            &event.event_type,
            event.session_id.as_deref(),
            &event.app_exe,
            &event.window_title,
            &event.summary,
            entities_json,
            source_capture_id
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn get_session(conn: &Connection, id: &str) -> Result<Option<Session>> {
    let mut stmt = conn.prepare("SELECT * FROM sessions WHERE id = ?1")?;
    let session = stmt
        .query_row(params![id], |row| {
            let labels_str: String = row.get("labels")?;
            let labels: Vec<String> = serde_json::from_str(&labels_str).unwrap_or_default();

            let unconf_str: Option<String> = row.get("unconfirmed_speakers")?;
            let unconfirmed = unconf_str.and_then(|s| serde_json::from_str(&s).ok());

            Ok(Session {
                id: row.get("id")?,
                title: row.get("title")?,
                date: row.get("date")?,
                duration: row.get("duration_secs")?,
                attendees: vec![], // Not in db, we use people now, but for shim keep empty
                meeting_type: row.get("meeting_type")?,
                audio_file: row.get("audio_file")?,
                video_file: row.get("video_file")?,
                has_note: row.get("has_note")?,
                has_transcript: row.get("has_transcript")?,
                transcript: None,
                notes: None,
                is_stared: row.get("is_starred")?,
                labels,
                user_note: row.get("user_note")?,
                unconfirmed_speakers: unconfirmed,
            })
        })
        .optional()?;
    Ok(session)
}

pub fn get_all_sessions(conn: &Connection) -> Result<Vec<Session>> {
    let mut stmt = conn.prepare("SELECT * FROM sessions ORDER BY date DESC")?;
    let session_iter = stmt.query_map([], |row| {
        let labels_str: String = row.get("labels")?;
        let labels: Vec<String> = serde_json::from_str(&labels_str).unwrap_or_default();

        let unconf_str: Option<String> = row.get("unconfirmed_speakers")?;
        let unconfirmed = unconf_str.and_then(|s| serde_json::from_str(&s).ok());

        Ok(Session {
            id: row.get("id")?,
            title: row.get("title")?,
            date: row.get("date")?,
            duration: row.get("duration_secs")?,
            attendees: vec![],
            meeting_type: row.get("meeting_type")?,
            audio_file: row.get("audio_file")?,
            video_file: row.get("video_file")?,
            has_note: row.get("has_note")?,
            has_transcript: row.get("has_transcript")?,
            transcript: None,
            notes: None,
            is_stared: row.get("is_starred")?,
            labels,
            user_note: row.get("user_note")?,
            unconfirmed_speakers: unconfirmed,
        })
    })?;

    let mut sessions = Vec::new();
    for s in session_iter {
        sessions.push(s?);
    }
    Ok(sessions)
}

pub fn delete_session(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
    Ok(())
}

pub fn get_session_notes(conn: &Connection, id: &str) -> Result<Option<String>> {
    let mut stmt = conn.prepare("SELECT notes FROM session_content WHERE session_id = ?1")?;
    stmt.query_row(params![id], |row| row.get(0)).optional()
}

pub fn upsert_person(
    conn: &Connection,
    name: &str,
    first_seen: &str,
    last_seen: &str,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO people (name, first_seen, last_seen) VALUES (?1, ?2, ?3)
         ON CONFLICT(name) DO UPDATE SET last_seen=MAX(last_seen, excluded.last_seen), first_seen=MIN(first_seen, excluded.first_seen)",
        params![name, first_seen, last_seen]
    )?;
    let id: i64 = conn.query_row(
        "SELECT id FROM people WHERE name = ?1",
        params![name],
        |row| row.get(0),
    )?;
    Ok(id)
}

pub fn link_person_session(
    conn: &Connection,
    person_id: i64,
    session_id: &str,
    role: &str,
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO interactions (person_id, session_id, role) VALUES (?1, ?2, ?3)",
        params![person_id, session_id, role],
    )?;
    Ok(())
}

pub fn insert_action_item(
    conn: &Connection,
    session_id: &str,
    person_id: Option<i64>,
    text: &str,
    due_date: Option<&str>,
    created_at: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO action_items (session_id, person_id, text, due_date, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![session_id, person_id, text, due_date, created_at]
    )?;
    Ok(())
}

pub fn update_action_item_status(conn: &Connection, item_id: i64, status: &str) -> Result<()> {
    conn.execute(
        "UPDATE action_items SET status = ?1 WHERE id = ?2",
        params![status, item_id],
    )?;
    Ok(())
}

pub fn update_person_notes(conn: &Connection, person_id: i64, notes: &str) -> Result<()> {
    conn.execute(
        "UPDATE people SET notes = ?1 WHERE id = ?2",
        params![notes, person_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::store::LedgerEntry;

    #[test]
    fn captures_table_has_optional_session_id() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let conn = init_db(&temp_dir.path().to_path_buf()).expect("init db");

        let session_id_column_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('captures') WHERE name = 'session_id'",
                [],
                |row| row.get(0),
            )
            .expect("query captures schema");

        assert_eq!(session_id_column_count, 1);
    }

    #[test]
    fn insert_capture_for_session_persists_session_id() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let conn = init_db(&temp_dir.path().to_path_buf()).expect("init db");
        let entry = LedgerEntry {
            timestamp: "2026-05-15T10:00:00Z".to_string(),
            window_title: "Sprint planning - Teams".to_string(),
            app_exe: "teams.exe".to_string(),
            text_content: "MC-184 onboarding owned by Joe".to_string(),
        };

        let capture_id =
            insert_capture_for_session(&conn, &entry, Some("session-123")).expect("insert capture");
        let stored_session_id: Option<String> = conn
            .query_row(
                "SELECT session_id FROM captures WHERE id = ?1",
                params![capture_id],
                |row| row.get(0),
            )
            .expect("query inserted capture");

        assert_eq!(stored_session_id.as_deref(), Some("session-123"));
    }

    #[test]
    fn insert_context_event_persists_structured_capture_evidence() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let conn = init_db(&temp_dir.path().to_path_buf()).expect("init db");
        let event = crate::context_engine::ContextEvent {
            timestamp: "2026-05-15T10:00:00Z".to_string(),
            event_type: "ticket_viewed".to_string(),
            session_id: Some("session-123".to_string()),
            app_exe: "msedge.exe".to_string(),
            window_title: "Linear - MC-184 Improve onboarding".to_string(),
            summary: "MC-184, Improve onboarding, Assignee Joe".to_string(),
            entities: vec!["MC-184".to_string()],
        };

        let event_id = insert_context_event(&conn, &event, Some(42)).expect("insert event");
        let stored: (String, Option<String>, String, Option<i64>) = conn
            .query_row(
                "SELECT event_type, session_id, entities_json, source_capture_id FROM context_events WHERE id = ?1",
                params![event_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("query inserted context event");

        assert_eq!(stored.0, "ticket_viewed");
        assert_eq!(stored.1.as_deref(), Some("session-123"));
        assert_eq!(stored.2, "[\"MC-184\"]");
        assert_eq!(stored.3, Some(42));
    }

    #[test]
    fn upsert_session_vec_replaces_existing_embedding() {
        let temp_dir = tempfile::tempdir().expect("temp dir");
        let conn = init_db(&temp_dir.path().to_path_buf()).expect("init db");
        let first = vec![0.0_f32; 384];
        let mut second = vec![0.0_f32; 384];
        second[0] = 1.0;

        upsert_session_vec(&conn, "session-123", &first).expect("insert vector");
        upsert_session_vec(&conn, "session-123", &second).expect("replace vector");

        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sessions_vec WHERE id = ?1",
                params!["session-123"],
                |row| row.get(0),
            )
            .expect("query vector count");

        assert_eq!(count, 1);
    }
}
