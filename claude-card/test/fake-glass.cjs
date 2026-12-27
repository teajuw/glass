#!/usr/bin/env node
// Stands in for `glass mcp`: draws a moving picture and writes down the input it gets.
const fs = require('node:fs'), zlib = require('node:zlib'), rl = require('node:readline');
const crcT = Int32Array.from({ length: 256 }, (_, n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n; });
const crc = (b) => { let c = -1; for (const x of b) c = crcT[(c ^ x) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; };
const chunk = (t, d) => { const o = Buffer.alloc(12 + d.length); o.writeUInt32BE(d.length); o.write(t, 4, 'latin1'); d.copy(o, 8); o.writeUInt32BE(crc(o.subarray(4, 8 + d.length)), 8 + d.length); return o; };
const png = (w, h) => { const px = Buffer.alloc((w + 1) * h, 1), at = Math.floor(Date.now() / 5) % w; for (let y = 0; y < h; y++) { px[y * (w + 1)] = 0; px.fill(2, y * (w + 1) + 1 + at, y * (w + 1) + 1 + Math.min(w, at + 40)); } const i = Buffer.alloc(13); i.writeUInt32BE(w); i.writeUInt32BE(h, 4); i[8] = 8; i[9] = 3; return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', i), chunk('PLTE', Buffer.from([0, 0, 0, 40, 60, 90, 230, 180, 90])), chunk('IDAT', zlib.deflateSync(px, { level: 1 })), chunk('IEND', Buffer.alloc(0))]); };
const say = (id, content, isError) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id, result: { content, isError } }) + '\n');
const log = (x) => fs.appendFileSync(process.env.FAKE_LOG, JSON.stringify(x) + '\n');
if (process.argv[2] === 'live') {
  if (process.env.FAKE_OLD) { console.error("error: unrecognized subcommand 'live'"); process.exit(2); }
  // While this file is there, the Mac can't be reached.
  const down = process.env.FAKE_LOG + '.down', cut = () => { if (fs.existsSync(down)) { console.error("Error: can't reach Glass on mini"); process.exit(1); } }; cut();
  const at = process.argv.indexOf('--order'), awake = process.env.FAKE_LOG + '.awake';
  if (process.argv.includes('nowhere')) { console.error('Error: no machine called "nowhere"'); process.exit(1); }
  if (at > 0) {
    const o = JSON.parse(process.argv[at + 1]), on = process.argv.indexOf('--machine'); log([on > 0 ? process.argv[on + 1] : 'this', o]); if (o.do === 'stop') return console.log('{"ok":true}');
    console.log(JSON.stringify(o.do === 'state' ? { status: { stopped: false, paused: false }, locked: !!process.env.FAKE_LOCKED, awake: null } : fs.existsSync(awake) ? { awake: 'no' } : (fs.writeFileSync(awake, ''), { awake: 'asked' }))); return;
  }
  const part = (kind, body) => { const b = Buffer.from(body), h = Buffer.alloc(5); h.writeUInt32BE(b.length + 1); h[4] = kind; process.stdout.write(Buffer.concat([h, b])); }, tell = (m) => part(1, JSON.stringify(m));
  const ask = { id: 7, kind: 'confirm', text: 'Send the email to Sam?' }; let stopped = false;
  tell({ t: 'hello', status: { stopped, paused: false }, asks: [ask] }); tell({ t: 'did', kind: 'type', detail: '"hello"' });
  tell({ t: 'tick', locked: !!process.env.FAKE_LOCKED, awake: null });
  setInterval(() => { cut(); part(2, [1, 0, 0, 0, 1, 0x67]); }, 30);
  rl.createInterface({ input: process.stdin }).on('line', (l) => { const o = JSON.parse(l); log(o); if (o.do === 'stop') tell({ t: 'status', status: { stopped: true, paused: false } }); if (o.do === 'no') tell({ t: 'asks', asks: [] }); }).on('close', () => process.exit(0));
  return;
}
if (process.argv.includes('--by') && process.env.FAKE_OLD) { console.error("error: unexpected argument '--by' found"); process.exit(2); }
if (process.env.FAKE_ARGS) fs.appendFileSync(process.env.FAKE_ARGS, process.argv.slice(2).join(' ') + '\n');
rl.createInterface({ input: process.stdin }).on('line', (l) => {
  const m = JSON.parse(l); if (m.method === 'initialize') return process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: m.id, result: {} }) + '\n');
  if (m.method === 'ping') return process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: m.id, result: {} }) + '\n');
  if (m.method === 'tools/list') return process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: m.id, result: { tools: ['screenshot', 'click', 'connect', 'app_link', 'list_machines'].map((name) => ({ name, inputSchema: { type: 'object', properties: {} } })) } }) + '\n');
  const { name, arguments: a } = m.params;
  if (a.machine === 'nowhere') return say(m.id, [{ type: 'text', text: 'no machine called "nowhere"' }], true);
  if (name === 'screenshot') return setTimeout(() => say(m.id, [{ type: 'image', mimeType: 'image/png', data: png(a.max_width, a.max_width * 27 / 64 | 0).toString('base64') }]), 90);
  if (name === 'list_machines') return say(m.id, [{ type: 'text', text: '[{"name":"stand-in"}]' }]);
  log([name, a]); say(m.id, [{ type: 'text', text: 'Done.' }]);
});
