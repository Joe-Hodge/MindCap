/* ═══════════════════════════════════════════════════════
   MINDCAP — UI Navigation & Recording Status
   View switching, version display, recording banner polling.
   ═══════════════════════════════════════════════════════ */

import * as state from './state.js';
import * as api from './api.js';
import { escapeHtml, renderMarkdown, showToast } from './utils.js';
import { loadSessions } from './sessions.js';
import { startLivePolling, stopLivePolling, pollLivePreview, syncLiveActionRail } from './live.js';
import { loadChatLabels, scrollChatToBottom } from './chat.js';
import { loadSettings, loadUsageStatus } from './settings.js';

if (window.__TAURI__?.event?.listen) {
    window.__TAURI__.event.listen('navigation-request', (event) => {
        if (typeof event.payload === 'string' && event.payload) {
            showView(event.payload);
        }
    });
}

// ─── Initialization ────────────────────────────────────

export async function checkDeepLink() {
    try {
        const sessionId = await api.getOpenSessionId();
        if (sessionId) {
            const { openSession } = await import('./sessions.js');
            openSession(sessionId);
        }
    } catch (e) { console.warn('Deep link check failed:', e); }
}

export async function loadVersion() {
    try {
        const version = await api.getVersion();
        const el = document.getElementById('app-version');
        if (el) el.textContent = `v${version}`;
    } catch (e) { console.warn('Version load failed:', e); }
}

// ─── Recording Status Polling ─────────────────────────

export function startRecordingPoll() {
    state.setRecordingPollInterval(setInterval(pollRecordingStatus, 3000));
    pollRecordingStatus();
}

export async function pollRecordingStatus() {
    try {
        const data = await api.getRecordingStatus();
        const banner = document.getElementById('recording-banner');
        const qrBtn = document.getElementById('quick-record-toggle-btn');
        const qrLabel = qrBtn ? qrBtn.querySelector('.sidebar-record-label') : null;

        if (data.active) {
            state.setLiveSessionId(data.session_id);
            if (banner) banner.style.display = 'flex';
            if (qrBtn) qrBtn.classList.add('recording');
            if (qrLabel) qrLabel.textContent = 'Recording';

            if (state.currentSessionId === state.liveSessionId && !state.livePollingInterval) {
                startLivePolling();
            }
        } else {
            if (qrBtn) qrBtn.classList.remove('recording');
            if (qrLabel) qrLabel.textContent = 'Quick Record';
            if (state.currentSessionId === state.liveSessionId) {
                syncLiveActionRail({ isActive: false, hasTranscript: Boolean(state.currentTranscript?.trim()) });
            }
            if (state.liveSessionId) {
                if (state.currentSessionId === state.liveSessionId) {
                    stopLivePolling();
                    const { openSession } = await import('./sessions.js');
                    openSession(state.currentSessionId);
                }
                state.setLiveSessionId(null);
            }
            if (banner) banner.style.display = 'none';
        }
    } catch (e) {
        console.error('Recording status poll failed:', e);
    }
}

window.__mindcap = window.__mindcap || {};
window.__mindcap.pollRecordingStatus = pollRecordingStatus;

export function openLiveSession() {
    if (state.liveSessionId) {
        import('./sessions.js').then(m => m.openSession(state.liveSessionId));
    }
}

// ─── View Navigation ──────────────────────────────────

export function initNavigation() {
    document.querySelectorAll('.nav-btn[data-view]').forEach(btn => {
        // Remove existing onclick to avoid double firing if HTML still has it
        btn.removeAttribute('onclick');
        btn.addEventListener('click', (e) => {
            const viewName = btn.dataset.view;
            if (viewName) showView(viewName);
        });
    });
}


const viewScrollState = {};

