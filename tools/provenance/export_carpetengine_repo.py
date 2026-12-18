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

CarpetEngine is a deterministic Rust engine for making flying-carpet games.
Build original worlds, simulate their rules once, and play through the SDL2
desktop or browser client.

[Developer preview](https://github.com/odcpw/carpetengine/releases/tag/v0.1.6) ·
[OpenCarpet2](https://github.com/odcpw/opencarpet2) ·
[Play the browser demo](https://opencarpet2.fly/play/)

## Engine at a glance

- `sim-core` owns the authoritative simulation, flight, combat and game rules.
- `sim-definition` describes games, missions and content.
- `sim-voxel` provides destructible voxels and structural collapse.
- `sim-net` provides deterministic lockstep networking over TCP and WebSocket.
- `sim-env` provides headless environments for training and evaluation.
- `sim-ai-policy` runs deterministic integer neural policies; the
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
