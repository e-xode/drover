#!/usr/bin/env bash
source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

if [ -n "${DROVER_TEST_SSH_HOST:-}" ]; then
  [ -n "${DROVER_IN_CONTAINER:-}" ] || fail "DROVER_TEST_SSH_HOST is only accepted inside the check container: the test changes an authorized_keys file."
  cd "$ROOT"
  [ -n "${DROVER_ENGINE_DIR:-}" ] || build_engine
  DROVER_TEST_REQUIRED=1 exec cargo test --locked -p drover-core --features bundled-engine --test ssh_integration -- --nocapture
fi

need docker "The integration test starts a throw-away SSH server in a container."
need cargo "Install Rust with rustup (user level)."

IMAGE=drover-test-sshd
CONTAINER="drover-test-sshd-$$"
KEYS="$(mktemp -d)"
chmod 755 "$KEYS"
: > "$KEYS/authorized_keys"
chmod 644 "$KEYS/authorized_keys"

cleanup() {
  docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
  rm -rf "$KEYS"
}
trap cleanup EXIT

docker build -q -t "$IMAGE" "$ROOT/tests/sshd" >/dev/null
docker run -d --name "$CONTAINER" -p 127.0.0.1::22 -v "$KEYS:/keys:ro" "$IMAGE" >/dev/null
PORT="$(docker port "$CONTAINER" 22/tcp | head -1 | sed 's/.*://')"

cd "$ROOT"
[ -n "${DROVER_ENGINE_DIR:-}" ] || build_engine
DROVER_TEST_SSH_HOST=127.0.0.1 DROVER_TEST_SSH_PORT="$PORT" DROVER_TEST_SSH_USER=dev \
  DROVER_TEST_AUTHORIZED_KEYS="$KEYS/authorized_keys" DROVER_TEST_REQUIRED=1 \
  cargo test --locked -p drover-core --features bundled-engine --test ssh_integration -- --nocapture
