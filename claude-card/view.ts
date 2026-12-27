import { App } from '@modelcontextprotocol/ext-apps/app-with-deps';
import { ago, words } from './words';
declare const LIVE: string;
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const canvas = $<HTMLCanvasElement>('c'), ctx = canvas.getContext('2d')!, big = $<HTMLButtonElement>('big');
const [stop, ctl, no, back, more, menu] = ['stop', 'ctl', 'no', 'back', 'more', 'menu'].map((id) => $<HTMLButtonElement>(id));
let ws: WebSocket | null = null, held = false, over = false, tries = 0, hand = '';
const note = (text: string, live = false) => { $('note').textContent = text; $('dot').className = live ? 'dot on' : 'dot'; };
const send = (m: object) => { if (ws?.readyState === 1) ws.send(JSON.stringify(m)); };
const live = () => { if (!over) note(held ? 'You have control' : 'Live', true); };
const hold = (on: boolean) => { held = on; document.body.classList.toggle('held', on); back.hidden = !on; ctl.hidden = on || !hand; if (on) canvas.focus(); };

// What Claude is doing, whether it's stopped, and whether it needs a yes.
let last: { text: string; at: number } | null = null, stopped = false, paused = false, video = false, asks: { id: number; kind: string; text: string }[] = [], locked = false, awake = 0;
function tell() {
  stop.hidden = !video || over; stop.disabled = stopped; stop.textContent = stopped ? 'Stopped' : 'Stop';
  if (over) return;
  $('awake').textContent = awake && !locked ? `Screen stays on until ${new Date(awake * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}` : '';
  $('locked').hidden = !locked;
  $('did').textContent = stopped ? 'Claude is stopped. Allow it again in Glass' : paused ? 'Claude is paused. Resume it in Glass' : last ? last.text + ago(Date.now() - last.at) : video ? "Claude hasn't done anything yet" : 'Update Glass to see what Claude does and stop it here';
  const a = asks[0]; $('ask').hidden = !a; if (!a) return;
  $('askTitle').textContent = a.kind === 'help' ? 'Claude needs your help' : 'Claude needs your yes'; $('askText').textContent = a.text;
  // No Yes here on purpose: Claude can click what's on this screen. A No is always safe.
  $('askHow').textContent = a.kind === 'help' ? 'Answer in Glass when it is done' : 'Say yes in Glass, on your phone or the Mac'; no.textContent = a.kind === 'help' ? "Can't" : 'No';
}
setInterval(tell, 1000);
stop.onclick = () => { send({ t: 'stop' }); stop.disabled = true; stop.textContent = 'Stopping'; };
no.onclick = () => { if (asks[0]) send({ t: 'no', id: asks[0].id }); };

function paint(p: ImageBitmap | VideoFrame, w: number, h: number) { if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; } ctx.drawImage(p, 0, 0); p.close(); live(); }
let drawing = false, next: Blob | null = null;
async function picture(b: Blob) {
  next = b; if (drawing) return; drawing = true;
  while (next) { const p = await createImageBitmap(next).catch(() => null); next = null as Blob | null; if (p) paint(p, p.width, p.height); }
  drawing = false;
}
let decoder: VideoDecoder | null = null, stamp = 0, codec = '';
const hex = (n: number) => n.toString(16).padStart(2, '0');
/** The codec's name from the picture itself: the three bytes after its SPS header (type 7). */
function named(b: Uint8Array) { for (let i = 0; i + 6 < b.length; i++) if (!b[i] && !b[i + 1] && b[i + 2] === 1 && (b[i + 3] & 31) === 7) return `avc1.${hex(b[i + 4])}${hex(b[i + 5])}${hex(b[i + 6])}`; return ''; }
function frame(b: Uint8Array) {
  const key = (b[0] & 1) === 1, data = b.subarray(1); if (b[0] & 2) return note("This Mac's video format can't be shown here");
  if (typeof VideoDecoder === 'undefined') return note("This app can't play the video");
  if (key) {
    const name = named(data);
    if (name && (name !== codec || decoder?.state !== 'configured')) {
      if (decoder && decoder.state !== 'closed') decoder.close();
      decoder = new VideoDecoder({ output: (f) => paint(f, f.displayWidth, f.displayHeight), error: () => { codec = ''; } }); codec = name;
      decoder.configure({ codec, optimizeForLatency: true });
    }
  }
  if (decoder?.state !== 'configured' || (!key && !codec)) return;
  decoder.decode(new EncodedVideoChunk({ type: key ? 'key' : 'delta', timestamp: (stamp += 1000), data }));
}
function open(machine: string) {
  ws = new WebSocket(LIVE + (machine ? `?machine=${encodeURIComponent(machine)}` : '')); ws.binaryType = 'arraybuffer';
  ws.onopen = () => { tries = 0; codec = ''; send({ t: 'watch', on: !document.hidden }); };
  ws.onmessage = (e) => {
    if (typeof e.data !== 'string') { const b = new Uint8Array(e.data); if (b[0] === 1) frame(b.subarray(1)); else void picture(new Blob([b.subarray(1)], { type: 'image/png' })); return; }
    const m = JSON.parse(e.data);
    switch (m.t) {
      case 'mode': video = m.video; break;
      case 'hello': asks = m.asks; case 'status': { const was = stopped; ({ stopped, paused } = m.status); if (stopped && !was && m.t === 'status') told(); break; }
      case 'asks': asks = m.asks; break;
      case 'tick': locked = m.locked === true; awake = m.awake ?? 0; break;
      case 'did': last = { text: words(m.kind, m.detail), at: Date.now() }; break;
      case 'control': hold(m.on); live(); return;
      case 'trouble': note(m.why); return;
      case 'refused': $('did').textContent = m.why; if (m.do === 'stop') { stop.disabled = false; stop.textContent = 'Stop'; } return;
      default: return;
    }
    tell();
  };
  ws.onclose = (e) => {
    hold(false); if (over) return;
    const end = (why: string) => { over = true; stop.hidden = $('did').hidden = $('ask').hidden = $('locked').hidden = more.hidden = true; menu.hidden = true; note(why); };
    if (e.code === 4001) return end('Moved to the newer card below');
    if (e.code === 4000) return end('Ended. Ask Claude to show it again');
    if (++tries > 5) return end("Can't connect. Ask Claude to show it again");
    note('Reconnecting'); setTimeout(() => open(machine), 500 * tries);
  };
}
document.addEventListener('visibilitychange', () => send({ t: 'watch', on: !document.hidden }));

