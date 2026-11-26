# LLM Benchmarking Phases Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a phased benchmark program that proves whether MindCap's local LLM feels intelligently context-aware before promoting Gemma or testing larger-parameter models.

**Architecture:** Keep the benchmark harness model-agnostic and diagnosis-oriented. Each phase should separate retrieval/context failures from prompt/model failures, record GPU performance on Pro-class hardware, and produce artifacts that support model governance decisions.

**Tech Stack:** Rust benchmark binaries in `src-tauri/src/bin/`, shared benchmark modules in `src-tauri/src/`, JSON fixtures under `benchmarks/`, GGUF inference through `llama-cpp-2`, CUDA-enabled default builds for performance runs.

---

## Phase 0: Benchmark Governance Baseline

**Purpose:** Make every LLM benchmark run comparable and decision-grade.

**Current status:** Partially in place through `benchmarks/llm/`, `benchmarks/app-ai/`, `benchmarks/catch-me-up/`, and `benchmarks/chat-memory/`.

- [ ] Define a single model-run metadata block used by all LLM harnesses: model id, model path, quantization, run mode, context tokens, max output tokens, GPU layer count, device name, driver/CUDA version where available.
- [ ] Add result labels for `smoke`, `baseline`, `regression`, and `promotion-candidate`.
- [ ] Document that CPU generation is smoke-only; Pro performance decisions require GPU runs.
- [ ] Keep raw prompts, raw outputs, source lists, and JSON summaries for every case.
- [ ] Add a short human review field to each summary file after manual review: `acceptable`, `borderline`, or `reject`.

**Exit criteria:** A new model run can be compared against Gemma without guessing which hardware, mode, prompt, or context path produced the result.

---

## Phase 1: Gemma Chat-Memory Diagnosis

**Purpose:** Finish diagnosing whether Gemma's current chat failures come from retrieval, context assembly, prompt behavior, or model capability.

**Current evidence:**

- Full loop GPU baseline: `benchmarks/chat-memory/results/20260517-165904-gemma-4-e4b-it-q4km-gpu-full-loop-v3/summary.md`
- Oracle-context GPU baseline: `benchmarks/chat-memory/results/20260517-165830-gemma-4-e4b-it-q4km-gpu-oracle/summary.md`

- [ ] Expand `benchmarks/chat-memory/fixtures/manifest.json` from 3 cases to 10-12 cases.
- [ ] Add fixture groups for recency conflicts, person/project disambiguation, negative evidence, privacy-sensitive queries, and Ledger-plus-meeting synthesis.
- [ ] Keep `oracle_context` for every case.
- [ ] Run full-loop and oracle-context modes on RTX-class GPU hardware.
- [ ] Classify each failing case:
  - `retrieval`: full-loop fails, oracle passes
  - `prompt/model`: full-loop fails, oracle fails
  - `scoring`: output is acceptable but automated check is too brittle
  - `fixture`: oracle context is incomplete or misleading
- [ ] Create a short `diagnosis.md` in each result directory or a consolidated `benchmarks/chat-memory/diagnosis.md`.

**Exit criteria:** Gemma's chat-memory failures are mapped by cause, not just listed as failed scores.

---

## Phase 2: Retrieval Arbitration Experiments

**Purpose:** Improve the full-loop score before blaming Gemma or moving to a larger model.

**Hypothesis:** The largest current gap is memory selection and source ranking, especially when newer context conflicts with older context.

- [ ] Add retrieval metrics independent of generation:
  - required source recall
  - stale source penalty
  - source ordering accuracy
  - context packet character/token size
- [ ] Test a recency-weighted ranking policy against the current keyword-hit policy.
- [ ] Test an authoritative-source rule: explicit decisions, blockers, and status updates outrank older mentions.
- [ ] Test a hybrid packet shape that groups meeting and Ledger evidence by entity/project instead of simply appending snippets.
- [ ] Run dry-run retrieval scoring before any LLM generation.
- [ ] Promote the retrieval policy only if source recall improves without increasing stale-source inclusion.

