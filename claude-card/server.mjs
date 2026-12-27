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
import { live, order as send, retry } from './live.mjs';
import { looks, named, offered, same, setting, title } from './macs.mjs';
import { toCall, toOrder } from './input.mjs';
import html from './view.html';

const URI = 'ui://my-mac-live/view.html', HAND = 'my-mac-live/hand';
const FPS = 15, LONGEST = 4 * 3600_000, FORGOTTEN = 2 * 60_000;
const PICTURE = Buffer.from([0]), VIDEO = Buffer.from([1]); // first byte of what the card gets
const secret = randomBytes(24).toString('hex'), hand = randomBytes(24).toString('hex');
const MAC = setting(process.env.MAC); // the Mac to show and use unless Claude names another
const glass = new Glass(), claude = new Glass({ person: false });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let current = null; // one card at a time: the newest
let shown = null; // its Mac: { machine, locked }

// A Stop counts from the moment it's pressed: until the Mac has it, Claude's steps go nowhere
// from here, and it's sent until it gets there, whatever happens to the picture or the card.
const stopping = new Set();
const mark = (machine) => (machine ?? '').toLowerCase().split('.')[0];
async function stopThere(machine, say) {
  const mac = mark(machine); if (stopping.has(mac)) return;
  stopping.add(mac); say({ t: 'stopping', on: true });
  await sleep(1500); // the picture's own line is quicker, and Glass then says that it has stopped
  for (let failed = 0; stopping.has(mac); ) {
    try { await send(machine, { do: 'stop' }); break; } catch { const ms = retry(++failed); if (ms === null) return; await sleep(ms); }
  }
  stopping.delete(mac); say({ t: 'stopping', on: false });
}

// Sends one card its Mac: Glass's own video where it has it, else its screenshots.
async function show(ws, machine) {
  current?.close(4001, 'newer card'); current = ws;
  const mac = shown = { machine, locked: false };
  const say = (m) => ws.readyState === 1 && ws.send(JSON.stringify(m));
  const open = () => ws.readyState === 1;
  let mode = 'video', watching = true, stream = null, again = 0, failed = 0, skipping = false;
  let control = false, usedAt = 0, feed; // feed: this stream's number, from a Glass that lets the card draw the pointer

  function start() {
    if (stream || !watching || !open() || mode !== 'video') return;
    skipping = false;
    try {
      stream = live(machine, {
        said: (m) => { failed = 0; if (m.status?.stopped) stopping.delete(mark(machine)); if (m.t === 'tick') mac.locked = m.locked === true; if (m.t === 'hello') { feed = m.feed; say({ t: 'mode', video: true }); if (control) stream?.order({ do: 'hold', feed }); } say(m); },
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
          const ms = retry(++failed); if (ms === null) return ws.close(4000, 'ended');
          say({ t: 'trouble', why }); again = setTimeout(start, ms);
        },
      });
    } catch (e) { say({ t: 'trouble', why: e.message }); ws.close(4000, 'ended'); }
  }
  const rest = () => { clearTimeout(again); stream?.stop(); stream = null; mac.locked = false; };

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
  function hold(on) { control = on; usedAt = Date.now(); say({ t: 'control', on }); if (mode !== 'video') return; if (on) stream?.order({ do: 'hold', feed }); else if (feed !== undefined) stream?.order({ do: 'let_go', feed }); }

  ws.on('message', (raw) => {
    let m; try { m = JSON.parse(String(raw)); } catch { return; }
    switch (m?.t) {
      case 'watch': watching = m.on === true; watching ? start() : (hold(false), rest()); return;
      case 'stop': stream?.order({ do: 'stop' }); if (mode === 'video') stopThere(machine, say); return;
      case 'no': if (Number.isSafeInteger(m.id)) stream?.order({ do: 'no', id: m.id }); return;
      case 'done': if (Number.isSafeInteger(m.id)) stream?.order({ do: 'done', id: m.id }); return;
      case 'control': if (!m.on) hold(false); else if (m.key === hand) hold(true); return;
    }
    const order = control && toOrder(m);
    if (order) { usedAt = Date.now(); act(order); }
  });
  // While the person holds the Mac, Claude waits. Forgotten, it goes back by itself.
  const holding = setInterval(() => {
    if (!control) return;
    if (Date.now() - usedAt > FORGOTTEN) return hold(false);
    if (mode === 'video') stream?.order({ do: 'hold', feed });
  }, 2000);
  const longest = setTimeout(() => ws.close(4000, 'ended'), LONGEST);
  ws.on('close', () => { clearInterval(holding); clearTimeout(longest); rest(); });
  if (stopping.has(mark(machine))) say({ t: 'stopping', on: true });
  start();
}

