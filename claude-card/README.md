# My Mac live

An MCP App that shows a Mac running Glass inside a Claude chat, so you can watch Claude use it. It works in Claude Desktop, on a computer that has Glass installed.

- **Watch and stop.** Live video, a line saying what Claude just did, and Stop. After a Stop, allow Claude again in Glass.
- **When Claude needs your yes**, the card shows the final version of what it would send or buy, as far as Glass can read it, and a No. Say yes in Glass: Claude can click what's on the Mac's screen, so a Yes here could be Claude's own.
- **Your turn.** When Claude needs you to do something yourself (sign in, a code), the card says so. Press **Take control**, do it, and press **Done**. Claude then has to look at the screen before it goes on. Done is never a yes: what needs one is still asked in Glass.
- **Take control** is also in the ⋯ menu, as a backup. Claude waits while you have it. What was left of its plan is dropped, and it looks again before it goes on.
- **One Mac at a time.** Choose which in the extension's settings ("Which Mac": its name in Glass). Empty means this computer. Ask for another by name in the chat. Glass's own tools come with this extension, so Claude acts on the Mac you're watching. Remove a separate `glass` server from Claude Desktop, or Claude may use that one instead, on this computer.
- **Locked and asleep.** Claude can't unlock a Mac, and the card says when one is locked. If you've turned on Glass's passkey unlock in a browser, **Unlock** opens Glass there. While the card is showing, the screen stays on. For longer jobs Claude can ask to keep it on for 5 to 240 minutes: you say yes in Glass, and it ends by itself or on Stop.
- **Only with the judge.** Without a Glass that judges Claude's steps, the card shows the Mac and gives Claude nothing to act with.
- **Nothing goes online.** The card connects to a small server on the same computer (`127.0.0.1`), behind a secret that the chat doesn't get. Other Macs are reached the way Glass already does, over your tailnet.
- **An older Glass** without `glass live` shows about 10 screenshots a second, with no Stop.

```sh
npm install
npm run pack            # builds my-mac-live.mcpb: open it to install it in Claude Desktop
MAC=name npm run pack   # the same, already set to that Mac
npm test                # with a stand-in for Glass; needs a build first
GLASS_BIN=../target/debug/glass-host node test/look.mjs   # against `glass --test`; needs Playwright
GLASS_BIN=../target/debug/glass-host node test/hand.mjs   # times clicks, moves and drags
```
