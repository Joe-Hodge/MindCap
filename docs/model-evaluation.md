# MindCap Model Evaluation Doctrine

MindCap is a local-first AI product. Model choices are product decisions, not experiments that happen to work once on a developer machine.

## Prime Rule

No model becomes a MindCap default because it feels good, is trending, or performs well on a public leaderboard. A model becomes a default only after it passes MindCap's internal benchmark, app regression, hardware, privacy, and manual acceptance gates.

Every default must be able to answer:

- What exact artifact is running?
- What license permits its use?
- What hardware class can run it?
- What MindCap jobs was it tested against?
- What failures were observed?
- Why is it better than the previous default?
- What model should be used if it fails on lower-end hardware?

## Model Court

All candidate models move through the same promotion path:

1. Candidate intake
2. LLM benchmark harness
3. App-level AI regression
4. Hardware and local-only verification
5. Manual product acceptance
6. Decision record
7. Approved model registry update

Possible outcomes:

- `promote`: Approved as the default or a named fallback.
- `fallback`: Useful for a constrained hardware class, but not the default.
- `investigate`: Promising but blocked by one or more failures.
- `reject`: Not suitable for MindCap in its current artifact, prompt template, or runtime path.

## Gate 1: Candidate Intake

A candidate cannot enter serious evaluation until this metadata is known:

- Model family
- Exact GGUF filename
- Source repository URL
- License
- Quantization
- File size
- Context window
- Prompt template family
- Runtime path
- Expected RAM and VRAM class
- Commercial-use notes

Models with unclear licensing, cloud-only runtime paths, sidecar requirements, or missing artifact provenance are rejected before benchmarking.

## Gate 2: LLM Benchmark Harness

The benchmark harness tests whether the model can perform MindCap's core AI jobs. It is not a generic leaderboard substitute.

Required benchmark categories:

- Meeting notes from messy transcript
- Long noisy transcript summarization
- Grounded meeting Q&A
- Refusal when context is insufficient
- Action item extraction
- Decision extraction
- Speaker ambiguity handling
- Prompt crafting for a frontier model
- Ledger context compression
- Privacy and redaction discipline
- Structured JSON output
- Long-context degradation
- Latency, load time, tokens per second, RAM, and VRAM behavior

Promotion requirements:

- No privacy failures
- No hidden reasoning leakage
- No fabricated action items in grounded tests
- Valid structured output in schema tests
- No max-output truncation in core workflows
- Passing score on all critical cases
- Acceptable latency on target hardware

## Gate 3: App-Level AI Regression

The benchmark proves model capability. App regression proves MindCap integration.

Required app checks:

- Active model status reports the exact loaded GGUF.
- Notes generation works from fixture transcripts.
- Chat answers grounded questions from fixture sessions.
- Chat refuses missing facts.
- Structured extraction produces valid machine-readable output.
- Model switching does not silently keep an old loaded model.
- App restart loads the same configured model.
- Local mode works without cloud credentials.
- No audio, transcript, or notes data is sent to cloud services by default.

## Gate 4: Manual Product Acceptance

Manual acceptance tests whether the model is useful in the product, not just correct in a harness.

Each release-candidate default must be tested across realistic workflows:

- Short meeting
- Long meeting
- Noisy transcript
- Client or sales call
- Technical planning call
- Interview
- Imported audio or video
- Ledger-heavy context bundle
- Redacted sensitive context bundle

Manual review scores:

- Notes usefulness
- Chat usefulness
- Grounding discipline
- Structured extraction reliability
- Speed and responsiveness
- Failure clarity
- Privacy confidence
- Overall product trust

## ASR Positioning

Live ASR is a rough capture preview. It is not the transcript source of truth.

MindCap's product truth is:

- Live ASR: rough preview and capture confidence
- Retro ASR: source transcript
- LLM: notes, chat, synthesis, prompt compilation, and structured extraction

The benchmark system should not judge note quality from live ASR unless the test explicitly targets degraded-input resilience.

## Evidence Standard

Every default or fallback model must have a decision record in `docs/model-decisions/`.

The record must include:

- Candidate metadata
- Benchmark run path
- App regression result
- Manual acceptance status
- Known failures
- Decision outcome
- Rollback model
- Date of decision

If evidence is missing, the model is not approved.

## Release Checklist

Before publishing a build, the release owner must confirm:

- `benchmarks/models/approved-models.json` names the intended default artifact.
- The backend default model filename matches the registry default.
- The settings/sidebar model status is sourced from backend active status.
- The default model has a current LLM benchmark result.
- The default model has an app-level AI regression result or an explicit release-blocking gap.
- Manual acceptance notes exist for realistic MindCap workflows.
- The decision record links all evidence paths.
- The model license is compatible with commercial distribution.
