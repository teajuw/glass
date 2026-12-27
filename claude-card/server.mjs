// "My Mac live": an MCP server for Claude Desktop that shows a Mac running Glass in the chat.
// Watching comes first: the picture, what Claude is doing, and Stop. Taking over is a backup.
// Pictures and input go over a connection that only this computer can open (127.0.0.1),
// guarded by a secret in the card's page. Taking over needs a second one, which goes to the
// card beside a tool result: some hosts let the model read pages, and it mustn't take over.
import http from 'node:http';
import readline from 'node:readline';
import { createHash, randomBytes } from 'node:crypto';
import { WebSocketServer } from 'ws';
import { Glass } from './glass.mjs';
import { live } from './live.mjs';
import { toCall, toOrder } from './input.mjs';
import html from './view.html';

const URI = 'ui://my-mac-live/view.html', HAND = 'my-mac-live/hand';
const FPS = 15, LONGEST = 4 * 3600_000, FORGOTTEN = 2 * 60_000;
const PICTURE = Buffer.from([0]), VIDEO = Buffer.from([1]); // first byte of what the card gets
const secret = randomBytes(24).toString('hex'), hand = randomBytes(24).toString('hex');
const glass = new Glass();
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let current = null; // one card at a time: the newest

// Sends one card its Mac: Glass's own video where it has it, else its screenshots.
async function show(ws, machine) {
  current?.close(4001, 'newer card'); current = ws;
  const say = (m) => ws.readyState === 1 && ws.send(JSON.stringify(m));
  const open = () => ws.readyState === 1;
  let mode = 'video', watching = true, stream = null, again = 0, failed = 0, skipping = false;
  let control = false, usedAt = 0;

  function start() {
    if (stream || !watching || !open() || mode !== 'video') return;
    skipping = false;
    try {
      stream = live(machine, {
        said: (m) => { failed = 0; if (m.t === 'hello') say({ t: 'mode', video: true }); say(m); },
        video: (b) => {
          const key = b[0] & 1;
          if (skipping && !key) return;
          skipping = ws.bufferedAmount > 4_000_000; if (skipping) return;
          ws.send(Buffer.concat([VIDEO, b]));
        },
        ended: ({ old, why }) => {
          stream = null;
          if (old) { mode = 'pictures'; say({ t: 'mode', video: false }); pictures(); return; }
          if (!open()) return;
          if (++failed > 20) return ws.close(4000, 'ended');
          say({ t: 'trouble', why }); again = setTimeout(start, 1500);
        },
      });
    } catch (e) { say({ t: 'trouble', why: e.message }); ws.close(4000, 'ended'); }
  }
  const rest = () => { clearTimeout(again); stream?.stop(); stream = null; };

  // A Glass without live video. There's no way to stop Claude from here on one of those.
  let size = null, busy = Promise.resolve(), waiting = 0;
  async function pictures() {
    let last = '';
    while (open()) {
      if (!watching) { await sleep(300); continue; }
      const t = Date.now();
      try {
        const p = await glass.picture(machine); failed = 0; size = p;
        const seen = createHash('sha1').update(p.png).digest('hex');
        if (seen !== last && ws.bufferedAmount < 4_000_000) { last = seen; ws.send(Buffer.concat([PICTURE, p.png])); } else say({ t: 'tick' });
      } catch (e) {
        say({ t: 'trouble', why: e.message }); last = '';
        if (++failed > 20) return ws.close(4000, 'ended');
        await sleep(1500);
      }
      await sleep(Math.max(0, 1000 / FPS - (Date.now() - t)));
    }
  }

  function act(order) {
    if (mode === 'video') return stream?.order(order);
    const call = toCall(order, size);
    if (!call || waiting >= 20) return;
    waiting++;
    // In order, one at a time: a click has to land before what's typed after it.
    busy = busy.then(() => open() && control && glass.tool(call[0], { ...call[1], machine })).catch((e) => say({ t: 'refused', why: e.message })).finally(() => { waiting--; });
  }
  function hold(on) { control = on; usedAt = Date.now(); say({ t: 'control', on }); if (on && mode === 'video') stream?.order({ do: 'hold' }); }

  ws.on('message', (raw) => {
    let m; try { m = JSON.parse(String(raw)); } catch { return; }
    switch (m?.t) {
      case 'watch': watching = m.on === true; watching ? start() : (hold(false), rest()); return;
      case 'stop': stream?.order({ do: 'stop' }); return;
      case 'no': if (Number.isSafeInteger(m.id)) stream?.order({ do: 'no', id: m.id }); return;
      case 'control': if (!m.on) hold(false); else if (m.key === hand) hold(true); return;
    }
    const order = control && toOrder(m);
    if (order) { usedAt = Date.now(); act(order); }
  });
  // While the person holds the Mac, Claude waits. Forgotten, it goes back by itself.
  const holding = setInterval(() => {
    if (!control) return;
    if (Date.now() - usedAt > FORGOTTEN) return hold(false);
    if (mode === 'video') stream?.order({ do: 'hold' });
  }, 2000);
  const longest = setTimeout(() => ws.close(4000, 'ended'), LONGEST);
  ws.on('close', () => { clearInterval(holding); clearTimeout(longest); rest(); });
  start();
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
  description: 'Shows one of the user\'s Macs live in the chat, so the user can watch what you do there and stop you. Call it once, before you start using that Mac with Glass\'s tools; it keeps showing by itself. You do not get the picture: use Glass\'s screenshot for that. Give `machine` to pick a Mac by name; leave it out for this computer.',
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
    case 'initialize': return ok({ protocolVersion: ['2025-03-26', '2025-06-18', '2025-11-25'].includes(m.params?.protocolVersion) ? m.params.protocolVersion : '2025-11-25', capabilities: { tools: {}, resources: {} }, serverInfo: { name: 'my-mac-live', version: '0.2.0' } });
    case 'ping': return ok({});
    case 'tools/list': return ok({ tools });
    case 'resources/list': return ok({ resources: [{ uri: URI, name: 'My Mac live', mimeType: 'text/html;profile=mcp-app', _meta: meta }] });
    case 'resources/templates/list': return ok({ resourceTemplates: [] });
    case 'resources/read': return m.params?.uri === URI ? ok({ contents: [{ uri: URI, mimeType: 'text/html;profile=mcp-app', text: html.replace('__LIVE__', `${origin}/${secret}`), _meta: meta }] }) : no(-32002, 'Unknown resource');
    case 'tools/call': try {
      const a = m.params?.arguments ?? {}, machine = typeof a.machine === 'string' && a.machine.trim() ? a.machine.trim() : undefined;
      if (m.params?.name === 'list_my_macs') return said(JSON.stringify(await glass.machines(), null, 2));
      if (m.params?.name !== 'show_my_mac') return no(-32602, 'Unknown tool');
      // Fails here, in words, if that Mac can't be shown. The usual size: a click's x, y are read
      // in the pixels of the last screenshot, and Claude's own clicks share that.
      await glass.picture(machine);
      return said(`${machine ?? 'This Mac'} is live in the chat, for the user to watch. If Glass says the user stopped you, don't carry on: ask here what they want.`, { structuredContent: { machine: machine ?? '' }, _meta: { [HAND]: hand } });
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
