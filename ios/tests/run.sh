#!/bin/sh
# Tests the conversation with Claude on this computer: no phone or simulator needed.
set -eu
cd "$(dirname "$0")/.."
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
swiftc -swift-version 5 -o "$out/tests" MacScreen/Conversation.swift tests/main.swift
"$out/tests"
