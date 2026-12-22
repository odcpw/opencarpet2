#!/usr/bin/env python3
"""Export the committed OpenCarpet2 sources as an audited public repository with one commit."""

from __future__ import annotations

import argparse
import hashlib
import os
import subprocess
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path

PROVENANCE = Path("tools/provenance")
POLICY = PROVENANCE / "public-boundary-policy.json"
MANIFEST = PROVENANCE / "public-asset-manifest.json"
# A new lab, site or workflow must be deliberately selected before it can ship.
ROOT_FILES = {Path(name) for name in (
    ".cargo/config.toml", ".gitattributes", ".gitignore", "Cargo.toml", "Cargo.lock",
    "rust-toolchain.toml", "README.md", "CHANGELOG.md", "ENGINE.md", "LICENSE-MIT", "LICENSE-APACHE",
    "NOTICE.md", "play", "experiments/README.md",
)}
PUBLIC_TREES = tuple(map(Path, (
    "crates", "clients/desktop", "clients/browser", "games/mc2", "games/salt-meadow",
    "games/sky-citadel", "mods/neural-wizards", "experiments/carpetpack-v2",
    "experiments/2x-restoration", "experiments/nightspire-repaint",
    "tools/ai-training", "tools/import", "tools/launcher", "tools/provenance",
)))
EXCLUDED_COMPONENTS = {
    ".agents", ".aws", ".beads", ".codex", ".git", "private", "research", "upstream",
    ".generated", "__pycache__", "dist", "dist-hub", "dist-original", "node_modules",
    "target", "test-results", ".vite",
}
EXCLUDED_PATHS = (
    Path("clients/browser/design/concept.png"),
    Path("tools/import/level-exporter"),
    Path("tools/import/prepare-original-game.py"),
)
INITIAL_MESSAGE = "Initial public release: OpenCarpet2 powered by CarpetEngine"
# The public site deploys from a verified release archive. Never inherit
# workflows implicitly from the development checkout.
PAGES_WORKFLOW = Path(".github/workflows/pages.yml")
PAGES_SHA256 = "879fbaff5c7e0e5e8979abba28f8746256f8cb969836244fdb1ddbd2a4a1ba07"
DESKTOP_WORKFLOW = Path(".github/workflows/desktop.yml")
DESKTOP_SHA256 = "539e60d6b614af353e9d7f86e3c855a43b67994865ced2074e1ad2e7d34a53b5"
PUBLIC_IGNORE = b"""# Owner-supplied data and generated assets
/private/
.generated/

# Local environment, editors, and agent tools
.env
/.agents/
/.aws/
/.beads/
/.claude/
/.codex/
.DS_Store
Thumbs.db

# Build products
target/
node_modules/
dist/
dist-hub/
dist-original/
artifacts/
.vite/
__pycache__/
*.py[cod]
*.so
*.a
*.o
"""


def git_env(commit_date: str | None = None) -> dict[str, str]:
    # Environment and config from either checkout must not steer the export.
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    if commit_date is not None:
        env.update(GIT_AUTHOR_DATE=commit_date, GIT_COMMITTER_DATE=commit_date)
    env["GIT_NO_REPLACE_OBJECTS"] = "1"
    return env


def git(root: Path, *args: str, commit_date: str | None = None) -> bytes:
    return subprocess.run(
        ["git", "-C", str(root), *args], env=git_env(commit_date),
        stdout=subprocess.PIPE, check=True,
    ).stdout


def selected(path: Path) -> bool:
    if EXCLUDED_COMPONENTS.intersection(path.parts) or path.name == ".env" or path.name.startswith(".env."):
        return False
    if any(path.is_relative_to(excluded) for excluded in EXCLUDED_PATHS):
        return False
    return path in ROOT_FILES or any(path.is_relative_to(root) for root in PUBLIC_TREES)


def public_contents(path: Path, contents: bytes) -> bytes:
    if path == Path(".gitignore"):
        return PUBLIC_IGNORE

    # Keep owner-only fixture lookups under the ignored local data directory.
    # Restrict this relocation to source and docs known to use the old layout.
    if (
        path.parts[0] in {"crates", "clients"}
        and path.suffix in {".rs", ".py", ".ts", ".sh", ".md"}
    ) or path == Path("tools/import/asset-closure/tests/test_closure.py"):
        legacy = b"research" + b"/private"
        return contents.replace(legacy + b"/", b"private/").replace(
            legacy + b'"', b'private"'
        ).replace(legacy + b"'", b"private'")
    return contents


