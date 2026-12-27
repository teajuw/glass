# Plan: the live card

Status: draft, awaiting Trevor. From [intent.md](intent.md).

## Parts
- `crates/glass-host/src/card.rs`: `/agent/v1/live`, owner only. GET streams H.264 and what the agent does; POST takes Stop, No and the person's own input. `glass live` pipes it to the card, so tokens stay inside Glass. Hooks: a line in `server.rs`, `screens.rs` and `unlock.rs`, a command in `main.rs`, a function in `mcp.rs`.
- `claude-card/`: the card and its small local server, a Claude Desktop extension.
- The judge (its own pull request) posts its questions the way Glass already does, so they show here with nothing extra.

## Choices
- **No Yes on the card.** Claude can click what's on the Mac's screen, this card included. Yes, and allowing Claude again after a Stop, stay in Glass. No and Stop are always safe.
- **Taking over makes Claude wait**, and ends by itself after two minutes without input.
- **One setting for which Mac**, used by the picture and by Claude's steps. Glass's tools go through the card's server, which refuses to act on a Mac other than the one being watched.
- **Awake only for a job.** Someone watching already keeps the screen on. Otherwise Claude asks for a number of minutes (`awake.rs`), and the yes is given in Glass. Never a standing setting. It can't undo a lock.
- **An older Glass** still shows: about 10 screenshots a second, without Stop or the line.

## The phone
Claude's phone app reaches a connector from Anthropic's servers, so the connector has to be public. The picture doesn't.

- `phone.rs` adds the card and its tools to Glass's own `/mcp`, behind the sign-in that's already there. That, and the sign-in pages, are all Funnel publishes.
- The card opens `/agent/v1/card` on Glass's normal, tailnet-only address for live video, Stop and taking over. It takes one of the owner's own devices, a page of Claude's, and a one-use ticket that's good for a minute. Only an agent that may use the computer gets a card that can take over.
- Where that can't be reached, the card gets small pictures through the chat, under the rules for a screenshot. Stop and No work there too.
- Claude's connectors only take port 443, so Funnel uses it where it's free.
- The card is the same `claude-card/view.ts`; `npm run build` there writes `phone.html`.
- Not known until tried: whether Claude's phone app lets the card open a tailnet address.

## Proof
`cargo test -p glass-host card::`, `phone::` and `oauth::` too, `npm test` in `claude-card/`, `test/far.mjs` for the phone's card, `test/hand.mjs` for how fast the person's hand reaches the Mac, and `test/look.mjs`, which plays the card in Chromium against a real Glass showing a test pattern while a stand-in agent works.

Then on a Mac: the real screen, Claude Desktop, and the time from Stop to stopped.

## Limit
Anything with a shell on the same Mac can act as its owner. The card doesn't change that.
