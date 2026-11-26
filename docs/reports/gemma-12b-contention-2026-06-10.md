# Gemma 4 12B + Parakeet.cpp GPU Contention — 2026-06-10

Follow-up to the E4B contention test in `docs/reports/parakeet-cpp-spike-2026-06-02.md` ("True Gemma + Parakeet.cpp Contention"), repeated with the experimental workstation model **Gemma 4 12B IT Q4_K_M** (`gemma-4-12b-it-q4km`, ~7.2 GB weights). Hardware: RTX 4070 12 GB (12,282 MiB), Windows 11, desktop session using ~2.2–2.4 GiB at idle.

## Method

- **ASR side:** `mindcap-asr-worker.exe` + `parakeet.dll` (CUDA), Parakeet TDT 0.6B v2 **Q8** (`tdt-0.6b-v2-q8_0.gguf`), fixed 40 s windows (63 chunks, no overlap) over `earnings22/4481601-urbanimmersive` `audio_16k_mono.wav` (2,515.8 s). Chunks pre-sliced; worker driven over stdin JSON exactly like `inference.rs` does in the app.
- **LLM side:** `llm_bench.exe` (debug, CUDA, `--n-gpu-layers 999` default), case `long-noisy-transcript-summary`, context 4,096 tokens.
- **Concurrent protocol:** ASR loop started first (4 passes, ~98 s), LLM started ~4 s later so its load (7.2 s) and full generation (18.2 s) land inside the ASR window. VRAM sampled via `nvidia-smi` at 1 Hz.
- ASR pass times for the concurrent run are diluted: the LLM only overlaps the first ~30 s of the 98.5 s ASR window, so per-pass averages understate contention during actual overlap.

## Results

| Run | 12B generation | ASR wall / pass | ASR transcript SHA-256 | Peak VRAM |
|---|---:|---:|---|---:|
| ASR alone (3 passes) | n/a | 20.8 s (RTF 0.0083) | `d2ae4005e623…` all passes | n/a |
| 12B alone | **27.2 tok/s** (364 tok / 13.4 s, load 9.8 s) | n/a | n/a | n/a |
| Concurrent | **20.1 tok/s** (−26 %) | 24.6 s avg (−18 %, diluted) | `d2ae4005e623…` all 4 passes — identical | **11,888 / 12,282 MiB** |

Case score was 0.94 in both baseline and concurrent runs (same single `budget was` near-miss as the full 2026-06-10 benchmark run), with identical output token counts — generation quality was unaffected by contention.

Raw artifacts (local-only, results dirs are gitignored by convention):
- `benchmarks/llm/results/parakeet-contention-12b-baseline/20260610-231532-gemma-4-12b-it-q4km/`
- `benchmarks/llm/results/parakeet-contention-12b-concurrent/20260610-231710-gemma-4-12b-it-q4km/`
- `%TEMP%/mindcap-12b-contention/` (ASR timing JSON, transcripts hashes, VRAM CSV)

## Read

1. **It fits — barely.** Peak VRAM hit 11,888 of 12,282 MiB: **394 MiB headroom (~3 %)** with the desktop already using ~2.4 GiB. No OOM, no shared-memory spill observed at 4,096-token context.
2. **Transcript determinism held.** All 7 ASR passes across both runs produced byte-identical transcripts. Concurrent 12B generation does not corrupt or alter ASR output, same as the E4B result.
3. **Both sides slow down moderately.** 12B generation −26 % (vs −17 % for E4B in the 06-02 spike); ASR −18 % on diluted averages. Acceptable degradation, no pathological collapse.
4. **The headroom does not survive real app conditions.** The app's chat/notes paths use 8,192-token contexts (larger KV cache than this test's 4,096), and any other GPU consumer (browser, Electron apps, second monitor compositing) routinely takes 0.5–1 GiB. Either would push past the limit into WDDM shared-memory spill or OOM.

## Product decision

- **Keep `scheduler.rs` GPU_LOCK serialization as the default for 12B.** Unlike E4B (which coexists with ~5.5 GiB spare), 12B + Parakeet concurrency is a ~3 %-headroom gamble on a 12 GB card.
- **Concurrency may be enabled adaptively later:** `scheduler.rs` already queries NVML for free VRAM; a gate like "allow concurrent ASR during 12B generation only if free VRAM > 3.5 GiB" would be evidence-consistent with this run.
- For the 12B Pro tier on 12 GB cards, the retro-transcription UX should expect **queued, not concurrent** ASR while a 12B generation is in flight (and vice versa). On 16 GB+ cards this can be revisited.

## Follow-ups

- Repeat with 8,192-token context to measure the real app-shaped KV footprint (expected +300–500 MiB, i.e. eliminating current headroom).
- Long-form import (60–90 min audio) under sustained 12B chat load, per the 06-02 spike's outstanding gate.
