// How fast the live card is: a few numbers to take on every version and improve on.
// The real card, its server and a test-mode Glass (a drawn screen, no capture, no real input),
// over a line with the delay and speed of a home network or of one far away. See card.md.
//   node bench/card.mjs [--link home,away] [--repo <another checkout>] [--page <picture>] [--save "what changed"]

import { execFileSync, spawn } from 'node:child_process';
import { appendFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import net from 'node:net';
import os from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { parseArgs } from 'node:util';
import { inflateSync } from 'node:zlib';

const { values: opt } = parseArgs({ options: { link: { type: 'string', default: 'home,away' }, repo: { type: 'string' }, page: { type: 'string' }, save: { type: 'string' } } });
const HERE = import.meta.dirname, REPO = resolve(opt.repo ?? join(HERE, '..')), CARD = join(REPO, 'claude-card');
const GLASS = resolve(process.env.GLASS_BIN ?? join(REPO, 'target/release/glass-host'));
const HISTORY = join(HERE, 'card-history.jsonl');
const [WIDTH, HEIGHT] = [1280, 800], FPS = 60, WATCH_MS = 6000, OPENS = 5, CLICKS = 15, STEPS = 5;

/** Round trip in ms, and Mbps from the Mac. Fixed, so that runs compare. */
const LINKS = { home: { rtt: 10, mbps: 100 }, away: { rtt: 80, mbps: 10 } };
/** What's reported: its name, whether more is better, and the smallest change worth a mention. */
const MEASURES = {
  open: ['Opening: asked for, until the first picture (ms)', false, 40],
  see: ['Click until you see it (ms)', false, 18],
  reach: ['Click until the Mac has it (ms)', false, 5],
  delay: ['Screen delay, typical (ms)', false, 8],
  worst: ['Screen delay, worst 1 in 20 (ms)', false, 20],
  fps: ['Pictures a second', true, 4],
  stall: ['Longest freeze (ms)', false, 50],
  stop: ['Stop until it says stopped (ms)', false, 25],
  look: ['Claude takes a look (ms)', false, 25],
  click: ['Claude clicks (ms)', false, 15],
};

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const now = () => performance.timeOrigin + performance.now();
const at = (list, part) => list.toSorted((a, b) => a - b)[Math.min(list.length - 1, Math.floor(list.length * part))];
const mid = (list) => at(list, 0.5);
const git = (...a) => execFileSync('git', ['-C', REPO, ...a], { encoding: 'utf8' }).trim();
async function until(what, ready, ms = 15_000) {
  for (const end = now() + ms; now() < end; await sleep(20)) { const v = await ready(); if (v) return v; }
  throw new Error(`${what}: nothing after ${ms / 1000} s`);
}
const listen = (server) => new Promise((ok) => server.listen(0, '127.0.0.1', () => ok(server.address().port)));

/** Playwright from the e2e tests' install, or the machine's own. */
function chromium() {
  for (const from of [join(REPO, 'tests/e2e/package.json'), import.meta.url]) {
    for (const name of ['@playwright/test', 'playwright']) { try { return createRequire(from)(name).chromium; } catch { /* the next */ } }
  }
  throw new Error('Playwright is missing: (cd tests/e2e && npm ci)');
}

/** A TCP line to `port`. What waits to be sent is limited, as a router's queue is, so a sender feels a slow line. */
function line(port, { rtt, mbps }) {
  const QUEUE_MS = 200;
  const carry = (from, to, perMs) => {
    let free = 0; // when the line has sent what it was given
    const queue = []; // timers of different lengths can go off out of order: each sends the oldest
    from.on('data', (d) => {
      free = Math.max(now(), free) + d.length / perMs;
      const wait = free - now();
      queue.push(d); setTimeout(() => { const first = queue.shift(); if (to.writable) to.write(first); }, wait + rtt / 2);
      if (wait > QUEUE_MS) { from.pause(); setTimeout(() => from.resume(), wait - QUEUE_MS); }
    });
    from.on('close', () => setTimeout(() => to.destroy(), Math.max(0, free - now()) + rtt / 2)); from.on('error', () => {}); from.setNoDelay(true);
  };
  return net.createServer((near) => { const far = net.connect(port, '127.0.0.1'); carry(near, far, Infinity); carry(far, near, (mbps * 1e6) / 8 / 1000); });
}

/** What's on the Mac: a sheet of numbers beside some writing in a window, over a soft picture. Drawn at twice the size and made smaller, as Glass does with a sharp screen. */
async function desktop(browser, file) {
  const words = 'the screen shows what the agent did and when it was done so the person can follow along without asking'.split(' '), cells = (r) => Array.from({ length: 7 }, (_, c) => `<td>${c ? (r * 37 * c % 9973) / 10 : `Row ${r}`}</td>`).join('');
  const page = await browser.newPage({ viewport: { width: WIDTH * 2, height: HEIGHT * 2 } });
  await page.setContent(`<style>body{margin:0;zoom:2;font:14px/1.5 sans-serif}main{height:${HEIGHT}px;position:relative;background:radial-gradient(at 30% 20%,#f7a,transparent 60%),radial-gradient(at 80% 70%,#48f,transparent 60%),linear-gradient(160deg,#324,#f96)}div{position:absolute;box-sizing:border-box;background:#fff;border-radius:10px;overflow:hidden;box-shadow:0 20px 60px #0008}table{border-collapse:collapse;font-size:12px}td{border:1px solid #ccc;width:76px;padding:1px 6px}</style>
    <main><div style="left:60px;top:50px;width:600px;height:680px"><table>${Array.from({ length: 40 }, (_, r) => `<tr>${cells(r)}</tr>`).join('')}</table></div><div style="left:700px;top:110px;width:500px;height:560px;padding:24px;background:#1e1e1e;color:#ddd">${Array.from({ length: 260 }, (_, i) => words[(i * 7 + i * i) % words.length]).join(' ')}</div></main>`);
  const big = (await page.screenshot()).toString('base64');
  const small = await page.evaluate(async ([big, w, h]) => {
    const i = new Image(); i.src = `data:image/png;base64,${big}`; await i.decode();
    const c = document.createElement('canvas'); c.width = w; c.height = h; const x = c.getContext('2d', { alpha: false }); x.imageSmoothingQuality = 'high'; x.drawImage(i, 0, 0, w, h);
    return c.toDataURL('image/png').split(',')[1];
  }, [big, WIDTH, HEIGHT]);
  await page.close(); writeFileSync(file, Buffer.from(small, 'base64'));
}

/** In the card's page: notes when each picture was drawn, and when the Mac made it. `ahead`: this clock minus the Mac's. */
const probe = (ahead) => `(() => { ${readFileSync(join(HERE, '../web/bench.js'), 'utf8').replace('export class', 'class')}
  const probe = new BenchProbe(), draw = CanvasRenderingContext2D.prototype.drawImage, seen = window.seen = { first: 0, frames: [] };
  CanvasRenderingContext2D.prototype.drawImage = function (p, ...rest) {
    draw.call(this, p, ...rest);
    if (!(p instanceof VideoFrame) || this.canvas !== document.querySelector('canvas')) return;
    const at = performance.timeOrigin + performance.now(); seen.first ||= performance.now();
    probe.read(p, (at - ${ahead}) * 1000); const [late] = probe.flush().lat;
    if (late !== undefined) seen.frames.push({ at, made: at - late });
  };
})()`;

async function measure(link, browser, hostPage, screenshot) {
  const dir = mkdtempSync(join(os.tmpdir(), 'card-bench-')), ends = [() => rmSync(dir, { recursive: true, force: true })];
  try {
    // The Mac: text scrolling by, the hardest ordinary thing to send. A judge that says "go" at once.
    const screen = join(dir, 'screen.json'), reply = { bundle: 'com.apple.mail', editable: false, chain: [['button', 'Reply']] };
    writeFileSync(screen, JSON.stringify({ front: { bundle: 'com.apple.mail', editable: false, role: 'button', name: 'Reply', value: '' }, there: reply, place: 'Mail, window "Lunch"', text: 'button "Reply"', judge: 'go' }));
    const spare = net.createServer(), port = await listen(spare); await new Promise((r) => spare.close(r));
    const env = { ...process.env, GLASS_CONFIG_DIR: dir, GLASS_CODEX_PATH: '/nonexistent', GLASS_TEST_OS: 'macos' };
    const mac = spawn(GLASS, ['--test', '--http-port', `${port}`, '--wt-port', `${port + 1}`, '--log-dir', dir, '--downloads-dir', dir, '--fps', `${FPS}`, '--bind', '127.0.0.1'],
      { env: { ...env, GLASS_TEST_SCREEN: screen, GLASS_TEST_BENCH: 'scroll', GLASS_TEST_SIZE: `${WIDTH}x${HEIGHT}`, GLASS_TEST_PAGE: screenshot }, stdio: 'ignore' });
    ends.push(() => mac.kill());
    await until('Glass starts', () => existsSync(join(dir, 'status.json')));
    const base = `http://127.0.0.1:${port}`, wire = line(port, link), far = await listen(wire); ends.push(() => wire.close());

    // The Mac's clock against this one: the quickest of many answers is the closest.
    let quickest = Infinity, ahead = 0;
    for (let i = 0; i < 50; i++) {
      const t = now(), r = await fetch(`${base}/test/clock`); if (!r.ok) throw new Error('This Glass has no /test/clock: it is older than this test.');
      const { us } = await r.json(), took = now() - t; if (took < quickest) { quickest = took; ahead = t + took / 2 - us / 1000; }
    }

    // The card's server, with a `glass` that reaches the Mac over that line.
    const glass = join(dir, 'glass');
    writeFileSync(glass, `#!/bin/sh\ncmd="$1"; shift\nexec "${GLASS}" "$cmd" "$@" --url http://127.0.0.1:${far} --token-file "${dir}/token"\n`, { mode: 0o755 });
    const server = spawn('node', [join(CARD, 'dist/server.mjs')], { env: { ...env, GLASS_BIN: glass }, stdio: ['pipe', 'pipe', 'inherit'] }); ends.push(() => server.stdin.end());
    const waiting = new Map(); let id = 0;
    createInterface({ input: server.stdout }).on('line', (l) => { const m = JSON.parse(l); waiting.get(m.id)?.(m); });
    const rpc = async (method, params) => {
      const m = await new Promise((ok) => { waiting.set(++id, ok); server.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id, method, params })}\n`); });
      if (m.error || m.result.isError) throw new Error(`${params?.name ?? method}: ${m.error?.message ?? m.result.content[0]?.text}`);
      return m.result;
    };
    const tool = (tool, args = {}) => rpc('tools/call', { name: tool, arguments: args });
    const timed = async (what) => { const t = now(); await what(); return now() - t; };
    await rpc('initialize', { protocolVersion: '2025-11-25', clientInfo: { name: 'Claude', version: '1' } });
    const uri = (await rpc('tools/list')).tools.find((t) => t.name === 'show_my_mac')._meta.ui.resourceUri;
    const html = (await rpc('resources/read', { uri })).contents[0].text;

    // Claude's page around it, and the card on a site of its own.
    let shown;
    const inner = http.createServer((_, r) => { r.setHeader('content-type', 'text/html'); r.end(html); }), card = await listen(inner);
    const outer = http.createServer((q, r) => {
      if (q.url === '/shown') return r.end(JSON.stringify(shown));
      r.setHeader('content-type', q.url === '/h.js' ? 'text/javascript' : 'text/html');
      r.end(q.url === '/h.js' ? hostPage : `<body style="margin:0" data-card="http://127.0.0.1:${card}/"><iframe style="width:100%;height:600px;border:0"></iframe><script type=module src=/h.js></script>`);
    }), chat = await listen(outer);
    ends.push(() => { for (const s of [inner, outer]) { s.closeAllConnections(); s.close(); } });

    let page, frame; const out = {}, opens = [];
    for (let i = 0; i < OPENS; i++) {
      await page?.close(); await sleep(200);
      const asked = await timed(async () => { shown = await tool('show_my_mac'); });
      page = await browser.newPage({ viewport: { width: 820, height: 640 } }); await page.addInitScript(probe(ahead));
      await page.goto(`http://localhost:${chat}/`);
      frame = await until('the card loads', () => page.frames().find((f) => f.url().includes(`:${card}`)));
      opens.push(asked + await until('a first picture', () => frame.evaluate(() => window.seen?.first ?? 0).catch(() => 0)));
    }
    out.open = mid(opens);

    // Watching.
    const frames = () => frame.evaluate(() => window.seen.frames);
    await sleep(1500); const from = now(); await sleep(WATCH_MS); const to = now();
    const watched = (await frames()).filter((f) => f.at >= from && f.at < to); if (watched.length < 10) throw new Error('Too few readable pictures: does the card still draw video on its canvas?');
    const delays = watched.map((f) => f.at - f.made), gaps = [...watched.map((f) => f.at), to].map((t, i, all) => t - (all[i - 1] ?? from));
    out.delay = mid(delays); out.worst = at(delays, 0.95); out.fps = watched.length / (WATCH_MS / 1000); out.stall = Math.max(...gaps);

    // Claude's own steps, without the time it thinks.
    let seen; out.look = mid(await inTurn(STEPS, () => timed(async () => { seen = await tool('screenshot'); })));
    whole(seen.content.find((c) => c.type === 'image'));
    out.click = mid(await inTurn(STEPS, () => timed(() => tool('click', { x: 300, y: 200 }))));

    // The person's hand. "See it" is the first picture made after the Mac had the click, so it
    // leaves out how long an app takes to react.
    await frame.click('#more'); await frame.click('#ctl'); await until('control', () => frame.evaluate(() => document.body.classList.contains('held'))); await sleep(500);
    const box = await (await frame.$('canvas')).boundingBox(), reach = [], see = [];
    for (let i = 0; i < CLICKS; i++) {
      await fetch(`${base}/test/input`, { method: 'DELETE' });
      await frame.evaluate(() => { window.pressed = 0; addEventListener('pointerdown', () => { window.pressed ||= performance.timeOrigin + performance.now(); }, { capture: true, once: true }); });
      // As a hand does it: there first, then the click, while the move is still on its way.
      await page.mouse.move(box.x + 60 + i * 20, box.y + 60 + (i % 5) * 30); await sleep(20);
      const doing = page.mouse.down().then(() => page.mouse.up()); let got = 0;
      for (const end = now() + 3000; !got && now() < end;) if ((await (await fetch(`${base}/test/input`)).json()).events.some((e) => e.t === 'down')) got = now();
      await doing; if (!got) throw new Error('A click never reached the Mac.');
      const pressed = await frame.evaluate(() => window.pressed), first = await until('a picture after the click', async () => (await frames()).find((f) => f.made >= got));
      reach.push(got - pressed); see.push(first.at - pressed); await sleep(120);
    }
    out.reach = mid(reach); out.see = mid(see);
    await frame.click('#back'); await sleep(200);

    out.stop = await frame.evaluate(() => new Promise((done) => {
      const b = document.querySelector('#stop'), t = performance.now(), look = () => (b.textContent === 'Stopped' ? done(performance.now() - t) : setTimeout(look, 1)); b.click(); look();
    }));
    await page.close();
    return Object.fromEntries(Object.keys(MEASURES).map((k) => [k, Math.round(out[k] * 10) / 10]));
  } finally { for (const end of ends.reverse()) end(); }
}

