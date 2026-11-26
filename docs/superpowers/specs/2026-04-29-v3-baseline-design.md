# MindCap v3 Baseline Design

Date: 2026-04-29
Product: MindCap Pro
Target version: 3.0-beta
Status: Draft for review

## Thesis

MindCap v3 is the clean Pro baseline.

The app should feel like one coherent local intelligence product, not a collection of redesigned screens sitting on top of older recording, live preview, and session-detail machinery. The v3 baseline is not a feature expansion. It is a reset of product boundaries, version identity, and runtime ownership so future polish work starts from a stable surface.

The guiding product idea remains:

The user never waits for the app to become useful; they only wait for it to become better.

## Background

The recent UI rebuild successfully moved MindCap toward the intended streamlined product: Home, My Notes, People, Chat, Activity, and Settings with the session document as the main work surface.

However, several bugs show old implementation paths are still influencing the new product:

- Obsolete recording chrome survived after live text became the primary recording surface.
- Legacy live waveform code kept running after its UI no longer made product sense.
- Live session auto-scroll affected normal session reading.
- Note generation exposed model reasoning because streaming and final-save sanitization were incomplete.
- Version labels and architecture docs still describe older product states.

These are not isolated visual defects. They are symptoms of unclear ownership between recording state, live transcription state, session rendering, and post-recording processing.

## Scope

This project applies only to MindCap Pro. Lite has split into independent development and should not drive v3 decisions.

This project covers:

- Establishing `3.0-beta` as the visible app baseline.
- Removing or explicitly quarantining old UI/runtime paths from the Pro app.
- Clarifying frontend ownership boundaries for recording, live transcription, sessions, notes, and app navigation.
- Updating docs and metadata that still describe the old architecture.
- Adding regression checks for the ghost class of bugs.
- Preserving existing working features while reducing accidental behavior.

This project does not cover:

- Adding new UI features.
- Redesigning the visual language again.
- Replacing the storage model wholesale.
- Solving GPU ASR performance in full.
- Reintegrating Lite into this repository.
- Shipping a public release installer.

## Product Shape

MindCap v3 should collapse the product around a small number of clear surfaces:

- **Home**: daily operating surface and quick memory entry.
- **My Notes**: session library and session document.
- **People**: relationship intelligence derived from sessions.
- **Chat**: memory query surface.
- **Activity**: ledger and timeline surface.
- **Settings**: configuration, local AI, privacy, capture, and diagnostics.

The session document is the central artifact. It contains:

- Private user notes.
- AI notes.
- Transcript.
- Processing state.
- Speaker confirmation where relevant.

It should not contain duplicate recording controls or visualizers that compete with the transcript. Recording is global. The session document displays the result.

## Version Baseline

All visible labels should converge on `3.0-beta`. Package metadata that requires semantic versioning should use `3.0.0-beta`.

Targets:

- Tauri config version: `3.0.0-beta`.
- Frontend package version: `3.0.0-beta`.
- Cargo package version: `3.0.0-beta`.
- UI version label: `v3.0-beta`.
- Docs: describe MindCap v3 Pro as the current architecture.

The product name remains `MindCap`.

## Runtime Ownership

### Recording State

Recording state should have one frontend owner.

Responsibilities:

- Poll active recording status.
- Update the sidebar Quick Record control.
- Open the active session when explicitly requested or when a new recording begins/stops.
- Clear live state immediately when recording stops.

Non-responsibilities:

- Rendering transcript bubbles.
- Managing notes.
- Driving session document scroll outside live recording.

### Live Transcription State

Live transcription should only affect the session document when all of these are true:

- Detail view is active.
- The current session is the active live session.
- Incoming events belong to that session or lack session identity only while a live session is active.

Auto-scroll is allowed only in this state. Reading a completed session must never be auto-scrolled by stale live events, timers, or polling.

### Session Rendering

Session rendering should be deterministic from session data:

- Opening a non-live session should render content and then leave scroll position alone, preferably at the top unless the user navigated internally.
- Opening a live session may attach live transcript behavior.
- Completed sessions should not initialize live scroll controllers.
- Detail view buttons should reflect artifact state: draft transcript, quality transcript, generated notes, export options.

### Notes Generation

Notes generation is an artifact pipeline, not a chat stream.

