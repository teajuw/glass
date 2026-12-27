# Speed of the live card

```sh
cargo build --release -p glass-host && (cd claude-card && npm ci)
node bench/card.mjs                              # about 40 s; compares with the last saved run
node bench/card.mjs --save "what changed"        # also adds the run to card-history.jsonl
node bench/card.mjs --repo ../glass-before       # another checkout, with its own build
```

It plays the real card and its server in Chromium against `glass --test`, whose screen is drawn (a sheet and some writing over a soft picture, scrolling, 1280x800, 60 a second). `--page shot.png` shows a picture of your own instead, 1280x800. A line in between adds delay and a speed limit: `home` is 10 ms there and back at 100 Mbps, `away` is 80 ms at 10 Mbps.

| Number | What it times |
| --- | --- |
| Opening | From Claude's call to show the Mac, until the first picture. Middle of 5. |
| Click until you see it | From pressing, just after moving there, until the card draws the first picture made after the Mac got the click. Middle of 15. An app's own time to react isn't in it. |
| Click until the Mac has it | The first half of that. |
| Screen delay | From the Mac drawing something until the card has drawn it. |
| Pictures a second, longest freeze | Over 6 s of watching. |
| Stop | From pressing Stop until the card says it's stopped. One try. |
| Claude takes a look, Claude clicks | Glass's `screenshot` and `click` tools through the card's server, with a pretend judge that says go at once. Middle of 5. The run fails if the picture Claude gets can't be unpacked whole. |

**Comparing.** Numbers only compare on the same machine, so it looks for the last saved run on the same kind. Cloud machines of one kind still differ a little: for a small gain, run the old and new checkouts one after the other. Better or worse is only said past 15% and a few ms, about what repeated runs differ by.

**Not in these numbers:** real screen capture, the Mac's video encoder, Claude Desktop, a phone, lost packets, the last step from the card's drawing to the glass of the display (up to 17 ms on a 60 Hz screen), and Claude's thinking. The time of reading each picture's marker is in all of them.
