// Smallest MCP server that shows a live stand-in picture inside a chat.
// No access to any computer: every frame is drawn here or comes from a test clip.
import zlib from 'node:zlib';
import { randomBytes } from 'node:crypto';
export const W = 640, H = 400;
const PAL = [[24,28,38],[244,244,240],[210,210,205],[193,95,60],[40,160,80],[20,20,20],[70,110,190]];
const DIG = ['111101101101111','010110010010111','111001111100111','111001111001111','101101111001001','111100111001111','111100111101111','111001010010010','111101111101111','111101111001111'];
const crcT = Int32Array.from({ length: 256 }, (_, n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n; });
const crc = (b) => { let c = -1; for (const x of b) c = crcT[(c ^ x) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; };
const chunk = (t, d) => { const o = Buffer.alloc(12 + d.length); o.writeUInt32BE(d.length); o.write(t, 4, 'latin1'); d.copy(o, 8); o.writeUInt32BE(crc(o.subarray(4, 8 + d.length)), 8 + d.length); return o; };
export function drawFrame(now, tap) {
  const px = Buffer.alloc((W + 1) * H);
  const rect = (x, y, w, h, c) => { x |= 0; y |= 0; for (let j = Math.max(0, y); j < Math.min(H, y + h); j++) px.fill(c, j * (W + 1) + 1 + Math.max(0, x), j * (W + 1) + 1 + Math.max(0, Math.min(W, x + w))); };
  rect(0, 0, W, 16, 2); rect(70, 50, 500, 300, 1); rect(70, 50, 500, 24, 2);
  rect(80, 58, 9, 9, 3); rect(94, 58, 9, 9, 6); rect(108, 58, 9, 9, 4);
  const d = new Date(now), s = [d.getUTCMinutes(), d.getUTCSeconds(), Math.floor(d.getUTCMilliseconds() / 10)].map((n) => String(n).padStart(2, '0')).join('');
  [...s].forEach((ch, i) => { const x0 = 120 + i * 66 + (i >> 1) * 14; [...DIG[ch]].forEach((b, k) => { if (b === '1') rect(x0 + (k % 3) * 16, 120 + ((k / 3) | 0) * 18, 16, 18, 5); }); });
  rect(80 + ((now / 4) % 440), 290, 40, 20, 3);
  if (tap) { rect(tap.x * W - 2, tap.y * H - 16, 4, 32, 4); rect(tap.x * W - 16, tap.y * H - 2, 32, 4, 4); }
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(W); ihdr.writeUInt32BE(H, 4); ihdr[8] = 8; ihdr[9] = 3;
  return Buffer.concat([Buffer.from([137,80,78,71,13,10,26,10]), chunk('IHDR', ihdr), chunk('PLTE', Buffer.from(PAL.flat())), chunk('IDAT', zlib.deflateSync(px, { level: 1 })), chunk('IEND', Buffer.alloc(0))]);
}
let pad; const PAD = () => (pad ??= randomBytes(60_000).toString('base64')); // makes a frame weigh what a real screenshot does
const URI = 'ui://live-view-test/view.html';
export function makeHandler({ html, wsUrl, version = '1.0.0' }) {
  const ws = new URL(wsUrl);
  const csp = { connectDomains: [ws.origin] };
  const meta = { ui: { csp, prefersBorder: false } };
  const tools = [
    { name: 'show_live_test', title: 'Show the live view test', description: 'Shows a live stand-in screen in the chat and tests how it plays. It has no access to any computer. Call once when asked for the live view test.', inputSchema: { type: 'object', properties: {} }, annotations: { readOnlyHint: true, openWorldHint: false }, _meta: { ui: { resourceUri: URI }, 'ui/resourceUri': URI } },
    { name: 'next_frame', title: 'Next frame', description: 'Used by the live view itself to fetch one picture. Not for the assistant.', inputSchema: { type: 'object', properties: { x: { type: 'number' }, y: { type: 'number' } } }, annotations: { readOnlyHint: true, openWorldHint: false }, _meta: { ui: { resourceUri: URI, visibility: ['app'] } } },
  ];
  return function handle(m) {
    if (m.id === undefined) return null;
    const ok = (result) => ({ jsonrpc: '2.0', id: m.id, result });
    switch (m.method) {
      case 'initialize': return ok({ protocolVersion: ['2025-03-26', '2025-06-18', '2025-11-25'].includes(m.params?.protocolVersion) ? m.params.protocolVersion : '2025-11-25', capabilities: { tools: {}, resources: {} }, serverInfo: { name: 'live-view-test', version } });
      case 'ping': return ok({});
      case 'tools/list': return ok({ tools });
      case 'resources/list': return ok({ resources: [{ uri: URI, name: 'Live view test', mimeType: 'text/html;profile=mcp-app', _meta: meta }] });
      case 'resources/templates/list': return ok({ resourceTemplates: [] });
      case 'resources/read': return m.params?.uri === URI ? ok({ contents: [{ uri: URI, mimeType: 'text/html;profile=mcp-app', text: html, _meta: meta }] }) : { jsonrpc: '2.0', id: m.id, error: { code: -32002, message: 'Unknown resource' } };
      case 'tools/call': {
        const a = m.params?.arguments ?? {};
        if (m.params?.name === 'show_live_test') return ok({ content: [{ type: 'text', text: 'The live view test is on screen. Its results appear in the card after about 15 seconds.' }], structuredContent: { ws: wsUrl } });
        if (m.params?.name === 'next_frame') return ok({ content: [{ type: 'text', text: 'frame' }], structuredContent: { png: drawFrame(Date.now(), Number.isFinite(a.x) && Number.isFinite(a.y) ? a : null).toString('base64'), pad: PAD() } });
        return { jsonrpc: '2.0', id: m.id, error: { code: -32602, message: 'Unknown tool' } };
      }
      default: return { jsonrpc: '2.0', id: m.id, error: { code: -32601, message: 'Method not found' } };
    }
  };
}
/** Splits an Annex B stream with access unit delimiters into frames. */
export function accessUnits(buf) {
  const at = []; for (let i = 0; i + 4 < buf.length; i++) if (!buf[i] && !buf[i + 1] && !buf[i + 2] && buf[i + 3] === 1 && (buf[i + 4] & 31) === 9) at.push(i);
  return at.map((s, i) => { const d = buf.subarray(s, at[i + 1] ?? buf.length); let key = false; for (let j = 0; j + 3 < d.length; j++) if (!d[j] && !d[j + 1] && d[j + 2] === 1 && (d[j + 3] & 31) === 5) { key = true; break; } return { key, d }; });
}
/** One live connection: 30 frames a second of H.264, plus an echo for timing taps. */
export function live(sock, units, { fps = 30, maxMs = 180_000 } = {}) {
  let n = 0; const t0 = Date.now();
  const timer = setInterval(() => {
    if (Date.now() - t0 > maxMs) return sock.close();
    while (n < (Date.now() - t0) * fps / 1000) {
      if (sock.bufferedAmount > 400_000) { n++; continue; }
      const u = units[n % units.length], b = Buffer.alloc(5 + u.d.length); b[0] = u.key ? 1 : 0; b.writeUInt32BE(n, 1); u.d.copy(b, 5); sock.send(b); n++;
    }
  }, 10);
  sock.on('message', (m) => { if (m.length < 200) sock.send(String(m)); });
  sock.on('close', () => clearInterval(timer)); sock.on('error', () => clearInterval(timer));
}
