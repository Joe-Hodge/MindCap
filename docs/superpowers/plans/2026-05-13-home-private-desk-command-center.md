# Home Private Desk Command Center Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Rebuild the MindCap Home screen as a crafted three-column private desk command center that closely matches the provided mockup and removes the accumulated dashboard/card styling.

**Architecture:** Keep the existing Tauri + vanilla HTML/CSS/JS architecture, but isolate Home into clean focused modules: one view model, one Home renderer, and one authoritative Home stylesheet. The main UI becomes `Sidebar | Day Index | Daily Command Sheet`, with the Day Index as an interactive planning control and the right side as one paper/book sheet with sections.

**Tech Stack:** Tauri v2, vanilla ES modules, Editor.js still present but hidden from Home, CSS custom properties, Node built-in test runner.

---

## File Map

- Modify `src/index.html`: Replace only the Home view markup under `#view-journal`; keep other app views untouched.
- Create `src/css/home.css`: Authoritative Home-only stylesheet loaded after `journal.css`; avoids appending more overrides to `journal.css`.
- Modify `src/index.html`: Add `<link rel="stylesheet" href="css/home.css">` after `css/journal.css`.
- Create `src/js/home-renderer.js`: Owns rendering the Day Index, brief, focus cards, recent meetings, and Home interactions.
- Modify `src/js/home-view-model.js`: Keep data shaping pure and testable; add day index and planning block helpers.
- Modify `src/js/journal.js`: Delegate Home-specific rendering to `home-renderer.js`; keep journal/editor persistence here.
- Modify `src/js/main.js`: Expose only needed Home bridge methods.
- Modify `src/css/layout.css`: Small sidebar refinements only; no Home layout rules here.
- Modify `tests/home-view-model.test.mjs`: Test Day Index, planning blocks, editorial brief, and focus-card titles.
- Create `tests/home-renderer.test.mjs`: DOM-level tests for Home renderer with a lightweight `document` shim or JSDOM if already available.

## Task 1: Add Authoritative Home Stylesheet

**Files:**
- Create: `src/css/home.css`
- Modify: `src/index.html`

- [ ] **Step 1: Add stylesheet link after journal styles**

In `src/index.html`, after:

```html
<link rel="stylesheet" href="css/journal.css">
```

add:

```html
<link rel="stylesheet" href="css/home.css">
```

- [ ] **Step 2: Create `src/css/home.css` with a visible proof rule**

```css
/* MindCap Home: Private Desk Command Center */
#view-journal.home-3col-layout {
    --home-sheet-width: 980px;
}
```

- [ ] **Step 3: Run syntax smoke checks**

Run:

```powershell
node --check .\src\js\main.js
```

Expected: no output and exit code `0`.

- [ ] **Step 4: Commit**

```powershell
git add .\src\index.html .\src\css\home.css
git commit -m "chore: add home stylesheet entrypoint"
```

## Task 2: Extend Home View Model for Day Index

**Files:**
- Modify: `src/js/home-view-model.js`
- Modify: `tests/home-view-model.test.mjs`

- [ ] **Step 1: Add failing Day Index tests**

Append to `tests/home-view-model.test.mjs`:

```js
import {
  buildDayIndex,
  buildPlanningBlocks,
} from '../src/js/home-view-model.js';

test('builds a stacked day index around the selected date', () => {
  const days = buildDayIndex('2026-05-13');

  assert.equal(days.length, 5);
  assert.deepEqual(days.map(day => day.date), [
    '2026-05-17',
    '2026-05-16',
    '2026-05-15',
    '2026-05-12',
    '2026-05-13',
  ]);
  assert.equal(days[4].isSelected, true);
  assert.equal(days[4].weekday, 'Wednesday');
});

test('builds planning blocks for the selected day', () => {
  const blocks = buildPlanningBlocks('2026-05-13');

  assert.deepEqual(blocks.map(block => block.label), ['09:00 Focus', '13:00 Review', '16:30 Wrap']);
  assert.equal(blocks[0].prompt, 'Plan my 09:00 focus block for Wednesday.');
});
```

- [ ] **Step 2: Run tests to verify failure**

Run:

```powershell
node --test .\tests\home-view-model.test.mjs
```

Expected: FAIL because `buildDayIndex` and `buildPlanningBlocks` are not exported.

- [ ] **Step 3: Implement helpers**

Add to `src/js/home-view-model.js`:

