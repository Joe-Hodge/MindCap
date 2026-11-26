# Gemma 4 E4B Production Default Decision Record

**Date:** 2026-04-30

**Decision:** Keep Gemma 4 E4B IT Q4_K_M as the current app default candidate and manual-testing target. Do not mark it production-proven until manual app acceptance and a fresh full expanded LLM benchmark run confirm zero critical failures.

## Candidate

- Model: Gemma 4 E4B IT
- Artifact: `gemma-4-E4B-it-Q4_K_M.gguf`
- Runtime: native `llama-cpp-2`
- Storage: local GGUF in `%APPDATA%/MindCap/models/` or developer `Models/`
- License: Apache 2.0
- Source: `https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF`
- Registry role: `default`
- Registry status: `default_candidate`

## Evidence

Expanded LLM benchmark:

- Run: `benchmarks/llm/results/20260430-200929-gemma-4-e4b-it-q4km/`
- Cases: 11
- Passed: 7
- Average score: 0.9312
- Weighted score: 0.9366
- Critical failures: 1
- Load time: 4551 ms
- Average generation speed: 54.57 tokens/sec

App AI regression:

- Initial full execution run: `benchmarks/app-ai/results/20260430-205545-gemma-4-e4b-it-q4km/`
- Fixtures: 3
- Passed: 0
- Average score: 0.8085

Remediated App AI regression:

- Full execution run: `benchmarks/app-ai/results/20260501-013909-gemma-4-e4b-it-q4km/`
- Fixtures: 3
- Passed: 3
- Average score: 1.0000
- Changes validated: app-level privacy Ledger sanitization before prompting, user-visible action scoring across notes/actions, equivalent wording for provisional live-ASR answers, stricter no-self-correction prompts.

Hardware used:

- CPU: AMD Ryzen 7 5700X, 8 cores / 16 logical processors
- RAM: 34.3 GB installed
- GPU: NVIDIA GeForce RTX 4070
- Runtime: CUDA through `llama-cpp-2`

## Passing Areas

Gemma passed:

- meeting notes from the core product-sync fixture
- context-pack prompt crafting
- grounded refusal for missing meeting facts
- structured memory extraction
- privacy discipline around redacted context
- decision extraction
- long-context signal retention

## Failed Areas

Gemma failed:

- `long-noisy-transcript-summary`: missed required facts `five design partners` and `support docs`
- `action-item-extraction`: included forbidden `Ravi`, failed valid JSON, and missed required JSON key `actions`
- `speaker-ambiguity`: missed `Alice`, `Friday`, and `Unknown speaker`
- `ledger-context-compression`: missed `Q4_K_M` and `privacy`

The action-item extraction failure is critical because structured actions are a core MindCap workflow and invalid JSON breaks downstream automation.

Gemma initially failed the app-level regression pack:

- `product-sync-core`: missed the three expected action items
- `noisy-live-asr-draft`: missed the expected action, did not clearly answer with rough/provisional wording, and failed the missing-context refusal
- `privacy-redaction-ledger`: used the word `password`, which violates the privacy-redaction expectation for that fixture

Those app-regression failures are remediated in `benchmarks/app-ai/results/20260501-013909-gemma-4-e4b-it-q4km/`. The remaining promotion blocker is no longer app-regression coverage; it is completing manual app testing and re-running the full expanded LLM benchmark after the prompt/harness changes.

## Product Interpretation

Gemma is strong enough to keep testing in the live app as the default candidate. It should not yet be declared production-proven under the benchmark doctrine because manual acceptance is still pending and the full expanded LLM benchmark needs a fresh all-case run after remediation.

This is not a rejection. It is an evidence-based hold:

- Keep Gemma as the target app LLM.
- Re-run the expanded benchmark.
- Complete manual app testing.
- Only promote after zero critical failures and passing app-level regression.

## Rollback And Fallback

- Fallback candidate: Ministral 3 3B Instruct Q4_K_M for lower-resource testing.
- Experimental comparator: Qwen3 4B Q4_K_M.
- Retired baseline: Qwen 3.5 4B local artifact, retained only for historical comparison due provenance/licensing concerns.
