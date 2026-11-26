// journal_store.rs — Daily Canvas persistence layer
//
// Each day gets its own JSON file: %APPDATA%/MindCap/journal/2026-04-02.json
// Files follow the Editor.js output schema: { time, version, blocks: [...] }
// All writes are atomic: write to .tmp, then rename.

use anyhow::{Context, Result};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// Lightweight metadata for the calendar sidebar
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct JournalDateEntry {
    pub date: String,
    pub block_count: usize,
    pub has_transcript: bool,
}

/// Returns the journal directory, creating it if needed
pub fn journal_dir(app_data: &Path) -> Result<PathBuf> {
    let dir = app_data.join("journal");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Path to a specific day's journal file
fn journal_path(app_data: &Path, date: &str) -> Result<PathBuf> {
    let dir = journal_dir(app_data)?;
    Ok(dir.join(format!("{}.json", date)))
}

/// Generate a 10-character alphanumeric ID compatible with Editor.js block IDs
pub fn generate_editor_id() -> String {
    let mut rng = rand::thread_rng();
    (0..10)
        .map(|_| {
            let idx = rng.gen_range(0..36);
            if idx < 10 {
                (b'0' + idx) as char
            } else {
                (b'a' + idx - 10) as char
            }
        })
        .collect()
}

/// Creates an empty journal scaffold for a new day
fn empty_scaffold(date: &str) -> serde_json::Value {
    // Format date for a human-readable header
    let header_text = if let Ok(parsed) = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") {
        parsed.format("%A, %B %-d").to_string()
    } else {
        date.to_string()
    };

    serde_json::json!({
        "time": chrono::Utc::now().timestamp_millis(),
        "version": "2.28.0",
        "blocks": [
            {
                "id": generate_editor_id(),
                "type": "header",
                "data": {
                    "text": header_text,
                    "level": 2
                }
            }
        ]
    })
}

/// Read a journal for a specific date. Returns empty scaffold if file doesn't exist.
pub fn get_journal(app_data: &Path, date: &str) -> Result<serde_json::Value> {
    let path = journal_path(app_data, date)?;

    if !path.exists() {
        return Ok(empty_scaffold(date));
    }

    let content =
        fs::read_to_string(&path).with_context(|| format!("Failed to read journal {}", date))?;

    if content.trim().is_empty() {
        return Ok(empty_scaffold(date));
    }

    let data: serde_json::Value = serde_json::from_str(&content)
        .with_context(|| format!("Failed to parse journal JSON for {}", date))?;

    Ok(data)
}

/// Save a journal for a specific date using atomic write (temp + rename)
pub fn save_journal(app_data: &Path, date: &str, data: &serde_json::Value) -> Result<()> {
    let path = journal_path(app_data, date)?;
    let tmp_path = path.with_extension("json.tmp");

    // Write to temp file first
    let file = File::create(&tmp_path)
        .with_context(|| format!("Failed to create temp journal file for {}", date))?;
    let mut writer = BufWriter::new(file);
    serde_json::to_writer_pretty(&mut writer, data)
        .with_context(|| format!("Failed to serialize journal for {}", date))?;
    writer.flush()?;
    drop(writer);

    // Atomic rename
    fs::rename(&tmp_path, &path)
        .with_context(|| format!("Failed to rename temp journal file for {}", date))?;

    log::info!("Journal saved: {}", date);
    Ok(())
}

/// Append a block to a specific date's journal. Creates the journal if it doesn't exist.
/// Ensures the block has a valid `id` field.
pub fn append_block(app_data: &Path, date: &str, mut block: serde_json::Value) -> Result<()> {
    let mut journal = get_journal(app_data, date)?;

    // Ensure block has an id
    if block.get("id").is_none() || block["id"].as_str().is_none_or(|s| s.is_empty()) {
        block["id"] = serde_json::Value::String(generate_editor_id());
    }

    // Append to the blocks array
    if let Some(blocks) = journal.get_mut("blocks").and_then(|b| b.as_array_mut()) {
        blocks.push(block);
    } else {
        // Shouldn't happen with a valid scaffold, but handle gracefully
        journal["blocks"] = serde_json::json!([block]);
    }

    // Update timestamp
    journal["time"] = serde_json::json!(chrono::Utc::now().timestamp_millis());

    save_journal(app_data, date, &journal)?;
    Ok(())
}

