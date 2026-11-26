# mtmd Multimodal Spike (Phase 3 gate) — 2026-06-11

Question: can MindCap reach Gemma 4's native audio/image input through the
`llama-cpp-2` Rust crate it already uses — no sidecars, no Python?

## What was proven

1. **The Rust API exists and builds.** `llama-cpp-2` 0.1.143 (MindCap's pinned
   version) ships a complete `mtmd` module behind the `mtmd` cargo feature:
   `MtmdContext::init_from_file(mmproj, model, params)`,
   `support_audio()/support_vision()`, `MtmdBitmap::from_audio_data(&[f32])`,
   `tokenize(text+marker, bitmaps)`, `chunks.eval_chunks(...)`. The CUDA build
   compiles cleanly on Windows (~29 min cold). New cargo feature:
   `local-llm-multimodal = ["local-llm", "llama-cpp-2/mtmd"]`, spike bin:
   `src-tauri/src/bin/mtmd_spike.rs`.
2. **The input pipeline fits MindCap exactly.** `MtmdBitmap::from_audio_data`
   takes raw f32 PCM — the same 16 kHz mono format MindCap's audio path
   produces. Gemma 4's audio cap is ~30 s per clip; MindCap's live VAD policy
   commits segments at <= 20 s, so committed segments are directly feedable.
3. **A Gemma 4 omni mmproj is already on disk.**
   `%APPDATA%/MindCap/models/mmproj.gguf` (941 MB) pairs with **Gemma 4 E2B**
   and contains both encoders (`clip.vision.projector_type = gemma4v`,
   `clip.audio.projector_type = gemma4a`, 224px images, mel-bin audio).

## What is blocked

`MtmdContext::init_from_file` **aborts inside the C++ clip loader** (exit
code 3, no Rust error) immediately after printing the mmproj vision hparams —
before audio hparams are reached. Reproduced identically:

| Variant | Result |
|---|---|
| 0.1.143, GPU projector | abort after vision hparams |
| 0.1.143, CPU projector (`--mtmd-cpu`) | identical abort |
| 0.1.146 (newest release, 2026-04-30), GPU | identical abort |

Diagnosis: the llama.cpp vendored by every released `llama-cpp-2` predates
**Gemma 4 audio conformer encoder support** (upstream llama.cpp PR #21421,
"mtmd: add Gemma 4 audio conformer encoder support"). The loader recognizes
the metadata keys but aborts constructing the `gemma4a` graph. Because the
crash is in mmproj *loading*, vision input through this omni mmproj is equally
blocked — it is not an audio-only gap.

The lockfile was reverted to 0.1.143 (the version all 2026-06-10/11 benchmark
evidence was produced with) per benchmark governance.

## Unblock condition and acceptance test

Watch `llama-cpp-2` releases for a vendored llama.cpp that includes the Gemma 4
audio conformer PR. Acceptance test (no code changes needed):

```powershell
cargo update -p llama-cpp-2 --precise <new-version>
cargo build --bin mtmd_spike --features local-llm-multimodal
mtmd_spike.exe --model <gemma gguf> --mmproj <mmproj.gguf> --audio <20s wav>
```

Pass = `[spike] mmproj loaded ... audio=true` followed by generated text. Then
re-run the full LLM benchmark pack before promoting the upgraded crate
(prompt/template behavior may shift between vendored llama.cpp versions).

## Design (ready to build once unblocked)

1. **Segment-audio enrichment (first ship).** STT remains transcript-of-record.
   For segments the STT layer marks low-confidence (or user-flagged moments),
   feed the raw <= 20 s segment plus surrounding transcript to the multimodal
   model: "transcribe what is said and note the speaker's tone." Store as an
   annotation on the segment, never as a transcript replacement. Works within
   the existing scheduler GPU_LOCK (it is a retroactive, queueable job).
2. **Opt-in visual queries (second).** Explicit user action ("ask about this
   chart") captures a single frame and runs one mtmd query. This must remain
   opt-in per capture — the Ledger's text-only/no-screenshots posture is a
   stated privacy differentiator (AGENTS.md) and ambient pixel capture would
   contradict the prime directive.
3. **Model pairing.** Each Gemma size needs its matching mmproj
   (the on-disk one fits E2B; 12B needs the unsloth 12B mmproj, separate
   download). VRAM: mmproj ~1 GB resident — on 12 GB cards with the 12B model
   this exceeds the contention headroom measured on 2026-06-10, so multimodal
   jobs on 12B must run serialized through the GPU lock, never concurrent
   with ASR.
