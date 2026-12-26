import { makeHandler, accessUnits, live } from './core.mjs';
import html from './view.html';
import loop from './loop.b64';
const units = accessUnits(Buffer.from(loop, 'base64'));
const cors = { 'access-control-allow-origin': '*', 'access-control-allow-headers': '*', 'access-control-expose-headers': '*', 'access-control-allow-methods': 'POST, OPTIONS' };
export default { async fetch(q) {
  const u = new URL(q.url);
  if (u.pathname === '/live' && q.headers.get('upgrade') === 'websocket') {
    const [a, b] = Object.values(new WebSocketPair()); b.accept();
    live({ send: (d) => { try { b.send(d); } catch {} }, close: () => b.close(), on: (t, f) => b.addEventListener(t, (e) => f(t === 'message' ? e.data : e)), bufferedAmount: 0 }, units, { maxMs: 60_000 });
    return new Response(null, { status: 101, webSocket: a });
  }
  if (u.pathname !== '/mcp') return new Response(null, { status: 404 });
  if (q.method === 'OPTIONS') return new Response(null, { status: 204, headers: cors });
  if (q.method !== 'POST') return new Response(null, { status: 405, headers: cors });
  let m; try { m = await q.json(); } catch { return new Response(null, { status: 400, headers: cors }); }
  const scheme = u.hostname === 'localhost' ? 'ws' : 'wss';
  const out = Array.isArray(m) ? null : makeHandler({ html, wsUrl: `${scheme}://${u.host}/live` })(m);
  return out ? Response.json(out, { headers: cors }) : new Response(null, { status: 202, headers: cors });
} };
