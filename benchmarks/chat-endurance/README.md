# Chat Endurance Benchmark

This suite measures short multi-turn reliability for **Ask your local memory**.

The target is not 50 or 100 turns. For small local models, the useful product question is whether the assistant can sustain 6, 10, and 16 turn workflows without losing corrections, inventing continuity, or over-trusting stale memory.

## Current Product Decision (2026-06-11)

The chat memory budget and system prompt are now **model-tier dependent**:

| Tier | Model | Prompt profile | Turn budget | Evidence |
|---|---|---|---|---|
| Default | Gemma 4 E4B IT Q4_K_M | `compact` | **5 completed turns** | 11/12 turns rolling-state (correction 5/6, implicit 6/6) — `results/20260611-000344-gemma-4-e4b-it-q4km-rolling-state` |
| Workstation | Gemma 4 12B IT Q4_K_M | `complete-answers` | **6 completed turns** | 12/12 turns rolling-state, zero forbidden-term failures — `results/20260611-000318-gemma-4-12b-it-q4km-rolling-state` |

The `complete-answers` profile (lead with the direct answer, correct mistaken assumptions, state only current values of corrected facts, keep identifiers) takes 12B to a full pass but **regresses E4B to 8/12** — the smaller model starts echoing superseded values under the richer instruction set. Do not unify the prompts without re-running both models.

Two harness fidelity fixes landed with this decision: rolling state and scoring now strip Gemma 4 thinking-channel tags (mirroring what the app stores and shows), which also lifted E4B's implicit-state script to 6/6. The live app (`commands.rs`) selects the budget and prompt additions by model filename.

Raising budgets beyond 6 turns requires new 10/16-turn scripts; the current scripts cannot support a higher claim.

## Modes

- `stateless`: only the current user turn and current context are available.
- `raw-history`: previous user turns are inserted directly.
- `rolling-state`: a compact conversation state is inserted.
- `rag-plus-state`: compact state plus retrieved local memory evidence.

The suite starts with two 6-turn scripts:

- `six-turn-correction-retention`: stale launch memory, user correction, ambiguous follow-up, missing owner refusal, topic separation, and final state recall.
- `six-turn-implicit-state-retention`: a corrected cohort size and checklist owner must survive later turns where no fresh context is provided.

## Current Scope

The shared Rust module currently validates fixture structure, renders prompts for each mode, and scores turn-level outputs. Generation wiring is intentionally separate so the same scripts can later run against Gemma and larger GGUF models under the shared benchmark metadata contract.

The live app now mirrors the benchmark's product-shaped mode by sending bounded conversation state to `chat_ask` before retrieved meeting, note, and Ledger context.
