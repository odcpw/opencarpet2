"""Assemble only allowlisted player files after build_linux.sh."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile

from application import application_files
from bundle import copy, game_files, python_unix

WORK = Path("target/installer")
DIST = Path("target/distribution")
ARCHIVE = DIST / "OpenCarpet2-linux-x86_64.tar.gz"


def runtime(bundle, python):
    python_unix(bundle, python)
    target = bundle / "runtime"
    licenses = bundle / "licenses"
    sdk = WORK / "runtime-src"
    for package, name in (("tcl", "libtcl9.0.so"), ("tk", "libtcl9tk9.0.so")):
        source = sdk / f"{package}-core-9-0-4"
        copy(source / "unix" / name, target / "lib" / name)
        copy(source / "license.terms", licenses / (package + ".txt"))
    sdl = sdk / "SDL2-2.32.10"
    copy(sdl / "build/.libs/libSDL2-2.0.so.0", target / "lib/libSDL2-2.0.so.0")
    copy(sdl / "LICENSE.txt", licenses / "SDL2.txt")
    subprocess.run(["strip", "--strip-unneeded", target / "lib/libSDL2-2.0.so.0"], check=True)


def check_runtime(bundle):
    """Fail packaging if a host-built component changes the Linux baseline."""
    allowed = {
        "ld-linux-x86-64.so.2", "libc.so.6", "libm.so.6", "libz.so.1", "libgcc_s.so.1",
        "libpthread.so.0", "libdl.so.2", "librt.so.1", "libutil.so.1", "libX11.so.6",
        "libXft.so.2", "libXss.so.1", "libfontconfig.so.1",
    }
    lib = bundle / "runtime/lib"
    allowed.update(path.name for path in lib.glob("*.so*"))
    private_paths = (os.fsencode(Path.home()) + b"/", os.fsencode(Path.cwd()) + b"/")
    for path in bundle.rglob("*"):
        if not path.is_file():
            continue
        data = path.read_bytes()
        if any(prefix in data for prefix in private_paths):
            raise ValueError(f"Build machine path in {path.relative_to(bundle)}")
        if not data.startswith(b"\x7fELF"):
            continue
        info = subprocess.check_output(["readelf", "-WdV", path], env=dict(os.environ, LC_ALL="C"), text=True)
        for version in re.findall(r"GLIBC_([0-9.]+)", info):
            if tuple(map(int, version.split("."))) > (2, 35):
                raise ValueError(f"{path.name} needs glibc {version}. Rebuild for glibc 2.35.")
        extra = set(re.findall(r"\(NEEDED\).*?\[(.*?)\]", info)) - allowed
        if extra:
            raise ValueError(f"Unexpected dependencies of {path.name}: {sorted(extra)}")
    # _tkinter resolves the two private DSOs relative to its own location.
    # The matching script libraries must also require exactly that patch level.
    for name, script in (("tcl", "tcl9.0/init.tcl"), ("tk", "tk9.0/tk.tcl")):
        if not re.search(rf"package require -exact {name}\s+9\.0\.4\b", (lib / script).read_text()):
            raise ValueError(f"Unexpected {name} script version")
    subprocess.run([bundle / "runtime/bin/python3", "-IB", "-c",
                    "import sys, sysconfig, tkinter; "
                    "assert sysconfig.get_config_var('BINDIR') == sys.base_prefix + '/bin'; "
                    "assert tkinter.Tcl().eval('info patchlevel') == '9.0.4'"],
                   env=dict(os.environ, TCL_LIBRARY=str(lib.resolve() / "tcl9.0")), check=True)


def assemble(bundle, python, web):
    game_files(bundle, web, "Linux x86-64", "x86_64-unknown-linux-gnu")
    for name in ("magiccarpet2-desktop", "libmc2_frontend.so", "retail-guest", "sim-lobby"):
        path = Path("target/release") / name
        source = WORK / "portable/release" / name
        copy(source, bundle / path)
    runtime(bundle, python)
    subprocess.run(["rustc", "-O", "-Cstrip=symbols", f"--remap-path-prefix={Path.cwd()}=/src",
                    f"--remap-path-prefix={Path.home()}=/builder", "tools/launcher/bootstrap.rs",
                    "-o", bundle / "OpenCarpet2"], check=True)
    check_runtime(bundle)
    for item in bundle.rglob("*"):
        item.chmod(0o755 if item.is_dir() or item.stat().st_mode & 0o111 else 0o644)
    (bundle / "application.json").write_text(json.dumps(dict(application_files(bundle)), indent=2) + "\n")
    subprocess.run([bundle / "OpenCarpet2", "--help"], stdout=subprocess.DEVNULL, check=True)


def main():
    DIST.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=DIST) as directory:
        bundle = Path(directory) / "OpenCarpet2"
        assemble(bundle, Path(sys.argv[1]), Path(sys.argv[2]))
        archive = Path(directory) / ARCHIVE.name
        with tarfile.open(archive, "w:gz", compresslevel=6) as output:
            output.add(bundle, arcname=bundle.name)
        archive.replace(ARCHIVE)
    with ARCHIVE.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    Path(str(ARCHIVE) + ".sha256").write_text(f"{digest}  {ARCHIVE.name}\n")
    print(ARCHIVE, digest)


if __name__ == "__main__":
    main()
