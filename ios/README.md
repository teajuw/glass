# Mac Screen: talk to Claude on your Mac, from an iPhone

Shows a computer running Glass, live, and talks to Claude there: type or speak, answer its
questions with No, Unclear or Yes, and stop it. Why and how: `intent/iphone-live-screen/` (the
picture) and `intent/iphone-talk-to-claude/`.

SwiftUI on top; underneath, the same viewer as the Mac, Windows and Android apps
(`crates/glass-host/src/viewer`), compiled into a static library by `crates/glass-ios`.
Video goes from the network to VideoToolbox to an `AVSampleBufferDisplayLayer`.

Needs Xcode with iOS support, and Rust. iOS 26 or newer. The simulator needs a Mac with Apple
silicon.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
open ios/MacScreen.xcodeproj       # pick your phone, then Run
```

**On your own phone:** copy `ios/Local.xcconfig.example` to `ios/Local.xcconfig` (git ignores
it) and put your team's ID and an app ID
of your own there. A free Apple account works, but the app stops opening after
7 days and has to be installed again.

**Against a fake computer, with a stand-in for Claude:** give it a settings folder of its own.
Without one it shares the real Glass's, and that Mac's `glass` commands lose the real one until
it restarts.

```sh
export GLASS_CONFIG_DIR=/tmp/fake-glass
export GLASS_CLAUDE_PATH="$PWD/tests/e2e/fixtures/fake-claude.mjs"
glass --test --http-port 21777 --wt-port 21778 --log-dir /tmp/fake-glass/logs
```

In the simulator open `127.0.0.1:21777/#t=<token>`; `glass token`, with the same
`GLASS_CONFIG_DIR`, prints the token.

**Tests:** `ios/tests/run.sh` for the conversation, on the Mac itself. With that fake computer
running, the whole app in the simulator:

```sh
TEST_RUNNER_GLASS='127.0.0.1:21777/#t=<token>' xcodebuild test -project ios/MacScreen.xcodeproj \
  -scheme MacScreenUITests -destination 'platform=iOS Simulator,name=iPhone 17 Pro'
```

Launch with `-stats YES` to see the delay and frames a second. Answers to Claude's questions
are kept in the app's private folder on the phone, in `answers.jsonl`. The Mac can keep its own
(`crates/glass-host/src/chats/answers.rs`), off unless turned on.

An address can carry a token (`mac:8080/#t=…`). The viewer remembers the token in the app's
private folder; the app keeps only the address.

**Compared with Safari:** see the top of `compare.mjs`.

| Where | What |
|---|---|
| `MacScreen/ContentView.swift` | The opening screen, and the picture with what goes under or over it |
| `MacScreen/Conversation.swift` | The conversation, from Glass's messages. No screen, no connection |
| `MacScreen/Claude.swift` | What's being typed, said and answered |
| `MacScreen/Controls.swift` | The button, the bar, approvals, the edge glow |
| `MacScreen/SpeechInput.swift` | Speech to text, on the phone |
| `MacScreen/Display.swift` | The computer's displays, by name |
| `MacScreen/Listening.swift` | Telling when someone is done talking |
| `MacScreen/ScreenSession.swift` | A connection, on a thread of its own |
| `MacScreen/ScreenView.swift` | Putting pictures on the screen |
| `../crates/glass-ios/include/glass.h` ↔ `src/c_api.rs` | The border between Swift and Rust |

Not here: using the mouse, sound, links from anywhere (WebRTC).
