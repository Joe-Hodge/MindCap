# Gemma 4 E4B Default Candidate Decision Record

**Date:** 2026-04-30

**Status:** Default candidate, pending expanded Benchmark Pack v1 and app-level regression pack.

## Candidate

- Model: Gemma 4 E4B IT
- Artifact: `gemma-4-E4B-it-Q4_K_M.gguf`
- Family: Gemma
- Runtime: native `llama-cpp-2`
- Storage: local GGUF in `%APPDATA%/MindCap/models/`
- License: Apache 2.0
- Source: `https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF`
- Current role: target default model

## Current Evidence

Gemma passed the current five-case MindCap LLM benchmark covering:

- Meeting notes
- Context-to-frontier-prompt drafting
- Grounded Q&A
- Structured memory extraction
- Privacy discipline

Passing run:

- `benchmarks/llm/results/20260430-144600-gemma-4-e4b-it-q4km/`

The app has also been configured to load:

- `gemma-4-E4B-it-Q4_K_M.gguf`

The model status UI now reports the active backend-resolved model rather than a hardcoded label.

## Known Gaps

Gemma is not fully approved until these are complete:

- Expanded Benchmark Pack v1
- App-level AI regression pack
- Manual product acceptance across realistic sessions
- Hardware envelope testing beyond the current developer machine
- Release-gate decision report

## Decision

Gemma remains the current target default because it is the strongest candidate seen so far across licensing, local runtime compatibility, context window, app integration, and first-pass benchmark behavior.

It should not yet be described as a fully proven production default. The next work is to make the expanded evaluation system strong enough that Gemma either earns the default role conclusively or is replaced by evidence.

## Rollback

Rollback candidates:

- Previous local Qwen-family baseline for compatibility comparison only
- Ministral 3 3B as the lower-resource fallback candidate
