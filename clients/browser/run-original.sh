#!/usr/bin/env bash
set -euo pipefail
web_dir="$(cd -- "$(dirname -- "$(readlink -f "${BASH_SOURCE[0]}")")" && pwd)"
root="$(cd -- "$web_dir/../.." && pwd)"
desktop_dir="$root/clients/desktop"
export MC_REPO_ROOT="$root"
export MC_LAUNCHER_LOCAL="$PWD"
generated="$root/private/generated"
client_dir="$generated/original-browser-client"
args=()
look=""
pack=""
forward=()
while (($#)); do
  if [[ $1 == --look ]]; then
    look="${2:?--look requires original, upscaled, repainted, living or voxel}"
    shift 2
  else
    forward+=("$1")
    shift
  fi
done
set -- "${forward[@]}"
renderer=geometry
case "$look" in
  original) renderer=indexed ;;
  living|tribute) look=tribute ;;
  upscaled|repainted)
    pack="${MC2_NIGHTSPIRE_ART:-$root/private/experiments/nightspire-sprite-repaint}/$look"
    if [[ ! -f "$pack/manifest.json" ]]; then
      echo "NightSpire $look art pack is missing: $pack" >&2
      exit 1
    fi
    ;;
  voxel) set -- --voxel "$@" ;;
  "") ;;
  *) echo "Unknown NightSpire look: $look" >&2; exit 2 ;;
esac
if [[ -n "$look" ]]; then args+=(--default-look "$look"); fi
entry=(--title --intro)
launcher=(--launcher)
if [[ -n "$look" ]]; then launcher=(); fi
for ((i=1; i<=$#; ++i)); do
  case "${!i}" in
    --voxel)
      launcher=()
      client_dir="$generated/nightspire-voxel-client"
      profile="$generated/nightspire-voxel-browser"
      args+=(--port 8893 --profile "$profile/profile" --save "$profile/save.json")
      ;;
    --replay|--probe-frame|--title|--game|--packages) entry=(); launcher=() ;;
    --pack) launcher=() ;;
  esac
done
# The same library exports the game ABI for authored worlds and the MC2 menu presenter.
library="${MC2_FRONTEND_LIBRARY:-}"
if [[ -z "$library" ]]; then
  library="${CARGO_TARGET_DIR:-$root/target}/release/libmc2_frontend.so"
  if [[ ! -f "$library" || "${MC2_REBUILD:-0}" == "1" ]]; then
    (cd "$desktop_dir" && cargo build --locked --release --features browser-frontend --lib)
  fi
fi
args+=(--desktop-frontend --library "$(realpath -- "$library")")
# Forward paths relative to the caller even though Vite runs in its own directory.
player_args=("$@")
for ((i=0; i<${#player_args[@]}; ++i)); do
  case "${player_args[i]}" in
    --game|--pack|--replay|--probe-frame|--library|--packages|--profile|--save|--help-cache|--speech-cache|--voxel-seed|--web-root)
      if ((i+1 < ${#player_args[@]})); then
        ((++i))
        if [[ ${player_args[i-1]} != --game && ${player_args[i-1]} != --pack || -e ${player_args[i]} || ${player_args[i]} == */* ]]; then
          player_args[i]=$(realpath -m -- "${player_args[i]}")
        fi
      fi
      ;;
  esac
done
cd "$web_dir"
if [[ ! -d node_modules ]]; then
  echo 'Missing browser dependencies. Run pnpm install --frozen-lockfile in the web directory.' >&2
  exit 1
fi
# Review media has a separate lifetime from Vite's hashed client assets.
mkdir -p "$client_dir"
staging="$(mktemp -d "$(dirname "$client_dir")/.original-client.XXXXXX")"
trap 'rm -rf -- "$staging"' EXIT
./node_modules/.bin/vite build --mode original --outDir "$staging" --emptyOutDir --sourcemap false
rsync -a --delete-delay --exclude=/assets/review/ "$staging/" "$client_dir/"
for art in upscaled repainted; do
  source="${MC2_NIGHTSPIRE_ART:-$root/private/experiments/nightspire-sprite-repaint}/$art"
  if [[ -f "$source/manifest.json" ]]; then
    destination="$client_dir/assets/review/nightspire-art/$art"
    mkdir -p "$destination"
    rsync -a "$source/" "$destination/"
  fi
done
rm -rf -- "$staging"
trap - EXIT
exec python3 "$web_dir/original_bridge.py" --renderer "$renderer" --web-root "$client_dir" \
  --profile "$generated/original-web-20261116/profile" "${entry[@]}" "${launcher[@]}" "${args[@]}" "${player_args[@]}"
