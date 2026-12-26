import assert from 'node:assert/strict';
import { test } from 'node:test';
import { app, safari, summary } from '../../ios/compare.mjs';

test('reads Safari\'s numbers out of the client log', () => {
  const line = (ms) => `2026-01-01 info ${JSON.stringify({ t: 1, msg: 'stats', data: { fps: 60, latencyAvg: ms, rtt: 4 } })}`;
  const log = [line(90), 'not json', line(20), JSON.stringify({ msg: 'connecting' }), line(0), line(22)].join('\n');
  assert.deepEqual(safari(log).map((s) => s.ms), [20, 22]);
});

test('reads the app\'s numbers, once live and settled', () => {
  const line = (state, ms) => JSON.stringify({ state, ms, fps: 60, rtt: 4 });
  const log = [line('connecting', 0), ...[90, 80, 70, 60, 50, 21, 19].map((ms) => line('live', ms))].join('\n');
  assert.deepEqual(app(log).map((s) => s.ms), [21, 19]);
});

test('sums up with the middle and the slow end', () => {
  const s = summary([10, 11, 12, 13, 14, 15, 16, 17, 18, 40].map((ms) => ({ ms, fps: 60, rtt: 4 })));
  assert.equal(s['typical ms'], 15);
  assert.equal(s['slow ms (p90)'], 40);
});
