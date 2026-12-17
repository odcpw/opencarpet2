#!/usr/bin/env bash
# Build a redistributable player. Never package a working campaign or private artwork.
set -euo pipefail
cd "$(dirname -- "$0")/../.."
[[ "$(uname -sm)" == 'Linux x86_64' ]] || { echo 'Build on x86-64 Linux.' >&2; exit 1; }
mkdir -p target/installer target/release
bash tools/launcher/build_runtime.sh
# Remap source locations in Rust panic strings and keep the portable build
# independent of normal development binaries.
export CARGO_TARGET_DIR="$PWD/target/installer/portable"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/builder"$'\x1f'"--remap-path-prefix=$PWD=/src"$'\x1f''-Cstrip=symbols'
cargo build --locked --release --manifest-path tools/import/retail-guest/Cargo.toml
cargo rustc --locked --release -p sim-lobby --bin sim-lobby -- -Lnative="$PWD/target/installer/runtime-src/lobby-sdk"
cargo build --locked --release --manifest-path clients/desktop/Cargo.toml \
  --features browser-frontend --bin magiccarpet2-desktop --lib
unset CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR

source tools/launcher/build_web.sh
uv python install 3.13.15
python3 -B tools/launcher/package_linux.py "$(uv python find --managed-python 3.13.15)" "$client"
