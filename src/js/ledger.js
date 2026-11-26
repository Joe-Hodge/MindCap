/* MindCap Activity Hub: context timeline, search, and local assistant entry points. */

import {
    captureLedgerNow as captureLedgerNowApi,
    getLedgerStatus,
    getLedgerTimeline,
    searchGlobal,
    searchSemantic,
    setLedgerEnabled,
} from './api.js';
import { showToast } from './utils.js';
import {
    buildActivityStats,
    buildLedgerGroups,
    buildSuggestedPrompts,
} from './ledger-view-model.js';

let ledgerEnabled = false;
let lastEvents = [];

function escapeHtml(str) {
    if (!str) return '';
    return String(str)
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;')
        .replace(/'/g, '&#39;');
}

function setBusy(isBusy, label = 'Refresh') {
    const btn = document.getElementById('ledger-capture-btn');
    if (!btn) return;
    btn.disabled = isBusy;
    btn.querySelector('span').textContent = isBusy ? 'Capturing...' : label;
}

function renderStatus() {
    const status = document.getElementById('ledger-status-pill');
    const toggle = document.getElementById('ledger-enable-toggle');
    if (toggle) toggle.checked = ledgerEnabled;
    if (!status) return;

    status.classList.toggle('is-on', ledgerEnabled);
    status.classList.toggle('is-off', !ledgerEnabled);
    status.innerHTML = `
        <span class="activity-status-dot"></span>
        ${ledgerEnabled ? 'Screen Context On' : 'Screen Context Off'}
    `;
}

function renderStats(events) {
    const container = document.getElementById('activity-stats-container');
    if (!container) return;

    const groups = buildLedgerGroups(events);
    const stats = buildActivityStats(events, groups);
    container.style.display = 'grid';
    container.innerHTML = `
        <div class="activity-stat-card">
            <span class="activity-stat-label">Captures</span>
            <strong class="activity-stat-value">${stats.captures}</strong>
        </div>
        <div class="activity-stat-card">
            <span class="activity-stat-label">Apps</span>
            <strong class="activity-stat-value">${stats.apps}</strong>
        </div>
        <div class="activity-stat-card">
            <span class="activity-stat-label">Focus shifts</span>
            <strong class="activity-stat-value">${stats.focusShifts}</strong>
        </div>
        <div class="activity-stat-card">
            <span class="activity-stat-label">Latest</span>
            <strong class="activity-stat-value small">${escapeHtml(stats.latestApp)}</strong>
        </div>
    `;
}

function renderPromptChips(events) {
    const container = document.getElementById('ledger-prompt-chips');
    if (!container) return;

    const prompts = buildSuggestedPrompts(events);
    container.innerHTML = prompts.map(prompt => `
        <button class="activity-prompt-chip" type="button" onclick="window.__mindcap.askActivityPrompt('${escapeHtml(prompt)}')">
            ${escapeHtml(prompt)}
        </button>
    `).join('');
}

function renderEmptyState(message) {
    const container = document.getElementById('ledger-timeline-container');
    if (!container) return;

    container.innerHTML = `
        <div class="activity-empty-panel">
            <div class="activity-empty-icon">
                <svg class="icon" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="14" x="3" y="4" rx="2"/><path d="M8 21h8"/><path d="M12 18v3"/></svg>
            </div>
            <h3>No context captured yet</h3>
            <p>${escapeHtml(message)}</p>
        </div>
    `;
}

async function refreshLedgerStatus() {
    const status = await getLedgerStatus();
    ledgerEnabled = Boolean(status?.enabled);
    renderStatus();
    return status;
}

function renderTimeline(events) {
    const container = document.getElementById('ledger-timeline-container');
    if (!container) return;

    const groups = buildLedgerGroups(events);
    if (groups.length === 0) {
        renderEmptyState(ledgerEnabled
            ? 'Open a work window and press Capture now, or leave Screen Context enabled while you work.'
            : 'Turn on Screen Context to let MindCap capture local window text for recall.');
        return;
    }

    container.innerHTML = groups.map(group => {
        const timeRange = group.startTime === group.endTime ? group.startTime : `${group.startTime} - ${group.endTime}`;
        const tokenHtml = group.tokens.length
            ? `<div class="timeline-tokens">${group.tokens.map(token => `<span class="timeline-token">${escapeHtml(token)}</span>`).join('')}</div>`
            : '<p class="timeline-muted">Text was captured, but there were no concise UI tokens to preview.</p>';

        return `
            <article class="timeline-entry activity-card">
                <div class="timeline-rail">
                    <span class="timeline-dot"></span>
                    <span class="timeline-line"></span>
                </div>
                <div class="timeline-content">
                    <div class="timeline-entry-top">
                        <div>
                            <h3 class="timeline-title">${escapeHtml(group.title)}</h3>
                            <div class="timeline-exe">${escapeHtml(group.exe)} · ${group.captureCount} captures</div>
                        </div>
                        <time class="timeline-time">${timeRange}</time>
                    </div>
                    ${tokenHtml}
                </div>
            </article>
        `;
    }).join('');
}

export async function loadLedgerTimeline(options = {}) {
    const input = document.getElementById('ledger-date-picker');
    if (!input) return;

    if (!input.value) {
        input.value = new Date().toISOString().split('T')[0];
    }

    const container = document.getElementById('ledger-timeline-container');
    if (container) {
        container.innerHTML = `
            <div class="activity-loading">
                <div class="ob-spinner"></div>
                <span>${options.capture ? 'Capturing active context...' : 'Loading activity...'}</span>
            </div>
        `;
    }

    try {
        await refreshLedgerStatus();

        const events = await getLedgerTimeline(input.value);
        lastEvents = Array.isArray(events) ? events : [];
        renderStats(lastEvents);
        renderPromptChips(lastEvents);
        renderTimeline(lastEvents);
    } catch (e) {
        console.error('Activity timeline failed:', e);
        renderEmptyState(`MindCap could not read the local activity store: ${e?.message || e}`);
    } finally {
        setBusy(false, 'Capture now');
    }
}

export async function captureLedgerNow() {
    setBusy(true);

    if (!ledgerEnabled) {
        const res = await setLedgerEnabled(true);
        if (!res.success) {
            showToast(`Could not enable Screen Context: ${res.error}`);
            setBusy(false, 'Capture now');
            return;
        }
        ledgerEnabled = true;
        renderStatus();
        const settingsToggle = document.getElementById('set-ledger-enabled');
        if (settingsToggle) settingsToggle.checked = true;
    }

    const capture = await captureLedgerNowApi();
    if (!capture.success) {
        showToast(`Could not capture context: ${capture.error}`);
        setBusy(false, 'Capture now');
        return;
    }

    await loadLedgerTimeline({ capture: true });
    showToast(capture.entry ? 'Activity refreshed from local context.' : 'No foreground text was available to capture.');
}

export async function toggleLedgerFromActivity() {
    const toggle = document.getElementById('ledger-enable-toggle');
    const enabled = Boolean(toggle?.checked);
    const res = await setLedgerEnabled(enabled);
    if (!res.success) {
        showToast(`Could not update Screen Context: ${res.error}`);
        if (toggle) toggle.checked = ledgerEnabled;
        return;
    }

    ledgerEnabled = enabled;
    renderStatus();
    const settingsToggle = document.getElementById('set-ledger-enabled');
    if (settingsToggle) settingsToggle.checked = enabled;
    showToast(enabled ? 'Screen Context enabled' : 'Screen Context paused');
    await loadLedgerTimeline();
}

export async function runLedgerSearch() {
    const input = document.getElementById('ledger-search-input');
    if (!input || !input.value.trim()) {
        loadLedgerTimeline();
        return;
    }

    const query = input.value.trim();
    const container = document.getElementById('ledger-timeline-container');
    const statsContainer = document.getElementById('activity-stats-container');
    if (statsContainer) statsContainer.style.display = 'none';
    if (!container) return;

    container.innerHTML = `
        <div class="activity-loading">
            <div class="ob-spinner"></div>
            <span>Searching local memory...</span>
        </div>
    `;

    try {
        const [ftsResults, semanticResults] = await Promise.all([
            searchGlobal(query),
            searchSemantic(query),
        ]);

        const seen = new Set();
        const allResults = [];
        [...semanticResults, ...ftsResults].forEach(result => {
            const key = `${result.source_type}:${result.id}`;
            if (!seen.has(key)) {
                seen.add(key);
                allResults.push(result);
            }
        });

        if (allResults.length === 0) {
            container.innerHTML = `
                <div class="activity-empty-panel">
                    <h3>No matching memory</h3>
                    <p>Try a person, project, decision, app name, or phrase from a meeting.</p>
                </div>
            `;
            return;
        }

        container.innerHTML = formatSearchResults(allResults);
    } catch (e) {
        console.error('Ledger search failed', e);
        container.innerHTML = `<p class="activity-error">Search failed: ${escapeHtml(e.toString())}</p>`;
    }
}

function formatSearchResults(results) {
    const cards = results.map(match => {
        const similarity = match.distance != null ? `${((1.0 - match.distance) * 100).toFixed(0)}%` : 'Text';
        const typeLabel = match.source_type === 'session' ? 'Meeting' : 'Screen';
        const title = match.title || (match.source_type === 'session' ? 'Untitled meeting' : 'Screen context');
        const snippetText = escapeHtml(match.snippet || title);
        const onclick = match.source_type === 'session' ? `onclick="openSession('${escapeHtml(match.id)}')"` : '';

        return `
            <button class="search-result-card activity-card" type="button" ${onclick}>
                <div class="search-result-header">
                    <span class="search-result-type">${typeLabel}</span>
                    <span class="search-result-score">${similarity}</span>
                </div>
                <div class="search-result-text">${snippetText}</div>
            </button>
        `;
    }).join('');

    return `
        <div class="activity-results-header">
            <h3>Local memory results</h3>
            <span>${results.length} matches</span>
        </div>
        <div class="activity-results-list">${cards}</div>
    `;
}

export function askActivityPrompt(prompt) {
    const chatInput = document.getElementById('chat-input');
    const dockedInput = document.getElementById('chat-input-docked');
    const target = dockedInput && document.getElementById('chat-container')?.classList.contains('is-chatting')
        ? dockedInput
        : chatInput;

    window.showView?.('chat');
    requestAnimationFrame(() => {
        const input = target || document.getElementById('chat-input');
        if (!input) return;
        input.value = prompt;
        input.focus();
    });
}

export function hydrateActivityShell() {
    renderStatus();
    renderStats(lastEvents);
    renderPromptChips(lastEvents);
}