```js
function parseDateKey(date) {
    return new Date(`${date}T12:00:00`);
}

function toDateKey(date) {
    return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
}

function shiftDate(date, days) {
    const next = new Date(date);
    next.setDate(next.getDate() + days);
    return next;
}

export function buildDayIndex(date = todayKey()) {
    const selected = parseDateKey(date);
    const offsets = [4, 3, 2, -1, 0];

    return offsets.map(offset => {
        const value = shiftDate(selected, offset);
        return {
            date: toDateKey(value),
            weekday: value.toLocaleDateString('en-GB', { weekday: 'long' }),
            day: value.getDate(),
            monthYear: value.toLocaleDateString('en-GB', { month: 'short', year: 'numeric' }),
            isSelected: offset === 0,
        };
    });
}

export function buildPlanningBlocks(date = todayKey()) {
    const selected = parseDateKey(date);
    const weekday = selected.toLocaleDateString('en-GB', { weekday: 'long' });
    return [
        { label: '09:00 Focus', prompt: `Plan my 09:00 focus block for ${weekday}.` },
        { label: '13:00 Review', prompt: `Plan my 13:00 review block for ${weekday}.` },
        { label: '16:30 Wrap', prompt: `Plan my 16:30 wrap block for ${weekday}.` },
    ];
}
```

- [ ] **Step 4: Run tests to verify pass**

Run:

```powershell
node --test .\tests\home-view-model.test.mjs
```

Expected: PASS.

- [ ] **Step 5: Commit**

```powershell
git add .\src\js\home-view-model.js .\tests\home-view-model.test.mjs
git commit -m "feat: model home day index"
```

## Task 3: Create Home Renderer Module

**Files:**
- Create: `src/js/home-renderer.js`
- Modify: `src/js/journal.js`

- [ ] **Step 1: Create renderer module**

Create `src/js/home-renderer.js`:

```js
import {
    buildDayIndex,
    buildPlanningBlocks,
    buildPromptSuggestions,
} from './home-view-model.js';
import { escapeHtml, formatDuration } from './utils.js';

export function renderHomeDateRail({ date, snapshot, ledgerStatus, onSelectDate, onPlanBlock, onToday }) {
    const container = document.getElementById('calendar-rolodex');
    const list = document.querySelector('.home-rail-list');
    if (!container || !list) return;

    const days = buildDayIndex(date);
    const blocks = buildPlanningBlocks(date);
    const selected = days.find(day => day.isSelected);

    container.innerHTML = `
        <div class="home-day-index-title">
            <span></span>
            <strong>Day Index</strong>
            <span></span>
            <button type="button" class="home-index-knob" title="Today" data-home-today></button>
        </div>
        <div class="home-day-stack">
            ${days.filter(day => !day.isSelected).map(day => `
                <button type="button" class="home-day-card" data-date="${escapeHtml(day.date)}">
                    <span>${escapeHtml(day.weekday)}</span>
                    <strong>${day.day}</strong>
                    <small>${escapeHtml(day.monthYear)}</small>
                </button>
            `).join('')}
            <article class="home-day-card home-day-active">
                <button type="button" class="home-day-star" title="Pin day">☆</button>
                <span>${escapeHtml(selected.weekday)}</span>
                <strong>${selected.day}</strong>
                <small>${escapeHtml(selected.monthYear)}</small>
                <div class="home-calendar-grid">${renderMiniMonth(date)}</div>
            </article>
            <div class="home-day-planner">
                ${blocks.map(block => `
                    <button type="button" data-plan-prompt="${escapeHtml(block.prompt)}">${escapeHtml(block.label)}</button>
                `).join('')}
            </div>
            <button type="button" class="home-date-button" data-home-today>Today</button>
        </div>
    `;

    container.querySelectorAll('[data-date]').forEach(button => {
        button.addEventListener('click', () => onSelectDate(button.dataset.date));
    });
    container.querySelectorAll('[data-home-today]').forEach(button => {
        button.addEventListener('click', onToday);
    });
    container.querySelectorAll('[data-plan-prompt]').forEach(button => {
        button.addEventListener('click', () => onPlanBlock(button.dataset.planPrompt));
    });

    renderHomeRailList({ list, snapshot, ledgerStatus });
}

function renderMiniMonth(date) {
    const baseDate = new Date(`${date}T12:00:00`);
    const dayNumber = baseDate.getDate();
    const year = baseDate.getFullYear();
    const month = baseDate.getMonth();
    const firstDay = new Date(year, month, 1).getDay();
    const daysInMonth = new Date(year, month + 1, 0).getDate();
    let html = ['S', 'M', 'T', 'W', 'T', 'F', 'S'].map(day => `<span class="home-cal-weekday">${day}</span>`).join('');
    for (let i = 0; i < firstDay; i++) html += '<span class="home-cal-day is-empty"></span>';
    for (let day = 1; day <= daysInMonth; day++) {
        html += `<span class="home-cal-day ${day === dayNumber ? 'is-today' : ''}">${day}</span>`;
    }
    return html;
}

function renderHomeRailList({ list, snapshot, ledgerStatus }) {
    const recent = snapshot.recentSessions.slice(0, 4).map(session => `
        <button class="home-rail-item" data-session-id="${escapeHtml(String(session.id || ''))}">
            <span>${escapeHtml(session.title || 'Untitled recording')}</span>
            <small>${formatDuration(session.duration || session.duration_seconds || 0)} / ${escapeHtml(session.meeting_type || 'meeting')}</small>
        </button>
    `).join('');

    list.innerHTML = `
        <div class="home-rail-section">
            <div class="home-kicker">Local engine</div>
            <div class="home-engine-card">
                <span class="home-engine-led ${ledgerStatus.enabled ? 'is-on' : ''}"></span>
                <div>
                    <strong>${ledgerStatus.enabled ? 'Screen Context On' : 'Screen Context Off'}</strong>
                    <small>${snapshot.stats.capturesToday} text captures today</small>
                </div>
            </div>
        </div>
        <div class="home-rail-section">
            <div class="home-kicker">Recent meetings</div>
            <div class="home-rail-stack">${recent || '<div class="home-rail-empty"><strong>No recordings yet</strong><small>Quick Record will build local memory.</small></div>'}</div>
        </div>
    `;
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
        feed.innerHTML = `<div class="home-context-empty"><strong>No focus signals yet</strong><small>${ledgerStatus.enabled ? 'MindCap has not captured screen text today.' : 'Turn on Screen Context in Activity.'}</small></div>`;
        return;
    }
    feed.innerHTML = cards.slice(0, 4).map((card, index) => `
        <article class="home-focus-card">
            <button type="button" class="home-day-star" title="Pin signal">☆</button>
            <div class="home-focus-number">${String(index + 1).padStart(2, '0')}</div>
            <div class="home-capture-topline">
                <strong>${escapeHtml(card.memoryTitle || card.title || 'Untitled window')}</strong>
                <time>${escapeHtml(card.startTime && card.endTime && card.startTime !== card.endTime ? `${card.startTime}-${card.endTime}` : card.endTime || '')}</time>
            </div>
            <div class="home-focus-meta">
                <span>${escapeHtml(card.app || 'Unknown app')}</span>
                <span>${escapeHtml(card.title || 'Untitled window')}</span>
                <span>${card.captureCount} captures</span>
            </div>
            <p>${escapeHtml(card.summary || 'Captured local context')}</p>
            <div class="home-capture-tokens">${card.tokens.slice(0, 4).map(token => `<span>${escapeHtml(token)}</span>`).join('')}</div>
        </article>
    `).join('');
}
```

