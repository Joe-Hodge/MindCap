# MindCap Model Benchmarking

MindCap's model strategy is benchmark-led. ASR is treated as stable infrastructure; the LLM layer is where we need controlled mobility.

The promotion doctrine is defined in `docs/model-evaluation.md`. Individual model decisions live in `docs/model-decisions/`. The app-facing model source of truth is `benchmarks/models/approved-models.json`, documented in `docs/model-registry.md`.

## Current Target

The current benchmark and manual-testing target is Gemma 4 E4B IT Q4_K_M. The Qwen-family local model remains a rollback baseline, and Ministral 3 3B remains the lower-resource fallback candidate.

- native local execution through GGUF and `llama-cpp-2`
- no sidecar process
- commercial-friendly license
- laptop-class memory footprint
- strong instruction following
- grounded summarization and context synthesis

## Candidate Vetting Order

| Order | Candidate | Artifact | License | Why It Is In Scope |
|-------|-----------|----------|---------|--------------------|
| 1 | Gemma 4 E4B IT | `gemma-4-E4B-it-Q4_K_M.gguf` | Apache 2.0 | Best default-candidate balance: GGUF, llama.cpp path, 128K context, native system prompt support, laptop-class size. |
| 2 | Ministral 3 3B Instruct | `Ministral-3-3B-Instruct-2512-Q4_K_M.gguf` | Apache 2.0 | Easiest small fallback candidate: official GGUF, very small Q4 file, edge-focused, strong structured-output claims. |
| 3 | Qwen3 4B | `Qwen3-4B-Q4_K_M.gguf` | Apache 2.0 | Strong small-model benchmark comparator, but must pass no-thinking and hidden-reasoning checks before product promotion. |

Gemma 4 E4B is the first candidate because it satisfies the product constraints without requiring a new runtime. The vendored `llama-cpp-sys-2` source currently includes Gemma 4 model code, and the app's prompt-template detector already recognizes Gemma filenames.

Qwen3 remains in the list because it is small and capable, but the first end-to-end run against the current Qwen-family baseline showed hidden reasoning leakage and output-budget truncation. It should not be promoted until the harness proves that those issues are fixed for the specific artifact and prompt settings.

## Current Gemma Result

Gemma 4 E4B IT Q4_K_M passed the earlier five-case product benchmark suite: meeting notes, context-to-prompt, grounded QA, structured memory extraction, and privacy discipline. That passing run is recorded at `benchmarks/llm/results/20260430-144600-gemma-4-e4b-it-q4km/`.

The expanded Benchmark Pack v1 now contains 11 cases and weighted severity scoring. Gemma's expanded run is recorded at `benchmarks/llm/results/20260430-200929-gemma-4-e4b-it-q4km/`. It scored well overall, but it has one critical failure in action-item extraction, so it remains a default candidate rather than a production-proven default.

The current app-level regression run is `benchmarks/app-ai/results/20260501-013909-gemma-4-e4b-it-q4km/`. It passes 3/3 fixtures with a 1.0000 average score after app-regression prompt, Ledger privacy sanitization, and scoring refinements. This means Gemma is ready for manual live-app testing as the current default candidate. Production promotion still requires manual acceptance and a fresh full expanded LLM benchmark run.

## Candidate Sources Checked

- Gemma 4 E4B IT GGUF: `https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF`
- Gemma 4 E4B upstream model/license: `https://huggingface.co/google/gemma-4-E4B-it`
- Ministral 3 3B Instruct GGUF: `https://huggingface.co/mistralai/Ministral-3-3B-Instruct-2512-GGUF`
- Qwen3 4B GGUF: `https://huggingface.co/Qwen/Qwen3-4B-GGUF`

## Harness Output

Each run produces:

- raw model output per case
- exact formatted prompt per case
- per-case JSON artifact
- `summary.json`
- `summary.md`
- automated score per case
- generation metrics: prompt tokens, output tokens, max-output truncation, generation time, tokens/sec

Automated checks are intentionally conservative. They catch obvious failures, but they do not replace human review. Human review should focus on usefulness, tone, hallucination risk, and whether the result feels like a premium MindCap experience.

## Next Benchmark Additions

- memory and VRAM sampling during runs
- repeated runs for stability
- model download checksum fields
- longer-context Ledger bundles
- golden human scores for each case
- side-by-side report generation