/// List all journal dates that have files, sorted descending (newest first).
/// Returns metadata for each date for the calendar sidebar.
pub fn list_journal_dates(app_data: &Path) -> Result<Vec<JournalDateEntry>> {
    let dir = journal_dir(app_data)?;
    let mut entries = Vec::new();

    if let Ok(read_dir) = fs::read_dir(&dir) {
        for entry in read_dir.flatten() {
            let file_name = entry.file_name();
            let name = file_name.to_string_lossy();

            // Only process .json files that look like dates
            if name.ends_with(".json") && !name.ends_with(".json.tmp") {
                let date = name.trim_end_matches(".json").to_string();

                // Validate date format (YYYY-MM-DD)
                if chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").is_ok() {
                    // Quick scan of the file to count blocks and check for transcripts
                    let (block_count, has_transcript) =
                        if let Ok(content) = fs::read_to_string(entry.path()) {
                            if let Ok(data) = serde_json::from_str::<serde_json::Value>(&content) {
                                let blocks = data
                                    .get("blocks")
                                    .and_then(|b| b.as_array())
                                    .map_or(0, |a| a.len());
                                let has_tx = data
                                    .get("blocks")
                                    .and_then(|b| b.as_array())
                                    .is_some_and(|arr| {
                                        arr.iter().any(|b| {
                                            b.get("type").and_then(|t| t.as_str())
                                                == Some("transcript")
                                        })
                                    });
                                (blocks, has_tx)
                            } else {
                                (0, false)
                            }
                        } else {
                            (0, false)
                        };

                    entries.push(JournalDateEntry {
                        date,
                        block_count,
                        has_transcript,
                    });
                }
            }
        }
    }

    // Sort descending by date
    entries.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(entries)
}

/// Get today's date string in YYYY-MM-DD format (local timezone)
pub fn today_str() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_editor_id_generation() {
        let id = generate_editor_id();
        assert_eq!(id.len(), 10);
        assert!(id.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn test_empty_scaffold() {
        let scaffold = empty_scaffold("2026-04-02");
        let blocks = scaffold["blocks"].as_array().unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0]["type"], "header");
        assert!(blocks[0]["data"]["text"]
            .as_str()
            .unwrap()
            .contains("April"));
    }

    #[test]
    fn test_get_journal_creates_scaffold() {
        let dir = tempdir().unwrap();
        let journal = get_journal(dir.path(), "2026-04-02").unwrap();
        assert!(!journal["blocks"].as_array().unwrap().is_empty());
    }

    #[test]
    fn test_save_and_load_journal() {
        let dir = tempdir().unwrap();
        let data = serde_json::json!({
            "time": 1000,
            "version": "2.28.0",
            "blocks": [
                { "id": "abc1234567", "type": "paragraph", "data": { "text": "Hello journal" } }
            ]
        });

        save_journal(dir.path(), "2026-04-02", &data).unwrap();
        let loaded = get_journal(dir.path(), "2026-04-02").unwrap();
        assert_eq!(loaded["blocks"][0]["data"]["text"], "Hello journal");
    }

    #[test]
    fn test_append_block() {
        let dir = tempdir().unwrap();

        // Start with default scaffold
        let _ = get_journal(dir.path(), "2026-04-02").unwrap();

        // Append a paragraph block
        let block = serde_json::json!({
            "type": "paragraph",
            "data": { "text": "Appended note" }
        });
        append_block(dir.path(), "2026-04-02", block).unwrap();

        let loaded = get_journal(dir.path(), "2026-04-02").unwrap();
        let blocks = loaded["blocks"].as_array().unwrap();
        // Should have header + paragraph
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[1]["type"], "paragraph");
        // Should have auto-generated an id
        assert!(blocks[1]["id"].as_str().unwrap().len() == 10);
    }

    #[test]
    fn test_list_journal_dates() {
        let dir = tempdir().unwrap();

        let data = empty_scaffold("2026-04-01");
        save_journal(dir.path(), "2026-04-01", &data).unwrap();

        let data2 = empty_scaffold("2026-04-02");
        save_journal(dir.path(), "2026-04-02", &data2).unwrap();

        let dates = list_journal_dates(dir.path()).unwrap();
        assert_eq!(dates.len(), 2);
        // Newest first
        assert_eq!(dates[0].date, "2026-04-02");
        assert_eq!(dates[1].date, "2026-04-01");
    }

    #[test]
    fn test_atomic_write_no_corruption() {
        let dir = tempdir().unwrap();
        let data = empty_scaffold("2026-04-02");
        save_journal(dir.path(), "2026-04-02", &data).unwrap();

        // Verify no .tmp file lingering
        let tmp = dir.path().join("journal").join("2026-04-02.json.tmp");
        assert!(!tmp.exists());

        // Verify actual file exists
        let real = dir.path().join("journal").join("2026-04-02.json");
        assert!(real.exists());
    }
}
