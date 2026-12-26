#!/bin/sh
# Tests the conversation with Claude, and when it's done listening, on this computer: no phone or simulator needed.
set -eu
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
swiftc -swift-version 5 -o "$out/tests" MacScreen/Conversation.swift MacScreen/Listening.swift MacScreen/Display.swift tests/main.swift
"$out/tests"
