# MindCap ASR Gauntlet

Date: 2026-05-08

The ASR gauntlet exists to prevent MindCap from choosing an ASR model by taste, recency, or model-card claims. Every model has to fight for a product role against the current champion.

## Product Roles

| Role | Current champion | What wins the role |
|---|---|---|
| Native live committed transcript | Parakeet TDT 0.6B V2 Int8 via sherpa ONNX | Better Catch Me Up-ready text at comparable latency, with native Windows packaging. |
| Instant visible partial text | None promoted | Low-latency text that is accurate enough not to damage trust. Bad speculative text stays hidden. |
| High-quality local correction/export lane | Local Cohere Transcribe Int8 / Parakeet v2 controls | Better readable transcript, punctuation, entities, numbers, and acceptable local runtime. |
| Research-only challenger | None | Beats a champion on quality but lacks a native/deployable runtime. |

## Experience Gauntlet V1

The gauntlet now includes an experience scorecard layer over existing live replay artifacts. It scores the product feel directly: transcript quality, first usable text, commit lag, short-fragment rate, speculative churn, runtime, and a Catch Me Up readiness proxy.

First generated scorecards:

- `benchmarks/asr/results/experience/ami_es2002a_slice_050_300/summary.md`
- `benchmarks/asr/results/experience/ami_es2002a_full/summary.md`

Current experience read:

| Fixture | Winner | Decision | Read |
|---|---|---|---|
| AMI ES2002a slice live | Parakeet v2 merged commits | Hold | Best committed candidate; merge policy cuts short fragments without changing WER. |
| AMI ES2002a full live | Parakeet v2 merged commits | Hold | Strongest transcript quality; merge policy helps fragment rate, but speech-start-adjusted timing is still needed. |
| AMI visible speculative lanes | None | Hide speculative | Nemotron and Zipformer are too inaccurate/churny to show as transcript text. |

Experience conclusion: the next product win is not a new prompt or a visible speculative lane. It is improving the Parakeet v2 committed experience: endpointing, segment merge policy, speech-start-adjusted latency, and Catch Me Up scoring from transcript prefixes.

Endpointing finding: VAD trailing silence is now a promoted benchmark variable. On the AMI slice, Parakeet v2 improved from `0.299` content WER at `0.35s` silence to `0.265` at `0.60s`, while preserving first usable text around `2.3s`. On full AMI, `0.50s` kept the best WER (`0.261`) while `0.60s` slightly improved the experience score but worsened WER (`0.266`). The final Earnings22 check settled the product setting: `0.60s` improved content WER from `0.356` to `0.301` and experience score from `50.1` to `62.4`. The live app should use `0.60s` trailing silence / `0.25s` minimum speech / `20s` max speech until a broader endpoint sweep beats it.

## Promotion Criteria

No model is promoted from research to MindCap product code unless it passes all relevant gates:

- Quality: beats the incumbent on content WER and does not regress strict WER, CER, punctuation/readability, entities, or numbers.
- Live usability: first usable committed text, p95 time-to-stable-token, correction churn, and Catch Me Up quality from partial transcripts.
- Runtime: RTF, model load time, RAM/VRAM, CPU/GPU behavior, and all-day laptop impact.
- Packaging: local-only, no cloud audio path by default, no Python sidecar, no external service requirement, license cleared.
- Differentiation: the model or orchestration must improve MindCap beyond a commodity Parakeet-only stack.

## Batch 1: Open ASR Leaderboard Challengers

Fixture: `ami-es2002a-slice-050-300`, 250 seconds, AMI manual word reference.

| Candidate | Runtime | Chunking | RTF | Strict WER | Content WER | CER | Initial decision |
|---|---|---:|---:|---:|---:|---:|---|
| IBM Granite Speech 4.1 2B | Transformers research | 40s | 0.132 | 0.338 | 0.206 | 0.213 | Promoted to full AMI check; not product-promoted yet. |
| NVIDIA Canary-Qwen 2.5B | NeMo SpeechLM2 research | 40s | 0.424 | 0.348 | 0.217 | 0.217 | Promote to full AMI/Earnings22 correction-lane testing if runtime budget allows. |
| NVIDIA Parakeet TDT 0.6B V2 Int8 | sherpa ONNX | VAD windows | 0.048 | 0.359 | 0.237 | 0.211 | Still native live champion. |
| IBM Granite 4.0 1B Speech | Transformers research | 40s | 0.120 | 0.399 | 0.283 | 0.277 | Do not promote; older Granite control lost to Parakeet v2. |

