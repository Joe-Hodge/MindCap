use rusqlite::Connection;
use std::fs;
use std::path::PathBuf;

pub fn run_migration(conn: &mut Connection, app_data: &PathBuf) -> anyhow::Result<()> {
    // Check if migration has already been run
    let count: i32 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='migration_status'",
        [],
        |row| row.get(0),
    )?;

    if count > 0 {
        let is_migrated: bool = conn.query_row(
            "SELECT is_migrated FROM migration_status LIMIT 1",
            [],
            |row| row.get(0),
        )?;
        if is_migrated {
            return Ok(());
        }
    } else {
        conn.execute(
            "CREATE TABLE migration_status (is_migrated INTEGER DEFAULT 0)",
            [],
        )?;
        conn.execute("INSERT INTO migration_status (is_migrated) VALUES (0)", [])?;
    }

    log::info!("Starting database migration to Unified Memory Engine...");

    let tx = conn.transaction()?;

    // 1. Migrate sessions.json
    let sessions_file = app_data.join("sessions.json");
    let old_sessions: Vec<crate::session_store::Session> = if sessions_file.exists() {
        if let Ok(file) = fs::File::open(&sessions_file) {
            let reader = std::io::BufReader::new(file);
            serde_json::from_reader(reader).unwrap_or_default()
        } else {
            vec![]
        }
    } else {
        vec![]
    };

    for session in old_sessions {
        crate::memory::db::upsert_session(&tx, &session)?;

        let mut transcript = String::new();
        let mut notes = String::new();

        if let Ok(dir) = crate::storage::recordings_dir(app_data) {
            let transcript_path = dir.join(format!("{}_transcript.txt", session.id));
            if let Ok(t) = fs::read_to_string(&transcript_path) {
                transcript = t;
            }

            let notes_path = dir.join(format!("{}_notes.md", session.id));
            if let Ok(n) = fs::read_to_string(&notes_path) {
                notes = n;
            }
        }

        if !transcript.is_empty() || !notes.is_empty() {
            tx.execute(
                "INSERT INTO session_content (session_id, transcript, notes) VALUES (?1, ?2, ?3)
                 ON CONFLICT(session_id) DO UPDATE SET transcript=excluded.transcript, notes=excluded.notes",
                rusqlite::params![session.id, transcript, notes]
            )?;
        }
    }

    // 2. Migrate ledger data
    if let Ok(ledger_dir) = crate::storage::ledger_dir(app_data) {
        if ledger_dir.exists() {
            if let Ok(entries) = fs::read_dir(ledger_dir) {
                for entry in entries.flatten() {
                    if let Some(ext) = entry.path().extension() {
                        if ext == "jsonl" {
                            use std::io::BufRead;
                            if let Ok(file) = fs::File::open(entry.path()) {
                                let reader = std::io::BufReader::new(file);
                                for line in reader.lines().flatten() {
                                    if let Ok(ledger_entry) =
                                        serde_json::from_str::<crate::ledger::store::LedgerEntry>(
                                            &line,
                                        )
                                    {
                                        // use string length + first few chars as a pseudo hash just to fill the NOT NULL field.
                                        let hash = format!(
                                            "{}-{}",
                                            ledger_entry.text_content.len(),
                                            &ledger_entry
                                                .text_content
                                                .chars()
                                                .take(10)
                                                .collect::<String>()
                                        );
                                        let _ = tx.execute(
                                            "INSERT INTO captures (timestamp, app_exe, window_title, text_content, content_hash)
                                             VALUES (?1, ?2, ?3, ?4, ?5)",
                                            rusqlite::params![
                                                ledger_entry.timestamp,
                                                ledger_entry.app_exe,
                                                ledger_entry.window_title,
                                                ledger_entry.text_content,
                                                hash
                                            ]
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    tx.execute("UPDATE migration_status SET is_migrated = 1", [])?;
    tx.commit()?;

    // Backup
    let backup_dir = app_data.join("backup");
    let _ = fs::create_dir_all(&backup_dir);
    let sessions_file = app_data.join("sessions.json");
    if sessions_file.exists() {
        let _ = fs::copy(&sessions_file, backup_dir.join("sessions.json.bak"));
        // Remove or rename original to prevent confusing legacy store
        let _ = fs::rename(&sessions_file, backup_dir.join("sessions.json.migrated"));
    }

    log::info!("Database migration completed successfully.");
    Ok(())
}
