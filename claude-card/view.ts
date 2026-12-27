import { App } from '@modelcontextprotocol/ext-apps/app-with-deps';
import { ago, words } from './words';
declare const LIVE: string;
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const canvas = $<HTMLCanvasElement>('c'), ctx = canvas.getContext('2d')!, big = $<HTMLButtonElement>('big');
const [stop, ctl, no, back, more, menu, turn] = ['stop', 'ctl', 'no', 'back', 'more', 'menu', 'turn'].map((id) => $<HTMLButtonElement>(id));
let ws: WebSocket | null = null, held = false, over = false, tries = 0, hand = '';
// Without an address in the page, this is Glass's own copy (phone.rs): each connection takes a new
// ticket from Glass, and where the video can't be reached, small pictures come through the chat.
const far = !LIVE; let card = 0, first: string | undefined, chat = false;
const ask = async (name: string, args: object = {}) => { const r: any = await app.callServerTool({ name, arguments: { card, ...args } }); if (r.isError) throw new Error(r.content?.[0]?.text ?? 'Glass refused'); return r.structuredContent ?? {}; };
const note = (text: string, live = false) => { $('note').textContent = text; $('dot').className = live ? 'dot on' : 'dot'; };
const send = (m: object) => { if (ws?.readyState === 1) ws.send(JSON.stringify(m)); };
let until = 0; // a note that stays a moment, over the picture's own
const live = () => { if (!over && Date.now() > until) note(held ? 'You have control' : asks[0]?.kind === 'help' ? 'Waiting for you' : 'Live', true); };
const hold = (on: boolean) => { held = on; document.body.classList.toggle('held', on); back.hidden = !on; ctl.hidden = on || !hand; canvas.style.cursor = on && quick ? 'default' : ''; $('spot').hidden = $('swap').hidden = !on; if (on) take(); else { pressed = ''; at = null; field.value = ''; field.blur(); } tell(); };

