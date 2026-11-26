/* ═══════════════════════════════════════════════════════
   MINDCAP — People & Relationship Intelligence
   Grid view, person detail, action item toggles.
   ═══════════════════════════════════════════════════════ */

import * as api from './api.js';

// ── People Grid ─────────────────────────────────────

export async function loadPeople() {
    const grid = document.getElementById('people-grid');
    if (!grid) return;

    grid.innerHTML = '<div class="ob-spinner" style="margin: 2rem auto;"></div>';

    try {
        const people = await api.getPeople();

        if (!people || people.length === 0) {
            grid.innerHTML = `
                <div class="people-empty">
                    <svg class="icon" width="48" height="48" viewBox="0 0 24 24" fill="none" stroke="var(--am-muted)" stroke-width="1" stroke-linecap="round" stroke-linejoin="round" style="opacity: 0.4; margin-bottom: 1rem;">
                        <path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/>
                        <path d="M23 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/>
                    </svg>
                    <p style="color: var(--am-muted); font-family: var(--font-serif); font-style: italic;">
                        No contacts extracted yet.
                    </p>
                    <p style="color: var(--am-text-subtle); font-size: 0.8rem; max-width: 360px; margin: 0.5rem auto 0;">
                        Generate notes from a session, then use "Extract Entities" to automatically populate your relationship graph.
                    </p>
                </div>`;
            return;
        }

        grid.innerHTML = people.map(person => {
            const initials = person.name.split(' ').map(w => w[0]).join('').toUpperCase().slice(0, 2);
            const lastSeen = person.last_seen ? relativeTime(person.last_seen) : 'Unknown';
            const heatClass = getHeatClass(person.last_seen);

            return `
            <div class="person-card ${heatClass}" onclick="showPersonDetail('${escapeHtml(person.name)}')">
                <div class="person-card-header">
                    <div class="person-avatar">${initials}</div>
                    <div class="person-info">
                        <div class="person-name">${escapeHtml(person.name)}</div>
                        <div class="person-meta">${lastSeen}</div>
                    </div>
                </div>
                <div class="person-stats">
                    <div class="person-stat">
                        <span class="person-stat-value">${person.meeting_count}</span>
                        <span class="person-stat-label">meetings</span>
                    </div>
                    <div class="person-stat">
                        <span class="person-stat-value">${person.open_action_items_count}</span>
                        <span class="person-stat-label">open items</span>
                    </div>
                </div>
            </div>`;
        }).join('');

    } catch (e) {
        console.error('Failed to load people:', e);
        grid.innerHTML = `<p style="color: var(--am-danger);">Failed to load contacts: ${e}</p>`;
    }
}

// ── Person Detail ────────────────────────────────────

