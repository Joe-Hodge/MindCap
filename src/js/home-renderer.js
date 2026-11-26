import {
    buildDayIndex,
    buildPromptSuggestions,
    getDayPlan,
    addTimeBlock,
    removeTimeBlock,
    updateTimeBlock,
} from './home-view-model.js';
import { escapeHtml, formatDuration } from './utils.js';

// ── Session color dots (matches the mockup's colored bullets) ──
const SESSION_COLORS = ['#96372D', '#D8AA2E', '#415F4B', '#384C66', '#A45F32'];

function sessionDotColor(index) {
    return SESSION_COLORS[index % SESSION_COLORS.length];
}

function meetingTypeLabel(type) {
    if (!type || type === 'general') return '#general';
    return `#${type}`;
}

// ── Lucide-style inline SVG icons ──
const ICON_MONITOR = '<svg class="icon icon-xs" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8"/><path d="M12 17v4"/></svg>';

export function renderHomeDateRail({ date, snapshot, ledgerStatus, onSelectDate }) {
    const container = document.getElementById('calendar-rolodex');
    const list = document.querySelector('.home-rail-list');
    if (!container || !list) return;

    const addDays = (dStr, days) => {
        const d = new Date(dStr + 'T12:00:00');
        d.setDate(d.getDate() + days);
        return d.toISOString().split('T')[0];
    };
    const getTodayStr = () => new Date().toLocaleDateString('en-CA');

    const baseDate = new Date(`${date}T12:00:00`);
    const weekday = baseDate.toLocaleDateString('en-GB', { weekday: 'long' }).toUpperCase();
    const dayNum = baseDate.getDate();
    const monthYear = baseDate.toLocaleDateString('en-GB', { month: 'short', year: 'numeric' }).toUpperCase();

    const prevDate = addDays(date, -1);
    const nextDate = addDays(date, 1);
    const todayStr = getTodayStr();

    const blocks = getDayPlan(date);
    const sorted = [...blocks].sort((a,b) => a.startHour - b.startHour);
    let snapshotHtml = '<div class="home-mini-planner-empty">No blocks scheduled</div>';
    if (sorted.length > 0) {
        snapshotHtml = `<div class="home-mini-planner">
            ${sorted.map(b => {
                const colors = BLOCK_COLOR_MAP[b.color] || BLOCK_COLOR_MAP.forest;
                return `
                    <div class="mini-planner-row" title="${formatHour(b.startHour)} – ${escapeHtml(b.label)}">
                        <div class="mini-planner-dot" style="background:${colors.dot}"></div>
                        <span class="mini-planner-time">${formatHour(b.startHour)}</span>
                        <span class="mini-planner-label">${escapeHtml(b.label)}</span>
                    </div>
                `;
            }).join('')}
        </div>`;
    }

    const ICON_CHEVRON_LEFT = `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"/></svg>`;
    const ICON_CHEVRON_RIGHT = `<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>`;

    container.innerHTML = `
        <div class="home-day-index-title">
            <span></span>
            <strong>Day Index</strong>
            <span></span>
        </div>
        <div class="home-day-stack">
            <article class="home-day-card home-day-active">
                <div class="home-day-nav">
                    <button class="home-nav-btn" data-date="${prevDate}" title="Previous day">${ICON_CHEVRON_LEFT}</button>
                    <button class="home-nav-today" data-date="${todayStr}">TODAY</button>
                    <button class="home-nav-btn" data-date="${nextDate}" title="Next day">${ICON_CHEVRON_RIGHT}</button>
                </div>
                <span>${weekday}</span>
                <strong>${dayNum}</strong>
                <small>${monthYear}</small>
                
                <div class="home-day-snapshot">
                    ${snapshotHtml}
                </div>
            </article>
        </div>
    `;

    container.querySelectorAll('[data-date]').forEach(button => {
        button.addEventListener('click', () => onSelectDate(button.dataset.date));
    });

    renderHomeRailList({ list, snapshot, ledgerStatus });
}

