# MindCap ASR Experience Gauntlet

The experience gauntlet scores the user-visible ASR product, not only model accuracy.

It consumes existing benchmark artifacts:

- `scores.json` from `asr_bench`
- candidate transcript JSON
- optional `.live.json` replay metrics
- optional `.dual.json` speculative/committed replay metrics

The scorer writes:

- `scorecard.json`
- `summary.md`

## Metrics

| Area | What It Measures |
|---|---|
| Quality | Content WER, CER, insertion rate, deletion rate. |
| Latency | First committed text, average commit lag, max commit lag. |
| Trust | Accuracy, insertion rate, and speculative churn. |
| Runtime | Real-time factor. |
| Chunk ergonomics | Average words per commit, short-fragment rate, huge-block rate. |
| Catch Up proxy | Whether committed text is dense and accurate enough to summarize mid-meeting. |

## Decisions

| Decision | Meaning |
|---|---|
| `promote` | Good enough to become the product default for the scored role. |
| `hold` | Best current candidate or promising path, but below the promotion bar. |
| `hide-speculative` | May run internally, but should not be shown as visible transcript text. |
| `reject` | Below the product bar for the tested role. |
| `research-only` | Interesting result without a product-compatible runtime. |

## Current AMI Read

Generated scorecards:

- `benchmarks/asr/results/experience/ami_es2002a_slice_050_300/summary.md`
- `benchmarks/asr/results/experience/ami_es2002a_full/summary.md`

Current conclusion:

- Parakeet v2 with committed-fragment merging is the best committed live experience, but scores `hold`, not `promote`.
- SenseVoice is close on the AMI slice but weaker on transcript quality.
- Parakeet v3 remains behind v2 for English.
- Nemotron and Zipformer remain `hide-speculative`: their visible stream is too inaccurate and too churny.
- Low-quality speculative text should not be visible in the transcript UI.

The next ASR work should target the product experience around Parakeet v2:

- keep tuning committed segment merge policy,
- make first-usable timing speech-start-adjusted rather than file-start-adjusted,
- tune VAD endpointing and segment merge policy,
- add actual Catch Me Up prefix scoring rather than the current proxy metric.

## Parakeet V2 Merge Check

Committed-fragment merging holds short post-initial fragments and merges them into the next committed segment. It preserves the first visible commit so the UI does not sit blank while waiting for a longer block.

| Fixture | Policy | Content WER | First usable | Avg lag | Commits | Short-fragment rate | Experience |
|---|---|---:|---:|---:|---:|---:|---:|
| AMI slice | current | 0.272 | 2.33s | 0.78s | 39 | 0.462 | 70.6 |
| AMI slice | merged commits | 0.272 | 2.36s | 0.95s | 28 | 0.179 | 71.2 |
| AMI full | current | 0.261 | 10.83s | 0.88s | 149 | 0.383 | 64.4 |
| AMI full | merged commits | 0.261 | 10.95s | 1.12s | 106 | 0.104 | 64.6 |

Read: merging is a small but real product improvement. It does not change WER, reduces visible fragment churn substantially, and keeps first usable text effectively unchanged on the slice. It is not enough to promote the live lane by itself; endpointing and speech-start-adjusted latency are still the next bottlenecks.

## VAD Endpoint Check

The replay harness now accepts VAD tuning flags:

- `--vad-min-silence-seconds`
- `--vad-min-speech-seconds`
- `--vad-max-speech-seconds`

This lets the benchmark test endpointing as a core live-experience variable.

AMI slice, Parakeet v2 with committed-fragment merging:

| Policy | Content WER | First usable | Avg lag | Commits | Short-fragment rate | Experience |
|---|---:|---:|---:|---:|---:|---:|
| VAD 0.35s silence / 20s max speech | 0.299 | 2.06s | 0.69s | 34 | 0.176 | 70.2 |
| VAD 0.45s silence / 20s max speech | 0.281 | 2.38s | 0.83s | 30 | 0.167 | 70.7 |
| VAD 0.50s silence / 30s max speech | 0.272 | 2.36s | 0.95s | 28 | 0.179 | 71.2 |
| VAD 0.60s silence / 20s max speech | 0.265 | 2.34s | 1.05s | 23 | 0.174 | 71.7 |

Full AMI, Parakeet v2 with committed-fragment merging:

| Policy | Content WER | First usable | Avg lag | Commits | Short-fragment rate | Experience |
|---|---:|---:|---:|---:|---:|---:|
| VAD 0.50s silence / 30s max speech | 0.261 | 10.95s | 1.12s | 106 | 0.104 | 64.6 |
| VAD 0.60s silence / 20s max speech | 0.266 | 10.92s | 1.12s | 100 | 0.110 | 65.5 |

Earnings22 final check, Parakeet v2 with committed-fragment merging:

| Policy | Content WER | RTF | Commits | Avg words / commit | Short-fragment rate | Experience |
|---|---:|---:|---:|---:|---:|---:|
| Old VAD artifact | 0.356 | 0.060 | n/a | 26.8 | 0.040 | 50.1 |
| VAD 0.60s silence / 20s max speech | 0.301 | 0.068 | 212 | 36.6 | 0.005 | 62.4 |

Read: the current app-style `0.35s` endpoint is too aggressive for Parakeet v2. It improves average lag on short clean slices, but the transcript quality cost is visible, and the Earnings22 final check shows a large content recovery win from `0.60s`. MindCap's live app should use Parakeet v2 with committed-fragment merging, hidden speculative text, CUDA provider, and `0.60s` trailing silence / `0.25s` minimum speech / `20s` max speech as the current usable product config.

## Example

```powershell
cd src-tauri
cargo run --release --bin asr_experience -- `
  --fixture-id ami-es2002a-slice-050-300-live `
  --out ..\benchmarks\asr\results\experience\ami_es2002a_slice_050_300 `
  --candidate "Parakeet v2 committed|..\benchmarks\asr\results\ami_es2002a_slice_050_300_live\parakeet-tdt-06b-v2-int8\scores.json|..\benchmarks\asr\fixtures\ami\ES2002a_slice_050_300\live_parakeet_tdt_06b_v2_int8.json|..\benchmarks\asr\fixtures\ami\ES2002a_slice_050_300\live_parakeet_tdt_06b_v2_int8.live.json"
```
