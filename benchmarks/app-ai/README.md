# MindCap App AI Regression Pack

This suite captures app-level AI workflows that matter after a model passes the lower-level LLM benchmark pack.

The LLM benchmark asks: can this model answer individual product-shaped prompts?

The app regression pack asks: can MindCap's AI features keep working as a product when the model, prompts, retrieval, transcript quality, and Ledger context all interact?

## Coverage

- meeting notes from realistic transcript fixtures
- grounded chat over known local context
- missing-context refusal behavior
- action extraction expectations
- Ledger context compression and privacy redaction
- noisy live-ASR text treated as provisional source material

## Run

From `src-tauri/`:

```powershell
cargo run --bin app_ai_regression -- --fixtures ../benchmarks/app-ai/fixtures/manifest.json --dry-run
```

Run against a local GGUF:

```powershell
cargo run --bin app_ai_regression -- --fixtures ../benchmarks/app-ai/fixtures/manifest.json --model ../Models/gemma-4-E4B-it-Q4_K_M.gguf --model-id gemma-4-e4b-it-q4km --out ../benchmarks/app-ai/results
```

The dry run validates fixture schema and reports the number of app-level checks. The full run loads the GGUF, generates notes/actions/Q&A outputs for each fixture, scores them, and writes `summary.json` plus `summary.md`.

## Promotion Use

A default model should not be promoted on the LLM benchmark alone. It should also survive this app regression pack because this is where failures show up as user-visible product behavior: bad notes, invented answers, weak refusals, missed action items, or privacy leaks.
