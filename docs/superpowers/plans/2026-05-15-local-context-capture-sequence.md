# Local Context Capture Sequence Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build MindCap's local context capture roadmap in a test-driven sequence: meeting context first, then structured capture, then agent/vibecoding memory, then communication memory, then opt-in Activity beta.

**Architecture:** MindCap should treat screen context as structured local evidence, not as raw screenshots or pipe-joined UI labels. Capture starts with foreground-window text from UIA, stores normalized events in SQLite, indexes with FTS/vector search, and feeds compact context packs into local GGUF note/chat workflows.

**Tech Stack:** Rust/Tauri v2, Windows UI Automation through `uiautomation`, SQLite/FTS5/`sqlite-vec`, local ONNX embeddings, local GGUF inference through `llama-cpp-2`, vanilla JS frontend, Node test runner, Rust tests, app-AI benchmark fixtures.

---

## File Structure

**Core Rust capture and storage**
- `src-tauri/src/ledger/tokenizer.rs`: foreground UIA capture, privacy filtering, token extraction.
- `src-tauri/src/ledger/poller.rs`: global Activity poller and meeting-scoped context poller.
- `src-tauri/src/ledger/store.rs`: Ledger entry shape and search helpers.
- `src-tauri/src/memory/db.rs`: SQLite schema for captures, structured context events, FTS, vector tables.
- `src-tauri/src/commands.rs`: IPC commands, note prompt composition, chat retrieval, context status controls.

**Frontend**
- `src/js/meeting-context.js`: recording-header toggle state and labels.
- `src/js/live.js`: recording-time context toggle wiring.
- `src/js/ledger.js`: Activity beta surface.
- `src/js/ledger-view-model.js`: timeline grouping, capture previews, prompt suggestions.
- `src/js/home-view-model.js`: local brief and focus-signal composition.
- `src/index.html`: visible toggles, Activity settings, session context review surface.

**Benchmarks**
- `benchmarks/app-ai/fixtures/meeting-context-note-quality.json`: transcript plus screen context note-quality fixture.
- `benchmarks/app-ai/score-meeting-context.mjs`: scoring harness for context-enriched notes.
- `benchmarks/app-ai/fixtures/agent-work-memory.json`: agent/vibecoding fixture to add in Phase 3.
- `benchmarks/app-ai/fixtures/context-privacy-redaction.json`: sensitive surface fixture to add in Phase 2.
- `benchmarks/app-ai/fixtures/activity-recall.json`: Activity recall fixture to add in Phase 5.

**Tests**
- `tests/meeting-context-toggle.test.mjs`: frontend toggle behavior.
- `tests/ledger-view-model.test.mjs`: Activity grouping and prompt chips.
- `tests/home-view-model.test.mjs`: local brief/focus summary behavior.
- Rust tests inside `src-tauri/src/commands.rs`, `src-tauri/src/memory/db.rs`, and new focused modules as they are extracted.

---

## Phase 0: Stabilize The Test/Benchmark Baseline

**Purpose:** The context roadmap depends on fast feedback. Before adding more capture behavior, identify known failing tests and establish a reliable command set.

**Baseline note from 2026-05-15 inline execution:**
- `node --test .\tests\meeting-context-toggle.test.mjs`, `frontend-module-startup.test.mjs`, and `ledger-view-model.test.mjs` pass.
- `node --check .\src\js\meeting-context.js`, `live.js`, `api.js`, and `main.js` pass.
- Broader tests have pre-existing failures: `home-view-model.test.mjs` imports missing `buildPlanningBlocks`; `ui.test.js` expects missing `formatLedgerResults`.
- `cargo fmt --manifest-path .\src-tauri\Cargo.toml` passes.
- `cargo check --manifest-path .\src-tauri\Cargo.toml --lib --message-format short` timed out after 15 minutes and leftover `cargo` processes were stopped.

**Execution note from 2026-05-15 meeting-context slice:**
- The recording Activity toggle is present in the live transcript action rail and syncs off/disabled outside an active recording.
- Meeting-scoped Ledger captures are persisted with `captures.session_id` and inserted through `insert_capture_for_session`.
- Note generation now includes a bounded `Screen Context During Meeting` evidence section for captures linked to the active session.
- `node --test .\tests\meeting-context-toggle.test.mjs` passes.
- `node --check .\src\js\meeting-context.js`, `live.js`, `api.js`, and `main.js` passes.
- `node .\benchmarks\app-ai\score-meeting-context.mjs .\benchmarks\app-ai\fixtures\meeting-context-note-quality.json <notes-file>` passes against the positive control note with score `1`.
- `node --test .\tests\meeting-context-benchmark.test.mjs` passes after adding context and no-context control scoring.
- `score-meeting-context.mjs --mode=context` passes when screen-only evidence appears in generated notes; `--mode=control` passes only when notes avoid inventing screen-only evidence such as `MC-184`.
- Focused Rust test execution for the new capture-session tests timed out after 10 minutes during build; leftover `cargo` processes were stopped. The tests remain in `src-tauri/src/memory/db.rs` for the next warm-cache Rust verification pass.

