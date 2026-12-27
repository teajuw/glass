import { App } from '@modelcontextprotocol/ext-apps/app-with-deps';
declare const LIVE: string;
const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const canvas = $<HTMLCanvasElement>('c'), ctx = canvas.getContext('2d')!, big = $<HTMLButtonElement>('big');
let ws: WebSocket | null = null, held = false, over = false, drawing = false, next: Blob | null = null, tries = 0;
const note = (text: string, live = false) => { $('note').textContent = text; $('dot').className = live ? 'dot on' : 'dot'; };
const send = (m: object) => { if (ws?.readyState === 1) ws.send(JSON.stringify(m)); };
const hold = (on: boolean) => { held = on; document.body.classList.toggle('held', on); $('ctl').textContent = on ? 'Give back' : 'Take control'; if (on) canvas.focus(); };
const live = () => note(held ? 'Live. You have control' : 'Live', true);

async function draw(b: Blob) {
  next = b; if (drawing) return; drawing = true;
  while (next) { const p = await createImageBitmap(next).catch(() => null); next = null as Blob | null; if (!p) continue; if (canvas.width !== p.width || canvas.height !== p.height) { canvas.width = p.width; canvas.height = p.height; } ctx.drawImage(p, 0, 0); p.close(); }
  drawing = false; live();
}
function open(machine: string) {
  ws = new WebSocket(LIVE + (machine ? `?machine=${encodeURIComponent(machine)}` : ''));
  ws.onopen = () => { tries = 0; send({ t: 'watch', on: !document.hidden }); };
  ws.onmessage = (e) => {
    if (e.data instanceof Blob) return void draw(e.data);
    const m = JSON.parse(e.data);
    if (m.t === 'control') { hold(m.on); live(); } else if (m.t === 'trouble') note(m.why); else if (m.t === 'refused') note(m.why, true);
  };
  ws.onclose = (e) => {
    hold(false); if (over) return;
    if (e.code === 4001) { over = true; return note('Moved to the newer card below'); }
    if (e.code === 4000) { over = true; return note('Ended. Ask Claude to show it again'); }
    if (++tries > 5) return note("Can't connect. Ask Claude to show it again");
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
$('ctl').onclick = () => { flush(); send({ t: 'control', on: !held }); };

const app = new App({ name: 'my-mac-live', version: '0.1.0' }, { availableDisplayModes: ['inline', 'fullscreen'] } as any);
const fit = () => { const c: any = app.getHostContext(); document.body.classList.toggle('full', c?.displayMode === 'fullscreen'); big.hidden = c?.displayMode === 'fullscreen' || (c?.availableDisplayModes && !c.availableDisplayModes.includes('fullscreen')); };
big.onclick = () => app.requestDisplayMode({ mode: 'fullscreen' }).catch(() => note("Claude can't make it bigger here", true));
app.onhostcontextchanged = fit;
app.ontoolresult = (r: any) => {
  if (ws || over) return;
  if (r.isError) { over = true; return note(r.content?.[0]?.text ?? "Can't show that Mac"); }
  const machine = r.structuredContent?.machine ?? ''; $('name').textContent = machine || 'This Mac'; open(machine);
};
await app.connect(); fit();
