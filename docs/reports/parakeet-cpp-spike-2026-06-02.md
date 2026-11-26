# Parakeet.cpp Production Benchmark Report

Date: 2026-06-02
Branch: `codex/parakeet-cpp-spike`
Upstream tested: `mudler/parakeet.cpp` at `9edf17c3ada66e0f881dcff155492867db7ac4cf`
GPU tested: NVIDIA GeForce RTX 4070, 12 GB VRAM, CUDA 13.2

## Verdict

Parakeet.cpp is now a serious MindCap Pro production candidate, but only for a segmented/chunked GPU backend. It should not replace sherpa-onnx as a simple whole-file drop-in, and it should not replace the live streaming/speculative lane yet.

The strongest result is the full AMI 40s VAD-packed run: Parakeet.cpp CUDA Q6 scored content WER `0.2306` at `0.0060` proc RTF. That beats MindCap's current sherpa Parakeet v2 full AMI content WER `0.241` while running roughly 6x faster on the GPU path. The apples-to-apples same-boundary control also stayed strong: Q6/Q8 scored content WER `0.232` at around `0.010-0.011` RTF.

The second strong result is Earnings22 business-call transcription. On the original Oceanic/Australian call, fixed 40 second chunks plus boundary trim scored best: Parakeet.cpp Q8 reached content WER `0.1319` at `0.0058` proc RTF. A second North American/Canadian Earnings22 call refined the policy: plain Q8 fixed 40s won there with content WER `0.1715` at `0.0068` proc RTF, while boundary trim slightly regressed quality. The production read is now fixed 40s as the business/import anchor, with boundary trim gated rather than unconditional.

The blocker is long-form memory behavior. Whole-file AMI tried to allocate about `62 GB` of CUDA graph memory on a 12 GB RTX 4070 and failed. Whole-file Earnings22 failed with `bad allocation`. MindCap must use bounded segmentation for Parakeet.cpp.

The 2026-06-03 coverage-first tests refined the segmentation recommendation. A raw full-coverage silence snapper is not enough: it preserved all audio and avoided hard cuts, but it hurt full AMI meeting quality (`0.299-0.319` content WER) while still trailing fixed 40s chunks on Earnings22 (`0.158` content WER vs `0.137-0.138`). Boundary trimming improved the coverage fallback (`0.279-0.294` AMI content WER and `0.152-0.156` Earnings22 content WER), and boundary trimming fixed 40s produced the best first-call Earnings22 transcript quality (`0.1319-0.1329` content WER). The second Earnings22 call and Prof G silver checks showed boundary trim is not universally beneficial: the Canadian call trimmed `9.8s` and regressed content WER from `0.1715` to `0.1731`, while Prof G `data-center-debate` trimmed only `4.6s` from 2561s and was effectively neutral/slightly worse than plain fixed 40s. Adding 2s overlap plus exact text dedup helped the coverage-window Earnings22 fallback (`0.142-0.147` content WER), but made AMI worse (`0.334-0.374` content WER) and also made fixed 40s Earnings22 worse (`0.163-0.164` content WER). The production answer is a hybrid segmenter: preserve audio coverage for final/import paths, but keep speech-aware packing/trimming for meeting audio and be conservative about overlap/dedup.

Recommended direction: pursue a MindCap Pro Parakeet.cpp backend, with Q6 as the likely default and Q8 as the quality tier, behind a benchmark/dev feature first. Do not use whole-file decoding. Do not rely only on current committed VAD output for final transcripts. Build an adaptive segmenter that can choose between speech-aware packing, fixed/coverage-preserving chunks, and rescue passes based on coverage health.

The first GPU coexistence passes are encouraging. A controlled CUDA memory-pressure fallback held `6144 MiB` and then `8192 MiB` resident while Parakeet.cpp Q8 decoded Earnings22 fixed 40s + boundary trim. Both runs succeeded with identical transcript quality. A later true native Gemma run also succeeded: MindCap's `llm_bench` loaded `gemma-4-E4B-it-Q4_K_M.gguf` on CUDA while Parakeet.cpp decoded the new Canadian Earnings22 fixture. ASR transcript output stayed byte-identical to the no-LLM baseline. Parakeet.cpp proc RTF moved from `0.00675` to `0.00780`, and Gemma generation speed moved from `47.4 tok/s` to `39.3 tok/s`. This is a real slowdown, but still safely below real time on RTX 4070-class hardware.

The first 60-90 minute stability pass also passed. On `prof-g-markets/iran-markets`, a 4727s podcast/import fixture scored against MindCap Cohere silver reference, Q6/Q8 fixed 40s and fixed 40s + boundary trim all completed. Q8 fixed 40s + boundary trim scored content WER `0.0322` vs Cohere at `0.0063` proc RTF and `0.0066` wall RTF, with peak VRAM around `2423 MiB`. A repeat of the Q8 fixed 40s + boundary trim run produced the same segment text/timing SHA-256 signature and scored the same `0.0322` content WER at `0.00610` proc RTF.

The Windows CUDA native-FFI blocker is now reduced to production hardening, not technical viability. A clean MSVC/CUDA shared build with CMake auto-export produced a real `parakeet.dll`, a usable `parakeet.lib`, exported all expected `parakeet_capi_*` functions, loaded through a tiny Win32 probe, and loaded the Q8 GGUF through `parakeet_capi_load` on CUDA0. Production should still use an explicit exported C ABI instead of relying on auto-export, because auto-export exposed 1,791 symbols.

## Models Tested

Downloaded from `mudler/parakeet-cpp-gguf`:

| Model | File size | Role |
|---|---:|---|
| `tdt-0.6b-v2-q4_k.gguf` | 638,373,152 bytes | size/speed floor |
| `tdt-0.6b-v2-q6_k.gguf` | 775,872,800 bytes | likely Pro default candidate |
| `tdt-0.6b-v2-q8_0.gguf` | 903,835,936 bytes | quality candidate |
| `tdt-0.6b-v2-f16.gguf` | 1,404,218,656 bytes | unquantized control |
| `realtime_eou_120m-v1-q4_k.gguf` | 129,133,984 bytes | streaming EOU smoke test |

