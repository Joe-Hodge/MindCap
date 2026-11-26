use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;
use tauri::AppHandle;
use tauri::Manager;

use crate::AppState;

fn is_desktop_available() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::StationsAndDesktops::OpenInputDesktop;

    unsafe {
        let desk = OpenInputDesktop(0, 0, 0x0001);
        if desk.is_null() {
            false
        } else {
            CloseHandle(desk);
            true
        }
    }
}

pub fn start_ledger_poller(app: AppHandle, interval_secs: u64) {
    let app_for_handle = app.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(interval_secs));
        let mut last_hash: u64 = 0;
        let mut reported_disabled = false;
        log::info!("Ledger poller started with {}s interval", interval_secs);

        loop {
            interval.tick().await;

            let enabled = {
                let state = app.state::<AppState>();
                let guard = state.ledger_enabled.lock().await;
                *guard
            };

            if !enabled {
                if !reported_disabled {
                    log::info!("Ledger poller idle: disabled in settings");
                    reported_disabled = true;
                }
                continue;
            }
            reported_disabled = false;

            if !is_desktop_available() {
                log::debug!("Ledger poller skipped: input desktop unavailable");
                continue;
            }

            match capture_foreground_once(&app, Some(&mut last_hash)).await {
                Ok(Some(entry)) => {
                    log::info!("Ledger captured [{}] {}", entry.app_exe, entry.window_title)
                }
                Ok(None) => {}
                Err(e) => {
                    log::warn!("Poller skipped iteration due to tokenizer error: {}", e);
                }
            }
        }
    });

    tauri::async_runtime::spawn(async move {
        let state = app_for_handle.state::<AppState>();
        let mut h = state.ledger_handle.lock().await;
        *h = Some(handle);
    });
}

pub fn start_meeting_context_poller(
    app: AppHandle,
    session_id: String,
    interval_secs: u64,
) -> tauri::async_runtime::JoinHandle<()> {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(interval_secs));
        let mut last_hash: u64 = 0;
        log::info!(
            "Meeting context poller started for session {} with {}s interval",
            session_id,
            interval_secs
        );

        loop {
            interval.tick().await;

            if !is_desktop_available() {
                log::debug!("Meeting context skipped: input desktop unavailable");
                continue;
            }

            match capture_foreground_once_for_session(&app, &session_id, Some(&mut last_hash)).await
            {
                Ok(Some(entry)) => {
                    log::info!(
                        "Meeting context captured for {} [{}] {}",
                        session_id,
                        entry.app_exe,
                        entry.window_title
                    );
                }
                Ok(None) => {}
                Err(e) => {
                    log::warn!("Meeting context skipped due to tokenizer error: {}", e);
                }
            }
        }
    })
}

pub async fn capture_foreground_once(
    app: &AppHandle,
    last_hash: Option<&mut u64>,
) -> anyhow::Result<Option<super::store::LedgerEntry>> {
    capture_foreground_once_inner(app, last_hash, None).await
}

pub async fn capture_foreground_once_for_session(
    app: &AppHandle,
    session_id: &str,
    last_hash: Option<&mut u64>,
) -> anyhow::Result<Option<super::store::LedgerEntry>> {
    capture_foreground_once_inner(app, last_hash, Some(session_id)).await
}

async fn capture_foreground_once_inner(
    app: &AppHandle,
    last_hash: Option<&mut u64>,
    session_id: Option<&str>,
) -> anyhow::Result<Option<super::store::LedgerEntry>> {
    // Demo Mode shows only the seeded synthetic events; never read the real desktop.
    if crate::demo::is_demo_mode() || !is_desktop_available() {
        return Ok(None);
    }

    let result = super::tokenizer::tokenize_foreground().await?;
    if result.tokens.is_empty() {
        return Ok(None);
    }

    let mut hasher = DefaultHasher::new();
    result.window_title.hash(&mut hasher);
    result.app_exe.hash(&mut hasher);
    for t in &result.tokens {
        t.text.hash(&mut hasher);
        t.bounds.hash(&mut hasher);
    }

    let current_hash = hasher.finish();
    if let Some(last_hash) = last_hash {
        if current_hash == *last_hash {
            return Ok(None);
        }
        *last_hash = current_hash;
    }

    let app_data = crate::storage::app_data_dir()?;
    let entry = super::store::LedgerEntry::from_tokenize_result(result);
    let conn = rusqlite::Connection::open(app_data.join("mindcap.db"))?;
    crate::memory::db::ensure_capture_tables(&conn)?;

    let rowid = crate::memory::db::insert_capture_for_session(&conn, &entry, session_id)?;
    if let Some(context_event) =
        crate::context_engine::normalize_capture_event_opt(&entry, session_id)
    {
        if let Err(e) = crate::memory::db::insert_context_event(&conn, &context_event, Some(rowid))
        {
            log::warn!("Failed to insert structured context event: {}", e);
        }
    }

    let arc_embedder = app.state::<AppState>().semantic_embedder.clone();
    let mut embedder_guard = arc_embedder.lock().await;
    if let Some(ref mut embedder) = *embedder_guard {
        match embedder.embed(&entry.text_content) {
            Ok(embeds) => {
                if let Err(e) = crate::memory::db::insert_capture_vec(&conn, rowid, &embeds) {
                    log::error!(
                        "Failed to insert vector for ledger capture {}: {}",
                        rowid,
                        e
                    );
                }
            }
            Err(e) => log::warn!("Embedder failed to encode ledger text content: {}", e),
        }
    }

    Ok(Some(entry))
}
