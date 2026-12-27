// Talks to the Glass already installed on this computer, through `glass mcp`.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import readline from 'node:readline';

export function find() {
  const places = [process.env.GLASS_BIN, `${os.homedir()}/.glass/bin/glass`, '/opt/homebrew/bin/glass', '/usr/local/bin/glass'];
  const bin = places.find((p) => p && fs.existsSync(p));
  if (!bin) throw new Error('Glass is not installed on this computer.');
  return bin;
}

export class Glass {
  #child; #waiting = new Map(); #id = 0; #ready; #starting = false;

  /** As the person: what they do here isn't Claude's to be judged. An older Glass doesn't know `--by`, and exits. */
  async #start() {
    this.#starting = true;
    try { await this.#run(['mcp', '--by', 'person']).catch(() => { this.#child?.kill(); return this.#run(['mcp']); }); } finally { this.#starting = false; }
  }

  #run(args) {
    const child = spawn(find(), args, { stdio: ['pipe', 'pipe', 'ignore'] });
    this.#child = child;
    readline.createInterface({ input: child.stdout }).on('line', (line) => {
      let m; try { m = JSON.parse(line); } catch { return; }
      const w = this.#waiting.get(m.id); if (!w) return;
      this.#waiting.delete(m.id); clearTimeout(w.timer);
      m.error ? w.no(new Error(m.error.message)) : w.ok(m.result);
    });
    const gone = () => {
      if (this.#child !== child) return;
      this.#child = null; if (!this.#starting) this.#ready = null; // a start under way tries again itself
      for (const w of this.#waiting.values()) { clearTimeout(w.timer); w.no(new Error('Glass stopped answering.')); }
      this.#waiting.clear();
    };
    child.on('error', gone); child.on('exit', gone); child.stdin.on('error', gone);
    return this.#send('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'claude-card', version: '1' } });
  }

  #send(method, params) {
    return new Promise((ok, no) => {
      const id = ++this.#id;
      const timer = setTimeout(() => { this.#waiting.delete(id); no(new Error('Glass took too long to answer.')); }, 15_000);
      this.#waiting.set(id, { ok, no, timer });
      this.#child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
    });
  }

  async tool(name, args) {
    await (this.#ready ??= this.#start().catch((e) => { this.#ready = null; throw e; }));
    const r = await this.#send('tools/call', { name, arguments: args });
    if (r.isError) throw new Error(r.content?.[0]?.text ?? 'Glass refused.');
    return r.content;
  }

  /** One picture: the PNG and its size, in the pixels that clicks use. */
  async picture(machine, max = [1280, 800]) {
    const c = await this.tool('screenshot', { machine, max_width: max[0], max_height: max[1] });
    const image = c.find((x) => x.type === 'image');
    if (!image) throw new Error('Glass sent no picture.');
    const png = Buffer.from(image.data, 'base64');
    return { png, width: png.readUInt32BE(16), height: png.readUInt32BE(20) };
  }

  async machines() { return JSON.parse((await this.tool('list_machines', {}))[0].text); }
  stop() { this.#child?.kill(); }
}