All benchmark artifacts were generated outside the app source tree under:

`%TEMP%/mindcap-parakeet-cpp-spike/pro-bench-2026-06-02`

Additional coverage-first artifacts from 2026-06-03 were generated under:

`%TEMP%/mindcap-parakeet-cpp-spike/pro-bench-2026-06-03`

Scored outputs were written under ignored benchmark result folders:

`benchmarks/asr/results/parakeet_cpp_pro/...`

## Build Findings

The CPU MinGW build can export the C API. The first MSVC CUDA shared build did not, but a clean auto-export proof now shows Windows CUDA native FFI is technically viable.

Findings:

1. CUDA required MSVC Build Tools. NVIDIA's compiler rejected the portable GCC toolchain as an unsupported Windows host compiler.
2. The successful CUDA benchmark used a static MSVC CLI build.
3. The earlier MSVC CUDA shared-library build at `%TEMP%/mindcap-parakeet-cpp-spike/parakeet.cpp/build-mindcap-cuda-msvc-sm89-release/parakeet.dll` produced a tiny `13,824` byte DLL with no export table and no usable `parakeet.lib`.
4. `src/backend.hpp` needed `<cstdint>`.
5. `src/fft.cpp` and `src/mel_gpu.cpp` used `M_PI`, which failed under the MSVC CUDA build.
6. The default CUDA architecture list was too broad for fast iteration; `-DCMAKE_CUDA_ARCHITECTURES=89-real` was needed for RTX 4070.
7. `scripts/apply_ggml_patches.sh` had Windows/MSYS path handling issues.
8. A first auto-export proof in a long build directory configured, but failed during CUDA compilation with `nvcc fatal : Could not open output file ... .cu.obj.d`; root cause was object/dependency path length, not the C API.
9. The successful auto-export proof used a short build directory, `%TEMP%/pk-ae89`, and produced:
   - `%TEMP%/pk-ae89/parakeet.dll` (`640,512` bytes)
   - `%TEMP%/pk-ae89/parakeet.lib` (`1,466,720` bytes)
   - `%TEMP%/pk-ae89/bin/ggml-base.dll`, `ggml-cpu.dll`, `ggml-cuda.dll`, and `ggml.dll`
10. `dumpbin /exports` on the proof DLL found every C API function:
   - `parakeet_capi_abi_version`
   - `parakeet_capi_load`
   - `parakeet_capi_free`
   - `parakeet_capi_transcribe_path`
   - `parakeet_capi_transcribe_pcm`
   - `parakeet_capi_transcribe_pcm_batch`
   - `parakeet_capi_transcribe_path_json`
   - `parakeet_capi_transcribe_pcm_batch_json`
   - `parakeet_capi_stream_begin`
   - `parakeet_capi_stream_feed`
   - `parakeet_capi_stream_finalize`
   - `parakeet_capi_stream_free`
   - `parakeet_capi_free_string`
   - `parakeet_capi_last_error`
11. Auto-export is proof-quality, not production-quality: the proof DLL exports `1,791` functions/names, including many C++ internals. That is too broad for a stable product ABI.

Successful configure command:

```powershell
cmake -S "%TEMP%/mindcap-parakeet-cpp-spike/parakeet.cpp" `
  -B "%TEMP%/pk-ae89" `
  -G Ninja `
  -DCMAKE_BUILD_TYPE=Release `
  -DPARAKEET_SHARED=ON `
  -DPARAKEET_BUILD_CLI=OFF `
  -DPARAKEET_BUILD_TESTS=OFF `
  -DPARAKEET_GGML_CUDA=ON `
  -DCMAKE_CUDA_ARCHITECTURES=89-real `
  -DBUILD_SHARED_LIBS=ON `
  -DGGML_CUDA_GRAPHS=OFF `
  -DCMAKE_WINDOWS_EXPORT_ALL_SYMBOLS=ON
```

Successful build command:

```powershell
cmake --build "%TEMP%/pk-ae89" --target parakeet -j 10
```

Native loading probe:

```powershell
cl /nologo /W4 `
  /Fe:"%TEMP%/parakeet_capi_abi_probe.exe" `
  "benchmarks/asr/runtime_research/parakeet_capi_abi_probe.c"

"%TEMP%/parakeet_capi_abi_probe.exe" `
  "%TEMP%/pk-ae89/parakeet.dll" `
  "%TEMP%/pk-ae89/bin" `
  "%TEMP%/mindcap-parakeet-cpp-spike/models/tdt-0.6b-v2-q8_0.gguf"
```

Probe output:

```text
parakeet_capi_abi_version=2
parakeet_capi_load=ok
ggml_cuda_init: found 1 CUDA devices (Total VRAM: 12281 MiB):
  Device 0: NVIDIA GeForce RTX 4070, compute capability 8.9, VMM: yes, VRAM: 12281 MiB
[parakeet] pk::Backend using GPU device: CUDA0
```

Production integration read:

- Windows CUDA native FFI is technically viable for MindCap.
- The production path should be an explicit exported C ABI plus Rust wrapper plus bundled DLL/dependency management, not CLI shell-out.
- The upstreamable fix should add a `PARAKEET_API` macro in `include/parakeet_capi.h`, using `__declspec(dllexport)` on Windows when building `parakeet`, `__declspec(dllimport)` for consumers if needed, and `__attribute__((visibility("default")))` on non-Windows.
- CMake should define `PARAKEET_BUILDING_LIBRARY` on the `parakeet` target when `PARAKEET_SHARED=ON`, and should document short Windows build paths for CUDA because `nvcc` dependency files can exceed path limits.
- MindCap bundling must include `parakeet.dll` plus the GGML runtime DLLs from the build `bin` directory, and must deliberately handle CUDA runtime/cuBLAS and MSVC runtime dependencies.

