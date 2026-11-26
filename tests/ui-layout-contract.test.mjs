import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const html = readFileSync('src/index.html', 'utf8');
const layoutCss = readFileSync('src/css/layout.css', 'utf8');
const peopleCss = readFileSync('src/css/people.css', 'utf8');

function fragmentById(id) {
  const marker = `id="${id}"`;
  const start = html.indexOf(marker);
  assert.notEqual(start, -1, `Expected #${id} to exist`);
  const viewStart = html.lastIndexOf('<div', start);
  const nextView = html.indexOf('<!-- ═══', start + marker.length);
  return html.slice(viewStart, nextView === -1 ? html.length : nextView);
}

const sessionsView = fragmentById('view-sessions');
assert.doesNotMatch(sessionsView, /\bsessions-context-column\b/, 'Sessions view should not add a second sidebar');
assert.match(sessionsView, /class="[^"]*\bsessions-content-layout\b/, 'Sessions view should use the single-pane content layout');
assert.match(html, /id="import-file-btn"/, 'Import button should keep the JS progress target id');

const sessionsSubnav = html.slice(html.indexOf('id="sessions-subnav"'), html.indexOf('<button class="nav-btn" data-view="people"'));
assert.match(sessionsSubnav, /id="sidebar-count-all"/, 'Sessions subnav should expose all sessions count target');
assert.match(sessionsSubnav, /id="sessions-sidebar-types"/, 'Sessions subnav should expose meeting type render target');
assert.match(sessionsSubnav, /id="sessions-sidebar-labels"/, 'Sessions subnav should expose label render target');
assert.match(sessionsSubnav, /id="sessions-sidebar-participants"/, 'Sessions subnav should expose participant render target');

const peopleView = fragmentById('view-people');
assert.doesNotMatch(peopleView, /\bpeople-context-column\b/, 'People view should not add a second sidebar');
assert.match(peopleView, /class="[^"]*\bpeople-content-layout\b/, 'People view should use the single-pane content layout');
assert.match(peopleView, /id="people-grid"/, 'People grid render target should remain available');

const chatView = fragmentById('view-chat');
assert.doesNotMatch(chatView, /\bchat-sidebar\b/, 'Chat view should not add a second sidebar');
assert.match(chatView, /class="[^"]*\bchat-content-layout\b/, 'Chat view should use the single-pane content layout');

const chatSubnavStart = html.indexOf('id="chat-subnav"');
assert.notEqual(chatSubnavStart, -1, 'Main sidebar should include a Chat subnav');
const chatSubnavEnd = html.indexOf('<button class="nav-btn" data-view="ledger"', chatSubnavStart);
const chatSubnav = html.slice(chatSubnavStart, chatSubnavEnd === -1 ? html.length : chatSubnavEnd);
assert.match(chatSubnav, /onclick="startNewChat\(\)"/, 'Chat subnav should expose New Chat action');
assert.match(chatSubnav, /id="chat-history-list"/, 'Chat subnav should expose chat history render target');

assert.doesNotMatch(html, /\brecording-island\b/, 'Old floating recording island should not be present in the DOM');
assert.doesNotMatch(layoutCss, /\.recording-island\b/, 'Old floating recording island CSS should be removed');

assert.match(layoutCss, /\.view\.active\.sessions-content-layout/, 'Layout CSS should define active sessions content display');
assert.match(layoutCss, /:not\(\.chat-content-layout\)/, 'Generic active-view CSS should exclude the Chat content layout');
assert.doesNotMatch(layoutCss, /:not\(\.chat-layout\)/, 'Generic active-view CSS should not reference the old Chat layout class');
assert.match(peopleCss, /\.view\.active\.people-content-layout/, 'People CSS should define active people content display');

const ids = [...html.matchAll(/\bid="([^"]+)"/g)].map((match) => match[1]);
const duplicateIds = ids.filter((id, index) => ids.indexOf(id) !== index);
assert.deepEqual([...new Set(duplicateIds)], [], 'HTML should not contain duplicate ids');

assert.match(html, /<img src="img\/logo-isolated\.jpg" alt="MindCap" class="app-logo">/, 'Sidebar brand should use the local Red Fez logo asset');

console.log('UI layout contract passed');
