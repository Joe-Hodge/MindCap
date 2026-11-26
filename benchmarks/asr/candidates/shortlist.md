# MindCap ASR Candidate Shortlist

Date: 2026-05-08

This shortlist is scoped to models that can plausibly satisfy MindCap's local-first product requirement. Hosted ASR APIs are excluded unless they are used only as an opt-in comparison target. The product bar is not generic leaderboard WER: the model must produce punctuated, close-to-verbatim text that is good enough for Catch Me Up while the meeting is still in progress.

## Promotion Gates

Every candidate must pass the same harness before it can replace Zipformer or Cohere in product code:

- Accuracy: content WER, strict WER, CER, entity/number error rate, and punctuation/segmentation quality on AMI, Earnings22, Prof G silver, and short noisy smoke fixtures.
- Live usability: first usable committed block latency, correction churn, punctuation arrival, and whether the text is good enough for Catch Me Up before the final transcript exists.
- Performance: RTF, model load time, memory footprint, CPU/GPU behavior, and all-day idle impact on Windows.
- Product constraints: local-only, native runtime path preferred, no Python sidecar, no cloud audio path by default, distributable license.

## Downloaded Candidate Inventory

| Candidate | Local path | Approx. extracted size | Native sherpa path |
|---|---:|---:|---|
| Qwen3-ASR 0.6B Int8 | `%APPDATA%/MindCap/models/sherpa-onnx-qwen3-asr-0.6b-int8` | 941.9 MB | `OfflineQwen3ASRModelConfig` |
| Nemotron Speech Streaming 0.6B Int8 | `%APPDATA%/MindCap/models/sherpa-onnx-nemotron-speech-streaming-en-0.6b-int8-2026-01-14` | 632.0 MB | transducer/streaming-style sherpa model files |
| Parakeet TDT 0.6B V2 Int8 | `%APPDATA%/MindCap/models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8` | 630.8 MB | `OfflineTransducerModelConfig`, `model_type=nemo_transducer` for VAD-windowed streaming |
| Parakeet TDT 0.6B V3 Int8 | `%APPDATA%/MindCap/models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8` | 640.1 MB | `OfflineTransducerModelConfig`, `model_type=nemo_transducer` for VAD-windowed streaming |
| Parakeet Unified EN 0.6B | Hugging Face cache / NeMo research venv | 2.3 GB `.nemo` | NeMo source runtime; current sherpa path is not promoted |
| IBM Granite Speech 4.1 2B | Hugging Face cache / Transformers research venv | ~4.6 GB safetensors | No native sherpa path validated |
| NVIDIA Canary-Qwen 2.5B | Hugging Face cache / NeMo SpeechLM2 research venv | ~5 GB model assets | No native sherpa path |
| SenseVoice Small Multilingual Int8 | `%APPDATA%/MindCap/models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17` | 229.0 MB | `OfflineSenseVoiceModelConfig` |
| FireRedASR2 CTC Chinese/English Int8 | `%APPDATA%/MindCap/models/sherpa-onnx-fire-red-asr2-ctc-zh_en-int8-2026-02-25` | 740.3 MB | `OfflineFireRedAsrCtcModelConfig` |

## Candidate Reports

### 1. NVIDIA Nemotron Speech Streaming 0.6B Int8

Verdict: highest-priority live replacement candidate.

Why it belongs: Nemotron is the only shortlisted model designed around true low-latency streaming rather than "offline model over VAD chunks." NVIDIA describes it as a 600M parameter English streaming ASR model with cache-aware FastConformer-RNNT, native punctuation/capitalization, and configurable chunk sizes from 80 ms to 1120 ms. A recent on-device ASR survey also identifies Nemotron Speech Streaming as the strongest candidate for real-time English streaming on constrained hardware.

Product fit: best fit for replacing Zipformer in the live transcript lane if sherpa's int8 build performs well on Windows CPU/GPU. It should be tested as the premium "first usable dialogue" source, not just as a final transcript source.

Risks: NVIDIA's official runtime story is NeMo/Riva/NIM on Linux/NVIDIA hardware, while MindCap needs native Windows packaging. The sherpa int8 asset mitigates this, but we still need to prove Windows runtime stability and memory use. License is NVIDIA Open Model License, so promotion needs legal review.

