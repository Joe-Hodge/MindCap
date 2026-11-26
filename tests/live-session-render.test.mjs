import test from "node:test";
import assert from "node:assert/strict";

import { shouldResetLiveTranscriptSurface } from "../src/js/live-session-render.js";

test("opening a different live session resets stale transcript DOM", () => {
  assert.equal(
    shouldResetLiveTranscriptSurface({
      previousSessionId: "20260514_120000",
      nextSessionId: "20260514_121500",
      hasLiveSurface: true,
    }),
    true,
  );
});

test("reopening the same live session preserves current live bubbles", () => {
  assert.equal(
    shouldResetLiveTranscriptSurface({
      previousSessionId: "20260514_121500",
      nextSessionId: "20260514_121500",
      hasLiveSurface: true,
    }),
    false,
  );
});
