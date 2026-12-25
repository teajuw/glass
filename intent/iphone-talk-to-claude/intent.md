# Intent: talk to Claude in the iPhone app

Author: Trevor, drafted by Claude. Status: accepted with the plan, 2026-12-25.

## Problem

The test app shows the Mac live and matches Safari's speed, but it only lets you watch. Talking to Claude is meant to be the main thing, and today that needs Glass's web page, which is cramped on a phone.

## Proposed outcome

From the iPhone app you can talk or type to Claude, see it work on the Mac, answer its questions with No, Unclear or Yes, and stop it at any time.

- Upright is for talking and typing: a text bar with a voice button, and approvals in the bar's place.
- Sideways is for watching: the full picture and one button.
- Almost nothing else on the screen, and no instructions on it.

## Not in this version

Taking the mouse, switching windows, sound, spoken replies, alerts while the phone is locked, links from anywhere, and zooms, crops, pans and jump cuts. The picture and Claude's marker move as one layer, to leave room for those last ones.

## Constraints

- Glass on the Mac stays as it is, and Claude runs on the person's own subscription there.
- Glass updates stay easy to merge.
- No spending: a free Apple account, reinstalled every 7 days.
- This repo is public, so no machine names, addresses or keys in the code.

## Open questions

- Should Claude ask before every action, or only risky ones? It starts with asking, and the first real try decides.
- What does holding the button do?
