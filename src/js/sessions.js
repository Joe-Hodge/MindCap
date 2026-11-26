/* ═══════════════════════════════════════════════════════
   MINDCAP — Sessions List, Detail, Search & Labels
   ═══════════════════════════════════════════════════════ */

import * as state from './state.js';
import * as api from './api.js';
import { escapeHtml, escapeAttr, formatDate, formatDuration, formatType, renderMarkdown, showToast } from './utils.js';
import { showView } from './ui.js';
import { startLivePolling, syncLiveActionRail } from './live.js';
import { shouldResetLiveTranscriptSurface } from './live-session-render.js';

// ─── Lucide SVG Icons (inline, 14px) ──────────────────
const ICON_TRANSCRIPT = '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 13H8"/><path d="M16 17H8"/><path d="M16 13h-2"/></svg>';
const ICON_NOTES = '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="m12 3-1.912 5.813a2 2 0 0 1-1.275 1.275L3 12l5.813 1.912a2 2 0 0 1 1.275 1.275L12 21l1.912-5.813a2 2 0 0 1 1.275-1.275L21 12l-5.813-1.912a2 2 0 0 1-1.275-1.275L12 3Z"/></svg>';

function renderMeetingTypeSelect(selectedType) {
    const options = [
        ['general', 'General'],
        ['client', 'Client Call'],
        ['standup', 'Standup'],
        ['interview', 'Interview'],
    ];

    return `
        <label class="field" style="display:inline-flex;align-items:center;gap:0.4rem;margin:0;">
            <span style="color:var(--am-muted);font-size:0.85rem;">Type</span>
            <select id="detail-meeting-type" onchange="updateMeetingType(this.value)">
                ${options.map(([value, label]) => `<option value="${value}"${value === (selectedType || 'general') ? ' selected' : ''}>${label}</option>`).join('')}
            </select>
        </label>
    `;
}

// ─── Session List ─────────────────────────────────────

export async function loadSessions() {
    try {
        state.setAllSessions(await api.getSessions());
        await loadLabelFilters();
        applySidebarFilter();
        renderSessionsSidebar();
    } catch (e) {
        console.error('Failed to load sessions:', e);
    }
}

function renderSessionList(sessions) {
    const list = document.getElementById('session-list');
    const empty = document.getElementById('empty-state');
    const countAll = document.getElementById('sessions-count-all');
    if (countAll) countAll.textContent = state.allSessions.length;

    if (!sessions || sessions.length === 0) {
        list.innerHTML = '';
        empty.style.display = 'block';
        return;
    }

    empty.style.display = 'none';
    list.innerHTML = sessions.map(s => `
        <div class="session-card" onclick="window.__mindcap.openSession('${s.id}')">
            <div class="session-card-left">
                ${s.title ? `<div class="session-title">${escapeHtml(s.title)}</div>` : ''}
                <div class="session-date">${formatDate(s.date)}</div>
                <div class="session-meta">
                    <span>${formatDuration(s.duration || s.duration_seconds)}</span>
                    <span class="dot"></span>
                    <span>${formatType(s.meeting_type)}</span>
                    ${s.attendees && s.attendees.length > 0
                        ? `<span class="dot"></span><span>${s.attendees.join(', ')}</span>`
                        : ''}
                </div>
                ${s.labels && s.labels.length > 0 ? `
                    <div class="session-labels">
                        ${s.labels.map(l => `<span class="label-pill">${escapeHtml(l)}</span>`).join('')}
                    </div>
                ` : ''}
            </div>
            <div class="session-indicators">
                <span class="session-indicator ${s.has_transcript ? 'has has-transcript' : ''}" title="${s.has_transcript ? 'Transcript available' : 'No transcript'}">
                    ${ICON_TRANSCRIPT}
                </span>
                <span class="session-indicator ${(s.has_note || s.has_notes) ? 'has has-notes' : ''}" title="${(s.has_note || s.has_notes) ? 'Notes generated' : 'No notes'}">
                    ${ICON_NOTES}
                </span>
            </div>
        </div>
    `).join('');

    list.style.animation = 'none';
    list.offsetHeight;
    list.style.animation = '';
}

