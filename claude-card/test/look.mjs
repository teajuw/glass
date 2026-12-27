// Plays the card in Chromium under the page rules Claude uses, with stand-in Glass, and takes pictures of it.
import http from 'node:http'; import { createRequire } from 'node:module'; import { build } from 'esbuild'; import { start } from './helper.mjs';
const { chromium } = createRequire(import.meta.url)('playwright');
const host = (await build({ stdin: { resolveDir: import.meta.dirname, loader: 'ts', contents: `import { AppBridge, PostMessageTransport } from '@modelcontextprotocol/ext-apps/app-bridge';
const f = document.querySelector('iframe'); const b = new AppBridge(null as any, { name: 'h', version: '1' }, {} as any, { hostContext: { displayMode: 'inline', availableDisplayModes: ['inline', 'fullscreen'] } as any });
(b as any).onrequestdisplaymode = async () => { f.style.height = '100vh'; b.setHostContext({ displayMode: 'fullscreen', availableDisplayModes: ['inline', 'fullscreen'] } as any); return { mode: 'fullscreen' }; };
b.oninitialized = async () => { await b.sendToolInput({ arguments: {} }); await b.sendToolResult({ content: [], structuredContent: { machine: 'mini-max' } } as any); };
await b.connect(new PostMessageTransport(f.contentWindow, f.contentWindow)); f.src = 'http://127.0.0.1:8091/';` }, bundle: true, format: 'esm', write: false })).outputFiles[0].text;
const s = start(), c = (await s.call('resources/read', { uri: 'ui://my-mac-live/view.html' })).result.contents[0];
const csp = `default-src 'self'; script-src 'self' 'unsafe-inline' 'unsafe-eval' blob: data:; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self' ${c._meta.ui.csp.connectDomains.join(' ')}; media-src 'self' blob: data:; worker-src 'self' blob:; base-uri 'self'; object-src 'none'; form-action 'self'; upgrade-insecure-requests; block-all-mixed-content`;
http.createServer((q, r) => { r.setHeader('content-type', q.url === '/h.js' ? 'text/javascript' : 'text/html'); r.end(q.url === '/h.js' ? host : '<body style="margin:0"><iframe sandbox="allow-scripts allow-same-origin allow-forms" style="width:100%;height:560px;border:0"></iframe><script type=module src=/h.js></script>'); }).listen(8090);
http.createServer((q, r) => { r.setHeader('content-type', 'text/html'); r.setHeader('content-security-policy', csp); r.end(c.text); }).listen(8091);
const br = await chromium.launch(), p = await br.newPage({ viewport: { width: 820, height: 640 } }), log = []; p.on('console', (m) => m.type() === 'error' && log.push(m.text())); p.on('pageerror', (e) => log.push(e.message));
await p.goto('http://localhost:8090/'); let f; while (!(f = p.frames().find((x) => x.url().includes('8091')))) await p.waitForTimeout(50);
await f.waitForFunction(() => document.querySelector('#dot').className === 'dot on', null, { timeout: 8000 }); await f.click('#ctl'); await p.waitForTimeout(300);
await f.click('#c', { position: { x: 100, y: 100 } }); await p.waitForTimeout(300); await p.keyboard.type('hello'); await p.keyboard.press('Enter'); await f.dblclick('#c', { position: { x: 200, y: 100 } }); await p.mouse.wheel(0, 120); await p.waitForTimeout(700);
await p.screenshot({ path: 'inline.png' }); console.log(JSON.stringify(s.did()), await f.innerText('#note'));
await f.click('#big'); await p.waitForTimeout(400); await p.screenshot({ path: 'full.png' }); console.log('errors', log);
await br.close(); s.stop(); process.exit(0);
