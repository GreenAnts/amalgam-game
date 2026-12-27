#!/usr/bin/env bash
# Install the Rust toolchain that CI uses into a fresh Ubuntu 24.04 chat sandbox.
#
# Usage: scripts/setup-toolchain.sh [gui] [msrv]
#   gui   also install the system libraries the GUI needs to build
#   msrv  also install Rust 1.75 (Ubuntu's default) for the minimum-version check
#
# The version below and the pin in .github/workflows/ci.yml move together.
set -euo pipefail

v=1.97
packages=(build-essential "rustc-$v" "cargo-$v" "rust-$v-clippy" "rustfmt-$v")
for arg in "$@"; do
  case "$arg" in
    gui) packages+=(libgtk-3-dev libxkbcommon-dev libwayland-dev libxcb-render0-dev
                    libxcb-shape0-dev libxcb-xfixes0-dev libspeechd-dev) ;;
    msrv) packages+=(rustc cargo) ;;
    *) echo "unknown argument: $arg" >&2; exit 2 ;;
  esac
done

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq >/dev/null 2>&1 || true
apt-get install -y -qq "${packages[@]}" >/dev/null
"/usr/lib/rust-$v/bin/rustc" --version