Upstream contribution candidates: explicit C API export/import-library support on Windows, `<cstdint>`, `M_PI` portability, Windows patch script handling, CUDA architecture documentation, and short-path CUDA build guidance.

## Slice Quantization Sweep

Fixture: `ami_es2002a_slice_050_300`, 250 seconds, human reference. Each quantization was run twice. Raw JSON hashes matched between repeats for every quantization, so this pass was deterministic at the CLI output level.

| Candidate | RTF range | WER | Content WER | CER | Peak VRAM delta |
|---|---:|---:|---:|---:|---:|
| Parakeet.cpp Q4 CUDA | `0.0127-0.0143` | `0.3850` | `0.2323` | `0.2317` | ~3.3 GB |
| Parakeet.cpp Q6 CUDA | `0.0122-0.0126` | `0.3624` | `0.2035` | `0.2099` | ~3.4 GB |
| Parakeet.cpp Q8 CUDA | `0.0127-0.0132` | `0.3571` | `0.1969` | `0.2072` | ~3.6 GB |
| Parakeet.cpp F16 CUDA | `0.0144-0.0146` | `0.3589` | `0.1991` | `0.2072` | ~4.1 GB |
| Existing sherpa Parakeet v2 int8 | `0.048` | `0.3589` | `0.2367` | `0.2111` | not measured |

Read:

- Q8 is the best slice quality result.
- Q6 is close enough to remain the likely product default because it is smaller and uses less VRAM.
- F16 does not justify its size/VRAM on this slice.
- Q4 is fast but loses enough quality that it should not be the Pro default.

## Whole-File Failure

Whole-file decoding is not viable on this Windows/CUDA build for long recordings.

| Fixture | Duration | Result |
|---|---:|---|
| Full AMI ES2002a | 1272.64s | failed, tried to allocate `62353.06 MiB` CUDA buffer |
| Earnings22 4481952 | 3710s | failed, `bad allocation` |

Production implication: Parakeet.cpp must be driven through bounded segments. A direct "load full WAV and transcribe once" import path is not safe.

## Full AMI Segmentation Tests

Fixture: full `ami-meetings/ES2002a`, 1272.64 seconds, human reference.

### Same VAD Boundaries As Sherpa

This is the cleanest runtime comparison. The chunks came from MindCap's existing sherpa Parakeet v2 candidate boundaries.

| Candidate | Chunks | Proc RTF | Wall RTF | WER | Content WER | CER | Peak VRAM delta |
|---|---:|---:|---:|---:|---:|---:|---:|
| Parakeet.cpp Q6 VAD-bound | 191 | `0.0101` | `0.0113` | `0.3739` | `0.2322` | `0.2308` | ~1.2 GB |
| Parakeet.cpp Q8 VAD-bound | 191 | `0.0110` | `0.0122` | `0.3739` | `0.2322` | `0.2305` | ~1.3 GB |
| Parakeet.cpp F16 VAD-bound | 191 | `0.0096` | `0.0110` | `0.3767` | `0.2362` | `0.2331` | ~1.7 GB |
| Existing sherpa Parakeet v2 int8 | VAD | `0.038` | n/a | `0.381` | `0.241` | `0.233` | not measured |

Read:

- Q6/Q8 beat the current sherpa full AMI baseline on WER and content WER.
- Q6 and Q8 tied on content WER; Q6 is the better default candidate because it is smaller and lighter.
- F16 was not better.

### Blind Fixed Windows

| Candidate | Policy | Proc RTF | WER | Content WER | CER |
|---|---|---:|---:|---:|---:|
| Q8 | 20s chunks | `0.0049` | `0.4260` | `0.2942` | `0.2812` |
| F16 | 20s chunks | `0.0046` | `0.4238` | `0.2930` | `0.2793` |
| Q8 | 40s chunks | `0.0046` | `0.4462` | `0.3132` | `0.2985` |
| F16 | 40s chunks | `0.0045` | `0.4570` | `0.3258` | `0.3097` |

Read:

- Blind fixed windows are very fast but below the AMI quality bar.
- This matches prior NeMo runtime research: AMI quality is dominated by segmentation policy, not just model/runtime.
- MindCap should use a speech-aware segment packer, not naive fixed windows, for general meetings.

### VAD-Packed Windows

This policy grouped existing VAD speech spans into larger windows without cutting speech. It is closer to a realistic production final-pass policy than decoding every short VAD span independently.

| Candidate | Policy | Chunks | Proc RTF | WER | Content WER | CER |
|---|---|---:|---:|---:|---:|---:|
| Q6 | VAD-pack 40s | 32 | `0.0060` | `0.3739` | `0.2306` | `0.2289` |
| Q8 | VAD-pack 40s | 32 | `0.0055` | `0.3760` | `0.2326` | `0.2306` |
| Q6 | VAD-pack 60s | 22 | `0.0052` | `0.3757` | `0.2374` | `0.2277` |
| Q8 | VAD-pack 60s | 22 | `0.0049` | `0.3770` | `0.2383` | `0.2282` |
| Q6 | VAD-pack 90s | 15 | `0.0052` | `0.3844` | `0.2383` | `0.2381` |
| Q8 | VAD-pack 90s | 15 | `0.0054` | `0.3801` | `0.2395` | `0.2330` |

Read:

- 40s VAD-pack is the best AMI policy tested so far.
- Q6 beats Q8 on this policy and remains the likely default.
- Longer packed windows did not improve AMI; they started to drift.

### Coverage-First Silence Windows

2026-06-03 follow-up. This splitter preserved the entire raw audio timeline, used ffmpeg `silencedetect=noise=-35dB:d=0.25`, preferred silence cuts near the target window length, and made zero hard cuts on AMI.

