# Plan: talk to Claude in the iPhone app

Status: approved by Trevor, 2026-12-25. From [intent.md](intent.md).

Nothing on the Mac should need to change: Glass's Claude chat already travels over the connection the test app uses. That was read in the code; step 1 proves it.

## What it does

**Upright, for talking and typing**

- A text bar with one round button: mic, send while there's text, or stop while Claude works.
- Claude's latest short reply shows above the bar.
- When Claude asks something, No / Unclear / Yes replace the bar. If Claude offers its own choices, those show instead.
- No and Unclear act at once. The bar then asks "Why?", which can be skipped.

**Sideways, for watching**

- The full picture and one button, in a corner. It drags to any corner or the bottom middle.
- Approvals pop out beside the button, without the "Why?".

**Both ways**

- The screen edge glows for listening, working or needing you. A marker and line show where Claude last pointed.
- Upright, a small button switches between the Mac's displays when it has more than one. Added after the first real try, where the wrong one showed.
- Tap the mic to talk. It sends on a second tap, or once it's quiet: 2.5 seconds, or 6 when the sentence sounds unfinished. Speech is turned into text on the phone.
- Stop ends Claude's turn and blocks its mouse and keyboard until the next message.

## Different from the mockup

- Upright, the Mac fills about a third of the phone's height. The mockup showed one window reshaped to fit.
- Holding the button does nothing yet.

## Choices

- Claude asks first by default, with a switch to Auto on the opening screen. What "asks first" covers has since become narrower: [ask only before what can't be undone](../ask-only-when-it-matters/intent.md).
- Unclear means "not yet": Glass only knows yes and no, so the app sends no with a note asking Claude to explain and ask again.
- Answers and reasons are saved on the phone, for evals later. The Mac can keep its own copy, off unless turned on.
- Yes always needs a tap. A misheard word can't approve anything.

## Order of work

1. **Connect.** Send one message from the app and get Claude's reply. If this needs a change on the Mac, stop and tell Trevor.
2. **Upright:** text bar, replies, approvals, stop.
3. **Voice.**
4. **Sideways:** the one button, glow and marker.
5. **A real phone with a real Mac.**

## Files

- `crates/glass-ios/src/c_api.rs`, `include/glass.h`: add "send a message" and "read messages".
- `ios/MacScreen/`: new files for the conversation, text bar, button, approvals and speech, with small changes to `ContentView.swift`, `ScreenSession.swift` and `ScreenView.swift`.
- Pattern reused: `crates/glass-host/src/app/remote_chats.rs`, Glass's own Mac version of this chat.
- No edits to Glass's shared files. The app needs iOS 26 or newer, for Apple's on-device speech recognition.

## Risks

- **Approvals aren't a guarantee.** In Auto, Claude decides what's risky enough to ask about. An enforced check before sending, buying or deleting should come before real use.
- **Voice is untested on a phone.** If Apple's newer speech model isn't available, the app uses its older one.
- **Restarting Glass on the Mac forgets the conversation.** The app says so and starts a new one.
- **The free Apple install lasts 7 days.**

## Proof

- Automatic tests for the conversation: replies, all three answers, stop and reconnecting.
- The simulator against `glass --test` and `tests/e2e/fixtures/fake-claude.mjs`, with screenshots both ways. `scripts/test.sh rust` still passes.
- A real iPhone with a harmless task: ask by voice, answer No, Unclear and Yes once each, stop it midway, then lock and unlock.
- The live picture is no slower than the test app's.
