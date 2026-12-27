// The screen as video, and what Claude is doing, from Glass's own `glass live` command.
import { execFile, spawn } from 'node:child_process';
import { find } from './glass.mjs';

const JSON_PART = 1;

/** Cuts the stream into parts: a 4-byte length, a kind byte, the rest. */
export function parts(on) {
  let left = Buffer.alloc(0);
  return (chunk) => {
    left = left.length ? Buffer.concat([left, chunk]) : chunk;
    while (left.length >= 4 && left.length >= 4 + left.readUInt32BE(0)) {
      const end = 4 + left.readUInt32BE(0);
      on(left[4], left.subarray(5, end)); left = left.subarray(end);
    }
  };
}

const OLD = /unrecognized subcommand|unexpected argument|too old/i;
const plain = (why) => (why.trim().split('\n').find((l) => /\S/.test(l)) ?? '').replace(/^error:\s*/i, '');

/** How long to wait before the next try, after `failed` in a row: a Mac takes minutes to restart. Null: give up. */
export const retry = (failed) => (failed <= 20 ? 1500 : failed <= 140 ? 5000 : null);

/** One order and its answer, outside any card. Null from a Glass that doesn't know it. */
export function order(machine, o) {
  return new Promise((ok, no) => execFile(find(), ['live', ...(machine ? ['--machine', machine] : []), '--order', JSON.stringify(o)], { timeout: 15_000 }, (e, out, err) => {
    if (!e) { try { return ok(JSON.parse(out)); } catch { return no(new Error('Glass gave no answer.')); } }
    OLD.test(err) ? ok(null) : no(new Error(plain(err) || 'Glass took too long to answer.'));
  }));
}

/**
 * Starts watching. `said` gets each JSON part, `video` each picture (a flags byte, then H.264).
 * `ended` hears why it stopped: `old` when this Glass has no live video.
 */
export function live(machine, { said, video, ended }) {
  const child = spawn(find(), ['live', ...(machine ? ['--machine', machine] : [])], { stdio: ['pipe', 'pipe', 'pipe'] });
  let why = '', started = false, over = false;
  const end = () => { if (over) return; over = true; ended({ old: !started && OLD.test(why), why: plain(why) || 'Glass stopped answering.' }); };
  child.stderr.on('data', (d) => { why = (why + d).slice(-4000); });
  child.stdout.on('data', parts((kind, body) => { if (over) return; started = true; kind === JSON_PART ? said(JSON.parse(String(body))) : video(body); }));
  child.stdin.on('error', () => {}); child.on('error', end); child.on('close', end);
  return {
    order: (o) => { if (!over && child.stdin.writable) child.stdin.write(JSON.stringify(o) + '\n'); },
    stop: () => { over = true; child.kill(); },
  };
}
