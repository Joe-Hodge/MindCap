# MindCap Pro Progressive Responsiveness Design

Date: 2026-04-29
Product: MindCap Pro
Status: Draft for review

## Thesis

MindCap Pro should be useful immediately and improve progressively.

The user never waits for the app to become useful; they only wait for it to become better.

This means Pro does not have a single blocking "finished" moment after recording stops. It has a staged local intelligence pipeline where the live transcript becomes the first usable artifact, and higher-quality processing enhances that artifact in the background.

## Scope

This spec applies only to MindCap Pro. Lite has split into independent development and should not constrain Pro's architecture, hardware posture, or UX decisions.

This spec covers:

- Post-recording transcript and intelligence pipeline.
- Pro responsiveness contract.
- GPU-first execution posture.
- User-visible status states.
- Failure and recovery behavior.
- Performance instrumentation needed before deeper optimization.

This spec does not cover:

- New visual redesign work.
- Cloud transcription or cloud note generation.
- Lite compatibility requirements.
- Full implementation sequencing. That belongs in the follow-up implementation plan.

## Product Contract

MindCap Pro must behave as if every expensive operation is optional enrichment over an already-usable session.

When recording stops:

1. The session is immediately visible and openable.
2. The live transcript is saved as the first transcript draft.
3. Search, copy, edit, chat scope, and note generation can operate on the available draft.
4. Retro transcription starts as a quality improvement job.
5. Speaker mapping, title generation, note generation, people extraction, ledger association, and memory indexing run as separate background jobs.
6. Any job can fail without corrupting or hiding the session.

The UI should communicate progress without forcing the user into a waiting state.

## Current Reality

The current app already has the core bones:

- Live ASR streams into the document view while recording.
- Retroactive Cohere Transcribe produces much higher quality output.
- Local LLM generation can produce notes and speaker mapping.
- Sessions are persisted locally.
- The frontend can show active recording state and session detail.

The main gap is orchestration. The app still treats post-recording processing too much like a synchronous finish pipeline. In practice, a Pro user should be able to use the live transcript immediately while higher-quality processing continues.

The second gap is hardware usage. The LLM path is CUDA-backed through `llama-cpp-2`, but current retro ASR and live ASR are configured with CPU providers. Pro should aggressively pursue GPU ASR and higher parallelism where stable.

## Pipeline Model

Each recording session should have an explicit processing pipeline with independent stages.

### Stage 0: Recording

Source of truth during recording:

- Live transcript buffer.
- Audio files being written.
- Session metadata.

User-visible behavior:

- Session document shows live transcript as it arrives.
- Recording state is controlled globally.
- No duplicate recording controls inside the document.

Failure behavior:

- If live ASR fails, recording continues.
- Audio remains the minimum recoverable artifact.
- UI reports live transcription unavailable, not recording failed.

### Stage 1: Immediate Draft

Triggered when recording stops.

Actions:

- Stop audio capture cleanly.
- Persist WAV paths and duration.
- Save accumulated live transcript as `draft` transcript.
- Mark session as usable.
- Emit a frontend event that the draft is ready.

User-visible behavior:

- Session opens immediately.
- Transcript area shows the draft.
- Status indicates that quality improvement is running.
- User can copy, edit, search, chat, and generate provisional notes from the draft.

Failure behavior:

- If draft transcript is empty, session still opens with audio and a recoverable "transcript pending" state.
- If persistence fails, emit a visible error and keep crash recovery available.

### Stage 2: Quality Transcript

Triggered after Stage 1.

Actions:

- Run retro ASR on recorded audio.
- Prefer GPU execution when available and stable.
- Fall back to CPU execution only when GPU ASR is unavailable or fails.
- Persist the quality transcript as a separate version before replacing any visible transcript.

User-visible behavior:

- Status indicates "Improving transcript".
- Progress should show meaningful phases, not a generic spinner.
- When done, the quality transcript becomes the default transcript.
- The UI should make the replacement understandable: "Transcript improved" is enough; full diff UI is not required initially.

Failure behavior:

- If retro ASR fails, keep the live draft as the transcript.
- Mark quality pass as failed with a retry action.
- Do not block notes, search, or manual edits.

### Stage 3: Speaker and Structure

Triggered after a usable transcript exists. This can run on the draft, then optionally rerun after the quality transcript.

