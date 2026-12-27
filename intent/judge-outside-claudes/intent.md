# Intent: outside Claudes are asked about only when it matters

Status: Trevor approved this step on 2026-12-26 as a draft, paused it the same day, and picked it up again on 2026-12-27 with the live card.

## Problem

Glass's own chats look at each step and ask only before what can't be undone. A Claude chat, Claude Code or a cloud agent that uses Glass's tools skips all that: it's let in once, and then only told to ask.

## What we want

- Claude can use the Mac by itself, watched in the live card. Ordinary steps just happen.
- What can't be undone (sending, buying, deleting for good, giving access) waits for the person's yes, however Claude is connected.
- Until there's a yes, the step stays blocked. A yes is for that one step, once, for a few minutes.
- Stop works at any moment, also between a yes and the step.

## Limits

- **Claude mustn't say yes for the person.** The live card has no Allow button. A yes from the Mac's own screen doesn't count within 3 seconds of an agent's input through Glass. The question about keeping the screen on has the same rule.
- That doesn't cover everything. Claude's own computer use doesn't go through Glass, so a click it makes on Allow looks like the person's. So does anything that can run commands on the Mac: it can use the owner's token, or `glass mcp --by person`. A separate account for agents is the answer to both.
- It's a filter that goes by what apps say about themselves and by a model's judgment. Both can be wrong.
- Mac only. On Windows and Linux agents are told to use `confirm`, as before.
- Dragging, commands and links to apps always ask, because nothing says in advance what they'd do.
- The text on the screen goes to Claude to be judged.

## Where it is

`crates/glass-host/src/gate.rs`, which uses `chats/apps.rs` and `chats/judge.rs`.