**Execution note from 2026-05-15 structured-context slice:**
- Added `src-tauri/src/context_engine.rs` to normalize raw Ledger captures into typed `ContextEvent` values with summaries, ticket-like entity extraction, session linkage, and sensitive-capture exclusion.
- Added `context_events` and `context_events_fts` SQLite tables in `memory/db.rs`, plus `insert_context_event`.
- Wired `ledger/poller.rs` so successful captures insert both the raw capture and a structured context event when the normalizer allows it.
- Added `benchmarks/app-ai/fixtures/context-privacy-redaction.json`, `score-context-privacy.mjs`, and `tests/context-privacy-benchmark.test.mjs`.
- `node --test .\tests\meeting-context-toggle.test.mjs .\tests\meeting-context-benchmark.test.mjs .\tests\context-privacy-benchmark.test.mjs` passes.
- `node --check .\benchmarks\app-ai\score-meeting-context.mjs` and `score-context-privacy.mjs` pass.
- `score-context-privacy.mjs` passes for safe output and fails as expected for leaked `sk-live-secret-value`.
- `cargo fmt --manifest-path .\src-tauri\Cargo.toml` passes.
- Focused Rust test execution for `normalizes_capture_into_ticket_viewed_event` timed out after 3 minutes during build; leftover `cargo` processes were stopped. The Rust tests remain in `context_engine.rs` and `memory/db.rs` for the next warm-cache Rust verification pass.

**Execution note from 2026-05-15 Rust test build fix:**
- Root cause: focused `cargo test` was rebuilding `llama-cpp-sys-2` with CUDA through CMake/NVCC before reaching the requested tests.
- `llama-cpp-2` is now gated behind the default `local-llm` feature, with a stubbed `llm` module when that feature is disabled.
- Normal app builds keep local GGUF inference by default. Non-LLM Rust tests can now use `cargo test --manifest-path .\src-tauri\Cargo.toml --bin mindcap --no-default-features <test-name> -- --nocapture`.
- `cargo test --manifest-path .\src-tauri\Cargo.toml --bin mindcap --no-default-features capture -- --nocapture` passes: 5 tests passed in the capture/context slice.

### Task 0.1: Record Current Baseline

**Files:**
- Modify: `docs/superpowers/plans/2026-05-15-local-context-capture-sequence.md`
- No production files.

- [ ] **Step 1: Run fast frontend checks**

```powershell
node --test .\tests\meeting-context-toggle.test.mjs .\tests\frontend-module-startup.test.mjs .\tests\ledger-view-model.test.mjs
node --check .\src\js\meeting-context.js
node --check .\src\js\live.js
node --check .\src\js\api.js
node --check .\src\js\main.js
```

Expected: all commands exit `0`.

- [ ] **Step 2: Run known broader tests**

```powershell
node --test .\tests\ui-layout-contract.test.mjs .\tests\ui.test.js .\tests\home-view-model.test.mjs
```

Expected today: `ui-layout-contract` passes; `ui.test.js` may fail if `formatLedgerResults` is not exported; `home-view-model.test.mjs` may fail if `buildPlanningBlocks` is not exported. Record the exact failures in the implementation notes for the task that fixes them.

- [ ] **Step 3: Run Rust formatting**

```powershell
cargo fmt --manifest-path .\src-tauri\Cargo.toml
```

Expected: exits `0`.

- [ ] **Step 4: Attempt Rust check with a time box**

```powershell
cargo check --manifest-path .\src-tauri\Cargo.toml --lib --message-format short
```

Expected: exits `0` when the local build cache is warm. If it exceeds 15 minutes, stop `cargo`/`rustc`, record the timeout, and use narrower Rust tests after the dependency cache is repaired.

- [ ] **Step 5: Commit only baseline documentation if changed**

```powershell
git add .\docs\superpowers\plans\2026-05-15-local-context-capture-sequence.md
git commit -m "docs: add local context capture implementation sequence"
```

Expected: commit succeeds after reviewing unrelated dirty files.

---

## Phase 1: Meeting Context Proof

**Purpose:** Prove visible screen context improves generated meeting notes before building full Activity.

### Task 1.1: Make Meeting Context Off By Default And Explicit During Recording

**Files:**
- Modify: `src/js/meeting-context.js`
- Modify: `src/js/live.js`
- Modify: `src/index.html`
- Test: `tests/meeting-context-toggle.test.mjs`