Actions:

- Speaker mapping.
- Title extraction.
- Attendee extraction.
- Meeting type refinement if applicable.

User-visible behavior:

- These should feel like small upgrades to metadata, not a blocking phase.
- Speaker mapping should be confirmable and reversible.

Failure behavior:

- Invalid LLM JSON should log and degrade to no mapping.
- Overlong prompts should return controlled errors, never native process aborts.
- Metadata jobs should not affect transcript availability.

### Stage 4: Notes and Intelligence

Triggered manually or automatically depending on settings.

Actions:

- Generate notes.
- Extract people, action items, decisions.
- Link relevant ledger context.
- Index transcript and notes into memory.

User-visible behavior:

- Notes can be generated from whichever transcript version is currently best.
- If the quality transcript arrives after notes were generated from the draft, the UI can mark notes as "based on draft" and offer regeneration.

Failure behavior:

- Each intelligence job has independent retry.
- Failed extraction does not block transcript use.

## Transcript Versioning

The system should distinguish transcript versions instead of overwriting blindly.

Minimum model:

- `live_draft`: transcript accumulated during recording.
- `quality`: retro ASR transcript.
- `active`: pointer to the transcript currently shown by default.

Initial implementation can store these with simple file naming or metadata fields rather than a large schema refactor.

Recommended behavior:

- Save `live_draft` immediately.
- When `quality` completes, set `active = quality`.
- Preserve the draft for recovery and comparison.
- Manual user edits should never be silently overwritten by a later quality pass.

If the user edits the draft before the quality pass completes, the quality pass should either:

- Save as an alternate improved version and ask before replacing, or
- Merge only if no user edit timestamp is newer than the quality job start.

The first implementation should choose the safer option: do not overwrite user-edited transcript content without confirmation.

## Job State Model

Each session should expose job states to the frontend.

Suggested states:

- `idle`
- `queued`
- `running`
- `succeeded`
- `failed`
- `cancelled`
- `stale`

Suggested jobs:

- `draft_save`
- `retro_asr`
- `speaker_mapping`
- `title_generation`
- `notes_generation`
- `entity_extraction`
- `memory_indexing`

Each job should record:

- `job_name`
- `state`
- `started_at`
- `finished_at`
- `progress_percent`
- `message`
- `error`
- `input_version`
- `output_version`

The frontend should render this as compact document/session status, not as a complex job console.

## Hardware Posture

MindCap Pro should be hardware-forward.

Default assumptions:

- Modern NVIDIA GPU should be used when available.
- High-core-count CPUs should be used more aggressively than Lite.
- More memory and VRAM can be traded for lower latency.
- Compatibility fallbacks exist, but they do not define the Pro target.

Priority order:

1. GPU ASR for retro transcription.
2. Higher CPU thread count for CPU ASR fallback.
3. Parallel segment decoding where model/runtime constraints allow it.
4. GPU LLM inference remains default.
5. Background job scheduling prevents GPU/CPU contention from freezing the UI.

Open technical question:

- Confirm whether the current `sherpa-onnx` Rust integration can use CUDA or DirectML providers reliably on Windows for Cohere Transcribe. Current code configures ASR providers as CPU.

## Performance Targets

These targets are product targets, not guaranteed first-pass implementation numbers.

For a modern Pro machine such as RTX 4070-class GPU:

- Live draft availability after stop: under 2 seconds.
- Session openability after stop: under 2 seconds.
- Retro ASR balanced mode for 10-15 minute recording: target under 60-90 seconds.
- Retro ASR best mode for 10-15 minute recording: acceptable if slower, but the draft must remain usable.
- Notes from an existing transcript: visible streaming should start under 2 seconds after model warmup.

If GPU ASR is unavailable:

- CPU fallback should still save the live draft immediately.
- Quality pass may take several minutes, but it must be clearly background work.

## Performance Instrumentation

Before optimizing deeply, add timing and throughput logs.

Required per-stage metrics:

- Audio stop and file finalization time.
- Mixed WAV generation time.
- Draft transcript save time.
- VAD time.
- ASR decode time.
- ASR real-time factor.
- Segment count and speech duration.
- LLM model load time.
- Prompt token count.
- Prompt decode time.
- Generation tokens per second.
- Speaker mapping time.
- Notes generation time.
- Memory indexing time.

Recommended log shape:

