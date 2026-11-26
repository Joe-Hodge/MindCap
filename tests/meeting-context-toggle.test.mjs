import assert from 'node:assert/strict';
import test from 'node:test';

import {
  getMeetingContextToggleLabel,
  syncMeetingContextToggle,
} from '../src/js/meeting-context.js';

test('labels the meeting context toggle by capture state', () => {
  assert.equal(getMeetingContextToggleLabel(true), 'Screen context on');
  assert.equal(getMeetingContextToggleLabel(false), 'Screen context off');
});

test('syncs the recording header toggle without changing layout state', () => {
  global.document = {
    getElementById(id) {
      if (id === 'live-meeting-context-toggle') {
        return this.toggle;
      }
      if (id === 'live-meeting-context-label') {
        return this.label;
      }
      return null;
    },
    toggle: { checked: false, disabled: false },
    label: { textContent: '' },
  };

  syncMeetingContextToggle({ enabled: true, isRecording: true });

  assert.equal(document.toggle.checked, true);
  assert.equal(document.toggle.disabled, false);
  assert.equal(document.label.textContent, 'Screen context on');

  syncMeetingContextToggle({ enabled: false, isRecording: false });

  assert.equal(document.toggle.checked, false);
  assert.equal(document.toggle.disabled, true);
  assert.equal(document.label.textContent, 'Screen context off');
});
