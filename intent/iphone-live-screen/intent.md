# Intent: the Mac's live screen in a native iPhone app

Author: Trevor, drafted by Claude. Status: draft, waiting for Trevor's yes.

## Problem

We want a native iPhone app for watching and steering Claude on a Mac. Today the phone uses Glass in Safari, which works well but feels a bit clunky. Glass has a native viewer that its Mac, Windows and Android apps share, but nobody has run it on an iPhone. Until we know it can, planning the rest of the app is guesswork.

## Proposed outcome

A bare test app on Trevor's iPhone that opens and shows the Mac's screen, live. It answers one question: **can Glass's own viewer run on an iPhone, or would we have to write a new one?**

It passes if:

1. The picture comes through Glass's shared viewer code, not a web page inside the app.
2. It stays live for five minutes on Wi-Fi, and comes back by itself after the phone is locked and unlocked.
3. It shows its delay and frames per second on screen, and feels at least as quick as Safari side by side.

A "no" is also a useful result, if it says what blocked us and what the next best route is.

## Not in this test

Touch control, sound, mic, Claude chat, approvals, sign-in screens, visual design, and the App Store. Those come after a pass.

## Affected users and systems

Trevor's iPhone and one Mac. The Mac mini is the likely build machine once Xcode is on it, with the laptop as the fallback. Glass on the Mac stays as it is. New code goes in its own folder, with small hooks in the shared viewer.

## Constraints

- Glass's Mac, Windows and Android apps keep building and working.
- Glass updates stay easy to merge.
- No spending: a free Apple account can put the app on one phone, but it has to be reinstalled every 7 days.
- This repo is public, so no machine names, addresses or keys in the code.

## Open questions

1. Is "at least as quick as Safari" the right bar, or is any live picture enough for a first test?
2. If the shared viewer won't run after a fair try, do we stop and talk? Suggestion: yes, before falling back to web video inside an app.
