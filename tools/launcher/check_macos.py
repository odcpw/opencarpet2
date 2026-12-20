"""Check the shipped architectures, local load paths and ad-hoc SHA-256 seals."""
import hashlib
from pathlib import Path
import plistlib
import struct
import subprocess


def require(valid, message):
    if not valid:
        raise ValueError(message)


def verify_image(path, arch, special):
    image = path.read_bytes()
    magic, cpu, _, _, commands = struct.unpack_from("<5I", image)
    require(magic == 0xfeedfacf and cpu == {"arm64": 0x0100000c, "x86_64": 0x01000007}[arch],
            f"Wrong architecture in {path}")
    cursor = 32
    signature = None
    for _ in range(commands):
        command, size = struct.unpack_from("<II", image, cursor)
        if command == 0x1d:  # LC_CODE_SIGNATURE
            signature = struct.unpack_from("<I", image, cursor + 8)[0]
        elif command == 0x32:  # LC_BUILD_VERSION
            platform, minimum = struct.unpack_from("<II", image, cursor + 8)
            require(platform == 1 and minimum <= 12 << 16, f"Unsupported platform in {path}")
        cursor += size
    require(signature, f"Missing signature in {path}")
    # An ad-hoc signature has no certificate chain. Verify the CodeDirectory
    # hashes themselves, including the launcher's Info.plist and CodeResources.
    magic, _, count = struct.unpack_from(">III", image, signature)
    require(magic == 0xfade0cc0, f"Invalid signature in {path}")
    entries = dict(struct.unpack_from(">II", image, signature + 12 + 8*i) for i in range(count))
    # Older Intel dependencies also carry a legacy primary SHA-1 directory.
    # Always check the strong seal, including when it is in an alternate slot.
    start = next((signature + offset for slot, offset in entries.items()
                  if (slot == 0 or 0x1000 <= slot < 0x1005) and image[signature + offset + 37] == 2), None)
    require(start is not None, f"Missing SHA-256 CodeDirectory in {path}")
    magic, _, _, flags, hashes, _, slots, pages, limit, width, kind, _, shift = struct.unpack_from(
        ">9I4B", image, start)
    require(magic == 0xfade0c02 and flags & 2 and (width, kind) == (32, 2) and limit == signature,
            f"Invalid ad-hoc CodeDirectory in {path}")
    page = 1 << shift
    require(pages == (limit + page - 1) // page, f"Invalid page count in {path}")

    def check(index, data):
        offset = start + hashes + index * width
        require(hashlib.sha256(data).digest() == image[offset:offset+width], f"Bad seal in {path}, slot {index}")

    for index in range(pages):
        check(index, image[index*page:min((index+1)*page, limit)])
    for slot, resource in special.items():
        require(slots >= slot, f"Missing slot {slot} in {path}")
        check(-slot, resource.read_bytes())
    deps = subprocess.check_output(["llvm-objdump", "--macho", "--dylibs-used", path], text=True)
    for line in deps.splitlines()[1:]:
        name = line.strip().split(" (compatibility", 1)[0]
        if name.startswith(("/usr/lib/", "/System/Library/")):
            continue
        if name.startswith("@loader_path/"):
            require((path.parent / name.split("/", 1)[1]).is_file(), f"Missing {name} in {path}")
        elif name.startswith("@rpath/libtcl"):
            require((path.parents[2] / name.split("/", 1)[1]).is_file() or
                    (path.parent / name.split("/", 1)[1]).is_file(), f"Missing {name} in {path}")
        else:
            raise ValueError(f"Unexpected dependency {name} in {path}")


def verify_bundle(app, arch):
    contents = Path(app) / "Contents"
    info = contents / "Info.plist"
    resources = contents / "_CodeSignature/CodeResources"
    executable = contents / "MacOS" / plistlib.loads(info.read_bytes())["CFBundleExecutable"]
    verify_image(executable, arch, {1: info, 3: resources})
    sealed = plistlib.loads(resources.read_bytes())["files2"]
    files = {path.relative_to(contents).as_posix(): path for path in (contents / "Resources").rglob("*")
             if path.is_file()}
    require(files.keys() == sealed.keys(), "Unsealed or missing Mac resources")
    for name, path in files.items():
        data = path.read_bytes()
        require(sealed[name]["hash2"] == hashlib.sha256(data).digest(), f"Bad resource seal for {name}")
        if (data.startswith(b"\xcf\xfa\xed\xfe") or path.suffix in (".dylib", ".so")
                or path.name in ("python3", "magiccarpet2-desktop", "retail-guest")):
            verify_image(path, arch, {})
