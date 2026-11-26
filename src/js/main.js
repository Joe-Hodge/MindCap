/* ═══════════════════════════════════════════════════════
   MINDCAP DASHBOARD — Entry Point
   Initializes all modules and exposes onclick bridge.
   ═══════════════════════════════════════════════════════ */

import { loadSessions, openSession, debounceSearch, toggleFilterLabel,
         clearLabelFilters, confirmDeleteSession, closeConfirm,
         executeDeleteSession, addLabelFromInput, removeLabelFromSession,
         updateMeetingType, importMediaFile, setSidebarFilter,
         renderSessionsSidebar, autoSaveUserNote, confirmSpeakers,
         openSpeakerDropdown, closeSpeakerDropdown, saveSpeakerDropdown } from './sessions.js';
import { showView, loadVersion, startRecordingPoll, pollRecordingStatus, checkDeepLink,
         openLiveSession, initNavigation } from './ui.js';
import { loadSettings, saveSettings, loadUsageStatus, toggleLlmMode,
         selectModelTier, handleModelSwap, setActiveLens, clearLedgerData, handleLedgerToggle } from './settings.js';
import { retroTranscribe, generateNotes, refineNotes, exportNotes,
         copyNotes, copyTranscript } from './notes.js';
import { toggleLivePreview, toggleDebugMode, copyLiveTranscript, initLiveEventHooks, toggleMeetingContextCapture } from './live.js';
import { sendChatMessage, askSuggestion, loadChatLabels } from './chat.js';
import { initOnboarding } from './onboarding.js';
import { initJournal, loadJournalForDate, goToToday, navigateMonth, toggleDailyNotePanel, refreshHomeDashboard, runHomeSearch, homeAsk } from './journal.js';
import { startPrepRecording, stopPrepRecording, generatePrepSlides, scrollPrepCarousel, exportSlidesHTML, launchPresenter } from './prep.js';
import { askActivityPrompt, captureLedgerNow, loadLedgerTimeline, runLedgerSearch, toggleLedgerFromActivity } from './ledger.js';
import { loadPeople, showPersonDetail, toggleActionItem, savePersonNotes } from './people.js';

// ─── onclick Bridge ───────────────────────────────────
// ES modules can't expose globals. Inline onclick="" handlers in HTML
// need a global namespace to call into. This bridge maps handler names
// to the imported module functions.

window.__mindcap = {
    openSession,
    toggleFilterLabel,
    clearLabelFilters,
    removeLabelFromSession,
    selectModelTier,
    openLiveSession,
    importMediaFile,
    setActiveLens,
    setSidebarFilter,
    confirmSpeakers,
    openSpeakerDropdown,
    closeSpeakerDropdown,
    saveSpeakerDropdown,
    closeConfirm,
    executeDeleteSession,
    loadJournalDate: loadJournalForDate,
    goToToday,
    navigateMonth,
    refreshHomeDashboard,
    runHomeSearch,
    homeAsk,
    clearLedgerData,
    loadLedgerTimeline,
    runLedgerSearch,
    captureLedgerNow,
    toggleLedgerFromActivity,
    askActivityPrompt,
    pollRecordingStatus,
};

// Also expose functions referenced by inline onclick in HTML
window.showView = showView;
window.openLiveSession = openLiveSession;
window.debounceSearch = debounceSearch;
window.confirmDeleteSession = confirmDeleteSession;
window.closeConfirm = closeConfirm;
window.executeDeleteSession = executeDeleteSession;
window.addLabelFromInput = addLabelFromInput;
window.updateMeetingType = updateMeetingType;
window.loadChatLabels = loadChatLabels;
window.retroTranscribe = retroTranscribe;
window.generateNotes = generateNotes;
window.refineNotes = refineNotes;
window.exportNotes = exportNotes;
window.copyNotes = copyNotes;
window.copyTranscript = copyTranscript;
window.toggleLivePreview = toggleLivePreview;
window.toggleDebugMode = toggleDebugMode;
window.copyLiveTranscript = copyLiveTranscript;
window.toggleMeetingContextCapture = toggleMeetingContextCapture;
window.sendChatMessage = sendChatMessage;
window.askSuggestion = askSuggestion;
window.saveSettings = saveSettings;
window.toggleLlmMode = toggleLlmMode;
window.handleModelSwap = handleModelSwap;
window.importMediaFile = importMediaFile;
window.setActiveLens = setActiveLens;
window.setSidebarFilter = setSidebarFilter;
window.autoSaveUserNote = autoSaveUserNote;
window.goToToday = goToToday;
window.navigateMonth = navigateMonth;
window.toggleDailyNotePanel = toggleDailyNotePanel;
window.refreshHomeDashboard = refreshHomeDashboard;
window.runHomeSearch = runHomeSearch;
window.homeAsk = homeAsk;
window.handleLedgerToggle = handleLedgerToggle;
window.openSession = openSession;
window.loadPeople = loadPeople;