| Candidate | Policy | Chunks | Proc RTF | WER | Content WER | CER |
|---|---|---:|---:|---:|---:|---:|
| Q6 | coverage 40s | 32 | `0.0050` | `0.4487` | `0.3189` | `0.3030` |
| Q8 | coverage 40s | 32 | `0.0050` | `0.4471` | `0.3160` | `0.3001` |
| Q6 | coverage 60s | 21 | `0.0050` | `0.4353` | `0.2990` | `0.2863` |
| Q8 | coverage 60s | 21 | `0.0051` | `0.4359` | `0.3039` | `0.2897` |

Read:

- Raw coverage preservation does not replace speech-aware packing for AMI-style meetings.
- The 60s coverage policy improved over 40s coverage, but still lagged far behind 40s VAD-pack (`0.2306` content WER).
- This points to an adaptive/hybrid segmenter, not a single universal silence splitter.

### Coverage Windows With Boundary Silence Trim

2026-06-03 follow-up. This policy kept the same nominal full-coverage windows, but if a chunk started or ended inside detected silence, extraction moved to the nearby speech edge with a 100ms guard. AMI trimmed `88.3s` from the 40s policy and `77.2s` from the 60s policy while preserving the full nominal timeline in the transcript artifact.

| Candidate | Policy | Chunks | Proc RTF | WER | Content WER | CER |
|---|---|---:|---:|---:|---:|---:|
| Q6 | coverage 40s + boundary trim | 32 | `0.0047` | `0.4213` | `0.2938` | `0.2720` |
| Q8 | coverage 40s + boundary trim | 32 | `0.0044` | `0.4186` | `0.2905` | `0.2687` |
| Q6 | coverage 60s + boundary trim | 21 | `0.0044` | `0.4210` | `0.2792` | `0.2724` |
| Q8 | coverage 60s + boundary trim | 21 | `0.0045` | `0.4254` | `0.2853` | `0.2769` |

Read:

- Boundary trim clearly improves raw coverage windows on AMI.
- It still does not approach VAD-pack 40s (`0.2306` content WER), so the meeting default should remain speech-span packing when VAD coverage is healthy.
- The best boundary-trim policy was Q6 coverage 60s, but even that is a fallback result, not a winner.

### Coverage Windows With 2s Overlap And Exact Dedup

2026-06-03 follow-up. Chunks used the same coverage-first cut points, but each interior boundary included 2s of overlapped audio. The transcript artifact then removed exact normalized suffix/prefix word repeats between neighboring chunks.

| Candidate | Policy | Chunks | Proc RTF | WER | Content WER | CER | Dedup removed |
|---|---|---:|---:|---:|---:|---:|---:|
| Q6 | coverage 40s + 2s overlap | 32 | `0.0050` | `0.4908` | `0.3683` | `0.3429` | 84 words |
| Q8 | coverage 40s + 2s overlap | 32 | `0.0050` | `0.4943` | `0.3744` | `0.3481` | 84 words |
| Q6 | coverage 60s + 2s overlap | 21 | `0.0052` | `0.4623` | `0.3343` | `0.3131` | 105 words |
| Q8 | coverage 60s + 2s overlap | 21 | `0.0051` | `0.4654` | `0.3404` | `0.3178` | 105 words |

Read:

- Overlap plus exact dedup made AMI worse than non-overlap coverage windows.
- This likely means AMI's meeting failure is not just boundary word loss; overlapping conversational audio destabilizes chunk-local decoding or creates harder dedup artifacts.
- Do not use overlapped coverage windows as the default meeting policy.

## Earnings22 Tests

Fixture: `earnings22/4481952-evolution-mining`, 3710 seconds, human reference plus context packet.

### 40 Second Fixed Chunks

| Candidate | Chunks | Proc RTF | Wall RTF | WER | Content WER | CER | Context mention recall |
|---|---:|---:|---:|---:|---:|---:|---:|
| Parakeet.cpp Q6 40s | 93 | `0.0071` | `0.0075` | `0.1741` | `0.1379` | `0.1133` | `0.9278` |
| Parakeet.cpp Q8 40s | 93 | `0.0075` | `0.0080` | `0.1729` | `0.1368` | `0.1128` | `0.9333` |
| Parakeet.cpp F16 40s | 93 | `0.0080` | `0.0085` | `0.1730` | `0.1368` | `0.1126` | `0.9389` |
| Prior NeMo Parakeet v2 40s | n/a | `0.010` | n/a | `0.174` | `0.138` | `0.114` | `0.933` |
| Existing sherpa Parakeet v2 VAD | VAD | `0.060` | n/a | `0.378` | `0.356` | `0.331` | `0.728` |
| Granite Speech 4.1 40s | 40s | `0.228` | n/a | `0.081` | `0.079` | `0.050` | `0.978` |

Read:

- Parakeet.cpp 40s chunks effectively reproduce the strong NeMo Parakeet result through a native GGUF runtime.
- It is much better than the current sherpa VAD artifact on this call because the VAD path dropped too much content.
- Granite remains the research quality leader for this fixture, but it is not product-integrated and is much slower.

### Fixed 40 Second Chunks With Boundary Silence Trim

2026-06-03 follow-up. This kept the fixed 40s window structure, but if a fixed boundary landed inside detected silence, extraction moved to the nearby speech edge with a 100ms guard. The policy trimmed only `18.3s` total from the 3710s recording, so it is a conservative variant of fixed 40s.

| Candidate | Chunks | Proc RTF | WER | Content WER | CER | Context mention recall |
|---|---:|---:|---:|---:|---:|---:|
| Parakeet.cpp Q6 fixed 40s + boundary trim | 93 | `0.0057` | `0.1696` | `0.1329` | `0.1089` | `0.9111` |
| Parakeet.cpp Q8 fixed 40s + boundary trim | 93 | `0.0058` | `0.1686` | `0.1319` | `0.1080` | `0.9222` |

Read:

- This is the best Earnings22 transcript-quality result from Parakeet.cpp so far.
- Q8 fixed 40s + boundary trim beats plain Q8 fixed 40s on WER, content WER, CER, and speed.
- Context mention recall is lower than plain fixed 40s Q8 (`0.9222` vs `0.9333`), so this needs a second business-call fixture before becoming final policy.

