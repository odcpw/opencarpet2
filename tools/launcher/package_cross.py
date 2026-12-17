"""Package offline Windows and macOS players from Linux cross-builds."""
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile

from application import application_files
from check_macos import verify_bundle
from bundle import copy, game_files, python_unix

BASE = Path("target/platforms").resolve()
DIST = Path("target/distribution")
SDL = BASE / "SDL2-2.32.10"
SIGNER = BASE / "apple-codesign-0.29.0-x86_64-unknown-linux-musl/rcodesign"
TARGETS = {
    "windows-x64": ("x86_64-pc-windows-gnu", "windows-x86_64", "Windows x64"),
    "macOS-arm64": ("aarch64-apple-darwin", "macos-aarch64", "Mac Apple Silicon"),
    "macOS-x64": ("x86_64-apple-darwin", "macos-x86_64", "Mac Intel"),
}


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def icon(size):
    return subprocess.check_output(["rsvg-convert", "-w", str(size), "tools/launcher/carpet.svg"])


def bootstrap(output, triple, env, linker, *extra):
    output.parent.mkdir(parents=True, exist_ok=True)
    run("rustc", "--edition", "2024", "-O", "-Cstrip=symbols", "--target", triple,
        f"--remap-path-prefix={Path.cwd()}=/src", f"--remap-path-prefix={Path.home()}=/builder",
        "-C", f"linker={linker}", *extra, "tools/launcher/bootstrap.rs", "-o", output, env=env)


def windows_entry(root, triple, temp):
    # Windows Vista and later support PNG images directly in an ICO file.
    sizes = (16, 32, 48, 64, 128, 256)
    header = struct.pack("<HHH", 0, 1, len(sizes))
    data = b""
    for size in sizes:
        image = icon(size)
        header += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32,
                              len(image), 6 + len(sizes) * 16 + len(data))
        data += image
    (temp / "carpet.ico").write_bytes(header + data)
    (temp / "app.rc").write_text('1 ICON "carpet.ico"\n')
    env = dict(os.environ, PATH=str(BASE / "wincc/usr/bin") + os.pathsep + os.environ["PATH"])
    compiler = "x86_64-w64-mingw32-gcc-posix"
    run("x86_64-w64-mingw32-windres", "--preprocessor", compiler, "--preprocessor-arg=-E", "--preprocessor-arg=-xc",
        "app.rc", "-O", "coff", "-o", "icon.o", env=env, cwd=temp)
    bootstrap(root / "OpenCarpet2.exe", triple, env, compiler, "-C", f"link-arg={temp / 'icon.o'}")


def mac_entry(app, triple):
    contents = app / "Contents"
    icons = b""
    for kind, size in zip((b"icp4", b"icp5", b"icp6", b"ic07", b"ic08", b"ic09", b"ic10"),
                          (16, 32, 64, 128, 256, 512, 1024)):
        image = icon(size)
        icons += struct.pack(">4sI", kind, len(image) + 8) + image
    (contents / "Resources/carpet.icns").write_bytes(struct.pack(">4sI", b"icns", len(icons) + 8) + icons)
    (contents / "Info.plist").write_bytes(plistlib.dumps(dict(
        CFBundleExecutable="OpenCarpet2", CFBundleName="OpenCarpet2", CFBundleDisplayName="OpenCarpet2",
        CFBundleIdentifier="org.odcpw.opencarpet2", CFBundlePackageType="APPL", CFBundleIconFile="carpet.icns",
        CFBundleURLTypes=[dict(CFBundleURLName="org.odcpw.opencarpet2.play",
                               CFBundleURLSchemes=["opencarpet2"])],
        CFBundleVersion="1", CFBundleShortVersionString="0.2.0", LSMinimumSystemVersion="12.0",
        NSHighResolutionCapable=True, LSApplicationCategoryType="public.app-category.games")))
    env = dict(os.environ, MAC_ARCH=triple.split("-")[0], MACOSX_DEPLOYMENT_TARGET="12.0")
    bootstrap(contents / "MacOS/OpenCarpet2", triple, env, BASE / "maccc")


def runtime_windows(root, python):
    runtime = root / "runtime"
    for name in ("python.exe", "pythonw.exe", "python313.dll", "python3.dll",
                 "vcruntime140.dll", "vcruntime140_1.dll", "LICENSE.txt"):
        copy(python / name, runtime / name)
    for tree in ("Lib", "DLLs", "tcl/tcl8.6", "tcl/tk8.6"):
        shutil.copytree(python / tree, runtime / tree, ignore=shutil.ignore_patterns(
            "site-packages", "__pycache__", "*.pyc", "idlelib", "turtledemo", "ensurepip",
            "test", "tests", "*_test*.pyd", "*.pdb", "*.lib"))
    copy(SDL / "x86_64-w64-mingw32/bin/SDL2.dll", root / "target/release/SDL2.dll")


