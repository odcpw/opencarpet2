"""Shared allowlist and runtime packaging for the three offline players."""
import json
from pathlib import Path
import shutil
import subprocess

SOURCES = [
    "LICENSE-MIT", "LICENSE-APACHE", "NOTICE.md", "games/mc2/game-manifest.json",
    "tools/launcher/application.py", "tools/launcher/launcher.py", "tools/launcher/window.py", "tools/launcher/carpet.svg",
    "tools/import/install_campaign.py", "tools/import/portable_io.py", "tools/import/clean_level_exporter.py",
    "tools/import/retail_disc.py", "tools/import/retail_guest.py", "tools/import/retail_multiplayer_reset.py",
    "tools/import/asset-cache/*.py", "tools/import/asset-cache/data/*.json",
    "tools/import/asset-closure/build_closure.py", "tools/import/asset-closure/trace_format.py",
    "crates/sim-core/src/campaign/mc2_secret_portals.tsv",
    "crates/sim-core/src/campaign/backend/runtime_catalog.tsv",
    "crates/sim-core/src/campaign/backend/multiplayer_catalog.tsv",
    "clients/browser/original_*.py", "clients/browser/authored_bridge.py",
    "clients/browser/boot_bridge.py", "clients/browser/coop_wingman.py",
]


def copy(source, destination):
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)
    destination.chmod(0o755 if Path(source).stat().st_mode & 0o111 else 0o644)


def rust_licenses(licenses, triple):
    inventory = set()
    for project in ("clients/desktop", "tools/import/retail-guest", "crates/sim-lobby"):
        metadata = json.loads(subprocess.check_output([
            "cargo", "metadata", "--locked", "--format-version=1", "--filter-platform=" + triple,
            "--manifest-path", project + "/Cargo.toml",
            *(["--features", "browser-frontend"] if project == "clients/desktop" else []),
        ]))
        # Workspace metadata includes unrelated tools. Follow the package
        # selected by --manifest-path and only its target dependencies.
        nodes = {node["id"]: node["dependencies"] for node in metadata["resolve"]["nodes"]}
        pending = [metadata["resolve"]["root"]]
        reachable = set()
        while pending:
            key = pending.pop()
            if key not in reachable:
                reachable.add(key)
                pending.extend(nodes[key])
        for package in metadata["packages"]:
            if not package["source"] or package["id"] not in reachable:
                continue
            name = package["name"] + "-" + package["version"]
            inventory.add(f'{name}  {package["license"]}')
            source = Path(package["manifest_path"]).parent
            for path in source.iterdir():
                if path.is_file() and path.name.lower().startswith(("license", "copyright", "copying", "notice")):
                    copy(path, licenses / "rust" / name / path.name)
    (licenses / "rust.txt").write_text("\n".join(sorted(inventory)) + "\n")


def python_unix(bundle, python):
    target = bundle / "runtime"
    lib = python.resolve().parents[1] / "lib"
    copy(python, target / "bin/python3")
    for name in ("tcl9", "tcl9.0", "tk9.0", "python3.13"):
        shutil.copytree(lib / name, target / "lib" / name, ignore=shutil.ignore_patterns(
            "site-packages", "__pycache__", "*.pyc", "idlelib", "turtledemo", "ensurepip",
            "test", "tests", "_dbm*.so", "config-*"))
    # uv configures the managed interpreter for the builder's installation
    # prefix. Resolve those same entries from the extracted interpreter.
    config, = (target / "lib/python3.13").glob("_sysconfigdata_*.py")
    config.write_text(config.read_text().replace(str(lib.parent), "@RUNTIME@") + """
import sys
build_time_vars = {
    key: value.replace("@RUNTIME@", sys.base_prefix) if isinstance(value, str) else value
    for key, value in build_time_vars.items()
}
""")


def game_files(bundle, web, platform, triple):
    tracked = subprocess.check_output(["git", "ls-files", "-z", "--", *SOURCES]).decode().split("\0")
    for name in filter(None, tracked):
        path = Path(name)
        # git pathspec wildcards can match nested test subdirectories.
        if any(path.match(pattern) for pattern in SOURCES):
            copy(path, bundle / path)
    copy("tools/launcher/PLAY.md", bundle / "PLAY.md")
    revision = subprocess.check_output(["git", "rev-parse", "--short=10", "HEAD"], text=True).strip()
    (bundle / "VERSION").write_text(f"{platform}   ·   {revision}\n", encoding="utf-8")
    site = Path("target/release/web")
    shutil.copytree(site, bundle / site)
    html = bundle / site / "original.html"
    html.write_text(html.read_text().replace('<html lang="en">', '<html lang="en" data-standalone>'))
    licenses = bundle / "licenses"
    for package in ("three", "@bjorn3/browser_wasi_shim"):
        for path in (web / "node_modules" / package).glob("LICENSE*"):
            copy(path, licenses / package / path.name)
    rust_licenses(licenses, triple)