- [ ] **Step 2: Import renderer functions in `journal.js`**

At the top of `src/js/journal.js`, add:

```js
import {
    renderFocusSignals,
    renderHomeBrief as renderHomeBriefView,
    renderHomeDateRail as renderHomeDateRailView,
    renderPromptChips,
} from './home-renderer.js';
```

- [ ] **Step 3: Replace Home render call sites in `journal.js`**

In `renderHomeDashboard()`, replace:

```js
renderHomeRail(snapshot, ledgerStatus);
renderHomeBrief(snapshot.brief);
renderHomeStats(snapshot);
renderHomePromptChips(buildPromptSuggestions({ sessions, captures }));
renderHomeContextFeed(snapshot.focusCards, ledgerStatus);
```

with:

```js
renderHomeDateRailView({
    date: currentJournalDate || todayStr(),
    snapshot,
    ledgerStatus,
    onSelectDate: loadJournalForDate,
    onToday: goToToday,
    onPlanBlock: prompt => {
        const input = document.getElementById('home-ask-input');
        if (input) {
            input.value = prompt;
            input.focus();
        }
    },
});
renderHomeBriefView(snapshot.brief);
renderPromptChips({
    sessions,
    captures,
    onPrompt: prompt => {
        const input = document.getElementById('home-ask-input');
        if (input) input.value = prompt;
        homeAsk();
    },
});
renderFocusSignals(snapshot.focusCards, ledgerStatus);
```

- [ ] **Step 4: Stop using old Home render functions**

Leave old functions temporarily in `journal.js` but do not call them. They will be removed in Task 7 after the new renderer is verified.

- [ ] **Step 5: Run checks**

```powershell
node --check .\src\js\home-renderer.js
node --check .\src\js\journal.js
node --test .\tests\home-view-model.test.mjs .\tests\frontend-module-startup.test.mjs
```

Expected: PASS.

