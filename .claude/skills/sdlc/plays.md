# Which plays we use, and why

The playbook is written for company teams. We take what helps one person working with Claude, and leave what exists to coordinate many people. Update this file whenever a choice changes.

First version: 2026-12-25, proposed by Claude. Merging it means Trevor agrees.

## Using

| Play | Why | What we do |
| --- | --- | --- |
| 01 Capture as intent.md | Ideas arrive quickly by chat and get lost or misread. | One short file per feature. Trevor is both the originator and the product owner. |
| 03 Plan mode | Changing a plan is cheaper than changing finished code. | Needed for anything bigger than a fix. |
| 05 Source of truth | Decisions are spread across chat, notes and pull requests. | This repo is the record for intent, spec and plan. Chat and notes link to it. |
| 07 Skills | Repeated jobs should run the same way each time. | This skill first. Next is merging Glass updates, once we've done it by hand. |
| 09 Parallel sessions | Trevor already runs several threads at once. | Each works on its own branch. Work that touches the same files stays in one session. |
| 10 Feedback loop | Trevor can't check every line, so Claude has to prove its work. | Conventions 3 and 4. |

## Adapted

| Play | What we changed | Why |
| --- | --- | --- |
| 02 Requirements and design | Write `spec.md` only for large features. No policy owners to consult. | A second document for a small change is paperwork. |
| 04 Auto mode | Only after the plan is approved, and only for code that tests cover. | The playbook ties auto mode to guardrails we don't all have yet. |
| 06 The CLAUDE.md | `conventions.md` does this job, including the "same mistake twice" rule. | Trevor chose one skill as the way in. If sessions miss the skill, add a short `CLAUDE.md` that points here. |
| 12 AI in the PR review loop | A fresh Claude session reviews instead of the managed service. No `REVIEW.md` yet. | One reviewer and few pull requests. Add `REVIEW.md` if reviews get noisy or miss things. |

## Later

| Play | Start when |
| --- | --- |
| 08 Hooks as build-time guardrails | A convention gets broken. The first would block edits to the test during a bug fix. |
| 11 Continuous evals in CI | We have about 20 real tasks to test with, and Trevor agrees to the cost. These test our setup; evals of the app's own agent are separate. |
| 13 Hooks as approval gates | We release builds, or Claude can reach something it shouldn't act on alone. The app's own approval step is a product feature and is separate. |
| 14 CI/CD integration | Tests run automatically on our pull requests, and we ship builds. |

The managed settings example in play 13 is for a company controlling many computers. We don't plan to use it.

## No

| Play | Why |
| --- | --- |
| 15 Closing the loop | There's no live service or steady metric to watch. Revisit when other people use the app. |
| 16 Recurring codebase scans | The playbook says Claude Security is for Claude Enterprise organizations. A security pass in each review covers us for now. |
| 17 Claude Tag | It answers incidents in a team's Slack. We have neither. |
