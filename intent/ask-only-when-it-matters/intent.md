# Intent: quick jobs, and questions only when they matter

Status: Trevor decided what to ask about on 2026-12-25 and approved the judge on 2026-12-26. Written down afterwards, when the drafts were combined.

## Problem

The first real try of talking to Claude from the iPhone took 18 seconds to write a haiku, and asked seven questions in six messages. Most of the time went to waiting for a still screen, extra turns and answering.

## What we want

- Ordinary steps just happen. Claude asks only before what can't be undone: sending, buying, deleting for good, giving access.
- A job Claude knows how to do is one step, not one per key.
- When it isn't clear whether a step can be undone, a small, quick model decides. If it can't, the person is asked.

## Limits

- This is a filter, not a wall. It goes by what apps say about themselves and by a model's judgment, and both can be wrong. Separate accounts and spending limits are still needed before Claude works alone.
- Mac only. On Windows and Linux every step is still asked about.
- The text on the screen goes to Claude to be judged, as Claude's screenshots already do.

## Open

- May answers, with the text that was on the screen, be kept on the Mac to learn from? Off until Trevor says yes.
- The judge hasn't been used in a real chat yet, only on made-up steps.

## Where it is

`crates/glass-host/src/chats/`: `apps.rs` sorts the steps, `judge.rs` asks the model, `answers.rs` keeps the answers.
