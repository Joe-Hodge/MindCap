/* ═══════════════════════════════════════════════════════
   MINDCAP — Utility Functions
   Formatting, escaping, markdown rendering, toast.
   ═══════════════════════════════════════════════════════ */

// ─── HTML Escaping ──────────────────────────────────────

export function escapeHtml(str) {
    if (!str) return '';
    const div = document.createElement('div');
    div.textContent = str;
    return div.innerHTML;
}

export function escapeAttr(str) {
    return str.replace(/'/g, "\\'").replace(/"/g, '&quot;');
}

// ─── Date / Duration Formatting ─────────────────────────

export function formatDate(dateStr) {
    if (!dateStr) return 'Unknown';
    try {
        const parts = dateStr.split(' ');
        const dateParts = parts[0].split('-');
        const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun',
                       'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
        const month = months[parseInt(dateParts[1]) - 1] || dateParts[1];
        const day = parseInt(dateParts[2]);
        const time = parts[1] ? parts[1].substring(0, 5) : '';
        return `${month} ${day}, ${dateParts[0]}${time ? ' \u00b7 ' + time : ''}`;
    } catch (e) {
        return dateStr;
    }
}

export function formatDuration(seconds) {
    if (!seconds || seconds <= 0) return '< 1 min';
    const m = Math.floor(seconds / 60);
    const s = Math.round(seconds % 60);
    if (m === 0) return `${s}s`;
    return `${m}m ${s}s`;
}

export function formatType(type) {
    const types = {
        'general': 'General',
        'client': 'Client Call',
        'standup': 'Standup',
        'interview': 'Interview',
    };
    return types[type] || type;
}

export function formatElapsed(ts) {
    if (!ts) return '0:00';
    const elapsed = Math.floor((Date.now() - ts) / 1000);
    const m = Math.floor(elapsed / 60);
    const s = elapsed % 60;
    return `${m}:${s.toString().padStart(2, '0')}`;
}

// ─── Markdown Rendering ────────────────────────────────

export function renderMarkdown(text) {
    const rendered = text
        .replace(/```(\w*)\n?([\s\S]*?)```/g, '<pre class="md-code"><code>$2</code></pre>')
        .replace(/`([^`]+)`/g, '<code class="md-inline-code">$1</code>')
        .replace(/^---+$/gm, '<hr class="md-hr">')
        .replace(/^### (.*$)/gm, '<h3>$1</h3>')
        .replace(/^## (.*$)/gm, '<div class="notes-section-rule"></div><h2>$1</h2>')
        .replace(/^# (.*$)/gm, '<h1>$1</h1>')
        .replace(/\*\*(.*?)\*\*/g, '<strong>$1</strong>')
        .replace(/\*(.*?)\*/g, '<em>$1</em>')
        .replace(/^- \[ \] (.*$)/gm, '<div style="margin-left:1rem;">\u2610 $1</div>')
        .replace(/^- \[x\] (.*$)/gm, '<div style="margin-left:1rem;">\u2611 $1</div>')
        .replace(/^\d+\. (.*$)/gm, '<div style="margin-left:1rem;">$1</div>')
        .replace(/^- (.*$)/gm, '<div style="margin-left:1rem;">\u2022 $1</div>')
        .replace(/\n\n/g, '<br><br>')
        .replace(/\n/g, '<br>');

    return '<div class="notes-crest"></div>' + rendered;
}

// ─── Toast ─────────────────────────────────────────────

let toastTimeout = null;

export function showToast(message) {
    const toast = document.getElementById('toast');
    toast.textContent = message;
    toast.classList.add('visible');

    if (toastTimeout) clearTimeout(toastTimeout);
    toastTimeout = setTimeout(() => {
        toast.classList.remove('visible');
    }, 3000);
}
