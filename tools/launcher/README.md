# Building the standalone players

For installation, controls, and bug reports, see [PLAY.md](PLAY.md).

## Linux

Build from the tracked source tree on x86-64 Linux. Use a recent Rust
toolchain with the repository's compiler settings, SDL2 development headers,
GCC, Python 3.11+, uv, Node, pnpm, curl, tar, binutils and rootless Podman.
The build needs network access for its pinned inputs. The resulting archive
installs and plays offline.

```sh
./tools/launcher/build_linux.sh
cd target/distribution
sha256sum --check OpenCarpet2-linux-x86_64.tar.gz.sha256
tar -xzf OpenCarpet2-linux-x86_64.tar.gz
./OpenCarpet2/OpenCarpet2
```

The build compiles Rust with the desktop and guest lockfiles, builds the browser
in a clean staging directory with a frozen pnpm lockfile, and bundles a managed
CPython runtime, SDL2 and Tcl/Tk with Xft.
Only the runtime libraries build inside Podman. No retail data is required
for packaging. The runtime build directory is the only bind mount. Native
libraries target glibc 2.35. The packager checks ELF versions, linked libraries
and the bundled Tcl/Tk versions. Verify the resulting archive on the oldest
supported desktop when changing compilers, libraries or build hosts.

## Windows and macOS

Build on x86-64 Linux with Rust via rustup, Python 3.11+, uv, pnpm, Node,
curl, GNU tar, rootless Podman, Clang, LLVM tools (including llvm-ar, llvm-lipo,
llvm-install-name-tool and llvm-objdump), rsvg-convert and the host libraries
for the MinGW cross compiler. Use the same locked sources as the Linux build.

```sh
./tools/launcher/build_cross.sh windows-x64 macOS-arm64 macOS-x64
cd target/distribution
sha256sum --check OpenCarpet2-*.zip.sha256
```

Pass one platform name for a single archive. The build caches the toolchains
under `target/platforms`, compiles the native player and browser library,
and packages the matching interpreter and SDL runtime. The packager checks
Windows import tables and Mac architectures, dynamic library paths, code
pages and resource hashes. The Mac apps are signed locally with rcodesign.
There is no Developer ID, notarization or Windows publisher signature.

Before public release, test each ZIP on its native OS with a clean account.
Check the start menu or Applications launch, source import, verification,
a browser flight, an SDL flight, a saved slot, a GitHub issue draft and a restart.
The Windows checks under Wine and the Mac package checks are supplementary.

## Private hosting checks

Each archive includes the Rust lobby and uses the same bundled interpreter,
browser files and native library as solo play. The host starts the lobby with a
private pipe. The first line supplies the random password and EOF drops the
server and its campaign processes. The lobby keeps per-room profiles separate.

For a local check, run `OpenCarpet2 --host 127.0.0.1 --entry "Full intro"`.
Set `MC2_TEST_HUB` to its URL and `MC2_TEST_INVITE` to its temporary password.
Run `node clients/browser/tests/hub-coop.mjs` against an empty hub. Repeat on
a fresh hub with `MC2_TEST_GUEST_LOOK=repainted` to check the generated sprite atlas.
Set `MC2_TEST_ARENA=50` through `59` to run a two-human PvP session on that map.
Restart
the hub, update both variables and run `node clients/browser/tests/hub-launch.mjs`.
Keep the password out of logs. These checks use a disposable test installation.

## Installation boundary

The Rust entry point resolves its own location. It runs the same private
installer, health checks and player commands used by the GUI. The import
adapter verifies the GOG setup before extracting two bounded LZMA2 streams.
It checks the disc image and DOS executable. A bounded
Rust interpreter runs the owner's level constructors at install time. The
game executable is never launched by the host. The interpreter receives
memory and register commands through pipes. Only the import adapter reads
selected retail data. Runtime simulation remains in Rust.

The adapter stages 30 campaign packages, ten network maps with a separate
reset for each roster size (2, 3, 4) and four shared material banks. The
browser bridge verifies all 30 network resets through the native loader
without opening a server. The installer runs the first four turns of all 30 missions and checks
the title, audio, HUD and save/load with a temporary desktop profile.
A successful install switches a single `current` pointer, a text file on
Windows and a symbolic link on macOS and Linux. Local drafts and browser and desktop profiles live
outside each campaign generation. A session lock excludes concurrent
reinstalls, checks, and play. A hard power loss can leave an unused
`.install-*` directory without changing the active campaign.

The local HTTP process serves built browser files and the Python bridge to
the Rust player on 127.0.0.1. It checks Host, Origin and the controller cookie
for legacy local reports. The launcher waits for the actual runtime to report ready
before opening the browser. F9 opens a prefilled GitHub issue in a separate tab.
The player reviews and publishes it on GitHub.

## Testing

```sh
python3 -B -m unittest discover -s tools/launcher/tests
python3 -B -m unittest discover -s tools/import/tests
python3 -B -m unittest discover -s clients/browser/tests -p 'test_local_feedback.py'
python3 -B -m unittest discover -s clients/browser/tests -p 'test_menu_pixels.py'
node --test clients/browser/tests/feedback.test.ts
```

After **Add to applications**, the installed build is also available via
`./play launcher`. Verify all installed files and exercise all 30 mission
starts with your own campaign.

```sh
./play launcher --verify
MC2_TEST_CAMPAIGN="${XDG_DATA_HOME:-$HOME/.local/share}/opencarpet2/private/current/campaign" \
  cargo test --locked -p sim-core --test installed_campaign -- --ignored --nocapture
```

For release testing, extract the archive in a directory with spaces, set an
empty data directory, and try both an unsupported input and a supported
GOG or CD installation. Verify browser play in all three looks and the native SDL
player. Check F9 and the console, a restart, and an interrupted reinstall.
Keep local screenshots, source files and reports out of the published archive.

Measure setup space on an empty volume with 4 KiB blocks. Keep the extracted
launcher and read-only owner input on separate mounts. Point the test account's
home and data directory at the empty volume. Sample used blocks every 10 ms
throughout `OpenCarpet2 --install`, including extraction, verification and cleanup.
Subtract the starting usage from the peak and final readings. Counting file
lengths overstates space on drives that share banks across missions.

For a release check, repeat the English GOG setup in a 1536 MiB volume with
hard links, then in a 7 GiB volume where links fail. Both runs must reach
100% and leave a working campaign. These budgets include temporary files
and leave room for filesystem overhead. Large allocation units can use more.

Run the local server regression with a dedicated test installation. Point
`OPENCARPET2_TEST_PLAYER` at the executable inside the extracted folder
or the Mac app's `Contents/MacOS` directory. Point `OPENCARPET2_TEST_DATA`
at the parent of the test installation's `opencarpet2` directory. This is
the XDG data directory on Linux, Local AppData on Windows, or the test
account's `Library/Application Support` folder on macOS.

The test checks all three browser modes on the same port, invitation expiry, session exclusion,
request handling and server shutdown when the launcher closes its pipe.
It also tests background-shell signals on Linux and Mac.

```sh
OPENCARPET2_TEST_PLAYER="$PWD/target/distribution/OpenCarpet2/OpenCarpet2" \
OPENCARPET2_TEST_DATA="$PWD/private/qa/launcher-data" \
  python3 -B -m unittest discover -s tools/launcher/tests -p test_server.py
```
