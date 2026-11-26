# MindCap ASR Benchmark Harness

This directory contains MindCap's product-specific ASR benchmark suite.

The goal is not to reproduce generic ASR leaderboards. The goal is to decide which local speech recognition models are good enough for MindCap's actual jobs:

- readable live meeting transcription
- committed transcript blocks for Catch Me Up
- final transcript quality
- entity and number preservation
- local-only Windows performance

## Fixture Tiers

- `librispeech-smoke`: clean and difficult read speech for harness sanity checks.
- `ami-meetings`: multi-speaker meeting audio with manual annotations. This should be the primary promotion tier for meeting realism.
- `earnings22-business`: long-form business calls with real-world accents and transcripts.
- `prof-g-silver`: long-form podcast stress fixtures. These use MindCap Cohere output as a silver reference until external or human transcripts are available.

## Current Scorer

Score an existing candidate transcript JSON against a reference transcript JSON:

```powershell
cd src-tauri
cargo run --bin asr_bench -- --reference ../benchmarks/asr/fixtures/prof-g-markets/data-center-debate/reference_cohere.json --candidate ../benchmarks/asr/fixtures/prof-g-markets/data-center-debate/reference_cohere.json --candidate-id cohere-self-check --out ../benchmarks/asr/results/cohere-self-check/data-center-debate
```

The scorer writes:

- `scores.json`
- `summary.md`

Current metrics:

- WER with insertion/deletion/substitution counts
- content WER with speaker labels and common fillers removed
- CER with insertion/deletion/substitution counts
- candidate elapsed time and real-time factor when the candidate artifact includes runtime metadata

## Experience Gauntlet

Accuracy alone is not enough for MindCap. The experience gauntlet scores the user-visible live ASR behavior: first usable text, commit lag, short-fragment rate, speculative churn, runtime, and a Catch Me Up readiness proxy.

The V1 docs and generated scorecards live under:

- `benchmarks/asr/experience/README.md`
- `benchmarks/asr/results/experience/ami_es2002a_slice_050_300/summary.md`
- `benchmarks/asr/results/experience/ami_es2002a_full/summary.md`

Current read: Parakeet v2 with committed-fragment merging is the strongest committed-live candidate, but it is still a `hold`, not a `promote` for Granola-level quality. The merge policy reduces short fragments without changing WER. VAD endpointing is now a benchmark variable; AMI and Earnings22 both show `0.35s` trailing silence is too aggressive. The current usable app config is Parakeet v2 with hidden speculative text, CUDA provider, committed-fragment merging, and `0.60s` trailing silence / `0.25s` minimum speech / `20s` max speech. Nemotron and Zipformer remain `hide-speculative`; they can run internally, but should not be visible transcript text.

## Current Human-Reference Baseline

`ami-meetings/ES2002a` is the first human-reference fixture. MindCap's current local Cohere Transcribe path scored:

- strict WER: `0.4505`
- content WER: `0.3298`
- CER: `0.3322`
- RTF: `0.212`

Use content WER for product comparison and strict WER for verbatim-transcript diagnostics.

## Candidate Shortlist

The current shortlist is recorded in `candidates/shortlist.md`.

Downloaded candidates in `%APPDATA%/MindCap/models/`:

- Qwen3-ASR 0.6B Int8
- NVIDIA Nemotron Speech Streaming 0.6B Int8
- NVIDIA Parakeet TDT 0.6B V2 Int8
- NVIDIA Parakeet TDT 0.6B V3 Int8
- SenseVoice Small Multilingual Int8
- FireRedASR2 CTC Chinese/English Int8

Zipformer and local Cohere remain benchmark controls. No candidate should be promoted from public benchmark scores alone.

## First AMI Slice Results

Fixture: `ami-es2002a-slice-050-300`, 250 seconds of AMI `ES2002a` with human manual reference.

| Candidate | RTF | WER | Content WER | CER |
|---|---:|---:|---:|---:|
| Parakeet TDT 0.6B V2 Int8 | 0.048 | 0.359 | 0.237 | 0.211 |
| Parakeet TDT 0.6B V3 Int8 | 0.048 | 0.362 | 0.248 | 0.227 |
| Cohere local baseline | 0.170 | 0.369 | 0.252 | 0.255 |
| SenseVoice Small Int8 | 0.024 | 0.402 | 0.254 | 0.247 |
| FireRedASR2 CTC Int8 | 0.133 | 0.521 | 0.398 | 0.326 |
| Nemotron Speech Streaming 0.6B Int8 | 0.055 | 0.713 | 0.655 | 0.606 |
| Qwen3-ASR 0.6B Int8 | 0.332 | 0.998 | 0.998 | 0.996 |