def assemble(temp, name, web):
    triple, platform, label = TARGETS[name]
    windows = platform.startswith("windows")
    app = temp / ("OpenCarpet2" if windows else "OpenCarpet2.app")
    root = app if windows else app / "Contents/Resources"
    game_files(root, web, label, triple)
    build = BASE / ("build-" + triple)
    python = BASE / "python" / ("cpython-3.13.15-" + platform + "-none")
    release = root / "target/release"
    copy(SDL / "LICENSE.txt", root / "licenses/SDL2.txt")
    if windows:
        runtime_windows(root, python)
        windows_entry(root, triple, temp)
        names = ("magiccarpet2-desktop.exe", "mc2_frontend.dll", "retail-guest.exe", "sim-lobby.exe")
    else:
        python_unix(root, python / "bin/python3.13")
        for lib in ("libtcl9.0.dylib", "libtcl9tk9.0.dylib"):
            copy(python / "lib" / lib, root / "runtime/lib" / lib)
        run("llvm-lipo", build / "sdl/libSDL2.dylib", "-thin", "arm64" if "aarch64" in triple else "x86_64",
            "-output", release / "libSDL2.dylib")
        mac_entry(app, triple)
        names = ("magiccarpet2-desktop", "libmc2_frontend.dylib", "retail-guest", "sim-lobby")
    for binary in names:
        copy(build / triple / "release" / binary, release / binary)
    if windows:
        (root / "application.json").write_text(json.dumps(dict(application_files(root)), indent=2) + "\n")
    else:
        # Ad-hoc integrity signatures for local builds, without a Developer ID.
        run(SIGNER, "sign", app)
    return app


def check_windows(root):
    """Check the machine type and import table of every Windows executable."""
    system = set("""
        advapi32 bcrypt bcryptprimitives comctl32 comdlg32 crypt32 dbghelp dwmapi gdi32 imm32
        iphlpapi kernel32 msvcrt netapi32 ntdll ole32 oleaut32 propsys rpcrt4 secur32 setupapi
        shell32 shlwapi synchronization user32 userenv uxtheme version winmm ws2_32 wsock32
    """.split())
    images = [p for p in root.rglob("*") if p.suffix.lower() in (".exe", ".dll", ".pyd")]
    for path in images:
        directories = [path.parent]
        if path.is_relative_to(root / "runtime"):
            directories.extend((root / "runtime", root / "runtime/DLLs"))
        imports = subprocess.check_output(["llvm-objdump", "-p", path], text=True).lower()
        if "file format coff-x86-64" not in imports:
            raise ValueError(f"Unexpected Windows machine type in {path.name}")
        for dll in re.findall(r"dll name: (\S+)", imports):
            if dll.startswith(("api-ms-win-", "ext-ms-win-")) or dll.removesuffix(".dll") in system:
                continue
            if not any(p.name.lower() == dll for directory in directories for p in directory.glob("*")):
                raise ValueError(f"{path.name} requires {dll}")


def validate(app, name):
    forbidden = [os.fsencode(path) + b"/" for path in (Path.cwd(), Path.home())]
    for item in app.rglob("*"):
        if item.is_symlink() or "private" in item.relative_to(app).parts:
            raise ValueError(f"Unexpected file {item}")
        if item.is_file():
            data = item.read_bytes()
            if any(prefix in data for prefix in forbidden):
                raise ValueError(f"Build machine path in {item}")
    if app.suffix == ".app":
        verify_bundle(app, "arm64" if name == "macOS-arm64" else "x86_64")
    else:
        check_windows(app)


def main():
    name, web = sys.argv[1:]
    DIST.mkdir(parents=True, exist_ok=True)
    archive = DIST / f"OpenCarpet2-{name}.zip"
    with tempfile.TemporaryDirectory(dir=DIST) as directory:
        temp = Path(directory).resolve()
        app = assemble(temp, name, Path(web))
        validate(app, name)
        stage = temp / archive.name
        with zipfile.ZipFile(stage, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as output:
            for item in sorted(app.rglob("*")):
                output.write(item, item.relative_to(temp))
            if app.suffix == ".app":
                output.write("tools/launcher/PLAY.md", "PLAY.md")
        stage.replace(archive)
    with archive.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    Path(str(archive) + ".sha256").write_text(f"{digest}  {archive.name}\n")
    print(archive, digest)


if __name__ == "__main__":
    main()
