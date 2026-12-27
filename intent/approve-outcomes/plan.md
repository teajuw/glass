# Plan: approve what's meant to happen

1. `computer.rs` keeps, for each agent, when it last looked or acted, and when a person last used the computer. `may_act` refuses a step planned before that. It's the one place every acting step passes, so a batch stops in the middle, and separate calls are held to the same.
2. `glass mcp` says with each action which agent it is, and whether it's the first of its call or inside a batch. Looking inside a batch doesn't count: Claude sees it only at the end. An older `glass mcp` says nothing and works as before.
3. A call that starts by opening something needs no look, since it doesn't go by the old screen. After Done it does.
4. For a step the person said yes to, `gate.rs` compares the screen with what they saw instead. Clicking Allow on the Mac itself is using it too, and mustn't send Claude round in circles.
5. Glass's own chats ask before the tool call, where that comparison isn't made. For them only the rest of a batch is dropped, and Done holds for them too.
6. `elements::version` reads the fields and amounts of the window in front, without a model. `gate.rs` puts them in the question and compares them before the step runs.
7. Done is an order of its own (`card.rs`), which only answers a request for help.

8. Connector tools (Gmail and other MCP servers in Glass's Claude chats) don't touch the screen, so 6 never sees them. `chats/connectors.rs` gives Claude Code ask rules for tools whose names say they send, buy or delete. Those come before "Auto" and a saved "always allow". The question lists everything the tool was given, the whole text included. Full access still never asks.

## Proof

- Unit tests in `computer.rs`, `gate.rs` and `elements.rs`.
- `tests/e2e/judge-agents.spec.mjs`: taking over in the middle of a list, Your turn, Done on a question that needs a yes, and a version that changes.
- `claude-card/test/look.mjs` and `far.mjs`: the card, from "Your turn" to Done.
- Not yet: on a real Mac, how well Mail, Messages, Gmail and a shop's checkout say what's in their fields, and whether Claude goes on well after it's told to look.
- Connectors: unit tests in `connectors.rs`, `tests/e2e/chats.spec.mjs`, and the real Claude Code with a stand-in for its API.
