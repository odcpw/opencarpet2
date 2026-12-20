#!/usr/bin/env bash
# Build a redistributable player. Never package a working campaign or private artwork.
set -euo pipefail
cd "$(dirname -- "$0")/../.."
[[ "$(uname -sm)" == 'Linux x86_64' ]] || { echo 'Build on x86-64 Linux.' >&2; exit 1; }
mkdir -p target/installer target/release
bash tools/launcher/build_runtime.sh
bash tools/launcher/linux_rust.sh
source tools/launcher/build_web.sh
uv python install 3.13.15
python3 -B tools/launcher/package_linux.py "$(uv python find --managed-python 3.13.15)" "$client"