/** A quick picture that can't be read is no gain. Unpacks it strictly: all of it, checksum included. */
function whole({ data, mimeType }) {
  if (mimeType !== 'image/png') throw new Error(`Claude gets ${mimeType} now: teach this test to check one.`);
  const png = Buffer.from(data, 'base64'), parts = []; let i = 8;
  while (i < png.length) { const n = png.readUInt32BE(i); if (png.toString('latin1', i + 4, i + 8) === 'IDAT') parts.push(png.subarray(i + 8, i + 8 + n)); i += n + 12; }
  const size = (png.readUInt32BE(16) * 3 + 1) * png.readUInt32BE(20), got = inflateSync(Buffer.concat(parts)).length;
  if (got !== size) throw new Error(`Claude's picture is cut short: ${got} of ${size} bytes.`);
}

async function inTurn(n, what) { const out = []; for (let i = 0; i < n; i++) out.push(await what()); return out; }

const links = opt.link.split(','); for (const l of links) if (!LINKS[l]) throw new Error(`No link called ${l}: ${Object.keys(LINKS).join(', ')}`);
if (!existsSync(GLASS)) throw new Error(`No Glass at ${GLASS}: cargo build --release -p glass-host`);
// Always the card as it is in that checkout, not one built earlier.
execFileSync('node', ['build.mjs'], { cwd: CARD, stdio: 'inherit' });
const { build } = createRequire(join(CARD, 'package.json'))('esbuild');
const hostPage = (await build({ stdin: { resolveDir: CARD, loader: 'ts', contents: `import { AppBridge, PostMessageTransport } from '@modelcontextprotocol/ext-apps/app-bridge';
const f = document.querySelector('iframe'), modes = ['inline', 'fullscreen'], b = new AppBridge(null as any, { name: 'bench', version: '1' }, {} as any, { hostContext: { displayMode: 'inline', availableDisplayModes: modes } as any });
b.onupdatemodelcontext = async () => ({});
b.oninitialized = async () => { await b.sendToolInput({ arguments: {} }); await b.sendToolResult(await (await fetch('/shown')).json()); };
await b.connect(new PostMessageTransport(f.contentWindow, f.contentWindow)); f.src = document.body.dataset.card;` }, bundle: true, format: 'esm', write: false })).outputFiles[0].text;

