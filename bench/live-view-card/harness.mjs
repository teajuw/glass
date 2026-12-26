import http from 'node:http'; import fs from 'node:fs'; import { createRequire } from 'node:module'; const { chromium } = createRequire(import.meta.url)('playwright');
let html = '';
const CSP = (c) => `default-src 'self'; script-src 'self' 'unsafe-inline' 'unsafe-eval' blob: data:; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self' ${c}; font-src 'self'; media-src 'self' blob: data:; worker-src 'self' blob:; frame-src 'self' blob: data:; base-uri 'self'; object-src 'none'; form-action 'self'; webrtc 'block'; upgrade-insecure-requests; block-all-mixed-content`;
const h = http.createServer((q, r) => { if (q.url === '/stash') { let b = ''; q.on('data', (d) => (b += d)); q.on('end', () => { html = b; r.end(); }); return; } if (q.url === '/host.js') return r.setHeader('content-type', 'text/javascript').end(fs.readFileSync('dist/host.js')); r.setHeader('content-type', 'text/html').end('<!doctype html><body style="margin:0;width:100%"><script type=module src=/host.js></script>'); }).listen(8080);
const s = http.createServer((q, r) => { const u = new URL(q.url, 'http://x'); r.setHeader('content-type', 'text/html'); r.setHeader('content-security-policy', CSP(u.searchParams.get('conn') || '')); r.end(html); }).listen(8081);
const br = await chromium.launch();
for (const [name, declare, vp] of [['desktop', 1, { width: 760, height: 1000 }], ['phone', 1, { width: 390, height: 844 }], ['undeclared', 0, { width: 760, height: 1000 }]].filter((x) => !process.argv[2] || x[0] === process.argv[2])) {
  const p = await br.newPage({ viewport: vp, deviceScaleFactor: 1 }); const log = []; p.on('console', (m) => ['error', 'warning'].includes(m.type()) && log.push(m.text().slice(0, 200))); p.on('pageerror', (e) => log.push('PE ' + e.message));
  await p.goto('http://localhost:8080/?declare=' + declare);
  p.on('requestfailed',r=>log.push('RF '+r.url()));
  let f; for (let i = 0; i < 50 && !(f = p.frames().find((x) => x.url().includes('/view'))); i++) await p.waitForTimeout(100);
  if(!f){console.log(name,log);process.exit(1)}
  await f.waitForSelector('#ctl'); await f.click('#ctl'); await f.waitForTimeout(9000); await f.click('#c', { position: { x: 200, y: 120 } });
  await f.waitForSelector('body[data-done]', { timeout: 40000 }).catch((e) => log.push(e.message)); await p.waitForTimeout(300);
  console.log('==', name, '\n' + (await f.innerText('#t')), '\nmodel sees:', !!(await p.evaluate(() => window.ctx)), '\nlog', [...new Set(log)]);
  if (declare) console.log('rtc api:', await f.evaluate(async () => { try { const a = new RTCPeerConnection(), b = new RTCPeerConnection(); a.onicecandidate = (e) => e.candidate && b.addIceCandidate(e.candidate); b.onicecandidate = (e) => e.candidate && a.addIceCandidate(e.candidate); const d = a.createDataChannel('x'); await a.setLocalDescription(); await b.setRemoteDescription(a.localDescription); await b.setLocalDescription(); await a.setRemoteDescription(b.localDescription); return await Promise.race([new Promise((r) => (d.onopen = () => r('opens'))), new Promise((r) => setTimeout(() => r('no connection'), 5000))]); } catch (e) { return e.message; } }));
  await p.screenshot({ path: `shot-${name}.png` }); await p.close();
}
await br.close(); h.close(); s.close(); process.exit(0);
