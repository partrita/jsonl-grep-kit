#!/usr/bin/env bash
# Regenerate the committed example reports from examples/agent_trace.jsonl.
# Used by CI to dogfood the CLI: after running, `git diff --exit-code -- examples/` must be clean.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -n "${JSONL_GREP_KIT_BIN:-}" ]; then
  BIN="$JSONL_GREP_KIT_BIN"
elif [ -x "./target/release/jsonl-grep-kit" ]; then
  BIN="./target/release/jsonl-grep-kit"
elif [ -x "./target/x86_64-unknown-linux-musl/release/jsonl-grep-kit" ]; then
  BIN="./target/x86_64-unknown-linux-musl/release/jsonl-grep-kit"
elif command -v cargo >/dev/null 2>&1; then
  cargo build --release --quiet
  BIN="./target/release/jsonl-grep-kit"
else
  echo "::error::no jsonl-grep-kit binary found — set JSONL_GREP_KIT_BIN or run 'cargo build --release'" >&2
  exit 1
fi

# shellcheck disable=SC2086
run() {
  $BIN "$@"
}

run summary examples/agent_trace.jsonl --format text --output examples/summary.txt
run summary examples/agent_trace.jsonl --format markdown --output examples/summary.md
run summary examples/agent_trace.jsonl --format json --output examples/summary.json
run filter examples/agent_trace.jsonl --errors --format text --output examples/errors.txt
run filter examples/agent_trace.jsonl --min-ms 5000 --format text --output examples/slow.txt

# Malformed lines: --skip-bad is silent and exits 0; the default reports each bad line and exits 1.
run filter examples/bad_lines.jsonl --skip-bad --format text
echo
if "$BIN" filter examples/bad_lines.jsonl --format text >/dev/null 2>&1; then
  echo "::error::expected exit 1 when malformed lines are present without --skip-bad" >&2
  exit 1
fi

echo "examples regenerated: summary.txt summary.md summary.json errors.txt slow.txt"