function renderHomeRailList({ list, snapshot, ledgerStatus }) {
    const isToday = snapshot.date === new Date().toLocaleDateString('en-CA');
    const dateLabel = isToday ? "Today's context" : "Day context";

    const feed = [];
    (snapshot.daySessions || []).forEach(session => {
        feed.push({ type: 'session', data: session, ts: session.date || session.created_at || '' });
    });
    (snapshot.dayCaptures || []).forEach(capture => {
        feed.push({ type: 'capture', data: capture, ts: capture.timestamp || '' });
    });
    
    feed.sort((a, b) => b.ts.localeCompare(a.ts));
    
    const feedItems = feed.slice(0, 10).map((item, i) => {
        if (item.type === 'session') {
            const session = item.data;
            const title = escapeHtml(session.title || 'Untitled Recording');
            const dur = formatDuration(session.duration || session.duration_seconds || 0);
            const mType = meetingTypeLabel(session.meeting_type);
            const dotColor = sessionDotColor(i);
            return `
                <button class="home-rail-item" data-session-id="${escapeHtml(String(session.id || ''))}">
                    <span class="home-rail-dot" style="background:${dotColor}"></span>
                    <div class="home-rail-item-body">
                        <strong>${title}</strong>
                        <small>${dur} · ${escapeHtml(mType)}</small>
                    </div>
                </button>
            `;
        } else {
            const capture = item.data;
            const app = escapeHtml(capture.app_exe || 'Screen Context');
            const title = escapeHtml(capture.window_title || app);
            const time = escapeHtml(capture.time || '');
            return `
                <div class="home-rail-item" style="cursor: default;">
                    <span class="home-rail-dot" style="background: var(--am-forest);"></span>
                    <div class="home-rail-item-body">
                        <strong>${title}</strong>
                        <small>${time} · ${app}</small>
                    </div>
                </div>
            `;
        }
    }).join('');

    const viewAllLink = feed.length > 0
        ? '<button class="home-rail-viewall" data-view-all>View all sessions →</button>'
        : '';

    list.innerHTML = `
        <div class="home-rail-section">
            <div class="home-kicker">${dateLabel}</div>
            <div class="home-rail-stack">${feedItems || '<div class="home-rail-empty"><strong>No context</strong><small>Nothing recorded on this date.</small></div>'}</div>
            ${viewAllLink}
        </div>
    `;

    // Wire "View all sessions →"
    const viewAllBtn = typeof list.querySelector === 'function'
        ? list.querySelector('[data-view-all]')
        : null;
    if (viewAllBtn) {
        viewAllBtn.addEventListener('click', () => {
            if (window.showView) window.showView('sessions');
        });
    }

    // Wire session clicks
    const sessionButtons = typeof list.querySelectorAll === 'function'
        ? list.querySelectorAll('[data-session-id]')
        : [];
    sessionButtons.forEach(btn => {
        btn.addEventListener('click', () => {
            const id = btn.dataset.sessionId;
            if (id && window.__mindcap?.openSession) window.__mindcap.openSession(id);
        });
    });
}

