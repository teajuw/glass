// The screen as video, and what Claude is doing, from Glass's own `glass live` command.
import { spawn } from 'node:child_process';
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

/**
 * Starts watching. `said` gets each JSON part, `video` each picture (a flags byte, then H.264).
 * `ended` hears why it stopped: `old` when this Glass has no live video.
 */
export function live(machine, { said, video, ended }) {
  const child = spawn(find(), ['live', ...(machine ? ['--machine', machine] : [])], { stdio: ['pipe', 'pipe', 'pipe'] });
  let why = '', started = false, over = false;
  const end = () => { if (over) return; over = true; const last = why.trim().split('\n').find((l) => /\S/.test(l)) ?? ''; ended({ old: !started && /unrecognized subcommand|unexpected argument|too old/i.test(why), why: last.replace(/^error:\s*/i, '') || 'Glass stopped answering.' }); };
  child.stderr.on('data', (d) => { why = (why + d).slice(-4000); });
  child.stdout.on('data', parts((kind, body) => { if (over) return; started = true; kind === JSON_PART ? said(JSON.parse(String(body))) : video(body); }));
  child.stdin.on('error', () => {}); child.on('error', end); child.on('close', end);
  return {
    order: (o) => { if (!over && child.stdin.writable) child.stdin.write(JSON.stringify(o) + '\n'); },
    stop: () => { over = true; child.kill(); },
  };
}
