# Result: pass

2026-12-25. **Glass's own viewer runs on an iPhone, and feels about as quick as Safari.** We don't need to write a new one.

Tested on an iPhone 17 (iOS 27.3) showing a real MacBook's screen, on shared Wi-Fi over Tailscale.

| What had to be true | What happened |
| --- | --- |
| The picture comes through Glass's shared viewer | Yes. About 20 changed platform-switch lines in three shared files, plus `crates/glass-ios` |
| Live for five minutes, and back by itself after a lock | 5 min 31 s without a break. Two locks, picture back about half a second after the app reopened |
| At least as quick as Safari, side by side | Trevor: "about the same but hard to tell for sure". Tied on the numbers below |

## Delay and smoothness

Only moments with a moving picture (30 or more frames a second).

| | Time | Picture | Typical delay | Frames a second | Round trip |
| --- | --- | --- | --- | --- | --- |
| App, light motion | 125 s | 1280×800 | 14 ms | 44 | 11 ms |
| Safari, light motion | 165 s | 1280×800 | 14 ms | 36 | 12 ms |
| App, drone video | 22 s | 1280×800 | 20 ms | 57 | 14 ms |
| Safari, drone video | 90 s | 1280×800 | 20 ms | 57, then 34 to 44 | 13 ms |
| App, drone video, sideways | 283 s | 2048×1280 | 24 ms | 57 | 15 ms |
| Safari, drone video, sideways | 65 s | 1280×800 | 22 ms | 35 | 13 ms |

## What these numbers can't say

- The app's delay stops when a picture is decoded, Safari's when it's drawn. The app could be a few milliseconds behind on the actual screen.
- The two didn't watch the same part of the video, and the app's 1280×800 drone row is only 22 seconds. The lead in frames a second is a good sign, not proof.
- On slow Wi-Fi (round trips of 23 to 60 ms) the app's delay rose to 35 to 52 ms. Safari never had Wi-Fi that slow in these runs.

## Still missing

- Links from anywhere: WebRTC doesn't compile for iPhone, because of its `nix` package.
- Touch, sound, mic, Claude chat and approvals, left out on purpose.
- With a free Apple account the app stops opening after 7 days.
