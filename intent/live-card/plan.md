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

## Proof
`cargo test -p glass-host card::`, `npm test` in `claude-card/`, and `test/look.mjs`, which plays the card in Chromium against a real Glass showing a test pattern while a stand-in agent works.

Then on a Mac: the real screen, Claude Desktop, and the time from Stop to stopped.

## Limit
Anything with a shell on the same Mac can act as its owner. The card doesn't change that.
