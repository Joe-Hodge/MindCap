# Model Evaluation System Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build MindCap's internal model evaluation system so every default model is promoted by evidence rather than intuition.

**Architecture:** The system is split into five mini-sprints. Sprint 1 defines the doctrine and decision records. Sprint 2 expands the LLM benchmark pack. Sprint 3 adds app-level AI regression fixtures. Sprint 4 adds reporting, registry, and release gates. Sprint 5 runs Gemma through the full process and records the default decision.

**Tech Stack:** Rust/Tauri v2, native `llama-cpp-2`, existing `llm_bench` binary, JSON manifests, Markdown reports, local fixture files.

---

## Mini-Sprint 1: Evaluation Doctrine And Decision Records

**Outcome:** MindCap has a written model promotion standard and an initial Gemma decision record.

**Files:**
- Create: `docs/model-evaluation.md`
- Create: `docs/model-decisions/2026-04-30-gemma-4-e4b-default-candidate.md`
- Modify: `docs/model_benchmarking.md`

- [ ] Add the model evaluation doctrine.
- [ ] Add the Gemma default-candidate decision record.
- [ ] Link `docs/model_benchmarking.md` to the doctrine and decision record.
- [ ] Verify the docs contain no unresolved placeholders.

**Done when:** A developer can explain why Gemma is a candidate, what evidence exists, and what evidence is still missing.

## Mini-Sprint 2: Benchmark Pack v1 Expansion

**Outcome:** The existing LLM harness covers MindCap's core product jobs.

**Files:**
- Modify: `benchmarks/llm/manifest.json`
- Modify: `benchmarks/llm/README.md`
- Modify as needed: `src-tauri/src/bin/llm_bench.rs`

- [ ] Add cases for long noisy transcript summarization.
- [ ] Add cases for action item extraction.
- [ ] Add cases for decision extraction.
- [ ] Add cases for speaker ambiguity handling.
- [ ] Add cases for Ledger context compression.
- [ ] Add cases for long-context degradation.
- [ ] Add per-case severity: `critical`, `major`, or `informational`.
- [ ] Add weighted scoring fields to manifest cases.
- [ ] Update the runner to include weighted score totals in `summary.json`.
- [ ] Update `README.md` with the Benchmark Pack v1 run command.

**Done when:** `cargo run --bin llm_bench -- --manifest ../benchmarks/llm/manifest.json --dry-run` validates the expanded manifest, and a Gemma run produces weighted summary output.

## Mini-Sprint 3: App-Level AI Regression Pack

**Outcome:** MindCap can test that the approved model works through real app integration paths.

**Files:**
- Create: `benchmarks/app-ai/fixtures/`
- Create: `benchmarks/app-ai/README.md`
- Create or modify: `src-tauri/src/bin/app_ai_regression.rs`
- Modify as needed: `src-tauri/src/llm.rs`
- Modify as needed: `src-tauri/src/session_store.rs`

- [ ] Add fixture session data for a short product meeting.
- [ ] Add fixture session data for a noisy long transcript.
- [ ] Add fixture session data for missing-context Q&A.
- [ ] Add fixture session data for privacy/redaction checks.
- [ ] Add a regression runner that loads fixture context from disk.
- [ ] Add a check that active model status reports the exact GGUF filename.
- [ ] Add a notes-generation check from fixture transcript.
- [ ] Add a grounded-Q&A check from fixture transcript.
- [ ] Add a refusal check for missing facts.
- [ ] Add a local-only check that no cloud credentials are required.

**Done when:** A single app regression command can run without live recording and produce pass/fail output for Gemma.

## Mini-Sprint 4: Approved Model Registry And Release Gates

**Outcome:** Model choices become explicit product configuration, not scattered defaults.

**Files:**
- Create: `benchmarks/models/approved-models.json`
- Create: `docs/model-registry.md`
- Modify: `src-tauri/src/llm.rs`
- Modify: `src-tauri/src/usage.rs`
- Modify: `src/js/settings.js`

- [ ] Add registry entries for `default`, `low_resource`, `experimental`, and `rejected`.
- [ ] Record evidence paths for every approved entry.
- [ ] Make the app default read from the approved registry or mirror its exact artifact values.
- [ ] Keep model status UI tied to backend active status.
- [ ] Add a release checklist section requiring model evidence.

**Done when:** The app default and docs agree on the exact approved model artifact and evidence path.

## Mini-Sprint 5: Gemma Full Evaluation And Default Decision

**Outcome:** Gemma either earns production default status or is downgraded with evidence.

**Files:**
- Create: `docs/model-decisions/2026-04-30-gemma-4-e4b-production-default.md`
- Create: `benchmarks/llm/results/<gemma-expanded-run>/`
- Create: `benchmarks/app-ai/results/<gemma-app-run>/`
- Modify: `benchmarks/models/approved-models.json`

- [ ] Run Gemma through expanded Benchmark Pack v1.
- [ ] Run Gemma through app-level AI regression.
- [ ] Record hardware metrics from the developer machine.
- [ ] Complete manual acceptance notes for at least five realistic workflows.
- [ ] Record known weaknesses and product mitigations.
- [ ] Promote, fallback, investigate, or reject Gemma.
- [ ] Update approved model registry based on the decision.

**Done when:** The default model can be defended with benchmark results, app regression output, hardware notes, and manual acceptance evidence.
