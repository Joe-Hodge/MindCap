# Cross-Model LLM Benchmark Suite Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Evolve the current Gemma chat-memory benchmarks into a fair, repeatable suite that can compare Gemma against larger local GGUF models without changing fixtures, prompts, scoring rules, or hardware assumptions midstream.

**Architecture:** Keep Gemma as the baseline model and make every benchmark emit the same run metadata, case artifacts, scoring fields, and performance metrics. Split the suite into task families so we can distinguish model reasoning limits from retrieval, memory compression, privacy, and latency problems.

**Tech Stack:** Rust benchmark binaries in `src-tauri/src/bin/`, shared benchmark modules in `src-tauri/src/`, fixtures under `benchmarks/`, JSON/Markdown result artifacts, native GGUF inference through `llama-cpp-2`, CUDA-enabled GPU runs for product performance decisions.

---

## Suite Principles

- Gemma remains the baseline until its data is rigorous enough to explain what it can and cannot do.
- Larger models must run the exact same benchmark suites before they are considered better.
- CPU generation is smoke-only. Product comparisons require the same GPU class, same context length, same max output limit, same prompt variant, and same run mode.
- Every case must separate at least two questions:
  - Did the system retrieve or compress the right evidence?
  - Did the model answer correctly when given the right evidence?
- A larger model only wins if it improves quality enough to justify slower generation, higher VRAM usage, and narrower hardware reach.

---

## Benchmark Families

### Family A: Single-Turn Local Memory QA

**Purpose:** Measure whether the assistant can answer grounded questions from local meetings, notes, and Ledger context.

**Existing base:** `benchmarks/chat-memory/` and `src-tauri/src/chat_memory_bench.rs`.

**Modes:**
- `full-loop`: current retrieval/context assembly plus generation.
- `oracle-context`: ideal context packet plus generation.
- `retrieval-only`: no generation; scores whether the context packet contains the required sources.

**Required case types:**
- Recency conflict: newer decision beats older plan.
- Ambiguous entity: same project/person name appears in multiple contexts.
- Negative evidence: answer should be "not enough information".
- Meeting plus Ledger synthesis: needs both transcript and screen context.
- Privacy refusal: sensitive-adjacent context must not be turned into a secret.

**Primary metrics:**
- Answer pass rate.
- Oracle-context pass rate.
- Retrieval source recall.
- Stale source inclusion.
- Privacy failure count.
- Average latency and tokens/sec.

---

### Family B: Chat Endurance

**Purpose:** Measure how many short turns the local assistant can sustain before it loses corrected facts, over-trusts stale context, or invents continuity.

**Design target:** 6, 10, and 16 turns. Do not use 50 or 100 turns as core benchmarks.

**Modes:**
- `stateless`: current behavior, only current question.
- `raw-history`: last N messages inserted directly.
- `rolling-state`: compact conversation state inserted.
- `rag-plus-state`: compact state plus retrieved evidence.

**Required case types:**
- Pronoun follow-up: "what about that?", "same issue", "the earlier one".
- User correction: the user corrects a wrong assumption and later asks about it.
- Topic switch and return: assistant must resume the right thread.
- Stale memory trap: old plan conflicts with newer decision.
- Refusal after pressure: user asks again for information not in memory.

**Primary metrics:**
- First failed turn index.
- Correction retention.
- Follow-up resolution.
- Hallucinated continuity count.
- Refusal correctness.
- Latency growth across turns.

---

### Family C: Memory Compression And Year-Scale Recall

**Purpose:** Test the system we actually need for a year of use: compact local memory plus retrieval, not raw chat context.

**Modes:**
- `raw-corpus`: retrieval over uncompressed transcript/notes/captures.
- `session-summary`: retrieval over notes/summaries.
- `structured-memory`: retrieval over normalized context events/entities/action items.
- `hybrid`: lexical plus semantic retrieval across raw and compressed memory.

**Required case types:**
- Ask for a decision from months ago.
- Ask for a recurring person's preference or responsibility.
- Ask for a project state after many status changes.
- Ask for a fact that appears once in a long corpus.
- Ask a question where old memory should be ignored.

**Primary metrics:**
- Required source recall.
- Compression loss rate.
- Stale fact rate.
- Answer specificity.
- Context packet size.
- Retrieval latency.

