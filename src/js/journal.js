/* ═══════════════════════════════════════════════════════
   MINDCAP — Journal / Daily Canvas Module
   Editor.js integration, calendar sidebar, autosave.
   ═══════════════════════════════════════════════════════ */

import { TranscriptBlock, VoiceNoteBlock, AISummaryBlock } from './journal-blocks.js';
import { escapeHtml, formatDate, formatDuration } from './utils.js';
import { buildHomeSnapshot, buildPromptSuggestions } from './home-view-model.js';
import {
    renderFocusSignals,
    renderHomeBrief as renderHomeBriefView,
    renderHomeDateRail as renderHomeDateRailView,
    renderPromptChips,
    renderDayPlanner,
} from './home-renderer.js';

const invoke = window.__TAURI__.core.invoke;
const listen = window.__TAURI__.event.listen;

let editor = null;
let currentJournalDate = null;
let autoSaveTimer = null;
let isSaving = false;
let viewingMonth = null; // { year, month } for calendar navigation

// ─── Public API ──────────────────────────────────────────

export async function initJournal() {
    // Set today as default
    currentJournalDate = todayStr();
    viewingMonth = parseMonth(currentJournalDate);

    // Load today's journal
    await loadJournalForDate(currentJournalDate);

    // Listen for live block injections from Rust backend
    listen('journal-block-added', async (event) => {
        const { date, block } = event.payload;
        if (date === currentJournalDate && editor) {
            try {
                // Insert block directly into the live editor — no file race condition
                await editor.blocks.insert(block.type, block.data, {}, editor.blocks.getBlocksCount(), true);
                updateSaveIndicator('saved');
            } catch (e) {
                console.error('Failed to inject block into editor:', e);
            }
        } else {
            // Not viewing this date — the file on disk is already updated by Rust
            // Just refresh the dashboard
            refreshHomeDashboard();
        }
    });
}

export async function loadJournalForDate(dateStr) {
    // Save current journal before switching
    if (editor && currentJournalDate && currentJournalDate !== dateStr) {
        await saveCurrentJournal();
    }

    currentJournalDate = dateStr;

    // Update active state in sidebar
    document.querySelectorAll('.journal-date-item').forEach(el => {
        el.classList.toggle('active', el.dataset.date === dateStr);
    });

    // Update status bar date
    const dateLabel = document.getElementById('journal-current-date');
    if (dateLabel) dateLabel.textContent = formatDateHuman(dateStr);
    updateHomeDate(dateStr);

    // Load journal data from Rust
    let data;
    try {
        data = await invoke('get_journal', { date: dateStr });
    } catch (e) {
        console.error('Failed to load journal:', e);
        data = { time: Date.now(), version: '2.28.0', blocks: [] };
    }

    data = normalizeJournalData(dateStr, data);
    updateJournalMargin(data);

    // Initialize or update the editor
    if (!editor) {
        await createEditor(data);
    } else {
        // Clear and re-render with new data
        await editor.isReady;
        await editor.render(data);
    }

    updateSaveIndicator('saved');
    await renderHomeDashboard();
}

export async function goToToday() {
    const today = todayStr();
    viewingMonth = parseMonth(today);
    await loadJournalForDate(today);
}

export function navigateMonth(delta) {
    viewingMonth.month += delta;
    if (viewingMonth.month > 12) {
        viewingMonth.month = 1;
        viewingMonth.year += 1;
    } else if (viewingMonth.month < 1) {
        viewingMonth.month = 12;
        viewingMonth.year -= 1;
    }
    refreshHomeDashboard();
}

export function destroyEditor() {
    if (editor) {
        saveCurrentJournal();
        editor.destroy();
        editor = null;
    }
    if (autoSaveTimer) {
        clearTimeout(autoSaveTimer);
        autoSaveTimer = null;
    }
}

// ─── Editor.js Instance ──────────────────────────────────

async function createEditor(data) {
    const holder = document.getElementById('editorjs-container');
    if (!holder) return;
    holder.innerHTML = '';

    // Editor.js and tools are loaded via vendor <script> tags (globals)
    const EditorJS = window.EditorJS;
    const Header = window.Header;
    const NestedList = window.NestedList;
    const Checklist = window.Checklist;
    const Delimiter = window.Delimiter;
    const Quote = window.Quote;

    if (!EditorJS) {
        console.error('Editor.js not loaded! Check vendor scripts.');
        holder.innerHTML = '<p style="color:var(--am-error);padding:2rem;">Editor.js failed to load. Ensure vendor scripts are present.</p>';
        return;
    }

    const tools = {
        header: {
            class: Header,
            inlineToolbar: true,
            config: { levels: [1, 2, 3], defaultLevel: 2 }
        },
        transcript: { class: TranscriptBlock },
        voicenote: { class: VoiceNoteBlock },
        aisummary: { class: AISummaryBlock }
    };

    // Add optional tools if loaded
    if (NestedList) tools.list = { class: NestedList, inlineToolbar: true };
    if (Checklist) tools.checklist = { class: Checklist, inlineToolbar: true };
    if (Delimiter) tools.delimiter = { class: Delimiter };
    if (Quote) tools.quote = { class: Quote, inlineToolbar: true };

    editor = new EditorJS({
        holder: 'editorjs-container',
        data: data,
        tools: tools,
        placeholder: 'Start writing your thoughts…',
        onChange: () => {
            scheduleAutoSave();
        },
        onReady: () => {
            // Focus the editor
        }
    });

    await editor.isReady;
}

