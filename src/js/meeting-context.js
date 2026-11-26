export function getMeetingContextToggleLabel(enabled) {
  return enabled ? 'Screen context on' : 'Screen context off';
}

export function syncMeetingContextToggle({ enabled, isRecording }) {
  const toggle = document.getElementById('live-meeting-context-toggle');
  const label = document.getElementById('live-meeting-context-label');

  if (toggle) {
    toggle.checked = Boolean(enabled);
    toggle.disabled = !isRecording;
  }
  if (label) {
    label.textContent = getMeetingContextToggleLabel(Boolean(enabled));
  }
}
