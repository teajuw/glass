// The call with Claude a phone opens to (web/claude-call.js), with the stand-in `claude`:
// say something, read the answer, allow or deny, stop, take over and hand back.

import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { BINARY, Host, expectVideo, test, expect, toolbarClick } from './harness.mjs';

const FAKE = join(dirname(fileURLToPath(import.meta.url)), 'fixtures', 'fake-claude.mjs');
const phone = { viewport: { width: 390, height: 844 }, deviceScaleFactor: 3, hasTouch: true, isMobile: true };

const it = test.extend({
  host: async ({}, use) => {
    const host = await new Host({ env: { GLASS_CLAUDE_PATH: FAKE, SHELL: '/bin/sh' } }).start();
    await use(host);
    await host.stop();
  },
  call: async ({ browser, host }, use) => {
    const page = await (await browser.newContext(phone)).newPage();
    await page.goto(host.url());
    await expectVideo(page);
    await expect(page.locator('body')).toHaveClass(/claude-call/);
    await use(page);
  },
});

/** `glass mcp`, as Claude has it: `tool(name, args)`. */
function mcp(host) {
  const child = spawn(BINARY, ['mcp', '--url', host.base, '--token-file', join(host.configDir, 'token')], {
    env: { ...process.env, GLASS_CONFIG_DIR: host.configDir },
    stdio: ['pipe', 'pipe', 'inherit'],
  });
  const waiting = new Map();
  createInterface({ input: child.stdout }).on('line', (line) => {
    const msg = JSON.parse(line);
    waiting.get(msg.id)?.(msg);
  });
  let next = 0;
  const rpc = (method, params) => new Promise((resolve) => {
    waiting.set(++next, resolve);
    child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id: next, method, params })}\n`);
  });
  const ready = rpc('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'test', version: '1' } });
  return {
    tool: async (name, args = {}) => (await ready, (await rpc('tools/call', { name, arguments: args })).result),
    close: () => child.kill(),
  };
}

async function say(page, text) {
  await page.locator('#chats-compose textarea').fill(text);
  await page.locator('#chats-compose button[type="submit"]').click();
}

/** A stand-in for the browser's speech recognition: `script` is what it does once started. */
const fakeSpeech = (script) => `window.SpeechRecognition = class {
  start() { window.heard = this; setTimeout(() => (${script})(this), 50); }
  stop() { this.onend?.(); }
  abort() {}
};`;

it('a phone opens to the call: say something, allow it, and read the answer', async ({ call: page }) => {
  await expect(page.locator('#toolbar')).toBeHidden();
  const screen = await page.locator('#screens').boundingBox();
  const panel = await page.locator('#chats').boundingBox();
  expect(panel.y).toBeGreaterThanOrEqual(screen.y + screen.height - 1);
  expect(panel.y + panel.height).toBeLessThanOrEqual(844.5);

  await say(page, 'open my notes');
  await expect(page.locator('.msg.user')).toHaveText('open my notes');
  // It asks unless told otherwise, and full access isn't offered.
  await expect(page.locator('#cc-mode')).toHaveValue('default');
  await expect(page.locator('#cc-mode option')).toHaveText(['Asks first', 'Auto']);
  const ask = page.locator('#chats .ask');
  await expect(ask).toContainText('Allow Bash?');
  await expect(page.locator('#chats-stop')).toBeVisible();
  await ask.getByRole('button', { name: 'Allow' }).click();
  await expect(page.locator('.msg.agent').last()).toContainText('All done');
  // Only the latest: the answered card, the steps and the reply before it are in the history.
  await expect(ask).toBeHidden();
  await expect(page.locator('.msg.agent').first()).toBeHidden();
  await expect(page.locator('#chats-stop')).toBeHidden();
  await page.locator('#cc-history').click();
  await expect(ask).toBeVisible();
  await expect(page.locator('.tool')).toBeVisible();
  await page.locator('#cc-history').click();

  // The next thing said replaces it.
  await say(page, 'now close them');
  await expect(page.locator('.msg.user').first()).toBeHidden();
  await expect(page.locator('.msg.user').last()).toBeVisible();
  await page.locator('#chats .ask').last().getByRole('button', { name: 'Deny' }).click();
  await expect(page.locator('.msg.agent').last()).toContainText('Okay, I won’t.');
});

it('a question stays until it’s answered, through a reload', async ({ call: page }) => {
  await say(page, 'open my notes');
  await expect(page.locator('#chats .ask')).toBeVisible();
  await say(page, 'and hurry');
  await expect(page.locator('#chats .ask').first()).toBeVisible();
  await page.reload();
  await expectVideo(page);
  await expect(page.locator('body')).toHaveClass(/claude-call/);
  await expect(page.locator('#chats .ask').first()).toBeVisible();
});

it('Auto is a choice, kept for the next chat, for this one at once', async ({ call: page }) => {
  await say(page, 'open my notes');
  await expect(page.locator('#chats .ask')).toBeVisible();
  await page.locator('#cc-mode').selectOption('auto');
  await page.locator('#cc-history').click();
  await expect(page.locator('.chats-note', { hasText: 'Permissions: Auto' })).toBeVisible();
  // It doesn't answer what was already asked.
  await expect(page.locator('#chats .ask')).not.toHaveClass(/resolved/);
  await page.reload();
  await expectVideo(page);
  await page.locator('#chats-back').click();
  await expect(page.locator('#cc-mode')).toHaveValue('auto');
});

it('never sends to a chat with full access without taking it away', async ({ call: page, host }) => {
  await say(page, 'hello');
  await page.locator('#chats .ask').getByRole('button', { name: 'Allow' }).click();
  await page.locator('#cc-full').click();
  await toolbarClick(page, 'btn-chats');
  await page.locator('#chats-chip-mode').selectOption('bypassPermissions');
  await page.locator('#chats-close').click();
  await page.locator('#cc-return').click();
  await expect(page.locator('#cc-mode')).toHaveValue('bypassPermissions');
  await say(page, 'again');
  await expect(page.locator('#cc-mode')).toHaveValue('default');
  await expect(page.locator('#cc-mode option')).toHaveCount(2);
});

it('Stop ends the turn and keeps the agent off the screen until the next message', async ({ call: page, host }) => {
  const agent = mcp(host);
  try {
    await say(page, 'open my notes');
    await expect(page.locator('#chats .ask')).toBeVisible();
    await page.locator('#chats-stop').click();
    await expect(page.locator('#cc-note')).toContainText('Stopped');
    // Nothing left to answer.
    await expect(page.locator('#chats .ask')).toBeHidden();
    expect((await agent.tool('click', { x: 1, y: 1 })).isError).toBe(true);
    await say(page, 'carry on');
    await expect(page.locator('#cc-note')).toBeHidden();
    expect((await agent.tool('click', { x: 1, y: 1 })).isError).toBeFalsy();
  } finally {
    agent.close();
  }
});

it('taking over pauses the agent and shows the full viewer; handing back undoes both', async ({ call: page, host }) => {
  const agent = mcp(host);
  try {
    await page.locator('#cc-take-over').click();
    await expect(page.locator('body')).not.toHaveClass(/claude-call/);
    await expect(page.locator('#toolbar')).toBeVisible();
    await expect(page.locator('#chats')).toBeHidden();
    await expect(page.locator('#agent-label')).toHaveText('Agent paused');
    await expect(page.locator('#cc-keyboard')).toBeVisible();
    let clicked = false;
    const pending = agent.tool('click', { x: 10, y: 10 }).then((r) => { clicked = true; return r; });
    await page.waitForTimeout(800);
    expect(clicked).toBe(false);

    // Still taken over after a reload.
    await page.reload();
    await expectVideo(page);
    await page.locator('#cc-return').click();
    await expect(page.locator('body')).toHaveClass(/claude-call/);
    expect((await pending).isError).toBeFalsy();
    await expect(page.locator('#cc-note')).toBeHidden();
  } finally {
    agent.close();
  }
});

it('the agent’s own questions sit in the call, and go back with the full viewer', async ({ call: page, host }) => {
  const agent = mcp(host);
  try {
    const asking = agent.tool('confirm', { action: 'Send the email to Ana' });
    const card = page.locator('#chats .agent-ask');
    await expect(card).toContainText('Send the email to Ana');
    await page.locator('#cc-full').click();
    await expect(page.locator('#agent-dock .agent-ask')).toBeVisible();
    await page.locator('#cc-return').click();
    await card.getByRole('button', { name: "Don't" }).click();
    expect((await asking).content[0].text).toContain('Not approved');
    await expect(card).toHaveCount(0);
  } finally {
    agent.close();
  }
});

it('Full Glass stays for this tab, and touching the picture in the call does nothing', async ({ call: page, host }) => {
  await host.clearInput();
  await page.touchscreen.tap(195, 170);
  await page.waitForTimeout(300);
  expect((await host.input()).events).toHaveLength(0);
  await page.locator('#cc-full').click();
  await page.reload();
  await expectVideo(page);
  await expect(page.locator('#cc-return')).toHaveText('Talk to Claude');
  await expect(page.locator('body')).not.toHaveClass(/claude-call/);
});

it('what’s said is sent; where nothing is heard, the message box takes over', async ({ browser, host }) => {
  const context = await browser.newContext(phone);
  await context.addInitScript(fakeSpeech(`(r) => { r.onresult({ results: [[{ transcript: 'open my notes' }]] }); }`));
  const page = await context.newPage();
  await page.goto(host.url());
  await expectVideo(page);
  await page.locator('#cc-mic').click();
  await expect(page.locator('#cc-mic')).toHaveText('Listening');
  await expect(page.locator('#chats-compose textarea')).toHaveValue('open my notes');
  await expect(page.locator('.msg.user')).toHaveCount(0);
  await page.locator('#cc-mic').click();
  await expect(page.locator('.msg.user')).toHaveText('open my notes');

  const deaf = await browser.newContext(phone);
  await deaf.addInitScript(fakeSpeech(`(r) => { r.onerror({ error: 'service-not-allowed' }); r.onend(); }`));
  const other = await deaf.newPage();
  await other.goto(host.url());
  await expectVideo(other);
  await other.locator('#cc-mic').click();
  await expect(other.locator('#cc-mic')).toHaveText('Type');
  await other.locator('#cc-mic').click();
  await expect(other.locator('#chats-compose textarea')).toBeFocused();
});

it('the microphone waits for permission, and a second tap always ends it', async ({ browser, host }) => {
  const context = await browser.newContext(phone);
  // Never says anything, as while the phone asks to allow it.
  await context.addInitScript(`window.SpeechRecognition = class { start() { window.heard = this; } stop() {} abort() {} };`);
  const page = await context.newPage();
  await page.goto(host.url());
  await expectVideo(page);
  const mic = page.locator('#cc-mic');
  await mic.click();
  await page.waitForTimeout(9000);
  await expect(mic).toHaveText('Listening');
  await mic.click();
  await expect(mic).toHaveText('Talk', { timeout: 500 });

  // Listening, then silent: the tap still ends it.
  await mic.click();
  await page.evaluate(() => window.heard.onstart());
  await mic.click();
  await expect(mic).toHaveText('Type', { timeout: 3000 });
  // Typing something gives it another chance.
  await say(page, 'open my notes');
  await expect(mic).toHaveText('Talk');
});

it('a call asks for short answers, without showing that; the full viewer doesn’t', async ({ call: page }) => {
  await say(page, 'open my notes');
  // The stand-in repeats what it was sent.
  await expect(page.locator('#chats .ask')).toContainText('one or two short');
  await expect(page.locator('.msg.user')).toHaveText('open my notes');
  await page.locator('#chats .ask').getByRole('button', { name: 'Allow' }).click();
  await page.reload();
  await expectVideo(page);
  await expect(page.locator('.msg.user')).toHaveText('open my notes');
  await page.locator('#cc-full').click();
  await toolbarClick(page, 'btn-chats');
  await say(page, 'and close them');
  await expect(page.locator('#chats .ask').last()).toContainText('and close them');
  await expect(page.locator('#chats .ask').last()).not.toContainText('one or two short');
});

it('without Claude, or on a computer’s browser, Glass opens as it always has', async ({ page, browser, host }) => {
  await page.goto(host.url());
  await expectVideo(page);
  await toolbarClick(page, 'btn-chats');
  await expect(page.locator('#chats-compose textarea')).toBeEnabled();
  await expect(page.locator('body')).not.toHaveClass(/claude-call/);
  await expect(page.locator('#cc-back')).toBeHidden();
  const bare = await new Host().start();
  try {
    const other = await (await browser.newContext(phone)).newPage();
    await other.goto(bare.url());
    await expectVideo(other);
    await toolbarClick(other, 'btn-chats');
    await expect(other.locator('#chats .chats-provider')).toContainText('isn’t installed here');
    await expect(other.locator('body')).not.toHaveClass(/claude-call/);
    await expect(other.locator('#cc-back')).toBeHidden();
  } finally {
    await bare.stop();
  }
});