const spot = (e: MouseEvent) => { const b = canvas.getBoundingClientRect(); return { x: (e.clientX - b.left) / b.width, y: (e.clientY - b.top) / b.height }; };
let single = 0;
canvas.addEventListener('click', (e) => { if (!held) return; flush(); clearTimeout(single); const at = spot(e); if (e.detail >= 2) send({ t: 'click', ...at, clicks: 2 }); else single = window.setTimeout(() => send({ t: 'click', ...at, clicks: 1 }), 180); });
canvas.addEventListener('contextmenu', (e) => { if (!held) return; e.preventDefault(); flush(); send({ t: 'click', ...spot(e), button: 'right', clicks: 1 }); });
let dx = 0, dy = 0, rolling = 0;
canvas.addEventListener('wheel', (e) => { if (!held) return; e.preventDefault(); dx += e.deltaX; dy += e.deltaY; const at = spot(e); rolling ||= window.setTimeout(() => { send({ t: 'scroll', ...at, dx, dy }); dx = dy = rolling = 0; }, 60); }, { passive: false });
let typed = '', typing = 0;
function flush() { clearTimeout(typing); if (typed) send({ t: 'text', text: typed }); typed = ''; }
canvas.addEventListener('keydown', (e) => {
  if (!held || e.isComposing) return; e.preventDefault();
  if (e.key.length === 1 && !e.metaKey && !e.ctrlKey) { typed += e.key; clearTimeout(typing); typing = window.setTimeout(flush, 120); return; }
  flush(); send({ t: 'key', key: e.key, cmd: e.metaKey, ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey });
});
ctl.onclick = () => { unfold(false); send({ t: 'control', on: true, key: hand }); };
back.onclick = () => { flush(); send({ t: 'control', on: false }); };
const unfold = (on: boolean) => { menu.hidden = !on; more.setAttribute('aria-expanded', String(on)); };
more.onclick = () => unfold(menu.hidden);
document.addEventListener('click', (e) => { if (e.target !== more) unfold(false); });

const app = new App({ name: 'my-mac-live', version: '0.3.0' }, { availableDisplayModes: ['inline', 'fullscreen'] } as any);
const fit = () => { const c: any = app.getHostContext(); document.body.classList.toggle('full', c?.displayMode === 'fullscreen'); big.hidden = c?.displayMode === 'fullscreen' || (c?.availableDisplayModes && !c.availableDisplayModes.includes('fullscreen')); };
big.onclick = () => app.requestDisplayMode({ mode: 'fullscreen' }).catch(() => note("Claude can't make it bigger here", true));
app.onhostcontextchanged = fit;
app.ontoolresult = (r: any) => {
  if (ws || over) return;
  if (r.isError) { over = true; return note(r.content?.[0]?.text ?? "Can't show that Mac"); }
  const machine = r.structuredContent?.machine ?? ''; hand = r._meta?.['my-mac-live/hand'] ?? ''; hold(false); more.hidden = big.hidden && ctl.hidden; $('name').textContent = machine || 'This Mac'; open(machine);
};
/** So Claude knows why its next step was refused, before it tries one. */
const told = () => { app.updateModelContext({ content: [{ type: 'text', text: 'The user stopped you on their Mac. Do not use that Mac again until they say so here.' }] }).catch(() => {}); };
await app.connect(); fit();
