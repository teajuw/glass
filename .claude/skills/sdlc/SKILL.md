---
name: sdlc
description: How we build in this repo. Use before planning, designing, writing, fixing, testing, reviewing or releasing any code here, when starting a new feature or idea, and when merging Glass updates or changing our skills, hooks or CI. Routes to our conventions and to the matching play in Anthropic's AI-native SDLC playbook.
---

# How we build

1. Read [conventions.md](conventions.md). Those rules always apply, and they win where the playbook differs.
2. Find your step below. If its play is marked **Using** or **Adapted**, read the play before you start.
3. If the play is **Later** or **No**, don't apply it. [plays.md](plays.md) says why, and what would change that. If that has happened, tell Trevor instead of adopting it yourself.

Read only the plays your step needs, not the whole playbook.

| What you're doing | Play | Status |
| --- | --- | --- |
| Starting an idea or feature | `01-plan-intent.md` | Using |
| Turning an accepted intent into a spec | `02-design-spec.md` | Adapted |
| Planning a change before code | `03-build-plan-mode.md` | Using |
| Deciding whether to work without per-edit approval | `04-build-auto-mode.md` | Adapted |
| Deciding where a decision or document lives | `05-build-source-of-truth.md` | Using |
| Recording a mistake Claude keeps making | `06-build-claude-md.md` | Adapted |
| Writing or changing a skill | `07-build-skills.md` | Using |
| Blocking an action while building | `08-build-hooks.md` | Later |
| Running several sessions at once | `09-build-parallel-sessions.md` | Using |
| Testing, fixing a bug, or saying something is done | `10-test-feedback-loop.md` | Using |
| Testing whether our skills and rules help | `11-test-evals.md` | Later |
| Opening or reviewing a pull request | `12-deploy-pr-review.md` | Adapted |
| Requiring a person's approval before an action | `13-deploy-approval-gates.md` | Later |
| Running Claude inside CI, or deploying | `14-deploy-ci-cd.md` | Later |
| Monitoring that starts work by itself | `15-maintain-closing-the-loop.md` | No |
| Scheduled security scans | `16-maintain-codebase-scans.md` | No |
| Incident response in Slack | `17-maintain-claude-tag.md` | No |

`00-introduction.md` and `18-closing.md` hold the rest of the article.

## Where the plays are

The plays are Anthropic's own words, so they aren't in this public repo. Look in this order:

1. `playbook/` beside this file.
2. `/mnt/project-files/sdlc/playbook/`, in this project's cloud sessions.
3. The [original article](https://claude.com/resources/articles/the-ai-native-sdlc-playbook).

To create `playbook/` from a saved copy of the article, run `python3 .claude/skills/sdlc/split.py "<saved copy>.md"`. Never commit that folder, and never paste its text into a commit, pull request or issue.
