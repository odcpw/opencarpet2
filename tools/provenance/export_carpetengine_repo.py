#!/usr/bin/env python3
"""Export CarpetEngine's committed sources to a new, audited Git repository."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


PROVENANCE = Path("tools/provenance")
POLICY = PROVENANCE / "public-boundary-policy.json"
MANIFEST = PROVENANCE / "public-asset-manifest.json"
EXPORTER = PROVENANCE / "export_carpetengine_repo.py"
SKY_CITADEL = Path("games/sky-citadel")
ROOT_FILES = {Path(name) for name in (
    ".gitattributes", ".gitignore", ".cargo/config.toml", "Cargo.toml", "Cargo.lock",
    "rust-toolchain.toml", "LICENSE-MIT", "LICENSE-APACHE", "NOTICE.md", "play",
)}
ENGINE_TREES = tuple(map(Path, (
    "crates", "clients/desktop", "clients/browser", "games/salt-meadow", str(SKY_CITADEL), "mods", "tools/ai-training",
)))
EXCLUDED = {
    Path("clients/browser/design/concept.png"), Path("clients/desktop/mc2-game.json"),
    # These guides depend on the OpenCarpet2 campaign catalog and installer.
    Path("crates/sim-core/OBJECTIVE_CROSSWALK.md"), Path("crates/sim-lobby/README.md"),
}
PROVENANCE_FILES = {POLICY, MANIFEST, EXPORTER} | {PROVENANCE / name for name in (
    "audit_public_tree.py", "export_public_repo.py", "public-asset-manifest-template.json",
    "test_public_boundary.py", "check_public.py",
)}
README = """# CarpetEngine

