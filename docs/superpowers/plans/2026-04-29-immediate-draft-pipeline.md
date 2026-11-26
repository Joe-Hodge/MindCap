# Immediate Draft Pipeline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make a stopped recording immediately useful by saving the live ASR transcript as a draft before the retro quality pass finishes.

**Architecture:** Add transcript-version storage helpers for live draft and quality transcript files while preserving the existing active transcript path. On recording stop, persist the accumulated live transcript as both the live draft and current active transcript, then let retro ASR overwrite the active transcript only when the quality pass succeeds. `get_session_detail` exposes `is_live_draft` so the existing frontend draft UI becomes active.

**Tech Stack:** Rust/Tauri v2 backend, existing SQLite-backed `SessionStore`, existing file-based transcript artifacts, vanilla JS frontend already checking `data.is_live_draft`.

---

### Task 1: Transcript Version Storage Helpers

**Files:**
- Modify: `src-tauri/src/storage.rs`

- [ ] **Step 1: Add failing storage tests**

Append these tests to `src-tauri/src/storage.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcript_variant_paths_are_distinct() {
        let dir = tempfile::tempdir().expect("tempdir");
        let app_data = dir.path();

        assert_ne!(
            transcript_path(app_data, "s1"),
            live_draft_transcript_path(app_data, "s1")
        );
        assert_ne!(
            transcript_path(app_data, "s1"),
            quality_transcript_path(app_data, "s1")
        );
        assert_ne!(
            live_draft_transcript_path(app_data, "s1"),
            quality_transcript_path(app_data, "s1")
        );
    }

    #[test]
    fn write_and_read_live_draft_transcript() {
        let dir = tempfile::tempdir().expect("tempdir");
        let app_data = dir.path();

        write_live_draft_transcript(app_data, "s1", "Speaker: draft").expect("write draft");

        assert_eq!(read_live_draft_transcript(app_data, "s1"), "Speaker: draft");
        assert_eq!(read_transcript(app_data, "s1"), "");
    }

    #[test]
    fn write_and_read_quality_transcript() {
        let dir = tempfile::tempdir().expect("tempdir");
        let app_data = dir.path();

        write_quality_transcript(app_data, "s1", "Speaker: quality").expect("write quality");

        assert_eq!(read_quality_transcript(app_data, "s1"), "Speaker: quality");
        assert_eq!(read_transcript(app_data, "s1"), "");
    }
}
```

- [ ] **Step 2: Run tests and verify failure**

Run:

```powershell
cargo test --bin mindcap storage::tests -j 4
```

Expected: compile failure because `live_draft_transcript_path`, `quality_transcript_path`, `write_live_draft_transcript`, `read_live_draft_transcript`, `write_quality_transcript`, and `read_quality_transcript` do not exist yet.

- [ ] **Step 3: Implement storage helpers**

Add these functions beside the existing transcript helpers in `src-tauri/src/storage.rs`:

```rust
pub fn live_draft_transcript_path(app_data: &Path, session_id: &str) -> PathBuf {
    app_data
        .join("recordings")
        .join(format!("{}_transcript.live.txt", session_id))
}

pub fn quality_transcript_path(app_data: &Path, session_id: &str) -> PathBuf {
    app_data
        .join("recordings")
        .join(format!("{}_transcript.quality.txt", session_id))
}

pub fn write_live_draft_transcript(app_data: &Path, session_id: &str, transcript: &str) -> Result<()> {
    let path = live_draft_transcript_path(app_data, session_id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, transcript)?;
    Ok(())
}

pub fn read_live_draft_transcript(app_data: &Path, session_id: &str) -> String {
    fs::read_to_string(live_draft_transcript_path(app_data, session_id)).unwrap_or_default()
}

pub fn write_quality_transcript(app_data: &Path, session_id: &str, transcript: &str) -> Result<()> {
    let path = quality_transcript_path(app_data, session_id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, transcript)?;
    Ok(())
}

pub fn read_quality_transcript(app_data: &Path, session_id: &str) -> String {
    fs::read_to_string(quality_transcript_path(app_data, session_id)).unwrap_or_default()
}
```

Also update `delete_session_artifacts` to remove both new transcript variant files.

- [ ] **Step 4: Run storage tests**

Run:

```powershell
cargo test --bin mindcap storage::tests -j 4
```

Expected: all storage tests pass.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/storage.rs
git commit -m "feat: add transcript version artifacts"
```

### Task 2: Backend Draft Detail Contract

**Files:**
- Modify: `src-tauri/src/commands.rs`

- [ ] **Step 1: Add `is_live_draft` to session detail**

Change `SessionDetail` to:

```rust
#[derive(serde::Serialize)]
pub struct SessionDetail {
    pub session: Option<Session>,
    pub transcript: String,
    pub notes: String,
    pub is_live_draft: bool,
}
```

- [ ] **Step 2: Update `get_session_detail` transcript selection**

Replace transcript selection with:

```rust
let quality_transcript = storage::read_quality_transcript(&app_data, &id);
let active_transcript = storage::read_transcript(&app_data, &id);
let live_draft_transcript = storage::read_live_draft_transcript(&app_data, &id);

