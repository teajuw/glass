# My Mac live

An MCP App that shows a Mac running Glass inside a Claude chat, with a button to take over. It works in Claude Desktop, on a computer that has Glass installed.

- **Nothing goes online.** The card connects to a small server on the same computer (`127.0.0.1`), behind a secret that the card gets and the chat doesn't.
- **Other Macs** are reached the way Glass already reaches them, over your tailnet. Name one in the chat: "show my Mac mini live".
- **Claude doesn't get the picture.** The card is for the person. Clicks and keys count only while they hold control.
- **Input goes through Glass**, so pausing or stopping agents in Glass applies here too.

It uses Glass's screenshots, so expect about 10 pictures a second. Smoother video needs Glass to send its own video stream to the card.

```sh
npm install
npm run pack            # builds my-mac-live.mcpb: open it to install it in Claude Desktop
npm test                # with a stand-in for Glass; needs a build first
node test/look.mjs      # plays the card in Chromium; needs Playwright
```
