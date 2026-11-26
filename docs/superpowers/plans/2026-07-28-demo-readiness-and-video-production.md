# MindCap Demo Readiness and Video Production Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Produce a privacy-safe, repeatable, genuinely local MindCap demo build and a polished set of product demo videos covering recording, notes, memory, people, chat, and screen context.

**Architecture:** Keep the production Tauri/Rust/vanilla-JS product path intact. Add an environment-gated demo runtime that redirects only app data to an isolated profile and seeds synthetic SQLite records; models remain local and are linked into the isolated profile by a developer-only PowerShell runner. Film real application behavior from that repeatable profile, using edits only to shorten waits.

**Tech Stack:** Tauri v2, Rust, rusqlite/SQLite, vanilla ES modules, Node test runner, PowerShell, local Sherpa/Parakeet ASR, local `llama-cpp-2` GGUF inference, OBS Studio or an equivalent lossless Windows recorder, FFmpeg for deterministic exports.

**Execution owners:** Luna owns Tasks 1–9 and hands back only after the golden path and storyboards pass. The filming operator/Codex owns Tasks 10–12. Task 13 is a joint release review. Execute tasks in order; the final acceptance gate is the definition of done.

---

## 1. Product and filming decisions

### Recommended approach

Use a **real-product, seeded-profile hybrid**:

- Real: application binary, microphone/system capture, live STT, post-recording ASR, local note generation, grounded chat, search, People, and Activity.
- Seeded: historical sessions, people, action items, notes, captures, and context events needed to make every non-live screen visually complete.
- Edited: waiting periods for transcription or generation may be shortened in post. Never substitute a canned response for a live action without labelling it as prerecorded footage.
- Isolated: no item from the normal `%APPDATA%\MindCap` database or its 724 recording artifacts may appear in a frame, log excerpt, caption, or exported file.

This is preferred over a fully live demo because model latency and speech recognition introduce avoidable filming variance. It is preferred over a mocked UI because privacy and on-device intelligence are the product's central claims.

### Required video set

| ID | Working title | Target length | Product areas |
|---|---|---:|---|
| `01` | MindCap in 90 Seconds | 75–100 s | Home, Quick Record, live transcript, generated notes, chat, privacy close |
| `02` | From Conversation to Notes | 60–90 s | Recording waveform, mic/system lanes, stop, transcript quality upgrade, notes, refinement |
| `03` | Your Local Work Memory | 55–75 s | Home brief, My Notes, People, grounded Chat |
| `04` | Screen Context Without Screenshots | 40–60 s | Synthetic work document, Activity timeline, search, privacy controls |

All four masters are 16:9. Do not add vertical variants until the 16:9 masters are approved; MindCap's `1180px` minimum window width makes vertical framing a separate edit rather than a simple export.

### Demo cutline

The following surfaces must be demo-ready:

- Home
- My Notes list and one session detail
- Quick Record/live session
- AI notes and refinement
- People
- Chat
- Activity/Screen Context

The following are explicitly outside this demo-readiness pass unless a regression blocks one of the required flows:

- First-run onboarding as a filmed feature
- Full Settings tour
- Presentation generation
- Global dictation hotkey
- Installer, updater, code signing, purchase, licensing, and macOS distribution
- Experimental 12B model and multimodal projector work
- New chat persistence architecture

## 2. Evidence from the 2026-07-28 audit

- `node --test tests/*.test.mjs`: **31 passed, 0 failed**.
- All 24 files in `src/js/*.js` pass `node --check`.
- `cargo test --bin mindcap --no-default-features`: **107 passed, 0 failed**. First dependency build took about 9 minutes; the tests themselves completed in under one second.
- `cargo build --bin mindcap-asr-worker --no-default-features`: passes.
- `cargo build --bin mindcap --no-default-features`: passes with dead-code warnings expected when the local LLM feature is disabled.
- The real profile contains a `117.37 MiB` SQLite database and 724 recording files. This makes profile isolation a hard privacy gate, not optional cleanup.
- The app already has local font assets and no runtime font CDN request.
- The approved demo LLM is `gemma-4-E4B-it-Q4_K_M.gguf`; do not use the experimental 12B model for filming.
- Preserve the user's current untracked paths:
  - `benchmarks/app-ai/results/20260610-231921-gemma-4-12b-it-q4km/`
  - `src-tauri/resources/`
- Do not stage generated `src-tauri/target*` content or the two paths above as part of this work.

## 3. File map

### New files

- `src-tauri/src/demo.rs` — environment-gated synthetic demo data seeding.
- `demo/README.md` — single operational runbook for rehearsal, filming, reset, and export.
- `demo/fixtures/demo-profile.json` — synthetic sessions, transcripts, notes, people, actions, captures, and context events.
- `demo/fixtures/northstar-meeting-script.md` — exact spoken lines and expected transcript facts.
- `demo/fixtures/context/northstar-release-plan.txt` — privacy-safe foreground document for a live Ledger capture.
- `demo/scripts/Reset-DemoProfile.ps1` — safely recreates only the isolated runtime directory.
- `demo/scripts/Test-DemoPreflight.ps1` — build/model/runtime/privacy checks.
- `demo/scripts/Start-MindCapDemo.ps1` — starts MindCap with the demo environment.
- `demo/scripts/Test-DemoGoldenPath.ps1` — runs automated checks and prints the manual acceptance matrix.
- `demo/storyboards/01-mindcap-in-90-seconds.md`
- `demo/storyboards/02-conversation-to-notes.md`
- `demo/storyboards/03-local-work-memory.md`
- `demo/storyboards/04-screen-context-privacy.md`
- `demo/captions/01-mindcap-in-90-seconds.srt`
- `demo/captions/02-conversation-to-notes.srt`
- `demo/captions/03-local-work-memory.srt`
- `demo/captions/04-screen-context-privacy.srt`
- `tests/demo-runtime.test.mjs` — frontend demo-mode behavior.

