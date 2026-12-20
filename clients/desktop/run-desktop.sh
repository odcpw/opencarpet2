#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/../.." && pwd)"
APP_BIN="$ROOT/target/release/magiccarpet2-desktop"
ARGS=("$@")
GAME_PATHS=()
for ((i = 0; i < ${#ARGS[@]}; i++)); do
  case "${ARGS[i]}" in
    --hd-art)
      export MC2_HD_ART_PACK="${MC2_HD_ART_PACK:-$ROOT/private/experiments/hd-owner-pack}"
      ;;
    --help|-h)
      cat <<'EOF'
Usage: run-desktop.sh [--game PATH|SLUG] [--pack PRESET|PATH] [--menu | --nightspire] [--640x480 | --1080p] [--cpu-only] [--hd-art]
  --1080p draws the campaign at 1440×1080 in a 4:3 fullscreen view.
  --640x480 draws the original 640×480 projection in a 4:3 fullscreen view.
  --cpu-only uses software rendering for the game window and final image scaling.
  --nightspire starts the opening mission directly.
  --benchmark-nightspire measures a repeatable flight with the selected art and resolution.
  Add --reference-640 to benchmark a 640×480 world projection with original framing.
  --hd-art uses the local enhanced art collection. Set MC2_HD_ART_PACK to use another pack.
  PATH can be a directory with game-manifest.json or a game manifest file.
  A slug selects an installed realm.
  With multiple installed realms or visual packs, launch without overrides to open the selector.
  --smoke-game PATH checks a selected game. --smoke checks the installed MC2 campaign.
EOF
      exit 0
      ;;
    --game|--smoke-game)
      if [[ ${ARGS[i+1]:-} && ${ARGS[i+1]} != --* ]]; then
        i=$((i + 1))
        GAME_PATHS+=("$i")
      fi
      ;;
  esac
done
if [[ ${#GAME_PATHS[@]} == 1 ]]; then
  index=${GAME_PATHS[0]}
  path=${ARGS[index]}
  if [[ -d "$path" && -f "$path/game-manifest.json" ]]; then
    ARGS[index]="$path/game-manifest.json"
  elif [[ -d "$path" ]]; then
    importer="$ROOT/tools/import/prepare-original-game.py"
    if [[ ! -f "$importer" ]]; then
      echo 'Select a prepared game directory or manifest. See games/mc2/README.md.' >&2
      exit 1
    fi
    ARGS[index]=$(python3 "$importer" -- "$path")
  fi
fi
if [ ! -x "$APP_BIN" ]; then
  echo "Building Magic Carpet II native Rust SDL2 desktop app..."
  (cd "$ROOT/clients/desktop" && cargo build --locked --release --bin magiccarpet2-desktop)
fi
export MC_REPO_ROOT="$ROOT"
exec "$APP_BIN" "${ARGS[@]}"