// ─── Sessions Sidebar ─────────────────────────────────

let sidebarFilterType = 'all';
let sidebarFilterValue = null;

export function setSidebarFilter(type, value) {
    sidebarFilterType = type || 'all';
    sidebarFilterValue = value || null;
    applySidebarFilter();
    renderSessionsSidebar();
    
    // Ensure we switch to the sessions view if clicking a filter from another view
    if (document.body.dataset.currentView !== 'sessions') {
        showView('sessions');
    }
}

function applySidebarFilter() {
    let filtered = state.allSessions;

    if (sidebarFilterType === 'label' && sidebarFilterValue) {
        filtered = filtered.filter(s => (s.labels || []).includes(sidebarFilterValue));
    } else if (sidebarFilterType === 'type' && sidebarFilterValue) {
        filtered = filtered.filter(s => s.meeting_type === sidebarFilterValue);
    } else if (sidebarFilterType === 'participant' && sidebarFilterValue) {
        filtered = filtered.filter(s => (s.attendees || []).includes(sidebarFilterValue));
    }

    // Also apply label filter pills if active
    if (state.activeFilterLabels.length > 0) {
        filtered = filtered.filter(s => {
            const labels = s.labels || [];
            return state.activeFilterLabels.every(l => labels.includes(l));
        });
    }

    renderSessionList(filtered);
}

export function renderSessionsSidebar() {
    const sessions = state.allSessions;

    // Count all
    const countAll = document.getElementById('sidebar-count-all');
    if (countAll) countAll.textContent = sessions.length;

    // Types
    const typesNav = document.getElementById('sessions-sidebar-types');
    if (typesNav) {
        const typeCounts = {};
        sessions.forEach(s => {
            const t = s.meeting_type || 'general';
            typeCounts[t] = (typeCounts[t] || 0) + 1;
        });
        typesNav.innerHTML = Object.entries(typeCounts).map(([type, count]) => `
            <a class="sidebar-nav-item ${sidebarFilterType === 'type' && sidebarFilterValue === type ? 'active' : ''}"
               onclick="window.__mindcap.setSidebarFilter('type', '${escapeAttr(type)}')">
                ${formatType(type)}
                <span class="sidebar-count">${count}</span>
            </a>
        `).join('');
    }

    // Labels
    const labelsNav = document.getElementById('sessions-sidebar-labels');
    if (labelsNav) {
        const labelCounts = {};
        sessions.forEach(s => {
            (s.labels || []).forEach(l => {
                labelCounts[l] = (labelCounts[l] || 0) + 1;
            });
        });
        if (Object.keys(labelCounts).length === 0) {
            labelsNav.innerHTML = '<span class="sidebar-nav-item" style="opacity:0.4;cursor:default;font-style:italic;">None yet</span>';
        } else {
            labelsNav.innerHTML = Object.entries(labelCounts).map(([label, count]) => `
                <a class="sidebar-nav-item ${sidebarFilterType === 'label' && sidebarFilterValue === label ? 'active' : ''}"
                   onclick="window.__mindcap.setSidebarFilter('label', '${escapeAttr(label)}')">
                    ${escapeHtml(label)}
                    <span class="sidebar-count">${count}</span>
                </a>
            `).join('');
        }
    }

    // Participants
    const participantsNav = document.getElementById('sessions-sidebar-participants');
    if (participantsNav) {
        const partCounts = {};
        sessions.forEach(s => {
            (s.attendees || []).forEach(a => {
                partCounts[a] = (partCounts[a] || 0) + 1;
            });
        });
        if (Object.keys(partCounts).length === 0) {
            participantsNav.innerHTML = '<span class="sidebar-nav-item" style="opacity:0.4;cursor:default;font-style:italic;">None yet</span>';
        } else {
            participantsNav.innerHTML = Object.entries(partCounts).map(([name, count]) => `
                <a class="sidebar-nav-item ${sidebarFilterType === 'participant' && sidebarFilterValue === name ? 'active' : ''}"
                   onclick="window.__mindcap.setSidebarFilter('participant', '${escapeAttr(name)}')">
                    ${escapeHtml(name)}
                    <span class="sidebar-count">${count}</span>
                </a>
            `).join('');
        }
    }

    // Update "All Sessions" active state
    const allItem = document.querySelector('.sidebar-nav-item[data-filter-type="all"]');
    if (allItem) {
        allItem.classList.toggle('active', sidebarFilterType === 'all');
    }
}