Current read: Parakeet v2 is the first model to promote to full-fixture benchmarking. Parakeet v3 and SenseVoice stay in the fight. Qwen's downloaded ONNX conversion is not usable as-is. Nemotron needs a true continuous-stream benchmark before rejection because the first run used VAD-reset segments.

## Full AMI ES2002a Results

Fixture: full `ami-meetings/ES2002a`, 1272.6 seconds with manual word-level reference.

| Candidate | RTF | WER | Content WER | CER |
|---|---:|---:|---:|---:|
| Parakeet TDT 0.6B V2 Int8 | 0.038 | 0.381 | 0.241 | 0.233 |
| Parakeet TDT 0.6B V3 Int8 | 0.039 | 0.415 | 0.286 | 0.274 |
| SenseVoice Small Int8 | 0.020 | 0.443 | 0.290 | 0.288 |
| Cohere local baseline | 0.212 | 0.451 | 0.330 | 0.332 |

Current read: Parakeet v2 is the first serious MindCap ASR replacement candidate. It beats local Cohere on this full human-reference meeting while running about 5.6x faster than the Cohere baseline.

## Live Replay Results

Live replay feeds 16 kHz audio in 320 ms chunks and records committed transcript output plus live-specific metrics. For VAD-windowed candidates, `First partial` is empty because they do not emit unstable partial hypotheses; they emit committed chunks after VAD endpoint plus decode time.

### AMI ES2002a Slice Live Replay

Fixture: `ami-es2002a-slice-050-300`, 250 seconds.

| Candidate | RTF | Content WER | First partial | First commit | Avg commit lag | Commits | Partials |
|---|---:|---:|---:|---:|---:|---:|---:|
| Parakeet TDT 0.6B V2 Int8 | 0.053 | 0.272 | n/a | 2.33s | 0.78s | 39 | 0 |
| SenseVoice Small Int8 | 0.028 | 0.314 | n/a | 2.28s | 0.63s | 40 | 0 |
| Parakeet TDT 0.6B V3 Int8 | 0.053 | 0.323 | n/a | 2.33s | 0.82s | 37 | 0 |
| Nemotron Speech Streaming 0.6B Int8 | 0.120 | 0.462 | 1.28s | 2.56s | 0.32s | 40 | 117 |
| Current Zipformer live | 0.086 | 0.586 | 9.60s | 11.52s | 0.32s | 31 | 266 |

### AMI ES2002a Slice Rolling-Window Replay

These runs repeatedly decode the latest context window and append only novel text by overlap alignment. They test whether Parakeet v2 can be made to feel more continuously live through rolling local inference without cloud streaming.

| Candidate / policy | RTF | WER | Content WER | CER | Commits | Read |
|---|---:|---:|---:|---:|---:|---|
| Parakeet v2, rolling 10s context / 2s step | 0.358 | 0.540 | 0.478 | 0.409 | 95 | Too much reconciliation error; worse than VAD live. |
| Parakeet v2, rolling 20s context / 5s step | 0.302 | 0.726 | 0.759 | 0.618 | 44 | Worse; context/window shifts make text merge unstable. |

Current read: rolling-window append is not the path to Granola-level local transcription. It is slower and less accurate than waiting for clean VAD endpoints with Parakeet v2. The live product experiment should use Parakeet v2 committed VAD segments as the visible transcript, then tune VAD endpoint latency and segment quality.

### AMI ES2002a Slice Dual-Lane Replay

These runs pair a speculative streaming lane with Parakeet v2 as the committed authority. The speculative lane is scored separately because it is temporary UI text and does not feed Catch Me Up.

| Dual policy | First speculative | First committed | Speculative content WER | Committed content WER | Speculative churn | Combined RTF | Read |
|---|---:|---:|---:|---:|---:|---:|---|
| Nemotron speculative + Parakeet v2 committed | 1.28s | 2.34s | 0.462 | 0.272 | 1.072 | 0.204 | Fast, but speculative quality is below visible-transcript bar. |
| Zipformer speculative + Parakeet v2 committed | 9.60s | 2.34s | 0.586 | 0.272 | 1.187 | 0.157 | Too late and too inaccurate as a speculative lane. |

