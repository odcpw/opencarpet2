#!/usr/bin/env bash
# Keep the upstream path dependencies and its nightly compiler out of the
# engine workspace. Run before the browser build.
set -euo pipefail
cd "$(dirname "$0")/../.."
bridge=crates/elemental/bridge
cache=$PWD/target/franken-lab
rev=1f78c97491c0e4bd549025473a75e18c2b43a90b
mkdir -p "$cache/vendor"
fetch_source(){
    local name=$1 hash=$2 dest=$cache/vendor/$1
    shift 2
    if [[ ! -e "$dest" ]];then
        git init -q "$dest"
        git -C "$dest" remote add origin "https://github.com/Dicklesworthstone/$name.git"
    fi
    if ! git -C "$dest" rev-parse --verify HEAD >/dev/null 2>&1;then
        git -C "$dest" fetch --no-tags --depth=1 --filter=blob:none origin "$hash"
        git -C "$dest" sparse-checkout set --cone "$@"
        git -C "$dest" checkout -q --detach "$hash"
    fi
    if [[ "$(git -C "$dest" rev-parse HEAD)" != "$hash" || -n "$(git -C "$dest" status --porcelain --untracked-files=no)" ]];then
        echo "Expected a clean $name checkout at $hash in $dest. Move the old checkout aside to change versions." >&2
        exit 1
    fi
}
fetch_source frankensim "$rev" crates data/matdb
src=$cache/vendor/frankensim
async_rev=$(node -p "JSON.parse(require('node:fs').readFileSync(process.argv[1])).libraries.find(x=>x.lib==='asupersync').git_head" "$src/constellation.lock")
fetch_source asupersync "$async_rev" src assets asupersync-macros asupersync-zstd franken_decision franken_evidence franken_kernel asupersync-browser-core

export RUSTUP_HOME=$cache/rustup RUSTUP_TOOLCHAIN=nightly-2026-07-06 CARGO_TARGET_DIR=$cache/build
if [[ ! -d "$RUSTUP_HOME/toolchains/$RUSTUP_TOOLCHAIN-$(uname -m)-unknown-linux-gnu/lib/rustlib/wasm32-unknown-unknown" ]];then
    rustup toolchain install "$RUSTUP_TOOLCHAIN" --profile minimal --target wasm32-unknown-unknown --no-self-update
fi
# Upstream's development build identity. Not a certified dependency-graph receipt.
export FRANKENSIM_DEPGRAPH_SALT="carpet-engine-$(sha256sum "$bridge/Cargo.lock" | cut -c1-24)"
# Rust panic locations survive symbol stripping in the public browser module.
export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/src"
cargo build --release --locked -j 5 --target wasm32-unknown-unknown --manifest-path "$bridge/Cargo.toml"


# Strip transitive bindgen descriptors and emit the matching host glue.
tool=wasm-bindgen-0.2.130-x86_64-unknown-linux-musl
if ! test -x "$cache/$tool/wasm-bindgen";then
 curl --retry 2 --fail -LsS "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/0.2.130/$tool.tar.gz" -o "$cache/$tool.tar.gz"
 echo "9687f3bb551b9f66f37ed32a40d7913a00f7962db653054e56857bc306c3227f  $cache/$tool.tar.gz" | sha256sum --check
 tar -C "$cache" -xz -f "$cache/$tool.tar.gz" "$tool/wasm-bindgen"
fi
"$cache/$tool/wasm-bindgen" --target web --no-typescript --out-dir "$cache/dist" "$cache/build/wasm32-unknown-unknown/release/carpet_franken.wasm"
