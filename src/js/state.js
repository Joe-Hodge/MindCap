/* ═══════════════════════════════════════════════════════
   MINDCAP — Shared State
   Mutable state accessed by all modules via live bindings.
   ═══════════════════════════════════════════════════════ */

// Session detail state
export let currentSessionId = null;
export let currentNotes = '';
export let currentTranscript = '';
export let allSessions = [];
export let activeFilterLabels = [];

// Live recording state
export let liveSessionId = null;
export let livePollingInterval = null;
export let recordingPollInterval = null;

// Live preview state
export let previewRunning = false;
export let previewPollInterval = null;
export let previewStartTs = null;
export let previewDebugMode = false;
export let previewElapsedInterval = null;
export let previewModelInfo = '';

// Chat state
export let chatHistory = [];
export let chatLoading = false;

// ── Setters ────────────────────────────────────────────

export function setCurrentSessionId(val) { currentSessionId = val; }
export function setCurrentNotes(val) { currentNotes = val; }
export function setCurrentTranscript(val) { currentTranscript = val; }
export function setAllSessions(val) { allSessions = val; }
export function setActiveFilterLabels(val) { activeFilterLabels = val; }
export function setLiveSessionId(val) { liveSessionId = val; }
export function setLivePollingInterval(val) { livePollingInterval = val; }
export function setRecordingPollInterval(val) { recordingPollInterval = val; }
export function setPreviewRunning(val) { previewRunning = val; }
export function setPreviewPollInterval(val) { previewPollInterval = val; }
export function setPreviewStartTs(val) { previewStartTs = val; }
export function setPreviewDebugMode(val) { previewDebugMode = val; }
export function setPreviewElapsedInterval(val) { previewElapsedInterval = val; }
export function setPreviewModelInfo(val) { previewModelInfo = val; }
export function setChatHistory(val) { chatHistory = val; }
export function setChatLoading(val) { chatLoading = val; }
