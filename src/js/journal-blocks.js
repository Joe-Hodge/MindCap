/* ═══════════════════════════════════════════════════════
   MINDCAP — Custom Editor.js Block Tools
   TranscriptBlock, VoiceNoteBlock, AISummaryBlock
   ═══════════════════════════════════════════════════════ */

// ─── TranscriptBlock ─────────────────────────────────────
// Renders a rich card linking to a recorded session.
// Click "View Full Session" to navigate to the session detail view.

export class TranscriptBlock {
    static get toolbox() {
        return {
            title: 'Transcript',
            icon: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4.9 19.1C1 15.2 1 8.8 4.9 4.9"/><path d="M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5"/><circle cx="12" cy="12" r="2"/><path d="M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5"/><path d="M19.1 4.9C23 8.8 23 15.1 19.1 19"/></svg>'
        };
    }

    constructor({ data }) {
        this.data = {
            sessionId: data.sessionId || '',
            title: data.title || 'Untitled Recording',
            preview: data.preview || '',
            duration: data.duration || 0,
            timestamp: data.timestamp || ''
        };
    }

    render() {
        const wrapper = document.createElement('div');
        wrapper.classList.add('journal-transcript-block');

        const durationMin = Math.floor(this.data.duration / 60);
        const durationSec = Math.floor(this.data.duration % 60);
        const durationStr = durationMin > 0 ? `${durationMin}m ${durationSec}s` : `${durationSec}s`;

        wrapper.innerHTML = `
            <div class="journal-transcript-header">
                <svg class="journal-transcript-icon" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M4.9 19.1C1 15.2 1 8.8 4.9 4.9"/>
                    <path d="M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5"/>
                    <circle cx="12" cy="12" r="2"/>
                    <path d="M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5"/>
                    <path d="M19.1 4.9C23 8.8 23 15.1 19.1 19"/>
                </svg>
                <span class="journal-transcript-title">${this._escape(this.data.title)}</span>
            </div>
            <div class="journal-transcript-meta">
                ${this.data.timestamp ? `<span>⏱ ${this._escape(this.data.timestamp)}</span>` : ''}
                <span>🕐 ${durationStr}</span>
            </div>
            ${this.data.preview ? `<div class="journal-transcript-preview">${this._escape(this.data.preview)}</div>` : ''}
            <a class="journal-transcript-link" data-session-id="${this._escape(this.data.sessionId)}">
                View Full Session
                <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M7 7h10v10"/><path d="M7 17 17 7"/></svg>
            </a>
        `;

        // Navigate to session detail on link click
        const link = wrapper.querySelector('.journal-transcript-link');
        if (link) {
            link.addEventListener('click', (e) => {
                e.preventDefault();
                e.stopPropagation();
                const sid = link.getAttribute('data-session-id');
                if (sid && window.__mindcap && window.__mindcap.openSession) {
                    window.__mindcap.openSession(sid);
                }
            });
        }

        return wrapper;
    }

    save(blockContent) {
        return this.data;
    }

    static get isReadOnlySupported() {
        return true;
    }

    _escape(str) {
        const div = document.createElement('div');
        div.textContent = str;
        return div.innerHTML;
    }
}


// ─── VoiceNoteBlock ──────────────────────────────────────
// Compact single-line block for dictation snippets.
// Visually muted with gold accent — ambient work log.

export class VoiceNoteBlock {
    static get toolbox() {
        return {
            title: 'Voice Note',
            icon: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/></svg>'
        };
    }

    constructor({ data }) {
        this.data = {
            text: data.text || '',
            timestamp: data.timestamp || ''
        };
    }

    render() {
        const wrapper = document.createElement('div');
        wrapper.classList.add('journal-voicenote-block');
        wrapper.innerHTML = `
            <svg class="journal-voicenote-icon" width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/>
                <path d="M19 10v2a7 7 0 0 1-14 0v-2"/>
                <line x1="12" x2="12" y1="19" y2="22"/>
            </svg>
            <span class="journal-voicenote-time">${this._escape(this.data.timestamp)}</span>
            <span class="journal-voicenote-text">${this._escape(this.data.text)}</span>
        `;
        return wrapper;
    }

    save(blockContent) {
        return this.data;
    }

    static get isReadOnlySupported() {
        return true;
    }

    _escape(str) {
        const div = document.createElement('div');
        div.textContent = str;
        return div.innerHTML;
    }
}


// ─── AISummaryBlock ──────────────────────────────────────
// Renders AI-generated summaries inline with a subtle gold tint.

export class AISummaryBlock {
    static get toolbox() {
        return {
            title: 'AI Summary',
            icon: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z"/></svg>'
        };
    }

    constructor({ data }) {
        this.data = {
            content: data.content || '',
            sessionId: data.sessionId || ''
        };
    }

    render() {
        const wrapper = document.createElement('div');
        wrapper.classList.add('journal-aisummary-block');
        wrapper.innerHTML = `
            <div class="journal-aisummary-header">
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z"/>
                </svg>
                AI Summary
            </div>
            <div class="journal-aisummary-content">${this._renderMarkdown(this.data.content)}</div>
        `;
        return wrapper;
    }

    save(blockContent) {
        return this.data;
    }

    static get isReadOnlySupported() {
        return true;
    }

    _renderMarkdown(text) {
        // Simple markdown-ish rendering for bullet points
        if (!text) return '';
        return text
            .split('\n')
            .map(line => {
                line = line.trim();
                if (line.startsWith('- ') || line.startsWith('* ')) {
                    return `<li>${this._escape(line.slice(2))}</li>`;
                }
                return this._escape(line);
            })
            .join('\n')
            .replace(/((<li>.*<\/li>\n?)+)/g, '<ul>$1</ul>');
    }

    _escape(str) {
        const div = document.createElement('div');
        div.textContent = str;
        return div.innerHTML;
    }
}
