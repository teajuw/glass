// An outside agent for tests, and a network line to a host that can go bad.

import { spawn } from 'node:child_process';
import net from 'node:net';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { BINARY } from './harness.mjs';

/** An agent on `glass mcp`. `at`: another address for the host, such as a `Line`'s. */
export async function agentOn(host, ...flags) {
  const at = typeof flags[0] === 'object' ? flags.shift().base : host.base;
  const child = spawn(BINARY, ['mcp', '--url', at, '--token-file', join(host.configDir, 'token'), ...flags], {
    env: { ...process.env, GLASS_CONFIG_DIR: host.configDir }, stdio: ['pipe', 'pipe', 'ignore'],
  });
  const waiting = new Map();
  createInterface({ input: child.stdout }).on('line', (line) => {
    const m = JSON.parse(line);
    waiting.get(m.id)?.(m.result);
  });
  let next = 0;
  const rpc = (method, params) => new Promise((done) => {
    waiting.set(++next, done);
    child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id: next, method, params })}\n`);
  });
  await rpc('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'Claude', version: '1' } });
  return {
    tool: async (name, args = {}) => {
      const r = await rpc('tools/call', { name, arguments: args });
      return { ok: !r.isError, text: r.content.map((c) => c.text ?? '').join('\n') };
    },
    close: () => child.kill(),
  };
}

/** A line to a host. `lose` makes it swallow what's sent, as a dropped network does: nothing is
 * refused, there's just no answer. `restore` delivers what was on its way, as TCP does. */
export class Line {
  #lost = { up: false, down: false };
  #when = null;
  #kept = [];
  #sockets = new Set();

  async start(host, { delay = 0 } = {}) {
    this.server = net.createServer((near) => {
      const far = net.connect(host.http, '127.0.0.1');
      const carry = (from, to, way) => {
        from.on('data', (d) => {
          const go = () => to.writable && to.write(d);
          if (way === 'up' && this.#when && d.includes(this.#when.text)) {
            this.#lost[this.#when.way] = true;
            this.#when = null;
          }
          if (this.#lost[way]) this.#kept.push(go);
          else setTimeout(go, delay);
        });
        from.on('close', () => setTimeout(() => !this.#lost[way] && to.destroy(), delay));
        from.on('error', () => {});
        this.#sockets.add(from);
      };
      carry(near, far, 'up');
      carry(far, near, 'down');
    });
    await new Promise((ok) => this.server.listen(0, '127.0.0.1', ok));
    this.base = `http://127.0.0.1:${this.server.address().port}`;
    return this;
  }
  lose() {
    this.#lost = { up: true, down: true };
  }
  /** Lost from the first request with `text` in it on: that request (`up`), or only its answer (`down`). */
  loseAt(text, way) {
    this.#when = { text, way };
  }
  restore() {
    this.#lost = { up: false, down: false };
    this.#kept.splice(0).forEach((go) => go());
  }
  stop() {
    this.server.close();
    this.#sockets.forEach((s) => s.destroy());
  }
}