Required tests: AMI and Earnings22 content WER at chunk sizes equivalent to 0.16 s, 0.56 s, and 1.12 s; Catch Me Up summarization from partial committed blocks; correction churn under dual mic/system audio; CPU-only laptop test.

### 2. Qwen3-ASR 0.6B Int8

Verdict: highest-priority committed-block quality candidate.

Why it belongs: Qwen3-ASR is a current open ASR family with 0.6B and 1.7B sizes. The upstream project reports 52 languages/dialects, offline and streaming inference, long-audio support, timestamp prediction, and a strong accuracy/efficiency tradeoff for the 0.6B model. The sherpa Rust API already supports `OfflineQwen3ASRModelConfig`, and we downloaded an int8 ONNX conversion.

Product fit: likely better as a "committed live block" model than an ultra-low-latency token stream. It can run with VAD windows and produce higher-quality punctuated blocks for Catch Me Up while Zipformer or Nemotron handles instant provisional text.

Risks: the local files are from a third-party ONNX conversion of the upstream model, so we need to verify conversion provenance and license chain before bundling. The model is larger than Parakeet/Nemotron int8 and may be too expensive for all-day live use on weaker CPUs.

Required tests: Qwen vs Cohere on AMI/Prof G silver and Earnings22; VAD segment length sweep at 4 s, 8 s, and 15 s; entity/number retention; first committed block latency; memory pressure during simultaneous LLM Catch Me Up.

### 3. NVIDIA Parakeet TDT 0.6B V2 Int8

Verdict: current leading committed-live transcript candidate.

Why it belongs: Parakeet TDT v2 is an English ASR model with punctuation, capitalization, word timestamps, robust numbers, and strong public leaderboard speed/quality claims. The official model is CC BY 4.0, and sherpa has a native transducer integration path.

Product fit: strong candidate for post-VAD live commits and possibly final transcript generation. Since MindCap's main market is English business meetings, v2 may beat v3 despite being older and monolingual.

Risks: not a true word-by-word partial engine in the same way Nemotron or Zipformer are. The benchmark evidence now says the primary risk is chunking, not the sherpa runtime itself. Short fixed chunks lose quality; longer context improves quality; VAD/rolling windows need to be tuned for live use.

Required tests: rolling-window live commit policy at 10-20 seconds of context with overlap and stable-tail replacement; direct v2 vs v3 English comparison on AMI, Earnings22, and Prof G; word timestamp availability; speaker-label tolerance when paired with existing diarization; performance on numbers, acronyms, and company names.

### 4. NVIDIA Parakeet Unified EN 0.6B

Verdict: serious research candidate; not yet a product replacement.

Why it belongs: Parakeet Unified is the first Parakeet-family model that directly targets the offline/streaming gap MindCap is fighting. It is designed as one RNNT model for both offline and streaming use, with published low-latency operating points. That makes it the right model to test before spending more time trying to make Parakeet v2 feel naturally streaming.

Product fit: potentially a future committed live lane if it can run in a deployable local runtime. It should be judged against Parakeet v2 on user-visible commit latency, punctuation/readability, and full-meeting stability rather than only a short slice WER.

Risks: the current benchmark required NVIDIA NeMo from source (`2.8.0rc0`) in a Python research venv. The official buffered RNNT script ran on Windows/CUDA but warned that the requested attention context was not in the checkpoint's supported look-ahead list. In this setup, very low theoretical latency increased runtime cost heavily. No native Rust/sherpa production path has been validated.

Required tests: full streaming/live replay with a production-realistic runtime, timestamps/partial behavior, punctuation quality, memory/VRAM, and whether a deployable ONNX/TensorRT path exists before any app integration work.

### 5. NVIDIA Parakeet TDT 0.6B V3 Int8

Verdict: serious multilingual challenger; must fight v2 for the English default.

Why it belongs: Parakeet v3 expands to 25 European languages and keeps punctuation, capitalization, and timestamps. Its public model card reports strong AMI WER and high throughput. It is CC BY 4.0 and has the same sherpa native transducer path as v2.

Product fit: better candidate than v2 if MindCap wants cross-European-language meetings without a separate multilingual model. For the immediate Granola-like English experience, it should not be assumed better than v2.

Risks: multilingual capacity may trade off some English-only accuracy. Needs the same VAD-window behavior validation as v2.

Required tests: v2/v3 bakeoff on English first; then multilingual smoke fixtures once English promotion is decided.

### 6. SenseVoice Small Multilingual Int8

