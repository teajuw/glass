// Plays the card in Chromium under the page rules Claude uses, against a real Glass showing its
// test pattern (`glass --test`: no real screen or input), and takes pictures of it.
//   GLASS_BIN=../target/debug/glass-host node test/look.mjs
import http from 'node:http'; import { createRequire } from 'node:module'; import { build } from 'esbuild'; import { start } from './helper.mjs';
import { spawn } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import readline from 'node:readline';
const { chromium } = createRequire(import.meta.url)('playwright');
const host = (await build({ stdin: { resolveDir: import.meta.dirname, loader: 'ts', contents: `import { AppBridge, PostMessageTransport } from '@modelcontextprotocol/ext-apps/app-bridge';
const f = document.querySelector('iframe'); const b = new AppBridge(null as any, { name: 'h', version: '1' }, {} as any, { hostContext: { displayMode: 'inline', availableDisplayModes: ['inline', 'fullscreen'] } as any });
b.onupdatemodelcontext = async (p) => { (window as any).told = p; return {}; };
b.onopenlink = async (p) => { ((window as any).opened ??= []).push(p.url); return (window as any).refuse ? { isError: true } : {}; };
// Like Claude: the side panel and full screen are both "fullscreen", and it may refuse.
const put = (mode: string, inset = 0) => { f.style.height = mode === 'fullscreen' ? '100vh' : '560px'; b.setHostContext({ displayMode: mode, availableDisplayModes: ['inline', 'fullscreen'], safeAreaInsets: { top: 0, right: 0, bottom: 0, left: inset } } as any); return { mode }; };
Object.assign(window as any, { put, asked: 0 }); (b as any).onrequestdisplaymode = async (r: any) => { (window as any).asked++; return (window as any).refuse ? { mode: f.style.height === '100vh' ? 'fullscreen' : 'inline' } : put(r.mode); };
b.oninitialized = async () => { await b.sendToolInput({ arguments: {} }); await b.sendToolResult({ content: [], structuredContent: {}, _meta: await (await fetch('/meta')).json() } as any); };
await b.connect(new PostMessageTransport(f.contentWindow, f.contentWindow)); f.src = 'http://127.0.0.1:8091/';` }, bundle: true, format: 'esm', write: false })).outputFiles[0].text;
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'glass-')), env = { GLASS_CONFIG_DIR: dir, GLASS_CODEX_PATH: '/nonexistent' }, bin = path.resolve(process.env.GLASS_BIN), base = 'http://127.0.0.1:8092';
const mac = spawn(bin, ['--test', '--http-port', '8092', '--wt-port', '8093', '--log-dir', dir, '--downloads-dir', dir, '--fps', '30', '--bind', '127.0.0.1'], { env: { ...process.env, ...env, GLASS_TEST_OS: 'macos' }, stdio: 'ignore' });
while (!fs.existsSync(path.join(dir, 'status.json'))) await new Promise((r) => setTimeout(r, 100));
const s = start({ ...env, GLASS_BIN: bin }), { html: c, shown } = await s.card(); if (shown.isError) throw new Error(shown.content[0].text);
// Claude, using the Mac through Glass's own tools.
const claude = spawn(bin, ['mcp'], { env: { ...process.env, ...env }, stdio: ['pipe', 'pipe', 'ignore'] }), heard = []; let asked = 0;
readline.createInterface({ input: claude.stdout }).on('line', (x) => heard.push(JSON.parse(x)));
const does = (name, args) => claude.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: ++asked, method: 'tools/call', params: { name, arguments: args } }) + '\n');
const input = async () => (await (await fetch(`${base}/test/input`)).json()).events;
const csp = `default-src 'self'; script-src 'self' 'unsafe-inline' 'unsafe-eval' blob: data:; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self' ${c._meta.ui.csp.connectDomains.join(' ')}; media-src 'self' blob: data:; worker-src 'self' blob:; base-uri 'self'; object-src 'none'; form-action 'self'; upgrade-insecure-requests; block-all-mixed-content`;
http.createServer((q, r) => { if (q.url === '/meta') return r.end(JSON.stringify(shown._meta)); r.setHeader('content-type', q.url === '/h.js' ? 'text/javascript' : 'text/html'); r.end(q.url === '/h.js' ? host : '<body style="margin:0"><iframe sandbox="allow-scripts allow-same-origin allow-forms" style="width:100%;height:560px;border:0"></iframe><script type=module src=/h.js></script>'); }).listen(8090);
http.createServer((q, r) => { r.setHeader('content-type', 'text/html'); r.setHeader('content-security-policy', csp); r.end(c.text); }).listen(8091);
const br = await chromium.launch(), p = await br.newPage({ viewport: { width: 820, height: 640 } }), log = []; p.on('console', (m) => m.type() === 'error' && log.push(m.text())); p.on('pageerror', (e) => log.push(e.message));
await p.goto('http://localhost:8090/'); let f; while (!(f = p.frames().find((x) => x.url().includes('8091')))) await p.waitForTimeout(50);
const now = (id) => f.innerText('#' + id), shot = (n) => p.screenshot({ path: `${n}.png` }), sure = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
const wait = (fn, arg) => f.waitForFunction(fn, arg, { timeout: 8000 });
await wait(() => document.querySelector('#dot').className === 'dot on').catch(async (e) => { console.log('note:', await now('note'), log); await shot('stuck'); throw e; });
const rate = await f.evaluate(async () => { const c = document.querySelector('#c').getContext('2d'); let n = 0, was = '', gap = 0, at = performance.now(); const t = at; while (performance.now() - t < 3000) { await new Promise(requestAnimationFrame); const d = c.getImageData(0, 200, c.canvas.width, 1).data; let h = 0; for (let i = 0; i < d.length; i += 4) h = (h * 31 + d[i]) | 0; if (h !== was) { n++; gap = Math.max(gap, performance.now() - at); at = performance.now(); was = h; } } return { perSecond: n / 3, longestGapMs: Math.round(gap) }; });
sure(rate.perSecond > 20, `video plays: ${JSON.stringify(rate)}`);
does('click', { x: 320, y: 180 }); await wait(() => /^Clicked/.test(document.querySelector('#did').innerText)); sure(true, `says what Claude does: "${await now('did')}"`); await shot('watching');
does('confirm', { action: 'Send the email to Sam: "Running ten minutes late"' }); await wait(() => !document.querySelector('#ask').hidden); sure((await now('ask')).includes('Send the email'), 'shows what needs a yes'); await shot('needs-yes');
await p.setViewportSize({ width: 390, height: 640 }); await p.waitForTimeout(200); await shot('needs-yes-phone'); await p.setViewportSize({ width: 820, height: 640 }); await f.click('#no'); await wait(() => document.querySelector('#ask').hidden); await p.waitForTimeout(200); sure(/no|declin|didn/i.test(JSON.stringify(heard.at(-1))), `Claude hears no: ${JSON.stringify(heard.at(-1).result?.content)}`);
await f.click('#more'); await shot('more'); await f.click('#ctl'); await wait(() => document.body.classList.contains('held')); await fetch(`${base}/test/input`, { method: 'DELETE' });
await f.click('#c', { position: { x: 100, y: 100 } }); await p.waitForTimeout(300); await p.keyboard.type('hello'); await p.keyboard.press('Enter'); await p.waitForTimeout(500);
const mine = await input(); sure(mine.some((e) => e.t === 'move') && mine.length > 3, `taking over reaches the Mac: ${JSON.stringify(mine).slice(0, 300)}`); const before = heard.length; does('click', { x: 10, y: 10 }); await p.waitForTimeout(6000);
sure(heard.length === before, 'Claude waits while you hold the Mac'); await shot('held'); await f.click('#back');
await p.waitForTimeout(6500); sure(heard.length === before + 1 && /since you last looked/.test(JSON.stringify(heard.at(-1).result)), 'and is told to look again after you give it back'); does('screenshot', {}); await p.waitForTimeout(800);
// "Your turn": Claude asks for a hand, the person takes over and presses Done, and Claude has to look before it goes on.
const answered = heard.length; does('request_help', { message: 'Sign in to the shop. Claude never sees your password.' }); await wait(() => document.querySelector('#ask').className === 'turn' && !document.querySelector('#ask').hidden && document.querySelector('#note').innerText === 'Waiting for you');
sure(/^Your turn/.test(await now('ask')) && await now('turn') === 'Take control' && await now('back') !== 'Done', `it says it's your turn: ${JSON.stringify(await now('ask'))}`); await shot('your-turn'); await p.setViewportSize({ width: 390, height: 640 }); await p.waitForTimeout(200); await shot('your-turn-phone'); await p.setViewportSize({ width: 820, height: 640 });
await f.click('#turn'); await wait(() => document.querySelector('#back').innerText === 'Done' && !document.querySelector('#back').hidden); sure(!(await f.isVisible('#turn')) && heard.length === answered, 'taking control is not Done yet'); await f.click('#c', { position: { x: 120, y: 120 } }); await p.waitForTimeout(300); await shot('your-turn-held');
await f.click('#back'); await wait(() => document.querySelector('#ask').hidden); await p.waitForTimeout(400); sure(/says it's done[^]*look/.test(JSON.stringify(heard.at(-1).result)), `Done reaches Claude: ${JSON.stringify(heard.at(-1).result?.content)}`); sure(await now('note') === 'Live' && !(await f.isVisible('#back')), 'and the Mac is given back');
does('click', { x: 10, y: 10 }); await p.waitForTimeout(6000); sure(heard.at(-1).result.isError && /since you last looked/.test(JSON.stringify(heard.at(-1).result)), 'Claude has to look first'); does('screenshot', {}); await p.waitForTimeout(800); does('click', { x: 10, y: 10 }); await p.waitForTimeout(500); sure(!heard.at(-1).result.isError, 'then it goes on');
await fetch(`${base}/test/locked?on=true`, { method: 'POST' }); await wait(() => !document.querySelector('#locked').hidden); await shot('locked'); sure(/locked/.test((await s.card()).shown.content[0].text), 'a locked Mac says so, on the card and to Claude');
sure(!(await f.isVisible('#unlock')), 'no Unlock without a passkey');
// Only the page of the passkey is read here, so the rest needn't be real.
const page = 'https://mac.example:8080'; fs.writeFileSync(path.join(dir, 'unlock.json'), JSON.stringify([{ id: 'a', key: 'b', origin: page, sealed: 'c' }, { id: 'd', key: 'e', origin: 'https://0123.glass-app.invalid', sealed: 'f' }]));
await f.waitForSelector('#unlock', { state: 'visible', timeout: 8000 }); await shot('locked-unlock'); await f.click('#unlock'); await p.waitForTimeout(200); sure(JSON.stringify(await p.evaluate(() => window.opened)) === JSON.stringify([page]), 'Unlock opens Glass, where the passkey is asked for');
await p.setViewportSize({ width: 390, height: 640 }); await p.waitForTimeout(200); await shot('locked-unlock-phone'); await p.setViewportSize({ width: 820, height: 640 });
await p.evaluate(() => { window.refuse = true; }); await f.click('#unlock'); await wait((page) => document.querySelector('#lockedHow').innerText.includes(page), page); sure(!(await f.isVisible('#unlock')), "where Claude won't open it, the address is shown"); await p.evaluate(() => { window.refuse = false; });
await fetch(`${base}/test/locked?on=false`, { method: 'POST' }); await wait(() => document.querySelector('#locked').hidden);
// Keeping it awake: Claude asks through the card's own tools, the yes is given on Glass's page.
const awake = async () => (await s.call('tools/call', { name: 'ask_to_keep_awake', arguments: { minutes: 60, why: 'renaming your photos' } })).result.content[0].text;
await awake(); await wait(() => document.querySelector('#ask').innerText.includes('60 minutes')); await shot('awake-asks'); sure(/hasn't answered/.test(await awake()), 'it asks before keeping the Mac awake');
const viewer = await br.newPage(); await viewer.goto(`${base}/#t=${fs.readFileSync(path.join(dir, 'token'), 'utf8').trim()}`); await viewer.getByRole('button', { name: 'Allow', exact: true }).click({ timeout: 15000 });
await wait(() => document.querySelector('#awake').innerText.includes('until')); await shot('awake'); sure(/stays on until/.test(await awake()), `after a yes in Glass: ${await now('awake')}`); await viewer.close();
const t0 = Date.now(); await f.click('#stop'); await wait(() => document.querySelector('#stop').innerText === 'Stopped'); sure(true, `Stop shows in ${Date.now() - t0} ms`); await fetch(`${base}/test/input`, { method: 'DELETE' });
does('click', { x: 50, y: 50 }); await p.waitForTimeout(700); sure(heard.at(-1).result.isError && !(await input()).length, `Claude is refused: ${JSON.stringify(heard.at(-1).result.content)}`); await shot('stopped');
await wait(() => !document.querySelector('#awake').innerText); sure(true, 'Stop also lets the Mac sleep');
sure(JSON.stringify(await p.evaluate(() => window.told ?? '')).includes('stopped you'), 'the chat is told');
await f.click('#more'); await f.click('#big'); await p.waitForTimeout(400); await shot('full'); await p.setViewportSize({ width: 390, height: 700 }); await p.waitForTimeout(300); await shot('phone');
// Beside the chat: opened there by Claude, at its usual width and its narrowest, and back again.
const full = () => f.evaluate(() => { const c = document.querySelector('.card').getBoundingClientRect(), v = document.querySelector('#c').getBoundingClientRect(); return { fills: Math.abs(c.bottom - innerHeight) < 1, left: c.left, fits: document.documentElement.scrollWidth <= innerWidth && v.width <= c.width + 1 && v.bottom <= innerHeight + 1, ratio: v.width / v.height }; }), menu = async () => { await f.click('#more'); return now('big'); };
sure(await menu() === 'Back to the chat', 'the menu brings it back'); await f.click('#big'); await wait(() => !document.body.classList.contains('full')); sure(await menu() === 'Bigger', 'and out again'); await f.click('#more');
const moves = await p.evaluate(() => window.asked); await p.evaluate(() => window.put('fullscreen', 10)); await wait(() => document.body.classList.contains('full')); sure(await p.evaluate(() => window.asked) === moves, 'Claude can open it beside the chat by itself');
for (const width of [620, 320]) { await p.setViewportSize({ width, height: 800 }); await p.waitForTimeout(250); const r = await full(); sure(r.fills && r.fits && r.left === 10 && Math.abs(r.ratio - 1.6) < 0.4, `it fits a panel ${width} wide: ${JSON.stringify(r)}`); await shot(`panel-${width}`); }
await p.evaluate(() => { window.refuse = true; }); await menu(); await f.click('#big'); await wait(() => /can't move/.test(document.querySelector('#note').innerText)); sure(true, 'it says so when Claude refuses');
sure(!log.length, `no page errors ${log}`);
await br.close(); claude.kill(); s.stop(); mac.kill(); process.exit();
