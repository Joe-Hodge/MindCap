import test from 'node:test';
import assert from 'node:assert/strict';

import {
  buildDayIndex,
  buildHomeFocusCards,
  buildHomeBrief,
  buildHomeSnapshot,
  buildPlanningBlocks,
  buildPromptSuggestions,
  summarizeApps,
} from '../src/js/home-view-model.js';

const sessions = [
  { id: 'a', title: 'Design Review', date: '2026-05-13 10:00:00', duration: 900, meeting_type: 'design' },
  { id: 'b', title: 'Strategy Sync', date: '2026-05-12 09:00:00', duration: 1800, meeting_type: 'strategy' },
];

const captures = [
  { timestamp: '2026-05-13T09:05:00', app_exe: 'chrome.exe', window_title: 'Roadmap', text_content: 'pricing | onboarding' },
  { timestamp: '2026-05-13T09:10:00', app_exe: 'Code.exe', window_title: 'MindCap', text_content: 'activity | home' },
  { timestamp: '2026-05-13T09:11:00', app_exe: 'chrome.exe', window_title: 'Roadmap', text_content: 'launch | messaging' },
];

test('summarizes the active apps by capture count', () => {
  assert.deepEqual(summarizeApps(captures), [
    { app: 'chrome.exe', count: 2 },
    { app: 'Code.exe', count: 1 },
  ]);
});

test('builds a home snapshot from sessions and captures', () => {
  const snapshot = buildHomeSnapshot({ sessions, captures, ledgerEnabled: true });

  assert.equal(snapshot.stats.meetingsToday, 1);
  assert.equal(snapshot.stats.capturesToday, 3);
  assert.equal(snapshot.stats.appsToday, 2);
  assert.equal(snapshot.recentSessions[0].title, 'Design Review');
  assert.equal(snapshot.recentCaptures[0].window_title, 'Roadmap');
  assert.equal(snapshot.focusCards[0].title, 'Roadmap');
});

test('suggests prompts from the current local context', () => {
  const prompts = buildPromptSuggestions({ sessions, captures });

  assert.equal(prompts[0], 'Summarize today from meetings and screen context');
  assert.ok(prompts.includes('What did I do in chrome.exe?'));
  assert.ok(prompts.includes('What changed after Design Review?'));
});

test('builds focus cards and filters window chrome noise', () => {
  const cards = buildHomeFocusCards([
    { timestamp: '2026-05-13T09:05:00', app_exe: 'mindcap.exe', window_title: 'MindCap', text_content: 'MindCap | Minimize | Maximize | Close | activity ledger' },
    { timestamp: '2026-05-13T09:06:00', app_exe: 'mindcap.exe', window_title: 'MindCap', text_content: 'screen context | activity ledger | Capture now' },
    { timestamp: '2026-05-13T09:07:00', app_exe: 'chrome.exe', window_title: 'Roadmap', text_content: 'Back | Forward | pricing | launch' },
  ]);

  assert.equal(cards[0].title, 'MindCap');
  assert.equal(cards[0].memoryTitle, 'activity ledger');
  assert.equal(cards[0].captureCount, 2);
  assert.deepEqual(cards[0].tokens.slice(0, 3), ['activity ledger', 'screen context', 'Capture now']);
  assert.ok(!cards[0].tokens.includes('Minimize'));
});

test('builds a useful local brief from focus and meeting context', () => {
  const brief = buildHomeBrief({ sessions, captures, date: '2026-05-13' });

  assert.match(brief.headline, /Roadmap/);
  assert.match(brief.detail, /chrome\.exe/);
  assert.match(brief.metadata, /3 screen captures across 2 apps/);
  assert.ok(brief.bullets.includes('3 screen text captures today'));
  assert.equal(brief.ask, 'Summarize what mattered');
});

test('builds a stacked day index around the selected date', () => {
  const days = buildDayIndex('2026-05-13');

  assert.equal(days.length, 5);
  assert.deepEqual(days.map(day => day.date), [
    '2026-05-17',
    '2026-05-16',
    '2026-05-15',
    '2026-05-12',
    '2026-05-13',
  ]);
  assert.equal(days[4].isSelected, true);
  assert.equal(days[4].weekday, 'Wednesday');
});

test('builds planning blocks for the selected day', () => {
  const blocks = buildPlanningBlocks('2026-05-13');

  assert.deepEqual(blocks.map(block => block.label), ['09:00 Focus', '13:00 Review', '16:30 Wrap']);
  assert.equal(blocks[0].prompt, 'Plan my 09:00 focus block for Wednesday.');
});