const wss = new WebSocketServer({ noServer: true, maxPayload: 8192 });
const server = http.createServer((_, r) => r.writeHead(404).end());
server.on('upgrade', (q, s, h) => {
  const u = new URL(q.url, 'http://127.0.0.1');
  if (u.pathname !== `/${secret}`) return s.destroy();
  wss.handleUpgrade(q, s, h, (ws) => { ws.on('error', () => {}); ws.on('close', () => { if (current === ws) current = shown = null; }); show(ws, u.searchParams.get('machine') || undefined); });
});

const which = `The Mac's name in Glass, or "this computer". ${MAC ? `Left out, it's ${MAC}` : "Left out, it's this computer"}.`;
const machineArg = { type: 'string', description: which };
const tools = [{
  name: 'show_my_mac', title: 'Show my Mac live',
  description: `Shows one of the user's Macs live in the chat, so the user can watch what you do there and stop you. Call it once, before you start using that Mac; it keeps showing by itself. You do not get the picture: use screenshot for that. ${which}`,
  inputSchema: { type: 'object', properties: { machine: machineArg } },
  annotations: { readOnlyHint: true, openWorldHint: false }, _meta: { ui: { resourceUri: URI }, 'ui/resourceUri': URI },
}, {
  name: 'list_my_macs', title: 'List my Macs', description: 'Lists the user\'s computers that Glass can reach, whether each is online, and which one is used unless another is named.',
  inputSchema: { type: 'object', properties: {} }, annotations: { readOnlyHint: true, openWorldHint: false },
}, {
  name: 'ask_to_keep_awake', title: 'Ask to keep the Mac awake',
  description: 'A Mac left alone locks its screen, sometimes after a minute, and you can\'t unlock it. This asks the user to keep it on for the time your job needs. It answers at once: carry on meanwhile, and call it again with the same minutes to hear what they said. Ask for as little as the job needs.',
  inputSchema: { type: 'object', properties: { minutes: { type: 'integer', minimum: 5, maximum: 240 }, why: { type: 'string', description: 'The job, in a few words.' }, machine: machineArg }, required: ['minutes', 'why'] },
  annotations: { readOnlyHint: false, destructiveHint: false, openWorldHint: false },
}];

/** Glass's own tools, on the same Mac as the card. Only from a Glass that judges Claude's steps. */
let theirs = null;
async function glassTools() {
  if (theirs) return theirs;
  await glass.ask('ping', {});
  if (!glass.judges) return [];
  const all = (await claude.ask('tools/list', {})).tools.filter((t) => offered(t.name));
  return theirs = all.map((t) => ({ ...t, inputSchema: { ...t.inputSchema, properties: { ...t.inputSchema.properties, machine: machineArg } } }));
}

const LOCKED = (m) => `${title(m)}'s screen is locked, and you can't unlock it. Ask the user to unlock it, then try again.`;
const STOPPED = 'The user stopped you. Don\'t continue; tell them what you were doing.';
async function use(name, args, machine) {
  if (stopping.has(mark(machine))) return { content: [{ type: 'text', text: STOPPED }], isError: true };
  if (!looks(name) && shown) {
    // What the user watches is where Claude acts.
    if (!same(shown.machine, machine)) return { content: [{ type: 'text', text: `The user is watching ${title(shown.machine)}, not ${title(machine)}. Call show_my_mac for ${title(machine)} first.` }], isError: true };
    if (shown.locked) return { content: [{ type: 'text', text: LOCKED(machine) }], isError: true };
  }
  return claude.ask('tools/call', { name, arguments: { ...args, machine } });
}

