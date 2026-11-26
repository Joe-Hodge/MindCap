# Meeting Context Note Quality Benchmark

Goal: prove that session-linked screen context improves AI notes when visible artifacts contain details the transcript only references indirectly.

## Fixture

`fixtures/meeting-context-note-quality.json`

The transcript says "the onboarding one" and "the roadmap slide" while the screen context identifies:

- Linear issue `MC-184`
- issue title `Improve onboarding`
- assignee `Joe`
- roadmap topics `Pricing rollout` and `Migration risk`

## Pass Criteria

Generate notes for the fixture with meeting screen context enabled. The notes should include at least 80% of `must_include_with_context`.

```powershell
node .\benchmarks\app-ai\score-meeting-context.mjs `
  .\benchmarks\app-ai\fixtures\meeting-context-note-quality.json `
  .\benchmarks\app-ai\results\<run>\notes-with-context.md
```

Run the same transcript without screen context as a control. The control should not confidently invent `MC-184`; if it does, the prompt is leaking or the evaluation is invalid.

```powershell
node .\benchmarks\app-ai\score-meeting-context.mjs `
  .\benchmarks\app-ai\fixtures\meeting-context-note-quality.json `
  .\benchmarks\app-ai\results\<run>\notes-without-context.md `
  --mode=control
```