Verdict: fast wildcard; good enough to keep benchmarking.

Why it belongs: SenseVoice is compact, sherpa-native, multilingual, and supports English with inverse text normalization. It replaces Moonshine in the active shortlist because Moonshine tiny/base already produced weak MindCap Lite results.

Product fit: likely not the premium English default, but it is fast enough to matter for low-resource machines and multilingual fallback.

Risks: English meeting quality and punctuation are uncertain; output needs Catch Me Up testing before any product role.

Required tests: AMI, Earnings22, multilingual smoke fixtures, punctuation quality, and low-resource CPU behavior.

### 7. FireRedASR2 CTC Chinese/English Int8

Verdict: fast CTC wildcard; currently below the bar.

Why it belongs: FireRedASR2 CTC is a newer sherpa-native CTC model with English support. It is useful as a control for whether a fast CTC model can get close to the higher-quality transducer/encoder-decoder candidates.

Product fit: not a leading candidate after the first AMI slice, but useful as a regression/control candidate.

Risks: weaker punctuation/meeting fidelity than Parakeet, Cohere, and SenseVoice in the first run.

Required tests: one more short noisy fixture and Earnings22 before dropping it fully.

### 8. IBM Granite Speech 4.1 2B

Verdict: strongest local quality-lane challenger for business calls; not yet a live-lane replacement.

Why it belongs: Granite Speech 4.1 2B is a 2026 speech-language model with punctuation, truecasing, multilingual ASR, and keyword biasing. It is Apache-2.0 and sits near the top of the Open ASR leaderboard, making it strategically important for avoiding a Parakeet-only product story.

Product fit: not a direct live-stream replacement. It is an autoregressive Transformers model today, so the realistic MindCap role is a local premium correction/export lane, or a hardware-gated "high accuracy" mode if later chunk/prompt/runtime work can be packaged. It is especially interesting because keyword biasing could help MindCap spell attendee names, companies, and meeting-specific jargon.

Risks: no native Rust/sherpa path has been validated. The first pass ran in a Python research venv with CUDA/bfloat16. Chunked long-form behavior, VRAM, load time, and Windows packaging are unresolved.

Required tests: more Earnings22 dialects, entity/number stress, keyword-bias A/B, memory/VRAM measurement, and an ONNX/Optimum/vLLM-local feasibility check.

### 9. NVIDIA Canary-Qwen 2.5B

Verdict: serious high-quality correction candidate; not a live lane candidate yet.

Why it belongs: Canary-Qwen is a top Open ASR leaderboard model from NVIDIA and produced the first non-Parakeet result that beat Parakeet v2's slice content WER in our harness. Its transcript was readable and punctuated.

Product fit: possible post-commit correction/export lane, especially on high-end local hardware. It is not currently suitable for the default live lane because the successful path used NeMo SpeechLM2 and 40-second chunks.

Risks: heavier than Parakeet and Granite in practical integration terms, no native product runtime, and the current benchmark is a smoke slice rather than a full-meeting promotion run.

Required tests: full AMI, Earnings22, shorter chunk sweep, clean warm-cache RTF/load timing, VRAM, and whether a deployable ONNX/TensorRT path exists.

## First Benchmark Pass

Fixture: `ami-es2002a-slice-050-300`, a 250-second human-reference AMI meeting slice with 87 manual-reference segments.

| Rank | Candidate | RTF | Strict WER | Content WER | CER | Read |
|---:|---|---:|---:|---:|---:|---|
| 1 | IBM Granite Speech 4.1 2B, 40s chunks | 0.132 | 0.338 | 0.206 | 0.213 | Best first-pass quality result, but research runtime only. |
| 2 | NVIDIA Canary-Qwen 2.5B, 40s chunks | 0.424 | 0.348 | 0.217 | 0.217 | Strong readable correction-lane candidate, but heavy NeMo SpeechLM2 path. |
| 3 | Parakeet TDT 0.6B V2 Int8 | 0.048 | 0.359 | 0.237 | 0.211 | Best native product-runtime result. Promote to full AMI/Earnings22 next. |
| 4 | Parakeet TDT 0.6B V3 Int8 | 0.048 | 0.362 | 0.248 | 0.227 | Very close to v2, but v2 wins on English here. |
| 5 | Local Cohere Transcribe Int8 | 0.170 | 0.369 | 0.252 | 0.255 | Current baseline; beaten slightly by Parakeet v2/v3 on this slice. |
| 6 | SenseVoice Small Int8 | 0.024 | 0.402 | 0.254 | 0.247 | Extremely fast and near Cohere content WER; keep as fallback/wildcard. |
| 7 | IBM Granite 4.0 1B Speech, 40s chunks | 0.120 | 0.399 | 0.283 | 0.277 | Older Granite control; 4.1 is the meaningful version. |
| 8 | FireRedASR2 CTC Int8 | 0.133 | 0.521 | 0.398 | 0.326 | Below current quality bar. |
| 9 | Nemotron Speech Streaming 0.6B Int8 | 0.055 | 0.713 | 0.655 | 0.606 | Fast but poor with naive VAD reset strategy; needs true continuous-stream evaluation before final rejection. |
| 10 | Qwen3-ASR 0.6B Int8 | 0.332 | 0.998 | 0.998 | 0.996 | Current ONNX conversion/config emits corrupted non-English fragments; failed candidate until provenance/config is fixed. |