```text
[perf][session_id][stage] key=value key=value duration_ms=1234
```

These logs should be easy to grep and eventually surface in a diagnostics panel.

## UX States

The UI should present processing as progressive status.

Session-level examples:

- `Recording`
- `Draft ready`
- `Improving transcript`
- `Improved transcript ready`
- `Generating notes`
- `Indexed`
- `Quality pass failed`

Transcript-level examples:

- `Live draft`
- `Improved`
- `Edited`
- `Improvement available`

The UI should avoid technical labels like "retro ASR" in user-facing copy. Use plain language: "Improving transcript" and "Improved transcript ready".

## Error Handling

Errors should be isolated by job.

Rules:

- Recording failure is critical.
- Draft persistence failure is critical.
- Retro ASR failure is recoverable.
- Speaker mapping failure is recoverable.
- Notes failure is recoverable.
- Entity extraction failure is recoverable.
- Memory indexing failure is recoverable.

Native inference asserts must be guarded by preflight checks wherever possible. The LLM batch/context crash found on 2026-04-29 is the model for this class of issue: validate inputs before calling native runtimes that may abort the process.

## Data Safety

Pro must remain local-first.

Rules:

- Audio does not leave the machine.
- Transcript drafts and quality transcripts are stored locally.
- GPU acceleration must use local runtimes.
- Cloud providers are not introduced for core transcription, summarization, or storage.
- Background jobs must be crash-recoverable.

## Implementation Boundaries

Recommended components:

- `processing_jobs`: backend job state tracking and progress events.
- `transcript_versions`: storage helpers for draft, quality, and active transcript versions.
- `asr_runtime`: hardware-aware ASR provider selection and benchmarking hooks.
- `perf`: structured timing helper.
- Frontend session status renderer using existing document/session UI.

The first implementation should avoid a broad redesign. It should use the current UI and add only status clarity where necessary.

## Rollout Strategy

Phase 1: Make the draft immediate.

- Persist live transcript on stop.
- Mark session usable immediately.
- Run existing retro ASR in background.
- Do not overwrite user edits.
- Add basic job status events.

Phase 2: Measure.

- Add performance logs for every pipeline stage.
- Capture real-time factor for ASR.
- Capture LLM token throughput.
- Use logs from real recordings to identify bottlenecks.

Phase 3: Pro acceleration.

- Test CUDA or DirectML ASR provider support.
- Increase CPU thread utilization for fallback.
- Benchmark parallel segment decoding.
- Select default Pro mode from evidence.

Phase 4: Progressive intelligence.

- Move speaker mapping, title generation, notes, people extraction, ledger linking, and indexing into independent background jobs.
- Add retry and stale-state handling.

## Decisions

Approved direction:

- Pro is no longer constrained by Lite.
- Pro should optimize for progressive usefulness.
- Live ASR becomes the first saved transcript, not just a preview.
- Quality retro transcription becomes an enhancement pass.
- Heavy intelligence jobs are background enrichments.
- Hardware acceleration is a Pro priority.

## Risks

- GPU ASR provider may not be reliable through the current Rust/sherpa-onnx integration.
- Parallel ASR may increase memory pressure or runtime conflicts.
- Transcript replacement can conflict with user edits.
- Too many visible job states could make the UI feel busy.
- Aggressive GPU use could contend with local LLM generation.

Mitigations:

- Add instrumentation before optimizing.
- Keep UI status compact.
- Preserve transcript versions.
- Use hardware-aware defaults.
- Treat GPU ASR as preferred, not assumed, until benchmarked.

## Open Questions

1. Can Cohere Transcribe through `sherpa-onnx` use CUDA or DirectML from the Rust integration on Windows?
2. What is the best Pro default: balanced GPU ASR or fastest acceptable ASR plus optional best pass?
3. Should notes auto-regenerate when an improved transcript replaces a draft, or should the UI offer a manual regeneration prompt?
4. How much transcript version history should be retained by default?

## Acceptance Criteria

The design is successful when:

- A stopped recording becomes openable and useful immediately from the live draft.
- Retro transcription can run without blocking session use.
- Failed enrichment jobs do not break the session.
- User edits are not overwritten silently.
- The app records per-stage timings sufficient to identify real bottlenecks.
- Pro has a clear path to GPU-first ASR and higher-throughput local processing.