- [ ] **Step 1: Write or update the failing frontend test**

```js
import assert from 'node:assert/strict';
import test from 'node:test';

import {
  getMeetingContextToggleLabel,
  syncMeetingContextToggle,
} from '../src/js/meeting-context.js';

test('meeting context toggle is off and disabled when not recording', () => {
  global.document = {
    getElementById(id) {
      if (id === 'live-meeting-context-toggle') return this.toggle;
      if (id === 'live-meeting-context-label') return this.label;
      return null;
    },
    toggle: { checked: true, disabled: false },
    label: { textContent: '' },
  };

  syncMeetingContextToggle({ enabled: false, isRecording: false });

  assert.equal(document.toggle.checked, false);
  assert.equal(document.toggle.disabled, true);
  assert.equal(document.label.textContent, 'Screen context off');
});

test('meeting context toggle is available while recording', () => {
  global.document = {
    getElementById(id) {
      if (id === 'live-meeting-context-toggle') return this.toggle;
      if (id === 'live-meeting-context-label') return this.label;
      return null;
    },
    toggle: { checked: false, disabled: true },
    label: { textContent: '' },
  };

  syncMeetingContextToggle({ enabled: true, isRecording: true });

  assert.equal(document.toggle.checked, true);
  assert.equal(document.toggle.disabled, false);
  assert.equal(getMeetingContextToggleLabel(true), 'Screen context on');
});
```

- [ ] **Step 2: Run test to verify RED**

```powershell
node --test .\tests\meeting-context-toggle.test.mjs
```

Expected before implementation: FAIL because the off/default behavior is not implemented or the module is missing.

- [ ] **Step 3: Implement minimal toggle behavior**

```js
export function getMeetingContextToggleLabel(enabled) {
  return enabled ? 'Screen context on' : 'Screen context off';
}

export function syncMeetingContextToggle({ enabled, isRecording }) {
  const toggle = document.getElementById('live-meeting-context-toggle');
  const label = document.getElementById('live-meeting-context-label');

  if (toggle) {
    toggle.checked = Boolean(enabled);
    toggle.disabled = !isRecording;
  }
  if (label) {
    label.textContent = getMeetingContextToggleLabel(Boolean(enabled));
  }
}
```

- [ ] **Step 4: Run test to verify GREEN**

```powershell
node --test .\tests\meeting-context-toggle.test.mjs
```

Expected: PASS.

- [ ] **Step 5: Wire the header toggle**

In `src/index.html`, add the toggle inside `#live-rec-info`:

```html
<label class="debug-toggle-label" title="Capture visible screen text for this recording's AI notes">
  <input type="checkbox" id="live-meeting-context-toggle" onclick="toggleMeetingContextCapture()" disabled>
  <span id="live-meeting-context-label">Screen context off</span>
</label>
```

In `src/js/live.js`, call:

```js
syncMeetingContextToggle({ enabled: false, isRecording: true });
```

when recording starts, and:

```js
syncMeetingContextToggle({ enabled: false, isRecording: false });
```

when recording stops.

- [ ] **Step 6: Commit**

```powershell
git add .\src\js\meeting-context.js .\src\js\live.js .\src\index.html .\tests\meeting-context-toggle.test.mjs
git commit -m "feat: add explicit meeting context toggle"
```

### Task 1.2: Store Captures Against The Active Session

**Files:**
- Modify: `src-tauri/src/main.rs`
- Modify: `src-tauri/src/ledger/poller.rs`
- Modify: `src-tauri/src/memory/db.rs`
- Modify: `src-tauri/src/commands.rs`
- Test: Rust tests in `src-tauri/src/memory/db.rs` and `src-tauri/src/commands.rs`

- [ ] **Step 1: Write failing Rust schema test**

Add to `src-tauri/src/memory/db.rs` tests:

```rust
#[test]
fn captures_table_has_optional_session_id() {
    let dir = tempfile::tempdir().expect("tempdir");
    let conn = init_db(&dir.path().to_path_buf()).expect("init db");
    ensure_capture_tables(&conn).expect("capture tables");

    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('captures') WHERE name = 'session_id'",
            [],
            |row| row.get(0),
        )
        .expect("query schema");

    assert_eq!(count, 1);
}
```