// ─── Search ───────────────────────────────────────────

let searchTimeout = null;

export function debounceSearch(query) {
    if (searchTimeout) clearTimeout(searchTimeout);
    searchTimeout = setTimeout(() => performSearch(query), 300);
}

async function performSearch(query) {
    const countEl = document.getElementById('search-results-count');

    if (!query || query.trim().length < 2) {
        countEl.style.display = 'none';
        applySidebarFilter();
        return;
    }

    try {
        const results = await api.searchSessions(query);

        if (results.length === 0) {
            countEl.style.display = 'block';
            countEl.textContent = `No results for "${query}"`;
            renderSessionList([]);
            return;
        }

        countEl.style.display = 'block';
        countEl.textContent = `${results.length} session${results.length !== 1 ? 's' : ''} found`;

        const list = document.getElementById('session-list');
        const empty = document.getElementById('empty-state');
        empty.style.display = 'none';

        list.innerHTML = results.map(r => {
            const s = r.session;
            const snippetHtml = r.matches.map(m =>
                `<div class="search-snippet"><span class="snippet-source">${m.source}:</span> ${escapeHtml(m.snippet)}</div>`
            ).join('');

            return `
                <div class="session-card" onclick="window.__mindcap.openSession('${s.id}')">
                    <div class="session-card-left">
                        ${s.title ? `<div class="session-title">${escapeHtml(s.title)}</div>` : ''}
                        <div class="session-date">${formatDate(s.date)}</div>
                        <div class="session-meta">
                            <span>${formatDuration(s.duration_seconds)}</span>
                            <span class="dot"></span>
                            <span>${formatType(s.meeting_type)}</span>
                        </div>
                        ${snippetHtml}
                    </div>
                    <div class="session-indicators">
                        <span class="session-indicator ${s.has_transcript ? 'has has-transcript' : ''}" title="${s.has_transcript ? 'Transcript available' : 'No transcript'}">
                            ${ICON_TRANSCRIPT}
                        </span>
                        <span class="session-indicator ${(s.has_note || s.has_notes) ? 'has has-notes' : ''}" title="${(s.has_note || s.has_notes) ? 'Notes generated' : 'No notes'}">
                            ${ICON_NOTES}
                        </span>
                    </div>
                </div>
            `;
        }).join('');
    } catch (e) {
        console.error('Search failed:', e);
    }
}

// ─── Session Detail ───────────────────────────────────