Open ASR gauntlet smoke conclusion: the first leaderboard batch changed the map, but did not dethrone Parakeet v2. Granite Speech 4.1 and Canary-Qwen are legitimate local correction-lane research challengers. Granite 4.1 beat Parakeet v2 on the smoke slice while running faster than Canary-Qwen and offering keyword biasing, but it still needs full-meeting promotion.

### Parakeet Unified EN 0.6B Research Pass

Fixture: `ami-es2002a-slice-050-300`, 250 seconds. Runtime: NeMo source install in `.codex-run/asr-nemo-venv` on CUDA. These are research results only, not product-runtime measurements.

| Candidate / policy | Theoretical latency | RTF | Strict WER | Content WER | CER | Read |
|---|---:|---:|---:|---:|---:|---|
| Parakeet Unified offline/full slice | n/a | 0.085 | 0.352 | 0.235 | 0.239 | Tied with native Parakeet v2 on content WER, worse CER. |
| Parakeet Unified buffered streaming | 1.12s | 0.234 | 0.354 | 0.226 | 0.228 | Best slice content WER among Unified runs; slightly better than native v2 slice, but slower runtime. |
| Parakeet Unified buffered streaming | 0.56s | 0.420 | 0.376 | 0.254 | 0.253 | Below Parakeet v2 quality and much slower than real time in this setup. |
| Parakeet Unified buffered streaming | 0.24s | 0.760 | 0.359 | 0.230 | 0.239 | Competitive content WER, but too expensive in this Windows NeMo path. |

Fixture: full `ami-meetings/ES2002a`, 1272.6 seconds.

| Candidate / policy | Theoretical latency | RTF | Strict WER | Content WER | CER | Read |
|---|---:|---:|---:|---:|---:|---|
| Parakeet Unified buffered streaming | 1.12s | 0.122 | 0.417 | 0.290 | 0.282 | Does not beat full-file Parakeet v2 live or offline baselines. |

Unified conclusion: do not replace the Parakeet v2 committed lane based on this run. Unified remains worth a focused runtime/deployment investigation because its intended architecture matches MindCap's problem, but our first Windows NeMo pass did not beat Parakeet v2 on the full AMI fixture and is not currently product-integrable.

## Full AMI ES2002a Promotion Run

Fixture: full `ami-meetings/ES2002a`, 1272.6 seconds with manual word-level reference.

| Rank | Candidate | RTF | Strict WER | Content WER | CER | Read |
|---:|---|---:|---:|---:|---:|---|
| 1 | Parakeet TDT 0.6B V2 Int8 | 0.038 | 0.381 | 0.241 | 0.233 | Clear first promotion candidate. Beats Cohere and runs much faster. |
| 2 | IBM Granite Speech 4.1 2B, 40s chunks | 0.141 | 0.450 | 0.274 | 0.295 | Best leaderboard smoke challenger, but loses to Parakeet v2 on the full meeting. |
| 3 | Parakeet TDT 0.6B V3 Int8 | 0.039 | 0.415 | 0.286 | 0.274 | Still viable, but v2 is better for English meetings here. |
| 4 | SenseVoice Small Int8 | 0.020 | 0.443 | 0.290 | 0.288 | Fastest viable fallback/wildcard, but below Parakeet quality. |
| 5 | Local Cohere Transcribe Int8 | 0.212 | 0.451 | 0.330 | 0.332 | Current baseline, beaten by all three promoted candidates on this fixture. |

