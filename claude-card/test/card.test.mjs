import test from 'node:test'; import assert from 'node:assert/strict'; import WebSocket from 'ws'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path';
import { start } from './helper.mjs'; import { toCall, toOrder } from '../input.mjs'; import { parts } from '../live.mjs';
const size = { width: 1280, height: 540 }, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (f, what) => { for (let i = 0; i < 100; i++) { if (f()) return; await sleep(30); } assert.fail(`never: ${what}`); };
/** Opens the card's connection the way the card does. */
function join(html) {
  const url = html.text.match(/LIVE='([^']+)'/)[1], ws = new WebSocket(url), c = { url, ws, said: [], pictures: 0, video: 0, code: 0 };
  ws.on('message', (d, bin) => { if (!bin) c.said.push(JSON.parse(d)); else if (d[0] === 1) c.video++; else c.pictures++; }); ws.on('close', (x) => (c.code = x)); ws.on('error', () => {});
  c.send = (m) => ws.send(JSON.stringify(m)); return c;
}

test('input becomes orders, and nothing else gets through', () => {
  assert.deepEqual(toOrder({ t: 'click', x: 1, y: 0, clicks: 2 }), { do: 'click', x: 1, y: 0, right: false, double: true });
  assert.deepEqual(toOrder({ t: 'key', key: 'S', cmd: true, shift: true }), { do: 'keys', keys: 'cmd+shift+s' });
  for (const m of [null, 'x', { t: 'run_command', command: 'ls' }, { t: 'yes', id: 7 }, { do: 'stop' }, { t: 'key', key: 'q+cmd' }, { t: 'click', x: 'a', y: 0 }, { t: 'text', text: 'x'.repeat(501) }]) assert.equal(toOrder(m), null);
  assert.deepEqual(toCall(toOrder({ t: 'click', x: 1, y: 0 }), size), ['click', { x: 1279, y: 0, button: 'left', clicks: 1 }]);
  assert.deepEqual(toCall({ do: 'text', text: 'hi' }, size), ['type_text', { text: 'hi' }]);
});

test('a stream cut anywhere comes back in whole parts', () => {
  const stream = Buffer.from([0, 0, 0, 3, 1, 65, 66, 0, 0, 0, 2, 2, 9]);
  for (let n = 1; n <= stream.length; n++) {
    const got = [], feed = parts((k, b) => got.push([k, ...b])); for (let i = 0; i < stream.length; i += n) feed(stream.subarray(i, i + n));
    assert.deepEqual(got, [[1, 65, 66], [2, 9]]);
  }
});

test('the card shows what Claude does, stops it and says no; it can never say yes', async () => {
  const s = start();
  try {
    const { html, shown } = await s.card(), hand = shown._meta['my-mac-live/hand'], c = join(html);
    assert.ok(!html.text.includes(hand), 'the page alone cannot take over');
    assert.ok(!JSON.stringify([shown.content, shown.structuredContent]).includes(hand), 'nor can what Claude reads');
    await until(() => c.video > 3, 'video');
    assert.equal(c.said.find((m) => m.t === 'hello').asks[0].text, 'Send the email to Sam?'); assert.ok(c.said.some((m) => m.t === 'did' && m.kind === 'type'));
    for (const m of [{ t: 'yes', id: 7 }, { t: 'allow' }, { t: 'resume' }, { t: 'click', x: 0.5, y: 0.5 }, { t: 'control', on: true }, { t: 'control', on: true, key: 'guess' }, { t: 'text', text: 'no' }]) c.send(m);
    c.send({ t: 'no', id: 7 }); await until(() => s.did().length, 'the no'); assert.deepEqual(s.did(), [{ do: 'no', id: 7 }]);
    c.send({ t: 'stop' }); await until(() => c.said.some((m) => m.t === 'status' && m.status.stopped), 'stopped');
    c.send({ t: 'control', on: true, key: hand }); c.send({ t: 'click', x: 0.5, y: 0.5 }); c.send({ t: 'control', on: false }); c.send({ t: 'text', text: 'no' }); await sleep(200);
    assert.deepEqual(s.did().slice(1).map((o) => o.do), ['stop', 'hold', 'click']);
    c.ws.close();
  } finally { s.stop(); }
});

test('with a Glass that has no video, it falls back to pictures', async () => {
  const s = start({ FAKE_OLD: '1' });
  try {
    const { html, shown } = await s.card(), hand = shown._meta['my-mac-live/hand'], c = join(html);
    assert.equal(html._meta.ui.csp.connectDomains[0], new URL(c.url).origin);
    assert.ok(!JSON.stringify(shown).includes(new URL(c.url).pathname.slice(1)), 'the address stays out of the chat');
    assert.equal((await s.card({ machine: 'nowhere' })).shown.isError, true);
    const wrong = new WebSocket(new URL('/guess', c.url)); await new Promise((r) => wrong.on('error', r));
    await until(() => c.pictures > 5, 'pictures'); assert.ok(c.said.some((m) => m.t === 'mode' && m.video === false));
    c.send({ t: 'click', x: 0.5, y: 0.5 }); await sleep(150); assert.deepEqual(s.did(), []);
    c.send({ t: 'control', on: true, key: hand }); c.send({ t: 'click', x: 0.5, y: 0.5 }); c.send({ t: 'text', text: 'abc' });
    await until(() => s.did().length === 2, 'input'); assert.deepEqual(s.did().map((x) => x[0]), ['click', 'type_text']);
    const newer = join(html); await until(() => c.code === 4001, 'the newest card wins'); newer.ws.close();
  } finally { s.stop(); }
});

test('it asks Glass as the person, and an older Glass still answers', async () => {
  for (const [env, args] of [[{}, 'mcp --by person'], [{ FAKE_OLD: '1' }, 'mcp']]) {
    const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'args-')), 'args'), s = start({ ...env, FAKE_ARGS: file });
    try { for (const c of await Promise.all([s.card(), s.card()])) assert.ok(!c.shown.isError); assert.equal(fs.readFileSync(file, 'utf8').trim(), args); } finally { s.stop(); }
  }
});
