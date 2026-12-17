"""Build an independent, private, transactional campaign from owner files."""
from concurrent.futures import ProcessPoolExecutor, as_completed
import hashlib
import json
import multiprocessing
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import uuid

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path[:0] = [str(HERE), str(HERE / "asset-cache"), str(HERE / "asset-closure")]
import build_cache
import build_campaign_menu_cache
import build_closure
import build_media_cache
import build_speech_cache
import environment_materials as materials
import night_hud
import retail_catalog
from clean_level_exporter import (RetailFiles, build_multiplayer_bundle, build_source_bundle,
                                  json_bytes, mission_catalog, multiplayer_catalog, receipt, write_bundle)
from retail_disc import stage_source
from portable_io import EXE, NO_WINDOW, WINDOWS, exclusive, sync_path
from retail_multiplayer_reset import retail_image, runtime_package

DESKTOP = ROOT / ("target/release/magiccarpet2-desktop" + EXE)
LIBRARY = ROOT / "target/release" / {
    "win32": "mc2_frontend.dll", "darwin": "libmc2_frontend.dylib",
}.get(sys.platform, "libmc2_frontend.so")
MANIFEST = "game-manifest.json"
RECEIPTS = "installation.json"


def load(path):
    return json.loads(path.read_bytes())


def digest(path):
    with path.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def build_package(cd, mission, destination, participants=1):
    retail = RetailFiles(cd)
    image = retail_image((cd / "NETHERW.EXE").read_bytes())
    if participants == 1:
        bundle = build_source_bundle(retail, mission)
    else:
        # All three roster sizes start from the same immutable authored map.
        source = destination.parent.parent
        bundle = {p.name: p.read_bytes() for p in source.iterdir() if p.is_file()}
    package = runtime_package(retail, mission, bundle, image, participants)
    write_bundle(destination / "package", package)
    # The active palette and material banks can be shared across missions.
    return mission.map_type, bool(package["authored-level.bin"][4] & 2)


def stage_arenas(retail, stage):
    """Keep network starts separate from the ordered solo campaign."""
    directory = stage / "multiplayer"
    directory.mkdir()
    for mission in multiplayer_catalog().values():
        source = directory / mission.semantic_id
        write_bundle(source, build_multiplayer_bundle(retail, mission))
        for players in (2, 3, 4):
            location = source / "rosters" / str(players)
            location.mkdir(parents=True)
            yield mission, players, location


def build_frontend(cd, speech, catalog, stage):
    frontend = stage / "frontend"
    frontend.mkdir()
    if speech:
        # Only move our own freshly extracted tracks, never an owner directory.
        build_speech_cache.build(speech, frontend / "speech", move_staged=speech == stage.parent / "tracks")
    else:
        (frontend / "speech").mkdir()
        (frontend / "speech/no-cd-audio").touch()
    night_hud.build_staged_cache(cd, catalog, frontend / "hud")
    build_campaign_menu_cache.build(cd, frontend / "menu")
    build_media_cache.build(cd, frontend / "media")


def build_gameplay(cd, stage):
    root = stage / "gameplay"
    (root / "gameplay").mkdir(parents=True)
    outputs = []
    for ext in ("DAT", "TAB"):
        source = f"DATA/BUILD0-0.{ext}"
        path = f"gameplay/DATA_BUILD0-0.{ext}.bin"
        data = (cd / source).read_bytes()
        (root / path).write_bytes(data)
        outputs.append(dict(path=path, **receipt(data), selector_kind="file_root",
                            source_path=source, source_asset_ids=["owner_data:" + source]))
    (root / "manifest.json").write_bytes(json_bytes({
        "schema": "mc2-desktop-castle-build-cache/v1", "outputs": outputs,
    }))