function normalizeJournalData(dateStr, data) {
    const normalized = data && typeof data === 'object'
        ? { ...data, blocks: Array.isArray(data.blocks) ? [...data.blocks] : [] }
        : { time: Date.now(), version: '2.31.0-rc.7', blocks: [] };

    // Removed the auto-insertion of the 'header' block here
    // because the Home layout now features a dedicated <h1 class="page-title">
    // outside of the editor block, avoiding duplication.

    const hasWritableBlock = normalized.blocks.some(block => {
        if (!block || block.type !== 'paragraph') return false;
        return typeof block.data?.text === 'string';
    });

    if (!hasWritableBlock) {
        normalized.blocks.push({
            type: 'paragraph',
            data: { text: '' }
        });
    }

    return normalized;
}

// ─── Autosave ────────────────────────────────────────────

function scheduleAutoSave() {
    if (autoSaveTimer) clearTimeout(autoSaveTimer);
    updateSaveIndicator('saving');
    autoSaveTimer = setTimeout(() => {
        saveCurrentJournal();
    }, 500);
}

async function saveCurrentJournal() {
    if (!editor || !currentJournalDate || isSaving) return;
    isSaving = true;

    try {
        const data = await editor.save();
        await invoke('save_journal', { date: currentJournalDate, data });
        updateJournalMargin(data);
        updateSaveIndicator('saved');
    } catch (e) {
        console.error('Autosave failed:', e);
        updateSaveIndicator('error');
    } finally {
        isSaving = false;
    }
}

function updateJournalMargin(data) {
    // The legacy journal margins are removed in the new 3-Column architecture.
    // Instead, we might update a status indicator in the Context Column.
}

function updateHomeDate(dateStr) {
    try {
        const d = new Date(dateStr + 'T12:00:00');
        const pageTitle = document.querySelector('.canvas-header .page-title');
        if (pageTitle) {
            pageTitle.textContent = d.toLocaleDateString('en-GB', {
                weekday: 'long',
                month: 'long',
                day: 'numeric'
            });
        }
    } catch {
        // Keep default labels.
    }
}



async function renderHomeDashboard() {
    let sessions = [];
    let captures = [];
    let ledgerStatus = { enabled: false, available: false };

    const results = await Promise.allSettled([
        invoke('get_all_sessions'),
        invoke('get_ledger_status'),
        invoke('get_ledger_timeline', { dateStr: currentJournalDate || todayStr() })
    ]);

    if (results[0].status === 'fulfilled' && Array.isArray(results[0].value)) {
        sessions = results[0].value;
    }
    if (results[1].status === 'fulfilled' && results[1].value) {
        ledgerStatus = results[1].value;
    }
    if (results[2].status === 'fulfilled' && Array.isArray(results[2].value)) {
        captures = results[2].value;
    }

    const snapshot = buildHomeSnapshot({
        sessions,
        captures,
        ledgerEnabled: Boolean(ledgerStatus.enabled),
        date: currentJournalDate || todayStr()
    });

    renderHomeDateRailView({
        date: currentJournalDate || todayStr(),
        snapshot,
        ledgerStatus,
        onSelectDate: loadJournalForDate,
    });
    renderHomeBriefView(snapshot.brief);
    renderDayPlanner(currentJournalDate || todayStr(), () => renderHomeDashboard());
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
}


export function toggleDailyNotePanel() {
    // Removed in Phase 2. Daily Note is always the main canvas.
}

export async function refreshHomeDashboard() {
    await renderHomeDashboard();
}

export function runHomeSearch(rawQuery) {
    const query = (rawQuery || '').trim();
    if (!query) return;
    const ledgerInput = document.getElementById('ledger-search-input');
    if (ledgerInput) ledgerInput.value = query;
    if (window.showView) window.showView('ledger');
    if (window.__mindcap?.runLedgerSearch) {
        setTimeout(() => window.__mindcap.runLedgerSearch(), 0);
    }
}

export function homeAsk() {
    const input = document.getElementById('home-ask-input');
    const question = input ? input.value.trim() : '';
    if (!question) return;
    if (window.showView) window.showView('chat');
    const chatInput = document.getElementById('chat-input');
    const dockedInput = document.getElementById('chat-input-docked');
    if (chatInput) chatInput.value = question;
    if (dockedInput) dockedInput.value = question;
    if (input) input.value = '';
    setTimeout(() => {
        if (window.sendChatMessage) window.sendChatMessage();
    }, 0);
}

function updateSaveIndicator(state) {
    const dot = document.getElementById('journal-save-dot');
    const text = document.getElementById('journal-save-text');
    if (!dot || !text) return;

    dot.classList.remove('saving');
    if (state === 'saving') {
        dot.classList.add('saving');
        text.textContent = 'Saving…';
    } else if (state === 'saved') {
        dot.style.background = 'var(--am-success)';
        text.textContent = 'Saved';
    } else {
        dot.style.background = 'var(--am-error)';
        text.textContent = 'Save failed';
    }
}



// ─── Helpers ─────────────────────────────────────────────

function todayStr() {
    const d = new Date();
    return dateKey(d);
}

function dateKey(d) {
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

function addDays(date, days) {
    const next = new Date(date);
    next.setDate(next.getDate() + days);
    return next;
}

function parseMonth(dateStr) {
    const parts = dateStr.split('-');
    return { year: parseInt(parts[0]), month: parseInt(parts[1]) };
}

function formatDateHuman(dateStr) {
    try {
        const d = new Date(dateStr + 'T12:00:00');
        return d.toLocaleDateString('en-GB', {
            weekday: 'long',
            day: 'numeric',
            month: 'long',
            year: 'numeric'
        });
    } catch {
        return dateStr;
    }
}

function formatJournalHeading(dateStr) {
    try {
        const d = new Date(dateStr + 'T12:00:00');
        return d.toLocaleDateString('en-GB', {
            weekday: 'long',
            month: 'long',
            day: 'numeric'
        });
    } catch {
        return dateStr;
    }
}