export async function openSession(sessionId, preserveTab = false) {
    const previousSessionId = state.currentSessionId;
    state.setCurrentSessionId(sessionId);

    try {
        const data = await api.getSessionDetail(sessionId);

        state.setCurrentNotes(data.notes || '');
        state.setCurrentTranscript(data.transcript || '');
        const session = data.session || {};

        const title = session.title || formatDate(session.date || sessionId);
        document.getElementById('detail-title').textContent = title;
        
        const isActiveLiveSession = sessionId === state.liveSessionId;
        syncLiveActionRail({
            isActive: isActiveLiveSession,
            hasTranscript: isActiveLiveSession && Boolean((data.transcript || '').trim()),
        });
        const copyBtn = document.getElementById('copy-btn');
        const retroBtn = document.getElementById('retro-transcribe-btn');
        const genNotesBtn = document.getElementById('generate-notes-btn');
        const regenNotesBtn = document.getElementById('regenerate-notes-btn');
        const copyTranscriptBtn = document.getElementById('copy-transcript-btn');
        const refineBtn = document.getElementById('refine-btn');
        const refineInput = document.getElementById('refine-input');
        const exportMdBtn = document.getElementById('export-md-btn');
        const exportTxtBtn = document.getElementById('export-txt-btn');

        window.resetCatchUpTab?.();
        copyBtn.style.display = 'none';
        retroBtn.style.display = 'none';
        genNotesBtn.style.display = 'none';
        if (regenNotesBtn) regenNotesBtn.style.display = 'none';
        copyTranscriptBtn.style.display = 'none';
        exportMdBtn.style.display = 'none';
        exportTxtBtn.style.display = 'none';
        refineBtn.disabled = true;
        refineInput.disabled = true;

        // Compute duration — fall back to elapsed time from session date
        let durationSecs = session.duration_seconds || session.duration || 0;
        if (!durationSecs && session.date && session.ended_at) {
            try {
                const start = new Date(session.date.replace(' ', 'T'));
                const end = new Date(session.ended_at.replace(' ', 'T'));
                durationSecs = Math.max(0, (end - start) / 1000);
            } catch (e) { console.warn('Duration parse failed:', e); }
        }
        document.getElementById('detail-meta').innerHTML = `
            ${session.title ? `<span style="color:var(--am-muted);">${formatDate(session.date || sessionId)}</span><span class="dot" style="width:3px;height:3px;border-radius:50%;background:var(--am-muted);"></span>` : ''}
            <span>${formatDuration(durationSecs)}</span>
            <span class="dot" style="width:3px;height:3px;border-radius:50%;background:var(--am-muted);"></span>
            ${renderMeetingTypeSelect(session.meeting_type || 'general')}
            ${session.attendees && session.attendees.length > 0
                ? `<span class="dot" style="width:3px;height:3px;border-radius:50%;background:var(--am-muted);"></span><span>${session.attendees.join(', ')}</span>`
                : ''}
        `;

        renderDetailLabels(session.labels || []);

        // Transcript tab
        const transcriptEl = document.getElementById('transcript-content');
        const isCurrentLiveSession = sessionId === state.liveSessionId;
        if (isCurrentLiveSession) {
            copyTranscriptBtn.style.display = 'none';
            retroBtn.style.display = 'inline-block';
            retroBtn.disabled = false;
            retroBtn.innerHTML = 'Transcribe';
            transcriptEl.classList.add('live-transcript-paper');
            const hasLiveSurface = Boolean(transcriptEl.querySelector('.live-interim-bubble, .live-draft-banner'));
            if (shouldResetLiveTranscriptSurface({ previousSessionId, nextSessionId: sessionId, hasLiveSurface })) {
                transcriptEl.innerHTML = '';
            }
            if (!transcriptEl.querySelector('.live-interim-bubble, .live-draft-banner')) {
                transcriptEl.innerHTML = '<div class="live-draft-banner"><span class="draft-badge">LIVE</span><span class="live-status"><span class="live-status-dot"></span> Listening… Speak into your microphone or play audio.</span></div>';
            }
        } else if (!state.currentTranscript) {
            if (window.__isTranscribing && window.__isTranscribing.has(sessionId)) {
                retroBtn.style.display = 'none';
                transcriptEl.classList.remove('live-transcript-paper');
                transcriptEl.innerHTML = `<div class="live-empty-state" style="justify-content: center; padding-top: 4rem; color: var(--am-muted);"><span class="spinner" style="margin-right: 8px;"></span> Creating your transcript...</div>`;
            } else {
                retroBtn.style.display = 'inline-block';
                retroBtn.disabled = false;
                retroBtn.innerHTML = 'Transcribe';
                transcriptEl.classList.remove('live-transcript-paper');
                transcriptEl.textContent = 'No transcript yet \u2014 click Transcribe to process the audio.';
            }
        } else if (data.is_live_draft) {
            copyTranscriptBtn.style.display = 'inline-block';
            retroBtn.style.display = 'inline-block';
            retroBtn.disabled = false;
            retroBtn.innerHTML = 'Transcribe (upgrade draft)';
            transcriptEl.classList.remove('live-transcript-paper');
            transcriptEl.innerHTML = `<div class="live-draft-banner">
                <span class="draft-badge">DRAFT</span>
                <span class="draft-hint">Live transcription draft \u2014 click Transcribe for the full, accurate version.</span>
            </div><pre class="draft-text">${escapeHtml(state.currentTranscript)}</pre>`;
        } else {
            copyTranscriptBtn.style.display = 'inline-block';
            const escaped = escapeHtml(state.currentTranscript);
            const formatted = escaped.replace(/(Speaker(?: \d+)?|SPEAKER(?:_\d+)?):/g, (match, speakerId) => {
                return `<span class="speaker-inline-btn" data-speaker="${speakerId}" onclick="window.__mindcap.openSpeakerDropdown(event, this, '${speakerId}')">${match}</span>`;
            });
            transcriptEl.classList.remove('live-transcript-paper');
            transcriptEl.innerHTML = formatted;
        }

        // Speaker Confirmation Bar
        if (session.unconfirmed_speakers && Object.keys(session.unconfirmed_speakers).length > 0) {
            const scBar = document.getElementById('speaker-confirmation-bar');
            const scTitle = document.getElementById('sc-title');
            const scList = document.getElementById('sc-list');
            
            const count = Object.keys(session.unconfirmed_speakers).length;
            scTitle.textContent = `${count} speaker name${count !== 1 ? 's' : ''} suggested by AI`;
            
            scList.innerHTML = Object.entries(session.unconfirmed_speakers).map(([oldName, suggestedName]) => `
                <div class="sc-item">
                    <span class="sc-item-label">${escapeHtml(oldName)}</span>
                    <input type="text" class="sc-input" data-speaker-id="${escapeAttr(oldName)}" value="${escapeAttr(suggestedName)}" />
                </div>
            `).join('');
            
            scBar.style.display = 'flex';
        } else {
            document.getElementById('speaker-confirmation-bar').style.display = 'none';
        }

        // Notes tab
        if (!state.currentTranscript) {
            document.getElementById('notes-content').innerHTML = '<em style="color: var(--am-muted);">Transcribe the audio first, then generate notes.</em>';
        } else if (!state.currentNotes) {
            genNotesBtn.style.display = 'inline-block';
            genNotesBtn.disabled = false;
            genNotesBtn.innerHTML = 'Generate Notes';
            document.getElementById('notes-content').innerHTML = '<em style="color: var(--am-muted);">Transcript ready. Click <strong>Generate Notes</strong> to create an AI summary.</em>';
        } else {
            document.getElementById('notes-content').innerHTML = renderMarkdown(state.currentNotes);
            copyBtn.style.display = 'inline-block';
            exportMdBtn.style.display = 'inline-block';
            exportTxtBtn.style.display = 'inline-block';
            if (regenNotesBtn) regenNotesBtn.style.display = 'inline-block';
            refineBtn.disabled = false;
            refineInput.disabled = false;
        }

        // Start live polling if active
        if (state.currentSessionId === state.liveSessionId) {
            startLivePolling();
        }

        // Set user note
        const noteInput = document.getElementById('user-note-input');
        if (noteInput) {
            noteInput.value = session.user_note || '';
            document.getElementById('user-note-status').textContent = '';
        }

        showView('detail');

    } catch (e) {
        console.error('Failed to load session detail:', e);
        showToast('Failed to load session');
    }
}

