# Catch Me Up Benchmark Conclusion

Date: 2026-05-15

## Recommended live configuration

- Context policy: `opening-2k-recent-8k`
- Prompt shape: transcript first, then `Required coverage from transcript` immediately before generation
- LLM context window: `8192`
- Temperature: `0.3`
- Output shape: markdown with `## Catch-up` and `## Most recent topic`

This is now the live app configuration for `catch_me_up`.

## Evidence

Latest full run:

`benchmarks/catch-me-up/results/20260515-152918-gemma-4-e4b-it-q4km-required-after-cpu-full/summary.md`

| Policy | Runs | Passed | Avg score | Avg gen ms | Avg tok/s |
|---|---:|---:|---:|---:|---:|
| `recent-6k` | 3 | 2 | 0.98 | 22884 | 5.12 |
| `recent-10k` | 3 | 2 | 0.98 | 23569 | 4.95 |
| `opening-2k-recent-8k` | 3 | 3 | 1.00 | 24595 | 4.70 |

The recent-only policies still miss older meeting setup in the long-meeting fixture:

- `long-meeting-opening-matters / recent-6k`: missing `model benchmarking`
- `long-meeting-opening-matters / recent-10k`: missing `model benchmarking`

The required-coverage prompt placement fixed the prior `product-meeting-decision` miss where `pricing page` was visible in context but omitted from the generated brief.

## Current interpretation

For a user rejoining a live meeting, the highest-value context is not purely recent. The model needs a compact opening slice to preserve the meeting purpose, then the latest slice to explain what the user should listen for now. Required coverage should be placed after the transcript so the model sees the must-preserve facts immediately before generation.
