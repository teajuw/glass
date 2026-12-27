// Plays Glass's own copy of the card (phone.rs) the way a connector on claude.ai gets it: signed
// in, through /mcp, on another site's page. Against a real Glass showing its test pattern.
//   GLASS_BIN=../target/debug/glass-host node test/far.mjs
// First as one of the owner's devices, with live video. Then as a device Glass doesn't know,
// which gets no socket, only pictures through the chat.
import http from 'node:http'; import { createRequire } from 'node:module'; import { build } from 'esbuild'; import { createHash, randomBytes } from 'node:crypto';
import { spawn } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import WebSocket from 'ws';
const { chromium } = createRequire(import.meta.url)('playwright');
const host = (await build({ stdin: { resolveDir: import.meta.dirname, loader: 'ts', contents: `import { AppBridge, PostMessageTransport } from '@modelcontextprotocol/ext-apps/app-bridge';
const f = document.querySelector('iframe'); const b = new AppBridge(null as any, { name: 'h', version: '1' }, { serverTools: {} } as any, { hostContext: { displayMode: 'inline', availableDisplayModes: ['inline', 'fullscreen'] } as any });
b.oncalltool = async (p) => (await fetch('/call', { method: 'POST', body: JSON.stringify(p) })).json(); b.onupdatemodelcontext = async (p) => { (window as any).told = p; return {}; };
b.oninitialized = async () => { await b.sendToolInput({ arguments: {} }); await b.sendToolResult(await (await fetch('/shown')).json()); };
await b.connect(new PostMessageTransport(f.contentWindow, f.contentWindow)); f.src = document.body.dataset.card;` }, bundle: true, format: 'esm', write: false })).outputFiles[0].text;
const bin = path.resolve(process.env.GLASS_BIN), b64 = (b) => Buffer.from(b).toString('base64url'), sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sure = (ok, what) => { console.log(ok ? 'ok  ' : 'FAIL', what); if (!ok) process.exitCode = 1; };
// Glass is on this computer here, which Chromium asks about before a page elsewhere may reach it.
const br = await chromium.launch({ args: ['--disable-features=LocalNetworkAccessChecks,LocalNetworkAccessChecksWebSockets'] });

