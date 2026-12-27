# Live view card test

Does live video play inside a Claude chat? This is a small MCP App that shows a stand-in screen, tests itself, and lists the results in the card. It has no access to any computer and shares no code with Glass.

It tries two routes:

- **Pictures through the chat:** the card asks for one picture at a time with a tool call.
- **Real video:** H.264 over a WebSocket to an address declared in `connectDomains`, decoded with WebCodecs.

## Run it

```sh
npm install && npm run build
npm start         # serves http://localhost:8787/mcp
npm run check     # in another terminal; needs Playwright with Chromium
npm run deploy    # Cloudflare Worker, for testing in Claude itself
```

`npm run check` plays the card in Chromium under the page rules reported in https://github.com/anthropics/claude-ai-mcp/issues/40, plus the declared address. That is a copy, not the real Claude.

## Video over Tailscale

Can the card in a chat open an address that only your own devices reach? The connector stays public, the video doesn't, and both are still the stand-in.

1. On a computer on your Tailscale network: `npm run build`, `HOST=127.0.0.1 npm start`, then `tailscale serve --bg --https=8444 http://127.0.0.1:8787`. This is not Funnel: only your network can open it.
2. Put two secrets on the Worker with `npx wrangler secret put`: `LIVE_KEY` (a long random string) and `LIVE_WS` (`wss://<computer>.<tailnet>.ts.net:8444/live`). Then `npm run deploy`.
3. In Claude, add `https://<worker address>/mcp/<LIVE_KEY>` as a connector, and run the test on the phone with Tailscale on.

Afterwards: `tailscale serve --https=8444 off`, stop the server, delete the Worker.

In Claude, add `https://<worker address>/mcp` as a custom connector and ask it to show the live view test. The address is public and has no sign-in, so delete the Worker afterwards: `npx wrangler delete`.