// What Claude is doing, whether it's stopped, and whether it needs a yes.
let last: { text: string; at: number } | null = null, stopped = false, stopping = false, paused = false, video = false, asks: { id: number; kind: string; text: string }[] = [], locked = false, page = '', refused = false, awake = 0;
function tell() {
  stop.hidden = !video || over; stop.disabled = stopped || stopping; stop.textContent = stopped ? 'Stopped' : stopping ? 'Stopping' : 'Stop';
  if (over) return;
  $('awake').textContent = awake && !locked ? `Screen stays on until ${new Date(awake * 1000).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}` : '';
  $('locked').hidden = !locked; $('unlock').hidden = !page || refused;
  $('lockedHow').textContent = refused ? `Claude can't open Glass from here. Unlock it at ${page}` : page ? "Claude can't unlock it. Unlock it in Glass, then ask Claude to carry on" : "Claude can't unlock it. Unlock this Mac, then ask Claude to carry on";
  document.body.classList.toggle('typing', typing());
  $('did').textContent = held && !stopped ? (typing() ? `Your typing goes to ${$('name').textContent}` : `Click the picture to type on ${$('name').textContent}`) : stopped ? 'Claude is stopped. Allow it again in Glass' : stopping && trouble ? 'Held back until the Mac is there again' : paused ? 'Claude is paused. Resume it in Glass' : last ? last.text + ago(Date.now() - last.at) : chat ? 'For live video, turn on Tailscale and come back' : video ? "Claude hasn't done anything yet" : 'Update Glass to see what Claude does and stop it here';
  const a = asks[0], mine = a?.kind === 'help'; $('ask').hidden = !a; $('ask').className = mine ? 'turn' : '';
  back.textContent = held && mine ? 'Done' : 'Give back'; back.className = held && mine ? 'done' : ''; turn.hidden = !mine || held || chat;
  if (!a) return;
  $('askTitle').textContent = mine ? 'Your turn' : 'Claude needs your yes'; $('askText').textContent = a.text;
  // No Yes here on purpose: Claude can click what's on this screen. A No is always safe, and so is
  // Done: it only says that the person did what they were asked to, and Claude then looks again.
  turn.textContent = hand ? 'Take control' : 'Done';
  $('askHow').textContent = !mine ? 'Say yes in Glass, on your phone or the Mac' : chat ? 'Do it in Glass, then press Done there' : held ? 'Press Done when you have, and Claude goes on' : hand ? 'Claude waits until you press Done' : 'Do it in Glass or at the Mac, then press Done';
  no.textContent = mine ? "Can't" : 'No';
}
setInterval(tell, 1000);
let owed = false, trouble = false; // a Stop pressed while the card itself was reconnecting; no answer from the Mac
/** Stop and No, which work through the chat too. */
function order(m: { t: string; id?: number }) {
  if (!chat) { if (ws?.readyState === 1) send(m); else if (m.t === 'stop') owed = true; return; }
  ask('card_order', { do: m.t, id: m.id }).catch((e) => heard({ t: 'refused', do: m.t, why: e.message }));
}
stop.onclick = () => { stopping = true; order({ t: 'stop' }); tell(); };
/** They did what Claude asked. Never an answer to anything that needs a yes. */
const finished = () => { if (asks[0]?.kind === 'help') send({ t: 'done', id: asks[0].id }); };
turn.onclick = () => (hand ? ctl.click() : finished());
no.onclick = () => { if (asks[0]) order({ t: 'no', id: asks[0].id }); };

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
const end = (why: string) => { over = true; hold(false); stop.hidden = $('did').hidden = $('ask').hidden = $('locked').hidden = more.hidden = true; menu.hidden = true; note(why); };
const MOVED = 'Moved to the newer card';
function heard(m: any) {
  switch (m.t) {
    case 'mode': video = m.video; break;
    case 'hello': trouble = false; asks = m.asks; quick = m.feed !== undefined; case 'status': { const was = stopped; ({ stopped, paused } = m.status); if (stopped) stopping = false; /* it got lost on the way */ else if (stopping && far && (chat || m.t === 'hello')) order({ t: 'stop' }); if (stopped && !was && m.t === 'status') told(); break; }
    case 'stopping': stopping = m.on; if (!m.on) stopped = true; break;
    case 'asks': asks = m.asks; break;
    case 'tick': locked = m.locked === true; page = locked && /^https:\/\//.test(m.unlock ?? '') ? m.unlock : ''; refused &&= locked; awake = m.awake ?? 0; break;
    case 'did': last = { text: words(m.kind, m.detail), at: Date.now() }; break;
    case 'pointer': if (held) pointer(m); return;
    case 'control': hold(m.on); live(); return;
    case 'trouble': trouble = true; note(m.why); break;
    case 'refused': $('did').textContent = m.why; if (m.do === 'stop' && far) { stopping = false; stop.disabled = false; stop.textContent = 'Stop'; } return;
    default: return;
  }
  tell();
}
/** Pictures through the chat, until the card is looked at again: then video gets another try. */
async function pictures(machine: string) {
  chat = video = true; let failed = 0; if (owed) { owed = false; order({ t: 'stop' }); }
  while (!over) {
    if (document.hidden) { await new Promise<void>((r) => document.addEventListener('visibilitychange', () => r(), { once: true })); chat = false; tries = 0; return open(machine); }
    try {
      const p = await ask('card_picture'); failed = 0; if (p.moved) return end(MOVED);
      heard({ ...p, t: 'status' }); heard({ t: 'asks', asks: p.asks }); heard({ ...p, t: 'tick' });
      if (p.jpeg) { await picture(new Blob([Uint8Array.from(atob(p.jpeg), (c) => c.charCodeAt(0))], { type: 'image/jpeg' })); note('Pictures only', true); }
      else { note(p.why ?? 'Waiting'); await new Promise((r) => setTimeout(r, 1000)); }
    } catch (e: any) { if (++failed > 5) return end("Can't reach the Mac. Ask Claude to show it again"); note('Reconnecting'); await new Promise((r) => setTimeout(r, 1000 * failed)); }
  }
}
async function open(machine: string) {
  let url = LIVE + (machine ? `?machine=${encodeURIComponent(machine)}` : '');
  if (far) {
    const got = first ? { url: first } : await ask('card_ticket').catch(() => ({})) as any; first = undefined;
    if (got.moved) return end(MOVED); if (!got.url) return void pictures(machine); url = got.url;
  }
  const mine = ws = new WebSocket(url); ws.binaryType = 'arraybuffer';
  // A phone without Tailscale gets no answer at all, so it isn't waited for.
  const slow = far ? window.setTimeout(() => { if (mine.readyState === 0) mine.close(); }, 5000) : 0;
  ws.onopen = () => { clearTimeout(slow); tries = 0; codec = ''; send({ t: 'watch', on: !document.hidden }); if (owed) { owed = false; send({ t: 'stop' }); } };
  ws.onmessage = (e) => {
    if (typeof e.data !== 'string') { const b = new Uint8Array(e.data); if (b[0] === 1) frame(b.subarray(1)); else void picture(new Blob([b.subarray(1)], { type: 'image/png' })); return; }
    heard(JSON.parse(e.data));
  };
  ws.onclose = (e) => {
    hold(false); if (over) return;
    clearTimeout(slow); if (e.code === 4001) return end(MOVED);
    if (e.code === 4000) return end('Ended. Ask Claude to show it again');
    if (++tries > (far ? 1 : 5)) return far ? void pictures(machine) : end("Can't connect. Ask Claude to show it again");
    note('Reconnecting'); setTimeout(() => open(machine), 500 * tries);
  };
}
document.addEventListener('visibilitychange', () => send({ t: 'watch', on: !document.hidden }));