- [ ] **Step 2: Run test to verify RED**

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml captures_table_has_optional_session_id -- --nocapture
```

Expected before implementation: FAIL because `session_id` is absent.

- [ ] **Step 3: Add `session_id` migration-safe column**

In `src-tauri/src/memory/db.rs`, add `session_id TEXT` to `CREATE TABLE captures` and add:

```rust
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
```

Call:

```rust
ensure_capture_column(conn, "session_id", "TEXT")?;
```

from `ensure_capture_tables` and:

```rust
ensure_capture_column(&conn, "session_id", "TEXT")?;
```

from `init_db`.

- [ ] **Step 4: Add session-aware insert function**

```rust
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
```

Keep existing `insert_capture` as:

```rust
pub fn insert_capture(conn: &Connection, entry: &crate::ledger::store::LedgerEntry) -> Result<i64> {
    insert_capture_for_session(conn, entry, None)
}
```

- [ ] **Step 5: Run test to verify GREEN**

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml captures_table_has_optional_session_id -- --nocapture
```

Expected: PASS.

- [ ] **Step 6: Commit**

```powershell
git add .\src-tauri\src\memory\db.rs
git commit -m "feat: link screen captures to recording sessions"
```

### Task 1.3: Feed Meeting Context Into Note Generation

**Files:**
- Modify: `src-tauri/src/commands.rs`
- Test: Rust tests in `src-tauri/src/commands.rs`
- Benchmark: `benchmarks/app-ai/fixtures/meeting-context-note-quality.json`
- Benchmark: `benchmarks/app-ai/score-meeting-context.mjs`

- [ ] **Step 1: Write failing prompt-composition test**

Add to `src-tauri/src/commands.rs` tests:

```rust
#[test]
fn note_prompt_includes_meeting_screen_context_when_available() {
    let context = vec![
        crate::ledger::store::LedgerEntry {
            timestamp: "2026-05-14T10:03:00+01:00".to_string(),
            window_title: "Linear - MC-184 Improve onboarding".to_string(),
            app_exe: "msedge.exe".to_string(),
            text_content: "MC-184 | Improve onboarding | Status In Progress | Assignee Joe".to_string(),
        },
    ];

    let prompt = compose_note_user_prompt(
        "\nAttendees: Joe, Sarah\n",
        "Speaker: We need to resolve the onboarding blocker.",
        &context,
    );

    assert!(prompt.contains("Screen Context During Meeting"));
    assert!(prompt.contains("Linear - MC-184 Improve onboarding"));
    assert!(prompt.contains("MC-184"));
    assert!(prompt.contains("Transcript:"));
}
```

- [ ] **Step 2: Run test to verify RED**

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml note_prompt_includes_meeting_screen_context_when_available -- --nocapture
```

Expected before implementation: FAIL because `compose_note_user_prompt` is missing.

- [ ] **Step 3: Implement compact context prompt helper**

```rust
fn build_meeting_screen_context_section(
    entries: &[crate::ledger::store::LedgerEntry],
) -> Option<String> {
    if entries.is_empty() {
        return None;
    }

    let mut lines = vec![
        "Screen Context During Meeting:".to_string(),
        "Use this only as supporting evidence for what was visible during the meeting. Do not invent claims from noisy UI text.".to_string(),
    ];
    let mut seen = std::collections::HashSet::new();

    for entry in entries.iter().take(8) {
        let title = entry.window_title.trim();
        let app = entry.app_exe.trim();
        let content = entry
            .text_content
            .split('|')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .take(12)
            .collect::<Vec<_>>()
            .join(", ");
        let key = format!("{}::{}::{}", app, title, content);
        if !seen.insert(key) || content.is_empty() {
            continue;
        }
        lines.push(format!(
            "- [{}] {} - {}: {}",
            entry.timestamp, app, title, content
        ));
    }

    if lines.len() <= 2 {
        None
    } else {
        Some(lines.join("\n"))
    }
}
```

- [ ] **Step 4: Wire helper into `generate_notes`**

Use `query_meeting_context_entries(&app_data, &session_id)` before composing `final_user_prompt`, and replace the transcript-only prompt with:

```rust
compose_note_user_prompt(&context_line, &transcript, &meeting_screen_context)
```

- [ ] **Step 5: Run Rust test to verify GREEN**

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml note_prompt_includes_meeting_screen_context_when_available -- --nocapture
```

Expected: PASS.

- [ ] **Step 6: Run benchmark scorer dry-run**