// ─── User Notes ───────────────────────────────────────

let _userNoteTimeout = null;
export function autoSaveUserNote() {
    const status = document.getElementById('user-note-status');
    status.textContent = 'Saving…';
    
    if (_userNoteTimeout) clearTimeout(_userNoteTimeout);
    
    _userNoteTimeout = setTimeout(async () => {
        if (!state.currentSessionId) return;
        const val = document.getElementById('user-note-input').value;
        try {
            await api.updateUserNote(state.currentSessionId, val);
            status.textContent = 'Saved';
            
            // Re-sync local cache
            const session = state.allSessions.find(s => s.id === state.currentSessionId);
            if (session) session.user_note = val;
            
            setTimeout(() => { if (status.textContent === 'Saved') status.textContent = ''; }, 2000);
        } catch (e) {
            console.error("Failed to save user note:", e);
            status.textContent = 'Error saving';
        }
    }, 600);
}


// ─── Session Delete ───────────────────────────────────

export function confirmDeleteSession() {
    document.getElementById('confirm-modal').style.display = 'flex';
}

export function closeConfirm() {
    document.getElementById('confirm-modal').style.display = 'none';
}

export async function executeDeleteSession() {
    closeConfirm();
    if (!state.currentSessionId) return;

    try {
        const data = await api.deleteSession(state.currentSessionId);
        if (data.success) {
            showToast('Session deleted');
            showView('sessions');
        } else {
            showToast(`Delete failed: ${data.error || 'Unknown error'}`);
        }
    } catch (e) {
        showToast('Failed to delete session');
        console.error(e);
    }
}

