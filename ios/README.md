# Mac Screen: Glass's viewer on an iPhone (a test)

One screen that shows a computer running Glass, live and view only. It exists to answer
whether Glass's shared native viewer can run on an iPhone: see
`intent/iphone-live-screen/`.

SwiftUI on top; underneath, the same viewer as the Mac, Windows and Android apps
(`crates/glass-host/src/viewer`), compiled into a static library by `crates/glass-ios`.
Video goes from the network to VideoToolbox to an `AVSampleBufferDisplayLayer`.

Needs Xcode with iOS support, and Rust. iOS 17 or newer. The simulator needs a Mac with Apple
silicon.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
open ios/MacScreen.xcodeproj       # pick your phone, then Run
```

**On your own phone:** copy `ios/Local.xcconfig.example` to `ios/Local.xcconfig` (git ignores
it) and put your team's ID and an app ID
of your own there. A free Apple account works, but the app stops opening after
7 days and has to be installed again.

**Against a fake computer:** give it a settings folder of its own. Without one it shares the
real Glass's, and that Mac's `glass` commands lose the real one until it restarts.

```sh
export GLASS_CONFIG_DIR=/tmp/fake-glass
glass --test --http-port 21777 --wt-port 21778 --log-dir /tmp/fake-glass/logs
```

In the simulator open `127.0.0.1:21777/#t=<token>`; `glass token`, with the same
`GLASS_CONFIG_DIR`, prints the token.

An address can carry a token (`mac:8080/#t=…`). The viewer remembers the token in the app's
private folder; the app keeps only the address.

**Compared with Safari:** see the top of `compare.mjs`.

| Where | What |
|---|---|
| `MacScreen/ContentView.swift` | The one screen: address, picture, numbers |
| `MacScreen/ScreenSession.swift` | A connection, on a thread of its own |
| `MacScreen/ScreenView.swift` | Putting pictures on the screen |
| `../crates/glass-ios/include/glass.h` ↔ `src/c_api.rs` | The border between Swift and Rust |

Not here: touch, sound, links from anywhere (WebRTC), Claude.
