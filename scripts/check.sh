#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

part="${1:-all}"
case "$part" in
  all|front|core|engine) ;;
  *) fail "usage: scripts/check.sh [front|core|engine]" ;;
esac
if [ "$part" != front ]; then
  run_in_container_without_cargo check
fi
take_build_lock "$@"

cd "$ROOT"

check_front() {
  say "Front end: lint, unit tests, build"
  npm run validate

  say "Versions agree"
  node scripts/check-version.mjs
}

check_core() {
  say "Third-party notices are up to date"
  node scripts/third-party-notices.mjs --check

  say "Rust: format, lint, unit tests"
  require_locked
  cargo fmt --all -- --check
  build_engine
  if pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
    cargo clippy --locked --workspace --all-targets -- -D warnings
    cargo clippy --locked -p drover --all-targets --features bundled-engine -- -D warnings
  else
    echo "webkit2gtk-4.1 not installed: the Tauri shell is not compiled here, only the core crate."
    cargo clippy --locked -p drover-core --all-targets --features keyring-store -- -D warnings
    cargo clippy --locked -p drover-core --all-targets --features keyring-store,bundled-engine -- -D warnings
    cargo clippy --locked -p drover-engine --all-targets -- -D warnings
  fi
  cargo test --locked -p drover-core --features keyring-store --lib
  cargo test --locked -p drover-core --features keyring-store,bundled-engine --lib engine_bundle
  cargo test --locked -p drover-voice
  cargo test --locked -p drover-apple

  say "SSH integration test"
  "$ROOT/scripts/test-ssh.sh"
}

check_engine() {
  say "Rust: the session engine's tests"
  cargo test --locked -p drover-engine -- --nocapture --test-threads=1
}

case "$part" in
  front) check_front ;;
  core) check_core ;;
  engine) check_engine ;;
  all)
    check_front
    check_core
    check_engine
    ;;
esac