**Exit criteria:** The full-loop context packet usually contains the same key sources as oracle context before generation starts.

---

## Phase 3: Prompt and Answer-Behavior Experiments

**Purpose:** Make Gemma answer more like a capable local memory assistant instead of a structured summarizer.

**Hypothesis:** Some failures persist even with oracle context because the prompt does not force enough directness, specificity, or refusal behavior.

- [ ] Add prompt variants to `chat_memory_bench`: `current`, `direct-answer`, `evidence-first`, and `privacy-cautious`.
- [ ] Require each prompt variant to run both full-loop and oracle-context modes.
- [ ] Score answer behavior:
  - directly answers the user's question
  - includes key details without over-explaining
  - does not launder sensitive-adjacent context into a secret answer
  - cites only supporting sources
  - sounds like a premium assistant, not a report generator
- [ ] Keep temperature fixed initially to isolate prompt effects.
- [ ] Only tune temperature after prompt and retrieval changes are measured.

**Exit criteria:** Gemma can pass oracle-context cases at a high rate. If it cannot, larger models become justified on quality grounds.

---

## Phase 4: Stability and Performance Runs

**Purpose:** Confirm that passing behavior is stable and fast enough for MindCap Pro.

- [ ] Add repeated-run support: `--repeat <n>`.
- [ ] Report pass-rate variance, average latency, p95 latency, tokens/sec, and max-output hits.
- [ ] Record GPU memory before/after model load if available.
- [ ] Run Gemma full-loop and oracle-context suites at least 3 times on the same GPU.
- [ ] Treat unstable answers as failures even if one run passes.

**Exit criteria:** Gemma's benchmark results are repeatable, and typical chat responses stay within the product latency target on GPU.

---

## Phase 5: Gemma Conclusion Gate

**Purpose:** Decide whether Gemma remains the default, needs pipeline support, or should be replaced for Pro.

Gemma can remain the default only if:

- [ ] Full-loop chat-memory pass rate is high after retrieval improvements.
- [ ] Oracle-context pass rate is high after prompt improvements.
- [ ] No critical privacy failures occur.
- [ ] GPU latency is acceptable on Pro-class hardware.
- [ ] Human review says answers feel useful, concise, and locally intelligent.

Possible outcomes:

- **Promote Gemma:** Use Gemma as default and continue adding fixtures.
- **Gemma with pipeline support:** Keep Gemma, but require better retrieval/context shaping to reach product quality.
- **Escalate model size:** If oracle-context remains weak, Gemma is not capable enough even when fed the right memory.

---

## Phase 6: Larger-Parameter Candidate Evaluation

**Purpose:** Test whether a larger model buys meaningful intelligence, not just slower answers.

Do this only after Phase 5 identifies a model-capability ceiling.

- [ ] Select candidates that run locally through GGUF and `llama-cpp-2`.
- [ ] Prefer commercially usable licenses and quantizations that fit common Pro GPUs.
- [ ] Run the same chat-memory full-loop and oracle-context suites with no fixture changes.
- [ ] Compare against Gemma on:
  - oracle-context pass rate
  - full-loop pass rate
  - privacy failures
  - latency and tokens/sec
  - VRAM footprint
  - human preference
- [ ] Reject larger models that improve quality only marginally while damaging product latency or hardware reach.

**Exit criteria:** A larger model is considered only if it clearly beats Gemma on oracle-context quality and remains practical on target Pro GPUs.

---

## Immediate Next Tasks

- [ ] Add retrieval-only scoring to `chat_memory_bench`.
- [ ] Expand chat-memory fixtures to at least 10 cases.
- [ ] Add a consolidated diagnosis report comparing full-loop and oracle-context outputs.
- [ ] Prototype a recency-weighted retrieval policy and run it against the existing three cases.
- [ ] Keep Gemma as the only model under test until the failure map is complete.
