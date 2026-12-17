#!/usr/bin/env bash
# Cross-build both players and the isolated owner-data interpreter on Linux.
set -euo pipefail
cd "$(dirname "$0")/../.."
target=${1:?Rust target}
base="$PWD/target/platforms"
sdl="$base/SDL2-2.32.10/x86_64-w64-mingw32"
export CARGO_TARGET_DIR="$base/build-$target"
export MC2_SDL_INCLUDE_DIR="$sdl/include/SDL2"
export MC2_SDL_AR=llvm-ar
export MC2_SDL_LIB_DIR="$CARGO_TARGET_DIR/sdl"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/builder"$'\x1f'"--remap-path-prefix=$PWD=/src"$'\x1f''-Cstrip=symbols'
mkdir -p "$MC2_SDL_LIB_DIR"
case "$target" in
    x86_64-pc-windows-gnu)
        export PATH="$base/wincc/usr/bin:$PATH"
        export MC2_SDL_CC=x86_64-w64-mingw32-gcc-posix
        cp "$sdl/lib/libSDL2.dll.a" "$MC2_SDL_LIB_DIR"
        ;;
    aarch64-apple-darwin|x86_64-apple-darwin)
        export MAC_ARCH="${target%%-*}" MACOSX_DEPLOYMENT_TARGET=12.0
        export MC2_SDL_CC="$base/maccc"
        cp "$base/apple/SDL2/SDL2.framework/Versions/A/SDL2" "$MC2_SDL_LIB_DIR/libSDL2.dylib"
        llvm-install-name-tool -id @loader_path/libSDL2.dylib "$MC2_SDL_LIB_DIR/libSDL2.dylib"
        ;;
    *) echo "Unsupported target $target" >&2; exit 1 ;;
esac
key=${target//-/_}
export "CARGO_TARGET_${key^^}_LINKER=$MC2_SDL_CC"
cargo build --locked --release --jobs 3 --manifest-path clients/desktop/Cargo.toml --target "$target" --features browser-frontend --bin magiccarpet2-desktop --lib
cargo build --locked --release --jobs 3 --manifest-path tools/import/retail-guest/Cargo.toml --target "$target"
cargo build --locked --release --jobs 3 -p sim-lobby --target "$target"
