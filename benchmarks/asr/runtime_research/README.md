# ASR Runtime Research

This directory is for benchmark-only runtime comparisons. Nothing here is a MindCap product dependency.

Purpose:

- Compare sherpa ONNX output against reference/runtime-specific ASR stacks.
- Detect whether a candidate model is weak, or whether our export/runtime/chunking is weak.
- Keep Python/NeMo/Torch isolated under `.codex-run/` and out of the Tauri app.

Current research environment:

```powershell
python -m venv .codex-run\asr-nemo-venv
.\.codex-run\asr-nemo-venv\Scripts\python.exe -m pip install torch torchaudio --index-url https://download.pytorch.org/whl/cu128
.\.codex-run\asr-nemo-venv\Scripts\python.exe -m pip install "nemo_toolkit[asr]"
```

Parakeet Unified requires newer NeMo code than the current PyPI `2.7.3` package accepts on Windows. The first Unified pass used:

```powershell
.\.codex-run\asr-nemo-venv\Scripts\python.exe -m pip install --upgrade "nemo_toolkit[asr] @ git+https://github.com/NVIDIA/NeMo.git@main"
```

Use:

```powershell
.\.codex-run\asr-nemo-venv\Scripts\python.exe benchmarks\asr\runtime_research\nemo_transcribe.py `
  --input benchmarks\asr\fixtures\ami\ES2002a_slice_050_300\audio_16k_mono.wav `
  --out benchmarks\asr\fixtures\ami\ES2002a_slice_050_300\candidate_nemo_parakeet_v2.md `
  --model nvidia/parakeet-tdt-0.6b-v2 `
  --device cuda
```

Chunked run:

```powershell
.\.codex-run\asr-nemo-venv\Scripts\python.exe benchmarks\asr\runtime_research\nemo_transcribe.py `
  --input benchmarks\asr\fixtures\ami\ES2002a_slice_050_300\audio_16k_mono.wav `
  --out benchmarks\asr\fixtures\ami\ES2002a_slice_050_300\candidate_nemo_parakeet_v2_20s.md `
  --model nvidia/parakeet-tdt-0.6b-v2 `
  --device cuda `
  --chunk-seconds 20
```

Boundary-controlled run using segment boundaries from an existing MindCap candidate artifact:

```powershell
.\.codex-run\asr-nemo-venv\Scripts\python.exe benchmarks\asr\runtime_research\nemo_transcribe.py `
  --input benchmarks\asr\fixtures\ami\ES2002a\audio_16k_mono.wav `
  --out benchmarks\asr\fixtures\ami\ES2002a\candidate_nemo_parakeet_v2_vadbound.md `
  --model nvidia/parakeet-tdt-0.6b-v2 `
  --device cuda `
  --segments-from benchmarks\asr\fixtures\ami\ES2002a\candidate_parakeet_tdt_06b_v2_int8.json
```

Then score with the Rust harness:

```powershell
cd src-tauri
cargo run --release --bin asr_bench -- --reference ..\benchmarks\asr\fixtures\ami\ES2002a_slice_050_300\reference_ami.json --candidate ..\benchmarks\asr\fixtures\ami\ES2002a_slice_050_300\candidate_nemo_parakeet_v2.json --candidate-id nemo-parakeet-v2 --out ..\benchmarks\asr\results\ami_es2002a_slice_050_300\nemo-parakeet-v2
```

Current finding:

- NeMo Parakeet v2 with full 250 second context improves the AMI slice to content WER `0.199`, better than sherpa VAD-windowed Parakeet v2 at `0.237`.
- On the full AMI fixture, NeMo Parakeet v2 and sherpa Parakeet v2 are effectively tied when using the same VAD boundaries: `0.240` vs `0.241` content WER.
- Fixed 30 second windows on the full fixture score much worse at `0.309` content WER, which shows chunking policy can dominate runtime choice.
- NeMo Parakeet Unified EN 0.6B buffered streaming at 1.12s theoretical latency scored `0.226` content WER on the 250 second AMI slice, but `0.290` content WER on the full AMI fixture. It is not a Parakeet v2 replacement based on the first Windows NeMo pass.
- NVIDIA Canary-Qwen 2.5B ran through NeMo SpeechLM2 on 40 second chunks and scored `0.217` content WER / `0.424` RTF on the AMI slice. It is a serious quality-lane candidate, but not a native/live candidate.
- IBM Granite Speech 4.1 2B ran through Transformers on 40 second chunks and scored `0.206` content WER / `0.132` RTF on the AMI slice. On the full AMI ES2002a fixture, the same policy scored `0.274` content WER / `0.141` RTF, which does not beat sherpa Parakeet v2 at `0.241` content WER.
- IBM Granite 4.0 1B Speech scored `0.283` content WER / `0.120` RTF on the same slice, so the useful challenger is specifically Granite Speech 4.1 rather than the older Granite speech family in general.
- IBM Granite Speech 4.1 2B NAR remains untested locally because the model card requires `flash_attention_2` for inference. Treat it as a separate runtime feasibility task, not a failed ASR model.
- On Earnings22 `4481952`, sherpa Parakeet v2 VAD windows scored `0.356` content WER because the artifact only contained about 7.3k words against a 10.1k-word reference. NeMo Parakeet v2 fixed 40s chunks scored `0.138` content WER / `0.010` RTF, proving the first result was largely a segmentation failure.
- On the same Earnings22 call, Granite Speech 4.1 2B scored `0.079` content WER at 40s, `0.109` at 20s, and `0.121` at 10s. It is the current quality-lane leader for business calls, pending more dialects and packaging work.
- ASR context scoring is now available via `asr_bench --context <context_packet.json>`. On Earnings22 `4481952`, Granite 4.1 40s reached `0.978` context mention recall, NeMo Parakeet v2 40s reached `0.933`, and sherpa Parakeet v2 VAD windows reached `0.728`. This measures whether local meeting context terms survive transcription, separate from general WER.
- Granite Speech 4.1 direct context prompting did not beat the no-context run on Earnings22 `4481952`. Full context prompting scored `0.084` content WER / `0.273` RTF / `0.989` mention recall and hallucinated both unspoken probe terms. High-confidence-only prompting scored `0.091` content WER / `0.298` RTF / `0.989` mention recall and still over-mentioned several terms. The no-context Granite run remains best at `0.079` content WER / `0.228` RTF, so context should move next to selective hotwording or post-ASR repair rather than blanket prompts.
- A narrower 9-term targeted Granite prompt also failed on Earnings22 `4481952`: `0.149` content WER / `0.432` RTF. Against the targeted packet, no-context Granite already had `0.966` mention recall and recognized every target term at least once. Targeted prompting reached `1.000` mention recall but caused many insertions, so the practical answer is that direct prompt injection does not improve this ASR path yet.
