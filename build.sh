#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH="${HOME}/.cargo/bin:${PATH}"

# Optional local caches, used when the checkout is built in a restricted
# environment where $HOME is not writable.
if [ -d "$PWD/.cargo-home" ]; then
  export CARGO_HOME="$PWD/.cargo-home"
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "cargo not found. Install Rust from https://rustup.rs" >&2
  exit 1
fi

if [ -d "$PWD/.wasm-sysroot/lib/rustlib/wasm32-unknown-unknown" ]; then
  # Locally extracted rust-std component, used in restricted environments.
  export RUSTFLAGS="${RUSTFLAGS:-} --sysroot=$PWD/.wasm-sysroot"
elif ! rustup target list --installed 2>/dev/null | grep -qx wasm32-unknown-unknown; then
  echo "wasm32-unknown-unknown target is not installed." >&2
  echo "Run: rustup target add wasm32-unknown-unknown" >&2
  exit 1
fi

cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/iconviewer_wasm.wasm web/iconviewer.wasm
printf 'built web/iconviewer.wasm (%s)\n' "$(du -h web/iconviewer.wasm | cut -f1)"
