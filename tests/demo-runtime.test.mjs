import assert from 'node:assert/strict';
import test from 'node:test';

const storage = new Map();
const classNames = new Set();
const elements = new Map([
  ['onboarding-wizard', { style: {} }],
  ['app-sidebar', { style: {} }],
  ['app-content', { style: {} }],
]);

globalThis.localStorage = {
  getItem: (key) => storage.get(key) ?? null,
  setItem: (key, value) => storage.set(key, String(value)),
};
globalThis.window = {
  __TAURI__: {
    core: { invoke: async () => ({}) },
    event: { listen: async () => {} },
  },
  addEventListener: () => {},
};
globalThis.document = {
  body: {
    classList: {
      add: (name) => classNames.add(name),
      remove: (name) => classNames.delete(name),
      contains: (name) => classNames.has(name),
      toggle: (name) => (classNames.has(name) ? classNames.delete(name) : classNames.add(name)),
    },
    dataset: {},
  },
  getElementById: (id) => elements.get(id) ?? null,
  querySelector: (selector) => {
    if (selector === '.app-sidebar') return elements.get('app-sidebar');
    if (selector === '.app-content') return elements.get('app-content');
    return null;
  },
  querySelectorAll: () => [],
  addEventListener: () => {},
};

const { plannerStorageKey } = await import('../src/js/home-view-model.js');
const { initOnboarding, shouldSkipOnboarding } = await import('../src/js/onboarding.js');
const { restoreSidebarState } = await import('../src/js/ui.js');

test('demo planner keys are isolated from normal planner keys', () => {
  assert.equal(plannerStorageKey('2026-07-28', false), 'mindcap-dayplan-2026-07-28');
  assert.equal(plannerStorageKey('2026-07-28', true), 'mindcap-demo-planner-2026-07-28');
  assert.notEqual(plannerStorageKey('2026-07-28', true), plannerStorageKey('2026-07-28', false));
});

test('demo onboarding skip hides the wizard without changing onboarding storage', () => {
  storage.clear();
  elements.get('onboarding-wizard').style.display = 'flex';
  elements.get('app-sidebar').style.display = 'none';
  elements.get('app-content').style.display = 'none';

  assert.equal(shouldSkipOnboarding({ demoMode: true, onboarded: false }), true);
  assert.equal(initOnboarding({ skip: true }), false);
  assert.equal(elements.get('onboarding-wizard').style.display, 'none');
  assert.equal(elements.get('app-sidebar').style.display, 'flex');
  assert.equal(elements.get('app-content').style.display, 'flex');
  assert.equal(storage.has('mindcap_onboarded'), false);
});

test('demo startup forces the sidebar expanded without changing the preference', () => {
  storage.clear();
  storage.set('mindcap-sidebar-collapsed', '1');
  classNames.add('sidebar-collapsed');

  restoreSidebarState({ forceExpanded: true });

  assert.equal(classNames.has('sidebar-collapsed'), false);
  assert.equal(storage.get('mindcap-sidebar-collapsed'), '1');
});

test('normal runtime decisions remain unchanged', () => {
  assert.equal(shouldSkipOnboarding({ demoMode: false, onboarded: true }), true);
  assert.equal(shouldSkipOnboarding({ demoMode: false, onboarded: false }), false);
  assert.equal(plannerStorageKey('2026-07-28', false), 'mindcap-dayplan-2026-07-28');
});
