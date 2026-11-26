import test from 'node:test';
import assert from 'node:assert/strict';

import {
  buildActivityStats,
  buildLedgerGroups,
  buildSuggestedPrompts,
  extractTokenPreview,
} from '../src/js/ledger-view-model.js';

const events = [
  {
    timestamp: '2026-05-13T09:05:00',
    app_exe: 'Teams.exe',
    window_title: 'Product Sync',
    text_content: 'Roadmap | Gemma local assistant | launch risk',
  },
  {
    timestamp: '2026-05-13T09:06:00',
    app_exe: 'Teams.exe',
    window_title: 'Product Sync',
    text_content: 'Action items | Alex owns QA',
  },
  {
    timestamp: '2026-05-13T09:20:00',
    app_exe: 'Code.exe',
    window_title: 'MindCap - ledger.js',
    text_content: 'capture timeline search semantic memory',
  },
];

test('groups adjacent captures by active window', () => {
  const groups = buildLedgerGroups(events);

  assert.equal(groups.length, 2);
  assert.equal(groups[0].title, 'Product Sync');
  assert.equal(groups[0].startTime, '09:05');
  assert.equal(groups[0].endTime, '09:06');
  assert.deepEqual(groups[0].tokens.slice(0, 3), [
    'Roadmap',
    'Gemma local assistant',
    'launch risk',
  ]);
});

test('summarises capture, app, and focus-shift stats', () => {
  const groups = buildLedgerGroups(events);
  const stats = buildActivityStats(events, groups);

  assert.deepEqual(stats, {
    captures: 3,
    apps: 2,
    focusShifts: 2,
    latestApp: 'Code.exe',
  });
});

test('extracts concise token previews', () => {
  assert.deepEqual(extractTokenPreview('One | Two | a | This is a much longer fragment than the UI should show'), [
    'One',
    'Two',
  ]);
});

test('builds practical Gemma prompt chips from captured apps', () => {
  const prompts = buildSuggestedPrompts(events);

  assert.equal(prompts[0], 'Summarize what I worked on today');
  assert.ok(prompts.some((prompt) => prompt.includes('Teams.exe')));
});