export function renderHomeBrief(brief) {
    const container = document.getElementById('home-brief');
    if (!container || !brief) return;
    container.innerHTML = `
        <section class="home-brief-card">
            <div class="home-brief-main">
                <div class="home-kicker">Today brief</div>
                <h2>${escapeHtml(brief.headline)}</h2>
                <p>${escapeHtml(brief.detail)}</p>
                <small>${escapeHtml(brief.metadata || '')}</small>
            </div>
            <div class="home-brief-ornament" aria-hidden="true">
                <svg width="110" height="130" viewBox="0 0 110 130" fill="none" xmlns="http://www.w3.org/2000/svg">
                    <!-- Charcoal-sketch tree: organic, hand-drawn feel -->
                    <g stroke="var(--am-text)" stroke-linecap="round" fill="none" opacity="0.12">
                        <!-- Trunk -->
                        <path d="M55 128 C55 110, 54 100, 55 85" stroke-width="2.5"/>
                        <path d="M55 85 C54 78, 55 72, 55 65" stroke-width="2"/>
                        <!-- Main branches -->
                        <path d="M55 80 C48 74, 38 70, 28 62" stroke-width="1.8"/>
                        <path d="M55 80 C62 73, 72 68, 82 60" stroke-width="1.8"/>
                        <path d="M55 72 C50 66, 42 60, 32 52" stroke-width="1.4"/>
                        <path d="M55 72 C60 65, 68 58, 78 50" stroke-width="1.4"/>
                        <path d="M55 65 C52 58, 46 52, 38 44" stroke-width="1.2"/>
                        <path d="M55 65 C58 57, 64 50, 72 42" stroke-width="1.2"/>
                        <!-- Upper branches -->
                        <path d="M55 58 C53 50, 48 42, 42 34" stroke-width="1"/>
                        <path d="M55 58 C57 49, 62 40, 68 32" stroke-width="1"/>
                        <path d="M55 50 C54 44, 50 36, 46 28" stroke-width="0.8"/>
                        <path d="M55 50 C56 43, 60 34, 64 26" stroke-width="0.8"/>
                        <!-- Crown wisps -->
                        <path d="M55 42 C54 36, 52 28, 50 20" stroke-width="0.6"/>
                        <path d="M55 42 C56 35, 58 26, 60 18" stroke-width="0.6"/>
                        <path d="M55 36 C55 28, 55 20, 55 12" stroke-width="0.5"/>
                        <!-- Secondary twigs -->
                        <path d="M28 62 C24 58, 20 56, 16 52" stroke-width="0.8"/>
                        <path d="M82 60 C86 56, 90 54, 94 50" stroke-width="0.8"/>
                        <path d="M32 52 C28 48, 22 46, 18 42" stroke-width="0.6"/>
                        <path d="M78 50 C82 46, 88 44, 92 40" stroke-width="0.6"/>
                        <path d="M38 44 C34 40, 28 38, 24 34" stroke-width="0.5"/>
                        <path d="M72 42 C76 38, 82 36, 86 32" stroke-width="0.5"/>
                        <!-- Roots -->
                        <path d="M55 128 C52 130, 46 130, 42 128" stroke-width="1"/>
                        <path d="M55 128 C58 130, 64 130, 68 128" stroke-width="1"/>
                    </g>
                </svg>
            </div>
            <button type="button" class="home-brief-ask">${escapeHtml(brief.ask)}</button>
        </section>
    `;
}

export function renderPromptChips({ sessions, captures, onPrompt }) {
    const container = document.getElementById('home-prompt-chips');
    if (!container) return;
    const prompts = buildPromptSuggestions({ sessions, captures }).slice(0, 2);
    container.innerHTML = prompts.map((prompt, index) => `
        <button type="button" class="home-prompt-chip" data-prompt-index="${index}">${escapeHtml(prompt)}</button>
    `).join('');
    container.querySelectorAll('[data-prompt-index]').forEach(button => {
        button.addEventListener('click', () => onPrompt(prompts[Number(button.dataset.promptIndex)]));
    });
}

export function renderFocusSignals(cards, ledgerStatus) {
    const feed = document.getElementById('home-context-feed');
    if (!feed) return;
    if (!cards.length) {
        const message = ledgerStatus.enabled
            ? 'MindCap is listening but has not captured screen text today. Context will appear here as you work.'
            : 'Turn on Screen Context in Activity to start capturing what you see throughout the day.';
        feed.innerHTML = `
            <div class="home-context-empty">
                <div class="home-context-empty-icon">
                    <svg width="32" height="32" viewBox="0 0 24 24" fill="none" stroke="var(--am-muted)" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round">
                        <rect x="2" y="3" width="20" height="14" rx="2"/>
                        <path d="M8 21h8"/><path d="M12 17v4"/>
                    </svg>
                </div>
                <strong>No focus signals yet</strong>
                <small>${message}</small>
            </div>
        `;
        return;
    }
    feed.innerHTML = cards.slice(0, 4).map((card, index) => `
        <article class="home-focus-card">
            <button type="button" class="home-day-star" title="Pin signal">☆</button>
            <div class="home-capture-topline">
                <strong>${escapeHtml(card.memoryTitle || card.title || 'Untitled window')}</strong>
                <time>${escapeHtml(card.startTime && card.endTime && card.startTime !== card.endTime ? `${card.startTime}–${card.endTime}` : card.endTime || '')}</time>
            </div>
            <div class="home-focus-meta">
                <span class="home-focus-app">${ICON_MONITOR} ${escapeHtml(card.app || 'Unknown app')}</span>
                <span>${card.captureCount} captures</span>
            </div>
            <p>${escapeHtml(card.summary || 'Captured local context')}</p>
            <div class="home-capture-tokens">${card.tokens.slice(0, 4).map(token => `<span>${escapeHtml(token)}</span>`).join('')}</div>
        </article>
    `).join('');
}