Rules:

- Prompts must ask for final Markdown only.
- Frontend streaming must not reveal hidden reasoning markers.
- Backend final-save must sanitize or reject reasoning-only output.
- The stored note artifact must be clean even if the streamed path misbehaves.
- Missing action items or decisions must be stated plainly, not hallucinated.

## Ghost Removal Audit

The implementation pass should audit and classify old paths into three categories.

### Delete

Remove code that no longer maps to a v3 product behavior.

Examples to verify:

- Obsolete waveform DOM, CSS, and animation code.
- Old recording banner paths if the sidebar/tray/session state fully replace them.
- Dead pywebview references, old monolithic frontend files, or unused style imports.
- Unused live preview/debug surfaces that are not part of Pro v3.

### Quarantine

Keep code that is intentionally parked but should not leak into runtime behavior.

Examples:

- Voice DNA / diarization worker code parked due ORT and Sherpa runtime conflict.
- Lite-only cfg paths while the repository still compiles with the `lite` feature, if removal is not part of this project.

Quarantined code must have explicit comments explaining why it remains.

### Preserve

Keep current working features that are part of v3.

Examples:

- Live ASR into the session document.
- Retroactive high-quality transcription.
- AI notes and refinement.
- Local chat over notes and transcripts.
- People extraction.
- Ledger screen context.
- Local model management.

## Files And Boundaries

Frontend files that need focused review:

- `src/index.html`: remove stale hidden surfaces and ensure view structure matches v3.
- `src/js/ui.js`: app navigation and global recording status only.
- `src/js/live.js`: live transcript events and live-only rendering only.
- `src/js/sessions.js`: session list/detail rendering only.
- `src/js/notes.js`: transcribe, note generation, refinement, copy/export.
- `src/js/main.js`: initialization and bridge wiring only.
- `src/css/layout.css`: app shell and sidebar only.
- `src/css/live.css`: live transcript details only.
- `src/css/components.css`: shared components, no stale page-specific leftovers.

Backend/documentation files that need focused review:

- `src-tauri/tauri.conf.json`
- `src-tauri/Cargo.toml`
- `package.json`
- `AGENTS.md`
- `docs/`
- Tauri command registration and feature gates in `src-tauri/src/main.rs` and `commands.rs`

## Regression Checks

The v3 baseline should add or document repeatable checks for:

- No `pywebview` references in active frontend code.
- No obsolete waveform/session visualizer classes in the session detail path.
- No normal session auto-scroll when no recording is active.
- No note artifact saved with `Thinking Process`, `<think>`, or similar reasoning markers.
- Version labels match `3.0-beta`.
- `cargo check --bin mindcap -j 4` passes without warnings.
- `cargo test --bin mindcap -j 4` passes.
- Main frontend modules pass `node --check`.

Where browser verification is practical, inspect:

- My Notes list.
- Completed session detail.
- Active recording session detail.
- Note generation state.
- Quick Record idle and recording states.

## Migration And Compatibility

Existing user data must remain readable.

The v3 baseline may change UI behavior and metadata labels, but it must not require users to delete:

- Existing recordings.
- Existing transcripts.
- Existing notes.
- Existing session metadata.
- Existing model downloads.
- Existing journal entries.

If a stale artifact format is discovered, prefer read compatibility plus forward writes in the new format.

## Risks

- Removing code that still supports an edge path, especially around recording recovery or import.
- Tightening live-session guards too aggressively and preventing legitimate live transcript updates.
- Treating Lite feature-gated code as dead when it still affects compilation.
- Over-refactoring large files and creating regressions unrelated to the v3 baseline.

Mitigation:

- Make small commits by boundary.
- Verify after each commit.
- Prefer deleting proven-dead code over speculative architecture rewrites.
- Leave explicit quarantine comments for dormant but intentional code.

## Acceptance Criteria

The v3 baseline is complete when:

- The app visibly identifies as `MindCap v3.0-beta`.
- Current architecture docs describe the real Pro app.
- Completed sessions can be read without unexpected scrolling or live UI interference.
- Recording state has one clear global control path.
- The session document contains no obsolete recording visualizer/chrome.
- Note artifacts do not expose model reasoning.
- Known old UI ghosts are deleted or quarantined with comments.
- Pro build and tests pass cleanly.
