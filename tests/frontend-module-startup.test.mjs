import test from 'node:test';
import assert from 'node:assert/strict';

test('activity module imports with the Tauri API shim present', async () => {
  globalThis.window = {
    __TAURI__: {
      core: { invoke: async () => ({}) },
      event: { listen: async () => {} },
    },
    __MIndCapEvents: {},
  };
  globalThis.document = {
    getElementById: () => null,
  };

  const module = await import('../src/js/ledger.js');

  assert.equal(typeof module.loadLedgerTimeline, 'function');
  assert.equal(typeof module.captureLedgerNow, 'function');
});
