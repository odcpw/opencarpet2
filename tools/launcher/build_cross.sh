#!/usr/bin/env bash
# Build relocatable Windows and Mac archives without uploading any game data.
set -euo pipefail
cd "$(dirname "$0")/../.."
[[ "$(uname -sm)" == 'Linux x86_64' ]] || { echo 'Build on x86-64 Linux.' >&2; exit 1; }
if (($# == 0)); then set -- windows-x64 macOS-arm64 macOS-x64; fi
declare -A triples=([windows-x64]=x86_64-pc-windows-gnu [macOS-arm64]=aarch64-apple-darwin [macOS-x64]=x86_64-apple-darwin)
declare -A platforms=([windows-x64]=windows-x86_64 [macOS-arm64]=macos-aarch64 [macOS-x64]=macos-x86_64)
base="$PWD/target/platforms"
mkdir -p "$base/sdk" target/release
for name in "$@"; do
  case "$name" in windows-x64|macOS-arm64|macOS-x64) ;; *) echo "Unknown player $name" >&2; exit 1 ;; esac
  rustup target add "${triples[$name]}"
  uv python install --no-bin -i "$base/python" "cpython-3.13.15-${platforms[$name]}-none"
done

fetch() {
  local file="$base/$1" hash="$2" url="$3"
  if ! echo "$hash  $file" | sha256sum --check --status 2>/dev/null; then
    curl --retry 2 -fsSL "$url" -o "$file.part"
    echo "$hash  $file.part" | sha256sum --check
    mv "$file.part" "$file"
  fi
}
sdl=https://github.com/libsdl-org/SDL/releases/download/release-2.32.10
fetch sdl-win.tar.gz 83a5d74012311edc3c0d40ea6faecbe57ad692aa033fa5dc273cc937e3938ff2 \
  "$sdl/SDL2-devel-2.32.10-mingw.tar.gz"
tar -xf "$base/sdl-win.tar.gz" -C "$base"
cp tools/launcher/Cross.Containerfile "$base/sdk/Containerfile"
podman build -t localhost/opencarpet2-cross:24.04 "$base/sdk"
if [[ " $* " == *" windows-x64 "* ]]; then
  mkdir -p "$base/wincc"
  podman run --rm --network=none localhost/opencarpet2-cross:24.04 bash -ec \
    'tar -cf - /usr/{bin/x86_64-w64-mingw32-*,lib/gcc/x86_64-w64-mingw32,x86_64-w64-mingw32,share/mingw-w64}' \
    | tar -xf - -C "$base/wincc"
fi
if [[ " $* " == *" macOS-"* ]]; then
  fetch sdl-mac.dmg 4a7ac31640d70214e848f994be8a12849c0f97918a7e6c2e27a40036166d1a7f \
    "$sdl/SDL2-2.32.10.dmg"
  mkdir -p "$base/apple"
  podman run --rm --network=none -v "$base/sdl-mac.dmg:/sdl.dmg:ro" -v "$base/apple:/sdk" \
    localhost/opencarpet2-cross:24.04 7z x -y -o/sdk /sdl.dmg
  signer=apple-codesign-0.29.0-x86_64-unknown-linux-musl.tar.gz
  fetch "$signer" dbe85cedd8ee4217b64e9a0e4c2aef92ab8bcaaa41f20bde99781ff02e600002 \
    "https://github.com/indygreg/apple-platform-rs/releases/download/apple-codesign%2F0.29.0/$signer"
  tar -xf "$base/$signer" -C "$base"
  uv venv --allow-existing --python 3.13 --no-project "$base/venv"
  uv pip install --python "$base/venv/bin/python" ziglang==0.14.1
  cp tools/launcher/maccc "$base/maccc"
fi
if [[ ${MC2_PREPARE_ONLY:-0} == 1 ]]; then exit 0; fi
source tools/launcher/build_web.sh
for name in "$@"; do
  bash tools/launcher/cross_rust.sh "${triples[$name]}"
  python3 -B tools/launcher/package_cross.py "$name" "$client"
done