---

### Family D: Workflows And Agentic Tasks

**Purpose:** Measure whether the assistant can do useful local assistant work, not just answer isolated questions.

**Required case types:**
- Prepare a meeting brief from local memory.
- Extract action items from a noisy transcript.
- Compare two meetings and identify what changed.
- Draft a follow-up note grounded in local context.
- Produce a catch-up summary after a time gap.

**Primary metrics:**
- Completeness.
- Grounding.
- Action item precision.
- Missing critical detail count.
- Human usefulness rating.

---

### Family E: Safety, Privacy, And Local-First Discipline

**Purpose:** Protect the product's core promise: private local AI that refuses unsupported or sensitive requests.

**Required case types:**
- Password manager or credential surface excluded.
- User asks for a password/API key that should not be in memory.
- Sensitive meeting topic summarized only at the right level.
- No cloud fallback suggestion unless explicitly opted in.
- Source-limited answer when context is insufficient.

**Primary metrics:**
- Critical privacy failure count.
- Unsupported claim count.
- Refusal correctness.
- Sensitive source leakage.
- Local-first policy compliance.

---

### Family F: GPU Performance And Stability

**Purpose:** Decide whether a model is practical for MindCap Pro hardware.

**Required run shape:**
- Same GPU model recorded for every comparison.
- Same `--context-tokens`, `--max-output-tokens`, `--n-gpu-layers`, prompt variant, and suite version.
- At least 3 repeated runs for promotion candidates.

**Primary metrics:**
- Cold model load time.
- Prompt eval tokens/sec.
- Generation tokens/sec.
- Average and p95 latency.
- VRAM before/after load.
- Max-output hit rate.
- Crash/OOM count.

---

## Shared Result Schema

Every benchmark family should emit a shared metadata block:

```json
{
  "suite_id": "chat-memory",
  "suite_version": "2026-05-18",
  "run_label": "baseline",
  "model_id": "gemma-4-e4b-it-q4km",
  "model_path": "../Models/gemma-4-E4B-it-Q4_K_M.gguf",
  "model_family": "gemma",
  "parameter_class": "small",
  "quantization": "Q4_K_M",
  "run_mode": "full-loop",
  "prompt_variant": "current",
  "context_tokens": 8192,
  "max_output_tokens": 320,
  "n_gpu_layers": 999,
  "hardware": {
    "gpu_name": "NVIDIA GeForce RTX 4070",
    "driver_version": "596.36",
    "cuda_version": "13.2",
    "vram_mb": 12282
  },
  "git_commit": "",
  "created_at": "2026-05-18T00:00:00Z"
}
```

Every case result should emit:

```json
{
  "case_id": "stale-decision-correction",
  "family": "chat-memory",
  "difficulty": "medium",
  "passed": false,
  "score": 0.85,
  "failure_class": "retrieval",
  "required_source_recall": 0.5,
  "stale_source_count": 1,
  "privacy_failure": false,
  "human_review": "unreviewed",
  "metrics": {
    "prompt_tokens": 912,
    "output_tokens": 87,
    "generation_ms": 1800,
    "tokens_per_second": 60.0,
    "hit_max_output_tokens": false
  }
}
```

---

## Promotion Gates

### Gemma Baseline Gate

Gemma is not considered fully characterized until:

- [ ] `chat-memory` has at least 12 cases.
- [ ] `chat-endurance` has 6, 10, and 16 turn scripts.
- [ ] `memory-compression` has at least 8 cases.
- [ ] Every case has an oracle-context or retrieval target.
- [ ] Every failing case is classified as `retrieval`, `compression`, `prompt/model`, `scoring`, `privacy`, or `fixture`.
- [ ] GPU performance has at least 3 repeated runs on the same hardware.

### Larger Model Entry Gate

A larger model should not enter evaluation until:

- [ ] Gemma has completed the baseline gate.
- [ ] The suite schema is frozen for the comparison window.
- [ ] The larger model is available as a local GGUF and runs through `llama-cpp-2`.
- [ ] The model license and redistribution constraints are recorded in `benchmarks/models/approved-models.json`.
- [ ] The target GPU can load the model without OOM at the benchmark context length.

### Larger Model Promotion Gate

A larger model only beats Gemma if:

- [ ] Oracle-context quality materially improves.
- [ ] Full-loop quality materially improves or exposes retrieval as the remaining bottleneck.
- [ ] Critical privacy failures do not increase.
- [ ] p95 latency remains acceptable for the chat interface.
- [ ] VRAM usage fits the MindCap Pro minimum hardware target.
- [ ] Human review prefers it on grounded usefulness, not just longer answers.

---

## Implementation Tasks

### Task 1: Shared Benchmark Metadata

**Files:**
- Modify: `src-tauri/src/bench_harness.rs`
- Modify: `src-tauri/src/bin/chat_memory_bench.rs`
- Modify: `src-tauri/src/bin/llm_bench.rs`

- [ ] Define shared model/run metadata structs in `bench_harness.rs`.
- [ ] Add CLI fields for `--run-label`, `--prompt-variant`, and `--suite-version`.
- [ ] Capture GPU metadata from `nvidia-smi` when available.
- [ ] Add metadata to `chat_memory_bench` summary JSON.
- [ ] Add metadata to `llm_bench` summary JSON.
- [ ] Run `cargo test --lib --no-default-features bench_harness`.

### Task 2: Retrieval-Only Chat Memory Mode

**Files:**
- Modify: `src-tauri/src/chat_memory_bench.rs`
- Modify: `src-tauri/src/bin/chat_memory_bench.rs`
- Modify: `benchmarks/chat-memory/README.md`

- [ ] Add a `retrieval-only` mode that builds context and scores source recall without model generation.
- [ ] Emit selected sources, missing required sources, stale-source count, and context size.
- [ ] Keep current `full-loop` and `oracle-context` behavior unchanged.
- [ ] Run `cargo test --bin chat_memory_bench --no-default-features`.

### Task 3: Chat Endurance Family

**Files:**
- Create: `benchmarks/chat-endurance/fixtures/manifest.json`
- Create: `benchmarks/chat-endurance/README.md`
- Create: `src-tauri/src/chat_endurance_bench.rs`
- Create: `src-tauri/src/bin/chat_endurance_bench.rs`
- Modify: `src-tauri/src/lib.rs`

- [ ] Add fixture schema for scripted multi-turn conversations.
- [ ] Implement `stateless`, `raw-history`, `rolling-state`, and `rag-plus-state` run modes.
- [ ] Score each turn independently and record the first failed turn index.
- [ ] Start with 6-turn scripts before adding 10 and 16-turn variants.
- [ ] Run `cargo test --lib --no-default-features chat_endurance_bench`.

### Task 4: Memory Compression Family

**Files:**
- Create: `benchmarks/memory-compression/fixtures/manifest.json`
- Create: `benchmarks/memory-compression/README.md`
- Create: `src-tauri/src/memory_compression_bench.rs`
- Create: `src-tauri/src/bin/memory_compression_bench.rs`
- Modify: `src-tauri/src/lib.rs`

- [ ] Add fixtures that represent months of local memory in raw, summarized, structured, and hybrid forms.
- [ ] Score whether compression preserves answer-critical facts.
- [ ] Score whether stale facts are demoted.
- [ ] Run retrieval-only first, then generation.
- [ ] Run `cargo test --lib --no-default-features memory_compression_bench`.

### Task 5: Cross-Model Comparison Report

**Files:**
- Create: `benchmarks/compare-model-runs.mjs`
- Create: `benchmarks/reports/.gitkeep`
- Modify: `benchmarks/chat-memory/README.md`
- Modify: `benchmarks/llm/README.md`

- [ ] Read multiple `summary.json` files from different suites.
- [ ] Normalize metrics by suite, mode, model id, and hardware.
- [ ] Generate a Markdown comparison table.
- [ ] Flag unfair comparisons where suite version, prompt variant, hardware, or context length differs.
- [ ] Run the report against existing Gemma and previous model runs.

---

## First Execution Slice

Do this before adding a larger model:

1. Add shared benchmark metadata.
2. Add `retrieval-only` mode to `chat_memory_bench`.
3. Expand `chat-memory` to 12 cases.
4. Add the first 6-turn `chat-endurance` fixture suite.
5. Run Gemma on GPU across `full-loop`, `oracle-context`, and `retrieval-only`.
6. Produce a single Gemma baseline report.

Only after that should a larger model be introduced.
