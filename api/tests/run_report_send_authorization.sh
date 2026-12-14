#!/usr/bin/env bash
# Run the report-send authorization tests.
#
# The product posts to https://api.github.com. This wrapper gives the test
# process a network namespace where that name is loopback, so the tests can
# observe the request the server actually sends. The test refuses to run if
# the name is not loopback.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if ! pkg-config --exists openssl 2>/dev/null \
  || ! pkg-config --exists wayland-client 2>/dev/null \
  || ! pkg-config --exists libudev 2>/dev/null \
  || ! pkg-config --exists freetype2 2>/dev/null \
  || ! command -v ip >/dev/null 2>&1 && ! test -x /usr/sbin/ip; then
  sudo apt-get update -qq
  sudo apt-get install -y -qq pkg-config libssl-dev libwayland-dev libudev-dev libfreetype-dev iproute2
fi

# The API crate resolves dependencies that need the toolchain CI uses.
if ! rustup toolchain list | grep -q '^1.95.0'; then
  rustup toolchain install 1.95.0 --profile minimal
fi
CARGO="cargo +1.95.0"

$CARGO test --test report_send_authorization --no-run

HOSTS="$(mktemp)"
trap 'rm -f "$HOSTS"' EXIT
if [[ -f /etc/hosts ]]; then
  grep -v '[[:space:]]api\.github\.com\( \|$\)' /etc/hosts >"$HOSTS" || true
fi
printf '127.0.0.1 api.github.com\n' >>"$HOSTS"

unshare --user --map-root-user --net --mount bash -c "
  set -euo pipefail
  mount --make-rprivate / 2>/dev/null || true
  mount --bind '$HOSTS' /etc/hosts
  /usr/sbin/ip link set lo up
  cd '$ROOT'
  exec $CARGO test --test report_send_authorization -- --nocapture --test-threads=1
"