// ── Day Planner ──

const PLANNER_HOURS = [];
for (let i = 6; i <= 21; i += 0.25) PLANNER_HOURS.push(i);
const BLOCK_COLORS_LIST = ['forest', 'gold', 'indigo', 'crimson', 'amber'];
const BLOCK_COLOR_MAP = {
    forest:  { bg: 'rgba(65,95,75,0.12)',  border: 'var(--am-forest)',  text: 'var(--am-forest)',  dot: '#415F4B' },
    gold:    { bg: 'rgba(216,170,46,0.12)', border: 'var(--am-gold)',    text: '#7a5c10',           dot: '#D8AA2E' },
    indigo:  { bg: 'rgba(56,76,102,0.12)',  border: 'var(--am-indigo)',  text: 'var(--am-indigo)',  dot: '#384C66' },
    crimson: { bg: 'rgba(150,55,45,0.12)',  border: '#96372D',           text: '#96372D',           dot: '#96372D' },
    amber:   { bg: 'rgba(164,95,50,0.12)',  border: '#A45F32',           text: '#A45F32',           dot: '#A45F32' },
};

const DURATION_OPTIONS = [
    { value: 0.25, label: '15m' },
    { value: 0.5,  label: '30m' },
    { value: 0.75, label: '45m' },
    { value: 1,    label: '1h' },
    { value: 1.5,  label: '1.5h' },
    { value: 2,    label: '2h' },
    { value: 3,    label: '3h' },
];

function formatHour(h) {
    const hours = Math.floor(h);
    const mins = (h - hours) * 60;
    return `${String(hours).padStart(2, '0')}:${String(mins).padStart(2, '0')}`;
}

// Track which slot has the creation form open
let _plannerCreatingAtHour = null;
let _draggedBlockId = null;

export function renderDayPlanner(date, onRefresh) {
    const container = document.getElementById('home-day-planner');
    if (!container) return;

    const blocks = getDayPlan(date);
    const occupiedHours = new Set();
    blocks.forEach(b => {
        const endH = b.startHour + b.durationHours;
        for (let h = b.startHour; h < endH - 0.01; h += 0.25) {
            occupiedHours.add(h);
        }
    });

    const rowsHtml = PLANNER_HOURS.map(hour => {
        // If this slot has the creation form open
        if (_plannerCreatingAtHour === hour) {
            return buildCreationFormHtml(hour);
        }

        const block = blocks.find(b => b.startHour === hour);
        if (block) {
            const colors = BLOCK_COLOR_MAP[block.color] || BLOCK_COLOR_MAP.forest;
            const spanRows = Math.round(block.durationHours / 0.25);
            
            const colorDotsHtml = BLOCK_COLORS_LIST.map(c => 
                `<button type="button" class="planner-swap-color" data-swap-id="${block.id}" data-color="${c}" style="background:${BLOCK_COLOR_MAP[c].dot}" title="${c}"></button>`
            ).join('');

            return `
                <div class="planner-row planner-row-block" style="grid-row: span ${spanRows}" data-drop-hour="${hour}">
                    <span class="planner-hour">${hour % 1 === 0 ? formatHour(hour) : ''}</span>
                    <div class="planner-block" draggable="true" style="background:${colors.bg};border-left-color:${colors.border};color:${colors.text}" data-block-id="${block.id}">
                        <span class="planner-block-label" data-edit-id="${block.id}" title="Click to rename">${escapeHtml(block.label)}</span>
                        <span class="planner-block-time">${formatHour(hour)} – ${formatHour(hour + block.durationHours)}</span>
                        <div class="planner-block-actions">
                            <div class="planner-block-colors">${colorDotsHtml}</div>
                            <button type="button" class="planner-block-remove" data-remove-id="${block.id}" title="Remove">\u00d7</button>
                        </div>
                    </div>
                </div>
            `;
        }
        if (occupiedHours.has(hour)) return '';
        return `
            <div class="planner-row ${hour % 1 !== 0 ? 'is-sub-slot' : ''}" data-drop-hour="${hour}">
                <span class="planner-hour">${hour % 1 === 0 ? formatHour(hour) : ''}</span>
                <button class="planner-slot" data-add-hour="${hour}" title="Add block at ${formatHour(hour)}">
                    <span class="planner-slot-plus">+</span>
                </button>
            </div>
        `;
    }).join('');

    container.innerHTML = `
        <div class="home-panel-header">
            <div class="home-kicker">Day planner</div>
        </div>
        <div class="planner-grid">
            ${rowsHtml}
        </div>
    `;

    wireSlotClicks(container, date, onRefresh);
    wireBlockActions(container, date, onRefresh);
    if (_plannerCreatingAtHour !== null) wireCreationForm(container, date, onRefresh);
}