def copy_public_tree(source: Path, candidate: Path, revision: str,
                     include: Callable[[Path], bool] | None = None) -> None:
    """Read regular blobs and modes from one commit, never from local files or the index."""
    tree = git(source, "ls-tree", "-rz", "--full-tree", revision)
    with subprocess.Popen(
        ["git", "-C", str(source), "cat-file", "--batch"], env=git_env(),
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
    ) as objects:
        for record in tree.split(b"\0"):
            if not record:
                continue
            fields, name = record.split(b"\t", 1)
            mode, kind, oid = fields.split()
            path = Path(os.fsdecode(name))
            if mode not in (b"100644", b"100755") or not selected(path):
                continue
            if include is not None and not include(path):
                continue
            objects.stdin.write(oid + b"\n")
            objects.stdin.flush()
            actual, object_type, size = objects.stdout.readline().split()
            if actual != oid or kind != b"blob" or object_type != kind:
                raise ValueError(f"invalid committed file: {path}")
            data = objects.stdout.read(int(size))
            if len(data) != int(size) or objects.stdout.read(1) != b"\n":
                raise ValueError(f"incomplete committed file: {path}")
            output = candidate / path
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_bytes(public_contents(path, data))
            output.chmod(0o755 if mode == b"100755" else 0o644)
    if objects.returncode:
        raise ValueError("failed to read source objects")


def export(source: Path, destination: Path, *, pages_workflow: Path | None = None,
           desktop_workflow: Path | None = None) -> bytes:
    if destination.is_symlink():
        raise ValueError("the destination must be a real directory")
    destination = destination.resolve()
    if destination.is_relative_to(source) or source.is_relative_to(destination):
        raise ValueError("the source and destination must be separate directories")
    if destination.exists() and (not destination.is_dir() or any(destination.iterdir())):
        raise ValueError(f"the destination must be absent or an empty directory: {destination}")
    if Path(os.fsdecode(git(source, "rev-parse", "--show-toplevel").rstrip(b"\n"))) != source:
        raise ValueError(f"the exporter must run from a Git checkout root: {source}")

    revision = git(source, "rev-parse", "--verify", "HEAD^{commit}").strip().decode("ascii")
    # Stage beside the destination so failure leaves it untouched and the final
    # rename can only replace an empty directory on the same filesystem.
    with tempfile.TemporaryDirectory(prefix=".public-export-", dir=destination.parent) as staging:
        candidate = Path(staging) / "checkout"
        candidate.mkdir()
        copy_public_tree(source, candidate, revision)
        for source_file, path, digest in (
            (pages_workflow, PAGES_WORKFLOW, PAGES_SHA256),
            (desktop_workflow, DESKTOP_WORKFLOW, DESKTOP_SHA256),
        ):
            if source_file is None:
                continue
            workflow = source_file.read_bytes()
            if hashlib.sha256(workflow).hexdigest() != digest:
                raise ValueError(f"{path} differs from the reviewed public workflow")
            output = candidate / path
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_bytes(workflow)
        git(candidate, "init", "-b", "main", "--template=", "--object-format=sha1")
        git(candidate, "config", "user.name", "odcpw")
        git(candidate, "config", "user.email", "odcpw@users.noreply.github.com")
        git(candidate, "config", "core.autocrlf", "false")
        git(candidate, "add", "--force", "--all")

        # Materialize the index so the audit covers the exact bytes Git will
        # publish, including any normalization from the repository attributes.
        git(candidate, "checkout-index", "--all", "--force")
        from audit_public_tree import scan

        findings = scan(candidate, candidate / POLICY, candidate / MANIFEST)
        if findings:
            raise ValueError("\n".join([f"Public tree audit failed ({len(findings)} findings)", *findings]))

        # Fix both dates to the source commit timestamp for repeatable exports.
        epoch = int(git(source, "show", "-s", "--format=%ct", revision).strip())
        git(candidate, "commit", "-m", INITIAL_MESSAGE, commit_date=f"@{epoch} +0000")
        commit = git(candidate, "rev-parse", "HEAD").strip()
        if git(candidate, "status", "--porcelain=v1", "--untracked-files=all"):
            raise ValueError("the public checkout is dirty after committing")
        candidate.rename(destination)
    return commit


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="absent or empty output directory")
    parser.add_argument("--pages-workflow", type=Path, help="retain the checksum-pinned public Pages workflow")
    parser.add_argument("--desktop-workflow", type=Path, help="retain the checksum-pinned desktop checks")
    args = parser.parse_args()
    source = Path(__file__).resolve().parents[2]
    try:
        commit = export(source, args.destination, pages_workflow=args.pages_workflow,
                        desktop_workflow=args.desktop_workflow)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")
    print(f"PUBLIC_BOUNDARY_PASS {commit.decode('ascii')} {args.destination.resolve()}")
    return 0


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    raise SystemExit(main())