### Second Earnings22 Human-Reference Check

2026-06-03 follow-up. Fixture: `earnings22/4481601-urbanimmersive`, 2515.8 seconds, Canadian/North American English, human reference from `distil-whisper/earnings22`. This fixture was added to the local manifest to test whether the first Earnings22 boundary-trim win generalized across business-call accents and call structure. Boundary trim removed `9.8s` from `2515.8s`.

| Candidate | Policy | Chunks | Wall RTF | Proc RTF | Peak VRAM | WER | Content WER | CER |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Q6 | fixed 40s | 63 | `0.0071` | `0.0065` | `2525 MiB` | `0.2246` | `0.1721` | `0.1512` |
| Q8 | fixed 40s | 63 | `0.0073` | `0.0068` | `2714 MiB` | `0.2234` | `0.1715` | `0.1510` |
| Q6 | fixed 40s + boundary trim | 63 | `0.0072` | `0.0067` | `2519 MiB` | `0.2252` | `0.1734` | `0.1515` |
| Q8 | fixed 40s + boundary trim | 63 | `0.0072` | `0.0066` | `2635 MiB` | `0.2247` | `0.1731` | `0.1518` |

Read:

- Q8 plain fixed 40s won the second human-reference business fixture.
- Boundary trim slightly worsened WER, content WER, and CER on this call, despite improving the first Earnings22 call.
- Q8 again slightly beat Q6 on business/import quality, supporting Q8 as the quality tier.
- The business/import policy should be fixed 40s first, with boundary trim activated only by a tested gate. Trim amount alone is not sufficient: `9.8s` was trimmed here and quality still regressed.

### Prof G Markets Silver-Reference Stress Check

2026-06-03 follow-up. Fixture: `prof-g-markets/data-center-debate`, 2561 seconds. Reference: MindCap local Cohere Transcribe (`reference_cohere.json`), not a human transcript. This should be read as a segmentation/runtime consistency check, not human-quality proof. Boundary trim only removed `4.6s` total because this episode had few silence detections at the tested threshold.

| Candidate | Policy | Chunks | Proc RTF | WER vs Cohere | Content WER vs Cohere | CER vs Cohere |
|---|---|---:|---:|---:|---:|---:|
| Q6 | fixed 40s | 65 | `0.0063` | `0.0387` | `0.0382` | `0.0226` |
| Q8 | fixed 40s | 65 | `0.0063` | `0.0384` | `0.0378` | `0.0223` |
| Q6 | fixed 40s + boundary trim | 65 | `0.0062` | `0.0390` | `0.0384` | `0.0228` |
| Q8 | fixed 40s + boundary trim | 65 | `0.0063` | `0.0387` | `0.0380` | `0.0224` |

Read:

- Parakeet.cpp fixed 40s tracks the current Cohere silver reference very closely on this long-form podcast fixture.
- Boundary trim was effectively neutral/slightly worse because there was little silence to trim.
- Implementation implication: apply boundary trim only when the silence detector finds meaningful boundary silence; otherwise plain fixed 40s is the cleaner import policy.

### 78-Minute Prof G Silver-Reference Stability Check

2026-06-03 follow-up. Fixture: `prof-g-markets/iran-markets`, 4727 seconds. Reference: MindCap local Cohere Transcribe (`reference_cohere.json`), not a human transcript. This should be read as long-form import stability and consistency evidence, not human-quality proof. Boundary trim removed `12.6s` from the recording.

| Candidate | Policy | Chunks | Wall RTF | Proc RTF | Peak VRAM | WER vs Cohere | Content WER vs Cohere | CER vs Cohere |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Q6 | fixed 40s | 119 | `0.0066` | `0.0063` | `2301 MiB` | `0.0337` | `0.0334` | `0.0212` |
| Q8 | fixed 40s | 119 | `0.0065` | `0.0062` | `2423 MiB` | `0.0330` | `0.0327` | `0.0206` |
| Q6 | fixed 40s + boundary trim | 119 | `0.0065` | `0.0062` | `2301 MiB` | `0.0334` | `0.0330` | `0.0209` |
| Q8 | fixed 40s + boundary trim | 119 | `0.0066` | `0.0063` | `2423 MiB` | `0.0326` | `0.0322` | `0.0204` |

Read:

- All four runs completed on the 78.8-minute fixture with stable VRAM and no long-form failures.
- Q8 slightly beat Q6, consistent with the business-call/import quality-tier read.
- Boundary trim helped slightly here, but the trim amount was small; it should remain conditional rather than mandatory.
- This materially reduces risk around long-form chunked imports. Whole-file decode remains unsafe, but chunked decode is stable on a 60-90 minute stress fixture.

Repeat determinism check:

| Candidate | Policy | Compared against | Proc RTF | Content WER vs Cohere | Segment signature |
|---|---|---|---:|---:|---|
| Q8 repeat 1 | fixed 40s + boundary trim | first Q8 fixed 40s + boundary trim run | `0.00610` | `0.0322` | identical SHA-256 `a5a1463947d656856261487c3a3a17adc9dc86c787ab8b9fef76af974f4049e9` |

This closes the deterministic-output part of the long-form stability gate for the current best import policy. It does not replace the need for another human-reference business/import fixture.

### Same VAD Boundaries As Sherpa

| Candidate | Chunks | Proc RTF | WER | Content WER | CER | Context mention recall |
|---|---:|---:|---:|---:|---:|---:|
| Parakeet.cpp Q6 VAD-bound | 272 | `0.0080` | `0.3834` | `0.3606` | `0.3357` | `0.7111` |
| Parakeet.cpp Q8 VAD-bound | 272 | `0.0070` | `0.3832` | `0.3603` | `0.3359` | `0.7167` |
| Parakeet.cpp F16 VAD-bound | 272 | `0.0062` | `0.3833` | `0.3603` | `0.3359` | `0.7056` |

