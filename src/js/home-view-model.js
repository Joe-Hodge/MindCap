function todayKey() {
    const d = new Date();
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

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
        { startHour: 9, label: '09:00 Focus', prompt: `Plan my 09:00 focus block for ${weekday}.` },
        { startHour: 13, label: '13:00 Review', prompt: `Review the most important context from ${weekday}.` },
        { startHour: 16.5, label: '16:30 Wrap', prompt: `Summarize what changed by the end of ${weekday}.` },
    ];
}

// ── Day Planner (localStorage-backed time blocks) ──

const PLANNER_KEY = 'mindcap-dayplan';
const BLOCK_COLORS = ['forest', 'gold', 'indigo', 'crimson', 'amber'];

export function plannerStorageKey(date, demoMode = Boolean(globalThis.window?.__MINDCAP_DEMO)) {
    return `${demoMode ? 'mindcap-demo-planner' : PLANNER_KEY}-${date}`;
}

export function getDayPlan(date = todayKey()) {
    try {
        const raw = localStorage.getItem(plannerStorageKey(date));
        return raw ? JSON.parse(raw) : [];
    } catch { return []; }
}

export function saveDayPlan(date, blocks) {
    localStorage.setItem(plannerStorageKey(date), JSON.stringify(blocks));
}

export function addTimeBlock(date, startHour, label = '') {
    const blocks = getDayPlan(date);
    const id = `${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
    const colorIndex = blocks.length % BLOCK_COLORS.length;
    blocks.push({
        id,
        startHour,
        durationHours: 1,
        label: label || 'Focus block',
        color: BLOCK_COLORS[colorIndex],
    });
    blocks.sort((a, b) => a.startHour - b.startHour);
    saveDayPlan(date, blocks);
    return blocks;
}

export function removeTimeBlock(date, blockId) {
    const blocks = getDayPlan(date).filter(b => b.id !== blockId);
    saveDayPlan(date, blocks);
    return blocks;
}

export function updateTimeBlock(date, blockId, updates) {
    const blocks = getDayPlan(date).map(b =>
        b.id === blockId ? { ...b, ...updates } : b
    );
    saveDayPlan(date, blocks);
    return blocks;
}

function eventTime(value) {
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return '';
    return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false });
}

const CHROME_TOKENS = new Set([
    'back',
    'forward',
    'reload',
    'close',
    'minimize',
    'minimise',
    'maximize',
    'maximise',
    'restore',
    'file',
    'edit',
    'view',
    'window',
    'help',
    'hide sidebar',
    'address and search bar',
    'bookmark this tab',
    'web content',
    'untitled',
    'arrow_back',
    'arrow_forward',
    'dock_to_right',
    'leaf edge 3.0',
    'collapse all',
    'open editor',
    'plugins',
    'automations',
    'projects',
]);

function splitTokens(text = '') {
    const seen = new Set();
    return String(text)
        .split('|')
        .map(token => token.trim())
        .filter(token => token.length > 2 && token.length < 64)
        .filter(token => !CHROME_TOKENS.has(token.toLowerCase()))
        .filter(token => {
            const key = token.toLowerCase();
            if (seen.has(key)) return false;
            seen.add(key);
            return true;
        });
}

export function summarizeApps(captures = []) {
    const counts = new Map();
    captures.forEach(capture => {
        const app = capture.app_exe || 'Unknown app';
        counts.set(app, (counts.get(app) || 0) + 1);
    });

    return Array.from(counts.entries())
        .map(([app, count]) => ({ app, count }))
        .sort((a, b) => b.count - a.count || a.app.localeCompare(b.app))
        .slice(0, 5);
}

export function buildHomeFocusCards(captures = [], limit = 4) {
    const groups = new Map();

    [...captures]
        .sort((a, b) => String(a.timestamp || '').localeCompare(String(b.timestamp || '')))
        .forEach(capture => {
            const app = capture.app_exe || 'Unknown app';
            const title = capture.window_title || app;
            const key = `${app}::${title}`;
            const group = groups.get(key) || {
                app,
                title,
                captureCount: 0,
                startTime: eventTime(capture.timestamp),
                endTime: eventTime(capture.timestamp),
                tokens: [],
            };

            group.captureCount += 1;
            group.endTime = eventTime(capture.timestamp);
            splitTokens(capture.text_content).forEach(token => {
                const lower = token.toLowerCase();
                const isDuplicate = group.tokens.some(existing => existing.toLowerCase() === lower);
                const isTitleNoise = lower === title.toLowerCase() || lower === app.toLowerCase();
                if (!isDuplicate && !isTitleNoise && group.tokens.length < 10) {
                    group.tokens.push(token);
                }
            });
            groups.set(key, group);
        });

    return Array.from(groups.values())
        .sort((a, b) => b.captureCount - a.captureCount || b.endTime.localeCompare(a.endTime))
        .slice(0, limit)
        .map(group => ({
            ...group,
            memoryTitle: group.tokens[0] || group.title,
            summary: group.tokens.length
                ? group.tokens.slice(1, 4).join(' / ') || group.tokens[0]
                : `${group.captureCount} text captures`,
        }));
}

export function buildHomeBrief({ sessions = [], captures = [], focusCards = buildHomeFocusCards(captures), date = todayKey() } = {}) {
    const todaySessions = sessions.filter(session => String(session.date || '').startsWith(date));
    const apps = summarizeApps(captures);
    const topFocus = focusCards[0];
    const topApps = apps.slice(0, 3).map(item => item.app);

    const headline = topFocus
        ? `You have mostly been in ${topFocus.title}.`
        : todaySessions.length
            ? `${todaySessions.length} meeting${todaySessions.length === 1 ? '' : 's'} recorded today`
            : 'MindCap is ready to build today\'s local memory';

    const latestApp = captures[captures.length - 1]?.app_exe || 'none yet';
    const metadata = captures.length
        ? `Today includes ${captures.length} screen captures across ${apps.length} app${apps.length === 1 ? '' : 's'}. ${todaySessions.length ? `${todaySessions.length} meeting${todaySessions.length === 1 ? '' : 's'} linked to today.` : 'No meetings were detected.'} Latest activity came from ${latestApp}.`
        : 'No screen context has been captured yet.';

    const detail = topFocus
        ? `Most captured context relates to ${topFocus.app}${topFocus.summary ? `: ${topFocus.summary}.` : '.'}`
        : captures.length
            ? `${captures.length} local text captures across ${apps.length} app${apps.length === 1 ? '' : 's'}.`
            : 'Start recording or enable Screen Context to populate this brief.';

    return {
        headline,
        detail,
        bullets: [
            `${captures.length} screen text capture${captures.length === 1 ? '' : 's'} today`,
            topApps.length ? `Active apps: ${topApps.join(', ')}` : 'No active app context yet',
            todaySessions.length ? `${todaySessions.length} meeting${todaySessions.length === 1 ? '' : 's'} linked to today` : 'No meetings recorded today',
        ],
        metadata,
        ask: topFocus
            ? `Summarize what mattered`
            : 'Ask: "What should I capture next?"',
    };
}

function latestContextDate(sessions = [], captures = []) {
    const dates = [
        ...sessions.map(session => String(session.date || '').slice(0, 10)),
        ...captures.map(capture => String(capture.timestamp || '').slice(0, 10)),
    ].filter(date => /^\d{4}-\d{2}-\d{2}$/.test(date));
    return dates.sort().at(-1) || todayKey();
}

export function buildHomeSnapshot({ sessions = [], captures = [], ledgerEnabled = false, date = latestContextDate(sessions, captures) } = {}) {
    const todaySessions = sessions.filter(session => String(session.date || '').startsWith(date));
    
    const daySessions = [...todaySessions]
        .sort((a, b) => String(b.date || '').localeCompare(String(a.date || '')));
        
    const dayCaptures = captures
        .filter(capture => String(capture.timestamp || '').startsWith(date))
        .sort((a, b) => String(b.timestamp || '').localeCompare(String(a.timestamp || '')))
        .map(capture => ({ ...capture, time: eventTime(capture.timestamp) }));

    const apps = summarizeApps(captures);
    const recentSessions = [...sessions]
        .sort((a, b) => String(b.date || '').localeCompare(String(a.date || '')))
        .slice(0, 5);
    const recentCaptures = [...captures]
        .sort((a, b) => String(b.timestamp || '').localeCompare(String(a.timestamp || '')))
        .slice(0, 6)
        .map(capture => ({ ...capture, time: eventTime(capture.timestamp) }));

    const focusCards = buildHomeFocusCards(captures);

    return {
        date,
        ledgerEnabled,
        stats: {
            meetingsToday: todaySessions.length,
            capturesToday: captures.length,
            appsToday: apps.length,
            latestApp: captures[captures.length - 1]?.app_exe || 'None',
        },
        apps,
        daySessions,
        dayCaptures,
        recentSessions,
        recentCaptures,
        focusCards,
        brief: buildHomeBrief({ sessions, captures, focusCards, date }),
    };
}

export function buildPromptSuggestions({ sessions = [], captures = [] } = {}) {
    const prompts = [
        'Summarize today from meetings and screen context',
        'What needs my attention next?',
        'Find decisions and action items from today',
    ];

    summarizeApps(captures).slice(0, 2).forEach(({ app }) => {
        prompts.push(`What did I do in ${app}?`);
    });

    const latestSession = [...sessions]
        .sort((a, b) => String(b.date || '').localeCompare(String(a.date || '')))[0];
    if (latestSession?.title) {
        prompts.push(`What changed after ${latestSession.title}?`);
    }

    return prompts.slice(0, 6);
}
