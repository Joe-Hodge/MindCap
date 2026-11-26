/* ═══════════════════════════════════════════════════════
   MINDCAP — Note Actions
   Transcription, note generation, refinement, export, copy.
   ═══════════════════════════════════════════════════════ */

import * as state from './state.js';
import * as api from './api.js';
import { renderMarkdown, showToast } from './utils.js';
import { loadUsageStatus } from './settings.js';
import { openSession } from './sessions.js';

const REASONING_MARKERS = [
    'Thinking Process:',
    'Analyze the Request:',
    'Analyze the Input Transcript:',
    'Analyze the Input Data:',
    'Drafting the Content:',
    'Drafting the Response:',
    'Self-Correction',
    'Final Polish:',
    'Review against Constraints:',
];

function stripLeadingReasoning(markdown, complete = false) {
    if (!markdown) return '';

    let text = markdown.replace(/\r\n/g, '\n');

    while (true) {
        const start = text.search(/<think>/i);
        if (start === -1) break;
        const rest = text.slice(start);
        const endRel = rest.search(/<\/think>/i);
        if (endRel === -1) return text.slice(0, start).trimEnd();
        text = text.slice(0, start) + text.slice(start + endRel + '</think>'.length);
    }

    const trimmedStart = text.trimStart().replace(/^["'`]+/, '').trimStart();
    const startsWithReasoning = REASONING_MARKERS.some(marker => trimmedStart.startsWith(marker));
    if (!startsWithReasoning) return text;

    const titleMatch = text.match(/^#\s+\S.*$/m);
    if (titleMatch && typeof titleMatch.index === 'number') {
        return text.slice(titleMatch.index).trimStart();
    }

    for (const marker of ['Final Response:', 'Final Answer:', 'Final Notes:', 'Answer:']) {
        const idx = text.lastIndexOf(marker);
        if (idx !== -1) {
            const finalText = text.slice(idx + marker.length).trimStart();
            if (finalText) return finalText;
        }
    }

    return complete ? '' : '';
}

// ─── Retroactive Transcription ────────────────────────

export async function retroTranscribe() {
    if (!state.currentSessionId) return;
    const btn = document.getElementById('retro-transcribe-btn');
    btn.disabled = true;
    btn.innerHTML = '<span class="spinner"></span> Transcribing\u2026';

    try {
        const data = await api.retroTranscribe(state.currentSessionId);
        if (data.success) {
            const progressContainer = document.getElementById('transcription-progress');
            if (progressContainer) {
                progressContainer.innerHTML = `
                    <div class="progress-bar-container">
                        <div class="progress-bar-fill" id="transcription-bar-fill" style="width: 0%"></div>
                    </div>
                    <div class="progress-status" id="transcription-status">Starting transcription\u2026</div>
                `;
                progressContainer.style.display = 'block';
            }

            let attempts = 0;
            const pollInterval = setInterval(async () => {
                attempts++;
                try {
                    const progress = await api.getTranscriptionProgress(state.currentSessionId);
                    const fill = document.getElementById('transcription-bar-fill');
                    const status = document.getElementById('transcription-status');

                    if (fill) fill.style.width = `${progress.percent}%`;
                    if (status) {
                        const msg = progress.message ? progress.message : "Processing\u2026";
                        status.textContent = `${msg} (${progress.percent}%)`;
                    }

                    if (progress.stage === "complete") {
                        clearInterval(pollInterval);
                        if (progressContainer) progressContainer.style.display = 'none';
                        showToast('Transcription complete!');
                        openSession(state.currentSessionId);
                    } else if (progress.stage === "error") {
                        clearInterval(pollInterval);
                        showToast(`Error: ${progress.message || 'Transcription failed'}`);
                        btn.disabled = false;
                        btn.innerHTML = 'Transcribe';
                    } else if (progress.stage === "stale") {
                        showToast('Transcription may have stalled \u2014 check the logs.');
                    } else if (attempts > 300) {
                        clearInterval(pollInterval);
                        btn.disabled = false;
                        btn.innerHTML = 'Transcribe';
                        showToast('Transcription took too long. Check the logs.');
                    }
                } catch (e) {
                    console.error("Polling error:", e);
                }
            }, 2000);
        } else {
            showToast(`Error: ${data.error}`);
            btn.disabled = false;
            btn.innerHTML = 'Transcribe';
        }
    } catch (e) {
        showToast('Transcription failed to start');
        btn.disabled = false;
        btn.innerHTML = 'Transcribe';
        console.error(e);
    }
}

// ─── Note Generation ─────────────────────────────────

export async function generateNotes() {
    if (!state.currentSessionId) return;
    const btn = document.getElementById('generate-notes-btn');
    btn.disabled = true;
    btn.innerHTML = '<span class="spinner"></span> Generating notes\u2026';

    const notesContainer = document.getElementById('notes-content');
    const emptyState = document.getElementById('empty-notes-state');
    
    if (emptyState) emptyState.style.display = 'none';
    if (notesContainer) {
        notesContainer.style.display = 'block';
        notesContainer.innerHTML = '<div class="typing-indicator"><i>AI is thinking...</i></div>';
    }

    // ── Streaming Typewriter — Ink Drying Effect ─────────
    let chunkBuffer = "";         // Incoming tokens queue here
    let dryContent = "";          // Fully "dried" — rendered as dark markdown
    let dryingContent = "";       // Mid-stage — warm brown
    let wetContent = "";          // Just typed — lightest ink
    let typewriterInterval = null;
    let generationDone = false;
    let tickCount = 0;

    function getFullContent() {
        return stripLeadingReasoning(dryContent + dryingContent + wetContent, generationDone);
    }

    // Drain the buffer and render with ink-drying bands
    function startTypewriter() {
        if (typewriterInterval) return;
        typewriterInterval = setInterval(() => {
            if (chunkBuffer.length > 0) {
                // Drain faster as the buffer grows (adaptive speed)
                const speed = chunkBuffer.length > 50 ? 5 : chunkBuffer.length > 20 ? 3 : 1;
                const chars = chunkBuffer.substring(0, speed);
                chunkBuffer = chunkBuffer.substring(speed);
                wetContent += chars;

                // Every 12 ticks (~180ms), promote ink bands:
                //   drying → dry,  wet → drying,  reset wet
                tickCount++;
                if (tickCount >= 12) {
                    tickCount = 0;
                    dryContent += dryingContent;
                    dryingContent = wetContent;
                    wetContent = "";
                }

                renderInk();
            } else if (generationDone) {
                // Flush everything to final state
                clearInterval(typewriterInterval);
                typewriterInterval = null;
                dryContent = getFullContent();
                dryingContent = "";
                wetContent = "";
                if (notesContainer) {
                    notesContainer.innerHTML = renderMarkdown(dryContent);
                }
            } else {
                // Buffer empty but not done — promote what we have
                tickCount++;
                if (tickCount >= 12) {
                    tickCount = 0;
                    if (wetContent || dryingContent) {
                        dryContent += dryingContent;
                        dryingContent = wetContent;
                        wetContent = "";
                        renderInk();
                    }
                }
            }
        }, 15);
    }

    function renderInk() {
        if (!notesContainer) return;

        const visible = stripLeadingReasoning(dryContent + dryingContent + wetContent, false);
        if (!visible) {
            notesContainer.innerHTML = '<div class="typing-indicator"><i>Structuring notes...</i></div>';
            return;
        }

        const dryHtml = renderMarkdown(visible);
        const dryingHtml = '';
        const wetHtml = '';

        notesContainer.innerHTML = dryHtml + dryingHtml + wetHtml
            + '<span class="cursor-blink" id="streaming-cursor">▎</span>';

        // Keep cursor centered in the viewport
        const cursor = document.getElementById('streaming-cursor');
        if (cursor) {
            cursor.scrollIntoView({ behavior: 'smooth', block: 'center', inline: 'nearest' });
        }
    }

    // Set up the streaming chunk listener
    window.__MIndCapEvents.noteGenerationChunk = (payload) => {
        if (!payload || !payload.chunk) return;
        chunkBuffer += payload.chunk;
        startTypewriter();
    };

    // Set up the completion listener
    window.__MIndCapEvents.notesGenerated = (sessionId) => {
        if (sessionId === state.currentSessionId) {
            generationDone = true;

            // If typewriter is still running, let it finish naturally.
            // If not (buffer was empty), flush immediately.
            if (!typewriterInterval && chunkBuffer.length === 0) {
                const fullContent = getFullContent();
                if (notesContainer && fullContent) {
                    notesContainer.innerHTML = renderMarkdown(fullContent);
                }
            }

            showToast('Notes generated!');
            loadUsageStatus();
            btn.disabled = false;
            btn.innerHTML = 'Generate Notes';
            
            // Kick off asynchronous relationship intelligence extraction.
            api.extractSessionEntities(sessionId).catch(e => console.error('Entity extraction failed:', e));
            
            window.__MIndCapEvents.noteGenerationChunk = null;
            window.__MIndCapEvents.notesGenerated = null;
            window.__MIndCapEvents.notesError = null;
        }
    };

    // Set up the ERROR listener — previously missing, causing silent hangs
    window.__MIndCapEvents.notesError = (errorMsg) => {
        console.error('[MindCap] Note generation error:', errorMsg);
        showToast(`Note generation failed: ${errorMsg}`);
        btn.disabled = false;
        btn.innerHTML = 'Generate Notes';
        if (emptyState) emptyState.style.display = 'flex';
        if (notesContainer) notesContainer.innerHTML = '';
        
        window.__MIndCapEvents.noteGenerationChunk = null;
        window.__MIndCapEvents.notesGenerated = null;
        window.__MIndCapEvents.notesError = null;
    };

    try {
        const data = await api.generateNotes(state.currentSessionId);
        if (data.success) {
            showToast('Note generation started\u2026');
        } else {
            if (data.error && data.error.includes('LLM model not found')) {
                showToast('AI model needed. Download it from Settings > Local AI Models.');
            } else {
                showToast(`Error: ${data.error}`);
            }
            btn.disabled = false;
            btn.innerHTML = 'Generate Notes';
            window.__MIndCapEvents.noteGenerationChunk = null;
            window.__MIndCapEvents.notesGenerated = null;
            window.__MIndCapEvents.notesError = null;
            if (emptyState) emptyState.style.display = 'flex';
        }
    } catch (e) {
        showToast('Note generation failed to start');
        btn.disabled = false;
        btn.innerHTML = 'Generate Notes';
        console.error(e);
        window.__MIndCapEvents.noteGenerationChunk = null;
        window.__MIndCapEvents.notesGenerated = null;
        window.__MIndCapEvents.notesError = null;
    }
}

// ─── Note Refinement ─────────────────────────────────

export async function refineNotes() {
    const input = document.getElementById('refine-input');
    const btn = document.getElementById('refine-btn');
    const instruction = input.value.trim();
    const notesContainer = document.getElementById('notes-content');

    if (!instruction || !state.currentSessionId) return;

    btn.disabled = true;
    btn.innerHTML = '<span class="spinner"></span> Refining…';

    // ── Reuse streaming typewriter for refinement ────────
    let chunkBuffer = "";
    let dryContent = "";
    let dryingContent = "";
    let wetContent = "";
    let typewriterInterval = null;
    let generationDone = false;
    let tickCount = 0;

    function getFullContent() { return stripLeadingReasoning(dryContent + dryingContent + wetContent, generationDone); }
    function startTypewriter() {
        if (typewriterInterval) return;
        typewriterInterval = setInterval(() => {
            if (chunkBuffer.length > 0) {
                const speed = chunkBuffer.length > 50 ? 5 : chunkBuffer.length > 20 ? 3 : 1;
                const chars = chunkBuffer.substring(0, speed);
                chunkBuffer = chunkBuffer.substring(speed);
                wetContent += chars;
                tickCount++;
                if (tickCount >= 12) {
                    tickCount = 0;
                    dryContent += dryingContent;
                    dryingContent = wetContent;
                    wetContent = "";
                }
                renderInk();
            } else if (generationDone) {
                clearInterval(typewriterInterval);
                typewriterInterval = null;
                dryContent = getFullContent();
                dryingContent = ""; wetContent = "";
                if (notesContainer) notesContainer.innerHTML = renderMarkdown(dryContent);
            } else {
                tickCount++;
                if (tickCount >= 12) {
                    tickCount = 0;
                    if (wetContent || dryingContent) {
                        dryContent += dryingContent;
                        dryingContent = wetContent;
                        wetContent = "";
                        renderInk();
                    }
                }
            }
        }, 15);
    }

    function renderInk() {
        if (!notesContainer) return;
        const visible = stripLeadingReasoning(dryContent + dryingContent + wetContent, false);
        if (!visible) {
            notesContainer.innerHTML = '<div class="typing-indicator"><i>Refining notes...</i></div>';
            return;
        }

        const dryHtml = renderMarkdown(visible);
        const dryingHtml = '';
        const wetHtml = '';
        notesContainer.innerHTML = dryHtml + dryingHtml + wetHtml
            + '<span class="cursor-blink" id="streaming-cursor">▎</span>';
        const cursor = document.getElementById('streaming-cursor');
        if (cursor) cursor.scrollIntoView({ behavior: 'smooth', block: 'center', inline: 'nearest' });
    }

    // Show thinking state
    if (notesContainer) {
        notesContainer.innerHTML = '<div class="typing-indicator"><i>Refining notes…</i></div>';
    }

    window.__MIndCapEvents.noteGenerationChunk = (payload) => {
        if (!payload || !payload.chunk) return;
        chunkBuffer += payload.chunk;
        startTypewriter();
    };

    window.__MIndCapEvents.notesGenerated = (sessionId) => {
        if (sessionId === state.currentSessionId) {
            generationDone = true;
            if (!typewriterInterval && chunkBuffer.length === 0 && dryContent) {
                notesContainer.innerHTML = renderMarkdown(getFullContent());
            }
            showToast('Notes refined!');
            input.value = '';
            btn.disabled = false;
            btn.innerHTML = 'Refine';
            window.__MIndCapEvents.noteGenerationChunk = null;
            window.__MIndCapEvents.notesGenerated = null;
            window.__MIndCapEvents.notesError = null;
        }
    };

    window.__MIndCapEvents.notesError = (errorMsg) => {
        showToast(`Refinement failed: ${errorMsg}`);
        btn.disabled = false;
        btn.innerHTML = 'Refine';
        window.__MIndCapEvents.noteGenerationChunk = null;
        window.__MIndCapEvents.notesGenerated = null;
        window.__MIndCapEvents.notesError = null;
    };

    try {
        const data = await api.refineNotes(state.currentSessionId, instruction);
        if (data.error) {
            showToast(`Refinement failed: ${data.error}`);
            btn.disabled = false;
            btn.innerHTML = 'Refine';
            window.__MIndCapEvents.noteGenerationChunk = null;
            window.__MIndCapEvents.notesGenerated = null;
            window.__MIndCapEvents.notesError = null;
        }
    } catch (e) {
        showToast('Refinement failed');
        btn.disabled = false;
        btn.innerHTML = 'Refine';
        console.error(e);
        window.__MIndCapEvents.noteGenerationChunk = null;
        window.__MIndCapEvents.notesGenerated = null;
        window.__MIndCapEvents.notesError = null;
    }
}

// ─── Export & Clipboard ──────────────────────────────

export async function exportNotes(format) {
    if (!state.currentSessionId) return;
    try {
        const data = await api.exportNotes(state.currentSessionId, format || 'md');
        if (data.success) {
            showToast('Notes exported successfully');
        } else if (data.error !== 'Export cancelled.') {
            showToast(`Export failed: ${data.error}`);
        }
    } catch (e) {
        showToast('Failed to export notes');
        console.error(e);
    }
}

export async function copyNotes() {
    if (!state.currentNotes) return;
    try {
        await api.copyToClipboard(state.currentNotes);
        showToast('Notes copied to clipboard');
    } catch (e) {
        try {
            await navigator.clipboard.writeText(state.currentNotes);
            showToast('Notes copied to clipboard');
        } catch (_) {
            showToast('Failed to copy');
        }
    }
}

export async function copyTranscript() {
    if (!state.currentTranscript) return;
    try {
        await api.copyToClipboard(state.currentTranscript);
        showToast('Transcript copied to clipboard');
    } catch (e) {
        try {
            await navigator.clipboard.writeText(state.currentTranscript);
            showToast('Transcript copied to clipboard');
        } catch (_) {
            showToast('Failed to copy');
        }
    }
}