- [ ] **Step 6: Commit**

```powershell
git add .\src\js\home-renderer.js .\src\js\journal.js
git commit -m "feat: add home renderer"
```

## Task 4: Replace Home Markup with Daily Command Sheet Structure

**Files:**
- Modify: `src/index.html`

- [ ] **Step 1: Replace the Home view inner markup**

Replace the content inside:

```html
<div id="view-journal" class="view active home-3col-layout">
```

with:

```html
<section class="context-column home-rail">
    <div class="home-rail-date" id="calendar-rolodex"></div>
    <div class="context-list home-rail-list"></div>
</section>

<section class="main-canvas home-command-sheet">
    <div class="canvas-header">
        <div>
            <div class="home-kicker">Home</div>
            <h1 class="page-title">Today</h1>
        </div>
        <div class="canvas-actions">
            <span class="journal-save-indicator">
                <span class="journal-save-dot" id="journal-save-dot"></span>
                <span id="journal-save-text">Saved</span>
            </span>
        </div>
    </div>

    <section class="home-command-panel">
        <div class="home-command-copy">
            <div class="home-status-line">
                <span class="home-status-dot"></span>
                Local memory is ready
            </div>
            <h2>Ask your local memory</h2>
            <p>Search today's meetings, screen context, people, notes, and decisions.</p>
        </div>
        <div class="home-ask-row">
            <input id="home-ask-input" type="text" placeholder="What changed today?" class="home-ask-input" onkeydown="if(event.key==='Enter') homeAsk()">
            <button class="btn btn-gold" onclick="homeAsk()">
                <svg class="icon icon-sm" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M22 2 11 13"/><path d="m22 2-7 20-4-9-9-4Z"/></svg>
                Ask
            </button>
        </div>
        <div id="home-prompt-chips" class="home-prompt-chips"></div>
    </section>

    <div id="home-brief" class="home-brief"></div>

    <section class="home-panel home-context-panel">
        <div class="home-panel-header">
            <div>
                <div class="home-kicker">Current focus signals</div>
            </div>
            <button class="btn btn-secondary btn-sm" onclick="window.__mindcap.captureLedgerNow && window.__mindcap.captureLedgerNow().then(() => window.__mindcap.refreshHomeDashboard && window.__mindcap.refreshHomeDashboard())">
                Capture now
            </button>
        </div>
        <div id="home-context-feed" class="home-context-feed"></div>
    </section>

    <div id="editorjs-container" class="home-editor-card" hidden></div>
</section>
```

- [ ] **Step 2: Run startup import test**

```powershell
node --test .\tests\frontend-module-startup.test.mjs
```

Expected: PASS.

- [ ] **Step 3: Commit**

```powershell
git add .\src\index.html
git commit -m "refactor: simplify home markup"
```

## Task 5: Implement Clean Home CSS Matching Mockup

**Files:**
- Modify: `src/css/home.css`

- [ ] **Step 1: Replace `home.css` with clean sheet**

Use this as the full `src/css/home.css`:

