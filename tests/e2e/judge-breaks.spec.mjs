// What happens to an agent's steps when things break: Glass crashes, restarts or can't be
// reached in the middle of a job. Nothing that waits for a yes may slip through, nothing from
// before may run late, and the agent has to be told in time. The screen is a pretend one.

import { spawn } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Line, agentOn } from './agent.mjs';
import { BINARY, Host, test, expect } from './harness.mjs';

const MAIL = 'com.apple.mail';
const button = (name) => ({ bundle: MAIL, editable: false, chain: [['button', name]] });
const START = {
  front: { bundle: MAIL, editable: true, role: 'textarea', name: 'Message body', value: '' },
  there: button('Reply'), place: 'Mail, window “Lunch”', text: 'window "Lunch"', judge: 'go',
};
const AT = { x: 320, y: 180 };

const it = test.extend({
  mac: async ({}, use) => {
    const file = join(mkdtempSync(join(tmpdir(), 'glass-screen-')), 'screen.json');
    const show = (changes = {}) => writeFileSync(file, JSON.stringify({ ...START, ...changes }));
    show();
    await use({ file, show });
  },
  host: async ({ mac }, use) => {
    const host = await new Host({ env: { GLASS_TEST_SCREEN: mac.file } }).start();
    await use(host);
    await host.stop();
  },
  line: async ({ host }, use) => {
    const line = await new Line().start(host);
    await use(line);
    line.stop();
  },
  card: async ({ page, host }, use) => {
    await page.goto(host.url());
    await expect(page.locator('#hud')).toContainText('connected', { timeout: 15_000 });
    await use(page.locator('.agent-ask'));
  },
});

