# MindCap

Private meeting notes for Windows. MindCap records a call, transcribes it as people speak and writes the notes on your own PC. You can then ask questions across every meeting you have recorded. Nothing is uploaded.

[![Watch the MindCap demo: a meeting is transcribed live, then summarised by a local model.](demo/film/poster.jpg)](demo/film/mindcap.mp4)

**[Watch the demo](demo/film/mindcap.mp4)** · **[Run it from source](#quick-start)** · [Benchmarks](#model-evaluation--benchmarking-story) · [Architecture](#v2-architecture)

> MindCap started as a commercial product at Auromind. Commercial development has ended, and the desktop app, a synthetic demo workspace and the speech and language model benchmarks are now open source. [Engineering case study](https://auromind.co.uk)

---

## Why MindCap Exists

Most AI meeting assistants upload raw audio to third-party clouds, require monthly subscriptions, or wrap bloated Electron/Python stacks around external runtimes like Ollama. For a confidential call, that means a copy of the conversation lives on someone else's servers.

MindCap V2 was engineered from the ground up in **Rust + Tauri v2** around three constraints:

1. **Zero Cloud Dependency for Core AI** — Dual-stream WASAPI audio capture, speech-to-text, speaker diarization, screen context indexing, and LLM note generation all execute locally on-device.
2. **Self-Contained Native Runtime** — No Ollama, no Python subprocesses, no Node backend. Live ASR runs in-process via `sherpa-onnx`, LLM inference runs in-process via `llama-cpp-2`, and post-recording GPU ASR runs in a process-isolated Rust worker (`mindcap-asr-worker.exe`) loading `parakeet.dll` over C FFI.
3. **Evidence-Driven Model Governance** — No model earns a default slot from public leaderboards alone. Every ASR and LLM candidate is evaluated against MindCap's own Rust benchmark harnesses (`benchmarks/`).

---

## Interface Showcase (Light Academia UI)

The frontend is built in vanilla HTML, CSS, and ES modules (zero frontend framework overhead) with a warm parchment-and-ink **Light Academia** aesthetic. All screenshots below are captured from MindCap's isolated synthetic **Northstar Release** Demo Mode.

| Structured AI Notes Synthesis | Local Memory Chat (On-Device Gemma) |
| :---: | :---: |
| ![AI Notes Synthesis](demo/portfolio/04_session_ai_synthesis.png) | ![Local Memory Chat](demo/portfolio/08_chat_local_memory.png) |
| **Activity & UIAutomation Screen Ledger** | **Local AI & Model Configuration** |
| ![Screen Context Ledger](demo/portfolio/09_activity_screen_ledger.png) | ![Settings AI Models](demo/portfolio/10_settings_ai_models.png) |

---

## V2 Architecture

```mermaid
flowchart LR
    subgraph Capture["Audio & Screen Capture (Windows)"]
        A["WASAPI Dual-Stream<br/>Mic + System Loopback"] --> B["16 kHz Resampler<br/>+ Peak VAD Gate"]
        U["Windows UIAutomation<br/>10s Foreground Tree Walk"] --> P["Privacy Shield<br/>Password/Auth/Title Drop"]
    end

    subgraph ASR["Local Speech-to-Text"]
        B --> L["Live Committed Lane<br/>sherpa-onnx Parakeet TDT 0.6B V2<br/>over Silero VAD"]
        B -.-> S["Optional Speculative Lane<br/>Nemotron / Zipformer (Off by Default)"]
        B --> W["Post-Recording GPU Worker<br/>mindcap-asr-worker.exe → parakeet.dll<br/>(Fallback: Cohere ONNX / Zipformer)"]
    end

    subgraph Intelligence["Native Local LLM & Memory"]
        G["GPU Scheduler (scheduler.rs)<br/>NVML/WMI VRAM + GPU_LOCK"]
        LLM["llama-cpp-2 (In-Process GGUF)<br/>Gemma 4 E4B IT Q4_K_M / 12B Tier"]
        DB["SQLite + FTS5 + sqlite-vec<br/>Sessions, People, Captures, Context Events"]
        P --> CE["Context Normalizer<br/>(context_engine.rs)"] --> DB
        L --> DB
        W --> DB
        W <--> G
        LLM <--> G
        DB <--> LLM
    end

    DB --> UI["Tauri v2 IPC → Vanilla HTML/CSS/JS UI"]
    LLM --> UI
```

### Component Breakdown

| Layer | Implementation | Key Modules |
| :--- | :--- | :--- |
| **Audio Capture** | WASAPI dual-stream (microphone + system loopback), linear 16 kHz resampling, peak VAD gating | `src-tauri/src/audio.rs` |
| **Live STT (Committed)** | In-process `sherpa-onnx` running **Parakeet TDT 0.6B V2** over Silero VAD (`0.60s` trailing silence / `0.25s` min speech / `20s` max speech) | `src-tauri/src/stt.rs` |
| **Live STT (Speculative)** | Optional `OnlineRecognizer` lane (`MINDCAP_SPECULATIVE_STT=nemotron\|zipformer\|auto`) emitting provisional UI text that never becomes transcript-of-record | `src-tauri/src/stt.rs` |
| **Post-Recording ASR** | Process-isolated `mindcap-asr-worker.exe` driving **`parakeet.cpp`** (`parakeet.dll` via `libloading` FFI) with adaptive bounded segmentation; falls back to local **Cohere Transcribe** (ONNX) then Zipformer | `src-tauri/src/inference.rs`, `segmenter.rs`, `src/bin/mindcap-asr-worker.rs` |
| **Local LLM** | In-process **`llama-cpp-2`** GGUF inference (CUDA default, CPU fallback). Default: **Gemma 4 E4B IT Q4_K_M**; workstation tier: **Gemma 4 12B IT Q4_K_M** | `src-tauri/src/llm.rs`, `model_registry.rs` |
| **GPU Scheduler** | Serializes ASR and LLM workloads (`GPU_LOCK`), queries VRAM via NVML/WMI, and prevents WDDM spill/OOM on 12 GB cards | `src-tauri/src/scheduler.rs`, `sysinfo.rs` |
| **Speaker Diarization** | ONNX Runtime (`ort`) + Kaldi Fbank speaker embedding extraction and clustering | `src-tauri/src/diarization.rs`, `extractor.rs` |
| **Screen Context (Ledger)** | Text-only Windows UIAutomation tree walker + 10s poller + entity/event normalizer | `src-tauri/src/ledger/`, `context_engine.rs` |
| **Local Memory** | Bundled SQLite with FTS5 full-text search, `sqlite-vec` vector indexing, and Editor.js journal persistence | `src-tauri/src/memory/`, `session_store.rs`, `journal_store.rs` |
| **Frontend** | Vanilla HTML/CSS/JS ES modules, Tauri v2 IPC, zero bundler required | `src/` |

---

## Model Evaluation & Benchmarking Story

A core engineering pillar of MindCap is its **custom Rust benchmark suite** (`benchmarks/` and `src-tauri/src/bin/`). Rather than trusting generic leaderboards, every model promotion requires passing product-specific fixtures, privacy redaction checks, latency budgets, and GPU coexistence tests.

### 1. Speech-to-Text Selection: Why Parakeet TDT 0.6B V2 + `parakeet.cpp`

We benchmarked seven local ASR models on human-referenced multi-speaker meeting audio (**AMI `ES2002a`**, 1,272.6 s) and long-form business calls (**Earnings22**):

| Candidate (Full AMI `ES2002a`, 1,272.6 s) | Runtime | RTF (lower is faster) | Strict WER | Content WER | CER |
| :--- | :--- | :---: | :---: | :---: | :---: |
| **Parakeet TDT 0.6B V2 Q6 (40s VAD-pack)** | `parakeet.cpp` CUDA | **0.0060** | **0.3739** | **0.2306** | **0.2289** |
| **Parakeet TDT 0.6B V2 Int8 (VAD)** | `sherpa-onnx` | 0.038 | 0.381 | 0.241 | 0.233 |
| Parakeet TDT 0.6B V3 Int8 (VAD) | `sherpa-onnx` | 0.039 | 0.415 | 0.286 | 0.274 |
| SenseVoice Small Int8 | `sherpa-onnx` | 0.020 | 0.443 | 0.290 | 0.288 |
| Cohere Transcribe Int8 (Local ONNX baseline) | `sherpa-onnx` | 0.212 | 0.451 | 0.330 | 0.332 |

Key architectural findings documented in [`benchmarks/asr/README.md`](benchmarks/asr/README.md) and [`docs/reports/parakeet-cpp-spike-2026-06-02.md`](docs/reports/parakeet-cpp-spike-2026-06-02.md):
- **5.6× faster than local Cohere** in `sherpa-onnx` with materially lower content WER (`0.241` vs `0.330`).
- **Whole-file GPU decode OOMs** (~62 GB CUDA graph allocation on a 12 GB RTX 4070), which drove the design of MindCap's bounded adaptive segmenter (`segmenter.rs`) and isolated worker process (`mindcap-asr-worker.exe`).
- **Chunk policy dominates transcript quality:** 40 s VAD-packed windows beat blind fixed windows on meetings (`0.2306` vs `0.3132` content WER), while fixed 40 s windows won long-form business calls (`0.1319–0.1715` content WER on Earnings22).
- **Live UX gauntlet:** Streaming models (Nemotron, Zipformer) had high partial churn and poor committed accuracy (`0.462–0.586` content WER), so Parakeet V2 over tuned Silero VAD (`0.60s` trailing silence) became the committed live authority.

### 2. Local LLM Selection: Why Gemma 4 E4B IT (and 12B Workstation Tier)

MindCap's LLM evaluation registry ([`benchmarks/models/approved-models.json`](benchmarks/models/approved-models.json)) gates candidates across weighted product tasks (`llm_bench`), end-to-end app regression (`app_ai_regression`), Catch Me Up (`catchup_bench`), multi-turn endurance (`chat_endurance_bench`), and recency-balanced memory retrieval (`chat_memory_bench`):

| Model (Q4_K_M GGUF) | Role | Size | RTX 4070 Speed | Verified Results |
| :--- | :--- | :---: | :---: | :--- |
| **Gemma 4 E4B IT** (`ggml-org`) | Default | 5.34 GB | **54.6 tok/s** | `0.9366` weighted LLM score, `3/3` app-AI regression, `9/9` Catch Me Up, `8/8` chat memory; coexists concurrently with `parakeet.cpp` on 12 GB VRAM (~6.6 GiB peak) |
| **Gemma 4 12B IT** (`unsloth`) | Workstation (12 GB+ VRAM) | 7.50 GB | **47 tok/s** (`27 tok/s` long-noisy) | `3/3` app-AI regression, `9/9` Catch Me Up, `12/12` chat endurance, `8/8` chat memory; requires `scheduler.rs` `GPU_LOCK` serialization on 12 GB cards (11.89 / 12.28 GiB peak) |
| **Ministral 3 3B Instruct** | Low-resource fallback | 2.15 GB | — | Apache 2.0 comparator for constrained hardware |
| **Qwen3 4B** | Experimental comparator | 2.50 GB | — | Requires thinking-tag suppression |

See [`docs/model-decisions/2026-04-30-gemma-4-e4b-production-default.md`](docs/model-decisions/2026-04-30-gemma-4-e4b-production-default.md) and [`docs/reports/gemma-12b-contention-2026-06-10.md`](docs/reports/gemma-12b-contention-2026-06-10.md) for full methodology and contention telemetry.

---

## The Ledger: Privacy-Shielded Screen Context

Unlike screenshot-based "recall" tools, **The Ledger** captures **text-only UI metadata** via the Windows UIAutomation (UIA) accessibility API (`src-tauri/src/ledger/tokenizer.rs`) on a lightweight 10-second polling loop:

- **Zero Screenshots / Zero Pixel Storage:** Only visible control text, control type, window title, and process name are extracted (capped at 250 tokens per capture).
- **Hard-Coded Privacy Shield:** Captures are dropped before tree traversal whenever the foreground process matches password managers, vaults, crypto wallets, or banking/auth tools (`1password`, `bitwarden`, `lastpass`, `keepass`, `vault`, `bank`, `lock`, `auth`, `crypto`, `wallet`, `ledgerhq`), or when the window title contains sensitive terms (`login`, `sign in`, `password`, `private`, `incognito`, `inprivate`, `authenticate`, `2fa`, `mfa`, `token`).
- **Desktop & Taskbar Exclusion:** `explorer.exe` desktop/taskbar chrome is ignored.
- **Defense-in-Depth Normalization:** `context_engine.rs` runs a second sensitive-surface check before writing normalized `ContextEvent` records (`ticket_viewed`, `document_viewed`, etc.) into SQLite FTS5.

---

## Quick Start

### Prerequisites

- **Windows 10 / 11** (WASAPI audio loopback and Windows UIAutomation are Windows-native)
- **Rust** stable toolchain (`rustup`) + **MSVC Build Tools** (Visual Studio C++ workload)
- **Node.js 18+** (for Tauri CLI and frontend unit tests)
- **CUDA Toolkit 12/13** (optional — required for the default `local-llm-cuda` feature; CPU-only and non-LLM builds are supported below)

### Option A: Run Synthetic Demo Mode (Recommended First Run)

Demo Mode boots MindCap into a completely isolated profile seeded with the synthetic **Northstar Release** workspace (4 meetings, 3 people, action items, transcripts, AI notes, and Ledger context events) rather than storing demo meetings in `%APPDATA%\MindCap`.

```powershell
# 1. Install Tauri CLI dependency
npm install

# 2. Build MindCap from src-tauri/ (picks up src-tauri/.cargo/config.toml for MSVC /MD CRT alignment)
Push-Location src-tauri
cargo build --no-default-features --features local-llm
Pop-Location

# 3. Launch in isolated Demo Mode
$env:MINDCAP_DEMO_MODE = "1"
$env:MINDCAP_DATA_DIR  = (Resolve-Path ".").Path + "\demo\.runtime\profile"
npm run tauri dev -- --no-default-features --features local-llm
```

The optional filming launcher links the demo profile to the models directory in your normal MindCap installation when that directory exists. After building `src-tauri/target/debug/mindcap.exe`, use the dedicated launcher script:

```powershell
powershell -ExecutionPolicy Bypass -File .\demo\scripts\Start-MindCapDemo.ps1
```

> **Demo Runtime Safety:** If `MINDCAP_DATA_DIR` is set to an invalid or relative path, MindCap fails fast rather than falling back to `%APPDATA%\MindCap`. Demo Mode skips the onboarding wizard without mutating persistent onboarding flags and namespaces planner storage. It never reads the real desktop into the Ledger.

The seeded notes, transcripts, people and Ledger events work without any model files. Recording and chat need the speech and language models, which Demo Mode does not download. Run MindCap once without the demo variables so onboarding downloads the language model into `%APPDATA%\MindCap\models`, add the speech model files listed under [Local Model Files](#local-model-files), then use the launcher above, which links that folder into the demo profile.

### Option B: Full Local Inference Build (CUDA)

With the NVIDIA CUDA Toolkit installed, `local-llm-cuda` is enabled by default:

```powershell
npm install
npm run tauri dev
```

#### Local Model Files

Large model weights are not committed to Git. Place GGUF and ONNX models in `%APPDATA%\MindCap\models` (or a local `Models/` folder during development):

- **LLM (Default):** `gemma-4-E4B-it-Q4_K_M.gguf` from [`ggml-org/gemma-4-E4B-it-GGUF`](https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF)
- **LLM (Workstation 12 GB+):** `gemma-4-12b-it-Q4_K_M.gguf` from [`unsloth/gemma-4-12b-it-GGUF`](https://huggingface.co/unsloth/gemma-4-12b-it-GGUF)
- **Live STT:** extract [`sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8.tar.bz2`](https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8.tar.bz2) into the models folder as `sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8/`, and add [`silero_vad.onnx`](https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx) beside it. Onboarding downloads only the language model.
- **Post-Recording GPU ASR (Optional):** `parakeet.dll` + GGML CUDA DLLs + `tdt-0.6b-v2-q8_0.gguf` (see [`docs/reports/parakeet-cpp-spike-2026-06-02.md`](docs/reports/parakeet-cpp-spike-2026-06-02.md) for MSVC/CUDA build instructions)

---

## Testing & Benchmarks

### Verify the Windows build without model weights

From the repository root, build the app and run the synthetic demo-profile tests. The Windows speech library downloads during the first build. These checks use the non-LLM configuration.

```powershell
Push-Location src-tauri
cargo build --locked --no-default-features --bin mindcap
cargo test --locked --no-default-features --bin mindcap demo -- --test-threads=1
Pop-Location
```

### Unit & Contract Tests

```powershell
# Rust backend unit tests (run from src-tauri/ so .cargo/config.toml is loaded; no CUDA required)
Push-Location src-tauri
cargo test --bin mindcap --no-default-features
Pop-Location

# Frontend ES module, view-model, privacy, and Demo Mode contract tests
node --test tests/*.test.mjs
```

### Running the Benchmark Harnesses

```powershell
Push-Location src-tauri

# Validate the LLM benchmark manifest without loading a model
cargo run --bin llm_bench --no-default-features -- --manifest ../benchmarks/llm/manifest.json --dry-run

# Run the LLM benchmark suite against a local GGUF model
cargo run --bin llm_bench -- --manifest ../benchmarks/llm/manifest.json --model ../Models/gemma-4-E4B-it-Q4_K_M.gguf --model-id gemma-4-e4b-it-q4km

Pop-Location
```

See [`benchmarks/llm/README.md`](benchmarks/llm/README.md), [`benchmarks/asr/README.md`](benchmarks/asr/README.md), and [`benchmarks/app-ai/README.md`](benchmarks/app-ai/README.md) for full harness documentation.

---

## Repository Structure

```text
MindCap/
├── src/                         # Vanilla HTML/CSS/JS Light Academia frontend
│   ├── index.html               # Main application shell
│   ├── css/                     # Modular design tokens & view stylesheets
│   ├── fonts/                   # Local EB Garamond, Playfair Display, IBM Plex Mono
│   └── js/                      # Modular ES modules (home, live, notes, people, chat, ledger, settings)
├── src-tauri/                   # Rust / Tauri v2 backend
│   ├── Cargo.toml               # Crate config & feature flags (local-llm-cuda, local-llm, lite)
│   ├── tauri.conf.json          # Tauri v2 window & bundle configuration
│   └── src/
│       ├── audio.rs             # WASAPI dual-stream mic + system loopback capture
│       ├── stt.rs               # Live sherpa-onnx Parakeet TDT 0.6B V2 over Silero VAD
│       ├── inference.rs         # Post-recording parakeet.cpp worker + Cohere/Zipformer fallbacks
│       ├── segmenter.rs         # Bounded audio chunking & overlap stitching
│       ├── llm.rs               # In-process llama-cpp-2 GGUF inference & prompt templates
│       ├── scheduler.rs         # NVML/WMI VRAM monitoring & GPU_LOCK serialization
│       ├── context_engine.rs    # Screen-capture normalization & defense-in-depth privacy guard
│       ├── demo.rs              # Isolated Northstar Release synthetic demo seeder
│       ├── ledger/              # Windows UIAutomation tree tokenizer & 10s poller
│       ├── memory/              # SQLite + FTS5 + sqlite-vec local memory store
│       └── bin/                 # mindcap-asr-worker + 12 ASR/LLM benchmark & regression binaries
├── benchmarks/                  # Product-specific ASR, LLM & App-AI evaluation suites
│   ├── models/approved-models.json
│   ├── asr/                     # WER/CER/RTF & live experience gauntlet
│   ├── llm/                     # Weighted prompt/notes/privacy/groundedness pack
│   └── app-ai/                  # End-to-end app-shaped regression fixtures
├── demo/                        # Synthetic Northstar Release fixture, launcher & portfolio captures
├── docs/                        # Model decision records & GPU/ASR engineering reports
└── tests/                       # Node.js frontend view-model, layout & demo-runtime tests
```

---

## License

MindCap is developed by Joe Hodge and distributed under the [MIT License](LICENSE). Pyannote Audio, bundled fonts, Editor.js tools and benchmark transcripts are credited in [Third-party notices](THIRD-PARTY-NOTICES.md). Downloaded models carry their own terms.
