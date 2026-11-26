use crate::memory::db;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Session {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub date: String,
    #[serde(default, alias = "duration_seconds")]
    pub duration: f32,
    #[serde(default, alias = "tags")]
    pub attendees: Vec<String>,
    #[serde(default, alias = "meeting_type")]
    pub meeting_type: String,
    #[serde(default)]
    pub audio_file: String,
    #[serde(default)]
    pub video_file: String,
    #[serde(default, alias = "has_notes")]
    pub has_note: bool,
    #[serde(default)]
    pub has_transcript: bool,

    #[serde(default)]
    pub transcript: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub is_stared: bool,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub user_note: Option<String>,
    #[serde(default)]
    pub unconfirmed_speakers: Option<std::collections::HashMap<String, String>>,
}

// Deprecated: Acts as a thin wrapper over memory::db to ease migration.
pub struct SessionStore {
    pub conn: Connection,
}

impl SessionStore {
    pub fn new(app_data_dir: PathBuf) -> anyhow::Result<Self> {
        // init_db ensures schema exists and WAL mode is set, fast enough.
        let conn = db::init_db(&app_data_dir)?;
        Ok(Self { conn })
    }

    pub fn get_all(&self) -> anyhow::Result<Vec<Session>> {
        db::get_all_sessions(&self.conn).map_err(|e| anyhow::anyhow!("DB Error: {}", e))
    }

    pub fn get(&self, id: &str) -> anyhow::Result<Option<Session>> {
        db::get_session(&self.conn, id).map_err(|e| anyhow::anyhow!("DB Error: {}", e))
    }

    pub fn insert(&self, session: Session) -> anyhow::Result<()> {
        db::upsert_session(&self.conn, &session)?;
        Ok(())
    }

    pub fn create(&self, id: &str, title: &str, meeting_type: &str) -> anyhow::Result<()> {
        let session = Session {
            id: id.to_string(),
            title: title.to_string(),
            date: chrono::Utc::now().to_rfc3339(),
            duration: 0.0,
            attendees: vec![],
            meeting_type: meeting_type.to_string(),
            audio_file: String::new(),
            video_file: String::new(),
            has_note: false,
            has_transcript: false,
            transcript: None,
            notes: None,
            is_stared: false,
            labels: vec![],
            user_note: None,
            unconfirmed_speakers: None,
        };
        self.insert(session)
    }

    pub fn update(
        &self,
        id: &str,
        title: Option<String>,
        tags: Option<Vec<String>>,
        meeting_type: Option<String>,
        has_note: Option<bool>,
    ) -> anyhow::Result<()> {
        let mut session = self
            .get(id)?
            .ok_or_else(|| anyhow::anyhow!("Session not found"))?;
        if let Some(t) = title {
            session.title = t;
        }
        if let Some(g) = tags {
            session.attendees = g;
        }
        if let Some(mt) = meeting_type {
            session.meeting_type = mt;
        }
        if let Some(n) = has_note {
            session.has_note = n;
        }
        self.insert(session)
    }

    pub fn update_audio(
        &self,
        id: &str,
        audio_file: Option<String>,
        video_file: Option<String>,
        duration: Option<f32>,
    ) -> anyhow::Result<()> {
        let mut session = self
            .get(id)?
            .ok_or_else(|| anyhow::anyhow!("Session not found"))?;
        if let Some(a) = audio_file {
            session.audio_file = a;
        }
        if let Some(v) = video_file {
            session.video_file = v;
        }
        if let Some(d) = duration {
            session.duration = d;
        }
        self.insert(session)
    }

    pub fn update_transcript(
        &self,
        id: &str,
        _transcript_text: &str, // transcript text now lives in session_content in db
    ) -> anyhow::Result<()> {
        let mut session = self
            .get(id)?
            .ok_or_else(|| anyhow::anyhow!("Session not found"))?;
        session.has_transcript = true;
        // transcript_text should be inserted into session_content, but db::upsert_session doesn't do that yet.
        // We'll update the session metadata here.
        // Actual content handling should interact with session_content.
        self.insert(session)?;
        // For backwards compatibility and migration sake, we can insert content into DB here:
        self.conn.execute(
            "INSERT INTO session_content (session_id, transcript) VALUES (?1, ?2) 
             ON CONFLICT(session_id) DO UPDATE SET transcript=excluded.transcript",
            rusqlite::params![id, _transcript_text],
        )?;
        Ok(())
    }

    pub fn update_notes(&self, id: &str, notes_text: &str) -> anyhow::Result<()> {
        let mut session = self
            .get(id)?
            .ok_or_else(|| anyhow::anyhow!("Session not found"))?;
        session.has_note = true;
        self.insert(session)?;
        self.conn.execute(
            "INSERT INTO session_content (session_id, notes) VALUES (?1, ?2) 
             ON CONFLICT(session_id) DO UPDATE SET notes=excluded.notes",
            rusqlite::params![id, notes_text],
        )?;
        Ok(())
    }

    pub fn update_user_note(&self, id: &str, user_note: &str) -> anyhow::Result<()> {
        let mut session = self
            .get(id)?
            .ok_or_else(|| anyhow::anyhow!("Session not found"))?;
        session.user_note = if user_note.trim().is_empty() {
            None
        } else {
            Some(user_note.to_string())
        };
        self.insert(session)
    }

    pub fn update_unconfirmed_speakers(
        &self,
        id: &str,
        mapping: std::collections::HashMap<String, String>,
    ) -> anyhow::Result<()> {
        let mut session = self
            .get(id)?
            .ok_or_else(|| anyhow::anyhow!("Session not found"))?;
        session.unconfirmed_speakers = Some(mapping);
        self.insert(session)
    }

    pub fn clear_unconfirmed_speakers(&self, id: &str) -> anyhow::Result<()> {
        let mut session = self
            .get(id)?
            .ok_or_else(|| anyhow::anyhow!("Session not found"))?;
        session.unconfirmed_speakers = None;
        self.insert(session)
    }

    pub fn delete(&self, id: &str) -> anyhow::Result<()> {
        db::delete_session(&self.conn, id)?;
        Ok(())
    }

    pub fn add_label(&self, id: &str, label: &str) -> anyhow::Result<()> {
        let mut session = self
            .get(id)?
            .ok_or_else(|| anyhow::anyhow!("Session not found"))?;
        if !session.labels.contains(&label.to_string()) {
            session.labels.push(label.to_string());
            self.insert(session)?;
        }
        Ok(())
    }

    pub fn remove_label(&self, id: &str, label: &str) -> anyhow::Result<()> {
        let mut session = self
            .get(id)?
            .ok_or_else(|| anyhow::anyhow!("Session not found"))?;
        session.labels.retain(|l| l != label);
        self.insert(session)
    }

    pub fn get_all_labels(&self) -> anyhow::Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT labels FROM sessions")?;
        let labels_vals: Vec<String> = stmt
            .query_map([], |row| row.get(0))?
            .filter_map(|r| r.ok())
            .collect();

        let mut all_labels: Vec<String> = vec![];
        for l in labels_vals {
            if let Ok(arr) = serde_json::from_str::<Vec<String>>(&l) {
                all_labels.extend(arr);
            }
        }
        all_labels.sort();
        all_labels.dedup();
        Ok(all_labels)
    }
}