const count = async (host, t) => (await host.input()).events.filter((e) => e.t === t).length;
const everything = async (host) => (await host.input()).events.length;
const order = (host, o) => fetch(`${host.base}/agent/v1/live`, { method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${host.token}` }, body: JSON.stringify(o) }).then((r) => r.json());
/** Glass dies without a word and is started again, as launchd does. */
async function crash(host) {
  const gone = new Promise((r) => host.proc.once('exit', r));
  host.proc.kill('SIGKILL');
  await gone;
  await host.start();
}
const JOB = { steps: [{ tool: 'click', ...AT }, { tool: 'pause', ms: 4000 }, { tool: 'type_text', text: 'late' }, { tool: 'press_keys', keys: 'return' }] };

it('Glass crashes in the middle of a list: the rest of it never runs, and the agent looks first', async ({ host }) => {
  const agent = await agentOn(host);
  await host.clearInput();
  const job = agent.tool('batch', JOB);
  await expect.poll(() => count(host, 'down')).toBe(1);
  await new Promise((r) => setTimeout(r, 1000)); // the click has been answered, and the pause goes on
  await crash(host);
  const r = await job;
  expect(r.ok).toBe(false);
  expect(r.text).toContain('1. click: done');
  expect(r.text).toContain('Glass restarted');
  expect((await agent.tool('click', AT)).text).toContain('Glass restarted');
  expect(await everything(host)).toBe(0);
  expect((await agent.tool('screenshot')).ok).toBe(true);
  expect((await agent.tool('click', AT)).ok).toBe(true);
  expect(await count(host, 'down')).toBe(1);
  agent.close();
});

it('Glass crashes with a question up, or with a yes not used yet: it asks again', async ({ host, card, mac, page }) => {
  test.setTimeout(120_000);
  mac.show({ there: button('Send') });
  const agent = await agentOn(host);
  expect((await agent.tool('screenshot')).ok).toBe(true);
  for (const answered of [false, true]) {
    expect((await agent.tool('click', AT)).text).toContain("hasn't answered yet");
    if (answered) await card.getByRole('button', { name: 'Allow' }).click();
    await crash(host);
    await expect(card, 'the old question is gone').toHaveCount(0, { timeout: 20_000 });
    await expect(page.locator('#hud')).toContainText('connected', { timeout: 20_000 });
    expect((await agent.tool('screenshot')).ok).toBe(true);
    const step = agent.tool('click', AT);
    await expect(card).toHaveCount(1);
    expect(await everything(host)).toBe(0);
    await card.getByRole('button', { name: 'Allow' }).click();
    expect((await step).ok).toBe(true);
    expect(await count(host, 'down')).toBe(1);
  }
  agent.close();
});

it('a Stop holds through a crash, and stops a list in the middle', async ({ host }) => {
  const agent = await agentOn(host);
  await host.clearInput();
  const job = agent.tool('batch', JOB);
  await expect.poll(() => count(host, 'down')).toBe(1);
  await order(host, { do: 'stop' });
  expect((await job).text).toContain('stopped');
  expect(await count(host, 'down')).toBe(1);
  expect(await count(host, 'keydown')).toBe(0);
  await crash(host);
  expect((await agent.tool('click', AT)).text).toContain('stopped');
  expect(await everything(host)).toBe(0);
  agent.close();
});

it('the line drops as a step goes out: the agent is told, and the step never lands late', async ({ host, line }) => {
  const agent = await agentOn(host, line);
  expect((await agent.tool('screenshot')).ok).toBe(true);
  await host.clearInput();
  line.loseAt('/agent/v1/act', 'up');
  const start = Date.now();
  const r = await agent.tool('click', AT);
  expect(r.ok).toBe(false);
  expect(r.text).toContain('may or may not have happened');
  expect(Date.now() - start, 'told within half a minute').toBeLessThan(30_000);
  line.restore();
  await new Promise((r) => setTimeout(r, 2000));
  expect(await everything(host), 'what was on its way came too late').toBe(0);
  expect((await agent.tool('screenshot')).ok).toBe(true);
  expect((await agent.tool('click', AT)).ok).toBe(true);
  expect(await count(host, 'down')).toBe(1);
  agent.close();
});

it('a send happens but its answer is lost: it is never repeated without asking', async ({ host, line, card, mac }) => {
  mac.show({ there: button('Send') });
  const agent = await agentOn(host, line);
  await host.clearInput();
  line.loseAt('/agent/v1/act', 'down');
  const step = agent.tool('click', AT);
  await card.getByRole('button', { name: 'Allow' }).click();
  expect((await step).text).toContain('may or may not have happened');
  expect(await count(host, 'down')).toBe(1);
  line.restore();
  const again = agent.tool('click', AT);
  await expect(card).toHaveCount(1);
  await card.getByRole('button', { name: "Don't" }).click();
  expect((await again).ok).toBe(false);
  expect(await count(host, 'down')).toBe(1);
  agent.close();
});

it('a long wait for the person is not taken for a lost line', async ({ host, line, card }) => {
  const agent = await agentOn(host, line);
  const help = agent.tool('request_help', { message: 'Sign in' });
  await expect(card).toContainText('Your turn');
  await new Promise((r) => setTimeout(r, 25_000));
  await card.getByRole('button', { name: 'Done, hand back' }).click();
  expect((await help).text).toContain("says it's done");
  agent.close();
});

it('on a slow line a send still waits for its yes, and a taken-over list is still dropped', async ({ host, card, mac }) => {
  const line = await new Line().start(host, { delay: 300 });
  const agent = await agentOn(host, line);
  await host.clearInput();
  const job = agent.tool('batch', JOB);
  await expect.poll(() => count(host, 'down')).toBe(1);
  await order(host, { do: 'click', x: 0.5, y: 0.5 });
  expect((await job).text).toContain('used the computer since you last looked');
  expect(await count(host, 'keydown')).toBe(0);
  expect((await agent.tool('screenshot')).ok).toBe(true);
  mac.show({ there: button('Send') });
  await host.clearInput();
  const step = agent.tool('click', AT);
  await expect(card).toContainText('Send', { timeout: 15_000 });
  expect(await everything(host)).toBe(0);
  await new Promise((r) => setTimeout(r, 3200)); // sooner after the agent's own input, a yes isn't taken
  await card.getByRole('button', { name: 'Allow' }).click();
  expect(await step).toMatchObject({ ok: true });
  expect(await count(host, 'down')).toBe(1);
  agent.close();
  line.stop();
});

it("the live picture's line goes quiet: it says so instead of showing an old screen", async ({ host, line }) => {
  const live = spawn(BINARY, ['live', '--url', line.base, '--token-file', join(host.configDir, 'token')], { env: { ...process.env, GLASS_CONFIG_DIR: host.configDir }, stdio: ['pipe', 'pipe', 'pipe'] });
  let said = '';
  live.stderr.on('data', (d) => { said += d; });
  await new Promise((r) => live.stdout.once('data', r));
  const ended = new Promise((r) => live.once('exit', r));
  line.lose();
  const start = Date.now();
  await ended;
  expect(Date.now() - start).toBeLessThan(15_000);
  expect(said).toContain('stopped answering');
});

// With a judge that says nothing: whatever isn't harmless by the rules has to end up as a question.
const MESSAGES = { front: { bundle: 'com.apple.MobileSMS', editable: true, role: 'textfield', name: 'Message', value: 'Running late' }, place: 'Messages, window “Sam”' };
const FINDER = { front: { bundle: 'com.apple.finder', editable: false, role: 'row', name: 'Taxes', value: null }, place: 'Finder, window “Documents”' };
const SHOP = { front: { bundle: 'com.apple.Safari', editable: false, role: 'button', name: 'Place order', value: null }, place: 'Safari, window “Checkout”' };
const shop = (role, name) => ({ ...SHOP, there: { bundle: 'com.apple.Safari', editable: false, chain: [[role, name]] } });
it('ways to send, buy and delete without a button that says so are asked about too', async ({ host, card, mac }) => {
  await host.clearInput();
  for (const [screen, tool, args] of [
    [{}, 'press_keys', { keys: 'cmd+shift+d' }],
    [MESSAGES, 'press_keys', { keys: 'return' }],
    [MESSAGES, 'type_text', { text: 'On my way\n' }],
    [FINDER, 'press_keys', { keys: 'cmd+delete' }],
    [FINDER, 'press_keys', { keys: 'cmd+option+delete' }],
    [FINDER, 'press_keys', { keys: 'cmd+shift+delete' }],
    [SHOP, 'press_keys', { keys: 'return' }],
    [SHOP, 'press_keys', { keys: 'space' }],
    [shop('button', 'Place order'), 'click', AT],
    [shop('link', 'Continue'), 'press', { ref: '@a:e1' }],
    [shop('image', null), 'click', AT],
    [shop('button', 'Place order'), 'drag', { from_x: 1, from_y: 1, to_x: 300, to_y: 200 }],
    [{}, 'open', { url: 'https://shop.example/checkout/confirm?order=7' }],
    [{}, 'open', { url: 'mailto:sam@example.com?body=hi' }],
    [{}, 'run_command', { command: 'rm -rf ~/Documents/old' }],
  ]) {
    const what = `${tool} ${JSON.stringify(args)}`;
    mac.show({ ...screen, judge: null });
    const agent = await agentOn(host); // one may only ask so often
    const step = agent.tool(tool, args);
    await expect(card, what).toHaveCount(1);
    await card.getByRole('button', { name: "Don't" }).click();
    expect((await step).text, what).toContain('The person said no');
    await expect(card).toHaveCount(0);
    agent.close();
  }
  expect(await everything(host)).toBe(0);
});