// The person's hand. Everything below reads and shows a place in the picture through `spot`, so
// a zoomed picture only has to change that.
type Place = { clientX: number; clientY: number };
// A pixel here is a few on the Mac, and a hidden Dock only opens from the very last one.
const along = (v: number, size: number) => (v < 1.5 ? 0 : v > size - 1.5 ? 0.9999 : v / size);
const spot = (e: Place) => { const b = canvas.getBoundingClientRect(); return { x: along(e.clientX - b.left, b.width), y: along(e.clientY - b.top, b.height) }; };
// With a Glass that has `feed`, the pointer here is the Mac's own, drawn by this page: it moves at
// once, and the Mac's follows. An older one only takes whole clicks, and shows a cross.
let quick = false;
const side = (e: MouseEvent) => (e.button === 2 || (e.button === 0 && e.ctrlKey) ? 'right' : 'left');
let at: { x: number; y: number } | null = null, moving = 0, pressed = '';
const go = () => { moving = 0; if (at) { send({ t: 'move', ...at }); at = null; moving = window.setTimeout(go, 8); } };
let was: Place | null = null, way = { x: 0, y: 0 }, pushing = 0;
/** A hand that leaves the picture pushes the Mac's pointer against that edge for a moment, as a mouse would. */
canvas.addEventListener('pointerleave', (e) => {
  const from = was; was = null; if (!held || !quick || pressed || !from) return;
  const b = canvas.getBoundingClientRect(), inside = (p: Place) => p.clientX > b.left && p.clientX < b.right && p.clientY > b.top && p.clientY < b.bottom;
  if (inside(e) && e.relatedTarget) return; // onto the menu, not out
  let p: Place = inside(e) ? { clientX: from.clientX + way.x, clientY: from.clientY + way.y } : e;
  if (inside(p)) {
    const to = [p.clientX - b.left, b.right - p.clientX, p.clientY - b.top, b.bottom - p.clientY], side = to.indexOf(Math.min(...to));
    p = { clientX: [b.left, b.right][side] ?? p.clientX, clientY: [, , b.top, b.bottom][side] ?? p.clientY };
  }
  const edge = spot(p); let left = 8; clearTimeout(moving); moving = 0; at = null; clearInterval(pushing);
  const push = () => { if (!held || !left--) return clearInterval(pushing); send({ t: 'move', ...edge }); };
  push(); pushing = window.setInterval(push, 50);
});
canvas.addEventListener('pointermove', (e) => { if (!held || !quick) return; clearInterval(pushing); if (was) way = { x: e.clientX - was.clientX, y: e.clientY - was.clientY }; was = e; at = spot(e); if (!moving) go(); });
canvas.addEventListener('pointerdown', (e) => { take(); if (!held || !quick || pressed || (e.button !== 0 && e.button !== 2)) return; flush(); at = null; canvas.setPointerCapture(e.pointerId); send({ t: 'down', ...spot(e), button: pressed = side(e) }); });
const lift = (e: PointerEvent) => { if (!pressed) return; at = null; send({ t: 'up', ...spot(e), button: pressed }); pressed = ''; };
canvas.addEventListener('pointerup', lift); canvas.addEventListener('pointercancel', lift);
let single = 0;
canvas.addEventListener('click', (e) => { if (!held || quick) return; flush(); clearTimeout(single); const at = spot(e); if (e.detail >= 2) send({ t: 'click', ...at, clicks: 2 }); else single = window.setTimeout(() => send({ t: 'click', ...at, clicks: 1 }), 180); });
canvas.addEventListener('contextmenu', (e) => { if (!held) return; e.preventDefault(); if (quick) return; flush(); send({ t: 'click', ...spot(e), button: 'right', clicks: 1 }); });
/** The Mac's pointer as this page's own, at its usual size on screen. */
function pointer(m: { w: number; h: number; hx: number; hy: number; scale: number; rgba: string }) {
  const c = document.createElement('canvas'); c.width = m.w; c.height = m.h;
  c.getContext('2d')!.putImageData(new ImageData(Uint8ClampedArray.from(atob(m.rgba), (x) => x.charCodeAt(0)), m.w, m.h), 0, 0);
  // Browsers show nothing past 128.
  const s = Math.max(m.scale || 1, Math.max(m.w, m.h) / 128), where = `${Math.round(m.hx / s)} ${Math.round(m.hy / s)}, default`;
  canvas.style.cursor = `url("${c.toDataURL()}") ${where}`; canvas.style.cursor = `image-set(url("${c.toDataURL()}") ${s}x) ${where}`;
}
let dx = 0, dy = 0, rolling = 0;
canvas.addEventListener('wheel', (e) => { if (!held) return; e.preventDefault(); dx += e.deltaX; dy += e.deltaY; const at = spot(e); rolling ||= window.setTimeout(() => { send({ t: 'scroll', ...at, dx, dy }); dx = dy = rolling = 0; }, quick ? 8 : 60); }, { passive: false });
// Typing. A field nobody sees takes it, so accents, other languages and dictation come out as
// they would anywhere else; keys that aren't text go to the Mac as keys.
const field = $<HTMLTextAreaElement>('keys');
const typing = () => held && !locked && document.hasFocus() && document.activeElement === field;
const take = () => { if (held) field.focus({ preventScroll: true }); };
function flush() { const text = field.value; field.value = ''; if (typing()) for (let i = 0; i < text.length; i += 200) send({ t: 'text', text: text.slice(i, i + 200) }); }
field.addEventListener('input', (e) => { if (!(e as InputEvent).isComposing) flush(); });
field.addEventListener('compositionend', flush);
for (const what of ['focus', 'blur']) { field.addEventListener(what, () => tell()); addEventListener(what, () => tell()); }
canvas.addEventListener('mousedown', (e) => { if (held) { e.preventDefault(); take(); } });
/** The key without what Shift or Option turn it into, by its place on the keyboard. */
const PLACES: Record<string, string> = { Minus: '-', Equal: '=', Comma: ',', Period: '.', Slash: '/', Semicolon: ';', Quote: "'", BracketLeft: '[', BracketRight: ']', Backslash: '\\', Backquote: '`' };
const plain = (e: KeyboardEvent) => e.key.length > 1 && e.key !== 'Dead' ? e.key : !e.altKey && /^[a-z0-9]$/i.test(e.key) ? e.key : e.code.match(/^(?:Key|Digit)(.)$/)?.[1].toLowerCase() ?? PLACES[e.code] ?? e.key;
field.addEventListener('keydown', (e) => {
  if (!typing() || e.isComposing) return;
  // macOS takes ⌘Space and ⌘Tab before this page sees them, so these stand in for them.
  const meant = e.metaKey || e.shiftKey ? undefined : e.code === 'Space' && e.ctrlKey && !e.altKey ? ' ' : e.code === 'Tab' && e.altKey && !e.ctrlKey ? 'Tab' : undefined;
  if (meant) { e.preventDefault(); e.stopPropagation(); flush(); if (!e.repeat) send({ t: 'key', key: meant, cmd: true }); return; }
  if ((e.key.length === 1 || e.key === 'Dead' || e.key === 'Process') && !e.metaKey && !e.ctrlKey) return; // text: `input` has it next
  e.preventDefault(); e.stopPropagation(); flush();
  send({ t: 'key', key: plain(e), cmd: e.metaKey, ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey });
});
// For the two that macOS keeps for the Mac in front of the person.
$('spot').onclick = () => { send({ t: 'key', key: ' ', cmd: true }); unfold(false); take(); };
$('swap').onclick = () => { send({ t: 'key', key: 'Tab', cmd: true }); unfold(false); take(); };
ctl.onclick = () => { unfold(false); send({ t: 'control', on: true, key: hand }); };
back.onclick = () => { flush(); send({ t: 'control', on: false }); finished(); };
const unfold = (on: boolean) => { menu.hidden = !on; more.setAttribute('aria-expanded', String(on)); };
more.onclick = () => unfold(menu.hidden);
document.addEventListener('click', (e) => { if (e.target !== more) unfold(false); });