### Modified files

- `.gitignore` — ignore `demo/.runtime/`, `demo/captures/`, and `demo/exports/`.
- `AGENTS.md` — document the environment-gated demo profile after implementation.
- `src-tauri/src/storage.rs` — resolve `MINDCAP_DATA_DIR` safely.
- `src-tauri/src/main.rs` — seed the isolated profile and expose runtime mode.
- `src-tauri/src/commands.rs` — add `get_runtime_info`.
- `src/js/api.js` — wrap `get_runtime_info`.
- `src/js/main.js` — initialize deterministic demo state before normal startup.
- `src/js/onboarding.js` — accept a runtime-controlled skip without mutating normal onboarding state.
- `src/js/ui.js` — force the sidebar expanded in demo mode.
- `src/js/home-view-model.js` — namespace planner storage in demo mode.
- `src/index.html` and the existing scoped CSS/JS files — only targeted fixes found by the filming-resolution visual pass.

## Task 1: Create the demo workspace and safety boundaries

**Files:**

- Create: `demo/README.md`
- Modify: `.gitignore`

- [ ] **Step 1: Add generated-demo ignores**

Append:

```gitignore
# MindCap demo runtime and rendered media
/demo/.runtime/
/demo/captures/
/demo/exports/
```

- [ ] **Step 2: Write the operational runbook**

`demo/README.md` must state:

1. The normal `%APPDATA%\MindCap` database must never be used for filming.
2. The isolated profile is `demo/.runtime/profile`.
3. `Reset-DemoProfile.ps1` is the only supported reset mechanism.
4. `Start-MindCapDemo.ps1` is the only supported filming launcher.
5. E4B is the approved filming model.
6. Generated media is ignored; storyboards, captions, fixtures, and scripts are tracked.
7. A frame containing real names, real meeting titles, notifications, API keys, machine paths, or another app's private content fails review.

- [ ] **Step 3: Verify ignore behavior**

Run:

```powershell
New-Item -ItemType Directory -Force .\demo\.runtime, .\demo\captures, .\demo\exports | Out-Null
git check-ignore .\demo\.runtime .\demo\captures .\demo\exports
```

Expected: all three paths are printed.

- [ ] **Step 4: Commit**

```powershell
git add .gitignore demo/README.md
git commit -m "chore: establish privacy-safe demo workspace"
```

## Task 2: Add an isolated app-data override

**Files:**

- Modify: `src-tauri/src/storage.rs`

- [ ] **Step 1: Add failing resolver tests**

Add tests covering:

```rust
#[test]
fn explicit_data_dir_wins_over_platform_default() {
    let explicit = PathBuf::from(r"C:\MindCap-Test\profile");
    let default = PathBuf::from(r"C:\Users\Example\AppData\Roaming\MindCap");
    assert_eq!(
        resolve_app_data_dir(Some(explicit.clone().into_os_string()), default),
        explicit
    );
}

#[test]
fn missing_override_uses_platform_default() {
    let default = PathBuf::from(r"C:\Users\Example\AppData\Roaming\MindCap");
    assert_eq!(resolve_app_data_dir(None, default.clone()), default);
}
```

- [ ] **Step 2: Run the focused tests**

Run:

```powershell
cargo test --bin mindcap --no-default-features storage::tests -- --nocapture
```

Expected before implementation: the resolver is undefined.

- [ ] **Step 3: Implement the resolver**

Use this contract:

```rust
fn resolve_app_data_dir(override_dir: Option<std::ffi::OsString>, default: PathBuf) -> PathBuf {
    override_dir.map(PathBuf::from).unwrap_or(default)
}

pub fn app_data_dir() -> Result<PathBuf> {
    let default = dirs::data_dir()
        .context("Could not find app data dir")?
        .join("MindCap");
    let dir = resolve_app_data_dir(std::env::var_os("MINDCAP_DATA_DIR"), default);
    if std::env::var_os("MINDCAP_DATA_DIR").is_some() && !dir.is_absolute() {
        anyhow::bail!("MINDCAP_DATA_DIR must be an absolute path");
    }
    fs::create_dir_all(&dir)?;
    Ok(dir)
}
```

Do not add fallback behavior that silently returns to the real profile when an explicit override is invalid.

- [ ] **Step 4: Run tests**

```powershell
cargo test --bin mindcap --no-default-features storage::tests -- --nocapture
```

Expected: all storage tests pass.

- [ ] **Step 5: Commit**

```powershell
git add src-tauri/src/storage.rs
git commit -m "feat: support isolated MindCap data profiles"
```

## Task 3: Seed a complete synthetic demo profile

**Files:**

- Create: `src-tauri/src/demo.rs`
- Create: `demo/fixtures/demo-profile.json`
- Modify: `src-tauri/src/main.rs`

