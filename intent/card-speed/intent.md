# Know how fast the live card is, on every version

Status: draft, awaiting Trevor. Trevor asked for a first draft on 2026-12-27.

## Problem
Making the app faster will be a big part of the project, one small step at a time. Today each speed number comes from a different test on a different setup, so nobody can tell whether a change helped.

## What we want
- One command, about a minute, that gives the same few numbers for any version.
- A saved history, so there's a starting score and each change can be held against it.
- Numbers a person feels: how soon the picture opens, how far it lags, how soon a click shows, how soon Stop works, and how long Claude's own steps take.

It doesn't have to be perfect. The point is to have something to climb.

## Limits
- It runs on a drawn screen, never a real one, so it can run anywhere and touch nothing.
- It stays in its own files. The only hook in Glass is a test-mode clock.

## Not covered yet
- Real Macs: capturing the screen, the Mac's own video encoder, and apps that take time to react.
- The card inside Claude Desktop, and on a phone over a real network with lost packets.
- The time Claude takes to think.

## Open questions
- Which number matters most to Trevor? Claude suggests "click until you see it".
- Should a pull request fail when a number gets worse? Not until we know how much these vary.
