# My Mac live

An MCP App that shows a Mac running Glass inside a Claude chat, so you can watch Claude use it. It works in Claude Desktop, on a computer that has Glass installed.

- **Watch and stop.** Live video, a line saying what Claude just did, and Stop. After a Stop, allow Claude again in Glass.
- **When Claude needs your yes**, the card shows the question and a No. Say yes in Glass: Claude can click what's on the Mac's screen, so a Yes here could be Claude's own.
- **Take control** is in the ⋯ menu, as a backup. Claude waits while you have it.
- **Nothing goes online.** The card connects to a small server on the same computer (`127.0.0.1`), behind a secret that the chat doesn't get. Other Macs are reached the way Glass already does, over your tailnet.
- **An older Glass** without `glass live` shows about 10 screenshots a second, with no Stop.

```sh
npm install
npm run pack            # builds my-mac-live.mcpb: open it to install it in Claude Desktop
npm test                # with a stand-in for Glass; needs a build first
GLASS_BIN=../target/debug/glass-host node test/look.mjs   # against `glass --test`; needs Playwright
```
