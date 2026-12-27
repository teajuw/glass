# Plan: the Mac's live screen in a native iPhone app

Status: approved by Trevor, 2026-12-25. From [intent.md](intent.md).

## Context

The intent is a bare, view-only iPhone app that shows the Mac's screen through Glass's own viewer and feels at least as quick as Safari.

In a scratch copy, Glass's viewer passed the compiler's checks for iPhone with about 20 changed lines in three shared files. That shows the code fits. It doesn't show that it links, runs or is fast, because that needs a Mac and a phone.

## What it is

One screen: a box to type the Mac's address once, then the live picture, with delay and frames per second in a corner. Nothing else.

## Files

New, in our own folders:

- `crates/glass-ios/`: a thin layer that lets the app start a session, read its status and take the newest picture. It follows `crates/glass-android`, which already reuses the shared viewer.
- `crates/glass-ios/src/rtc_off.rs`: a stand-in for WebRTC (see Risks).
- `ios/`: a small SwiftUI app, its Xcode project, and a script that builds the Rust part.

Small changes to Glass's files:

- `crates/glass-host/src/viewer/mod.rs`, `net.rs`, `decode.rs`: add iPhone to the existing per-platform switches. The Mac's video decoder is reused.
- `Cargo.toml` and `Cargo.lock`: list the new crate.

## Order of work

1. **Rust side.** Add the crate and the switches. Check that Glass's existing tests still pass.
2. **Build for iPhone on a Mac.** The Mac mini once Xcode is on it, or the laptop. This is the first real answer, because it links against Apple's tools.
3. **Simulator with a fake screen.** Connect the app to `glass --test`, which draws a made-up display and never touches the real one. Get the picture showing through Apple's low-delay video layer (`AVSampleBufferDisplayLayer`).
4. **A real iPhone with a real Mac.** Add the delay and frame counter, 120 Hz where the phone has it, and reconnecting after the phone is unlocked.
5. **Compare with Safari**, then write up the result as pass or fail.

If step 2 or 3 is blocked by something that would mean rewriting the shared viewer, stop and bring it to Trevor. Don't switch to web video inside an app without asking.

## Risks

- **Speed is the riskiest part.** The picture could arrive fast and still be shown late. If it's slower than Safari, try drawing it directly with Metal before calling it a fail.
- **Links from anywhere won't work in this test.** The WebRTC library Glass uses for them pulls in a package (`nix`) that doesn't compile for iPhone. Tailscale and Wi-Fi don't use it, so it's left out and fixed later.
- **iPhone pauses apps in the background.** The test reconnects on return. It doesn't stay live while locked.
- **Glass updates could clash** with the three shared files. The changes are kept to the platform switches.

## Proof

- **Nothing broke:** `scripts/test.sh rust` passes, and the Mac app still builds. Android gets its own build check, because its code shares those files.
- **It works:** a simulator screenshot against the fake screen, then five minutes live on the iPhone over Wi-Fi, including a lock and unlock.
- **It's as quick as Safari:** same phone, same Wi-Fi, same moving test picture, one after the other, with the moving picture from Glass's `bench/` tools (`ios/compare.mjs`). The app's typical delay must be no worse than Safari's. Then Trevor tries both on the real Mac, and that feel has the final say.

Changed while building: the delay comes from each viewer's own numbers, which both count from the same capture time on the Mac. Reading the marker in the app would have needed more changes in the shared viewer. Neither number includes the last step, from the app or browser to the glass of the phone, so the side-by-side try matters.