async function run(port, known) {
  console.log(known ? '-- on one of the owner\'s devices' : '-- on any other device');
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'glass-')), base = `http://127.0.0.1:${port}`, log = [];
  const mac = spawn(bin, ['--test', '--http-port', `${port}`, '--wt-port', `${port + 1}`, '--log-dir', dir, '--downloads-dir', dir, '--fps', '30', '--bind', '127.0.0.1'], { env: { ...process.env, GLASS_CONFIG_DIR: dir, GLASS_CODEX_PATH: '/nonexistent', GLASS_TEST_OS: 'macos', ...(known && { GLASS_TEST_TRUST_LOOPBACK: '1' }) }, stdio: 'ignore' });
  while (!fs.existsSync(path.join(dir, 'status.json'))) await sleep(100);

  // Signing in: the page shows a number, and the owner picks it in Glass.
  const post = async (p, body, type = 'application/json') => (await fetch(base + p, { method: 'POST', headers: { 'content-type': type }, body })).json();
  const back = 'http://127.0.0.1:8765/cb', verifier = b64(randomBytes(32));
  const { client_id } = await post('/oauth/register', JSON.stringify({ client_name: 'Claude', redirect_uris: [back], token_endpoint_auth_method: 'none' }));
  const viewer = await br.newPage(); await viewer.goto(`${base}/#t=${fs.readFileSync(path.join(dir, 'token'), 'utf8').trim()}`);
  const other = await br.newContext(); await other.route('http://127.0.0.1:8765/**', (r) => r.fulfill({ body: 'back' })); const sign = await other.newPage();
  await sign.goto(`${base}/oauth/authorize?${new URLSearchParams({ response_type: 'code', client_id, redirect_uri: back, code_challenge: b64(createHash('sha256').update(verifier).digest()), code_challenge_method: 'S256', state: 's', resource: `${base}/mcp` })}`);
  if (await sign.locator('.number').count()) await viewer.locator('.agent-ask button.choice', { hasText: (await sign.locator('.number').textContent()).trim() }).click();
  else await sign.getByRole('button', { name: 'Approve' }).click();
  await sign.waitForURL(/8765\/cb/); const code = new URL(sign.url()).searchParams.get('code');
  const { access_token } = await post('/oauth/token', new URLSearchParams({ grant_type: 'authorization_code', code, redirect_uri: back, client_id, code_verifier: verifier }).toString(), 'application/x-www-form-urlencoded');
  const mcp = async (method, params = {}) => (await (await fetch(`${base}/mcp`, { method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${access_token}` }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }) })).json()).result;
  const call = (name, args = {}) => mcp('tools/call', { name, arguments: args });
  sure((await fetch(`${base}/mcp`, { method: 'POST', body: '{"jsonrpc":"2.0","id":1,"method":"resources/list"}' })).status === 401, 'nothing without signing in');

  const tool = (await mcp('tools/list')).tools.find((t) => t.name === 'show_my_mac'), page = (await mcp('resources/read', { uri: tool._meta.ui.resourceUri })).contents[0], shown = await call('show_my_mac');
  const csp = `default-src 'self'; script-src 'self' 'unsafe-inline' 'unsafe-eval' blob: data:; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self' ${page._meta.ui.csp.connectDomains.join(' ')}`;
  // The card is on a site of its own, as in Claude: one of Claude's, which is what Glass lets in.
  const home = `https://${'c3d80a4e'.repeat(4)}.claudemcpcontent.com`;
  const chat = http.createServer(async (q, r) => {
    if (q.url === '/shown') return r.end(JSON.stringify(shown));
    if (q.url === '/call') { let b = ''; for await (const c of q) b += c; return r.end(JSON.stringify(await mcp('tools/call', JSON.parse(b)))); }
    r.setHeader('content-type', q.url === '/h.js' ? 'text/javascript' : 'text/html'); r.end(q.url === '/h.js' ? host : `<body style="margin:0" data-card="${home}/"><iframe sandbox="allow-scripts allow-same-origin allow-forms" style="border:0;width:100%;height:560px"></iframe><script type="module" src="/h.js"></script>`);
  }).listen(port + 2);
  const p = await br.newPage({ viewport: { width: 390, height: 640 } }); p.on('pageerror', (e) => log.push(e.message)); await p.route(`${home}/**`, (r) => r.fulfill({ body: page.text, contentType: 'text/html', headers: { 'content-security-policy': csp } })); await p.goto(`http://localhost:${port + 2}/`);
  let f; while (!(f = p.frames().find((x) => x.url().startsWith(home)))) await sleep(50);
  const wait = (fn, ms = 12000) => f.waitForFunction(fn, null, { timeout: ms }), now = (id) => f.innerText('#' + id), shot = (n) => p.screenshot({ path: `far-${known ? 'live' : 'pictures'}-${n}.png` });
  await wait(() => document.querySelector('#dot').className === 'dot on').catch(async (e) => { console.log('note:', await now('note'), log); throw e; });
  const rate = await f.evaluate(async (known) => { const c = document.querySelector('#c').getContext('2d'); let n = 0, was = ''; if (!known) { const draw = c.drawImage; c.drawImage = function (...a) { n++; return draw.apply(this, a); }; await new Promise((r) => setTimeout(r, 3000)); c.drawImage = draw; return n / 3; } const t = performance.now(); while (performance.now() - t < 3000) { await new Promise(requestAnimationFrame); const d = c.getImageData(0, 200, c.canvas.width, 1).data.join(); if (d !== was) n++; was = d; } return n / 3; }, known);
  sure(known ? rate > 20 : rate > 1, `${known ? 'live video' : 'pictures through the chat'}: ${rate.toFixed(1)} a second. "${await now('note')}"`); await shot('watching');
  await call('click', { x: 320, y: 180 }); if (known) { await wait(() => /^Clicked/.test(document.querySelector('#did').innerText)); sure(true, 'says what Claude does'); }
  const ask = call('confirm', { action: 'Send the email to Sam', wait_seconds: 20 }); await wait(() => !document.querySelector('#ask').hidden); await shot('needs-yes'); await f.click('#no'); sure(/no|declin|didn/i.test(JSON.stringify(await ask)), 'No reaches Claude');
  const help = call('request_help', { message: 'Sign in to the shop', wait_seconds: 40 }); await wait(() => document.querySelector('#ask').className === 'turn');
  if (known) { await f.click('#turn'); await wait(() => document.querySelector('#back').innerText === 'Done'); await shot('your-turn'); await f.click('#back'); }
  else { sure(!(await f.isVisible('#turn')) && /in Glass/.test(await now('askHow')), 'with pictures only, Done is in Glass'); await viewer.getByRole('button', { name: 'Done, hand back' }).click(); }
  sure(/says it's done/.test(JSON.stringify(await help)) && (await call('click', { x: 1, y: 1 })).isError && !(await call('screenshot')).isError && !(await call('click', { x: 1, y: 1 })).isError, 'Done reaches Claude, which has to look before it goes on');
  await fetch(`${base}/test/locked?on=true`, { method: 'POST' }); await wait(() => !document.querySelector('#locked').hidden); const held = await call('click', { x: 1, y: 1 }); sure(held.isError && /locked/.test(held.content[0].text), 'a locked Mac says so, on the card and to Claude'); fs.writeFileSync(path.join(dir, 'unlock.json'), JSON.stringify([{ id: 'a', key: 'b', origin: 'https://mac.example:8080', sealed: 'c' }])); await wait(() => !document.querySelector('#unlock').hidden); sure(true, 'and offers to unlock it'); await fetch(`${base}/test/locked?on=false`, { method: 'POST' }); await wait(() => document.querySelector('#locked').hidden);
  sure(/Asked/.test((await call('ask_to_keep_awake', { minutes: 30, why: 'a job' })).content[0].text), 'Claude can ask to keep it awake'); await sleep(3200); /* a yes right after Claude's click isn't taken */ await viewer.getByRole('button', { name: 'Allow', exact: true }).click({ timeout: 15000 }); await wait(() => /until/.test(document.querySelector('#awake').innerText)); sure(true, 'the yes is given in Glass');
  // The socket: only for a ticket, once, only on the owner's devices, and only from Claude's own page.
  const fresh = (await call('card_ticket', { card: shown.structuredContent.card })).structuredContent.url, status = (url, origin = home) => new Promise((ok) => { const w = new WebSocket(url, origin ? { origin } : {}); w.on('open', () => { w.close(); ok(101); }); w.on('unexpected-response', (_, r) => ok(r.statusCode)); w.on('error', () => ok(0)); });
  sure(await status(fresh, 'https://elsewhere.example') === 403 && await status(fresh, null) === 403, "another site's page can't use a ticket, nor spend it");
  sure(await status(fresh) === (known ? 101 : 403) && await status(fresh) === 403 && await status(shown._meta['my-mac-live/live'].url) === 403 && await status(fresh.split('?')[0]) === 403, known ? 'a ticket opens it once' : 'no ticket opens it here');
  // The line dies just as Stop is pressed: it has to get there all the same.
  if (known) await f.evaluate(() => { const send = WebSocket.prototype.send; WebSocket.prototype.send = function () { WebSocket.prototype.send = send; this.close(); }; });
  const t0 = Date.now(); await f.click('#stop'); await wait(() => document.querySelector('#stop').innerText === 'Stopped'); sure(true, `Stop shows in ${Date.now() - t0} ms`); sure((await call('click', { x: 5, y: 5 })).isError, 'and Claude is refused'); await shot('stopped');
  await viewer.getByRole('button', { name: /allow|resume/i }).first().click({ timeout: 5000 }).catch(() => {});
  await call('show_my_mac'); await wait(() => /newer card/.test(document.querySelector('#note').innerText)); sure(true, 'a newer card takes over');
  sure(!log.length, `no page errors ${log}`); chat.closeAllConnections(); chat.close(); await p.close(); await viewer.close(); await other.close(); mac.kill();
}
await Promise.all([run(8100, true), run(8110, false)]).catch((e) => { console.log('FAIL', e.message); process.exitCode = 1; });
await br.close(); process.exit();