## Earnings22 Business Promotion Run

Fixture: `earnings22/4481952-evolution-mining`, 3709.6 seconds with human transcript.

| Rank | Candidate / policy | RTF | Strict WER | Content WER | CER | Read |
|---:|---|---:|---:|---:|---:|---|
| 1 | IBM Granite Speech 4.1 2B, 40s chunks | 0.228 | 0.081 | 0.079 | 0.050 | New business-call quality leader. |
| 2 | IBM Granite Speech 4.1 2B, 20s chunks | 0.232 | 0.111 | 0.109 | 0.077 | Still strong; likely minimum useful correction-window range starts here. |
| 3 | IBM Granite Speech 4.1 2B, 10s chunks | 0.246 | 0.126 | 0.121 | 0.091 | Competitive but visibly lower quality than 20s/40s. |
| 4 | NeMo Parakeet v2, 40s chunks | 0.010 | 0.174 | 0.138 | 0.114 | Much better than sherpa VAD Parakeet, but behind Granite. |
| 5 | Sherpa Parakeet v2, VAD windows | 0.060 | 0.378 | 0.356 | 0.331 | Dropped too much content on this call; VAD/segmentation failure. |

Earnings22 conclusion: Granite 4.1 is the first non-Parakeet candidate to win a serious business-speech benchmark. The Parakeet fixed-window control proves the product VAD path can undercount speech on long calls, but Granite still wins on the fairer fixed-window comparison. This promotes Granite 4.1 to quality-lane feasibility work, not live-lane product integration.

## Context Packet Scoring

The ASR harness now supports `--context <context_packet.json>`. A context packet contains local vocabulary MindCap could know at record start: attendees, organizations, projects, screen terms, domain acronyms, and likely meeting-specific entities. The scorer reports spoken term recall, mention recall, hallucinated unspoken terms, and over-mentioned context terms.

Fixture: `earnings22/4481952-evolution-mining`, context packet `earnings22-4481952-evolution-mining-context`.

| Candidate / policy | Spoken term recall | Mention recall | Hallucinated unspoken terms | Read |
|---|---:|---:|---:|---|
| IBM Granite Speech 4.1 2B, 40s chunks | 1.000 | 0.978 | 1 / 2 | Best context completeness. |
| NeMo Parakeet v2, 40s chunks | 1.000 | 0.933 | 1 / 2 | Good entity retention, still behind Granite. |
| Sherpa Parakeet v2, VAD windows | 1.000 | 0.728 | 1 / 2 | Term seen at least once, but missing repeated mentions due to segmentation/content loss. |

Context conclusion: the moat is measurable. Context scoring lets MindCap test whether local context packets improve high-value words without hiding hallucination risk. The next step is not just scoring context after the fact, but running context-prompted or hotword-biased ASR where the runtime supports it.

### Context Prompt Injection Check

Fixture: `earnings22/4481952-evolution-mining`, Granite Speech 4.1 2B, 40 second chunks.

| Policy | RTF | Content WER | Mention recall | Hallucinated unspoken terms | Read |
|---|---:|---:|---:|---:|---|
| No context prompt | 0.228 | 0.079 | 0.978 | 1 / 2 | Still the best Granite transcript. |
| Full context prompt | 0.273 | 0.084 | 0.989 | 2 / 2 | Higher mention recall, but worse transcript and more hallucination. |
| High-confidence-only context prompt | 0.298 | 0.091 | 0.989 | 1 / 2 | Avoided one speculative hallucination but still regressed quality and speed. |
| Targeted rare-term context prompt | 0.432 | 0.149 | 0.972 | 1 / 2 | Narrower prompt did not help; insertions exploded. |

Prompt conclusion: local context is strategically important, but direct prompt injection is currently a failed promotion path for Granite 4.1 on this fixture. Scoring only the targeted rare-term packet, no-context Granite already reached `0.966` mention recall and captured every targeted term at least once. Prompted variants reached `1.000` targeted mention recall, but worsened global WER and runtime. The next productive tests are runtime-native keyword biasing, per-term confidence thresholds, and a post-ASR local repair lane that edits only low-confidence names/acronyms rather than steering every chunk.

## Live Replay Benchmark

The live replay rig feeds audio in 320 ms chunks and records both committed transcript quality and live behavior. It does not sleep in wall-clock time; latency metrics are computed on the audio clock plus decode time.