Read:

- This confirms the current Earnings22 failure is segmentation/content loss, not a sherpa-only model issue.
- For business calls, larger speech-aware chunks can recover much more content than short VAD fragments.

### VAD-Packed Windows

| Candidate | Policy | Chunks | Proc RTF | WER | Content WER | CER | Context mention recall |
|---|---|---:|---:|---:|---:|---:|---:|
| Q6 | VAD-pack 40s | 97 | `0.0058` | `0.3389` | `0.3124` | `0.2888` | `0.8222` |
| Q8 | VAD-pack 40s | 97 | `0.0057` | `0.3382` | `0.3114` | `0.2877` | `0.8222` |
| Q6 | VAD-pack 60s | 64 | `0.0060` | `0.3064` | `0.2794` | `0.2547` | `0.8222` |
| Q8 | VAD-pack 60s | 64 | `0.0062` | `0.3050` | `0.2777` | `0.2536` | `0.8333` |
| Q6 | VAD-pack 90s | 44 | `0.0077` | `0.2600` | `0.2276` | `0.2051` | `0.8722` |
| Q8 | VAD-pack 90s | 44 | `0.0082` | `0.2595` | `0.2273` | `0.2040` | `0.8722` |

Read:

- VAD-pack improves over raw VAD-bound decoding, but it does not approach fixed 40s chunk quality on Earnings22.
- The reason is coverage: packing existing committed VAD spans cannot recover speech that the VAD artifact already omitted.
- Production final/import transcription needs a coverage-preserving path over the raw audio, not just reuse of live committed segments.

### Coverage-First Silence Windows

2026-06-03 follow-up using the same splitter as AMI: full raw audio coverage, silence cuts near the target length, and zero hard cuts on Earnings22.

| Candidate | Policy | Chunks | Proc RTF | WER | Content WER | CER | Context mention recall |
|---|---|---:|---:|---:|---:|---:|---:|
| Q6 | coverage 40s | 93 | `0.0061` | `0.1934` | `0.1580` | `0.1365` | `0.9222` |
| Q8 | coverage 40s | 93 | `0.0061` | `0.1932` | `0.1577` | `0.1361` | `0.9222` |
| Q6 | coverage 60s | 62 | `0.0059` | `0.1933` | `0.1579` | `0.1371` | `0.9389` |
| Q8 | coverage 60s | 62 | `0.0058` | `0.1934` | `0.1581` | `0.1375` | `0.9444` |

Read:

- Coverage-first windows recover much of the VAD loss, improving over VAD-pack 90s (`0.227-0.228` content WER) and raw VAD-bound (`0.360` content WER).
- They still do not match fixed 40s chunks, and they are well behind fixed 40s + boundary trim (`0.1319-0.1329` content WER).
- Mention recall improves with 60s coverage windows, but the transcript quality remains essentially tied with coverage 40s.
- For earnings/business calls, fixed 40s is the best tested anchor policy. Boundary trim is a gated variant: it won the first Earnings22 call but lost the second.

### Coverage Windows With Boundary Silence Trim

2026-06-03 follow-up using the same boundary-trim policy as AMI. Earnings22 trimmed `46.3s` from the 40s policy and `39.6s` from the 60s policy while preserving the full nominal timeline in the transcript artifact.

| Candidate | Policy | Chunks | Proc RTF | WER | Content WER | CER | Context mention recall |
|---|---|---:|---:|---:|---:|---:|---:|
| Q6 | coverage 40s + boundary trim | 93 | `0.0058` | `0.1871` | `0.1521` | `0.1314` | `0.9389` |
| Q8 | coverage 40s + boundary trim | 93 | `0.0060` | `0.1875` | `0.1525` | `0.1316` | `0.9389` |
| Q6 | coverage 60s + boundary trim | 62 | `0.0058` | `0.1906` | `0.1552` | `0.1333` | `0.9333` |
| Q8 | coverage 60s + boundary trim | 62 | `0.0059` | `0.1912` | `0.1557` | `0.1334` | `0.9389` |

Read:

- Boundary trim improves plain coverage windows on Earnings22.
- It still trails fixed 40s + boundary trim (`0.1319-0.1329` content WER), so coverage-window boundary trim remains a fallback rather than the business-call/import winner.
- Unlike overlap, boundary trim improves transcript quality without increasing duplicated text, making it a safer fallback candidate.

### Coverage Windows With 2s Overlap And Exact Dedup

2026-06-03 follow-up using the same overlap/dedup transformer as AMI.

| Candidate | Policy | Chunks | Proc RTF | WER | Content WER | CER | Context mention recall | Dedup removed |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Q6 | coverage 40s + 2s overlap | 93 | `0.0064` | `0.1778` | `0.1423` | `0.1145` | `0.9500` | 634 words |
| Q8 | coverage 40s + 2s overlap | 93 | `0.0063` | `0.1780` | `0.1425` | `0.1146` | `0.9611` | 624 words |
| Q6 | coverage 60s + 2s overlap | 62 | `0.0063` | `0.1827` | `0.1470` | `0.1217` | `0.9333` | 363 words |
| Q8 | coverage 60s + 2s overlap | 62 | `0.0062` | `0.1822` | `0.1465` | `0.1212` | `0.9333` | 355 words |

Read:

- Overlap plus exact dedup materially improved Earnings22 over plain coverage windows (`0.158` to `0.142-0.147` content WER).
- The best overlap result still trails the fixed 40s + boundary trim result (`0.1319` content WER).
- Context mention recall improved to `0.9500-0.9611` on 40s overlap, beating the fixed 40s Q8 recall (`0.9333`).
- For coverage-window business-call/import fallback paths, small overlap is worth keeping in the next candidate policy.

### Fixed 40s Windows With 2s Overlap And Exact Dedup

2026-06-03 follow-up. This tested whether overlap improves the plain fixed 40s Earnings22 policy, not just the coverage-window fallback.