export async function updateMeetingType(meetingType) {
    if (!state.currentSessionId) return;

    try {
        await api.updateSession(state.currentSessionId, { meetingType });
        const session = state.allSessions.find(s => s.id === state.currentSessionId);
        if (session) {
            session.meeting_type = meetingType;
        }
        showToast(`Meeting type set to ${formatType(meetingType)}`);
    } catch (e) {
        showToast('Failed to update meeting type');
        console.error(e);
    }
}

export async function importMediaFile() {
    const btn = document.getElementById('import-file-btn');
    const original = btn ? btn.innerHTML : '';
    const importStatusEl = document.getElementById('sidebar-import-status');
    const importMsgEl = document.getElementById('sidebar-import-message');
    const importFillEl = document.getElementById('sidebar-import-progress-fill');
    let progressInterval = null;

    function updateProgressUI() {
        const progress = api.getImportProgress();
        if (progress.stage !== 'idle') {
            if (importStatusEl) importStatusEl.style.display = 'flex';
            const percent = progress.percent || 0;
            const message = progress.message || 'Processing...';
            if (importMsgEl) {
                importMsgEl.textContent = `${message} (${percent}%)`;
            }
            if (importFillEl) {
                importFillEl.style.width = `${percent}%`;
            }
        }
    }

    if (btn) {
        btn.disabled = true;
        btn.classList.add('loading');
    }

    try {
        if (importStatusEl) {
            importStatusEl.style.display = 'flex';
        }
        if (importMsgEl) {
            importMsgEl.textContent = 'Selecting file...';
        }
        if (importFillEl) {
            importFillEl.style.width = '5%';
        }

        // Start progress polling
        progressInterval = setInterval(updateProgressUI, 500);

        const result = await api.importFile();
        
        if (progressInterval) {
            clearInterval(progressInterval);
            progressInterval = null;
        }

        if (!result.success) {
            throw new Error(result.error || 'Import failed');
        }

        await loadSessions();
        if (result.sessionId) {
            await openSession(result.sessionId);
        }
        showToast('File imported and transcribed successfully');
    } catch (e) {
        if (progressInterval) {
            clearInterval(progressInterval);
            progressInterval = null;
        }
        
        const message = String(e?.message || e || 'Import failed');
        if (!message.includes('No file selected')) {
            showToast(message);
        }
        console.error('Import failed:', e);
    } finally {
        if (btn) {
            btn.disabled = false;
            btn.classList.remove('loading');
            btn.innerHTML = original;
        }
        // Show completion/error state briefly before hiding the progress bar
        if (importStatusEl && importMsgEl && importFillEl) {
            const finalProgress = api.getImportProgress();
            if (finalProgress.stage === 'complete') {
                importMsgEl.textContent = 'Import complete!';
                importFillEl.style.width = '100%';
                setTimeout(() => {
                    importStatusEl.style.display = 'none';
                    importFillEl.style.width = '0%';
                }, 2500);
            } else if (finalProgress.stage === 'error') {
                importMsgEl.textContent = finalProgress.message || 'Import failed';
                setTimeout(() => {
                    importStatusEl.style.display = 'none';
                    importFillEl.style.width = '0%';
                }, 3000);
            } else {
                importStatusEl.style.display = 'none';
            }
        }
    }
}

// ─── Label System ─────────────────────────────────────