- [ ] **Step 1: Define the fixture schema**

Use one fictional project—**Northstar Release**—through every table. The JSON must contain:

```json
{
  "schemaVersion": 1,
  "sessions": [],
  "people": [],
  "actionItems": [],
  "captures": [],
  "contextEvents": []
}
```

Populate exactly four historical sessions:

1. `demo-northstar-kickoff` — transcript and polished notes; attendees Maya Chen, Daniel Ortiz, Priya Nair; labels `Northstar`, `Planning`.
2. `demo-customer-research` — transcript and notes; labels `Research`, `Customer`.
3. `demo-release-readiness` — transcript, notes, and three action items; labels `Northstar`, `Delivery`.
4. `demo-weekly-review` — transcript only, so the library demonstrates a useful incomplete state.

Required grounded facts repeated consistently across transcripts, notes, action items, people, and context events:

- Beta opens on 18 August.
- Maya owns the onboarding copy.
- Daniel owns the Windows signing check.
- Priya will recruit eight beta customers.
- The Friday readiness review is at 15:30.
- The open blocker is SmartScreen reputation, not transcript quality.

All dates must be generated relative to launch day inside the seeder so Home and Activity remain populated whenever the demo is run. Keep stable IDs while translating fixture offsets such as `today-1` and `today-3` into RFC3339 timestamps.

- [ ] **Step 2: Add failing seeder tests**

In `src-tauri/src/demo.rs`, test against `tempfile::tempdir()`:

- seeding creates four sessions;
- rerunning does not duplicate sessions, people, actions, captures, or context events;
- every seeded session ID starts with `demo-`;
- the database contains no email address, API key prefix, credential term, or absolute user path;
- non-demo mode returns without changing the database.

- [ ] **Step 3: Implement an idempotent transaction**

Embed the tracked fixture and keep the environment-dependent wrapper separate from the testable implementation:

```rust
const DEMO_FIXTURE_JSON: &str =
    include_str!("../../demo/fixtures/demo-profile.json");

pub fn seed_demo_profile(
    conn: &mut rusqlite::Connection,
    app_data: &Path,
) -> anyhow::Result<()> {
    let enabled = std::env::var("MINDCAP_DEMO_MODE").as_deref() == Ok("1");
    seed_demo_profile_from_str(conn, app_data, DEMO_FIXTURE_JSON, enabled)
}

fn seed_demo_profile_from_str(
    conn: &mut rusqlite::Connection,
    app_data: &Path,
    fixture_json: &str,
    demo_mode: bool,
) -> anyhow::Result<()> {
    // Parse, validate, and seed in one transaction.
}
```

`seed_demo_profile_from_str` must:

1. Return without modifying the database when `demo_mode` is false.
2. Use the already initialized/migrated connection supplied by `main.rs`.
3. Open one transaction.
4. Delete in dependency order using exact demo markers:
   - action items and interactions whose `session_id` starts with `demo-`;
   - context events whose `app_exe` is `mindcap-demo-fixture`;
   - captures whose `content_hash` starts with `demo:`;
   - session content and sessions whose ID starts with `demo-`;
   - the three fixture people by exact synthetic name after their interactions are removed.
5. Insert sessions, `session_content`, people, interactions, action items, captures, and context events.
6. Store every seeded capture with `content_hash = "demo:<stable-fixture-id>"` and every seeded context event with `app_exe = "mindcap-demo-fixture"` so reruns remain auditable.
7. Allow the existing FTS triggers to update their indexes.
8. Write a local-only `config.json` selecting managed/local E4B and disabling cloud/Ko-Lab fields.
9. Commit only after every insert succeeds.

Do not delete all rows even though the normal launcher uses an isolated directory. The stable-ID deletion is a second safety boundary.

- [ ] **Step 4: Call the seeder before app state is constructed**

In `main.rs`, call the seeder after `run_migration` succeeds and before dropping the connection or constructing `SessionStore`:

```rust
mod demo;

let app_data = storage::app_data_dir().expect("Failed to initialize app data directory");
setup_logging(&app_data);
let mut conn =
    memory::db::init_db(&app_data).expect("Failed to initialize Unified Memory Engine db");
if let Err(e) = memory::migrate::run_migration(&mut conn, &app_data) {
    log::error!("Failed to run database migration: {}", e);
}
if std::env::var("MINDCAP_DEMO_MODE").as_deref() == Ok("1") {
    demo::seed_demo_profile(&mut conn, &app_data)
        .expect("Failed to seed isolated MindCap demo profile");
}
drop(conn);
```

Keep this before `SessionStore::new` so the first frontend session query sees complete data.

- [ ] **Step 5: Run focused and full Rust tests**

```powershell
cargo test --bin mindcap --no-default-features demo::tests -- --nocapture
cargo test --bin mindcap --no-default-features
```

Expected: all tests pass and the total is at least 107 plus the new demo tests.

- [ ] **Step 6: Commit**

```powershell
git add src-tauri/src/demo.rs src-tauri/src/main.rs demo/fixtures/demo-profile.json
git commit -m "feat: seed synthetic MindCap demo memory"
```

## Task 4: Expose and consume demo runtime state

**Files:**