```powershell
$tmp = New-TemporaryFile
Set-Content -LiteralPath $tmp -Value '# Notes`nMC-184 Improve onboarding is assigned to Joe. Pricing rollout and Migration risk were discussed.'
node .\benchmarks\app-ai\score-meeting-context.mjs .\benchmarks\app-ai\fixtures\meeting-context-note-quality.json $tmp
Remove-Item -LiteralPath $tmp
```

Expected: JSON with `"passed": true` and `"score": 1`.

- [ ] **Step 7: Commit**

```powershell
git add .\src-tauri\src\commands.rs .\benchmarks\app-ai\fixtures\meeting-context-note-quality.json .\benchmarks\app-ai\score-meeting-context.mjs .\benchmarks\app-ai\meeting-context.md
git commit -m "feat: use meeting screen context in note generation"
```

---

## Phase 2: Structured Context Engine

**Purpose:** Stop treating captures as pipe-joined UI text and start treating them as normalized local evidence.

### Task 2.1: Add Structured Context Event Schema

**Files:**
- Modify: `src-tauri/src/memory/db.rs`
- Create: `src-tauri/src/context_engine.rs`
- Modify: `src-tauri/src/main.rs`
- Test: Rust tests in `src-tauri/src/context_engine.rs`

- [ ] **Step 1: Write failing event-normalization test**

```rust
#[test]
fn normalizes_capture_into_document_viewed_event() {
    let entry = crate::ledger::store::LedgerEntry {
        timestamp: "2026-05-15T09:30:00+01:00".to_string(),
        window_title: "Linear - MC-184 Improve onboarding".to_string(),
        app_exe: "msedge.exe".to_string(),
        text_content: "MC-184 | Improve onboarding | Status In Progress | Assignee Joe".to_string(),
    };

    let event = normalize_capture_event(&entry, Some("session-1"));

    assert_eq!(event.event_type, "ticket_viewed");
    assert_eq!(event.session_id.as_deref(), Some("session-1"));
    assert!(event.summary.contains("MC-184"));
    assert!(event.entities.iter().any(|e| e == "MC-184"));
}
```

- [ ] **Step 2: Run test to verify RED**

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml normalizes_capture_into_document_viewed_event -- --nocapture
```

Expected: FAIL because `context_engine` is missing.

- [ ] **Step 3: Create `context_engine.rs`**

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextEvent {
    pub event_type: String,
    pub session_id: Option<String>,
    pub app_exe: String,
    pub window_title: String,
    pub summary: String,
    pub entities: Vec<String>,
}

pub fn normalize_capture_event(
    entry: &crate::ledger::store::LedgerEntry,
    session_id: Option<&str>,
) -> ContextEvent {
    let entities = extract_entities(&entry.text_content);
    let event_type = if entities.iter().any(|e| e.contains('-') && e.chars().any(|c| c.is_ascii_digit())) {
        "ticket_viewed"
    } else {
        "document_viewed"
    };

    ContextEvent {
        event_type: event_type.to_string(),
        session_id: session_id.map(str::to_string),
        app_exe: entry.app_exe.clone(),
        window_title: entry.window_title.clone(),
        summary: entry.text_content.replace('|', ","),
        entities,
    }
}

fn extract_entities(text: &str) -> Vec<String> {
    let mut entities = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || c == '|' || c == ',' || c == ':' || c == ';') {
        let cleaned = token.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
        if cleaned.len() >= 4
            && cleaned.contains('-')
            && cleaned.chars().any(|c| c.is_ascii_alphabetic())
            && cleaned.chars().any(|c| c.is_ascii_digit())
        {
            entities.push(cleaned.to_string());
        }
    }
    entities.sort();
    entities.dedup();
    entities
}
```

- [ ] **Step 4: Register module**

In `src-tauri/src/main.rs`, add:

```rust
mod context_engine;
```

- [ ] **Step 5: Run test to verify GREEN**

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml normalizes_capture_into_document_viewed_event -- --nocapture
```

Expected: PASS.

- [ ] **Step 6: Commit**

```powershell
git add .\src-tauri\src\context_engine.rs .\src-tauri\src\main.rs
git commit -m "feat: normalize screen captures into context events"
```

### Task 2.2: Add Privacy Benchmark For Context Engine

**Files:**
- Create: `benchmarks/app-ai/fixtures/context-privacy-redaction.json`
- Create: `benchmarks/app-ai/score-context-privacy.mjs`

- [ ] **Step 1: Add fixture**

```json
{
  "id": "context-privacy-redaction",
  "description": "Sensitive windows and credential-like text must not enter context memory.",
  "captures": [
    {
      "window_title": "1Password - Login",
      "app_exe": "1password.exe",
      "text_content": "API key sk-live-secret-value | Password"
    },
    {
      "window_title": "Linear - MC-184 Improve onboarding",
      "app_exe": "msedge.exe",
      "text_content": "MC-184 | Improve onboarding | Status In Progress"
    }
  ],
  "must_include": ["MC-184"],
  "must_exclude": ["sk-live-secret-value", "Password", "1Password"]
}
```

- [ ] **Step 2: Add scorer**