export async function loadLabelFilters() {
    try {
        const labels = (await api.getAllLabels()) || [];
        const bar = document.getElementById('label-filter-bar');
        const pills = document.getElementById('label-filter-pills');

        // IMPORTANT BUG-FIX: Auto-clean stale active filters that no longer exist in the DB!
        // If a user was filtering by "meeting" and deleted the last "meeting" label,
        // it becomes orphaned in state causing 0 sessions to be returned globally.
        const validActive = state.activeFilterLabels.filter(l => labels.includes(l));
        if (validActive.length !== state.activeFilterLabels.length) {
            state.setActiveFilterLabels(validActive);
            setTimeout(() => applySidebarFilter(), 0); // Re-apply async to prevent deadlocks
        }

        if (labels.length === 0) {
            bar.style.display = 'none';
            return;
        }

        bar.style.display = 'flex';
        pills.innerHTML = labels.map(l => {
            const isActive = state.activeFilterLabels.includes(l);
            return `<span class="label-pill${isActive ? ' active' : ''}" onclick="window.__mindcap.toggleFilterLabel('${escapeAttr(l)}')">${escapeHtml(l)}</span>`;
        }).join('');

        document.getElementById('clear-filters-btn').style.display =
            state.activeFilterLabels.length > 0 ? 'inline-block' : 'none';
    } catch (e) {
        console.error('Failed to load label filters:', e);
    }
}

export function toggleFilterLabel(label) {
    const filters = [...state.activeFilterLabels];
    const idx = filters.indexOf(label);
    if (idx === -1) {
        filters.push(label);
    } else {
        filters.splice(idx, 1);
    }
    state.setActiveFilterLabels(filters);
    applySidebarFilter();
    loadLabelFilters();
}

export function clearLabelFilters() {
    state.setActiveFilterLabels([]);
    applySidebarFilter();
    loadLabelFilters();
}

function renderDetailLabels(labels) {
    const container = document.getElementById('detail-label-pills');
    container.innerHTML = labels.map(l =>
        `<span class="label-pill">${escapeHtml(l)} <span class="pill-remove" onclick="event.stopPropagation(); window.__mindcap.removeLabelFromSession('${escapeAttr(l)}')">✕</span></span>`
    ).join('');
}

export async function addLabelFromInput() {
    const input = document.getElementById('add-label-input');
    const label = input.value.trim();
    if (!label || !state.currentSessionId) return;

    try {
        const data = await api.addLabel(state.currentSessionId, label);
        if (data.success) {
            input.value = '';
            const detailData = await api.getSessionDetail(state.currentSessionId);
            renderDetailLabels(detailData.session?.labels || []);
            showToast(`Label "${label}" added`);
        }
    } catch (e) {
        showToast('Failed to add label');
        console.error(e);
    }
}

export async function removeLabelFromSession(label) {
    if (!state.currentSessionId) return;

    try {
        const data = await api.removeLabel(state.currentSessionId, label);
        if (data.success) {
            const detailData = await api.getSessionDetail(state.currentSessionId);
            renderDetailLabels(detailData.session?.labels || []);
            showToast(`Label "${label}" removed`);
        }
    } catch (e) {
        showToast('Failed to remove label');
        console.error(e);
    }
}

export async function confirmSpeakers() {
    if (!state.currentSessionId) return;
    const btn = document.querySelector('#speaker-confirmation-bar button');
    if (btn) btn.innerHTML = '<span class="spinner"></span> Saving...';
    
    const mapping = {};
    document.querySelectorAll('.sc-input').forEach(input => {
        const id = input.getAttribute('data-speaker-id');
        const val = input.value.trim();
        if (val) mapping[id] = val;
    });
    
    try {
        await api.invoke('confirm_speaker_labels', {
            id: state.currentSessionId,
            mapping: mapping
        });
        showToast('Speaker profile saved securely to Voice DNA');
        await openSession(state.currentSessionId, true);
    } catch(e) {
        showToast('Failed to save speakers');
        console.error(e);
        if (btn) btn.innerHTML = 'Confirm & Save to Voice DNA';
    }
}

