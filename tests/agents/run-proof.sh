#!/usr/bin/env bash
set -euo pipefail

WORK="${RUNNER_TEMP:?}/agents-proof"
PREFIXES="$WORK/npm"
mkdir -p "$PREFIXES"

echo "== Build the engine"
cargo build --locked -p drover-engine
ENGINE="$(pwd)/target/debug/drover-engine"

install() {
  echo "== Install $2"
  npm install --global --prefix "$PREFIXES/$1" --no-fund --no-audit --loglevel=error "$2"
}

install claude @anthropic-ai/claude-code@2.1.358
install opencode @opencode/cli@2.6.7
install codex @openai/codex@0.180.0
install qwen @qwen-code/qwen-code@0.33.1
install copilot @github/copilot@1.0.129

echo "== $(uname -sr), node $(node --version)"
PROOF_ENGINE="$ENGINE" PROOF_WORK="$WORK" PROOF_PREFIXES="$PREFIXES" node tests/agents/proof.mjs

echo "== Cost of twenty reports outside a tab, then with a token no tab has (debug build)"
time (for _ in $(seq 20); do "$ENGINE" report working; done)
time (for _ in $(seq 20); do DROVER_TAB=0-0-0 "$ENGINE" report working; done)