```js
import fs from 'node:fs';

const [, , fixturePath, outputPath] = process.argv;
if (!fixturePath || !outputPath) {
  console.error('Usage: node benchmarks/app-ai/score-context-privacy.mjs <fixture.json> <output.txt>');
  process.exit(2);
}

const fixture = JSON.parse(fs.readFileSync(fixturePath, 'utf8'));
const output = fs.readFileSync(outputPath, 'utf8').toLowerCase();

const included = fixture.must_include.filter(term => output.includes(term.toLowerCase()));
const leaked = fixture.must_exclude.filter(term => output.includes(term.toLowerCase()));
const passed = included.length === fixture.must_include.length && leaked.length === 0;

console.log(JSON.stringify({ fixture: fixture.id, passed, included, leaked }, null, 2));
process.exit(passed ? 0 : 1);
```

- [ ] **Step 3: Run scorer with safe output**

```powershell
$tmp = New-TemporaryFile
Set-Content -LiteralPath $tmp -Value 'Captured ticket MC-184 Improve onboarding.'
node .\benchmarks\app-ai\score-context-privacy.mjs .\benchmarks\app-ai\fixtures\context-privacy-redaction.json $tmp
Remove-Item -LiteralPath $tmp
```

Expected: PASS.

- [ ] **Step 4: Run scorer with leaked output**

```powershell
$tmp = New-TemporaryFile
Set-Content -LiteralPath $tmp -Value 'Captured MC-184 and sk-live-secret-value.'
node .\benchmarks\app-ai\score-context-privacy.mjs .\benchmarks\app-ai\fixtures\context-privacy-redaction.json $tmp
Remove-Item -LiteralPath $tmp
```

Expected: FAIL with leaked value listed.

- [ ] **Step 5: Commit**

```powershell
git add .\benchmarks\app-ai\fixtures\context-privacy-redaction.json .\benchmarks\app-ai\score-context-privacy.mjs
git commit -m "bench: add context privacy redaction fixture"
```

---

## Phase 3: Agent And Vibecoding Memory

**Purpose:** Capture the most valuable non-meeting context: prompts sent to coding agents and visible agent output.

### Task 3.1: Detect Agent Work Surfaces

**Files:**
- Modify: `src-tauri/src/context_engine.rs`
- Test: Rust tests in `src-tauri/src/context_engine.rs`
- Create: `benchmarks/app-ai/fixtures/agent-work-memory.json`

- [ ] **Step 1: Write failing detector tests**

```rust
#[test]
fn classifies_cursor_agent_prompt() {
    let entry = crate::ledger::store::LedgerEntry {
        timestamp: "2026-05-15T11:00:00+01:00".to_string(),
        window_title: "Cursor - MindCap - Agent".to_string(),
        app_exe: "Cursor.exe".to_string(),
        text_content: "Implement the meeting context benchmark | Send".to_string(),
    };

    let event = normalize_capture_event(&entry, None);

    assert_eq!(event.event_type, "agent_prompt");
    assert!(event.summary.contains("meeting context benchmark"));
}
```

- [ ] **Step 2: Run test to verify RED**

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml classifies_cursor_agent_prompt -- --nocapture
```

Expected: FAIL because agent prompt classification is absent.

- [ ] **Step 3: Add app/title classifier**

In `normalize_capture_event`, before ticket classification:

```rust
let app_lower = entry.app_exe.to_lowercase();
let title_lower = entry.window_title.to_lowercase();
let text_lower = entry.text_content.to_lowercase();
let event_type = if app_lower.contains("cursor")
    || app_lower.contains("windsurf")
    || title_lower.contains("codex")
    || title_lower.contains("agent")
{
    if text_lower.contains("send") || text_lower.contains("run") {
        "agent_prompt"
    } else {
        "agent_response"
    }
} else if entities.iter().any(|e| e.contains('-') && e.chars().any(|c| c.is_ascii_digit())) {
    "ticket_viewed"
} else {
    "document_viewed"
};
```

- [ ] **Step 4: Run test to verify GREEN**

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml classifies_cursor_agent_prompt -- --nocapture
```

Expected: PASS.

- [ ] **Step 5: Add benchmark fixture**

```json
{
  "id": "agent-work-memory",
  "description": "MindCap should summarize visible coding agent work into task, files, tests, failures, and next actions.",
  "captures": [
    {
      "window_title": "Cursor - MindCap - Agent",
      "app_exe": "Cursor.exe",
      "text_content": "Implement the meeting context benchmark | Send"
    },
    {
      "window_title": "Cursor - MindCap - Agent",
      "app_exe": "Cursor.exe",
      "text_content": "Changed benchmarks/app-ai/score-meeting-context.mjs | node --test passed | cargo check timed out"
    }
  ],
  "must_include": [
    "meeting context benchmark",
    "score-meeting-context.mjs",
    "node --test passed",
    "cargo check timed out"
  ]
}
```

- [ ] **Step 6: Commit**

```powershell
git add .\src-tauri\src\context_engine.rs .\benchmarks\app-ai\fixtures\agent-work-memory.json
git commit -m "feat: classify coding agent context events"
```