| Candidate | Policy | Chunks | Proc RTF | WER | Content WER | CER | Context mention recall | Dedup removed |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Q6 | fixed 40s + 2s overlap | 93 | `0.0064` | `0.1980` | `0.1635` | `0.1380` | `0.9444` | 575 words |
| Q8 | fixed 40s + 2s overlap | 93 | `0.0064` | `0.1987` | `0.1642` | `0.1389` | `0.9500` | 557 words |

Read:

- Fixed 40s without overlap still beats fixed 40s with overlap, but fixed 40s + boundary trim is now better than both.
- Adding 2s overlap to fixed 40s improved mention recall slightly, but hurt transcript quality substantially.
- Do not add overlap to the fixed 40s business-call/import path by default.

## Realtime EOU Streaming

The realtime EOU model remains blocked:

- CPU and CUDA both stopped after the first utterance on the AMI 250s slice.
- CUDA `--stream` completed in about 36.5s but still emitted only the first EOU/final result.
- This is not ready for MindCap's visible live/speculative lane.

## GPU Coexistence / VRAM Pressure

2026-06-03 follow-up. Target: Earnings22 Q8 fixed 40s + boundary trim, the current best business-call/import policy. Hardware: RTX 4070 12 GB.

The first attempt at true MindCap LLM contention with native `llm_bench` did not produce valid contention data because the local `llama-cpp-sys` build failed at the CMake/MSBuild install target. A later reproduction on the same branch succeeded: `cargo build --bin llm_bench -vv` completed with the default CUDA feature enabled, and `llm_bench.exe` loaded Gemma on CUDA0. Treat the earlier failure as a stale local build-state issue unless it recurs.

As a fallback, a small CUDA helper (`benchmarks/asr/runtime_research/cuda_vram_hold.cu`) allocated resident VRAM while Parakeet.cpp ran. This tests memory headroom only; it does not simulate LLM compute contention.

| Run | Resident pressure | Observed pre-ASR VRAM | Peak VRAM | Wall RTF | Proc RTF | Content WER | Result |
|---|---:|---:|---:|---:|---:|---:|---|
| Baseline rerun | none | n/a | `2423 MiB` | `0.00604` | `0.00571` | `0.1319` | pass |
| VRAM hold | `6144 MiB` | `7389 MiB` | `8704 MiB` | `0.00638` | `0.00598` | `0.1319` | pass |
| VRAM hold | `8192 MiB` | `9437 MiB` | `10752 MiB` | `0.00615` | `0.00575` | `0.1319` | pass |

Read:

- Parakeet.cpp Q8 has enough VRAM headroom to run the best business-call policy while 6-8 GB of GPU memory is already resident on a 12 GB RTX 4070.
- Transcript output was deterministic across baseline and both pressure runs.
- Runtime impact from memory pressure alone was small.
- Memory pressure alone does not model LLM compute contention; the true Gemma run below is the stronger result.

### True Gemma + Parakeet.cpp Contention

2026-06-03 follow-up. Target: `earnings22/4481601-urbanimmersive`, Q8 fixed 40s, the current best policy on the second human-reference business fixture. Concurrent workload: native MindCap `llm_bench` using `Models/gemma-4-E4B-it-Q4_K_M.gguf`, CUDA offload `--n-gpu-layers 999`, case `long-noisy-transcript-summary`. The LLM case score itself is not used as an ASR-quality signal; it provides a realistic local summarization GPU load.

| Run | ASR wall | ASR proc RTF | ASR content WER | ASR transcript hash | Gemma generation | Peak VRAM | Result |
|---|---:|---:|---:|---|---:|---:|---|
| Baseline ASR only | `18.4s` | `0.00675` | `0.1715` | `1f550841...badf5da` | n/a | `2714 MiB` | pass |
| Gemma baseline only | n/a | n/a | n/a | n/a | `47.4 tok/s` | `5126 MiB` | pass |
| ASR + Gemma concurrent | `21.2s` | `0.00780` | `0.1715` | `1f550841...badf5da` | `39.3 tok/s` | `6566 MiB` | pass |

Read:

- True concurrent Gemma generation did not change the ASR transcript or score.
- ASR compute time slowed by about `15%`, but remained `~128x` faster than real time on a 2515.8s call.
- Gemma generation slowed by about `17%`, from `47.4` to `39.3 tok/s`.
- Peak sampled VRAM stayed well below the 12 GB card limit. The sampler is coarse because `nvidia-smi` polling is slow on this machine, but it did capture both processes coexisting without OOM.
- This clears the first real Pro GPU coexistence gate. It should still be repeated with longer LLM generation and a long-form import before production promotion.

## Production Segmenter Candidate

The benchmark evidence points to Parakeet.cpp as a fast segment decoder, not as a universal transcript policy. Production quality is controlled more by chunk selection than by Q6 vs Q8.

Proposed adaptive selector:

| Audio condition | Segment policy | Model tier | Why |
|---|---|---|---|
| Meeting audio with healthy VAD coverage | VAD speech-span packer, target `40s`, no hard cuts through speech | Q6 default, Q8 quality | Best full AMI result: Q6 content WER `0.2306`, better than current sherpa Parakeet v2 `0.241`. |
| Business-call/import audio or weak live-VAD coverage | Fixed `40s` windows; apply boundary trim only when the trim gate predicts a quality win | Q8 quality tier first | Best first-call Earnings22 result used trim (`0.1319` content WER); second-call Earnings22 was better without trim (`0.1715`). |
| Coverage rescue path | Coverage-preserving silence windows plus boundary trim | Q6/Q8, benchmarked by mode | Safer than using dropped live VAD spans; improves both AMI and Earnings coverage-window baselines. |
| Overlap rescue experiment | `0.5-1.0s` overlap with smarter dedup, only when boundary-loss is detected | Q8 if enabled | `2s` overlap helped Earnings coverage fallback but hurt AMI and fixed 40s, so it cannot be a default. |
| Whole-file import | Do not use | n/a | Full AMI attempted about `62 GB` CUDA graph allocation; Earnings22 failed with `bad allocation`. |
| Live speculative lane | Keep sherpa/streaming research lane | n/a | Parakeet.cpp EOU streaming is still broken and should not drive visible temporary text. |