CarpetEngine is the Rust engine behind [OpenCarpet2](https://github.com/odcpw/opencarpet2).
Build your own worlds with terrain you can reshape in flight. The SDL2 desktop
player and the browser player share one deterministic simulation.

[Developer preview](https://github.com/odcpw/carpetengine/releases/tag/v0.1.10) ·
[Build your first world](#start-flying) ·
[Play OpenCarpet2](https://opencarpet2.fly/play/)

## How it started

I picked up a magazine to read about *TIE Fighter*. An article about
*Magic Carpet* left me with a question I kept coming back to. How do you
turn a piece of artwork into a landscape someone can fly over?

I loved playing *Magic Carpet* when it came out. I loved the sequel even more.
Years later, AI gave me the chance to explore that question by building
an engine. It’s my tribute to the people at Bullfrog who learned to
program by hand. I hope someone else uses it to bring a picture of
their own to life.

## Engine at a glance

- `sim-core` owns the authoritative simulation, flight, combat and game rules.
- `sim-definition` describes games, missions and content.
- `sim-voxel` provides destructible voxels and structural collapse.
- `sim-net` provides deterministic lockstep networking over TCP and WebSocket.
- `sim-env` provides headless environments for training and evaluation.
- `sim-ai-policy` runs deterministic integer neural policies. The
  [Neural Wizards mod](mods/neural-wizards/) includes rivals and a co-op wingman.

## Start flying

[The Five Gates](clients/browser/FIVE_GATES.md) is a standalone WebAssembly
game with five islands, solo challenges and two-to-four player co-op and PvP.
It works on a static host for solo play. Use the included room server for friends.

Install Python 3, the pinned Rust toolchain and SDL2 development headers.
Install the browser dependencies with Node 24 or later and pnpm.
From the repository root, build and launch either sample game.

```sh
pnpm --dir clients/browser install --frozen-lockfile
python3 games/salt-meadow/build_sample.py
./play desktop --game games/salt-meadow/game-manifest.json
./play browser --game games/salt-meadow/game-manifest.json

python3 games/sky-citadel/build_vertical_slice.py
./play desktop --game games/sky-citadel/game-manifest.json
./play browser --game games/sky-citadel/game-manifest.json
```

See [Salt Meadow](games/salt-meadow/README.md) and
[Sky Citadel](games/sky-citadel/README.md) for game details.
Use `pnpm --dir clients/browser build:players` to check and bundle the
browser players. The separate Flight Lab entry point needs its own generated
WebAssembly package and is checked with `typecheck:lab`.

```sh
cargo check --workspace --locked
cargo build --release --locked -p sim-env --bin sim_ai_eval
target/release/sim_ai_eval eval --mod-dir mods/neural-wizards --episodes 8 --seed 42
```

## Testing the preview

Run `python3 tools/provenance/check_public.py` for the checks that run on a
fresh checkout. Maintainers with game data and development fixtures can
run `python3 tools/provenance/check_public.py --compatibility` for the full
workspace and browser suites. See the release notes for known test failures.

## Thank you, Bullfrog

Thank you for all those lovely games. These are some of the people whose work you can still feel every time the carpet takes off.

| Work | People |
| --- | --- |
| Engine | Glenn Corpes ([@GlennCorpes](https://x.com/GlennCorpes)) |
| *Magic Carpet* | Lead programmers Sean Cooper ([@seantcooper](https://x.com/seantcooper)) and Mark Huntley, and executive producer Peter Molyneux ([@pmolyneux](https://x.com/pmolyneux)) |
| *Magic Carpet II* | Project lead and lead programmer Alan Wright, programmers Mark Adami and Mark Lamport, and producer Sean Cooper |
| Art | Eoin Rogan, lead artist on the sequel, and Findlay McGechie worked on both games. The original also featured artwork by Mark Healey ([@marcoshealey](https://x.com/marcoshealey)). |
| Level design on both games | Barry Meade ([@Fireproof_Barry](https://x.com/Fireproof_Barry)) and Sean Masterson, who also scripted the sequel |
| More level designers on *Magic Carpet* | Jonty Barnes ([@jontyb](https://x.com/jontyb)), Daniel Russell and Alex Trowers |
| More level designers on *Magic Carpet II* | Vince Farquharson ([@vfarquharson](https://x.com/vfarquharson)) and Adrian Moore ([@moore_adrian](https://x.com/moore_adrian)) |
| Sound and music | Russell Shaw ([@\\_GoesLikeThis\\_](https://x.com/_GoesLikeThis_/)) composed the music and created the sound for both games. Hugo Myatt gave the sequel its voice. |

The full DOS credits for [*Magic Carpet*](https://www.mobygames.com/game/361/magic-carpet/credits/dos/) and [*Magic Carpet II*](https://www.mobygames.com/game/790/magic-carpet-2-the-netherworlds/credits/dos/) name the many other people who made these games possible.

## A few more thank-yous

- **banteg** ([@banteg](https://x.com/banteg)), whose reverse engineering work made me want to try it myself.
- **[Tomáš Veselý](https://github.com/turican0) and the [remc2](https://github.com/turican0/remc2) contributors**, for reverse engineering *Magic Carpet II*. Thanks also to **[Tim Hobbs](https://github.com/thobbsinteractive) and the [Magic Carpet 2 HD](https://github.com/thobbsinteractive/magic-carpet-2-hd) team** for carrying that work forward. Their research helped me check how the original game behaved.
- **[Jeff Emanuel](https://github.com/Dicklesworthstone)** ([@doodlestein](https://x.com/doodlestein)), for the tools I used along the way.
- **Tibo** ([@thsottiaux](https://x.com/thsottiaux)), for the many, many Codex limit resets.

## License

Code is licensed **MIT OR Apache-2.0**. The sample games use original assets.
The [asset manifest](tools/provenance/public-asset-manifest.json) records
their provenance. The engine source archive contains no retail game files.
"""


def retained(path: Path) -> bool:
    if path in EXCLUDED:
        return False
    return (path in ROOT_FILES or path in PROVENANCE_FILES
            or any(path.is_relative_to(root) for root in ENGINE_TREES))


def copy_engine(source: Path, candidate: Path, revision: str) -> None:
    from export_public_repo import copy_public_tree

    copy_public_tree(source, candidate, revision, retained)

    (candidate / "README.md").write_text(README, encoding="utf-8")
    manifest_path = candidate / MANIFEST
    manifest = json.loads(manifest_path.read_bytes())
    manifest["assets"] = [row for row in manifest["assets"] if retained(Path(row["path"]))]
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")


def export(source: Path, destination: Path) -> str:
    from export_public_repo import git

    source = source.resolve()
    if destination.is_symlink():
        raise ValueError("destination must be a real directory")
    destination = destination.resolve()
    if destination.is_relative_to(source) or source.is_relative_to(destination):
        raise ValueError("source and destination must be separate directories")
    if destination.exists() and (not destination.is_dir() or any(destination.iterdir())):
        raise ValueError(f"destination must be absent or an empty directory: {destination}")
    if Path(os.fsdecode(git(source, "rev-parse", "--show-toplevel").rstrip(b"\n"))) != source:
        raise ValueError(f"source must be a Git checkout root: {source}")

    revision = git(source, "rev-parse", "--verify", "HEAD^{commit}").strip().decode("ascii")
    # Stage on the destination filesystem and publish only after auditing the index bytes.
    with tempfile.TemporaryDirectory(prefix=".carpetengine-export-", dir=destination.parent) as tmp:
        candidate = Path(tmp) / "checkout"
        candidate.mkdir()
        copy_engine(source, candidate, revision)
        git(candidate, "init", "-b", "main", "--template=", "--object-format=sha1")
        git(candidate, "config", "user.name", "CarpetEngine Contributors")
        git(candidate, "config", "user.email", "carpetengine@users.noreply.github.com")
        git(candidate, "config", "core.autocrlf", "false")
        git(candidate, "add", "--force", "--all")
        git(candidate, "checkout-index", "--all", "--force")
        subprocess.run([
            sys.executable, str(candidate / PROVENANCE / "audit_public_tree.py"), str(candidate),
            "--policy", str(candidate / POLICY), "--asset-manifest", str(candidate / MANIFEST),
        ], check=True)

        epoch = int(git(source, "show", "-s", "--format=%ct", revision).strip())
        tree = git(candidate, "write-tree").strip().decode("ascii")
        commit = git(candidate, "commit-tree", tree, "-m", "Initial CarpetEngine release",
                     commit_date=f"@{epoch} +0000").strip().decode("ascii")
        git(candidate, "update-ref", "refs/heads/main", commit)
        if git(candidate, "status", "--porcelain=v1", "--untracked-files=all"):
            raise ValueError("exported checkout is dirty")
        candidate.rename(destination)
    return commit


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="absent or empty CarpetEngine output directory")
    args = parser.parse_args()
    try:
        commit = export(Path(__file__).resolve().parents[2], args.destination)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")
    print(f"CarpetEngine {commit} {args.destination.resolve()}")
    return 0


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    raise SystemExit(main())