```css
/* MindCap Home: Private Desk Command Center */

#view-journal.home-3col-layout {
    display: grid !important;
    grid-template-columns: 330px minmax(0, 1fr);
    height: 100%;
    min-height: 0;
    padding: 0 !important;
    overflow: hidden !important;
    background:
        radial-gradient(circle at 34% 4%, rgba(255,255,255,0.5), transparent 24rem),
        linear-gradient(180deg, #f8f2e8 0%, #f1e7d7 100%);
}

#view-journal .home-rail {
    width: 330px;
    min-width: 0;
    height: 100%;
    padding: 1.45rem 1rem 1rem;
    overflow: hidden;
    border-right: 1px solid var(--am-border);
    background:
        linear-gradient(180deg, rgba(255,253,247,0.64), rgba(233,223,207,0.34)),
        transparent;
}

#view-journal .home-command-sheet {
    width: min(100%, 980px);
    height: 100%;
    min-height: 0;
    margin: 0 auto;
    padding: 2.3rem 2.45rem 3rem;
    overflow-y: auto;
    overflow-x: hidden;
    background:
        linear-gradient(180deg, rgba(255,255,255,0.54), rgba(255,253,247,0.86)),
        var(--am-card);
    box-shadow:
        0 18px 50px rgba(44,36,24,0.08),
        inset 0 1px 0 rgba(255,255,255,0.78);
}

#view-journal .canvas-header {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    margin-bottom: 1.65rem;
}

#view-journal .canvas-header .home-kicker,
#view-journal .home-kicker {
    color: var(--am-muted);
    font-family: var(--font-mono);
    font-size: 0.72rem;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: none;
}

#view-journal .page-title {
    margin-top: 0.2rem;
    font-family: var(--font-display);
    font-size: 2rem;
    line-height: 1.1;
}

#view-journal .home-command-panel,
#view-journal .home-brief-card,
#view-journal .home-context-panel {
    border: none;
    border-radius: 0;
    background: transparent;
    box-shadow: none;
}

#view-journal .home-command-panel {
    padding: 0 0 1.35rem;
    border-bottom: 1px solid var(--am-border-soft);
}

#view-journal .home-status-line {
    display: inline-flex;
    gap: 0.4rem;
    align-items: center;
    color: var(--am-forest);
    font-family: var(--font-mono);
    font-size: 0.68rem;
    font-weight: 700;
}

#view-journal .home-status-dot,
#view-journal .home-engine-led.is-on {
    width: 7px;
    height: 7px;
    border-radius: 999px;
    background: var(--am-forest);
}

#view-journal .home-command-copy h2 {
    margin: 0.35rem 0 0;
    font-family: var(--font-display);
    font-size: 1.24rem;
    line-height: 1.18;
}

#view-journal .home-command-copy p {
    margin: 0.25rem 0 0;
    color: var(--am-muted);
    font-size: 0.92rem;
    line-height: 1.35;
}

#view-journal .home-ask-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 0.55rem;
    margin-top: 0.85rem;
}

#view-journal .home-ask-input {
    min-width: 0;
    height: 42px;
    padding: 0 0.85rem;
    border: 1px solid var(--am-border);
    border-radius: 7px;
    background: color-mix(in srgb, var(--am-surface-soft) 48%, var(--am-card));
    color: var(--am-text);
    font-family: var(--font-ui);
    box-shadow: inset 0 1px 3px rgba(44,36,24,0.055);
}

#view-journal .home-prompt-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 0.45rem;
    margin-top: 0.65rem;
}

#view-journal .home-prompt-chip {
    max-width: 330px;
    padding: 0.42rem 0.72rem;
    overflow: hidden;
    border: 1px solid var(--am-border-soft);
    border-radius: 999px;
    background: transparent;
    color: var(--am-text);
    font-family: var(--font-ui);
    font-size: 0.8rem;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: pointer;
}

#view-journal .home-prompt-chip:nth-child(n + 3) {
    display: none;
}

#view-journal .home-brief-card {
    padding: 1.45rem 0 1.35rem;
    border-bottom: 1px solid var(--am-border-soft);
}

#view-journal .home-brief-main h2 {
    margin: 0.35rem 0 0;
    font-family: var(--font-display);
    font-size: 1.38rem;
    line-height: 1.2;
}

#view-journal .home-brief-main p,
#view-journal .home-brief-main small {
    display: block;
    max-width: 680px;
    margin-top: 0.6rem;
    color: var(--am-ink-light);
    font-size: 0.95rem;
    line-height: 1.48;
}

#view-journal .home-brief-main small {
    color: var(--am-muted);
    font-family: var(--font-ui);
    font-size: 0.86rem;
}

#view-journal .home-brief-ask {
    margin-top: 0.85rem;
    padding: 0.52rem 0.72rem;
    border: 1px solid var(--am-border-soft);
    border-radius: 7px;
    background: transparent;
    color: var(--am-text);
    font-family: var(--font-ui);
    font-weight: 700;
    cursor: pointer;
}

#view-journal .home-panel-header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 1.25rem 0 0.85rem;
    border: none;
}

#view-journal .home-context-feed {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.9rem;
}

#view-journal .home-focus-card {
    position: relative;
    min-width: 0;
    padding: 1rem;
    border: 1px solid var(--am-border-soft);
    border-left: 3px solid var(--am-forest);
    border-radius: 8px;
    background: rgba(255,253,247,0.56);
}

#view-journal .home-focus-card:nth-child(2n) {
    border-left-color: var(--am-indigo);
}

#view-journal .home-focus-number {
    color: var(--am-muted);
    font-family: var(--font-mono);
    font-size: 0.68rem;
    letter-spacing: 0.08em;
}

#view-journal .home-capture-topline {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 0.7rem;
    margin-top: 0.25rem;
}

#view-journal .home-capture-topline strong {
    overflow: hidden;
    color: var(--am-text);
    font-family: var(--font-display);
    font-size: 1.12rem;
    line-height: 1.18;
    text-overflow: ellipsis;
}

#view-journal .home-capture-topline time,
#view-journal .home-focus-meta span {
    color: var(--am-muted);
    font-family: var(--font-mono);
    font-size: 0.68rem;
}

#view-journal .home-focus-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 0.45rem;
    margin-top: 0.45rem;
}

#view-journal .home-focus-card p {
    margin-top: 0.55rem;
    color: var(--am-text);
    font-family: var(--font-ui);
    font-size: 0.88rem;
    font-weight: 650;
    line-height: 1.35;
}

#view-journal .home-capture-tokens {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    margin-top: 0.75rem;
}

#view-journal .home-capture-tokens span {
    max-width: 150px;
    padding: 0.25rem 0.42rem;
    overflow: hidden;
    border-radius: 6px;
    background: color-mix(in srgb, var(--am-surface-soft) 62%, var(--am-card));
    font-size: 0.72rem;
    text-overflow: ellipsis;
    white-space: nowrap;
}

#view-journal .home-day-index-title {
    display: grid;
    grid-template-columns: 1fr auto 1fr auto;
    gap: 0.65rem;
    align-items: center;
    width: 100%;
    margin-bottom: 0.85rem;
}

#view-journal .home-day-index-title > span {
    height: 1px;
    background: var(--am-border);
}

#view-journal .home-day-index-title strong {
    font-family: var(--font-mono);
    font-size: 0.72rem;
    letter-spacing: 0.08em;
    text-transform: uppercase;
}

#view-journal .home-index-knob {
    width: 34px;
    height: 34px;
    border: 1px solid rgba(82,55,12,0.28);
    border-radius: 999px;
    background:
        radial-gradient(circle at 38% 35%, rgba(255,255,255,0.72), transparent 20%),
        radial-gradient(circle, #d6ad43 0 38%, #9f741f 39% 64%, #5f4316 65% 100%);
    box-shadow: inset 0 2px 2px rgba(255,255,255,0.38), 0 4px 9px rgba(44,36,24,0.18);
    cursor: pointer;
}

#view-journal .home-day-stack {
    display: flex;
    flex-direction: column;
    align-items: center;
    min-height: 610px;
}

#view-journal .home-day-card {
    width: 248px;
    min-height: 72px;
    margin-bottom: -8px;
    padding: 0.62rem 1rem;
    border: 1px solid rgba(44,36,24,0.12);
    border-radius: 10px 10px 8px 8px;
    background: linear-gradient(180deg, rgba(255,255,255,0.72), rgba(255,253,247,0.9)), var(--am-card);
    color: var(--am-text);
    text-align: center;
    box-shadow: 0 4px 12px rgba(44,36,24,0.07), inset 0 1px 0 rgba(255,255,255,0.8);
    cursor: pointer;
}

#view-journal .home-day-card span,
#view-journal .home-day-card small {
    display: block;
    color: var(--am-muted);
    font-family: var(--font-mono);
    font-size: 0.66rem;
    font-weight: 700;
    letter-spacing: 0.1em;
    text-transform: uppercase;
}

#view-journal .home-day-card strong {
    display: block;
    margin-top: 0.2rem;
    font-family: var(--font-display);
    font-size: 1.75rem;
    line-height: 0.95;
}

#view-journal .home-day-active {
    position: relative;
    width: 278px;
    min-height: 330px;
    margin: 0.85rem 0 0;
    padding: 1.25rem 1.25rem 1rem;
    border-color: rgba(93,63,16,0.22);
    background: linear-gradient(180deg, rgba(221,168,61,0.92), rgba(189,135,36,0.92)), #c9962f;
    box-shadow: 0 2px 0 rgba(104,72,20,0.4), 0 18px 28px rgba(44,36,24,0.18);
    cursor: default;
}

#view-journal .home-day-active strong {
    font-size: 4rem;
}

#view-journal .home-calendar-grid {
    display: grid;
    grid-template-columns: repeat(7, 1fr);
    gap: 0.22rem 0.15rem;
    margin-top: 1rem;
}

#view-journal .home-cal-day,
#view-journal .home-cal-weekday {
    height: 18px;
    font-family: var(--font-mono);
    font-size: 0.66rem;
    line-height: 18px;
}

#view-journal .home-cal-day.is-empty {
    visibility: hidden;
}

#view-journal .home-cal-day.is-today {
    width: 18px;
    margin: 0 auto;
    border-radius: 999px;
    background: rgba(44,36,24,0.32);
    color: #fff8df;
}

#view-journal .home-day-planner {
    z-index: 4;
    display: grid;
    gap: 0.28rem;
    width: 238px;
    margin-top: -0.75rem;
    padding: 0.48rem 0.55rem 0.55rem;
    border: 1px solid rgba(44,36,24,0.14);
    border-radius: 0 0 10px 10px;
    background: rgba(255,253,247,0.68);
}

#view-journal .home-day-planner button {
    min-height: 27px;
    border: 1px solid rgba(44,36,24,0.2);
    border-radius: 6px;
    background: rgba(255,246,216,0.5);
    color: #24190a;
    font-family: var(--font-ui);
    font-size: 0.76rem;
    font-weight: 700;
}

#view-journal .home-date-button {
    width: 206px;
    margin-top: -0.25rem;
    padding: 0.55rem;
    border: 0;
    border-radius: 0 0 16px 16px;
    background: linear-gradient(180deg, #e0b14a, #b98020);
    color: #fff8df;
    font-family: var(--font-ui);
    font-weight: 800;
    letter-spacing: 0.14em;
    text-transform: uppercase;
}

#view-journal .home-rail-list {
    margin-top: 1.15rem;
}

@media (max-width: 1180px) {
    #view-journal.home-3col-layout {
        grid-template-columns: 310px minmax(0, 1fr);
    }

    #view-journal .home-rail {
        width: 310px;
    }

    #view-journal .home-context-feed {
        grid-template-columns: 1fr;
    }
}
```

