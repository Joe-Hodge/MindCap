# Ask Your Local Memory Benchmark

This suite evaluates the full chat loop behind **Ask your local memory**:

1. fixture local memory: sessions, transcripts, notes, and Ledger-style screen context
2. keyword retrieval and source selection
3. MindCap chat prompt composition
4. Gemma generation
5. grounded answer scoring, including citations/sources and stale-context traps

The goal is to measure whether local Gemma feels context-smart, not just whether it can summarize a hand-fed passage.

## Current Product Decision (2026-06-11)

The default retrieval policy is **`recency-balanced`** (top-ranked session plus the newest qualifying session). `keyword-top` kept only the single best-scoring session and missed the second-relevant source in two fixtures (`stale-decision-correction`, `recurring-preference-local-only`); recency-balanced reaches **1.00 source recall with zero stale sources** on the retrieval-only split.

Full-loop baselines with this policy (scorers strip Gemma 4 thinking-channel tags; 12B-class models get the complete-answers prompt additions, mirroring the live app):

- Gemma 4 12B IT: **8/8, avg 1.00** — `results/20260611-001734-gemma-4-12b-it-q4km`
- Gemma 4 E4B IT: **8/8, avg 1.00** — `results/20260611-001831-gemma-4-e4b-it-q4km`

Known follow-up: the live app's `chat_ask` still pushes all keyword-matching sessions in store order and truncates to 8 blocks without ranking; porting recency-balanced selection to the app is the next context-engine change.

## Quick validation

From `src-tauri/`:

```powershell
cargo run --bin chat_memory_bench --no-default-features -- --dry-run
```

This validates fixture parsing, retrieval, prompt assembly, and source selection without loading a model.
It is not a performance benchmark.

## Gemma GPU run

MindCap Pro assumes a GPU-capable local LLM path. Use the default CUDA-enabled feature set for performance runs:

```powershell
cargo run --bin chat_memory_bench -- `
  --model ../Models/gemma-4-E4B-it-Q4_K_M.gguf `
  --model-id gemma-4-e4b-it-q4km-gpu
```

Results are written to `benchmarks/chat-memory/results/<timestamp>-<model-id>/`.

CPU-only runs are useful as smoke tests for generation correctness, but they should not drive product performance decisions.

Current RTX 4070 full-loop baseline: `benchmarks/chat-memory/results/20260517-165904-gemma-4-e4b-it-q4km-gpu-full-loop-v3/summary.md`.

## Oracle split

Each fixture can include an `oracle_context` block: the ideal context and source set the chat answer should have received. Run it with:

```powershell
cargo run --bin chat_memory_bench -- `
  --mode oracle-context `
  --model ../Models/gemma-4-E4B-it-Q4_K_M.gguf `
  --model-id gemma-4-e4b-it-q4km-gpu-oracle
```

Interpretation:

- Full-loop fails, oracle passes: retrieval/context selection is the bottleneck.
- Full-loop fails, oracle fails: prompt/model behavior or scoring expectation is the bottleneck.
- Full-loop passes, oracle fails: oracle fixture is probably wrong or less representative than retrieval.

Current RTX 4070 oracle baseline: `benchmarks/chat-memory/results/20260517-165830-gemma-4-e4b-it-q4km-gpu-oracle/summary.md`.

## Retrieval-only split

Use retrieval-only mode before generation when comparing retrieval policies or preparing a larger model run:

```powershell
cargo run --bin chat_memory_bench --no-default-features -- `
  --mode retrieval-only `
  --retrieval-policy keyword-top `
  --run-label baseline `
  --suite-version 2026-05-18
```

This writes a normal result directory without loading a GGUF model. It scores required source recall, stale source inclusion, and context packet size. A retrieval-only failure means a larger model would not get a fair chance unless the context assembly is fixed first.

To test the current recency-aware policy experiment:

```powershell
cargo run --bin chat_memory_bench --no-default-features -- `
  --mode retrieval-only `
  --retrieval-policy recency-balanced `
  --run-label retrieval-experiment `
  --suite-version 2026-05-18
```

`keyword-top` preserves the original single-session behavior. `recency-balanced` keeps the top lexical session and, when it is within a recent 7-day window, a newer competing session so corrected or complementary evidence is not crowded out.

`hybrid-semantic` is the benchmark target for vague recall. It keeps keyword retrieval as the baseline, then lets semantic terms influence ranking before the final evidence packet is kept selective. This is the path for "I can't remember the wording" questions.

Current vague-recall result on RTX 4070 with Gemma: `benchmarks/chat-memory/results/20260518-191909-gemma-4-e4b-it-q4km-gpu-vague-hybrid-v2/summary.md`.

## Scoring dimensions

- Required grounded facts must appear in the answer.
- Forbidden stale or invented claims must not appear.
- Required sources must be present in the retrieved source list.
- Retrieval-only runs also report missing required sources and stale-source counts.
- Answers must stay concise and avoid hidden reasoning markers.

The harness intentionally includes adversarial local-memory cases where older context conflicts with newer context.
