"""Run portable checks or the complete, fixture-dependent compatibility suite."""

import argparse
from pathlib import Path
import subprocess
import re

ROOT = Path(__file__).resolve().parents[2]
BROWSER = ROOT / "clients/browser"
# The full compatibility suite is a separate job. Keep new browser tests
# enabled by default, and name each external dependency explicitly.
EXTERNAL = {
    "original-hud.test.ts": "installed HUD and environment caches",
    "modern-world-objects.test.ts": "generated terrain and object layout",
    "custom-package-foundation.contract.test.ts": "session host and published workspaces",
    "neutral-session.contract.test.ts": "session host and native plugin",
    "semantic-fireball.contract.test.ts": "session host and fireball workspace",
    "semantic-flight.contract.test.ts": "session host and flight workspace",
    "semantic-goat-policy.contract.test.ts": "session host and policy workspace",
    "semantic-presentation-asset.contract.test.ts": "session host and asset workspaces",
}


def run(*args, cwd=ROOT):
    print("+", *args, flush=True)
    subprocess.run(args, cwd=cwd, check=True)


def check_authored_dependencies():
    """Guard direct imports at the authored-world boundary, including nested Rust use groups."""
    forbidden = re.compile(r"\b(?:campaign|mc2(?:_\w+)?|adapter)\s*::|::\s*(?:campaign|mc2(?:_\w+)?|adapter)\b")
    paths = [ROOT / "crates/sim-definition/src/authored_world.rs",
             *(ROOT / "crates/sim-core/src/authored_world").rglob("*.rs")]
    for path in paths:
        code = re.sub(r"//[^\n]*|/\*.*?\*/", "", path.read_text(), flags=re.S)
        if match := forbidden.search(code):
            line = code.count("\n", 0, match.start()) + 1
            raise SystemExit(f"Authored runtime imports campaign adapter at {path.relative_to(ROOT)} line {line}")
    print("Authored package and session dependency check passed", flush=True)


def main():
    check_authored_dependencies()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compatibility", action="store_true",
                        help="run all Rust and browser tests, including installed campaign and host checks")
    if parser.parse_args().compatibility:
        # Run both suites even when one fails. Missing inputs must remain
        # visible to the maintainer validating a release.
        rust = subprocess.run(["cargo", "test", "--locked", "--workspace", "--no-fail-fast"], cwd=ROOT)
        tests = [str(p.relative_to(BROWSER)) for p in sorted((BROWSER / "tests").glob("*.test.ts"))]
        if not tests:
            raise SystemExit("No browser tests found")
        browser = subprocess.run(["node", "--test", *tests], cwd=BROWSER)
        if rust.returncode or browser.returncode:
            raise SystemExit(f"Compatibility checks failed (Rust {rust.returncode}, browser {browser.returncode})")
        return

    packages = ("sim-definition", "sim-session", "sim-input", "sim-net", "sim-lobby",
                "sim-ai-policy", "sim-arena-wasm", "sim-collision", "sim-music")
    run("cargo", "test", "--locked", *(f"--package={p}" for p in packages))
    run("cargo", "test", "--locked", "-p", "sim-core", "--test", "game_definition_v1", "independent_")
    run("pnpm", "build:players", cwd=BROWSER)
    tests = []
    for path in sorted((BROWSER / "tests").glob("*.test.ts")):
        if path.name in EXTERNAL:
            print(f"Separate check for {path.name} requires {EXTERNAL[path.name]}", flush=True)
        else:
            tests.append(str(path.relative_to(BROWSER)))
    if not tests:
        raise SystemExit("No browser tests found")
    run("node", "--test", *tests, cwd=BROWSER)


if __name__ == "__main__":
    main()