- [ ] **Step 2: Run checks**

```powershell
node --check .\src\js\home-renderer.js
node --check .\src\js\journal.js
node --test .\tests\home-view-model.test.mjs .\tests\frontend-module-startup.test.mjs
```

Expected: PASS.

- [ ] **Step 3: Commit**

```powershell
git add .\src\css\home.css
git commit -m "style: rebuild home command center"
```

## Task 6: Sidebar Refinement Without Debug Strings

**Files:**
- Modify: `src/css/layout.css`
- Modify: `src/index.html`

- [ ] **Step 1: Remove raw usage/debug visibility from Home shell**

Keep `#usage-counter` in `src/index.html`, but ensure it remains hidden in normal shell CSS.

Append to `src/css/layout.css`:

```css
/* Private Desk sidebar refinement */
.app-sidebar {
    background:
        linear-gradient(180deg, rgba(255,253,247,0.42), rgba(233,223,207,0.38)),
        var(--am-surface);
}

.sidebar-brand {
    min-height: 68px;
    padding: 0.9rem 0.9rem 0.75rem;
    align-items: center;
}

.app-logo {
    width: 36px;
    height: 36px;
}

.app-title span {
    color: color-mix(in srgb, var(--am-gold) 72%, var(--am-text));
}

.sidebar-record-btn {
    min-height: 36px;
    background: linear-gradient(180deg, #e5bd3a 0%, #c39216 100%);
    border-color: rgba(90, 64, 10, 0.2);
    color: #2c2418;
    box-shadow:
        inset 0 1px 0 rgba(255,255,255,0.42),
        0 4px 10px rgba(120, 88, 0, 0.18);
}

.sidebar-record-btn .qr-inner {
    background: var(--am-fez);
}

.sidebar-local-status {
    gap: 0.35rem;
    padding: 0.85rem;
    border-color: transparent;
    background: rgba(255,253,247,0.52);
}

.sidebar-local-status::before {
    content: "Local Engine";
    display: block;
    grid-column: 1 / -1;
    margin-bottom: 0.2rem;
    color: var(--am-muted);
    font-family: var(--font-mono);
    font-size: 0.62rem;
    letter-spacing: 0.04em;
}

#usage-counter.sidebar-model-status {
    display: none !important;
}
```

