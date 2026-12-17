# Preparing the public source trees

Run the exporters from the development checkout. They build new Git repositories
from the regular files selected in the current commit. They ignore uncommitted
changes, links, submodules, generated output, private data, the website and the
previous history. Each candidate has one commit and no remote. Review the result
before creating a release or configuring a remote.

For the live OpenCarpet2 repository, pass both
`--pages-workflow .github/workflows/pages.yml` and
`--desktop-workflow .github/workflows/desktop.yml` to `export_public_repo.py`.
Each file must match its reviewed digest. The exporter excludes all other
workflows. CarpetEngine has no site deployment.

For updates, review the tree difference against public main. Apply the
approved tree as one new commit on that branch and keep the published
tags intact. Build all four downloads from the same new tag. Once the
release is available, run the **Verify published desktop downloads**
workflow on that tag. It verifies the archive and embedded revision on
each target OS, launches SDL with virtual devices and plays the original
Salt Meadow sample. It needs no retail files. Check input, sound devices,
desktop integration and installation with a local campaign separately.
The Pages workflow checks the download links and checksums are available
before deploying the site.

## Rehearse a cut

Use a new destination outside the development checkout. The example creates
both candidates under a sibling build directory. The export tools refuse to
overwrite a populated directory.

```sh
set -eu
python3 -B tools/provenance/test_public_boundary.py
python3 -B -m unittest discover -s tools/provenance
mkdir -p ../target
stage=$(mktemp -d "$(realpath ../target)/public.XXXXXXXX")
git rev-parse HEAD > "$stage/source-revision"
python3 -B tools/provenance/export_public_repo.py "$stage/opencarpet2"
python3 -B tools/provenance/export_carpetengine_repo.py "$stage/carpetengine"
for name in opencarpet2 carpetengine; do
  repo="$stage/$name"
  git -C "$repo" rev-parse HEAD
  test "$(git -C "$repo" rev-list --count HEAD)" = 1
  test -z "$(git -C "$repo" status --porcelain)"
  test -z "$(git -C "$repo" remote)"
done
```

On Linux with Bubblewrap, verify the source tree before generating builds or
installing dependencies inside it.

```sh
python3 -B tools/provenance/test_public_sandbox.py
APPROVED_PUBLIC_ROOT="$stage/opencarpet2" tools/provenance/run-public-sandbox \
  "$stage/opencarpet2" /bin/sh -c 'test -x play && test ! -e private'
```

The [asset manifest](public-asset-manifest.json) records original assets and
their hashes. The [policy](public-boundary-policy.json) checks names, content,
file signatures and private markers. Review new asset sources, dependency
licenses and compatibility tables separately. A passing file scan cannot
establish how a table was produced.

## Check the exported game

In a disposable copy of OpenCarpet2, run the following checks with no campaign
installed. The standalone smoke tests exercise the client and Rust simulation.

```sh
cargo build --locked --release -p sim-cli -p sim-lobby -p sim-capi
cargo build --locked --release --manifest-path clients/desktop/Cargo.toml --features browser-frontend
pnpm --dir clients/browser install --frozen-lockfile
pnpm --dir clients/browser build:players
python3 games/salt-meadow/build_sample.py
python3 games/sky-citadel/build_vertical_slice.py --sim-cli target/release/sim-cli
./play desktop --game games/salt-meadow/game-manifest.json --smoke-game
./play desktop --game games/sky-citadel/game-manifest.json --smoke-game
cargo test --locked -p sim-session -p sim-definition -p sim-net -p sim-lobby
cargo test --locked -p sim-core --test game_definition_v1 independent_
```

Record the full workspace and browser results separately with
`python3 tools/provenance/check_public.py --compatibility`. This runs both
suites, reports missing inputs and returns failure if either suite fails.
Several compatibility suites
still require owner-only campaign packages or development fixtures. Investigate
assertions independently of missing inputs. Keep private fixtures out of Git.

For testing with an installed campaign, follow the
[installer checks](../launcher/README.md#testing) and the
[two-browser co-op check](../../crates/sim-lobby/README.md).
