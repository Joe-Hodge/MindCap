/* ═══════════════════════════════════════════════════════
   MINDCAP — Chat with Notes
   RAG-style Q&A over meeting history.
   ═══════════════════════════════════════════════════════ */

import * as state from './state.js';
import * as api from './api.js';
import { escapeHtml, formatDate, renderMarkdown } from './utils.js';
import { loadUsageStatus } from './settings.js';

// ─── Chat Container Helpers ──────────────────────────

function getChatContainer() {
    return document.getElementById('chat-container');
}

function isChatting() {
    const container = getChatContainer();
    return container && container.classList.contains('is-chatting');
}

function getActiveInput() {
    if (isChatting()) return document.getElementById('chat-input-docked');
    return document.getElementById('chat-input');
}

function getActiveSendBtn() {
    if (isChatting()) return document.getElementById('chat-send-btn-docked');
    return document.getElementById('chat-send-btn');
}

function getActiveScope() {
    if (isChatting()) return document.getElementById('chat-scope-select-docked');
    return document.getElementById('chat-scope-select');
}

// ─── Label Scoping ───────────────────────────────────

export async function loadChatLabels() {
    try {
        const labels = await api.getAllLabels();

        ['chat-scope-select', 'chat-scope-select-docked'].forEach(id => {
            const select = document.getElementById(id);
            if (!select) return;
            const current = select.value;
            select.innerHTML = '<option value="">All local memory</option>';
            labels.forEach(l => {
                const opt = document.createElement('option');
                opt.value = l;
                opt.textContent = l;
                select.appendChild(opt);
            });
            select.value = current || '';
        });
    } catch (e) {
        console.error('Failed to load chat labels:', e);
    }
}

// ─── Chat Mode ───────────────────────────────────────

export function scrollChatToBottom() {
    const container = document.getElementById('chat-messages');
    if (container) requestAnimationFrame(() => { container.scrollTop = container.scrollHeight; });
}

function enterChatMode() {
    const container = getChatContainer();
    if (!container || container.classList.contains('is-chatting')) return;
    container.classList.add('is-chatting');

    const omniScope = document.getElementById('chat-scope-select');
    const dockedScope = document.getElementById('chat-scope-select-docked');
    if (omniScope && dockedScope) dockedScope.value = omniScope.value;

    const dockedInput = document.getElementById('chat-input-docked');
    if (dockedInput) requestAnimationFrame(() => dockedInput.focus());
}

// ─── Message Rendering ───────────────────────────────

function sanitizeAssistantText(text) {
    if (!text) return '';
    let cleaned = String(text).trim();
    let usedFinalMarker = false;

    for (const marker of ['Final Response:', 'Final Answer:', 'Answer:']) {
        const idx = cleaned.lastIndexOf(marker);
        if (idx >= 0) {
            const after = cleaned.slice(idx + marker.length).trim();
            if (after) {
                cleaned = after;
                usedFinalMarker = true;
                break;
            }
        }
    }

    const hiddenMarkers = [
        'Thinking Process:',
        'Analyze the Request:',
        'Analyze the Input Data:',
        'Evaluate the Question:',
        'Drafting the Response:',
    ];

    if (!usedFinalMarker && hiddenMarkers.some(marker => cleaned.includes(marker))) {
        cleaned = '';
    }

    return cleaned || 'I do not have enough relevant context in your local notes to answer that yet.';
}

function renderChatMessages() {
    const container = document.getElementById('chat-messages');
    if (!container) return;

    container.innerHTML = '';

    state.chatHistory.forEach(msg => {
        const bubble = document.createElement('div');
        bubble.className = `chat-bubble ${msg.role}`;

        if (msg.role === 'user') {
            bubble.textContent = msg.content;
        } else {
            bubble.innerHTML = renderMarkdown(sanitizeAssistantText(msg.content));

            if (msg.sources && msg.sources.length > 0) {
                const citations = document.createElement('div');
                citations.className = 'chat-citations';
                citations.innerHTML = '<span class="chat-citations-label">Sources:</span> ' +
                    msg.sources.map(s => {
                        if (s.source === 'ledger') {
                            return `<span class="chat-citation" title="Screen context">${escapeHtml(s.title || 'Screen context')}</span>`;
                        }
                        return `<span class="chat-citation" onclick="window.__mindcap.openSession('${s.id}')" title="Open session">${escapeHtml(s.title || 'Untitled')} \u00B7 ${formatDate(s.date)}</span>`;
                    }).join('');
                bubble.appendChild(citations);
            }
        }

        container.appendChild(bubble);
    });

    scrollChatToBottom();
}

