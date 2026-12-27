import { spawn } from 'node:child_process'; import readline from 'node:readline'; import os from 'node:os'; import path from 'node:path'; import fs from 'node:fs';
const here = import.meta.dirname;
export function start() {
  const log = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'card-')), 'log'); fs.writeFileSync(log, '');
  const p = spawn('node', [path.join(here, '../dist/server.mjs')], { env: { ...process.env, GLASS_BIN: path.join(here, 'fake-glass.cjs'), FAKE_LOG: log }, stdio: ['pipe', 'pipe', 'inherit'] });
  const wait = new Map(); let id = 0;
  readline.createInterface({ input: p.stdout }).on('line', (l) => { const m = JSON.parse(l); wait.get(m.id)?.(m); });
  return { call: (method, params) => new Promise((r) => { wait.set(++id, r); p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n'); }), did: () => fs.readFileSync(log, 'utf8').trim().split('\n').filter(Boolean).map((x) => JSON.parse(x)), stop: () => p.stdin.end() };
}
