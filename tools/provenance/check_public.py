"""Run the portable regression checks from a source checkout without retail data."""

from pathlib import Path
import subprocess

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


def main():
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