// Prep View
window.startPrepRecording = startPrepRecording;
window.stopPrepRecording = stopPrepRecording;
window.generatePrepSlides = generatePrepSlides;
window.scrollPrepCarousel = scrollPrepCarousel;
window.exportSlidesHTML = exportSlidesHTML;
window.launchPresenter = launchPresenter;

import { startHeadlessRecording, stopLivePreview, getRecordingStatus, getRuntimeInfo } from './api.js';
import { setLiveSessionId, setChatHistory } from './state.js';
import { shouldOpenLiveSessionAfterQuickRecordStart } from './quick-record-flow.js';
window.toggleHeadlessRecording = async function() {
    const btn = document.getElementById('quick-record-toggle-btn');
    const label = btn ? btn.querySelector('.sidebar-record-label') : null;
    if (btn?.dataset.busy === 'true') return;
    if (btn) btn.dataset.busy = 'true';
    const { active } = await getRecordingStatus();
    if (active) {
        await stopLivePreview();
        if (btn) btn.classList.remove('recording');
        if (label) label.textContent = 'Quick Record';
    } else {
        if (label) label.textContent = 'Starting';
        const res = await startHeadlessRecording();
        const sessionId = res && (res.session_id || res.sessionId || res.id);
        if (sessionId) {
            if (btn) btn.classList.add('recording');
            if (label) label.textContent = 'Recording';
            setLiveSessionId(sessionId);
            import('./sessions.js').then(m => {
                m.loadSessions();
                if (shouldOpenLiveSessionAfterQuickRecordStart({ currentView: document.body.dataset.currentView })) {
                    m.openSession(sessionId);
                }
            });
        } else {
            if (btn) btn.classList.remove('recording');
            if (label) label.textContent = 'Quick Record';
        }
    }
    // Fire poller to ensure UI reflects correctly globally
    setTimeout(() => window.__mindcap && window.__mindcap.pollRecordingStatus && window.__mindcap.pollRecordingStatus(), 500);
    if (btn) btn.dataset.busy = 'false';
};

// Bind Quick Record button
const quickRecordBtn = document.getElementById('quick-record-toggle-btn');
if (quickRecordBtn) {
    quickRecordBtn.addEventListener('click', window.toggleHeadlessRecording);
}

function updateThemeIcon(theme) {
    const btn = document.getElementById('theme-toggle-btn');
    if (!btn) return;
    if (theme === 'dark') {
        btn.innerHTML = `<svg class="icon icon-moon" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"></path></svg>`;
    } else {
        btn.innerHTML = `<svg class="icon icon-sun" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/></svg>`;
    }
}

window.toggleTheme = function() {
    const currentTheme = document.documentElement.getAttribute('data-theme');
    const newTheme = currentTheme === 'dark' ? 'light' : 'dark';
    document.documentElement.setAttribute('data-theme', newTheme);
    localStorage.setItem('mindcap-theme', newTheme);
    updateThemeIcon(newTheme);
};

document.addEventListener('keydown', (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        const search = document.getElementById('sidebar-search-input');
        if (search) search.focus();
    }
});

window.startNewChat = function() {
    // Chat sidebar skeleton — clear chat and restart
    const container = document.getElementById('chat-container');
    if (container) container.classList.remove('is-chatting');
    const messages = document.getElementById('chat-messages');
    if (messages) messages.innerHTML = '';
    // Reset state if available
    if (window.__TAURI__) {
        import('./state.js').then(s => s.setChatHistory([]));
    }
};

// ─── Initialization ───────────────────────────────────

let isInitialized = false;

async function init() {
    if (isInitialized) return;
    isInitialized = true;

    const runtimeInfo = await getRuntimeInfo().catch(() => ({ demo_mode: false }));
    window.__MINDCAP_DEMO = runtimeInfo.demo_mode === true;

    initOnboarding({ skip: window.__MINDCAP_DEMO });
    initLiveEventHooks();
    initJournal();
    loadUsageStatus();
    const { restoreSidebarState } = await import('./ui.js');
    restoreSidebarState({ forceExpanded: window.__MINDCAP_DEMO });
    
    initNavigation();
    
    // Demo mode is light and deterministic for filming, but does not overwrite
    // the user's normal theme preference in localStorage.
    if (window.__MINDCAP_DEMO) {
        document.documentElement.setAttribute('data-theme', 'light');
        updateThemeIcon('light');
        setChatHistory([]);
    } else {
        const savedTheme = localStorage.getItem('mindcap-theme');
        if (savedTheme) {
            document.documentElement.setAttribute('data-theme', savedTheme);
            updateThemeIcon(savedTheme);
        } else {
            updateThemeIcon('light');
        }
    }

    window.__MINDCAP_LITE = false;

    loadSessions();
    loadSettings();
    loadVersion();
    loadUsageStatus();
    checkDeepLink();
    startRecordingPoll();

    // Default view: Journal (Daily Canvas)
    showView('journal');
}

if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init);
} else {
    init();
}
