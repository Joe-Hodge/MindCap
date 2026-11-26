import { test } from 'node:test';
import assert from 'node:assert';

// Mock window for Tauri API
global.window = {
    __TAURI__: {
        core: {
            invoke: () => Promise.resolve()
        },
        event: {
            listen: () => Promise.resolve()
        }
    }
};

const ledgerModule = await import('../src/js/ledger.js');
const formatLedgerResults = ledgerModule.formatLedgerResults;

test('formatLedgerResults outputs correct HTML for session matches', (t) => {
    const results = [
        {
            source_type: 'session',
            distance: 0.1,
            text: 'We discussed the upcoming launch.'
        }
    ];
    
    const html = formatLedgerResults(results);
    
    // Check for correct match percentage (1 - distance)
    assert.match(html, /90.0% match/);
    
    // Check for correct label
    assert.match(html, /Meeting Note/);
    
    // Check for content
    assert.match(html, /upcoming launch/);
});

test('formatLedgerResults outputs correct HTML for screen context matches', (t) => {
    const results = [
        {
            source_type: 'ledger_event',
            distance: 0.2,
            text: 'Browsing pricing page.'
        }
    ];
    
    const html = formatLedgerResults(results);
    
    // Check for correct match percentage
    assert.match(html, /80.0% match/);
    
    // Check for correct label
    assert.match(html, /Screen Context/);
    
    // Check for content
    assert.match(html, /pricing page/);
});

test('formatLedgerResults escapes HTML tags in text content', (t) => {
    const results = [
        {
            source_type: 'session',
            distance: 0.05,
            text: '<script>alert(1)</script>'
        }
    ];
    
    const html = formatLedgerResults(results);
    
    // Check for escaped tags
    assert.match(html, /&lt;script>alert\(1\)&lt;\/script>/);
});
