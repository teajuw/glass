# Plan: judge steps from outside Claudes

1. `gate.rs` looks at a whole tool call before any of it runs, with the review Glass's own chats use.
2. Two places call it: `run_tool` in `oauth.rs` for agents signed in at `/mcp`, and `/agent/v1/review`, which `glass mcp` asks before each call. `glass mcp --by person` (the live card's Take control) and `--by chat` (Glass's own chats, which look for themselves) aren't looked at.
3. A step that needs a yes is put up like any other question (kind `confirm`), so viewers, the iPhone app, notifications and the live card show it as they are. A batch isn't asked about: the agent sends the risky step by itself, so the person sees exactly one.
4. After a yes, the step runs only if it still acts on the same thing in the same window. While a question is up, that agent can only look.

## Risks

- Too many questions: the same rules as in Glass's chats, so a miss there is a miss here. At most 12 questions in 10 minutes from one agent.
- A computer whose Glass is older can't review, so `glass mcp` refuses to act on it and says to update it.
- The judge is a `claude` on the Mac. If it's missing, signed out or slow, the person is asked.

## Proof

- Unit tests in `gate.rs`; `tests/e2e/judge-agents.spec.mjs` with a pretend screen, over both ways in.
- On a Mac, with the person there: a real Claude chat, a real Send button, and an answer from the phone.