def bind_environment(template, mission, catalog, cd):
    """Share immutable bank data, regenerating all mission-specific identities."""
    root = mission / "environment"
    source = template / "environment"
    closure = build_closure.build_environment_closure(mission / "package", catalog, cd)
    manifest = load(source / "manifest.json")
    profile = closure["profile"]
    varying = {"external_level", "internal_level", "campaign_package_sha256",
               "owner_export_package_sha256", "terrain_graphics_flags"}
    if any(profile[key] != value for key, value in manifest["profile"].items() if key not in varying):
        raise ValueError("Cannot share different environment banks")
    root.mkdir()
    for row in manifest["outputs"]:
        relative = row["path"]
        target = root / relative
        target.parent.mkdir(exist_ok=True, parents=True)
        if relative == "materials/closure.json":
            data = materials.canonical(closure)
        elif relative in ("materials/descriptor.json", "audio/descriptor.json"):
            data = materials.canonical(dict(load(source / relative), profile=profile))
        else:
            try:
                os.link(source / relative, target)
            except OSError:
                shutil.copyfile(source / relative, target)
            continue
        target.write_bytes(data)
        row.update(receipt(data))
    manifest.update(profile=profile, closure_sha256=closure["closure_sha256"],
                    cache_content_sha256=materials.content_identity(manifest["outputs"]))
    del manifest["manifest_payload_sha256"]
    manifest["manifest_payload_sha256"] = materials.digest(materials.canonical(manifest))
    (root / "manifest.json").write_bytes(materials.canonical(manifest))
    materials.validate(root)


def build_bank(cd, mission, catalog):
    build_cache.build_environment_material_cache(cd, mission / "package", catalog, mission / "environment")


def write_manifest(stage, missions):
    game = load(ROOT / "games/mc2" / MANIFEST)
    game["gameplay_cache_path"] = "gameplay"
    game["save_namespace"] = "opencarpet2-campaign"
    game["frontend"].update(menu_cache_dir="frontend/menu", media_cache_dir="frontend/media",
                            speech_cache_dir="frontend/speech", hud_cache_dir="frontend/hud",
                            title_music_path="frontend/media/audio/music-4.wav")
    game["packages"] = []
    for mission in missions:
        root = "campaign/" + mission.semantic_id
        game["packages"].append(dict(package_dir=root + "/package",
                                     owner_cache_path=root + "/environment",
                                     presentation_cache_path=root + "/environment"))
    (stage / MANIFEST).write_bytes(json_bytes(game))


