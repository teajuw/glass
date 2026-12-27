#!/usr/bin/env node
// Stands in for `glass mcp`: draws a moving picture and writes down the input it gets.
const fs = require('node:fs'), zlib = require('node:zlib'), rl = require('node:readline');
const crcT = Int32Array.from({ length: 256 }, (_, n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n; });
const crc = (b) => { let c = -1; for (const x of b) c = crcT[(c ^ x) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; };
const chunk = (t, d) => { const o = Buffer.alloc(12 + d.length); o.writeUInt32BE(d.length); o.write(t, 4, 'latin1'); d.copy(o, 8); o.writeUInt32BE(crc(o.subarray(4, 8 + d.length)), 8 + d.length); return o; };
const png = (w, h) => { const px = Buffer.alloc((w + 1) * h, 1), at = Math.floor(Date.now() / 5) % w; for (let y = 0; y < h; y++) { px[y * (w + 1)] = 0; px.fill(2, y * (w + 1) + 1 + at, y * (w + 1) + 1 + Math.min(w, at + 40)); } const i = Buffer.alloc(13); i.writeUInt32BE(w); i.writeUInt32BE(h, 4); i[8] = 8; i[9] = 3; return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', i), chunk('PLTE', Buffer.from([0, 0, 0, 40, 60, 90, 230, 180, 90])), chunk('IDAT', zlib.deflateSync(px, { level: 1 })), chunk('IEND', Buffer.alloc(0))]); };
const say = (id, content, isError) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id, result: { content, isError } }) + '\n');
rl.createInterface({ input: process.stdin }).on('line', (l) => {
  const m = JSON.parse(l); if (m.method === 'initialize') return process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: m.id, result: {} }) + '\n');
  const { name, arguments: a } = m.params;
  if (a.machine === 'nowhere') return say(m.id, [{ type: 'text', text: 'no machine called "nowhere"' }], true);
  if (name === 'screenshot') return setTimeout(() => say(m.id, [{ type: 'image', mimeType: 'image/png', data: png(a.max_width, a.max_width * 27 / 64 | 0).toString('base64') }]), 90);
  if (name === 'list_machines') return say(m.id, [{ type: 'text', text: '[{"name":"stand-in"}]' }]);
  fs.appendFileSync(process.env.FAKE_LOG, JSON.stringify([name, a]) + '\n'); say(m.id, [{ type: 'text', text: 'Done.' }]);
});
