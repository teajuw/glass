# Our conventions

One person, Trevor, works with Claude on a fork of Glass. These rules fit the playbook to that.

## 1. Write down what we want first
Anything bigger than a fix starts with `intent/<feature>/intent.md`: the problem, the result we want, limits and open questions. Half a page is enough. Trevor accepts it before design starts. This repo is public, so leave out private details such as machine names, addresses and accounts.

## 2. Agree on a plan before code
For the same changes, commit `plan.md` beside the intent: files that change, order of work, risks, and how we'll prove it works. Trevor approves it first. If the work departs from the plan, update the plan in the same commit. Small fixes skip this.

## 3. Prove it works
Before saying something is done, run the tests that cover it and show the output:

- `scripts/test.sh js` for JavaScript unit tests
- `scripts/test.sh e2e` for browser tests, which use a fake screen and never touch the real one
- `scripts/test.sh rust` for Rust tests
- `scripts/test.sh` for everything

Screen changes also need a screenshot. Mic, touch and video changes also need a try on a real phone. If a check wasn't run, say so.

## 4. Start a bug fix with a failing test
Write a test that shows the bug, see it fail for the right reason, and commit it. Then fix the code without editing that test. If a bug can't be tested automatically, say why and describe how it was checked.

## 5. Keep Glass updates easy to merge
Put our code in its own files, with only small hooks into Glass's files. Don't reformat, rename or tidy Glass code we don't need to change.

Ours alone: `ios/`, `crates/glass-ios/`, `intent/`, `.claude/`, `claude-card/`, `bench/live-view-card/`, `bench/card.mjs`, `bench/card.md`, `bench/card-history.jsonl`, `card.rs`, `phone.rs`, `phone.html` (built from `claude-card/`), `awake.rs` and `gate.rs` in `crates/glass-host/src/`, and `apps.rs`, `judge.rs`, `answers.rs` and `connectors.rs` in `crates/glass-host/src/chats/`. Everything else is Glass's. To see each hook we have in it, and so where an update can clash:

`git diff --diff-filter=M --stat <Glass's version> HEAD`

## 6. Only Trevor merges
Work arrives as a draft pull request. A fresh Claude session, not the one that wrote the code, reviews it for bugs, security, and a match with the intent and plan. Never push to `main`.

## 7. The same mistake twice becomes a rule
Add it under "Mistakes to avoid" below, in the pull request that fixes it. Remove rules that no longer help. Keep this file under a page.

## Rules that must never be broken
Text like this is advice that Claude can miss. A rule that must always hold also needs a hook or a GitHub setting.

## Mistakes to avoid
None yet.