export function showView(viewName) {
    const currentViewEl = document.querySelector('.view.active');
    if (currentViewEl) {
        const currentViewName = document.body.dataset.currentView;
        const scrollable = currentViewEl.querySelector('.sessions-main, .settings-content, .people-main') || currentViewEl;
        viewScrollState[currentViewName] = scrollable.scrollTop || 0;
    }

    document.body.dataset.currentView = viewName;
    document.querySelectorAll('.view').forEach(v => v.classList.remove('active'));
    document.querySelectorAll('.nav-btn').forEach(b => {
        b.classList.remove('active');
        b.setAttribute('aria-selected', 'false');
    });
    document.querySelectorAll('.nav-submenu').forEach(s => s.style.display = 'none');

    const view = document.getElementById(`view-${viewName}`);
    if (view) {
        view.classList.add('active');
        
        const scrollable = view.querySelector('.sessions-main, .settings-content, .people-main') || view;
        if (viewScrollState[viewName] !== undefined) {
            setTimeout(() => { scrollable.scrollTop = viewScrollState[viewName]; }, 0);
        }

        view.querySelectorAll('.stagger').forEach(el => {
            el.style.animation = 'none';
            el.offsetHeight;
            el.style.animation = '';
        });
    }

    const navBtn = document.querySelector(`.nav-btn[data-view="${viewName}"]`);
    if (navBtn) {
        navBtn.classList.add('active');
        navBtn.setAttribute('aria-selected', 'true');
    }

    const subnav = document.getElementById(`${viewName}-subnav`);
    if (subnav) subnav.style.display = 'flex';

    if (viewName === 'sessions') {
        loadSessions();
    }
    if (viewName === 'people') {
        import('./people.js').then(m => m.loadPeople());
    }
    if (viewName === 'chat') {
        loadChatLabels();
        scrollChatToBottom();
    }
    if (viewName === 'ledger') {
        if (window.__mindcap && window.__mindcap.loadLedgerTimeline) {
            window.__mindcap.loadLedgerTimeline();
        }
    }

    // Journal: init editor when entering, save when leaving
    if (viewName === 'journal') {
        import('./journal.js').then(m => {
            if (!window.__journalInitialized) {
                m.initJournal();
                window.__journalInitialized = true;
            } else {
                // Re-entering journal view — refresh calendar
                m.goToToday();
            }
        });
    } else if (window.__journalInitialized) {
        // Leaving journal — save current state (don't destroy, just save)
        import('./journal.js').then(m => {
            // Autosave will handle it via the existing debounce
        });
    }

    // Stop live preview polling if navigating away
    if (viewName !== 'detail' && state.previewPollInterval) {
        clearInterval(state.previewPollInterval);
        state.setPreviewPollInterval(null);
    }
    // Resume polling if returning to active preview
    if (viewName === 'detail' && state.previewRunning && !state.previewPollInterval) {
        state.setPreviewPollInterval(setInterval(pollLivePreview, 800));
        pollLivePreview();
    }
}

export function toggleSidebar() {
    document.body.classList.toggle('sidebar-collapsed');
    localStorage.setItem('mindcap-sidebar-collapsed', document.body.classList.contains('sidebar-collapsed') ? '1' : '0');
}
window.toggleSidebar = toggleSidebar;

export function restoreSidebarState({ forceExpanded = false } = {}) {
    if (forceExpanded) {
        document.body.classList.remove('sidebar-collapsed');
        return;
    }
    if (localStorage.getItem('mindcap-sidebar-collapsed') === '1') {
        document.body.classList.add('sidebar-collapsed');
    }
}

export function closeCatchUpPopup() {
    const panel = document.getElementById('live-catch-me-up-panel');
    if (panel) panel.style.display = 'none';
}
window.closeCatchUpPopup = closeCatchUpPopup;

export function resetCatchUpTab() {
    const content = document.getElementById('live-catch-me-up-content');

    closeCatchUpPopup();
    if (content) content.innerHTML = 'Loading summary...';
}
window.resetCatchUpTab = resetCatchUpTab;

export async function catchMeUp() {
    const btn = document.getElementById('live-catch-me-up-btn');
    const panel = document.getElementById('live-catch-me-up-panel');
    const content = document.getElementById('live-catch-me-up-content');
    
    if (btn) btn.disabled = true;
    if (btn) btn.classList.add('is-loading');
    if (panel) panel.style.display = 'block';
    if (content) {
        content.innerHTML = '<div class="live-catch-loading"><span class="ob-spinner"></span><span>Reading the live transcript...</span></div>';
    }

    try {
        const result = await api.catchMeUp();
        if (!result.success) throw new Error(result.error || 'Catch me up failed');
        if (content) {
            content.innerHTML = renderMarkdown(escapeHtml(result.text || 'Nothing has been said yet.'));
        }
    } catch (e) {
        console.error("Catch me up failed:", e);
        if (content) {
            content.innerHTML = `<span class="live-catch-error">${escapeHtml(String(e.message || e))}</span>`;
        }
    } finally {
        if (btn) btn.disabled = false;
        if (btn) btn.classList.remove('is-loading');
    }
}
window.catchMeUp = catchMeUp;