function buildCreationFormHtml(hour) {
    const colorDots = BLOCK_COLORS_LIST.map((c, i) =>
        `<button type="button" class="planner-color-dot ${i === 0 ? 'is-active' : ''}" data-color="${c}" style="background:${BLOCK_COLOR_MAP[c].dot}" title="${c}"></button>`
    ).join('');

    const durationBtns = DURATION_OPTIONS.map((d, i) =>
        `<button type="button" class="planner-dur-btn ${i === 1 ? 'is-active' : ''}" data-dur="${d.value}">${d.label}</button>`
    ).join('');

    return `
        <div class="planner-row planner-row-create" style="grid-row: span 8">
            <span class="planner-hour">${hour % 1 === 0 ? formatHour(hour) : ''}</span>
            <div class="planner-create-form" data-create-hour="${hour}">
                <input type="text" class="planner-create-input" placeholder="What's this block for?" autofocus>
                <div class="planner-create-options">
                    <div class="planner-option-group">
                        <span class="planner-option-label">Duration</span>
                        <div class="planner-dur-row">${durationBtns}</div>
                    </div>
                    <div class="planner-option-group">
                        <span class="planner-option-label">Color</span>
                        <div class="planner-color-row">${colorDots}</div>
                    </div>
                </div>
                <div class="planner-create-actions">
                    <button type="button" class="planner-save-btn">Add block</button>
                    <button type="button" class="planner-cancel-btn">Cancel</button>
                </div>
            </div>
        </div>
    `;
}

function wireSlotClicks(container, date, onRefresh) {
    container.querySelectorAll('[data-add-hour]').forEach(btn => {
        btn.addEventListener('click', () => {
            _plannerCreatingAtHour = Number(btn.dataset.addHour);
            renderDayPlanner(date, onRefresh);
        });
    });

    // Drag and Drop (Drop Targets via Event Delegation)
    const grid = container.querySelector('.planner-grid');
    if (grid) {
        grid.addEventListener('dragenter', e => {
            e.preventDefault(); // Must prevent unconditionally
            const row = e.target.closest('[data-drop-hour]');
            if (row) row.classList.add('is-drag-over');
        });
        
        grid.addEventListener('dragover', e => {
            e.preventDefault(); // Must prevent unconditionally to enable drop zone
            if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
            
            const row = e.target.closest('[data-drop-hour]');
            if (row) row.classList.add('is-drag-over');
        });
        
        grid.addEventListener('dragleave', e => {
            const row = e.target.closest('[data-drop-hour]');
            if (row && !row.contains(e.relatedTarget)) {
                row.classList.remove('is-drag-over');
            }
        });
        
        grid.addEventListener('drop', e => {
            e.preventDefault(); // Prevent default browser handling
            const row = e.target.closest('[data-drop-hour]');
            if (row && _draggedBlockId) {
                row.classList.remove('is-drag-over');
                const targetHour = Number(row.dataset.dropHour);
                if (!isNaN(targetHour)) {
                    const blocks = getDayPlan(date);
                    const draggedBlock = blocks.find(b => b.id === _draggedBlockId);
                    const existingBlock = blocks.find(b => b.startHour === targetHour && b.id !== _draggedBlockId);

                    if (existingBlock && draggedBlock) {
                        // Swap logic
                        updateTimeBlock(date, existingBlock.id, { startHour: draggedBlock.startHour });
                    }
                    if (draggedBlock) {
                        updateTimeBlock(date, _draggedBlockId, { startHour: targetHour });
                    }
                    renderDayPlanner(date, onRefresh);
                }
            }
        });
    }
}

