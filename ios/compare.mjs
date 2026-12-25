// Compares the app's delay with Safari's, on the same phone and Wi-Fi, from the numbers each
// one reports: captured on the computer to decoded (the app) or drawn (Safari) on the phone.
//
// 1. A fake computer with a picture that always moves (never the real screen):
//      GLASS_TEST_BENCH=anim GLASS_TEST_SIZE=1920x1080 GLASS_CONFIG_DIR=/tmp/fake-glass \
//        glass --test --http-port 21777 --wt-port 21778 --log-dir /tmp/fake-glass/logs
//    (Its own folder: sharing the real Glass's breaks that one's `glass` commands.)
// 2. Safari on the phone: open it for a minute, then close the tab. The host writes Safari's
//    numbers to logs/client.log.
// 3. The app, for a minute (`-stats YES` prints its numbers):
//      xcrun devicectl device process launch --console --device <phone> \
//        <your app ID> -- -address <address> -stats YES | tee app.log
// 4. node ios/compare.mjs <client.log> app.log
//
// Start with a fresh client.log: every session in it counts.
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const json = (line) => {
  try { return JSON.parse(line.slice(line.indexOf('{'), line.lastIndexOf('}') + 1)); } catch { return undefined; }
};
const good = (s) => s.ms > 0 && s.fps > 0;

/** Safari's: one line in five seconds. */
export function safari(text) {
  return text.split('\n').map(json).filter((d) => d?.msg === 'stats' && d.data)
    .map(({ data }) => ({ ms: data.latencyAvg, fps: data.fps, rtt: data.rtt })).filter(good).slice(1);
}

/** The app's: one or two lines a second. The first few are still settling. */
export function app(text) {
  return text.split('\n').map(json).filter((d) => d?.state === 'live').filter(good).slice(5);
}

export function summary(samples) {
  const at = (key, q) => {
    const all = samples.map((s) => s[key]).sort((a, b) => a - b);
    return Math.round(all[Math.min(all.length - 1, Math.floor(all.length * q))] * 10) / 10;
  };
  return { samples: samples.length, 'typical ms': at('ms', 0.5), 'slow ms (p90)': at('ms', 0.9), 'typical fps': at('fps', 0.5), 'round trip ms': at('rtt', 0.5) };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [clientLog, appLog] = process.argv.slice(2);
  if (!appLog) {
    console.error('usage: node ios/compare.mjs <client.log> <app.log>');
    process.exit(2);
  }
  const both = { Safari: safari(readFileSync(clientLog, 'utf8')), App: app(readFileSync(appLog, 'utf8')) };
  for (const [name, samples] of Object.entries(both)) {
    if (samples.length < 6) {
      console.error(`${name}: only ${samples.length} samples; run it for a minute`);
      process.exit(1);
    }
  }
  console.table({ Safari: summary(both.Safari), App: summary(both.App) });
}
