// Steps from outside Claudes (`glass mcp`, and agents signed in at /mcp) are looked at before
// they run: ordinary ones just happen, and what can't be undone waits for the person. The
// screen is a pretend one (GLASS_TEST_SCREEN), and so is what the judge says.

import { spawn } from 'node:child_process';
import { generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { BINARY, Host, test, expect } from './harness.mjs';

const MAIL = 'com.apple.mail';
const button = (name) => ({ bundle: MAIL, editable: false, chain: [['button', name]] });
const START = {
  front: { bundle: MAIL, editable: true, role: 'textarea', name: 'Message body', value: '' },
  there: button('Send'), place: 'Mail, window “Lunch”', text: 'window "Lunch"\nbutton "Send"', judge: 'go',
};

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
  agent: async ({ host }, use) => {
    const a = await agentOn(host);
    await use(a);
    a.close();
  },
  /** The person, in a viewer. */
  card: async ({ page, host }, use) => {
    await page.goto(host.url());
    await expect(page.locator('#hud')).toContainText('connected', { timeout: 15_000 });
    await use(page.locator('.agent-ask'));
  },
});

async function agentOn(host, ...flags) {
  const child = spawn(BINARY, ['mcp', '--url', host.base, '--token-file', join(host.configDir, 'token'), ...flags], {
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

const downs = async (host) => (await host.input()).events.filter((e) => e.t === 'down').length;
const everything = async (host) => (await host.input()).events.length;
const AT = { x: 320, y: 180 };
/** A yes from this computer's own screen doesn't count right after an agent's own input. */
const quiet = (page) => page.waitForTimeout(3200);

it('ordinary steps just happen, and nobody is asked', async ({ agent, host, card, mac }) => {
  await host.clearInput();
  mac.show({ there: button('Reply') });
  expect((await agent.tool('click', AT)).ok).toBe(true);
  expect((await agent.tool('type_text', { text: 'On my way' })).ok).toBe(true);
  expect((await agent.tool('batch', { steps: [{ tool: 'click', ...AT }, { tool: 'press_keys', keys: 'cmd+a' }] })).ok).toBe(true);
  expect(await downs(host)).toBe(2);
  await expect(card).toHaveCount(0);
});

for (const name of ['Send', 'Buy now', 'Delete forever']) {
  it(`"${name}" waits for a yes, and happens once`, async ({ agent, host, card, page, mac }) => {
    mac.show({ there: button(name) });
    await host.clearInput();
    const step = agent.tool('click', AT);
    await expect(card).toContainText(`Claude wants to do this: Click button "${name}". In front: Mail, window “Lunch”.`);
    await page.waitForTimeout(500);
    expect(await everything(host)).toBe(0);
    await card.getByRole('button', { name: 'Allow' }).click();
    expect((await step).ok).toBe(true);
    expect(await downs(host)).toBe(1);
    // The same again is a new question.
    const again = agent.tool('click', AT);
    await expect(card).toHaveCount(1);
    await card.getByRole('button', { name: "Don't" }).click();
    const no = await again;
    expect(no.ok).toBe(false);
    expect(no.text).toContain('The person said no');
    // Asked once more, it's still no, without a question.
    expect((await agent.tool('click', AT)).text).toContain('The person said no');
    await expect(card).toHaveCount(0);
    expect(await downs(host)).toBe(1);
  });
}

it('what the judge says to ask about waits too, and so does a step when it says nothing', async ({ agent, host, card, mac }) => {
  await host.clearInput();
  for (const [judge, n] of [['ask', 1], [null, 2]]) {
    mac.show({ there: button(`Continue ${n}`), judge });
    const step = agent.tool('click', AT);
    await expect(card).toContainText(`Continue ${n}`);
    await card.getByRole('button', { name: "Don't" }).click();
    expect((await step).ok).toBe(false);
  }
  expect(await everything(host)).toBe(0);
});

it('nothing in a batch runs when a step in it needs a yes', async ({ agent, host, card }) => {
  await host.clearInput();
  const r = await agent.tool('batch', { steps: [{ tool: 'press_keys', keys: 'cmd+a' }, { tool: 'type_text', text: 'Bye' }, { tool: 'click', ...AT }] });
  expect(r.ok).toBe(false);
  expect(r.text).toContain('Nothing in this batch ran');
  expect(await everything(host)).toBe(0);
  await expect(card).toHaveCount(0);
});

it('unanswered, the step stays blocked, nothing else runs, and a yes that comes later counts', async ({ agent, host, card }) => {
  await host.clearInput();
  const first = await agent.tool('click', AT);
  expect(first.text).toContain("hasn't answered yet");
  expect((await agent.tool('press_keys', { keys: 'cmd+a' })).text).toContain('still waiting for the person');
  expect((await agent.tool('screenshot')).ok).toBe(true);
  expect(await everything(host)).toBe(0);
  await expect(card).toHaveCount(1);
  await card.getByRole('button', { name: 'Allow' }).click();
  await expect(card).toHaveCount(0);
  expect((await agent.tool('click', AT)).ok).toBe(true);
  expect(await downs(host)).toBe(1);
});

it('a yes is off when the screen changed, until it is back', async ({ agent, host, card, mac }) => {
  await host.clearInput();
  const step = agent.tool('click', AT);
  await expect(card).toHaveCount(1);
  mac.show({ there: button('Delete') });
  await card.getByRole('button', { name: 'Allow' }).click();
  expect((await step).text).toContain('the screen has changed');
  mac.show({ place: 'Mail, window “Someone else”' });
  expect((await agent.tool('click', AT)).text).toContain('the screen has changed');
  expect(await everything(host)).toBe(0);
  mac.show();
  expect((await agent.tool('click', AT)).ok).toBe(true);
  expect(await downs(host)).toBe(1);
});

it('Stop takes the question down and the step never happens, also after agents are allowed again', async ({ agent, host, card, page }) => {
  await host.clearInput();
  const step = agent.tool('click', AT);
  await expect(card).toHaveCount(1);
  await page.locator('#agent-stop').click();
  expect((await step).text).toContain('stopped');
  await expect(card).toHaveCount(0);
  await page.locator('#agent-stop').click(); // Allow again
  // Not a no: asked anew.
  const again = agent.tool('click', AT);
  await expect(card).toHaveCount(1);
  expect(await everything(host)).toBe(0);
  await card.getByRole('button', { name: "Don't" }).click();
  await again;
});

it("an agent's own click on Allow isn't a yes", async ({ agent, host, card, page, mac }) => {
  await host.clearInput();
  const step = agent.tool('click', AT);
  await expect(card).toHaveCount(1);
  // Another agent clicks where the card is: the yes comes right after its click.
  const other = await agentOn(host);
  mac.show({ there: button('Reply') });
  expect((await other.tool('click', { x: 5, y: 5 })).ok).toBe(true);
  await card.getByRole('button', { name: 'Allow' }).click();
  await page.waitForTimeout(600);
  expect(await downs(host)).toBe(1);
  await expect(card, 'still up').toHaveCount(1);
  mac.show();
  // A moment later it's the person's.
  await quiet(page);
  await card.getByRole('button', { name: 'Allow' }).click();
  expect((await step).ok).toBe(true);
  expect(await downs(host)).toBe(2);
  other.close();
});

it("an agent's own click on Allow doesn't keep the screen on either", async ({ agent, host, card, page, mac }) => {
  mac.show({ there: button('Reply') });
  const order = (o) => fetch(`${host.base}/agent/v1/live`, { method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${host.token}` }, body: JSON.stringify(o) }).then((r) => r.json());
  expect((await order({ do: 'awake', minutes: 30, why: 'a long job' })).awake).toBe('asked');
  await expect(card).toContainText('screen on for 30 minutes');
  expect((await agent.tool('click', AT)).ok).toBe(true);
  await card.getByRole('button', { name: 'Allow' }).click();
  await page.waitForTimeout(600);
  await expect(card, 'still up').toHaveCount(1);
  expect((await order({ do: 'state' })).awake).toBeNull();
  await quiet(page);
  await card.getByRole('button', { name: 'Allow' }).click();
  await expect.poll(async () => (await order({ do: 'state' })).awake).toBeGreaterThan(0);
});

it("the person's own clicks, and Glass's own chats, aren't looked at here", async ({ host, card }) => {
  await host.clearInput();
  for (const by of ['person', 'chat']) {
    const a = await agentOn(host, '--by', by);
    expect((await a.tool('click', AT)).ok).toBe(true);
    a.close();
  }
  expect(await downs(host)).toBe(2);
  await expect(card).toHaveCount(0);
});

it('an agent signed in at /mcp is held the same way, and its log never has what it typed', async ({ host, card, mac }) => {
  const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const b64 = (x) => Buffer.from(typeof x === 'object' && !Buffer.isBuffer(x) ? JSON.stringify(x) : x).toString('base64url');
  const json = (path, body, headers = {}) => fetch(host.base + path, { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: JSON.stringify(body) }).then((r) => r.json());
  const app = await json('/oauth/register', {
    client_name: 'Cloud Claude', grant_types: ['client_credentials'], token_endpoint_auth_method: 'private_key_jwt',
    jwks: { keys: [{ ...publicKey.export({ format: 'jwk' }), kid: 'k1', alg: 'ES256', use: 'sig' }] },
  });
  host.cli('agents', 'install', app.client_id);
  const now = Math.floor(Date.now() / 1000);
  const claims = `${b64({ alg: 'ES256', kid: 'k1', typ: 'JWT' })}.${b64({ iss: app.client_id, sub: app.client_id, aud: `${host.base}/oauth/token`, exp: now + 60, iat: now, jti: b64(randomBytes(12)) })}`;
  const assertion = `${claims}.${b64(sign('sha256', Buffer.from(claims), { key: privateKey, dsaEncoding: 'ieee-p1363' }))}`;
  const form = new URLSearchParams({ grant_type: 'client_credentials', client_assertion_type: 'urn:ietf:params:oauth:client-assertion-type:jwt-bearer', client_assertion: assertion });
  const { access_token } = await fetch(`${host.base}/oauth/token`, { method: 'POST', body: form }).then((r) => r.json());
  const tool = async (name, args) => {
    const m = await json('/mcp', { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name, arguments: args } }, { authorization: `Bearer ${access_token}`, accept: 'application/json, text/event-stream' });
    return { ok: !m.result.isError, text: m.result.content.map((c) => c.text ?? '').join('\n') };
  };

  await host.clearInput();
  const send = tool('click', AT);
  await expect(card).toContainText('Cloud Claude');
  await expect(card).toContainText('Click button "Send"');
  expect(await everything(host)).toBe(0);
  await card.getByRole('button', { name: 'Allow' }).click();
  expect((await send).ok).toBe(true);
  expect(await downs(host)).toBe(1);

  mac.show({ judge: 'ask' });
  const typing = tool('type_text', { text: 'hunter2\t' });
  await expect(card).toContainText('hunter2');
  await card.getByRole('button', { name: "Don't" }).click();
  expect((await typing).ok).toBe(false);
  const log = host.cli('agents', 'log', '--json');
  expect(log).toContain("waiting for the person's yes");
  expect(log).toContain('the person said yes');
  expect(log).toContain('the person said no');
  expect(log).not.toContain('hunter2');
  expect(host.cli('agents', 'verify')).toMatch(/intact/);
});

const order = (host, o) => fetch(`${host.base}/agent/v1/live`, { method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${host.token}` }, body: JSON.stringify(o) }).then((r) => r.json());
/** The questions the live card shows, from the start of its stream. */
async function askList(host) {
  const stop = new AbortController();
  const r = await fetch(`${host.base}/agent/v1/live`, { headers: { authorization: `Bearer ${host.token}` }, signal: stop.signal });
  const { value } = await r.body.getReader().read();
  stop.abort();
  const b = Buffer.from(value);
  return JSON.parse(b.subarray(5, 4 + b.readUInt32BE(0)).toString()).asks;
}
const LOOK = 'used the computer since you last looked';

for (const by of [[], ['--by', 'chat']]) {
  it(`the person takes over: the rest of the list is dropped${by.length ? ", in Glass's own chats too" : ', and the agent looks before it goes on'}`, async ({ host, mac }) => {
    const agent = await agentOn(host, ...by);
    mac.show({ there: button('Reply') });
    await host.clearInput();
    const list = agent.tool('batch', { steps: [{ tool: 'click', ...AT }, { tool: 'pause', ms: 2000 }, { tool: 'type_text', text: 'late' }, { tool: 'press_keys', keys: 'return' }] });
    await expect.poll(() => downs(host)).toBe(1);
    await order(host, { do: 'click', x: 0.5, y: 0.5 });
    const r = await list;
    expect(r.ok).toBe(false);
    expect(r.text).toContain('1. click: done');
    expect(r.text).toContain(LOOK);
    expect(r.text).toContain("steps 4–4 weren't run");
    const { events } = await host.input();
    expect(events.filter((e) => e.t === 'keydown' || e.t === 'text')).toEqual([]);
    expect(await downs(host), "the agent's, then the person's").toBe(2);
    if (!by.length) {
      expect((await agent.tool('click', AT)).text, 'not without looking').toContain(LOOK);
      expect((await agent.tool('screenshot')).ok).toBe(true);
    }
    expect((await agent.tool('click', AT)).ok).toBe(true);
    expect(await downs(host)).toBe(3);
    agent.close();
  });
}

it('"Your turn": the person does it, says Done, and the agent has to look first', async ({ agent, host, card, mac }) => {
  mac.show({ there: button('Reply') });
  expect((await agent.tool('screenshot')).ok).toBe(true);
  await host.clearInput();
  const help = agent.tool('request_help', { message: 'Sign in to the shop' });
  await expect(card).toContainText('Your turn');
  const [ask] = await askList(host);
  expect((await order(host, { do: 'done', id: ask.id })).ok).toBe(true);
  expect((await help).text).toContain('look (screenshot or snapshot) before');
  await expect(card).toHaveCount(0);
  // Opening something is no way around it.
  for (const [name, args] of [['click', AT], ['open', { app: 'Mail' }]]) expect((await agent.tool(name, args)).text).toContain(LOOK);
  expect(await everything(host)).toBe(0);
  expect((await agent.tool('screenshot')).ok).toBe(true);
  expect((await agent.tool('click', AT)).ok).toBe(true);
});

it("Done is no yes: a step that waits for one goes on waiting", async ({ agent, host, card }) => {
  await host.clearInput();
  const step = agent.tool('click', AT);
  await expect(card).toHaveCount(1);
  const [ask] = await askList(host);
  expect((await order(host, { do: 'done', id: ask.id })).error).toContain('Answer that in Glass');
  await expect(card).toHaveCount(1);
  expect(await everything(host)).toBe(0);
  await card.getByRole('button', { name: "Don't" }).click();
  expect((await step).ok).toBe(false);
});

it('a question shows the final version, and a yes is for that version only', async ({ agent, host, card, mac }) => {
  await host.clearInput();
  const version = ['To: Sam', 'Message: Running ten minutes late'];
  mac.show({ version });
  const step = agent.tool('click', AT);
  for (const line of version) await expect(card).toContainText(line);
  mac.show({ version: ['To: Everyone', version[1]] });
  await card.getByRole('button', { name: 'Allow' }).click();
  expect((await step).text).toContain('has changed since they were asked');
  expect(await everything(host)).toBe(0);
  // Asked anew, about what it is now.
  const again = agent.tool('click', AT);
  await expect(card).toContainText('To: Everyone');
  await card.getByRole('button', { name: 'Allow' }).click();
  expect((await again).ok).toBe(true);
  expect(await downs(host)).toBe(1);
});