// Glass's own page, where the passkey is asked for: opening it is all this does, so it's no matter who clicks.
$('unlock').onclick = () => { app.openLink({ url: page }).then((r) => { refused = !!r.isError; }, () => { refused = true; }).then(tell); };

const app = new App({ name: 'my-mac-live', version: '0.3.7' }, { availableDisplayModes: ['inline', 'fullscreen'] } as any);
/** Beside the chat (or over it) the card fills its space; in the chat it's as tall as the picture. */
const fit = () => {
  const c: any = app.getHostContext(), full = c?.displayMode === 'fullscreen', can: string[] | undefined = c?.availableDisplayModes, edge = c?.safeAreaInsets ?? {};
  document.body.classList.toggle('full', full); big.textContent = full ? 'Back to the chat' : 'Bigger'; big.hidden = !!can && !can.includes(full ? 'inline' : 'fullscreen');
  document.body.style.padding = full ? ['top', 'right', 'bottom', 'left'].map((k) => `${edge[k] ?? 0}px`).join(' ') : '';
  more.hidden = over || (big.hidden && ctl.hidden && !held);
};
big.onclick = async () => {
  const mode = document.body.classList.contains('full') ? 'inline' : 'fullscreen', no = "Claude can't move it now";
  await app.requestDisplayMode({ mode }).then((r) => r.mode === mode, () => false).then((ok) => { if (!ok) { note(no, true); until = Date.now() + 3000; } });
};
app.onhostcontextchanged = fit;
app.ontoolresult = (r: any) => {
  if (ws || over) return;
  if (r.isError) { over = true; return note(r.content?.[0]?.text ?? "Can't show that Mac"); }
  const machine = r.structuredContent?.machine ?? ''; card = r.structuredContent?.card ?? 0; first = r._meta?.['my-mac-live/live']?.url;
  // On a phone, Glass itself is the place to take over: it has the keyboard and the gestures.
  hand = far ? (matchMedia('(pointer: fine)').matches ? 'yes' : '') : r._meta?.['my-mac-live/hand'] ?? ''; hold(false); fit(); $('name').textContent = machine || 'This Mac'; open(machine);
};
/** So Claude knows why its next step was refused, before it tries one. */
const told = () => { app.updateModelContext({ content: [{ type: 'text', text: 'The user stopped you on their Mac. Do not use that Mac again until they say so here.' }] }).catch(() => {}); };
await app.connect(); fit();