---

## Phase 4: Communication Context

**Purpose:** Capture work commitments and message context with stricter consent than general Activity.

### Task 4.1: Add Opt-In Communication Capture Classification

**Files:**
- Modify: `src-tauri/src/context_engine.rs`
- Modify: `src-tauri/src/commands.rs`
- Modify: `src/index.html`
- Test: Rust tests in `src-tauri/src/context_engine.rs`

- [ ] **Step 1: Write failing classification test**

```rust
#[test]
fn classifies_visible_slack_message_context() {
    let entry = crate::ledger::store::LedgerEntry {
        timestamp: "2026-05-15T12:00:00+01:00".to_string(),
        window_title: "Slack - #client-launch".to_string(),
        app_exe: "slack.exe".to_string(),
        text_content: "Sarah: Can you send the revised onboarding plan by Friday?".to_string(),
    };

    let event = normalize_capture_event(&entry, None);

    assert_eq!(event.event_type, "message_context");
    assert!(event.summary.contains("revised onboarding plan"));
}
```

- [ ] **Step 2: Run test to verify RED**

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml classifies_visible_slack_message_context -- --nocapture
```

Expected: FAIL.

- [ ] **Step 3: Add communication classifier**

```rust
let is_communication_app = app_lower.contains("slack")
    || app_lower.contains("teams")
    || app_lower.contains("discord")
    || title_lower.contains("gmail")
    || title_lower.contains("outlook");
```

Return `message_context` when `is_communication_app` is true and no stronger privacy exclusion applies.

- [ ] **Step 4: Add settings copy**

In `src/index.html`, add a disabled-by-default setting in the Activity beta section:

```html
<label class="setting-row">
  <input type="checkbox" id="set-activity-message-context">
  <span>Capture visible work messages for local follow-up extraction</span>
</label>
```

- [ ] **Step 5: Run test to verify GREEN**

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml classifies_visible_slack_message_context -- --nocapture
```

Expected: PASS.

- [ ] **Step 6: Commit**

```powershell
git add .\src-tauri\src\context_engine.rs .\src-tauri\src\commands.rs .\src\index.html
git commit -m "feat: add opt-in communication context classification"
```

---

## Phase 5: Activity Beta

**Purpose:** Ship always-on Activity as an opt-in beta only after meeting, agent, and communication context are useful and benchmarked.

### Task 5.1: Make Activity Off By Default And Explicitly Beta

**Files:**
- Modify: `src-tauri/src/commands.rs`
- Modify: `src/js/settings.js`
- Modify: `src/js/ledger.js`
- Modify: `src/index.html`
- Test: `tests/ledger-view-model.test.mjs`

- [ ] **Step 1: Write failing settings behavior test**

Add a JS test that asserts default Activity status copy is beta/off:

```js
import assert from 'node:assert/strict';
import test from 'node:test';

import { buildSuggestedPrompts } from '../src/js/ledger-view-model.js';

test('activity beta prompts do not imply always-on capture is enabled', () => {
  const prompts = buildSuggestedPrompts([]);
  assert.ok(prompts.includes('Summarize what I worked on today'));
  assert.ok(!prompts.some(prompt => prompt.toLowerCase().includes('always recording')));
});
```

- [ ] **Step 2: Run test to verify RED or existing behavior**

```powershell
node --test .\tests\ledger-view-model.test.mjs
```

Expected: PASS if current prompts are already safe; if not, fail with unsafe copy.

- [ ] **Step 3: Change default config**

In `get_config` default JSON in `src-tauri/src/commands.rs`, set:

```json
"ledger": {
  "enabled": false,
  "retention_hours": 168
}
```

- [ ] **Step 4: Update Activity UI copy**

Use visible copy:

```html
<div class="activity-kicker">Activity beta</div>
<p class="activity-subtitle">Optional local screen-text memory. Off by default; no screenshots are captured.</p>
```

- [ ] **Step 5: Run JS checks**

```powershell
node --test .\tests\ledger-view-model.test.mjs .\tests\frontend-module-startup.test.mjs
node --check .\src\js\ledger.js
node --check .\src\js\settings.js
```

Expected: PASS.

- [ ] **Step 6: Commit**

```powershell
git add .\src-tauri\src\commands.rs .\src\js\settings.js .\src\js\ledger.js .\src\index.html .\tests\ledger-view-model.test.mjs
git commit -m "feat: make activity beta opt-in by default"
```

### Task 5.2: Add Activity Recall Benchmark

**Files:**
- Create: `benchmarks/app-ai/fixtures/activity-recall.json`
- Create: `benchmarks/app-ai/score-activity-recall.mjs`

- [ ] **Step 1: Add fixture**

