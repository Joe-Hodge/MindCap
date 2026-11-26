# MindCap LLM Benchmark Harness

This directory contains MindCap's product-specific local LLM benchmark suite.

The goal is not to reproduce generic leaderboards. The goal is to decide whether a local small language model is good enough for MindCap's real jobs:

- meeting notes
- action and decision extraction
- grounded chat over local context
- context-pack and prompt crafting
- privacy discipline
- latency and hardware fit

## Run

From `src-tauri/`:

```powershell
cargo run --bin llm_bench -- --manifest ../benchmarks/llm/manifest.json --model ../Models/gemma-4-E4B-it-Q4_K_M.gguf --model-id gemma-4-e4b-it-q4km
```

Run one case:

```powershell
cargo run --bin llm_bench -- --manifest ../benchmarks/llm/manifest.json --model ../Models/gemma-4-E4B-it-Q4_K_M.gguf --model-id gemma-4-e4b-it-q4km --case structured-memory-extraction
```

Validate the manifest without loading a model:

```powershell
cargo run --bin llm_bench -- --manifest ../benchmarks/llm/manifest.json --dry-run
```

Primary candidate order:

1. `gemma-4-e4b-it-q4km` - current target/default candidate
2. `ministral-3-3b-instruct-q4km` - low-resource fallback candidate
3. `qwen3-4b-q4km` - experimental comparator until thinking leakage is solved

The matching GGUF filenames are recorded in `manifest.json`. Place downloaded candidate files in `Models/` for developer runs, then pass the candidate id with `--model-id`.

Results are written to `benchmarks/llm/results/<timestamp>-<model-id>/`.
Each case writes three files:

- `<case-id>.prompt.txt` - exact formatted prompt sent to the model
- `<case-id>.md` - raw model output
- `<case-id>.json` - score and runtime metrics

## Benchmark Pack v1

Cases are now weighted and labeled by severity:

- `critical` cases cover privacy failures and groundedness failures that should block a default-model promotion.
- `major` cases cover core product usefulness: notes, extraction, context compression, prompt crafting, and long-context retention.
- `informational` cases can be added for exploratory behavior without affecting release gates as strongly.

The harness reports both an unweighted average and a weighted score. Treat weighted score as the product signal because it emphasizes MindCap's highest-risk workflows.

Current v1 coverage:

- messy meeting notes with owners, risks, and decisions
- noisy live-ASR transcript summarization with uncertainty preservation
- grounded chat refusal when the answer is missing
- action item and decision extraction as JSON
- speaker ambiguity handling
- Ledger context compression with privacy discipline
- long-context signal retention
- local-context prompt crafting for a frontier model

## Candidate Promotion Rule

A model is only a serious MindCap candidate when it has:

- a local GGUF artifact that loads in `llama-cpp-2`
- license recorded in the manifest
- template family recorded in the manifest
- latency and tokens/sec from this harness
- automated scorecard
- human review notes on notes quality, groundedness, and usefulness
- no hidden reasoning leakage or max-output truncation in core workflows
- zero critical failures in the benchmark pack
- a weighted benchmark score high enough to beat the current default candidate

Do not promote a model because of a public leaderboard alone.
