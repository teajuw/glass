// Times the person's hand on the card: how long until a click, a move and a drag reach the Mac.
// A real Glass showing its test pattern, reached over a line that adds DELAY ms each way.
//   GLASS_BIN=../target/debug/glass-host DELAY=10 node test/hand.mjs
import net from 'node:net'; import http from 'node:http'; import { createRequire } from 'node:module'; import { build } from 'esbuild'; import { start } from './helper.mjs';
import { spawn } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path';
const { chromium } = createRequire(import.meta.url)('playwright'), sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sure = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const bin = path.resolve(process.env.GLASS_BIN), DELAY = Number(process.env.DELAY ?? 10), dir = fs.mkdtempSync(path.join(os.tmpdir(), 'glass-')), base = 'http://127.0.0.1:8192';
const mac = spawn(bin, ['--test', '--http-port', '8192', '--wt-port', '8193', '--log-dir', dir, '--downloads-dir', dir, '--fps', '30', '--bind', '127.0.0.1'], { env: { ...process.env, GLASS_CONFIG_DIR: dir, GLASS_CODEX_PATH: '/nonexistent', GLASS_TEST_OS: 'macos' }, stdio: 'ignore' });
while (!fs.existsSync(path.join(dir, 'status.json'))) await sleep(100);
net.createServer((a) => { const b = net.connect(8192, '127.0.0.1'); for (const [x, y] of [[a, b], [b, a]]) { x.setNoDelay(true); x.on('data', (d) => setTimeout(() => y.writable && y.write(d), DELAY)); x.on('close', () => y.destroy()); x.on('error', () => {}); } }).listen(8194);
// `glass live`, sent over that line.
const far = path.join(dir, 'glass'); fs.writeFileSync(far, `#!/bin/sh\nif [ "$1" = live ]; then exec "${bin}" "$@" --url http://127.0.0.1:8194 --token-file "${dir}/token"; fi\nexec "${bin}" "$@"\n`, { mode: 0o755 });
const s = start({ GLASS_CONFIG_DIR: dir, GLASS_BIN: far }), { html: c, shown } = await s.card(); if (shown.isError) throw new Error(shown.content[0].text);
const host = (await build({ stdin: { resolveDir: import.meta.dirname, loader: 'ts', contents: `import { AppBridge, PostMessageTransport } from '@modelcontextprotocol/ext-apps/app-bridge';
const f = document.querySelector('iframe'); const b = new AppBridge(null as any, { name: 'h', version: '1' }, {} as any, { hostContext: { displayMode: 'inline', availableDisplayModes: ['inline'] } as any });
b.oninitialized = async () => { await b.sendToolInput({ arguments: {} }); await b.sendToolResult({ content: [], structuredContent: {}, _meta: ${JSON.stringify(shown._meta)} } as any); };
await b.connect(new PostMessageTransport(f.contentWindow, f.contentWindow)); f.src = 'http://127.0.0.1:8191/';` }, bundle: true, format: 'esm', write: false })).outputFiles[0].text;
http.createServer((q, r) => { r.setHeader('content-type', q.url === '/h.js' ? 'text/javascript' : 'text/html'); r.end(q.url === '/h.js' ? host : '<body style="margin:0"><iframe style="width:100%;height:560px;border:0"></iframe><script type=module src=/h.js></script>'); }).listen(8190);
http.createServer((q, r) => { r.setHeader('content-type', 'text/html'); r.end(c.text); }).listen(8191);
const br = await chromium.launch(), p = await br.newPage({ viewport: { width: 820, height: 640 } }); await p.goto('http://localhost:8190/');
let f; while (!(f = p.frames().find((x) => x.url().includes('8191')))) await sleep(50);
await f.waitForFunction(() => document.querySelector('#dot').className === 'dot on'); await sleep(500);
const input = async () => (await (await fetch(`${base}/test/input`)).json()).events, clear = () => fetch(`${base}/test/input`, { method: 'DELETE' });
await f.click('#more'); await f.click('#ctl'); await f.waitForFunction(() => document.body.classList.contains('held')); await sleep(300);
const box = await (await f.$('#c')).boundingBox(), mid = (a) => a.sort((x, y) => x - y)[a.length >> 1], spots = 15;
/** Does something and waits until the Mac got it; Playwright's own time isn't counted. */
async function timed(act, came, type, most = 600) {
  await clear(); await f.evaluate((type) => { window.when = 0; addEventListener(type, () => { window.when ||= performance.timeOrigin + performance.now(); }, { capture: true, once: true }); }, type);
  const doing = act(); const until = Date.now() + most; let got = 0; while (!got && Date.now() < until) { if ((await input()).some(came)) got = performance.timeOrigin + performance.now(); }
  await doing; return got ? got - await f.evaluate(() => window.when) : Infinity;
}
const at = (i) => [box.x + 60 + i * 20, box.y + 60 + (i % 5) * 30], clicks = [], moves = [];
for (let i = 0; i < spots; i++) { clicks.push(await timed(() => p.mouse.click(...at(i)), (e) => e.t === 'down', 'pointerdown')); await sleep(450); }
for (let i = 0; i < spots; i++) { moves.push(await timed(() => p.mouse.move(...at(i)), (e) => e.t === 'move', 'pointermove', 300)); await sleep(50); }
console.log(`     ${DELAY * 2} ms there and back; click: ${mid(clicks).toFixed(0)} ms, move: ${mid(moves).toFixed(0)} ms, until the Mac has it`);
sure(mid(clicks) < DELAY * 2 + 30, 'a click goes at once'); sure(mid(moves) < DELAY * 2 + 30, "the Mac's pointer follows");
// A second of steady moving, then a drag: nothing piles up, and it ends where the hand did.
await clear(); const t = Date.now(); let n = 0; while (Date.now() - t < 1000) { n++; await p.mouse.move(box.x + 50 + (n % 300), box.y + 100); }
await p.mouse.move(box.x + 100, box.y + 100); await p.mouse.down(); await p.mouse.move(box.x + 300, box.y + 200, { steps: 10 }); await p.mouse.up(); const t1 = Date.now();
while (!(await input()).some((e) => e.t === 'up') && Date.now() - t1 < 2000) await sleep(2); const took = Date.now() - t1, all = await input(), down = all.findIndex((e) => e.t === 'down'), up = all.findIndex((e) => e.t === 'up');
sure(down > 0 && up > down && took < DELAY * 4 + 40 && all.slice(down, up).some((e) => e.t === 'move') && Math.abs(all[up - 1]?.x - 300 / box.width) < 0.01, `a drag arrives whole, ${took} ms after it ends (${all.length} events for ${n} moves)`);
sure(/image-set|url/.test(await f.evaluate(() => document.querySelector('#c').style.cursor)), "the Mac's own pointer is drawn by the card");
await clear(); await p.keyboard.type('hello'); await sleep(300); sure((await input()).filter((e) => e.t === 'text').map((e) => e.text).join('') === 'hello', 'typing arrives in order');
// Out over an edge, slowly and fast: the Mac's pointer ends on the last pixel and is pushed there.
let short = ''; for (const [side, to, steps, good] of [['bottom', [box.x + 200, box.y + box.height + 40], 12, (e) => e.y > 0.9995], ['bottom, fast', [box.x + 200, box.y + box.height + 40], 1, (e) => e.y > 0.9995], ['top', [box.x + 200, box.y - 30], 6, (e) => e.y === 0], ['left', [box.x - 5, box.y + 100], 6, (e) => e.x === 0]]) {
  await p.mouse.move(box.x + 200, box.y + 120); await p.mouse.move(box.x + 205, box.y + 125); await clear(); await p.mouse.move(...to, { steps }); await sleep(500); const got = (await input()).filter((e) => e.t === 'move'); if (got.filter(good).length < 5) short += `${side}: ${JSON.stringify(got.at(-1))} `;
}
sure(!short, `a hidden Dock's edge is reached ${short}`); await p.mouse.move(box.x + 90, box.y + 90);
// Keys that aren't text, accents, and where typing goes.
const pressing = async (keys, codes) => { await clear(); await p.keyboard.press(keys); await sleep(120); const got = (await input()).filter((e) => e.t === 'keydown').map((e) => e.keycode); return JSON.stringify(got) === JSON.stringify(codes) ? '' : `${keys}: ${got} `; };
let wrong = ''; for (const [k, c] of [['Enter', [0x24]], ['Backspace', [0x33]], ['Delete', [0x75]], ['Tab', [0x30]], ['Escape', [0x35]], ['ArrowLeft', [0x7b]], ['Shift+ArrowDown', [0x38, 0x7d]], ['Alt+ArrowRight', [0x3a, 0x7c]], ['Meta+c', [0x37, 0x08]], ['Meta+v', [0x37, 0x09]], ['Meta+Shift+z', [0x37, 0x38, 0x06]], ['Meta+Comma', [0x37, 0x2b]], ['F5', [0x60]], ['Control+Space', [0x37, 0x31]], ['Alt+Tab', [0x37, 0x30]]]) wrong += await pressing(k, c);
sure(!wrong, `keys and shortcuts arrive ${wrong}`);
const texts = async () => (await input()).filter((e) => e.t === 'text').map((e) => e.text).join(''), says = () => f.innerText('#did');
await clear(); const cdp = await p.context().newCDPSession(p); await cdp.send('Input.imeSetComposition', { text: '´', selectionStart: 1, selectionEnd: 1 }); await sleep(100); const half = await texts(); await cdp.send('Input.insertText', { text: 'é' }); await sleep(200); sure(!half && await texts() === 'é', 'an accent arrives once, when it is done');
const on = await says(); await p.screenshot({ path: 'typing.png' }); await f.evaluate(() => document.activeElement.blur()); await clear(); await p.keyboard.type('no'); await sleep(200); sure(/goes to/.test(on) && /Click the picture/.test(await says()) && !(await texts()), `it says where typing goes: "${on}", then "${await says()}"`);
await p.mouse.click(box.x + 80, box.y + 80); await sleep(100); await clear(); await p.keyboard.type('yes'); await sleep(200); sure(await texts() === 'yes', 'a click on the picture brings typing back');
await f.click('#more'); await p.screenshot({ path: 'menu.png' }); await clear(); await f.click('#spot'); await sleep(200); sure((await input()).some((e) => e.t === 'keydown' && e.keycode === 0x31), 'Spotlight opens from the menu');
await fetch(`${base}/test/locked?on=true`, { method: 'POST' }); await f.waitForFunction(() => !document.querySelector('#locked').hidden); await clear(); await p.keyboard.type('no'); await sleep(200); sure(!(await texts()), 'nothing is typed into a locked screen'); await fetch(`${base}/test/locked?on=false`, { method: 'POST' }); await f.waitForFunction(() => document.querySelector('#locked').hidden);
await f.click('#back'); await sleep(200); await clear(); await p.keyboard.type('no'); await sleep(200); sure(!(await input()).length, 'after giving back, nothing is typed'); await f.click('#more'); await f.click('#ctl'); await sleep(300); await p.mouse.move(box.x + 90, box.y + 90);
// The card goes away in the middle of a drag.
await clear(); await p.mouse.down(); await sleep(200); await p.close(); await sleep(800); sure((await input()).at(-1)?.t === 'up', 'a button never stays down');
await br.close(); s.stop(); mac.kill(); process.exit();
