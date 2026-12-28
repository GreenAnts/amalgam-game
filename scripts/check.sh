#!/usr/bin/env bash
# The checks CI runs, one step at a time, with short output.
#
# Usage: scripts/check.sh fmt | core | gui | gui-lint | msrv
#   core      tests, lint, bench compile and board geometry for everything but the GUI
#
# A chat sandbox cuts a command off after a few minutes: run one step per call.
# If a build is cut off, run the same step again and it carries on.
# Keep the commands in step with .github/workflows/ci.yml.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 1

# In a sandbox prepared by setup-toolchain.sh, use that toolchain.
if [ -d /usr/lib/rust-1.97/bin ]; then PATH="/usr/lib/rust-1.97/bin:$PATH"; fi

failed=0
run() {
  local name=$1 log
  shift
  log="${TMPDIR:-/tmp}/amalgam-check-${name// /-}.log"
  if "$@" >"$log" 2>&1; then
    echo "ok    $name"
    awk '/^test result/ {p += $4; n++} END {if (n) print "      " p " tests passed"}' "$log"
  else
    echo "FAIL  $name (full log: $log)"
    grep -E -A6 '^error|panicked at|^Diff in' "$log" | head -n 60
    tail -n 12 "$log"
    failed=1
  fi
}

case "${1:-}" in
  fmt)
    run format cargo fmt --all -- --check ;;
  core)
    run tests cargo test --workspace --exclude amalgam-gui --locked
    run lint cargo clippy --workspace --exclude amalgam-gui --all-targets --locked -- -D warnings
    run benches cargo check -p amalgam-sim -p amalgam-ai --benches --locked
    run "board geometry" python3 amalgam-gui/verify_board_geometry.py ;;
  gui)
    run "gui tests" cargo test -p amalgam-gui --locked ;;
  gui-lint)
    run "gui lint" cargo clippy -p amalgam-gui --all-targets --locked -- -D warnings ;;
  msrv)
    if /usr/bin/rustc --version 2>/dev/null | grep -q '^rustc 1\.75\.'; then
      run "rust 1.75" env PATH=/usr/bin:/bin CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}/msrv" \
        cargo check --workspace --exclude amalgam-gui --locked
    else
      echo "skip  rust 1.75 is not installed here (CI runs this check)"
    fi ;;
  *)
    echo "usage: scripts/check.sh fmt | core | gui | gui-lint | msrv" >&2
    exit 2 ;;
esac
exit "$failed"