def compile_campaign(cd, speech, work, stage, report):
    for filename in ("DATA/SCREENS/HSCREEN0.DAT", "SOUND/MUSIC.DAT", "SOUND/SOUND.DAT",
                     "INTRO/INTRO.DAT", "LANGUAGE/L1.TXT", "NETHERW.EXE"):
        if not (cd / filename).is_file():
            raise ValueError(f"Missing {filename}. Choose the complete English game installation.")
    retail = RetailFiles(cd)
    retail_image((cd / "NETHERW.EXE").read_bytes())
    missions = list(mission_catalog().values())
    for mission in missions:
        retail.archive.level(mission)
    catalog = work / "catalog.json"
    report(4, "Checking texture, sprite and sound banks")
    retail_catalog.build(cd, catalog)
    build_gameplay(cd, stage)
    report(5, "Building the campaign. This can take several minutes.")
    workers = min(6, max(1, (os.cpu_count() or 2) - 1))
    # Spawned Windows workers bypass subprocess's CREATE_NO_WINDOW. Use the
    # bundled GUI interpreter only for these workers, keeping CLI output intact.
    worker = ROOT / "runtime/pythonw.exe"
    if WINDOWS and worker.is_file() and Path(sys.executable).parent == worker.parent:
        multiprocessing.set_executable(str(worker))
    with ProcessPoolExecutor(max_workers=workers) as pool:
        frontend = pool.submit(build_frontend, cd, speech, catalog, stage)
        jobs = {}
        for mission in missions:
            location = stage / "campaign" / mission.semantic_id
            location.mkdir(parents=True)
            jobs[pool.submit(build_package, cd, mission, location)] = (location, mission, 1)
        for mission, players, location in stage_arenas(retail, stage):
            jobs[pool.submit(build_package, cd, mission, location, players)] = (location, mission, players)
        templates = {}
        others = []
        count = 0
        try:
            for job in as_completed([frontend, *jobs]):
                result = job.result()
                if job is frontend:
                    continue
                location, mission, players = jobs[job]
                if result not in templates:
                    templates[result] = (location, pool.submit(build_bank, cd, location, catalog))
                else:
                    others.append((templates[result][0], location))
                name = mission.semantic_id.split(".")[-1].replace("_", " ").title()
                if players > 1:
                    name += f" · PvP for {players}"
                count += 1
                report(5 + 60 * count // len(jobs), f"Prepared {name}  ·  {count} of {len(jobs)}")
                if count == len(jobs) and not frontend.done():
                    report(66, "Rendering campaign music and checking the menu")
            for count, (_, job) in enumerate(templates.values(), 1):
                job.result()
                report(66 + 10 * count // len(templates), f"Checked environment {count} of {len(templates)}")
            bindings = [pool.submit(bind_environment, base, location, catalog, cd) for base, location in others]
            for count, job in enumerate(as_completed(bindings), 1):
                job.result()
                report(76 + 16 * count // len(bindings), "Linking shared terrain, sound and animation banks")
        except BaseException:
            # Finish running decoders before releasing their private scratch tree.
            pool.shutdown(wait=True, cancel_futures=True)
            raise
    write_manifest(stage, missions)


def inventory(root):
    files = {}
    by_inode = {}
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise ValueError("Unexpected symbolic link in campaign data")
        if not path.is_file() or path == root / RECEIPTS:
            continue
        stat = path.stat()
        key = (stat.st_dev, stat.st_ino)
        if key not in by_inode:
            by_inode[key] = digest(path)
        files[path.relative_to(root).as_posix()] = by_inode[key]
    return files


def player_environment():
    env = dict(os.environ, MC_REPO_ROOT=str(ROOT))
    runtime = ROOT / "runtime/lib"
    if sys.platform.startswith("linux") and runtime.is_dir():
        env["LD_LIBRARY_PATH"] = os.pathsep.join(filter(None, (str(runtime), env.get("LD_LIBRARY_PATH"))))
    return env


def smoke(root, work):
    check = subprocess.run([DESKTOP, "--game", root / MANIFEST, "--smoke-game", "--check-missions"], cwd=ROOT,
                           env=dict(player_environment(), TMPDIR=str(work), TEMP=str(work), TMP=str(work),
                                    XDG_DATA_HOME=str(work), MC2_STANDALONE="1"),
                           creationflags=NO_WINDOW, encoding="utf-8", errors="replace", stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=900)
    if (check.returncode or "SMOKE PASSED" not in check.stdout
            or "All 30 campaign missions opened and advanced" not in check.stdout):
        raise ValueError("Campaign startup check failed. " + check.stdout[-750:])
    if (root / "multiplayer").is_dir():
        # Run the actual browser admission check without starting a listener.
        # Old campaign-only installations remain usable until reinstalled.
        check = subprocess.run([sys.executable, "-EsB", "-X", "utf8", ROOT / "clients/browser/original_bridge.py",
                                "--library", LIBRARY, "--game", root / MANIFEST, "--check-multiplayer"], cwd=ROOT,
                               env=dict(player_environment(), XDG_DATA_HOME=str(work), MC2_STANDALONE="1"),
                               creationflags=NO_WINDOW, encoding="utf-8", errors="replace",
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300)
        if check.returncode or "Verified 10 PvP maps" not in check.stdout:
            raise ValueError("Multiplayer startup check failed. " + check.stdout[-750:])


def verify(root):
    expected = load(root / RECEIPTS)
    if expected["schema"] != "opencarpet2-install/v1" or expected["files"] != inventory(root):
        raise ValueError("Campaign files changed or are missing. Reinstall from the original game.")
    if len(load(root / MANIFEST)["packages"]) != 30:
        raise ValueError("Expected all 30 missions")


def current(home):
    link = home / "current"
    if WINDOWS:
        if not link.exists():
            return None
        if not link.is_file() or link.is_symlink() or link.stat().st_size > 64:
            raise ValueError("Invalid campaign pointer")
        name = link.read_text(encoding="ascii").strip()
        if not re.fullmatch("campaign-[0-9a-f]{32}", name):
            raise ValueError("Invalid campaign pointer")
        root = (home / name).resolve(strict=False)
    else:
        if not link.is_symlink():
            return None
        root = link.resolve(strict=False)
    if root.parent != home.resolve() or not re.fullmatch("campaign-[0-9a-f]{32}", root.name):
        raise ValueError("Invalid campaign location")
    return root if (root / MANIFEST).is_file() and (root / RECEIPTS).is_file() else None


def publish(home, stage):
    previous = current(home)
    destination = home / ("campaign-" + uuid.uuid4().hex)
    link = stage.parent / "next"
    for path in (stage / MANIFEST, stage / RECEIPTS, stage):
        sync_path(path)
    if WINDOWS:
        # Standard Windows accounts cannot reliably create directory symlinks.
        link.write_text(destination.name, encoding="ascii")
        sync_path(link)
    else:
        link.symlink_to(destination.name)
    stage.rename(destination)
    try:
        sync_path(home)
        link.replace(home / "current")
    except BaseException:
        destination.rename(stage)
        raise
    sync_path(home)
    if previous and previous != destination:
        # Only retire a generation whose entire contents are still ours.
        # Keep user additions, interrupted edits and unrecognized data intact.
        try:
            verify(previous)
        except (OSError, ValueError, KeyError, TypeError):
            pass
        else:
            shutil.rmtree(previous, ignore_errors=True)
    return destination


def check_install_space(work):
    # Probe the staging volume itself. The prepared campaign shares ~120,000
    # repeated bank files when possible. Copying them needs much more room.
    probe = work / "link-test"
    alias = work / "link-alias"
    probe.touch(exist_ok=False)
    try:
        os.link(probe, alias)
    except OSError:
        required = 7
        reason = " This drive needs separate copies of the shared game files."
    else:
        alias.unlink()
        required = 1.5
        reason = ""
    finally:
        probe.unlink()
    if shutil.disk_usage(work).free < required * 1024**3:
        raise ValueError(f"Free at least {required} GiB for installation and temporary files.{reason}")


def install(selected, home, report):
    home.mkdir(parents=True, exist_ok=True, mode=0o700)
    with (home / "install.lock").open("a") as lock:
        exclusive(lock)
        active = home / "current"
        if active.exists() and (active.is_dir() if WINDOWS else not active.is_symlink()):
            raise ValueError(f"Move the existing directory {active} before installing.")
        current(home)  # Validate the managed link before starting any expensive work.
        with tempfile.TemporaryDirectory(prefix=".install-", dir=home) as directory:
            work = Path(directory)
            check_install_space(work)
            stage = work / "campaign"
            report(1, "Opening the original game files")
            cd, speech = stage_source(selected, work)
            # Keep temporary decoder files with the private staging tree.
            previous_tmp = {key: os.environ.get(key) for key in ("TMPDIR", "TEMP", "TMP")}
            os.environ.update(dict.fromkeys(previous_tmp, str(work)))
            previous_dir = tempfile.tempdir
            tempfile.tempdir = None
            try:
                compile_campaign(cd, speech, work, stage, report)
            finally:
                for key, value in previous_tmp.items():
                    if value is None:
                        del os.environ[key]
                    else:
                        os.environ[key] = value
                tempfile.tempdir = previous_dir
            report(93, "Testing 30 missions, 10 PvP maps, audio and save slots")
            smoke(stage, work)
            report(97, "Recording installation checksums")
            (stage / RECEIPTS).write_bytes(json_bytes(dict(schema="opencarpet2-install/v1",
                                                          speech=speech is not None, files=inventory(stage))))
            result = publish(home, stage)
    report(100, "All 30 missions and 10 PvP maps are ready")
    return result