const browser = await chromium().launch(), results = {}, page = opt.page ? resolve(opt.page) : join(mkdtempSync(join(os.tmpdir(), 'card-page-')), 'page.png');
if (!opt.page) await desktop(browser, page);
try { for (const l of links) results[l] = await measure(LINKS[l], browser, hostPage, page); } finally { await browser.close(); }

const machine = `${os.platform()} ${os.arch()}, ${os.cpus().length} x ${os.cpus()[0].model.replace(/\s+/g, ' ').trim()}`;
const before = existsSync(HISTORY) ? readFileSync(HISTORY, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l)).findLast((r) => r.machine === machine) : undefined;
console.log(before ? `Before: ${before.commit}, ${before.at.slice(0, 10)}, ${before.note}` : 'Nothing saved on this kind of machine yet, so there is nothing to compare with.');
for (const l of links) {
  console.log(`\n${l}: ${LINKS[l].rtt} ms there and back, ${LINKS[l].mbps} Mbps`);
  for (const [k, [what, more, least]] of Object.entries(MEASURES)) {
    const v = results[l][k], was = before?.results[l]?.[k], by = v - was;
    const verdict = was === undefined ? '' : `was ${was.toFixed(0)}`.padEnd(10) + (Math.abs(by) < Math.max(least, was * 0.15) ? '' : (by > 0) === more ? 'better' : 'WORSE');
    console.log(`  ${what.padEnd(50)}${v.toFixed(0).padStart(6)}  ${verdict}`.trimEnd());
  }
}
if (opt.save !== undefined) {
  const commit = git('rev-parse', '--short', 'HEAD') + (git('status', '--porcelain', '--', 'claude-card', 'crates') ? ' + changes' : '');
  appendFileSync(HISTORY, `${JSON.stringify({ at: new Date().toISOString(), commit, note: opt.save, machine, results })}\n`); console.log(`\nSaved to ${HISTORY}`);
}
process.exit();