function showChatLoading() {
    const container = document.getElementById('chat-messages');
    if (!container) return;
    const loader = document.createElement('div');
    loader.className = 'chat-bubble ai chat-loading';
    loader.innerHTML = '<span class="spinner"></span> <span class="chat-loading-text">Searching your notes\u2026</span>';
    container.appendChild(loader);
    scrollChatToBottom();
}

function hideChatLoading() {
    document.querySelectorAll('.chat-loading').forEach(l => l.remove());
}

// ─── Send Message ────────────────────────────────────

export async function sendChatMessage() {
    if (state.chatLoading) return;

    const input = getActiveInput();
    const question = input ? input.value.trim() : '';
    if (!question) return;

    const scopeSelect = getActiveScope();
    const scope = scopeSelect ? scopeSelect.value : '';

    if (!isChatting()) enterChatMode();

    const completedHistory = state.chatHistory
        .filter(msg => !msg._isStreaming)
        .map(msg => ({
            role: msg.role === 'ai' ? 'assistant' : msg.role,
            content: msg.content || '',
        }));

    const history = [...state.chatHistory, { role: 'user', content: question }];
    state.setChatHistory(history);
    renderChatMessages();
    if (input) input.value = '';

    state.setChatLoading(true);
    const dockedInput = document.getElementById('chat-input-docked');
    const dockedBtn = document.getElementById('chat-send-btn-docked');
    if (dockedInput) dockedInput.disabled = true;
    if (dockedBtn) dockedBtn.disabled = true;
    showChatLoading();

    try {
        if (!window.__MIndCapEvents) window.__MIndCapEvents = {};
        const oldHandler = window.__MIndCapEvents.chatGenerationChunk;
        window.__MIndCapEvents.chatGenerationChunk = (payload) => {
            hideChatLoading(); // ensure loader is gone
            const container = document.getElementById('chat-messages');
            const bubbles = container.querySelectorAll('.chat-bubble.ai');
            
            if (state.chatHistory.length > 0 && state.chatHistory[state.chatHistory.length - 1]._isStreaming) {
                const newHistory = [...state.chatHistory];
                newHistory[newHistory.length - 1].content += payload.chunk;
                state.setChatHistory(newHistory);
                
                const lastBubble = bubbles[bubbles.length - 1];
                if (lastBubble) {
                    lastBubble.innerHTML = renderMarkdown(sanitizeAssistantText(newHistory[newHistory.length - 1].content));
                }
            } else {
                const newHistory = [...state.chatHistory, { role: 'ai', content: payload.chunk, _isStreaming: true }];
                state.setChatHistory(newHistory);
                
                const lastBubble = document.createElement('div');
                lastBubble.className = 'chat-bubble ai';
                lastBubble.innerHTML = renderMarkdown(sanitizeAssistantText(payload.chunk));
                container.appendChild(lastBubble);
            }
            scrollChatToBottom();
        };

        const data = await api.chatAsk(question, scope, completedHistory);
        window.__MIndCapEvents.chatGenerationChunk = oldHandler;
        
        hideChatLoading();

        // Remove the streaming message since `data.answer` has the full text + sources
        const newHistory = state.chatHistory.filter(msg => !msg._isStreaming);

        if (data.error) {
            newHistory.push({ role: 'ai', content: `\u26A0 ${data.error}`, sources: [] });
        } else {
            newHistory.push({ role: 'ai', content: sanitizeAssistantText(data.answer), sources: data.sources || [] });
            loadUsageStatus();
        }
        state.setChatHistory(newHistory);
        renderChatMessages();
    } catch (e) {
        window.__MIndCapEvents.chatGenerationChunk = null;
        hideChatLoading();
        // remove the streaming one from state since data.answer fails to complete
        const newHistory = state.chatHistory.filter(msg => !msg._isStreaming);
        newHistory.push({ role: 'ai', content: '\u26A0 Something went wrong. Please check the logs.', sources: [] });
        state.setChatHistory(newHistory);
        renderChatMessages();
        console.error('Chat error:', e);
    } finally {
        state.setChatLoading(false);
        if (dockedInput) dockedInput.disabled = false;
        if (dockedBtn) dockedBtn.disabled = false;
        if (dockedInput) dockedInput.focus();
    }
}

export function askSuggestion(btn) {
    const text = btn.textContent.replace(/^\u25A0\s*/, '').trim();
    const input = getActiveInput();
    if (input) {
        input.value = text;
        sendChatMessage();
    }
}
