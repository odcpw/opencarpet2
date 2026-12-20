"""Run an unpacked release on its target OS with the original Salt Meadow sample."""
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def run(*args, **options):
    print("+", *(str(arg) for arg in args), flush=True)
    subprocess.run(args, check=True, timeout=120, **options)


def check(package, work):
    checksum, name = Path(str(package) + ".sha256").read_text().split()
    with package.open("rb") as source:
        if name.lstrip("*") != package.name or hashlib.file_digest(source, "sha256").hexdigest() != checksum:
            raise ValueError("Download checksum mismatch")
    windows = sys.platform == "win32"
    mac = sys.platform == "darwin"
    arm = platform.machine().lower() in ("arm64", "aarch64")
    if mac and arm != ("arm64" in package.name):
        raise ValueError("Use the archive built for this Mac")
    if windows:
        run("tar.exe", "-xf", package, "-C", work)
    elif mac:
        run("ditto", "-x", "-k", package, work)
    else:
        with tarfile.open(package) as archive:
            archive.extractall(work, filter="data")
    app = work / ("OpenCarpet2.app" if mac else "OpenCarpet2")
    root = app / "Contents/Resources" if mac else app
    suffix = ".exe" if windows else ""
    entry = app / "Contents/MacOS/OpenCarpet2" if mac else root / ("OpenCarpet2" + suffix)
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    if (root / "VERSION").read_text(encoding="utf-8").split()[-1] != revision[:10]:
        raise ValueError("The player was built from a different revision")
    if mac:
        run("codesign", "--verify", "--strict", "--verbose=2", app)
    else:
        for path, expected in json.loads((root / "application.json").read_bytes()).items():
            with (root / path).open("rb") as source:
                if hashlib.file_digest(source, "sha256").hexdigest() != expected:
                    raise ValueError(f"Damaged application file {path}")
    run(entry, "--help", cwd=work)
    # No game files, display server, sound card or user profile are required.
    env = dict(os.environ, SDL_VIDEODRIVER="dummy", SDL_AUDIODRIVER="dummy",
               MC_REPO_ROOT=str(root), XDG_DATA_HOME=str(work / "profile"))
    if sys.platform == "linux":
        env["LD_LIBRARY_PATH"] = str(root / "runtime/lib")
    player = root / "target/release" / ("magiccarpet2-desktop" + suffix)
    run(player, "--smoke-sdl", cwd=work, env=env)
    # Only write a test image on disposable hosted runners.
    if os.environ.get("GITHUB_ACTIONS") == "true" and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted":
        prefix = ["xvfb-run", "-a"] if sys.platform == "linux" else []
        run(*prefix, player, "--smoke-clipboard", cwd=work, env=env)
    sample = ROOT / "games/salt-meadow"
    run(sys.executable, "-B", sample / "build_sample.py", cwd=ROOT)
    run(player, "--game", sample / "game-manifest.json", "--smoke-game", cwd=work, env=env)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="Carpet release ") as directory:
        check(Path(sys.argv[1]).resolve(strict=True), Path(directory).resolve())
