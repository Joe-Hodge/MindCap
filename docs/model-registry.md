# MindCap Approved Model Registry

MindCap's model defaults are governed by the machine-readable registry at `benchmarks/models/approved-models.json`.

The registry is the source of truth for:

- exact GGUF filenames
- product role
- status
- prompt template family
- license
- source repository
- context window
- benchmark evidence
- app-regression evidence
- manual acceptance evidence

## Current Roles

| Role | Model | Artifact | Status | Purpose |
|------|-------|----------|--------|---------|
| `default` | Gemma 4 E4B IT | `gemma-4-E4B-it-Q4_K_M.gguf` | `default_candidate` | Current app default and primary manual-test target. Not yet production-approved under expanded gates. |
| `low_resource` | Ministral 3 3B Instruct | `Ministral-3-3B-Instruct-2512-Q4_K_M.gguf` | `fallback_candidate` | Smaller fallback candidate for constrained machines. |
| `experimental` | Qwen3 4B | `Qwen3-4B-Q4_K_M.gguf` | `experimental` | Comparator candidate pending thinking-leakage and app checks. |
| `rejected` | Current Qwen 3.5 4B Baseline | `Qwen3.5-4B-q4_k_m.gguf` | `rejected` | Retired baseline kept only for historical comparison. |

## App Contract

The backend embeds the registry and uses it to keep the default model artifact consistent with product metadata.

The app's visible model status must come from backend active status, not hardcoded frontend labels. The status panel should show the exact active GGUF filename/display name resolved by `get_active_llm_status`, with storage `Local` and execution `On-device`.

## Release Gates

Before a model can become or remain the release default, the registry entry must point to:

- a decision record in `docs/model-decisions/`
- a benchmark manifest
- a completed LLM benchmark result
- an app regression fixture/result
- manual acceptance notes
- a commercial-use-compatible license

Default promotion is blocked by any critical benchmark failure, privacy failure, hidden reasoning leakage, or unclear artifact provenance.

## Update Process

1. Add or update the model in `benchmarks/models/approved-models.json`.
2. Run `cargo test registry -- --nocapture`.
3. Run the LLM benchmark dry run.
4. Run the app-regression dry run.
5. Run `cargo check --bins`.
6. Update the relevant decision record with the evidence paths.
