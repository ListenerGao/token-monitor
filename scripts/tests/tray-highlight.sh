#!/bin/bash
# Run from a logged-in macOS desktop. Each case operates its own native status item.
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p .tmp
fixture=$(mktemp -d "$PWD/.tmp/tray-highlight-test.XXXXXX")
trap 'rm -rf "$fixture"' EXIT
target="$PWD/.tmp/tray-highlight-test-build"

clang -fobjc-arc -c scripts/tests/tray-highlight.m -o "$fixture/check.o"
cargo rustc --locked -p token-monitor-app --target-dir "$target" -- -C "link-arg=$fixture/check.o"
for scenario in healthy storage-unavailable; do
    mkdir "$fixture/$scenario"
    if [[ "$scenario" == storage-unavailable ]]; then
        touch "$fixture/$scenario/.token-monitor"
    fi
    (cd "$fixture/$scenario" && env -u HOME -u CODEX_HOME PATH=/usr/bin:/bin "$target/debug/token-monitor-app")
done