Current read: the dual architecture is still correct, but neither Nemotron nor current Zipformer earns the visible speculative role yet. Parakeet v2 remains the committed live source. Manual testing should focus on whether speculative text should be hidden, reduced to a subtle "listening/transcribing" affordance, or gated behind confidence/length rules while we search for a better true-streaming model.

### Full AMI ES2002a Live Replay

Fixture: full `ami-meetings/ES2002a`, 1272.6 seconds.

| Candidate | RTF | WER | Content WER | CER | First partial | First commit | Avg commit lag | Commits | Partials |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Parakeet TDT 0.6B V2 Int8 | 0.047 | 0.405 | 0.261 | 0.260 | n/a | 10.83s | 0.88s | 149 | 0 |
| Nemotron Speech Streaming 0.6B Int8 | 0.112 | 0.612 | 0.509 | 0.474 | 2.56s | 2.56s | 0.32s | 156 | 589 |
| Current Zipformer live | 0.075 | 0.680 | 0.592 | 0.512 | 6.40s | 9.92s | 0.32s | 140 | 1257 |

Current read: Parakeet v2 is not a word-by-word partial engine, but it is the best committed-live transcript candidate so far. Nemotron and Zipformer emit partials, but the committed text is not close enough to drive Catch Me Up reliably. The likely product architecture is still two-lane: a fast provisional stream plus Parakeet-quality committed chunks.

## Current Product Direction

MindCap live ASR is moving to a dual-lane local architecture:

- Speculative lane: true streaming `OnlineRecognizer` output emitted as `transcript-speculative`. This text is temporary, visually provisional, and never becomes the transcript-of-record.
- Committed lane: Parakeet TDT 0.6B V2 emitted as `transcript-segment`. This is the visible locked transcript and the source for Catch Me Up.
- Final lane: local Cohere remains optional for post-recording archive polish.

Whisper is excluded from the active path because prior MindCap versions already tested it and it is no longer a target technology for live ASR.

## Reference Runtime Checks

These runs use NVIDIA NeMo/PyTorch under `.codex-run/` for research only. They are not product dependencies. The purpose is to separate model quality from sherpa ONNX export/runtime/chunking quality.

### NeMo Parakeet v2 Chunk Sweep

Fixture: `ami-es2002a-slice-050-300`, 250 seconds.

| Candidate / chunk policy | RTF | WER | Content WER | CER |
|---|---:|---:|---:|---:|
| NeMo Parakeet v2, full 250s context | 0.183 | 0.359 | 0.199 | 0.207 |
| NeMo Parakeet v2, 120s chunks | 0.085 | 0.361 | 0.204 | 0.201 |
| NeMo Parakeet v2, 60s chunks | 0.080 | 0.364 | 0.210 | 0.203 |
| NeMo Parakeet v2, 20s chunks | 0.078 | 0.345 | 0.215 | 0.192 |
| NeMo Parakeet v2, 10s chunks | 0.080 | 0.350 | 0.221 | 0.208 |
| NeMo Parakeet v2, 30s chunks | 0.081 | 0.373 | 0.230 | 0.219 |
| Sherpa Parakeet v2, VAD windows | 0.048 | 0.359 | 0.237 | 0.211 |
| NeMo Parakeet v2, 5s chunks | 0.090 | 0.425 | 0.296 | 0.291 |

Current read: longer context materially improves Parakeet v2. Very short 5 second chunks are below the product bar. 10-20 second chunks are the most relevant live-commit operating range so far, with 60-120 seconds useful as a final/backfill quality target.

### NeMo vs Sherpa With Matched Boundaries

Fixture: full `ami-meetings/ES2002a`, 1272.6 seconds.

| Candidate / chunk policy | RTF | WER | Content WER | CER |
|---|---:|---:|---:|---:|
| Sherpa Parakeet v2, VAD windows | 0.038 | 0.381 | 0.241 | 0.233 |
| NeMo Parakeet v2, same VAD boundaries | 0.026 | 0.380 | 0.240 | 0.236 |
| NeMo Parakeet v2, fixed 30s chunks | 0.021 | 0.439 | 0.309 | 0.289 |

Current read: sherpa ONNX is not materially hurting Parakeet v2 when the same segment boundaries are used. The big variable is chunk policy. Fixed windows can cut through conversation structure and degrade quality even on the official NeMo runtime.

## Promotion Principle

No ASR model earns a product role from public benchmark scores alone. A candidate must beat the current MindCap baseline on MindCap fixtures, run locally, fit the packaging/licensing constraints, and preserve transcript facts well enough for Catch Me Up.