- [ ] **Step 2: Run visual smoke import test**

```powershell
node --test .\tests\frontend-module-startup.test.mjs
```

Expected: PASS.

- [ ] **Step 3: Commit**

```powershell
git add .\src\css\layout.css
git commit -m "style: refine sidebar for home workspace"
```

## Task 7: Delete Old Home CSS and Dead Home Renderer Functions

**Files:**
- Modify: `src/css/journal.css`
- Modify: `src/js/journal.js`

- [ ] **Step 1: Remove Home-specific blocks from `journal.css`**

Delete every block in `src/css/journal.css` that targets any of:

```css
.home-3col-layout
.context-column
.home-rail
.home-calendar
.home-day
.home-command
.home-brief
.home-stats
.home-context
.home-focus
.home-capture
.home-scratch
```

Keep generic journal/editor styles only.

- [ ] **Step 2: Remove dead Home render functions from `journal.js`**

Delete these functions from `src/js/journal.js` after the new renderer is wired:

```js
function renderHomeDateRail() {}
function renderHomeRail() {}
function renderHomeStats() {}
function renderHomePromptChips() {}
function renderHomeContextFeed() {}
function renderHomeBrief() {}
```

Keep:

```js
async function renderHomeDashboard() {}
export async function refreshHomeDashboard() {}
export function homeAsk() {}
export function runHomeSearch(rawQuery) {}
```

