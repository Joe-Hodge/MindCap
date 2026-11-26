import test from "node:test";
import assert from "node:assert/strict";

import { shapeQuickRecordVolume } from "../src/js/quick-record-waveform.js";
import { buildQuickRecordWavePath } from "../src/js/quick-record-waveform.js";
import { quickRecordAnimationEnergy } from "../src/js/quick-record-waveform.js";
import { smoothQuickRecordEnergy } from "../src/js/quick-record-waveform.js";

test("raw RMS speech values create a visible quick-record waveform", () => {
  assert.ok(shapeQuickRecordVolume(0.006) > 0.3);
  assert.ok(shapeQuickRecordVolume(0.02) > 0.35);
});

test("near-silence stays close to the idle floor", () => {
  assert.equal(shapeQuickRecordVolume(0), 0.005);
  assert.ok(shapeQuickRecordVolume(0.0005) < 0.08);
});

test("percent-style volume values still map into the waveform range", () => {
  assert.ok(shapeQuickRecordVolume(2) > 0.42);
  assert.ok(shapeQuickRecordVolume(35) > 0.7);
  assert.equal(shapeQuickRecordVolume(120), 1);
});

test("wave path stays smooth instead of alternating every point", () => {
  const path = buildQuickRecordWavePath([0.7, 0.7, 0.7, 0.7, 0.7], {
    phase: 0,
    width: 80,
    centerY: 17,
    amplitude: 11,
  });

  const yValues = [...path.matchAll(/, ([0-9.]+) [0-9.]+/g)].map((match) =>
    Number(match[1]),
  );
  const biggestStep = Math.max(
    ...yValues.slice(1).map((value, index) => Math.abs(value - yValues[index])),
  );

  assert.ok(biggestStep < 13);
});

test("recording state stays flat until audio energy arrives", () => {
  assert.equal(quickRecordAnimationEnergy(0, { isRecording: true }), 0.005);
  assert.equal(quickRecordAnimationEnergy(0, { isRecording: false }), 0.005);
  assert.ok(quickRecordAnimationEnergy(0.006, { isRecording: true }) > 0.3);
});

test("waveform energy eases toward speaker volume instead of jumping", () => {
  const rising = smoothQuickRecordEnergy(0.2, 0.9);
  assert.ok(rising > 0.2);
  assert.ok(rising < 0.9);

  const falling = smoothQuickRecordEnergy(0.9, 0.2);
  assert.ok(falling < 0.9);
  assert.ok(falling > 0.2);
});
