#!/usr/bin/env python3
"""Publish shared sprites and audio to a structured MC2 game directory."""

import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from uuid import uuid4


ROOT = Path(__file__).resolve().parents[2]
DEFAULT_CLI = ROOT / "target/release/sim-cli"
MISSION_CATALOG = ROOT / "crates/sim-core/src/campaign/backend/runtime_catalog.tsv"
MANIFEST = "game-manifest.json"
DECLARATION = "game-assets.json"
PUBLICATIONS = ".asset-publications"
WORKSPACE_STATE = "workspace-state.json"
ASSET_KINDS = {"presentation": "indexed_sprite", "audio": "pcm_wave"}
MAX_ASSET_BYTES = 16 * 1024 * 1024


def read_object(path):
    try:
        value = json.loads(path.read_bytes())
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ValueError(f"invalid JSON in {path}: {error}") from error
    if not isinstance(value, dict):
        raise ValueError(f"expected a JSON object in {path}")
    return value


def encode(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def relative_to_game(root, path):
    return str(path.relative_to(root)) if path.is_relative_to(root) else str(path)


def source_game(root, path, cli):
    # The shared runtime parser owns the game manifest schema.
    check = subprocess.run([str(cli), "--game", str(path)], input="", check=False,
                           capture_output=True, text=True, timeout=120)
    if check.returncode:
        raise ValueError(check.stderr.strip() or f"cannot read base game manifest at {path}")
    manifest = read_object(path)
    if (manifest.get("schema") != "flying-carpet-game-manifest/v1"
            or manifest.get("game_id") != "game.magic_carpet_2"
            or not manifest.get("packages") or manifest.get("authored_game_workspace_path")):
        raise ValueError(f"expected an original MC2 game manifest at {path}")

    def rebase(row, keys):
        for key in keys:
            if row.get(key) is not None:
                row[key] = relative_to_game(root, (path.parent / row[key]).resolve())

    rebase(manifest, ("gameplay_cache_path", "smoke_replay"))
    rebase(manifest.get("frontend", {}), ("menu_cache_dir", "media_cache_dir", "speech_cache_dir",
                                          "hud_cache_dir", "title_music_path"))
    levels = {}
    catalog = {int(index): slug for index, slug, _ in (
        line.split("\t") for line in MISSION_CATALOG.read_text().splitlines()
        if line and not line.startswith("#")
    )}
    for row in manifest["packages"]:
        rebase(row, ("package_dir", "owner_cache_path", "presentation_cache_path",
                     "authored_workspace_path"))
        source = read_object(root / row["package_dir"] / "manifest.json")
        index = source["level"]["internal"]
        if index not in catalog or catalog[index] in levels:
            raise ValueError(f"invalid or duplicate MC2 mission in {row['package_dir']}")
        levels[catalog[index]] = (row, source["package_sha256"])
    return manifest, levels


def target_missions(value, role, levels):
    if value == "all":
        return tuple(levels)
    missions = [value] if isinstance(value, str) else value
    if (not isinstance(missions, list) or not missions
            or not all(isinstance(mission, str) for mission in missions)
            or len(missions) != len(set(missions))):
        raise ValueError(f'{role} needs a mission ID, a list of distinct mission IDs, or "all"')
    if unknown := set(missions) - levels.keys():
        raise ValueError(f"missions for {role} missing from the base game: {', '.join(sorted(unknown))}")
    return missions


def requested_assets(root, bindings, levels):
    assets = {}
    plans = {}
    for binding in bindings:
        if not isinstance(binding, dict) or set(binding) != {"asset", "role", "missions"}:
            raise ValueError("each asset binding needs asset, role and missions")
        role = binding["role"]
        kind = ASSET_KINDS.get(role.partition(".")[0]) if isinstance(role, str) else None
        if kind is None:
            raise ValueError(f"expected a presentation or audio role, got {role!r}")
        missions = target_missions(binding["missions"], role, levels)
        path = (root / binding["asset"]).resolve()
        if not path.is_relative_to(root) or not path.is_file():
            raise ValueError(f"expected a regular asset file inside the game directory: {path}")
        if path not in assets:
            with path.open("rb") as file:
                data = file.read(MAX_ASSET_BYTES + 1)
            if len(data) > MAX_ASSET_BYTES:
                raise ValueError(f"asset exceeds the workspace artifact budget: {path}")
            assets[path] = (digest(data), data)
        identity, data = assets[path]
        for mission in missions:
            roles = plans.setdefault(mission, {})
            if role in roles:
                raise ValueError(f"{mission} binds {role} twice")
            roles[role] = (kind, identity, data)
    return plans


def command(cli, operation, *arguments):
    reply = subprocess.run([str(cli), "game", operation, *map(str, arguments)],
                           check=False, capture_output=True, text=True, timeout=120)
    try:
        envelope = json.loads(reply.stdout)
    except ValueError as error:
        raise ValueError(f"{operation}: {reply.stderr.strip() or reply.stdout.strip()}") from error
    if reply.returncode or not envelope.get("ok"):
        raise ValueError(f"{operation}: {json.dumps(envelope.get('errors', envelope))}")
    return envelope["data"]


def workspace_snapshot(source):
    # WorkspaceStore keeps the complete retained graph in its atomically
    # published state file.
    state = source / WORKSPACE_STATE
    if not state.is_file() or state.is_symlink():
        raise ValueError(f"missing regular mission workspace state {state}")
    return state.read_bytes()


def sync_file(path, data):
    with path.open("wb") as file:
        file.write(data)
        file.flush()
        os.fsync(file.fileno())


def sync_directory(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def copy_workspace(state, target):
    target.mkdir(parents=True)
    sync_file(target / WORKSPACE_STATE, state)


def rollback_assets(cli, workspace, prior, key):
    inspection = command(cli, "inspect", "--workspace", workspace)["workspace"]
    command(cli, "rollback", "--workspace", workspace,
            "--expected-definition-hash", inspection["active_definition_hash"],
            "--expected-definition-revision", inspection["active_definition_revision"],
            "--source-transaction", prior, "--idempotency-key", key)


def apply_assets(cli, workspace, roles, key, scratch):
    artifacts = {}
    bindings = []
    for role, (kind, identity, data) in sorted(roles.items()):
        artifact_id = f"asset.game.{kind}.sha_{identity}"
        artifacts[artifact_id] = (kind, identity, data)
        bindings.append(dict(operation="bind_authored_asset", slot=role, artifact=artifact_id))
    imports = [dict(operation="import_authored_asset", artifact=artifact_id,
                    asset=dict(kind=kind, content_address="sha256:" + identity,
                               bytes=list(data)))
               for artifact_id, (kind, identity, data) in sorted(artifacts.items())]
    operations = scratch / "operations.json"
    operations.write_bytes(encode(imports + bindings))
    proposal = command(cli, "set", "--workspace", workspace, "--idempotency-key", key,
                       "--timing", "session_reset", "--changes", operations)["change_set"]
    change_set = scratch / "change-set.json"
    change_set.write_bytes(encode(proposal))
    validation = command(cli, "validate", "--workspace", workspace,
                         "--change-set", change_set)["validation"]
    if not validation["accepted"]:
        raise ValueError(f"asset binding rejected: {json.dumps(validation['diagnostics'])}")
    result = command(cli, "apply", "--workspace", workspace, "--change-set", change_set,
                     "--validation-receipt", validation["receipt_hash"])
    return result["receipt"]["transaction_id"]


def active_publication(manifest, revisions):
    if not manifest.is_file():
        return None, {}
    current = digest(manifest.read_bytes())
    for path in revisions.glob("*/publication.json"):
        receipt = read_object(path)
        if receipt["manifest_sha256"] == current:  # ubs:ignore — public manifest content hash.
            return current, receipt["missions"]
    raise ValueError(f"{manifest} is not a publication of this directory")


def publish(root, cli):
    root = root.resolve(strict=True)
    revisions = root / PUBLICATIONS
    revisions.mkdir(exist_ok=True)
    with (revisions / ".lock").open("ab") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        declaration = read_object(root / DECLARATION)
        if (set(declaration) != {"schema", "base_manifest", "bindings"}
                or declaration["schema"] != "mc2-game-assets/v1"
                or not isinstance(declaration["bindings"], list)):
            raise ValueError(f"invalid MC2 asset declaration in {root / DECLARATION}")
        base = (root / declaration["base_manifest"]).resolve(strict=True)
        selected = root / MANIFEST
        if base == selected.resolve():
            raise ValueError("the base manifest must be separate from the published game-manifest.json")
        manifest, levels = source_game(root, base, cli)
        plans = requested_assets(root, declaration["bindings"], levels)
        previous_digest, old_missions = active_publication(selected, revisions)
        if missing := old_missions.keys() - levels.keys():
            raise ValueError(f"base game no longer provides retained missions: {', '.join(sorted(missing))}")
        return publish_revision(root, cli, manifest, levels, plans, revisions, previous_digest, old_missions)


def publish_revision(root, cli, manifest, levels, plans, revisions, previous_digest, old_missions):
    idempotency_key = "assets-" + uuid4().hex
    destination = revisions / idempotency_key
    missions = {}
    with tempfile.TemporaryDirectory(prefix=".stage-", dir=revisions) as temporary:
        scratch = Path(temporary)
        stage = scratch / "revision"
        stage.mkdir()
        for mission in sorted(plans.keys() | old_missions.keys()):
            row, package = levels[mission]
            workspace = stage / mission
            roles = plans.get(mission, {})
            old = old_missions.get(mission)
            role_hashes = {role: identity for role, (_, identity, _) in roles.items()}
            transaction = None
            try:
                source = row.get("authored_workspace_path")
                source_snapshot = workspace_snapshot(root / source) if source else None
                base_state = digest(source_snapshot) if source_snapshot is not None else None
                if old is not None:
                    if old["package_sha256"] != package:
                        raise ValueError("the base owner package changed")
                    if old["base_state_sha256"] != base_state:
                        raise ValueError("the base mission workspace changed since these assets were first published")
                    if role_hashes == old["roles"]:
                        row["authored_workspace_path"] = old["workspace"]
                        missions[mission] = old
                        continue
                    copy_workspace(workspace_snapshot(root / old["workspace"]), workspace)
                    transaction = old["transaction"]
                    if transaction is not None:
                        rollback_assets(cli, workspace, transaction, idempotency_key + "-reset")
                        transaction = None
                elif source_snapshot is not None:
                    copy_workspace(source_snapshot, workspace)
                else:
                    arguments = ["--workspace", workspace, "--workspace-id", mission,
                                 "--campaign-package", root / row["package_dir"]]
                    if cache := row.get("owner_cache_path"):
                        arguments.extend(["--owner-cache", root / cache])
                    command(cli, "workspace-create", *arguments)
                if roles:
                    transaction = apply_assets(cli, workspace, roles, idempotency_key, scratch)
            except (OSError, ValueError, subprocess.SubprocessError) as error:
                raise ValueError(f"{mission}: {error}") from error
            path = str((destination / mission).relative_to(root))
            row["authored_workspace_path"] = path
            missions[mission] = dict(package_sha256=package, base_state_sha256=base_state,
                                     workspace=path, transaction=transaction, roles=role_hashes)
        data = encode(manifest)
        identity = digest(data)
        if identity == previous_digest:  # ubs:ignore — public manifest content hash.
            return root / MANIFEST
        staged_manifest = scratch / MANIFEST
        sync_file(staged_manifest, data)
        sync_file(stage / "publication.json", encode(dict(manifest_sha256=identity, missions=missions)))
        sync_directory(stage)
        stage.rename(destination)
        try:
            sync_directory(revisions)
            staged_manifest.replace(root / MANIFEST)
        except OSError:
            shutil.rmtree(destination)
            raise
        sync_directory(root)
    return root / MANIFEST


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--sim-cli", type=Path, default=DEFAULT_CLI)
    args = parser.parse_args()
    try:
        print(publish(args.directory, args.sim_cli.resolve()))
    except (OSError, TypeError, KeyError, ValueError, subprocess.SubprocessError) as error:
        parser.exit(1, f"Cannot publish assets for {args.directory}: {error}\n")


if __name__ == "__main__":
    main()
