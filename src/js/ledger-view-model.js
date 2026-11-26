function toTime(value) {
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return '';
    return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false });
}

export function extractTokenPreview(text, limit = 12) {
    if (!text) return [];

    const seen = new Set();
    const tokens = String(text)
        .split('|')
        .map(fragment => fragment.trim())
        .filter(fragment => fragment.length > 2 && fragment.length < 48)
        .filter(fragment => {
            const key = fragment.toLowerCase();
            if (seen.has(key)) return false;
            seen.add(key);
            return true;
        });

    return tokens.slice(0, limit);
}

export function buildLedgerGroups(events = []) {
    const groups = [];
    let currentGroup = null;

    for (const event of events) {
        const title = event.window_title || 'Untitled window';
        const exe = event.app_exe || 'Unknown app';

        if (!currentGroup || currentGroup.title !== title || currentGroup.exe !== exe) {
            currentGroup = {
                title,
                exe,
                startTime: toTime(event.timestamp),
                endTime: toTime(event.timestamp),
                captureCount: 0,
                tokens: [],
                rawText: [],
            };
            groups.push(currentGroup);
        }

        currentGroup.endTime = toTime(event.timestamp);
        currentGroup.captureCount += 1;

        const content = String(event.text_content || '').trim();
        if (content && !currentGroup.rawText.includes(content)) {
            currentGroup.rawText.push(content);
            const nextTokens = extractTokenPreview(content);
            nextTokens.forEach(token => {
                if (!currentGroup.tokens.includes(token) && currentGroup.tokens.length < 18) {
                    currentGroup.tokens.push(token);
                }
            });
        }
    }

    return groups;
}

export function buildActivityStats(events = [], groups = buildLedgerGroups(events)) {
    const apps = new Set(events.map(event => event.app_exe).filter(Boolean));
    const latest = events[events.length - 1];

    return {
        captures: events.length,
        apps: apps.size,
        focusShifts: groups.length,
        latestApp: latest?.app_exe || 'None',
    };
}

export function buildSuggestedPrompts(events = []) {
    const apps = Array.from(new Set(events.map(event => event.app_exe).filter(Boolean))).slice(0, 3);
    const prompts = [
        'Summarize what I worked on today',
        'What changed since my last meeting?',
        'Find decisions and action items from today',
    ];

    apps.forEach(app => prompts.push(`What did I do in ${app}?`));
    return prompts.slice(0, 6);
}
