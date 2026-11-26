use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;

use chrono::Local;

use super::tokenizer::TokenizeResult;
use crate::storage;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct LedgerEntry {
    pub timestamp: String,
    pub window_title: String,
    pub app_exe: String,
    pub text_content: String,
}

impl LedgerEntry {
    pub fn from_tokenize_result(result: TokenizeResult) -> Self {
        let mut text_parts = Vec::new();
        for token in result.tokens {
            let t = token.text.trim();
            if !t.is_empty() && !text_parts.contains(&t.to_string()) {
                text_parts.push(t.to_string());
            }
        }

        Self {
            timestamp: Local::now().to_rfc3339(),
            window_title: result.window_title,
            app_exe: result.app_exe,
            text_content: text_parts.join(" | "),
        }
    }
}

pub async fn search(app_data: PathBuf, keyword_query: String) -> anyhow::Result<Vec<LedgerEntry>> {
    let keywords: Vec<String> = keyword_query
        .to_lowercase()
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();

    if keywords.is_empty() {
        return Ok(Vec::new());
    }

    let results = tokio::task::spawn_blocking(move || {
        let db_path = app_data.join("mindcap.db");
        if db_path.exists() {
            let conn = rusqlite::Connection::open(db_path)?;
            let mut stmt = conn.prepare(
                "SELECT timestamp, window_title, app_exe, text_content FROM captures ORDER BY timestamp DESC LIMIT 500"
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(LedgerEntry {
                    timestamp: row.get(0)?,
                    window_title: row.get(1)?,
                    app_exe: row.get(2)?,
                    text_content: row.get(3)?,
                })
            })?;

            let mut db_results = Vec::new();
            for row in rows.flatten() {
                let title_lower = row.window_title.to_lowercase();
                let content_lower = row.text_content.to_lowercase();
                if keywords.iter().any(|kw| title_lower.contains(kw) || content_lower.contains(kw)) {
                    db_results.push(row);
                }
                if db_results.len() >= 5 {
                    return Ok(db_results);
                }
            }
            if !db_results.is_empty() {
                return Ok(db_results);
            }
        }

        let dir = storage::ledger_dir(&app_data)?;
        if !dir.exists() {
            return Ok(Vec::new());
        }

        let mut results = Vec::new();
        let entries = std::fs::read_dir(dir)?;

        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }

            if let Ok(file) = std::fs::File::open(&path) {
                let reader = BufReader::new(file);
                for line in reader.lines().flatten() {
                    if let Ok(ledger_entry) = serde_json::from_str::<LedgerEntry>(&line) {
                        let title_lower = ledger_entry.window_title.to_lowercase();
                        let content_lower = ledger_entry.text_content.to_lowercase();

                        let matches = keywords.iter().any(|kw| {
                            title_lower.contains(kw) || content_lower.contains(kw)
                        });

                        if matches {
                            results.push(ledger_entry);
                        }
                    }
                }
            }
        }

        Ok::<Vec<LedgerEntry>, anyhow::Error>(results)
    }).await??;

    Ok(results)
}

pub async fn clear_all(app_data: PathBuf) -> anyhow::Result<()> {
    tokio::task::spawn_blocking(move || {
        let dir = storage::ledger_dir(&app_data)?;
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
            std::fs::create_dir_all(&dir)?;
        }
        Ok::<(), anyhow::Error>(())
    })
    .await??;

    Ok(())
}
