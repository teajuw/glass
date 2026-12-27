import { App } from '@modelcontextprotocol/ext-apps/app-with-deps';
const $ = (id: string) => document.getElementById(id)!;
const canvas = $('c') as HTMLCanvasElement, ctx = canvas.getContext('2d')!;
const rows = new Map<string, string>();
const row = (k: string, v: string) => { rows.set(k, v); $('t').replaceChildren(...[...rows].map(([a, b]) => { const r = document.createElement('tr'); for (const x of [a, b]) { const d = document.createElement('td'); d.textContent = x; r.append(d); } return r; })); };
const state = (s: string, how: string, on: boolean) => { $('state').textContent = s; $('how').textContent = how; $('dot').className = on ? 'dot on' : 'dot'; };
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const med = (a: number[]) => (a.length ? Math.round([...a].sort((x, y) => x - y)[a.length >> 1]) : NaN);
const p95 = (a: number[]) => (a.length ? Math.round([...a].sort((x, y) => x - y)[Math.floor(a.length * 0.95)]) : NaN);
let control = false, tap: { x: number; y: number; at: number } | null = null, sock: WebSocket | null = null; const taps: number[] = [];
const blocked: string[] = [];
document.addEventListener('securitypolicyviolation', (e) => blocked.push(`${e.effectiveDirective} ${e.blockedURI}`));
const app = new App({ name: 'live-view-test', version: '1.0.0' }, { availableDisplayModes: ['inline', 'fullscreen'] } as any);
let gotUrl!: (u: string) => void; const url = new Promise<string>((r) => (gotUrl = r));
app.ontoolresult = (r: any) => { if (r.structuredContent?.ws) gotUrl(r.structuredContent.ws); };
$('ctl').onclick = () => { control = !control; $('ctl').className = control ? 'on' : ''; $('ctl').textContent = control ? 'Give back' : 'Take control'; };
$('big').onclick = async () => { try { const r = await app.requestDisplayMode({ mode: 'fullscreen' }); row('Bigger view', r.mode === 'fullscreen' ? 'works' : `refused (${r.mode})`); } catch (e: any) { row('Bigger view', 'failed: ' + e.message); } };
canvas.onpointerdown = (e) => { if (!control) return; const b = canvas.getBoundingClientRect(); tap = { x: (e.clientX - b.left) / b.width, y: (e.clientY - b.top) / b.height, at: performance.now() }; if (sock?.readyState === 1) sock.send(JSON.stringify({ tap: tap.at, x: tap.x, y: tap.y })); };
const mark = (x: number, y: number) => { ctx.strokeStyle = '#22a045'; ctx.lineWidth = canvas.width / 160; ctx.beginPath(); ctx.arc(x * canvas.width, y * canvas.height, canvas.width / 40, 0, 7); ctx.stroke(); };

async function byTools(ms: number) {
  state('Live', 'pictures sent through the chat', true);
  const times: number[] = []; const end = performance.now() + ms; const t0 = performance.now();
  while (performance.now() < end) {
    const t = performance.now();
    const r: any = await app.callServerTool({ name: 'next_frame', arguments: tap ? { x: tap.x, y: tap.y } : {} });
    if (r.isError || !r.structuredContent?.png) throw new Error(JSON.stringify(r.content)?.slice(0, 120) ?? 'no picture');
    const bin = Uint8Array.from(atob(r.structuredContent.png), (c) => c.charCodeAt(0));
    const bmp = await createImageBitmap(new Blob([bin], { type: 'image/png' })); ctx.drawImage(bmp, 0, 0, canvas.width, canvas.height); bmp.close();
    times.push(performance.now() - t);
  }
  return `works: ${(times.length / ((performance.now() - t0) / 1000)).toFixed(1)} pictures a second, ${med(times)} ms each (slowest 5%: ${p95(times)} ms)`;
}
async function bySocket(u: string, ms: number) {
  if (typeof VideoDecoder === 'undefined') row('Video decoder', 'missing here'); else row('Video decoder', 'available');
  const ws = new WebSocket(u); ws.binaryType = 'arraybuffer';
  await new Promise<void>((ok, no) => { ws.onopen = () => ok(); ws.onerror = () => no(new Error('refused' + (blocked.length ? ` by the chat's rules (${blocked.at(-1)})` : ''))); setTimeout(() => no(new Error('no answer in 8 s')), 8000); });
  sock = ws; let drawn = 0, bad = '', last = 0; const gaps: number[] = [], dec: number[] = [], rtt: number[] = []; const at = new Map<number, number>();
  const vd = new VideoDecoder({ output: (f) => { if (canvas.width !== f.displayWidth) { canvas.width = f.displayWidth; canvas.height = f.displayHeight; } ctx.drawImage(f, 0, 0); if (tap) mark(tap.x, tap.y); dec.push(performance.now() - (at.get(f.timestamp) ?? 0)); at.delete(f.timestamp); f.close(); const n = performance.now(); if (last) gaps.push(n - last); last = n; drawn++; }, error: (e) => (bad = e.message) });
  vd.configure({ codec: 'avc1.42001f', optimizeForLatency: true } as any);
  let ready = false;
  ws.onmessage = (e) => {
    if (typeof e.data === 'string') { const m = JSON.parse(e.data); if (m.ping) rtt.push(performance.now() - m.ping); if (m.tap) { taps.push(performance.now() - m.tap); row('Taps sent back', `${taps.length}, there and back in ${med(taps)} ms`); } return; }
    const v = new DataView(e.data); const key = v.getUint8(0) === 1; if (key) ready = true; if (!ready || vd.state !== 'configured') return;
    const ts = v.getUint32(1) * 33333; at.set(ts, performance.now()); vd.decode(new EncodedVideoChunk({ type: key ? 'key' : 'delta', timestamp: ts, data: new Uint8Array(e.data, 5) }));
  };
  state('Live', 'real video, straight from the server', true);
  const t0 = performance.now(); while (performance.now() - t0 < ms) { if (ws.readyState === 1) ws.send(JSON.stringify({ ping: performance.now() })); await sleep(250); }
  if (bad) throw new Error('decoder: ' + bad); if (!drawn) throw new Error('connected, but no picture');
  ws.onclose = () => state('Ended', 'the test stops after 3 minutes', false);
  return `works: ${(drawn / ((performance.now() - t0) / 1000)).toFixed(0)} frames a second at ${canvas.width}x${canvas.height}, ${med(rtt)} ms there and back, ${med(dec)} ms to decode, longest stall ${Math.round(Math.max(...gaps))} ms`;
}
(async () => {
  await app.connect(); const c: any = app.getHostContext();
  row('Where', [c?.platform, c?.userAgent, c?.displayMode].filter(Boolean).join(', ') || 'unknown');
  const u = await url;
  try { row('Pictures through the chat', 'testing'); row('Pictures through the chat', await byTools(6000)); } catch (e: any) { row('Pictures through the chat', 'failed: ' + e.message); }
  try { row('Real video', 'testing'); row('Real video', await bySocket(u, 6000)); } catch (e: any) { row('Real video', 'failed: ' + e.message); state('Not live', 'see below', false); }
  document.body.dataset.done = '1';
  try { await app.updateModelContext({ content: [{ type: 'text', text: 'Live view test results:\n' + [...rows].map(([a, b]) => `${a}: ${b}`).join('\n') }] }); } catch {}
})();