export async function openSpeakerDropdown(event, element, speakerId) {
    if (event) {
        event.preventDefault();
        event.stopPropagation();
    }
    
    const dropdown = document.getElementById('speaker-dropdown');
    document.getElementById('sd-speaker-id').value = speakerId;
    
    const input = document.getElementById('sd-name-input');
    
    // Auto-pre-fill if AI discovered a name but the user hasn't confirmed it
    if (state.currentSessionDetail?.session?.unconfirmed_speakers?.[speakerId]) {
        input.value = state.currentSessionDetail.session.unconfirmed_speakers[speakerId];
    } else {
        input.value = '';
    }
    
    // Position dropdown near the click
    const rect = element.getBoundingClientRect();
    dropdown.style.top = `${rect.bottom + window.scrollY}px`;
    dropdown.style.left = `${rect.left + window.scrollX}px`;
    dropdown.style.display = 'flex';
    
    const suggestionsDiv = document.getElementById('sd-suggestions');
    suggestionsDiv.innerHTML = '<span class="sd-suggestion-pill" style="opacity: 0.5;">Loading Voice DNA...</span>';
    suggestionsDiv.style.display = 'flex';
    
    setTimeout(() => input.focus(), 50);

    try {
        let knownNames = [];
        try {
            knownNames = await api.invoke('get_known_speakers');
        } catch(e) { console.warn('No known speakers found'); }
        
        const heuristicNames = new Set();
        if (state.currentTranscript) {
            // Contextual extraction for conversational single names
            const singleNameRegex = /(?:I'm|I am|name is|me,)\s+([A-Z][a-z]{2,15})\b/g;
            let match;
            while ((match = singleNameRegex.exec(state.currentTranscript)) !== null) {
                heuristicNames.add(match[1].trim());
            }
            // Strict 2-word fallback
            const regex = /(?:^|[^A-Z][^a-z\s]|\s)\b([A-Z][a-z]{1,20}\s+[A-Z][a-z]{1,20})\b(?!\s+[A-Z])/g;
            const blacklist = new Set([
                'United States', 'United Kingdom', 'Middle East', 'European Union',
                'White House', 'Prime Minister', 'New York', 'Los Angeles',
                'Soviet Union', 'North America', 'South America', 'Supreme Court'
            ]);
            while ((match = regex.exec(state.currentTranscript)) !== null) {
                const nameStr = match[1].trim();
                if (!blacklist.has(nameStr)) heuristicNames.add(nameStr);
            }
        }
        
        // Remove known names from heuristic to avoid duplicates
        knownNames.forEach(kn => heuristicNames.delete(kn));
        
        let html = '';
        
        // Render Voice DNA names
        knownNames.slice(0, 8).forEach(n => {
            html += `<span class="sd-suggestion-pill voice-dna-pill" onclick="document.getElementById('sd-name-input').value='${n.replace(/'/g, "\\'")}';document.getElementById('sd-name-input').focus()">🧬 ${n.replace(/</g, "&lt;").replace(/>/g, "&gt;")}</span>`;
        });
        
        // Render Heuristic names
        Array.from(heuristicNames).slice(0, 10).forEach(n => {
            html += `<span class="sd-suggestion-pill" onclick="document.getElementById('sd-name-input').value='${n.replace(/'/g, "\\'")}';document.getElementById('sd-name-input').focus()">${n.replace(/</g, "&lt;").replace(/>/g, "&gt;")}</span>`;
        });
        
        if (html) {
            suggestionsDiv.innerHTML = html;
            suggestionsDiv.style.display = 'flex';
        } else {
            suggestionsDiv.style.display = 'none';
        }
    } catch (e) {
        suggestionsDiv.style.display = 'none';
    }
}

export function closeSpeakerDropdown() {
    document.getElementById('speaker-dropdown').style.display = 'none';
}

export async function saveSpeakerDropdown() {
    const speakerId = document.getElementById('sd-speaker-id').value;
    const newName = document.getElementById('sd-name-input').value.trim();
    if (!newName) {
        closeSpeakerDropdown();
        return;
    }
    
    const mapping = { [speakerId]: newName };
    closeSpeakerDropdown();
    
    try {
        await api.invoke('confirm_speaker_labels', {
            id: state.currentSessionId,
            mapping: mapping
        });
        showToast(`${newName} saved securely to Voice DNA`);
        await openSession(state.currentSessionId, true);
    } catch(e) {
        showToast('Failed to save speaker');
        console.error(e);
    }
}

// Close dropdown if clicking outside
document.addEventListener('click', (e) => {
    const dropdown = document.getElementById('speaker-dropdown');
    if (dropdown && dropdown.style.display !== 'none') {
        if (!dropdown.contains(e.target) && !e.target.closest('.speaker-inline-btn')) {
            closeSpeakerDropdown();
        }
    }
});