Batch 1 smoke finding: the leaderboard pass produced two real non-Parakeet challengers. Granite Speech 4.1 was the priority because it beat Parakeet v2 on the slice while staying much faster than Canary-Qwen. Neither challenger replaces Parakeet v2 as the live committed lane yet because both currently require research runtimes and long chunks.

## Batch 1 Promotion Check

Fixture: full `ami-meetings/ES2002a`, 1272.6 seconds, AMI manual word reference.

| Candidate | Runtime | Chunking | RTF | Strict WER | Content WER | CER | Decision |
|---|---|---:|---:|---:|---:|---:|---|
| Parakeet TDT 0.6B V2 Int8 | sherpa ONNX | VAD windows | 0.038 | 0.381 | 0.241 | 0.233 | Remains native full-meeting champion. |
| IBM Granite Speech 4.1 2B | Transformers research | 40s | 0.141 | 0.450 | 0.274 | 0.295 | Fails full-meeting promotion against Parakeet v2. Keep as research candidate for chunk/prompt/keyword-bias experiments. |

Promotion finding: Granite 4.1 is not yet a better MindCap ASR model than Parakeet v2. The 250s slice win did not survive the full meeting, and the full run showed more deletions and insertions, including weak handling around long quiet tails. It remains worth tuning because it has strong punctuation/readability and Apache-2.0 licensing, but Parakeet v2 stays the product champion.

## Batch 2: Earnings22 Business Call

Fixture: `earnings22/4481952-evolution-mining`, a 3709.6 second English/Oceanic Evolution Mining earnings call with a human transcript from `distil-whisper/earnings22`.

| Candidate | Runtime | Chunking | RTF | Strict WER | Content WER | CER | Decision |
|---|---|---:|---:|---:|---:|---:|---|
| IBM Granite Speech 4.1 2B | Transformers research | 40s fixed | 0.228 | 0.081 | 0.079 | 0.050 | New quality-lane champion for business calls. |
| IBM Granite Speech 4.1 2B | Transformers research | 20s fixed | 0.232 | 0.111 | 0.109 | 0.077 | Still beats controlled Parakeet; quality drops from 40s. |
| IBM Granite Speech 4.1 2B | Transformers research | 10s fixed | 0.246 | 0.126 | 0.121 | 0.091 | Minimum tested context that remains competitive. |
| Parakeet TDT 0.6B V2 | NeMo research | 40s fixed | 0.010 | 0.174 | 0.138 | 0.114 | Fast and much better than sherpa VAD, but behind Granite. |
| Parakeet TDT 0.6B V2 Int8 | sherpa ONNX | VAD windows | 0.060 | 0.378 | 0.356 | 0.331 | Product path dropped too much content on this call. |

Batch 2 finding: Granite 4.1 is a serious local ASR challenger for business-call accuracy. The controlled Parakeet 40s run proves the first Parakeet result was partly a segmentation/VAD failure, not only an acoustic-model failure, but Granite still wins decisively on the same fixed-window policy. Granite does not replace the live lane yet: 10s context is the lowest tested point and still implies delayed committed text, while the current runtime is a Python/Transformers research path.

## Context-Aware ASR Scoring

MindCap's product direction is full local context capture. The gauntlet now supports context packets: local vocabulary that could plausibly be known when recording starts, such as attendees, organizations, projects, screen terms, prior notes, and domain acronyms.

The scorer accepts `--context <context_packet.json>` and records:

- Spoken term recall: whether each spoken context term appeared at least once.
- Mention recall: how many repeated context mentions were preserved.
- Hallucinated unspoken terms: context terms that appeared in the candidate but not in the human reference.
- Over-mentioned context terms: candidate mention count above the reference count.

First context packet: `earnings22/4481952-evolution-mining/context_packet.json`.

