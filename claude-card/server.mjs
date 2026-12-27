// "My Mac live": an MCP server for Claude Desktop that shows a Mac running Glass in the chat.
// Pictures and input go over a connection that only this computer can open (127.0.0.1),
// guarded by a secret that is handed to the card and never to the model.
import http from 'node:http';
import readline from 'node:readline';
import { createHash, randomBytes } from 'node:crypto';
import { WebSocketServer } from 'ws';
import { Glass } from './glass.mjs';
import { toCall } from './input.mjs';
import html from './view.html';

const URI = 'ui://my-mac-live/view.html';
const FPS = 15, LONGEST = 30 * 60_000;
const secret = randomBytes(24).toString('hex');
const glass = new Glass();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let current = null; // one card at a time: the newest

async function show(ws, machine) {
  current?.close(4001, 'newer card'); current = ws;
  const say = (m) => ws.readyState === 1 && ws.send(JSON.stringify(m));
  let size = null, watching = true, control = false, busy = Promise.resolve(), waiting = 0, wake = () => {};
  ws.on('message', (raw) => {
    let m; try { m = JSON.parse(String(raw)); } catch { return; }
    if (m.t === 'watch') { watching = m.on === true; wake(); return; }
    if (m.t === 'control') { control = m.on === true; say({ t: 'control', on: control }); return; }
    const call = control && toCall(m, size);
    if (!call || waiting >= 20) return;
    waiting++;
    // In order, one at a time: a click has to land before what's typed after it.
    busy = busy.then(() => ws.readyState === 1 && control && glass.tool(call[0], { ...call[1], machine })).catch((e) => say({ t: 'refused', why: e.message })).finally(() => { waiting--; wake(); });
  });
  const until = Date.now() + LONGEST; let last = '', failed = 0;
  while (ws.readyState === 1 && Date.now() < until) {
    if (!watching) { await new Promise((r) => { wake = r; setTimeout(r, 5000); }); continue; }
    const t = Date.now();
    try {
      const p = await glass.picture(machine); failed = 0; size = p;
      const seen = createHash('sha1').update(p.png).digest('hex');
      if (seen !== last && ws.bufferedAmount < 4_000_000) { last = seen; ws.send(p.png); } else say({ t: 'same' });
    } catch (e) {
      say({ t: 'trouble', why: e.message }); last = '';
      if (++failed > 20) break;
      await sleep(1500);
    }
    await sleep(Math.max(0, 1000 / FPS - (Date.now() - t)));
  }
  if (ws.readyState === 1) ws.close(4000, 'ended');
}

const wss = new WebSocketServer({ noServer: true, maxPayload: 8192 });
const server = http.createServer((_, r) => r.writeHead(404).end());
server.on('upgrade', (q, s, h) => {
  const u = new URL(q.url, 'http://127.0.0.1');
  if (u.pathname !== `/${secret}`) return s.destroy();
  wss.handleUpgrade(q, s, h, (ws) => { ws.on('error', () => {}); ws.on('close', () => { if (current === ws) current = null; }); show(ws, u.searchParams.get('machine') || undefined); });
});

const tools = [{
  name: 'show_my_mac', title: 'Show my Mac live',
  description: 'Shows one of the user\'s Macs live in the chat, for the user to watch and take over. The assistant does not get the picture. Give `machine` to pick a Mac by name; leave it out for this computer.',
  inputSchema: { type: 'object', properties: { machine: { type: 'string', description: 'The Mac to show, by its name in Glass.' } } },
  annotations: { readOnlyHint: true, openWorldHint: false }, _meta: { ui: { resourceUri: URI }, 'ui/resourceUri': URI },
}, {
  name: 'list_my_macs', title: 'List my Macs', description: 'Lists the user\'s computers that Glass can reach, and whether each is online.',
  inputSchema: { type: 'object', properties: {} }, annotations: { readOnlyHint: true, openWorldHint: false },
}];

async function handle(m, origin) {
  const ok = (result) => ({ jsonrpc: '2.0', id: m.id, result }), no = (code, message) => ({ jsonrpc: '2.0', id: m.id, error: { code, message } });
  const said = (text, more) => ok({ content: [{ type: 'text', text }], ...more });
  const meta = { ui: { csp: { connectDomains: [origin] }, prefersBorder: false } };
  switch (m.method) {
    case 'initialize': return ok({ protocolVersion: ['2025-03-26', '2025-06-18', '2025-11-25'].includes(m.params?.protocolVersion) ? m.params.protocolVersion : '2025-11-25', capabilities: { tools: {}, resources: {} }, serverInfo: { name: 'my-mac-live', version: '0.1.0' } });
    case 'ping': return ok({});
    case 'tools/list': return ok({ tools });
    case 'resources/list': return ok({ resources: [{ uri: URI, name: 'My Mac live', mimeType: 'text/html;profile=mcp-app', _meta: meta }] });
    case 'resources/templates/list': return ok({ resourceTemplates: [] });
    case 'resources/read': return m.params?.uri === URI ? ok({ contents: [{ uri: URI, mimeType: 'text/html;profile=mcp-app', text: html.replace('__LIVE__', `${origin}/${secret}`), _meta: meta }] }) : no(-32002, 'Unknown resource');
    case 'tools/call': try {
      const a = m.params?.arguments ?? {}, machine = typeof a.machine === 'string' && a.machine.trim() ? a.machine.trim() : undefined;
      if (m.params?.name === 'list_my_macs') return said(JSON.stringify(await glass.machines(), null, 2));
      if (m.params?.name !== 'show_my_mac') return no(-32602, 'Unknown tool');
      await glass.picture(machine, [160, 100]); // fails here, in words, if that Mac can't be shown
      return said(`${machine ?? 'This Mac'} is live in the chat. Only the user sees the picture.`, { structuredContent: { machine: machine ?? '' } });
    } catch (e) { return said(e.message, { isError: true }); }
    default: return no(-32601, 'Method not found');
  }
}

server.listen(Number(process.env.CARD_PORT || 0), '127.0.0.1', () => {
  const origin = `ws://127.0.0.1:${server.address().port}`;
  readline.createInterface({ input: process.stdin }).on('line', async (line) => {
    let m; try { m = JSON.parse(line); } catch { return; }
    if (m.id === undefined || !m.method) return;
    process.stdout.write(JSON.stringify(await handle(m, origin)) + '\n');
  }).on('close', () => { glass.stop(); process.exit(0); });
});