Coverage-health detector to build before app integration:

1. Run a cheap silence/energy pass and a VAD pass over the raw recording.
2. Measure how much non-silent audio is covered by VAD spans. Prefer VAD-pack only when coverage of non-silent regions is high, with no long unmatched voiced islands.
3. Flag over-fragmentation when many spans are shorter than the minimum useful decode context or when span count per hour is high.
4. For long single-track calls/imports, prefer fixed `40s` unless the trim gate predicts that boundary silence is damaging the transcript.
5. Activate boundary trim only when detected boundary silence is meaningful and the call shape matches the first Earnings22 win. Trim amount alone is not enough: `4481952` trimmed `18.3s` and improved quality, while `4481601` trimmed `9.8s` and regressed quality.

Promotion gates for the next engineering phase:

| Gate | Pass condition |
|---|---|
| AMI meeting quality | Adaptive selector chooses VAD-pack and stays within `0.005` absolute content WER of Q6 VAD-pack 40s (`0.2306`). |
| Business/import quality | Adaptive selector chooses the per-call fixed40 variant within `0.005` absolute content WER of the best tested Q8 policy: trim on `4481952` (`0.1319`) and no trim on `4481601` (`0.1715`). |
| Entity/context safety | Business-call mention recall must not fall more than `0.02` absolute below plain fixed 40s Q8 (`0.9333`) unless WER/CER improve materially and a repair lane recovers missed terms. |
| Long-form stability | Current best import policy has passed one repeat on a 78.8-minute silver fixture with identical transcript hash and wall/proc RTF below `0.010`; repeat the same gate on a second long-form source before production promotion. |
| GPU coexistence | First true Gemma + Parakeet.cpp run passed with identical ASR transcript and `~15%` ASR slowdown; repeat with longer generation and long-form import before production promotion. |
| Integration | First Windows CUDA native-FFI proof passed. Production promotion still needs explicit C ABI exports, a Rust wrapper, and deterministic DLL/dependency bundling. CLI shell-out is acceptable for spike tooling, not for production. |

## Product Decision

Pursue Parakeet.cpp for MindCap Pro, but with a narrow role first:

1. **Promote to next engineering phase:** Parakeet.cpp CUDA as a Pro segment decoder for committed/final transcription.
2. **Default candidate:** Q6, because it ties Q8 on full AMI VAD-bound content WER, is close on slice quality, and is smaller/lighter.
3. **Quality tier candidate:** Q8, because it wins the slice and slightly wins Earnings22 40s.
4. **Do not default to F16:** It does not produce a meaningful quality win in this pass.
5. **Reject Q4 for Pro default:** It is fast but visibly weaker.
6. **Do not use whole-file decoding:** long recordings OOM.
7. **Do not use blind fixed windows for all meetings:** they are excellent on Earnings22 but poor on full AMI.
8. **Use 40s VAD-pack as the current best meeting policy:** it wins full AMI, but only when VAD coverage is good.
9. **Use fixed 40s as the current business-call/import anchor:** boundary trim is a gated variant, not the default. It wins `4481952` but loses `4481601`.
10. **Use boundary trim as the safer coverage fallback:** it improves coverage windows on both human-reference fixtures and does not create duplicate-text artifacts, but coverage-window boundary trim still does not win.
11. **Use overlap only as a fallback experiment:** 2s overlap plus exact dedup helped coverage-window Earnings22 but hurt AMI and hurt fixed 40s Earnings22. It is not a default policy.
12. **Do not ship a single segmentation policy:** coverage-first silence windows were fast but did not win either fixture. Production needs adaptive policy selection and boundary handling by audio type.
13. **Use coverage-preserving rescue paths:** current committed VAD spans can miss too much speech on long business calls, so final/import transcription must not depend only on live committed segments.
14. **GPU coexistence looks acceptable on 12 GB Pro hardware:** Q8 survived 8 GB resident pressure and a true Gemma generation overlap with identical ASR transcript output, but longer contention runs are still needed.
15. **Long-form chunked import stability looks good:** Q6/Q8 completed a 78.8-minute silver-reference fixture with stable VRAM and ~`0.006` RTF.
16. **Do not switch live streaming yet:** EOU streaming is still broken.
17. **Native Windows CUDA FFI is technically viable:** a shared CUDA DLL exported the C API, loaded through a Win32 probe, and loaded the Q8 GGUF on CUDA0. Production should harden this with explicit C ABI exports and dependency bundling.

## Next Benchmarks

The next benchmark should test adaptive segmentation and integration behavior, not more raw quantizations:

1. Add a coverage-health detector that can choose VAD-pack for meetings when VAD coverage is high, fixed 40s for business-call/import audio, gated boundary trim when evidence predicts a win, and boundary-trim coverage windows for rescue fallback.
2. Try a smaller overlap (`0.5-1.0s`) only as a fallback-policy experiment, because 2s overlap hurt the current best fixed 40s path.
3. Design the fixed40 boundary-trim gate against both human-reference Earnings22 calls, then validate on a third call.
4. Repeat true Gemma generation + Parakeet.cpp contention with a longer LLM workload and a 60-90 minute import.
5. Replace the auto-export FFI proof with an explicit upstreamable C ABI export macro, then build the MindCap Rust wrapper and DLL bundling path.

Bottom line: Parakeet.cpp should move from spike to serious Pro backend work. The production answer is not "replace sherpa everywhere." It is "use Parakeet.cpp CUDA as the high-throughput Pro segment decoder, keep sherpa live infrastructure until FFI and streaming are mature, and invest in adaptive segmentation because it dominates transcript quality." Windows CUDA native FFI is now proven enough to pursue the Rust wrapper path instead of CLI shell-out.
