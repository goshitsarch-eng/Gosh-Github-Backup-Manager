#!/usr/bin/env bash
# Build the Rust + GPUI release binary.
#
# Usage: ./scripts/export.sh [target-triple]
# Output: target/[<triple>/]release/gosh-github-backup-manager[.exe]
# (packaging rules in packaging/ expect the default host path).
set -euo pipefail
cd "$(dirname "$0")/.."

if ! command -v cargo >/dev/null 2>&1; then
    echo "Error: cargo not found. Install Rust via https://rustup.rs (toolchain is pinned in rust-toolchain.toml)." >&2
    exit 1
fi

if [ $# -ge 1 ] && [ -n "$1" ]; then
    cargo build --release --locked -p gosh-app --target "$1"
    echo "Binary: target/$1/release/gosh-github-backup-manager"
else
    cargo build --release --locked -p gosh-app
    echo "Binary: target/release/gosh-github-backup-manager"
fi
