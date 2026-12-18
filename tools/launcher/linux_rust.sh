#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
# Remap source locations in Rust panic strings and keep the portable build
# independent of normal development binaries.
export CARGO_TARGET_DIR="$PWD/target/installer/portable"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/builder"$'\x1f'"--remap-path-prefix=$PWD=/src"$'\x1f''-Cstrip=symbols'
cargo build --locked --release --manifest-path tools/import/retail-guest/Cargo.toml
cargo rustc --locked --release -p sim-lobby --bin sim-lobby -- -Lnative="$PWD/target/installer/runtime-src/lobby-sdk"
cargo build --locked --release --manifest-path clients/desktop/Cargo.toml \
  --features browser-frontend --bin magiccarpet2-desktop --lib
unset CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