- Modify: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/main.rs`
- Modify: `src/js/api.js`
- Modify: `src/js/main.js`
- Modify: `src/js/onboarding.js`
- Modify: `src/js/ui.js`
- Modify: `src/js/home-view-model.js`
- Create: `tests/demo-runtime.test.mjs`

- [ ] **Step 1: Add a runtime-info command**

Return only non-sensitive state:

```rust
#[derive(serde::Serialize)]
pub struct RuntimeInfo {
    demo_mode: bool,
}

#[tauri::command]
pub fn get_runtime_info() -> RuntimeInfo {
    RuntimeInfo {
        demo_mode: std::env::var("MINDCAP_DEMO_MODE").as_deref() == Ok("1"),
    }
}
```

Register it in `tauri::generate_handler!`. Do not return filesystem paths or environment values.

- [ ] **Step 2: Add the frontend API wrapper**

```javascript
export async function getRuntimeInfo() {
    return invoke('get_runtime_info');
}
```

- [ ] **Step 3: Initialize runtime mode before onboarding**

In `main.js`, add `getRuntimeInfo` to the existing named import from `api.js`, then resolve runtime info at the start of `init()`:

```javascript
const runtimeInfo = await getRuntimeInfo().catch(() => ({ demo_mode: false }));
window.__MINDCAP_DEMO = runtimeInfo.demo_mode === true;
initOnboarding({ skip: window.__MINDCAP_DEMO });
restoreSidebarState({ forceExpanded: window.__MINDCAP_DEMO });
```

In demo mode:

- force the light theme for the current page without overwriting `mindcap-theme`;
- start on Home;
- clear in-memory chat history;
- do not overwrite `mindcap_onboarded`;
- do not clear any normal localStorage key.

- [ ] **Step 4: Namespace demo planner storage**

Replace direct planner-key construction with:

```javascript
export function plannerStorageKey(date, demoMode = Boolean(globalThis.window?.__MINDCAP_DEMO)) {
    return `${demoMode ? 'mindcap-demo-planner' : 'mindcap-planner'}-${date}`;
}
```

Use it for both reads and writes.

- [ ] **Step 5: Add frontend tests**

`tests/demo-runtime.test.mjs` must verify:

- demo planner keys differ from normal keys;
- onboarding skip hides the wizard but does not write `mindcap_onboarded`;
- forced-expanded navigation ignores the normal collapsed preference;
- normal runtime behavior is unchanged.

- [ ] **Step 6: Run frontend checks**

```powershell
node --test tests/*.test.mjs
Get-ChildItem src\js -Filter *.js | ForEach-Object {
    node --check $_.FullName
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
```

Expected: all tests pass and all modules parse.

- [ ] **Step 7: Commit**

```powershell
git add src-tauri/src/commands.rs src-tauri/src/main.rs src/js/api.js src/js/main.js src/js/onboarding.js src/js/ui.js src/js/home-view-model.js tests/demo-runtime.test.mjs
git commit -m "feat: make demo startup deterministic"
```

## Task 5: Add safe reset, preflight, and launch scripts

**Files:**

- Create: `demo/scripts/Reset-DemoProfile.ps1`
- Create: `demo/scripts/Test-DemoPreflight.ps1`
- Create: `demo/scripts/Start-MindCapDemo.ps1`
- Create: `demo/scripts/Test-DemoGoldenPath.ps1`

- [ ] **Step 1: Implement the reset guard**

Resolve these paths with `Resolve-Path`/`[IO.Path]::GetFullPath`:

```powershell
$workspace = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$runtimeRoot = [IO.Path]::GetFullPath((Join-Path $workspace 'demo\.runtime'))
$profile = [IO.Path]::GetFullPath((Join-Path $runtimeRoot 'profile'))
```

Before any recursive removal:

- require `$profile.StartsWith($runtimeRoot, [StringComparison]::OrdinalIgnoreCase)`;
- require `$runtimeRoot.StartsWith($workspace, [StringComparison]::OrdinalIgnoreCase)`;
- refuse if `$profile -eq $runtimeRoot` or `$runtimeRoot -eq $workspace`;
- stop a running `mindcap` process only after confirming its executable is under this workspace.

Then remove only `$profile`, recreate it, and print the resolved path.

- [ ] **Step 2: Link models without copying personal data**

The launcher should create `demo/.runtime/profile/models` as a directory junction to `%APPDATA%\MindCap\models` after verifying:

- target path is exactly a `models` directory;
- E4B exists;
- required live STT, Silero VAD, Cohere fallback, Parakeet GGUF, and embedding model files exist;
- no transcript, notes, database, config, log, or recording file is traversed or copied.

The junction is developer tooling, not application architecture. Never run the model downloader during a filming session.

- [ ] **Step 3: Implement preflight checks**

`Test-DemoPreflight.ps1` must fail non-zero when any item is missing:

- Rust, Cargo, Node, npm;
- expected Windows audio input and output devices;
- `Models/gemma-4-E4B-it-Q4_K_M.gguf` or the approved model in the linked model directory;
- native runtime DLLs needed by the app and ASR worker;
- `mindcap-asr-worker.exe`;
- at least 20 GiB free on the build drive and 5 GiB free on the demo-profile drive;
- demo profile path is outside `%APPDATA%\MindCap`;
- no existing demo database contains a non-`demo-` session ID;
- Windows notifications/Focus Assist filming reminder is acknowledged;
- capture resolution is at least 1920×1080.

Print a compact PASS/FAIL table and the exact recovery command for each failed check.

- [ ] **Step 4: Implement the launcher**

Set only for the child process:

```powershell
$env:MINDCAP_DEMO_MODE = '1'
$env:MINDCAP_DATA_DIR = $profile
$env:MINDCAP_SPECULATIVE_STT = 'off'
```

Use E4B, run the preflight, then launch:

```powershell
npm run tauri dev
```

Do not set global/user environment variables. Clear the process-scoped variables in a `finally` block.

- [ ] **Step 5: Add the verification wrapper**

`Test-DemoGoldenPath.ps1` runs:

```powershell
node --test tests/*.test.mjs
cargo test --manifest-path src-tauri/Cargo.toml --bin mindcap --no-default-features
cargo build --manifest-path src-tauri/Cargo.toml --bin mindcap-asr-worker --no-default-features
```

It then prints the manual matrix from Task 8 and the log location. It must not claim manual checks have passed.

- [ ] **Step 6: Run reset and preflight twice**

Expected: both repeated runs succeed, the database stays at four seeded sessions, and no junction or profile path points at the real database.

- [ ] **Step 7: Commit**

```powershell
git add demo/scripts
git commit -m "chore: automate repeatable MindCap demos"
```

## Task 6: Create the live meeting and screen-context fixtures

**Files:**

- Create: `demo/fixtures/northstar-meeting-script.md`
- Create: `demo/fixtures/context/northstar-release-plan.txt`

- [ ] **Step 1: Write a 45-second meeting script**

Use two speakers and natural short turns:

```text
REMOTE: Morning. The Northstar beta still opens on the eighteenth of August.
LOCAL: Yes. Maya owns the onboarding copy, and Daniel is checking Windows signing.
REMOTE: Priya has eight beta customers to recruit before Friday.
LOCAL: The only blocker is SmartScreen reputation. Transcript quality is already cleared.
REMOTE: Great. Let's review readiness Friday at half past three.
LOCAL: Agreed. I'll send the recap and owners after this call.
```

The document must also include:

- when to start Quick Record;
- which lines are played as system audio and which are spoken into the microphone;
- a five-second silence before stopping;
- acceptable transcript variants for “18 August,” “SmartScreen,” and “15:30”;
- a reminder not to use real names or project facts during retakes.

- [ ] **Step 2: Write the synthetic context document**

The text file contains the same facts as a believable release plan plus headings, owners, dates, and a short customer-feedback section. It must not contain credentials, URLs, email addresses, or real company information.

- [ ] **Step 3: Rehearse capture**

Open the text file in Notepad, leave it foreground for at least one Ledger polling interval, return to MindCap, and confirm Activity shows a text-only capture. If UI Automation does not expose the text reliably, use the pre-seeded context events for the final Activity video and keep the live capture as optional B-roll.

- [ ] **Step 4: Commit**

```powershell
git add demo/fixtures/northstar-meeting-script.md demo/fixtures/context/northstar-release-plan.txt
git commit -m "docs: add synthetic demo narratives"
```

## Task 7: Perform the filming-resolution product polish pass

**Files:**

- Modify only as required: `src/index.html`
- Modify only as required: `src/css/layout.css`
- Modify only as required: `src/css/home.css`
- Modify only as required: `src/css/components.css`
- Modify only as required: `src/css/live.css`
- Modify only as required: `src/css/chat.css`
- Modify only as required: `src/css/people.css`
- Modify only as required: `src/css/activity.css`
- Modify only as required: `src/js/home-renderer.js`
- Modify only as required: `src/js/sessions.js`
- Modify only as required: `src/js/live.js`
- Modify only as required: `src/js/notes.js`
- Modify only as required: `src/js/chat.js`
- Modify only as required: `src/js/people.js`
- Modify only as required: `src/js/ledger.js`
- Modify: `tests/ui-layout-contract.test.mjs`

- [ ] **Step 1: Lock the filming viewport**

Use:

- Windows display scale: 100% where practical;
- app content: 1600×900 inside a 2560×1440 capture canvas;
- light theme;
- expanded sidebar;
- no browser/devtools/terminal visible;
- cursor at standard size with no novelty effects.

- [ ] **Step 2: Review every required surface**

For each surface, capture a still and check:

- no horizontal scrollbar or nested vertical scrollbar;
- no clipped title, button, tooltip, or progress state;
- no empty pane that looks broken;
- no stale loading spinner;
- no raw model filename dominating the primary content;
- no cloud/API-key copy visible in a privacy-focused shot;
- no inline debug text, test label, generic empty-state copy, or mojibake;
- no real filesystem path or username;
- focus, hover, disabled, processing, success, and error states remain legible;
- Light Academia tokens and local fonts remain consistent.

- [ ] **Step 3: Apply only evidence-backed fixes**

Do not redesign working surfaces wholesale. Prefer:

- copy clarification;
- spacing and overflow corrections;
- deterministic empty/loading/success states;
- progress/status alignment;
- hiding developer-only diagnostics from the main visual hierarchy;
- consistent button widths and icon alignment;
- making `Local` and `On-device` status readable without showing a filename.

- [ ] **Step 4: Extend the layout contract**

Add assertions for any DOM invariant introduced by the polish pass. Keep the existing guarantees:

- one application sidebar;
- no old recording island;
- no duplicate IDs;
- session, People, and Chat views remain single-pane content layouts;
- the local logo remains used.

- [ ] **Step 5: Test both themes**

The final videos use light mode, but every source change must still be inspected in dark mode. Dark mode must read as a warm midnight study, not a black terminal.

- [ ] **Step 6: Run frontend verification**

```powershell
node --test tests/*.test.mjs
Get-ChildItem src\js -Filter *.js | ForEach-Object {
    node --check $_.FullName
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
```

Expected: all tests pass.

- [ ] **Step 7: Commit**

Stage only files actually changed:

```powershell
git add src tests/ui-layout-contract.test.mjs
git commit -m "fix: polish MindCap golden demo surfaces"
```

## Task 8: Qualify the golden demo path

**Files:**

- Modify: `demo/README.md`
- Modify: `demo/scripts/Test-DemoGoldenPath.ps1`

- [ ] **Step 1: Complete the automated gate**

Run:

```powershell
.\demo\scripts\Reset-DemoProfile.ps1
.\demo\scripts\Test-DemoPreflight.ps1
.\demo\scripts\Test-DemoGoldenPath.ps1
```

Expected: all automated checks pass.

- [ ] **Step 2: Start from the approved launcher**

```powershell
.\demo\scripts\Start-MindCapDemo.ps1
```

Expected:

- onboarding does not appear;
- Home appears in light mode;
- sidebar is expanded;
- exactly four synthetic historical sessions are visible;
- the sidebar reports local/on-device execution;
- no real session title appears.

- [ ] **Step 3: Run the manual acceptance matrix**

| Flow | Pass condition | Failure condition |
|---|---|---|
| Home | Brief, focus signals, and recent meetings all use Northstar data | empty or real data |
| My Notes | four sessions render; filters/counts agree | duplicate/missing rows |
| Session detail | transcript, personal notes, AI notes, labels, people render | clipped/blank pane |
| Quick Record start | button changes state in ≤2 s and waveform responds | no state or frozen waveform |
| Live transcript | local/system speech appears with stable speaker/source labels | stale prior transcript or no commits |
| Quick Record stop | session finalizes without app restart | endless recording/processing state |
| Quality ASR | progress advances and final transcript replaces or upgrades draft | silent failure or lost transcript |
| Notes | local generation completes; output contains owners/date/blocker | unsupported invented fact |
| Refine | “make this executive and concise” visibly changes notes | unchanged or leaked reasoning |
| People | Maya, Daniel, Priya and their linked work/actions render | generic/empty cards |
| Chat | “What is blocking Northstar, and who owns the next steps?” is grounded | hallucination or unsupported certainty |
| Activity | Northstar context appears as text metadata, never screenshot pixels | image/pixel capture or unrelated content |
| Offline | golden path works with external network unavailable after models are present | attempted cloud dependency |
| Restart | reset + relaunch restores the same four-session state | nondeterministic residue |

- [ ] **Step 4: Check logs and outbound connections**

After the rehearsal:

```powershell
Select-String -Path .\demo\.runtime\profile\logs\mindcap_v2.log -Pattern 'ERROR|panic|failed' -CaseSensitive:$false
$pid = (Get-Process mindcap).Id
Get-NetTCPConnection -OwningProcess $pid -ErrorAction SilentlyContinue |
    Where-Object { $_.RemoteAddress -notin @('127.0.0.1','::1','0.0.0.0','::') }
```

Expected:

- no unexplained app error;
- no external connection during the local golden path.

Document an explanation for any benign warning. Do not suppress a real failure to make the gate green.

- [ ] **Step 5: Run three consecutive rehearsals**

Run `Reset-DemoProfile.ps1` before each rehearsal so the live recording created by one run cannot affect the next. All three must pass without manual database edits before filming begins.

- [ ] **Step 6: Record qualification results**

Add a dated table to `demo/README.md` with:

- commit SHA;
- model filename;
- GPU and VRAM;
- rehearsal pass count;
- median warm launch time;
- live transcript first-commit time;
- quality-transcript completion time;
- note-generation time;
- chat-answer time;
- known harmless warnings.

- [ ] **Step 7: Commit**

```powershell
git add demo/README.md demo/scripts/Test-DemoGoldenPath.ps1
git commit -m "test: qualify MindCap demo golden path"
```

## Task 9: Write precise storyboards and narration

**Files:**

- Create: `demo/storyboards/01-mindcap-in-90-seconds.md`
- Create: `demo/storyboards/02-conversation-to-notes.md`
- Create: `demo/storyboards/03-local-work-memory.md`
- Create: `demo/storyboards/04-screen-context-privacy.md`

- [ ] **Step 1: Use a common shot schema**

Every shot row contains:

| Field | Meaning |
|---|---|
| Time | start/end in master |
| Picture | exact view, click, scroll, or state |
| Narration | final spoken sentence |
| Overlay | concise on-screen copy |
| Audio | app/system/voiceover treatment |
| Take notes | cursor landing point and edit handle |
| Proof | product claim visibly supported |

- [ ] **Step 2: Storyboard video 01**

Required sequence:

1. Home already populated.
2. “Everything stays on this machine” with Local/On-device visible.
3. Quick Record and responsive waveform.
4. A short live transcript commit.
5. Hard cut to completed Northstar notes.
6. One grounded chat answer.
7. Activity text-only context.
8. End card: “Private meeting memory. Entirely local.”

Do not wait through full ASR or generation in this overview.

- [ ] **Step 3: Storyboard video 02**

Show the real 45-second scripted meeting, stop, draft-to-quality transition, local note generation, and one refinement. Include a labelled time-compression edit for processing.

- [ ] **Step 4: Storyboard video 03**

Open from Home, move through My Notes to People, then ask Chat:

> What is blocking Northstar, and who owns the next steps?

The answer must name SmartScreen reputation, Maya, Daniel, Priya, and supported next steps without inventing a new owner.

- [ ] **Step 5: Storyboard video 04**

Open the synthetic release-plan document, explain that MindCap reads accessible text rather than pixels, then show Activity and the local privacy controls. Avoid claiming cross-platform Ledger support; current capture is Windows UI Automation.

- [ ] **Step 6: Apply claim discipline**

Allowed:

- local-first;
- on-device transcription and note generation;
- microphone plus Windows system audio;
- text-only screen context;
- password-manager and sensitive-surface filtering;
- Windows demo.

Disallowed:

- “zero network code exists”;
- “works identically on macOS”;
- “perfect transcription”;
- “no data can ever leave the device” when custom integrations/cloud mode exist;
- unqualified speed claims from one machine.

- [ ] **Step 7: Commit**

```powershell
git add demo/storyboards
git commit -m "docs: storyboard MindCap demo video set"
```

## Task 10: Prepare the filming workstation

**Files:**

- Modify: `demo/README.md`

- [ ] **Step 1: Record the capture profile**

Preferred master:

- 2560×1440 canvas;
- 60 fps capture;
- lossless or visually lossless intermediate;
- 48 kHz audio;
- separate tracks for app/system audio, microphone, and later voiceover;
- no webcam;
- no music during capture.

If OBS is unavailable, use another recorder only if it provides separate audio tracks and a clean 1440p master. Do not install or change system-wide software without the user's approval.

- [ ] **Step 2: Sanitize the desktop**

- enable Focus Assist/Do Not Disturb;
- close mail, chat, calendars, terminals, and unrelated browser tabs;
- hide desktop icons and auto-hide the taskbar;
- set a neutral warm wallpaper in case the desktop appears;
- disable password managers and notification overlays from the capture region;
- confirm the system clock/timezone is not shown;
- close the real MindCap profile before launching demo mode.

- [ ] **Step 3: Warm the local engines**

Before the first recorded take:

- launch through `Start-MindCapDemo.ps1`;
- generate one disposable demo chat answer;
- complete one short ASR rehearsal;
- restart the app without resetting the profile;
- verify the first filmed state is clean.

Do not record model download, shader/toolchain compilation, or first-run dependency setup.

- [ ] **Step 4: Calibrate audio**

- system meeting clip peaks near `-12 dBFS`;
- microphone peaks near `-9 dBFS`;
- no clipping;
- no room notification sounds;
- five seconds of room tone captured for editing;
- waveform visibly responds to both source types.

- [ ] **Step 5: Add the workstation checklist to the runbook**

The operator must be able to complete it in under five minutes before every filming session.

- [ ] **Step 6: Commit**

```powershell
git add demo/README.md
git commit -m "docs: add MindCap filming workstation checklist"
```

## Task 11: Film and log clean takes

**Files:**

- Generated and ignored: `demo/captures/`
- Modify: `demo/README.md`

- [ ] **Step 1: Use a take naming convention**

```text
demo/captures/01-overview/01-home-take-01.mkv
demo/captures/01-overview/02-recording-take-01.mkv
demo/captures/02-recording-to-notes/...
```

- [ ] **Step 2: Capture handles**

For every shot:

- hold the opening state for three seconds;
- perform one deliberate action;
- hold the result for three seconds;
- move the cursor away from important copy;
- leave five seconds after generated output completes.

- [ ] **Step 3: Capture risky operations separately**

Record these as isolated takes:

- recording start;
- recording stop;
- first live transcript commit;
- quality transcript completion;
- notes generation completion;
- refinement completion;
- chat generation;
- live Ledger capture.

This allows failed or slow operations to be replaced without recreating an entire video.

- [ ] **Step 4: Log each take**

In `demo/README.md`, record:

- take filename;
- commit SHA;
- pass/fail;
- visible issue;
- whether processing time will be compressed;
- exact source audio used.

- [ ] **Step 5: Complete the privacy review before editing**

Review every frame at normal playback and the opening/closing frame of every cut. Reject any take containing real data, a notification, a secret, a username/path, a private browser tab, or unexplained app error.

## Task 12: Edit, caption, and export

**Files:**

- Create: `demo/captions/01-mindcap-in-90-seconds.srt`
- Create: `demo/captions/02-conversation-to-notes.srt`
- Create: `demo/captions/03-local-work-memory.srt`
- Create: `demo/captions/04-screen-context-privacy.srt`
- Generated and ignored: `demo/exports/`

- [ ] **Step 1: Edit picture before voiceover**

Use straight cuts and restrained ease transitions. Avoid zoom punches, glitch effects, fake keystroke overlays, and stock “AI” particles. Preserve MindCap's quiet Light Academia tone.

- [ ] **Step 2: Compress waits honestly**

When a processing wait is shortened:

- keep the real start and real completion states;
- use a clean cut or subtle dissolve;
- add `Processing time shortened` when the edit could otherwise imply instant completion.

- [ ] **Step 3: Record voiceover**

- conversational UK English unless the user chooses another voice;
- 145–165 words per minute;
- 48 kHz WAV master;
- no absolute speed claim;
- never speak over a critical live transcript line.

- [ ] **Step 4: Create accurate captions**

Captions must:

- match final narration verbatim;
- use no more than two lines;
- avoid covering app controls or generated notes;
- retain `on-device`, `SmartScreen`, `Parakeet`, and `MindCap` spelling.

- [ ] **Step 5: Export masters**

Required:

```text
demo/exports/01-mindcap-in-90-seconds-master.mp4
demo/exports/02-conversation-to-notes-master.mp4
demo/exports/03-local-work-memory-master.mp4
demo/exports/04-screen-context-privacy-master.mp4
```

Delivery encoding:

- H.264 High Profile;
- 1920×1080;
- 30 fps or 60 fps matching the approved edit cadence;
- yuv420p;
- AAC 48 kHz, 192 kbps;
- loudness near `-14 LUFS` integrated and true peak below `-1 dBTP`;
- fast-start metadata for web playback.

Example FFmpeg delivery pass:

```powershell
ffmpeg -i .\demo\exports\01-edit-master.mov `
  -c:v libx264 -profile:v high -pix_fmt yuv420p -crf 18 -preset slow `
  -movflags +faststart -c:a aac -b:a 192k -ar 48000 `
  .\demo\exports\01-mindcap-in-90-seconds-master.mp4
```

- [ ] **Step 6: Commit tracked editorial assets**

```powershell
git add demo/captions demo/storyboards demo/README.md
git commit -m "docs: finalize MindCap demo editorial package"
```

## Task 13: Final release review and architecture documentation

**Files:**

- Modify: `AGENTS.md`
- Modify: `demo/README.md`

- [ ] **Step 1: Run the final software gate from a clean demo profile**

```powershell
.\demo\scripts\Reset-DemoProfile.ps1
.\demo\scripts\Test-DemoPreflight.ps1
.\demo\scripts\Test-DemoGoldenPath.ps1
```

Then run:

```powershell
cargo build --manifest-path src-tauri/Cargo.toml --bin mindcap
npm run tauri dev
```

Expected: the default CUDA/local-LLM build and normal dev launch succeed. The no-default-feature suite is not a substitute for this final production-shaped build.

- [ ] **Step 2: Verify normal mode is unchanged**

Launch without `MINDCAP_DEMO_MODE` or `MINDCAP_DATA_DIR` and verify:

- normal profile resolution still uses `%APPDATA%\MindCap`;
- existing user data remains untouched;
- onboarding behavior depends on the normal localStorage flag;
- sidebar and theme preferences restore normally;
- no synthetic `demo-` session appears.

Do not browse or film the contents of the normal profile.

- [ ] **Step 3: Review each exported video**

For every master:

- correct duration and resolution;
- readable UI at 100% playback;
- clean first and last frame;
- no dropped/stuttered frames;
- no clipped or pumping audio;
- captions synchronized;
- no real/private data;
- all claims supported by the visible product;
- no experiment, 12B, cloud, or macOS claim slipped into narration;
- “processing shortened” disclosed where required.

- [ ] **Step 4: Update the living architecture document**

Add a concise `Demo runtime` section to `AGENTS.md` covering:

- `MINDCAP_DATA_DIR`;
- `MINDCAP_DEMO_MODE`;
- synthetic seeding;
- model-directory junction used only by developer scripts;
- production behavior when variables are absent;
- privacy rule that demo mode must never read the normal database.

- [ ] **Step 5: Record final artifact hashes**

In `demo/README.md`:

```powershell
Get-FileHash .\demo\exports\*-master.mp4 -Algorithm SHA256
```

Record filename, duration, resolution, size, and SHA-256 for each approved master.

- [ ] **Step 6: Commit source and documentation**

```powershell
git status --short
git add AGENTS.md demo/README.md
git status --short
git commit -m "feat: prepare MindCap for repeatable product demos"
```

Before committing, confirm neither pre-existing untracked path is staged.

## Final acceptance gate

The work is complete only when all conditions are true:

- Automated frontend and Rust gates pass.
- Default CUDA/local-LLM build launches.
- Three consecutive golden-path rehearsals pass.
- Demo reset cannot target the normal profile.
- Demo database contains only synthetic `demo-` sessions.
- No external network connection is required after local models are present.
- All four videos exist, play correctly, and pass privacy/claim review.
- A fresh operator can reproduce the demo using only `demo/README.md`.
- Normal MindCap startup and user data behavior remain unchanged.

## Self-review

- **Scope coverage:** The plan covers deterministic data, privacy isolation, live recording, local ASR/LLM, required product surfaces, rehearsal, filming, captions, exports, and final verification.
- **Architecture consistency:** Demo mode changes storage and startup only when explicit process-scoped environment variables are present; production defaults remain unchanged.
- **Safety:** Recursive deletion is restricted to a verified workspace child. The real database is neither copied nor queried by demo tooling. Model reuse is constrained to a models-only junction.
- **Product truthfulness:** Seeded history is synthetic, live feature footage remains real, and shortened waits are disclosed.
- **Known worktree condition:** Existing untracked benchmark results and `src-tauri/resources/` are preserved and excluded from demo commits unless the user separately puts them in scope.
