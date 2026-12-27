# Result: pass

2026-12-25. **Glass's own viewer runs on an iPhone, and feels about as quick as Safari.** We don't need to write a new one.

Tested on an iPhone 17 (iOS 27.3) showing a real MacBook's screen, on shared Wi-Fi over Tailscale.

| What had to be true | What happened |
| --- | --- |
| The picture comes through Glass's shared viewer | Yes. About 20 changed platform-switch lines in three shared files, plus `crates/glass-ios` |
| Live for five minutes, and back by itself after a lock | 5 min 31 s without a break. Two locks, picture back about half a second after the app reopened |
| At least as quick as Safari, side by side | Trevor: "about the same but hard to tell for sure". Tied on delay at the same picture size; sideways the app was 2 ms behind, with a larger picture |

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

## Sideways

Trevor: Safari's layout sideways "is janked". Screenshots of both show why, and that it doesn't carry over to the app:

- **Safari:** its address and tab bars take about the top quarter. The call screen's panel (pull request 1, running on that laptop) takes the right 45%. The Mac's screen gets what's left, with its bottom edge cut off.
- **The app:** the Mac's screen fills the full height, with black at both sides because the phone is wider. The numbers covered the picture's top left corner, so they now stack in the black part.

The app read 21 frames a second in that screenshot. The likely cause is that it had only just connected. The laptop's log shows Glass starting the app at 4 Mbps, a rate at which it sends at most 30 frames a second, and reaching 30 Mbps about two seconds later. The app was only on for 8 seconds then. Safari was still connected too, but the bitrate climbed all the same. The log has no measured frame rate, so this isn't confirmed.

After the fixes from the review, the app was built for iPhone and tried in the simulator only: it goes live, reopens the last computer at launch, stays closed after Close, and explains a wrong address. The stacked numbers fit beside a 16:10 screen, and still cover the edge of a 16:9 one.

## Different from the plan

- The plan compared both on the bench's moving picture, with `ios/compare.mjs`. Safari can't open the fake computer over plain http, so both watched a real Mac instead, and the table keeps only moments at 30 frames a second or more. `compare.mjs` alone doesn't reproduce it.
- `scripts/test.sh rust` wasn't run. `cargo test` without `glass-gst` was, on Linux: 502 passed and 1 failed for lack of IPv6 there, as it does without these changes.
- The Mac host and the Android crate were type-checked, not built into apps.

## Still missing

- Links protected by a passkey: the app has no Face ID prompt yet, so it refuses them.

- Links from anywhere: WebRTC doesn't compile for iPhone, because of its `nix` package.
- Touch, sound, mic, Claude chat and approvals, left out on purpose.
- With a free Apple account the app stops opening after 7 days.
