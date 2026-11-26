import test from 'node:test';
import assert from 'node:assert';

// Extremely basic DOM shim for Node tests
global.document = {
    _elements: {},
    getElementById: function(id) {
        if (!this._elements[id]) {
            this._elements[id] = { id, innerHTML: '', querySelectorAll: () => [] };
        }
        return this._elements[id];
    },
    querySelector: function(sel) {
        // Just return a dummy element for the list
        return { innerHTML: '', querySelectorAll: () => [] };
    },
    createElement: function(tag) {
        return {
            _text: '',
            set textContent(v) { this._text = v; },
            get innerHTML() {
                return String(this._text)
                    .replace(/&/g, '&amp;')
                    .replace(/</g, '&lt;')
                    .replace(/>/g, '&gt;')
                    .replace(/"/g, '&quot;')
                    .replace(/'/g, '&#039;');
            }
        };
    }
};

// Now we can import the renderer (which expects document to exist)
import { renderHomeDateRail, renderHomeBrief, renderFocusSignals } from '../src/js/home-renderer.js';

test('Day Index stacked markup', (t) => {
    document._elements = {};
    const container = document.getElementById('calendar-rolodex');

    renderHomeDateRail({
        date: '2026-05-13',
        snapshot: { stats: { capturesToday: 10 }, recentSessions: [] },
        ledgerStatus: { enabled: true },
        onSelectDate: () => {},
        onPlanBlock: () => {},
        onToday: () => {}
    });

    const html = container.innerHTML;
    assert.ok(html.includes('home-day-index-title'), 'should contain title wrapper');
    assert.ok(html.includes('home-day-stack'), 'should contain stack wrapper');
    assert.ok(html.includes('home-day-card'), 'should render day cards');
});

test('Brief markup', (t) => {
    document._elements = {};
    const container = document.getElementById('home-brief');

    renderHomeBrief({
        headline: 'Test Brief',
        detail: 'This is a test brief detail.',
        metadata: 'Metadata here',
        ask: 'Ask something'
    });

    const html = container.innerHTML;
    assert.ok(html.includes('Test Brief'), 'should contain headline');
    assert.ok(html.includes('This is a test brief detail.'), 'should contain detail');
    assert.ok(html.includes('Ask something'), 'should contain ask button text');
});

test('Focus Signal feed limits and empty state', (t) => {
    document._elements = {};
    const feed = document.getElementById('home-context-feed');

    // Test empty
    renderFocusSignals([], { enabled: true });
    assert.ok(feed.innerHTML.includes('No focus signals yet'), 'should show empty state');
    
    // Test limit (should max at 4)
    const cards = Array(6).fill({
        title: 'Title',
        endTime: '12:00',
        app: 'App',
        captureCount: 5,
        summary: 'Sum',
        tokens: []
    });
    
    renderFocusSignals(cards, { enabled: true });
    // Count how many 'home-focus-card' occurrences are in innerHTML
    const cardCount = (feed.innerHTML.match(/home-focus-card/g) || []).length;
    assert.strictEqual(cardCount, 4, 'should only render up to 4 focus cards');
});
