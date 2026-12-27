import test from 'node:test'; import assert from 'node:assert/strict'; import WebSocket from 'ws';
import { start } from './helper.mjs'; import { toCall } from '../input.mjs';
const size = { width: 1280, height: 540 }, sleep = (ms) => new Promise((r) => setTimeout(r, ms));

test('input becomes Glass calls, and nothing else gets through', () => {
  assert.deepEqual(toCall({ t: 'click', x: 1, y: 0, clicks: 1 }, size), ['click', { x: 1279, y: 0, button: 'left', clicks: 1 }]);
  assert.deepEqual(toCall({ t: 'key', key: 'S', cmd: true, shift: true }, size), ['press_keys', { keys: 'cmd+shift+s' }]);
  assert.deepEqual(toCall({ t: 'text', text: 'hi there' }, size), ['type_text', { text: 'hi there' }]);
  for (const m of [null, 'x', { t: 'run_command', command: 'ls' }, { t: 'key', key: 'q+cmd' }, { t: 'click', x: 'a', y: 0 }, { t: 'text', text: 'x'.repeat(501) }]) assert.equal(toCall(m, size), null);
});

test('a card gets pictures; input counts only while holding control; the newest card wins', async () => {
  const s = start();
  try {
    const html = (await s.call('resources/read', { uri: 'ui://my-mac-live/view.html' })).result.contents[0];
    const url = html.text.match(/LIVE='([^']+)'/)[1];
    assert.equal(html._meta.ui.csp.connectDomains[0], new URL(url).origin);
    const shown = (await s.call('tools/call', { name: 'show_my_mac', arguments: {} })).result;
    assert.ok(!shown.isError);
    assert.ok(!JSON.stringify(shown).includes(new URL(url).pathname.slice(1)), 'the secret stays out of the chat');
    assert.equal((await s.call('tools/call', { name: 'show_my_mac', arguments: { machine: 'nowhere' } })).result.isError, true);
    const wrong = new WebSocket(new URL('/guess', url)); await new Promise((r) => wrong.on('error', r));
    const ws = new WebSocket(url); let pictures = 0, code; ws.on('message', (d, bin) => { if (bin) pictures++; }); ws.on('close', (c) => (code = c));
    await sleep(1500); assert.ok(pictures > 5, `${pictures} pictures`);
    ws.send(JSON.stringify({ t: 'click', x: 0.5, y: 0.5 })); await sleep(200); assert.deepEqual(s.did(), []);
    ws.send(JSON.stringify({ t: 'control', on: true })); ws.send(JSON.stringify({ t: 'click', x: 0.5, y: 0.5 })); ws.send(JSON.stringify({ t: 'text', text: 'abc' })); await sleep(300);
    assert.deepEqual(s.did().map((x) => x[0]), ['click', 'type_text']);
    ws.send(JSON.stringify({ t: 'control', on: false })); ws.send(JSON.stringify({ t: 'text', text: 'no' })); await sleep(200); assert.equal(s.did().length, 2);
    const newer = new WebSocket(url); await sleep(400); assert.equal(code, 4001); newer.close();
  } finally { s.stop(); }
});
