# LLM Chat Memory Budget

## Baseline

Gemma 4 E4B IT Q4_K_M is the current baseline for Ask your local memory. MindCap Pro should benchmark and tune for GPU execution first; CPU-only LLM runs are not representative of the expected user floor.

## What We Learned

The weakness is currently the memory/context layer more than the raw model. Stateless chat loses continuity quickly. Raw history helps, but it is not a product-ready strategy because it mixes stale facts, corrections, and the current question without a clear contract.

The strongest current shape is bounded short-term conversation state plus retrieved local evidence. Recent endurance runs show:

- `stateless`: about 4 reliable turns across the current scripts.
- `raw-history`: about 4.5 reliable turns, with implicit state still failing by turn 6.
- `rolling-state`: about 5.5 reliable turns.
- `rag-plus-state`: about 5.5 reliable turns, including a 6/6 pass on correction retention and a turn-6 miss on implicit state.

## Live App Decision

The live app should offer a conservative **5 completed turn** memory budget for Gemma.

A completed turn is one user message plus the assistant answer. Streaming partials and the current in-flight user question are not counted as prior conversation state. The Rust command receives the prior completed turns, keeps the latest 5, and places them before retrieved meeting, note, and Ledger context in the prompt.

The model is instructed to treat this as short-term memory only. If the answer is not supported by retrieved local memory or the recent conversation state, it should say so rather than invent continuity.

## Next Benchmark Goals

Keep Gemma as the baseline until this data is rigorous. The next useful benchmarks should focus on repeatability and the memory layer:

- Repeat the 5-turn budget across more scripts, not just one happy path.
- Add scripts for stale memory correction, owner/date carryover, entity disambiguation, topic switching, and missing-context refusal.
- Test whether a structured state summary beats raw turn pairs at the same prompt budget.
- Only move the user-facing budget above 5 after Gemma passes turn 6 consistently across the suite.

Larger parameter models should use the same scripts and metadata contract later, so comparisons measure real product capability instead of model-specific prompt quirks.