| Candidate / policy | Content WER | Spoken term recall | Mention recall | Hallucinated unspoken terms | Read |
|---|---:|---:|---:|---:|---|
| IBM Granite Speech 4.1 2B, 40s fixed | 0.079 | 1.000 | 0.978 | 1 / 2 | Best context-term completeness. |
| NeMo Parakeet v2, 40s fixed | 0.138 | 1.000 | 0.933 | 1 / 2 | Strong entity retention despite weaker transcript. |
| Sherpa Parakeet v2, VAD windows | 0.356 | 1.000 | 0.728 | 1 / 2 | Saw every key term at least once, but dropped many repeated mentions with missing content. |

Context finding: context scoring changes what we can see. All candidates recognized at least one instance of every spoken context term, but mention-level recall tracks the actual completeness gap. This gives MindCap a measurable way to test whether context injection improves names, acronyms, project terms, and meeting-specific vocabulary without causing hallucinated hotwords.

## Context Prompt Injection Test

Fixture: `earnings22/4481952-evolution-mining`. Runtime: IBM Granite Speech 4.1 2B through the Transformers research path with 40 second fixed chunks.

| Candidate / policy | RTF | Content WER | Mention recall | Hallucinated unspoken terms | Read |
|---|---:|---:|---:|---:|---|
| No context prompt | 0.228 | 0.079 | 0.978 | 1 / 2 | Best overall transcript quality. |
| Prompt with full 16-term context packet | 0.273 | 0.084 | 0.989 | 2 / 2 | Slightly better mention recall, worse WER/runtime, hallucinated all unspoken probe terms. |
| Prompt with 14 high-confidence terms only | 0.298 | 0.091 | 0.989 | 1 / 2 | Removing speculative prompt terms reduced one hallucination but still worsened WER/runtime. |
| Prompt with 9 targeted rare terms only | 0.432 | 0.149 | 0.972 | 1 / 2 | Worst transcript quality; caused many insertions and over-mentioned terms. |

Prompting finding: raw vocabulary injection is not a default win. Granite already captured the spoken business terms well without help; adding a term list increased repeated mention recall from `0.978` to `0.989`, but the trade was worse global transcript quality, slower RTF, and more over-mentioned context terms. For MindCap, local context should be treated as a scored variable and a selective repair/hotwording mechanism, not a blanket prompt dumped into every ASR chunk.

Targeted-packet check: scoring only the 9 rare/high-value terms changes the read slightly but not the decision.

| Policy scored against targeted packet | RTF | Content WER | Targeted mention recall | Targeted overmentions | Read |
|---|---:|---:|---:|---:|---|
| No context prompt | 0.228 | 0.079 | 0.966 | 6 | Already captured every targeted term at least once; missed only one `Cowal` and one `Mungari` mention. |
| Full context prompt | 0.273 | 0.084 | 1.000 | 6 | Fixed the two missing targeted mentions, but worsened global transcript quality. |
| High-confidence context prompt | 0.298 | 0.091 | 1.000 | 7 | Same targeted recall gain, worse WER/runtime. |
| Targeted rare-term prompt | 0.432 | 0.149 | 1.000 | 9 | Recall win is not worth the insertion spike. |

Current answer to "does context injection improve ASR performance?": not as direct prompt injection on Granite 4.1 for this fixture. It improves one narrow metric, repeated mention recall, but fails the product promotion bar because WER, CER, runtime, and overmention behavior regress. The next context tests should move away from prompt stuffing and toward runtime-native keyword biasing, post-ASR repair constrained to low-confidence entity spans, and context-aware scoring of final user-visible transcript quality.

## Next Batch

- Run Canary-Qwen 2.5B on the Earnings22 fixture if runtime budget allows.
- Run one more Earnings22 call from a different dialect/accent family to check whether Granite's win generalizes.
- Add selective no-context vs context-prompted vs post-ASR context-repair runs for Granite 4.1 and any ASR runtime that accepts prompts or hotwords.
- Measure warm-cache load time and VRAM for Granite 4.1 and Canary-Qwen.
- Investigate Granite Speech 4.1 NAR runtime feasibility separately because it requires `flash_attention_2`.
- Revisit Qwen3-ASR official runtime rather than the broken sherpa conversion before rejecting the family.