let (transcript, is_live_draft) = if !quality_transcript.is_empty() {
    (quality_transcript, false)
} else if !active_transcript.is_empty() {
    let active_is_draft = !live_draft_transcript.is_empty() && active_transcript == live_draft_transcript;
    (active_transcript, active_is_draft)
} else if !live_draft_transcript.is_empty() {
    (live_draft_transcript, true)
} else if let Some(ref s) = session {
    (s.transcript.clone().unwrap_or_default(), false)
} else {
    (String::new(), false)
};
```

Return:

```rust
Ok(SessionDetail { session, transcript, notes, is_live_draft })
```

- [ ] **Step 3: Run Rust check**

Run:

```powershell
cargo check --bin mindcap -j 4
```

Expected: compile succeeds.

- [ ] **Step 4: Commit**

```powershell
git add src-tauri/src/commands.rs
git commit -m "feat: expose live draft transcript state"
```

### Task 3: Save Live Draft On Stop

**Files:**
- Modify: `src-tauri/src/commands.rs`

- [ ] **Step 1: Add helper and tests for accumulated live transcript formatting**

Add near the existing title helpers:

```rust
fn accumulated_transcript_text(segments: &[String]) -> String {
    segments
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}
```

Add tests to `commands::tests`:

```rust
#[test]
fn test_accumulated_transcript_text_filters_empty_segments() {
    let segments = vec![
        "Speaker: first".to_string(),
        "  ".to_string(),
        "Me: second  ".to_string(),
    ];

    assert_eq!(
        accumulated_transcript_text(&segments),
        "Speaker: first\n\nMe: second"
    );
}
```

- [ ] **Step 2: Run helper test**

Run:

```powershell
cargo test --bin mindcap commands::tests::test_accumulated_transcript_text_filters_empty_segments -j 4
```

Expected: test passes after helper exists.

- [ ] **Step 3: Persist draft before `recording-stopped` event**

In `stop_recording`, after the live STT handle is awaited and before emitting `recording-stopped`, add:

```rust
let live_draft_transcript = {
    let acc = state.accumulated_transcript.lock().await;
    accumulated_transcript_text(&acc)
};
```

Inside the existing `if let Some(ref sid) = session_id` block, before `app.emit("recording-stopped", ...)`, add:

```rust
let draft_ready = !live_draft_transcript.is_empty();
if draft_ready {
    if let Err(e) = storage::write_live_draft_transcript(&app_data, sid, &live_draft_transcript) {
        log::error!("Failed to write live draft transcript for {}: {}", sid, e);
    }
    if let Err(e) = storage::write_transcript(&app_data, sid, &live_draft_transcript) {
        log::error!("Failed to write active draft transcript for {}: {}", sid, e);
    }
    if let Err(e) = store.update_transcript(sid, &live_draft_transcript) {
        log::error!("Failed to mark live draft transcript for {}: {}", sid, e);
    }
    let _ = app.emit("transcription-progress", serde_json::json!({
        "stage": "draft_ready",
        "percent": 5,
        "message": "Draft transcript ready",
        "session_id": sid
    }));
}
```

Add `draft_ready` to the `recording-stopped` payload:

```rust
"draft_ready": draft_ready
```

- [ ] **Step 4: Persist quality variant when retro ASR succeeds**

In both automatic post-stop retro flow and manual `retro_transcribe`, before `storage::write_transcript`, call:

```rust
if let Err(e) = storage::write_quality_transcript(&app_data, &session_id, &transcript_text) {
    log::error!("Failed to write quality transcript file: {}", e);
}
```

- [ ] **Step 5: Run targeted tests and check**

Run:

```powershell
cargo test --bin mindcap commands::tests::test_accumulated_transcript_text_filters_empty_segments -j 4
cargo test --bin mindcap storage::tests -j 4
cargo check --bin mindcap -j 4
```

Expected: tests and check pass.

- [ ] **Step 6: Commit**

```powershell
git add src-tauri/src/commands.rs
git commit -m "feat: save live transcript draft on stop"
```

### Task 4: Frontend Draft Status Polish

**Files:**
- Modify: `src/js/live.js`
- Modify: `src/js/api.js`

- [ ] **Step 1: Preserve draft-ready status**

In `src/js/api.js`, update the `transcription-progress` listener to keep the payload as-is. The current assignment already does this:

```js
lastTranscriptionProgress = event.payload;
```

No code change is needed unless the shape is normalized elsewhere.

- [ ] **Step 2: Adjust recording stopped UI copy**

In `src/js/live.js`, keep adding the session to `window.__isTranscribing`, but rely on `openSession` to render the draft when available. If `event.payload.draft_ready` is true, show a toast:

```js
if (event.payload && event.payload.draft_ready) {
  showToast("Draft transcript ready. Improving quality in the background.");
}
```

Place this inside the existing `recording-stopped` listener after `session_id` is normalized.

- [ ] **Step 3: Run JS syntax checks**

Run:

```powershell
node --check src/js/api.js
node --check src/js/live.js
node --check src/js/sessions.js
```

Expected: all checks pass.

- [ ] **Step 4: Commit**

```powershell
git add src/js/api.js src/js/live.js
git commit -m "feat: show immediate draft readiness"
```

### Task 5: Final Verification

**Files:**
- No new files.

- [ ] **Step 1: Run backend tests**

Run:

```powershell
cargo test --bin mindcap -j 4
```

Expected: all tests pass.

- [ ] **Step 2: Run backend check**

Run:

```powershell
cargo check --bin mindcap -j 4
```

Expected: check passes with only existing warnings.

- [ ] **Step 3: Run frontend syntax checks**

Run:

```powershell
node --check src/js/api.js
node --check src/js/live.js
node --check src/js/sessions.js
node --check src/js/main.js
node --check src/js/ui.js
```

Expected: all checks pass.

- [ ] **Step 4: Commit plan**

```powershell
git add docs/superpowers/plans/2026-04-29-immediate-draft-pipeline.md
git commit -m "docs: plan immediate draft pipeline"
```
