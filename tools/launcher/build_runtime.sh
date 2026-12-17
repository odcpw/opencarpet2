#!/usr/bin/env bash
# Keep host glibc and display drivers out of the relocatable player. Build
# against the Ubuntu 22.04 ABI using public sources and a private build directory.
set -euo pipefail
work="$PWD/target/installer/runtime-src"
mkdir -p "$work"
cp tools/launcher/Containerfile "$work"
podman build -t localhost/opencarpet2-runtime:jammy "$work"
cd "$work"
fetch() {
  local archive="$1" hash="$2" url="$3"
  if ! echo "$hash  $archive" | sha256sum --check --status 2>/dev/null; then
    curl --retry 2 -fLsS "$url" -o "$archive.part"
    echo "$hash  $archive.part" | sha256sum --check
    mv "$archive.part" "$archive"
  fi
}
fetch tcl.tar.gz fa2eb37e131e52bc8421d069f6ba755c81955b6bb8c42a2576369f0100c75c10 \
  https://codeload.github.com/tcltk/tcl/tar.gz/refs/tags/core-9-0-4
fetch tk.tar.gz ab9bd89fcff2e1248b7a9c097035f817fa0725285028c95686fdb92db65bc148 \
  https://codeload.github.com/tcltk/tk/tar.gz/refs/tags/core-9-0-4
fetch sdl.tar.gz 5f5993c530f084535c65a6879e9b26ad441169b3e25d789d83287040a9ca5165 \
  https://www.libsdl.org/release/SDL2-2.32.10.tar.gz
podman run --rm --network=none -i -v "$work:/build" localhost/opencarpet2-runtime:jammy bash -es <<'BUILD'
set -eu
# The server uses std::process. Linking against a newer host libc can turn
# optional pidfd functions into a hard GLIBC_2.39 loader requirement. Use the
# same ABI as the player. These linker inputs never enter the archive.
mkdir -p lobby-sdk
(
  cd /usr/lib/x86_64-linux-gnu
  cp -L libc.so.6 libc_nonshared.a ld-linux-x86-64.so.2 /build/lobby-sdk/
  sed -E 's@/(usr/)?lib(64|/x86_64-linux-gnu)?/@@g' libc.so > /build/lobby-sdk/libc.so
)
for archive in tcl tk sdl; do tar -xf "$archive.tar.gz"; done
(
  cd tcl-core-9-0-4/unix
  ./configure --prefix=/usr --enable-shared --without-system-libtommath
  make -j4 binaries
)
(
  cd tk-core-9-0-4/unix
  cp /build/tcl-core-9-0-4/unix/minizip ./
  ./configure --prefix=/usr --with-tcl=/build/tcl-core-9-0-4/unix --enable-xft --disable-libcups
  make -j4 binaries
  ldd libtcl9tk9.0.so | grep libXft
)
(
  cd SDL2-2.32.10
  ./configure --prefix=/usr --enable-shared --disable-static
  make -j4
  ldd build/.libs/libSDL2-2.0.so.0
)
BUILD