export async function showPersonDetail(name) {
    // Hide the people grid, show the detail view
    const peopleView = document.getElementById('view-people');
    const detailView = document.getElementById('view-person-detail');
    if (!peopleView || !detailView) return;

    // Switch views manually (since person-detail is a sub-view, not a nav tab)
    document.querySelectorAll('.view').forEach(v => v.classList.remove('active'));
    detailView.classList.add('active');
    detailView.style.display = '';

    const nameEl = document.getElementById('person-detail-name');
    const metaEl = document.getElementById('person-detail-meta');
    const actionsEl = document.getElementById('person-action-items');
    const sessionsEl = document.getElementById('person-sessions');
    const notesInput = document.getElementById('person-notes-input');

    if (nameEl) nameEl.textContent = name;
    if (metaEl) metaEl.textContent = 'Loading...';
    if (actionsEl) actionsEl.innerHTML = '<div class="ob-spinner" style="width:16px;height:16px;"></div>';
    if (sessionsEl) sessionsEl.innerHTML = '';

    try {
        const detail = await api.getPersonDetail(name);
        if (!detail) {
            if (metaEl) metaEl.textContent = 'Person not found';
            return;
        }

        // Store person_id for saving notes
        detailView.dataset.personId = detail.id;

        const firstSeen = detail.first_seen ? new Date(detail.first_seen).toLocaleDateString() : '—';
        const lastSeen = detail.last_seen ? new Date(detail.last_seen).toLocaleDateString() : '—';
        if (metaEl) metaEl.textContent = `First seen: ${firstSeen}  ·  Last seen: ${lastSeen}`;

        if (notesInput) notesInput.value = detail.notes || '';

        // Render action items
        if (actionsEl) {
            if (!detail.action_items || detail.action_items.length === 0) {
                actionsEl.innerHTML = '<p class="people-empty-hint">No action items tracked yet.</p>';
            } else {
                actionsEl.innerHTML = detail.action_items.map(item => {
                    const checked = item.status === 'done' ? 'checked' : '';
                    const doneClass = item.status === 'done' ? 'action-item-done' : '';
                    const dueText = item.due_date ? `<span class="action-due">Due: ${item.due_date}</span>` : '';

                    return `
                    <label class="action-item ${doneClass}">
                        <input type="checkbox" ${checked} onchange="toggleActionItem(${item.id}, this.checked)">
                        <span class="action-text">${escapeHtml(item.text)}</span>
                        ${dueText}
                    </label>`;
                }).join('');
            }
        }

        // Render shared sessions
        if (sessionsEl) {
            if (!detail.sessions || detail.sessions.length === 0) {
                sessionsEl.innerHTML = '<p class="people-empty-hint">No shared sessions found.</p>';
            } else {
                sessionsEl.innerHTML = detail.sessions.map(s => {
                    const date = new Date(s.date).toLocaleDateString();
                    return `
                    <div class="person-session-card" onclick="openSession('${s.id}')">
                        <div class="person-session-title">${escapeHtml(s.title || 'Untitled Session')}</div>
                        <div class="person-session-date">${date}</div>
                    </div>`;
                }).join('');
            }
        }

    } catch (e) {
        console.error('Failed to load person detail:', e);
        if (metaEl) metaEl.textContent = `Error: ${e}`;
    }
}

// ── Action Item Toggle ───────────────────────────────

export async function toggleActionItem(itemId, isDone) {
    const status = isDone ? 'done' : 'open';
    const result = await api.updateActionItemStatus(itemId, status);
    if (!result.success) {
        console.error('Failed to update action item:', result.error);
    }
}

// ── Save Person Notes ────────────────────────────────

export async function savePersonNotes() {
    const detailView = document.getElementById('view-person-detail');
    const notesInput = document.getElementById('person-notes-input');
    if (!detailView || !notesInput) return;

    const personId = parseInt(detailView.dataset.personId, 10);
    if (isNaN(personId)) return;

    const result = await api.updatePersonNotes(personId, notesInput.value);
    if (result.success) {
        const { showToast } = await import('./utils.js');
        showToast('Notes saved');
    } else {
        console.error('Failed to save person notes:', result.error);
    }
}

// ── Utilities ─────────────────────────────────────────

function escapeHtml(str) {
    return str.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
}

function relativeTime(isoDate) {
    if (!isoDate) return 'Unknown';
    const now = Date.now();
    const then = new Date(isoDate).getTime();
    const diffMs = now - then;
    const diffDays = Math.floor(diffMs / (1000 * 60 * 60 * 24));

    if (diffDays === 0) return 'Today';
    if (diffDays === 1) return 'Yesterday';
    if (diffDays < 7) return `${diffDays} days ago`;
    if (diffDays < 30) return `${Math.floor(diffDays / 7)} weeks ago`;
    if (diffDays < 365) return `${Math.floor(diffDays / 30)} months ago`;
    return `${Math.floor(diffDays / 365)} years ago`;
}

function getHeatClass(lastSeen) {
    if (!lastSeen) return 'heat-cold';
    const diffDays = Math.floor((Date.now() - new Date(lastSeen).getTime()) / (1000 * 60 * 60 * 24));
    if (diffDays <= 7) return 'heat-recent';
    if (diffDays <= 30) return 'heat-warm';
    return 'heat-cold';
}

// ── Global Scope Exposure ─────────────────────────────
window.showPersonDetail = showPersonDetail;
window.toggleActionItem = toggleActionItem;
window.savePersonNotes = savePersonNotes;
