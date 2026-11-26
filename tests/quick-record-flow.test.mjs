import test from "node:test";
import assert from "node:assert/strict";

import { shouldOpenLiveSessionAfterQuickRecordStart } from "../src/js/quick-record-flow.js";

test("quick record opens the live transcript for the new recording", () => {
  assert.equal(
    shouldOpenLiveSessionAfterQuickRecordStart({ currentView: "home" }),
    true,
  );
  assert.equal(
    shouldOpenLiveSessionAfterQuickRecordStart({ currentView: "chat" }),
    true,
  );
});