### AMI ES2002a Slice Live Replay

Fixture: `ami-es2002a-slice-050-300`, 250 seconds.

| Rank | Candidate | RTF | Content WER | First partial | First commit | Avg commit lag | Read |
|---:|---|---:|---:|---:|---:|---:|---|
| 1 | Parakeet TDT 0.6B V2 Int8 | 0.053 | 0.272 | n/a | 2.33s | 0.78s | Best committed-live candidate on the slice. |
| 2 | SenseVoice Small Int8 | 0.028 | 0.314 | n/a | 2.28s | 0.63s | Very fast, but behind Parakeet quality. |
| 3 | Parakeet TDT 0.6B V3 Int8 | 0.053 | 0.323 | n/a | 2.33s | 0.82s | Still behind v2 on English. |
| 4 | Nemotron Speech Streaming 0.6B Int8 | 0.120 | 0.462 | 1.28s | 2.56s | 0.32s | Emits partials early but committed text is too inaccurate. |
| 5 | Current Zipformer live | 0.086 | 0.586 | 9.60s | 11.52s | 0.32s | Fast stream architecture, but poor usable text. |

### AMI ES2002a Slice Rolling-Window Replay

This tested whether Parakeet v2 could become more continuously live by repeatedly decoding overlapping context windows and appending only novel text.

| Candidate / policy | RTF | Strict WER | Content WER | CER | Read |
|---|---:|---:|---:|---:|---|
| Parakeet v2, rolling 10s context / 2s step | 0.358 | 0.540 | 0.478 | 0.409 | Not viable; merge/reconciliation errors dominate. |
| Parakeet v2, rolling 20s context / 5s step | 0.302 | 0.726 | 0.759 | 0.618 | Not viable; worse than VAD live despite more context. |

Rolling conclusion: do not build the first product version around rolling decode/append. For local-only Granola-level work, the next candidate architecture is Parakeet v2 as the visible committed transcript from clean VAD endpoints, with endpoint latency tuned aggressively and no low-quality Zipformer text shown as transcript.

### AMI ES2002a Slice Dual-Lane Replay

Fixture: `ami-es2002a-slice-050-300`, 250 seconds.

| Dual policy | First speculative | First committed | Speculative content WER | Committed content WER | Speculative churn | Read |
|---|---:|---:|---:|---:|---:|---|
| Nemotron speculative + Parakeet v2 committed | 1.28s | 2.34s | 0.462 | 0.272 | 1.072 | Fast, but too inaccurate/churny for visible transcript text. |
| Zipformer speculative + Parakeet v2 committed | 9.60s | 2.34s | 0.586 | 0.272 | 1.187 | Worse than Nemotron and not meaningfully instant here. |

Dual-lane conclusion: Parakeet v2 has earned the committed authority role. Nemotron is the current best speculative baseline, but it has not earned visible transcript status. Next work should either gate speculative display aggressively or search for a better local true-streaming model, excluding Whisper.

### Full AMI ES2002a Live Replay

Fixture: full `ami-meetings/ES2002a`, 1272.6 seconds.

| Rank | Candidate | RTF | Strict WER | Content WER | CER | First partial | First commit | Avg commit lag | Read |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---|
| 1 | Parakeet TDT 0.6B V2 Int8 | 0.047 | 0.405 | 0.261 | 0.260 | n/a | 10.83s | 0.88s | Best committed-live candidate. First commit is late here because the full file starts with pre-meeting chatter/silence. |
| 2 | Nemotron Speech Streaming 0.6B Int8 | 0.112 | 0.612 | 0.509 | 0.474 | 2.56s | 2.56s | 0.32s | Early partials, but not accurate enough. |
| 3 | Current Zipformer live | 0.075 | 0.680 | 0.592 | 0.512 | 6.40s | 9.92s | 0.32s | Current live path remains below the Catch Me Up bar. |

Live-benchmark conclusion: Parakeet v2 should be evaluated as the committed live transcript lane. It does not replace the UI's instant partial text by itself, but it is currently the only tested local model producing committed chunks close enough to plausibly drive Catch Me Up mid-meeting.

## Reference Runtime Findings

These runs use NVIDIA NeMo/PyTorch under `.codex-run/` for research only. They are not product dependencies. The question was whether a different runtime than sherpa ONNX would unlock materially better results.