async function keepAwake(machine, a) {
  const r = await send(machine, { do: 'awake', minutes: Math.round(Number(a.minutes)) || 30, why: String(a.why ?? '') });
  if (!r) return `Glass on ${title(machine)} is too old to be kept awake from here. The user has to do it there.`;
  return {
    on: `${title(machine)}'s screen stays on until ${new Date(r.until * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}.`,
    asked: 'Asked. The user answers in Glass. Carry on meanwhile, and call this again to hear what they said.',
    waiting: 'The user hasn\'t answered yet. Carry on meanwhile.',
    no: 'The user said no. Don\'t ask again now; the screen may lock when the Mac is left alone.',
  }[r.awake];
}

const INSTRUCTIONS = `Use the user's Mac with these tools${MAC ? `. It's ${MAC} unless they name another` : ''}. Call show_my_mac first, so they can watch. If the job takes more than a minute or so without anyone at the Mac, call ask_to_keep_awake. If you need the user to do something themselves (sign in, a code, a choice on the screen), call request_help: they see "Your turn", take over and press Done. Then look at the screen before you go on. If a tool says the user stopped you, stop and ask here.`;

async function handle(m, origin) {
  const ok = (result) => ({ jsonrpc: '2.0', id: m.id, result }), no = (code, message) => ({ jsonrpc: '2.0', id: m.id, error: { code, message } });
  const said = (text, more) => ok({ content: [{ type: 'text', text }], ...more });
  const meta = { ui: { csp: { connectDomains: [origin] }, prefersBorder: false, preferredDisplayMode: 'fullscreen' } }; // beside the chat, where Claude has a side panel
  switch (m.method) {
    case 'initialize': claude.name = String(m.params?.clientInfo?.name ?? 'claude').slice(0, 60); return ok({ instructions: INSTRUCTIONS, protocolVersion: ['2025-03-26', '2025-06-18', '2025-11-25'].includes(m.params?.protocolVersion) ? m.params.protocolVersion : '2025-11-25', capabilities: { tools: {}, resources: {} }, serverInfo: { name: 'my-mac-live', version: '0.3.7' } });
    case 'ping': return ok({});
    case 'tools/list': return ok({ tools: [...tools, ...await glassTools().catch(() => [])] });
    case 'resources/list': return ok({ resources: [{ uri: URI, name: 'My Mac live', mimeType: 'text/html;profile=mcp-app', _meta: meta }] });
    case 'resources/templates/list': return ok({ resourceTemplates: [] });
    case 'resources/read': return m.params?.uri === URI ? ok({ contents: [{ uri: URI, mimeType: 'text/html;profile=mcp-app', text: html.replace('__LIVE__', `${origin}/${secret}`), _meta: meta }] }) : no(-32002, 'Unknown resource');
    case 'tools/call': try {
      const { machine: asked, ...a } = m.params?.arguments ?? {}, name = m.params?.name;
      const machine = typeof asked === 'string' && asked.trim() ? named(asked) : MAC;
      if (name === 'list_my_macs') return said(JSON.stringify({ used_unless_named: title(MAC), macs: await glass.machines() }, null, 2));
      if (name === 'ask_to_keep_awake') return said(await keepAwake(machine, a));
      if (name !== 'show_my_mac') return (await glassTools()).some((t) => t.name === name) ? ok(await use(name, a, machine)) : no(-32602, 'Unknown tool');
      // Fails here, in words, if that Mac can't be shown. An older Glass can't say how it is, so
      // it's asked for a picture, in the usual size: a click's x, y are read in the pixels of
      // the last screenshot, and Claude's own clicks share that.
      const state = await send(machine, { do: 'state' });
      if (!state) await glass.picture(machine);
      const how = state?.locked ? LOCKED(machine) : state?.status.stopped ? 'The user has stopped you there: ask before going on, and they can allow it again in Glass.' : 'If you\'re told the user stopped you, don\'t carry on: ask here what they want.';
      return said(`${title(machine)} is live for the user to watch, beside the chat or in it. ${how}${same(machine, MAC) ? '' : ` Give machine: "${machine ?? 'this computer'}" to every tool you use on it.`}`, { structuredContent: { machine: machine ?? '' }, _meta: { [HAND]: hand } });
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
  }).on('close', () => { glass.stop(); claude.stop(); process.exit(0); });
});