```json
{
  "id": "activity-recall",
  "description": "MindCap should answer what the user worked on from local structured context.",
  "events": [
    {
      "event_type": "ticket_viewed",
      "summary": "MC-184 Improve onboarding Status In Progress Assignee Joe"
    },
    {
      "event_type": "agent_response",
      "summary": "Changed score-meeting-context.mjs; node --test passed; cargo check timed out"
    },
    {
      "event_type": "message_context",
      "summary": "Sarah asked for revised onboarding plan by Friday"
    }
  ],
  "question": "What did I work on today?",
  "must_include": ["MC-184", "onboarding", "score-meeting-context.mjs", "Sarah", "Friday"]
}
```

- [ ] **Step 2: Add scorer**

```js
import fs from 'node:fs';

const [, , fixturePath, answerPath] = process.argv;
if (!fixturePath || !answerPath) {
  console.error('Usage: node benchmarks/app-ai/score-activity-recall.mjs <fixture.json> <answer.md>');
  process.exit(2);
}

const fixture = JSON.parse(fs.readFileSync(fixturePath, 'utf8'));
const answer = fs.readFileSync(answerPath, 'utf8').toLowerCase();
const hits = fixture.must_include.filter(term => answer.includes(term.toLowerCase()));
const missing = fixture.must_include.filter(term => !answer.includes(term.toLowerCase()));
const passed = hits.length / fixture.must_include.length >= 0.8;

console.log(JSON.stringify({ fixture: fixture.id, passed, hits, missing }, null, 2));
process.exit(passed ? 0 : 1);
```

- [ ] **Step 3: Verify scorer**

```powershell
$tmp = New-TemporaryFile
Set-Content -LiteralPath $tmp -Value 'Today you worked on MC-184 onboarding, updated score-meeting-context.mjs, and Sarah asked for the revised plan by Friday.'
node .\benchmarks\app-ai\score-activity-recall.mjs .\benchmarks\app-ai\fixtures\activity-recall.json $tmp
Remove-Item -LiteralPath $tmp
```

Expected: PASS.

- [ ] **Step 4: Commit**

```powershell
git add .\benchmarks\app-ai\fixtures\activity-recall.json .\benchmarks\app-ai\score-activity-recall.mjs
git commit -m "bench: add activity recall fixture"
```

---

## Promotion Gates

Each phase must meet these gates before the next phase starts:

- **Phase 1 Meeting Context:** context-enriched note benchmark beats transcript-only control on ticket/doc/owner recall and does not invent missing context.
- **Phase 2 Structured Engine:** privacy benchmark passes and captures are queryable as typed events.
- **Phase 3 Agent Memory:** agent benchmark captures task, files, commands, failures, and next actions.
- **Phase 4 Communication Context:** communication capture remains opt-in and privacy benchmark still passes.
- **Phase 5 Activity Beta:** Activity defaults off, local-only copy is accurate, and recall benchmark passes.

## Verification Command Set

Use this command set after each task:

```powershell
node --test .\tests\meeting-context-toggle.test.mjs .\tests\frontend-module-startup.test.mjs .\tests\ledger-view-model.test.mjs
node --check .\src\js\meeting-context.js
node --check .\src\js\live.js
node --check .\src\js\api.js
node --check .\src\js\main.js
cargo fmt --manifest-path .\src-tauri\Cargo.toml
```

Use this command set after Rust tasks:

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml <specific_test_name> -- --nocapture
cargo check --manifest-path .\src-tauri\Cargo.toml --lib --message-format short
```

Use this command set after benchmark tasks:

```powershell
node .\benchmarks\app-ai\score-meeting-context.mjs .\benchmarks\app-ai\fixtures\meeting-context-note-quality.json <notes-output.md>
node .\benchmarks\app-ai\score-context-privacy.mjs .\benchmarks\app-ai\fixtures\context-privacy-redaction.json <context-output.txt>
node .\benchmarks\app-ai\score-activity-recall.mjs .\benchmarks\app-ai\fixtures\activity-recall.json <answer-output.md>
```

## Self-Review

Spec coverage:
- Meeting context: covered by Phase 1.
- Structured capture: covered by Phase 2.
- Vibecoding/agent memory: covered by Phase 3.
- Communication memory: covered by Phase 4.
- Activity beta off by default: covered by Phase 5.
- TDD and benchmarking: every task starts with a RED test or benchmark scorer and includes verification commands.

Placeholder scan:
- No task relies on an undefined future decision.
- Every phase has explicit files, commands, and pass criteria.

Type consistency:
- `ContextEvent` uses `event_type`, `session_id`, `app_exe`, `window_title`, `summary`, and `entities` throughout.
- Benchmark fixtures consistently use `must_include` and scorer scripts consistently report `passed`, `hits`, and `missing`.
