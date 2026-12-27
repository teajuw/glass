#!/usr/bin/env python3
"""Split a saved copy of Anthropic's AI-native SDLC playbook into one file per play.

    python3 .claude/skills/sdlc/split.py "path/to/The AI-native SDLC playbook.md" [output folder]

The text is copied byte for byte. If a heading is missing or out of order (the article
changed), nothing is written.
"""
import sys
from pathlib import Path

# (file name, the line it starts at). A file runs to the start of the next one.
PARTS = [
    ("00-introduction.md", None),
    ("01-plan-intent.md", "**01**"),
    ("02-design-spec.md", "**02**"),
    ("03-build-plan-mode.md", "**03**"),
    ("04-build-auto-mode.md", "### Claude Code on auto mode"),
    ("05-build-source-of-truth.md", "Sidebar"),
    ("06-build-claude-md.md", "### The CLAUDE.md"),
    ("07-build-skills.md", "### Skills as institutional knowledge"),
    ("08-build-hooks.md", "### Hooks as build-time guardrails"),
    ("09-build-parallel-sessions.md", "### Parallel sessions and subagents"),
    ("10-test-feedback-loop.md", "**04**"),
    ("11-test-evals.md", "### Continuous evals in CI"),
    ("12-deploy-pr-review.md", "**05**"),
    ("13-deploy-approval-gates.md", "### Hooks as approval gates"),
    ("14-deploy-ci-cd.md", "### CI/CD integration and deployment"),
    ("15-maintain-closing-the-loop.md", "**06**"),
    ("16-maintain-codebase-scans.md", "### Recurring codebase scans"),
    ("17-maintain-claude-tag.md", "### Claude on call with Claude Tag"),
    ("18-closing.md", "## Closing thoughts"),
]


def split(data):
    lines = data.splitlines(keepends=True)
    stripped = [line.strip() for line in lines]
    starts = [0]
    for _, marker in PARTS[1:]:
        try:
            starts.append(stripped.index(marker.encode(), starts[-1] + 1))
        except ValueError:
            sys.exit(f"Can't find the line {marker!r} in the expected order. Nothing was written.")
    ends = starts[1:] + [len(lines)]
    return {name: b"".join(lines[a:b]) for (name, _), a, b in zip(PARTS, starts, ends)}


def main():
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    out = Path(sys.argv[2]) if len(sys.argv) == 3 else Path(__file__).resolve().parent / "playbook"
    files = split(Path(sys.argv[1]).expanduser().read_bytes())
    out.mkdir(parents=True, exist_ok=True)
    for name, text in files.items():
        (out / name).write_bytes(text)
    print(f"Wrote {len(files)} files to {out}")


if __name__ == "__main__":
    main()
