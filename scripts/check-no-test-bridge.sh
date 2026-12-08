#!/usr/bin/env bash
# The test bridge (apps/desktop/backend, feature `test-bridge`) is a local
# HTTP server and must never be in the desktop app: see ADR 0019.
# This proves three things about a release build of the app.
set -euo pipefail
cd "$(dirname "$0")/.."

marker="supersonic-test-bridge-not-for-release"

echo "1. the app does not enable the feature"
if cargo tree --locked -p supersonic-desktop -e features | grep -q "test-bridge"; then
  echo "FAIL: supersonic-desktop depends on the test-bridge feature" >&2
  exit 1
fi

echo "2. the feature refuses to build in release"
if cargo build --locked -q --release -p supersonic-desktop-backend --features test-bridge 2>/dev/null; then
  echo "FAIL: the test bridge built in release mode" >&2
  exit 1
fi

echo "3. a release build of the app does not contain it"
cargo build --locked -q --release -p supersonic-desktop
binary="${CARGO_TARGET_DIR:-target}/release/supersonic-desktop"
if grep -a -q "$marker" "$binary"; then
  echo "FAIL: $binary contains the test bridge" >&2
  exit 1
fi
if grep -r -q "X-Bridge-Token" apps/desktop/dist; then
  echo "FAIL: the built frontend contains the bridge client" >&2
  exit 1
fi
echo "ok: no test bridge in the release build"