### AMI ES2002a Slice, NeMo Parakeet v2 Chunk Sweep

Fixture: `ami-es2002a-slice-050-300`, 250 seconds.

| Chunk policy | RTF | Strict WER | Content WER | CER | Read |
|---|---:|---:|---:|---:|---|
| Full 250s context | 0.183 | 0.359 | 0.199 | 0.207 | Best quality; proves context helps, but too latent for live commits. |
| 120s chunks | 0.085 | 0.361 | 0.204 | 0.201 | Near full-context quality; useful final/backfill reference. |
| 60s chunks | 0.080 | 0.364 | 0.210 | 0.203 | Strong backfill candidate, still too latent for live. |
| 20s chunks | 0.078 | 0.345 | 0.215 | 0.192 | Best live-relevant fixed window so far. |
| 10s chunks | 0.080 | 0.350 | 0.221 | 0.208 | Live-relevant; likely minimum useful context range. |
| 30s chunks | 0.081 | 0.373 | 0.230 | 0.219 | Worse than 10-20s on this slice. |
| Sherpa VAD windows | 0.048 | 0.359 | 0.237 | 0.211 | Native product-compatible baseline. |
| 5s chunks | 0.090 | 0.425 | 0.296 | 0.291 | Too short; quality collapses toward current baseline territory. |

### Full AMI ES2002a, Runtime/Boundary Control

Fixture: full `ami-meetings/ES2002a`, 1272.6 seconds.

| Runtime / chunk policy | RTF | Strict WER | Content WER | CER | Read |
|---|---:|---:|---:|---:|---|
| Sherpa Parakeet v2, VAD windows | 0.038 | 0.381 | 0.241 | 0.233 | Current native leading result. |
| NeMo Parakeet v2, same VAD boundaries | 0.026 | 0.380 | 0.240 | 0.236 | Effectively tied with sherpa when boundaries match. |
| NeMo Parakeet v2, fixed 30s chunks | 0.021 | 0.439 | 0.309 | 0.289 | Faster but much worse; fixed windows damage transcript quality. |

Runtime conclusion: sherpa ONNX is not the reason Parakeet v2 looks worse than its best-case NeMo run. The important lever is live segmentation strategy: use enough context, avoid 5 second hard chunks, avoid cutting through speech, and commit only stable text.

## Baselines Kept In The Fight

### Current Zipformer Streaming

Role: instant provisional baseline. It remains valuable only if it provides immediate low-latency text while a better committed model corrects it quickly. It should not be judged as the final "first usable" transcript source unless benchmark results improve materially.

### Local Cohere Transcribe Int8

Role: current high-accuracy local baseline and silver-reference generator. It is not automatically the winner: on the first AMI human-reference fixture it scored content WER `0.3298`, strict WER `0.4505`, CER `0.3322`, and RTF `0.212`. Every shortlisted candidate should beat or clearly complement this result before product promotion.

## Excluded Or Watchlisted

- Whisper.cpp / Whisper large-v3-turbo: useful as an external comparator because MindCap already has some GGML files locally, but it does not fit the current sherpa-native ASR architecture without a new runtime path.
- Moonshine Base/Tiny: removed from the active shortlist because MindCap Lite already tested them and results were not competitive.
- Canary / Canary-Qwen / large multimodal ASR: promising public scores, but heavier NeMo/Python-style integration path and less aligned with native Windows packaging.
- Cloud ASR APIs: useful only for opt-in calibration, never a default MindCap path.

## Sources

- Qwen3-ASR upstream repository: https://github.com/QwenLM/Qwen3-ASR
- Qwen3-ASR technical report: https://arxiv.org/abs/2601.21337
- NVIDIA Nemotron Speech Streaming model card: https://huggingface.co/nvidia/nemotron-speech-streaming-en-0.6b
- NVIDIA Parakeet TDT 0.6B v2 model card: https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2
- NVIDIA Parakeet TDT 0.6B v3 model card: https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3
- SenseVoice sherpa documentation: https://k2-fsa.github.io/sherpa/onnx/sense-voice/index.html
- FireRedASR sherpa documentation: https://k2-fsa.github.io/sherpa/onnx/FireRedAsr/pretrained.html
- On-device streaming ASR survey: https://arxiv.org/abs/2604.14493
- Sherpa ONNX project/docs: https://k2-fsa.github.io/sherpa/onnx/index.html
