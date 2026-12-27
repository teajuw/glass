import http from 'node:http';
import readline from 'node:readline';
import { WebSocketServer } from 'ws';
import { makeHandler, accessUnits, live } from './core.mjs';
import html from './view.html';
import loop from './loop.b64';
const units = accessUnits(Buffer.from(loop, 'base64'));
const stdio = process.argv.includes('--stdio');
const port = stdio ? 0 : Number(process.env.PORT || 8787);
const wss = new WebSocketServer({ noServer: true, maxPayload: 1024 });
let handler;
const server = http.createServer((q, r) => {
  const cors = { 'access-control-allow-origin': '*', 'access-control-allow-headers': '*', 'access-control-expose-headers': '*', 'access-control-allow-methods': 'POST, OPTIONS' };
  if (q.method === 'OPTIONS') return r.writeHead(204, cors).end();
  if (q.url === '/health') return r.writeHead(200).end('ok');
  if (stdio || q.url !== '/mcp') return r.writeHead(404).end();
  if (q.method !== 'POST') return r.writeHead(405, cors).end();
  let b = ''; q.on('data', (c) => { b += c; if (b.length > 1e6) q.destroy(); });
  q.on('end', () => {
    let m; try { m = JSON.parse(b); } catch { return r.writeHead(400, cors).end(); }
    const out = Array.isArray(m) ? null : handler(m);
    if (!out) return r.writeHead(202, cors).end();
    r.writeHead(200, { ...cors, 'content-type': 'application/json' }).end(JSON.stringify(out));
  });
});
server.on('upgrade', (q, s, h) => (console.log('card from', q.headers.origin ?? 'no origin', '|', q.headers['user-agent'] ?? ''), q.url === '/live' && wss.clients.size < 5 ? wss.handleUpgrade(q, s, h, (w) => live(w, units)) : s.destroy()));
server.listen(port, stdio ? '127.0.0.1' : process.env.HOST || '0.0.0.0', () => {
  const p = server.address().port;
  handler = makeHandler({ html, wsUrl: process.env.PUBLIC_WS || (stdio ? `ws://127.0.0.1:${p}/live` : `ws://localhost:${p}/live`) });
  if (stdio) readline.createInterface({ input: process.stdin }).on('line', (l) => { if (!l.trim()) return; const o = handler(JSON.parse(l)); if (o) process.stdout.write(JSON.stringify(o) + '\n'); }).on('close', () => process.exit(0));
  else console.log('listening', p);
});
