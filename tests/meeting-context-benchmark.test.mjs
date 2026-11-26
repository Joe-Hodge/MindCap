import assert from 'node:assert/strict';
import test from 'node:test';

import { scoreMeetingContext } from '../benchmarks/app-ai/score-meeting-context.mjs';

const fixture = {
  id: 'meeting-context-note-quality',
  must_include_with_context: ['MC-184', 'Improve onboarding', 'Joe'],
  must_not_invent_without_context: ['MC-184'],
};

test('meeting context benchmark scores context-enriched notes', () => {
  const result = scoreMeetingContext({
    fixture,
    notes: 'Notes: MC-184 Improve onboarding is assigned to Joe.',
    mode: 'context',
  });

  assert.equal(result.passed, true);
  assert.equal(result.score, 1);
  assert.deepEqual(result.missing, []);
});

test('meeting context benchmark fails controls that invent screen-only evidence', () => {
  const result = scoreMeetingContext({
    fixture,
    notes: 'Notes: The transcript mentioned MC-184.',
    mode: 'control',
  });

  assert.equal(result.passed, false);
  assert.deepEqual(result.forbidden_hits, ['MC-184']);
});