function wireBlockActions(container, date, onRefresh) {
    // Drag start
    container.querySelectorAll('.planner-block').forEach(block => {
        block.addEventListener('dragstart', e => {
            _draggedBlockId = block.dataset.blockId;
            e.dataTransfer.setData('text/plain', block.dataset.blockId);
            e.dataTransfer.effectAllowed = 'move';
            // Subtle timeout to allow drag ghost to generate before dimming original
            setTimeout(() => block.style.opacity = '0.4', 10);
        });
        block.addEventListener('dragend', () => {
            block.style.opacity = '1';
            _draggedBlockId = null;
        });
    });

    // Remove
    container.querySelectorAll('[data-remove-id]').forEach(btn => {
        btn.addEventListener('click', e => {
            e.stopPropagation();
            removeTimeBlock(date, btn.dataset.removeId);
            renderDayPlanner(date, onRefresh);
        });
    });

    // Swap color
    container.querySelectorAll('.planner-swap-color').forEach(btn => {
        btn.addEventListener('click', e => {
            e.stopPropagation();
            updateTimeBlock(date, btn.dataset.swapId, { color: btn.dataset.color });
            renderDayPlanner(date, onRefresh);
        });
    });

    // Inline rename
    container.querySelectorAll('[data-edit-id]').forEach(label => {
        label.addEventListener('click', () => {
            const blockId = label.dataset.editId;
            const current = label.textContent;
            const input = document.createElement('input');
            input.type = 'text';
            input.className = 'planner-edit-input';
            input.value = current;
            label.replaceWith(input);
            input.focus();
            input.select();

            const commit = () => {
                const val = input.value.trim() || 'Focus block';
                updateTimeBlock(date, blockId, { label: val });
                renderDayPlanner(date, onRefresh);
            };
            input.addEventListener('blur', commit);
            input.addEventListener('keydown', e => {
                if (e.key === 'Enter') { e.preventDefault(); commit(); }
                if (e.key === 'Escape') renderDayPlanner(date, onRefresh);
            });
        });
    });
}

function wireCreationForm(container, date, onRefresh) {
    const form = container.querySelector('.planner-create-form');
    if (!form) return;

    const input = form.querySelector('.planner-create-input');
    let selectedDuration = 1;
    let selectedColor = 'forest';

    // Auto-focus the input
    requestAnimationFrame(() => input?.focus());

    // Duration buttons
    form.querySelectorAll('.planner-dur-btn').forEach(btn => {
        btn.addEventListener('click', () => {
            selectedDuration = Number(btn.dataset.dur);
            form.querySelectorAll('.planner-dur-btn').forEach(b => b.classList.remove('is-active'));
            btn.classList.add('is-active');
        });
    });

    // Color dots
    form.querySelectorAll('.planner-color-dot').forEach(dot => {
        dot.addEventListener('click', () => {
            selectedColor = dot.dataset.color;
            form.querySelectorAll('.planner-color-dot').forEach(d => d.classList.remove('is-active'));
            dot.classList.add('is-active');
        });
    });

    // Save
    const save = () => {
        const label = input?.value.trim() || '';
        if (!label) { input?.focus(); return; }
        const hour = Number(form.dataset.createHour);
        addTimeBlock(date, hour, label);
        // Update the just-added block's duration and color
        const blocks = getDayPlan(date);
        const newest = blocks.find(b => b.startHour === hour);
        if (newest) updateTimeBlock(date, newest.id, { durationHours: selectedDuration, color: selectedColor });
        _plannerCreatingAtHour = null;
        renderDayPlanner(date, onRefresh);
    };

    form.querySelector('.planner-save-btn')?.addEventListener('click', save);

    // Cancel
    form.querySelector('.planner-cancel-btn')?.addEventListener('click', () => {
        _plannerCreatingAtHour = null;
        renderDayPlanner(date, onRefresh);
    });

    // Enter to save, Escape to cancel
    input?.addEventListener('keydown', e => {
        if (e.key === 'Enter') { e.preventDefault(); save(); }
        if (e.key === 'Escape') { _plannerCreatingAtHour = null; renderDayPlanner(date, onRefresh); }
    });
}