- [ ] **Step 3: Run checks**

```powershell
node --check .\src\js\journal.js
node --check .\src\js\home-renderer.js
node --test .\tests\home-view-model.test.mjs .\tests\frontend-module-startup.test.mjs .\tests\ledger-view-model.test.mjs
```

Expected: PASS.

- [ ] **Step 4: Commit**

```powershell
git add .\src\css\journal.css .\src\js\journal.js
git commit -m "refactor: remove legacy home overrides"
```

## Task 8: Add DOM Renderer Test

**Files:**
- Create: `tests/home-renderer.test.mjs`

- [ ] **Step 1: Create test with minimal DOM shim**

Create `tests/home-renderer.test.mjs`:

```js
import test from 'node:test';
import assert from 'node:assert/strict';
import { renderHomeDateRail } from '../src/js/home-renderer.js';

function makeElement(id = '') {
  return {
    id,
    innerHTML: '',
    dataset: {},
    listeners: {},
    querySelectorAll() { return []; },
    addEventListener(event, handler) { this.listeners[event] = handler; },
  };
}

test('renderHomeDateRail renders day index and local engine sections', () => {
  const calendar = makeElement('calendar-rolodex');
  const list = makeElement('home-rail-list');

  global.document = {
    getElementById(id) {
      if (id === 'calendar-rolodex') return calendar;
      return null;
    },
    querySelector(selector) {
      if (selector === '.home-rail-list') return list;
      return null;
    },
  };

  renderHomeDateRail({
    date: '2026-05-13',
    snapshot: {
      stats: { capturesToday: 12 },
      recentSessions: [],
    },
    ledgerStatus: { enabled: true },
    onSelectDate() {},
    onPlanBlock() {},
    onToday() {},
  });

  assert.match(calendar.innerHTML, /Day Index/);
  assert.match(calendar.innerHTML, /home-day-active/);
  assert.match(calendar.innerHTML, /09:00 Focus/);
  assert.match(list.innerHTML, /Screen Context On/);
});
```

- [ ] **Step 2: Run test**

```powershell
node --test .\tests\home-renderer.test.mjs
```

Expected: PASS.

- [ ] **Step 3: Commit**

```powershell
git add .\tests\home-renderer.test.mjs
git commit -m "test: cover home renderer"
```

## Task 9: Live App Verification

**Files:**
- No source changes unless verification finds bugs.

- [ ] **Step 1: Run full focused frontend verification**

```powershell
node --check .\src\js\main.js
node --check .\src\js\journal.js
node --check .\src\js\home-view-model.js
node --check .\src\js\home-renderer.js
node --test .\tests\home-view-model.test.mjs .\tests\home-renderer.test.mjs .\tests\frontend-module-startup.test.mjs .\tests\ledger-view-model.test.mjs
```

Expected: all commands exit `0`; tests PASS.

- [ ] **Step 2: Restart Tauri dev app if hot reload does not show the new Home**

```powershell
Get-Process mindcap,cargo -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Process -FilePath npm.cmd -ArgumentList @('run','tauri','dev') -WorkingDirectory (Get-Location).Path -WindowStyle Hidden
```

Expected: a new `mindcap` process starts after Rust/Tauri build completes.

- [ ] **Step 3: Manual visual acceptance checks**

Verify in the app:

- Day Index appears as stacked day cards.
- Active day is gold and visually anchored.
- Clicking a stacked day changes the main date and active day.
- Clicking `09:00 Focus`, `13:00 Review`, or `16:30 Wrap` fills the Home ask input.
- Metrics row is gone.
- Today Brief reads as prose with a metadata sentence.
- Focus cards title remembered work, not only app/window names.
- Sidebar no longer shows raw ASR/STT debug strings in the primary visible area.
- No nested scrollbars appear in the Home content.

- [ ] **Step 4: Commit final verification fixes if any**

If changes were required:

```powershell
git add .\src .\tests
git commit -m "fix: finalize home command center"
```

## Self-Review

- Spec coverage: The plan implements the Day Index, interactive planning blocks, main command sheet, editorial brief, focus cards, sidebar refinement, removal of metrics cards, reduced borders, and cleanup of legacy Home CSS.
- Placeholder scan: No TBD/TODO placeholders are present.
- Type consistency: `buildDayIndex`, `buildPlanningBlocks`, `renderHomeDateRail`, `renderHomeBrief`, `renderPromptChips`, and `renderFocusSignals` have consistent call sites and tests.
- Risk: The current dirty worktree contains many unrelated files. Implementation must avoid reverting unrelated changes and should stage only files touched by this plan.
