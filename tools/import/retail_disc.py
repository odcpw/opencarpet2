"""Read an owner's GOG mixed-mode image or a directory of retail CD files.

No mounts, installer execution, or user-selected output paths inside the disc.
Only the MC2 data tree is copied into the private staging directory.
"""
import hashlib
from pathlib import Path
import re
import shutil
import struct
import lzma
import wave

from clean_level_exporter import child

FOLDERS = ("DATA", "LEVELS", "LANGUAGE", "INTRO", "SOUND")
SECTOR = 2352
IMAGE_SHA256 = "9e08da13cd6c1c3fd4fade46ed22ae45a7e8c89f5d136e7db9a799c37dba3355"
SETUP_SHA256 = "b990a471c4b49e8d0d0a59588f67c844a6ede7208ce7c711e82d0d4f781304b2"
# The two raw LZMA2 streams in the single supported, digest-pinned GOG release.
# No other setup entries or installer-provided paths are used.
SETUP_MEMBERS = (
    ("MC2.cfg", 209892, 210152, 1176, "16dfcb0b608a62c3a62cf2c5e8ba7bd3b6074b6395b6a8d510588858a7462f54"),
    ("MC2.dat", 210159, 222344278, 401458176, IMAGE_SHA256),
)


def verify_file(path, digest):
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
            raise ValueError(f"Unsupported or incomplete {path.name}. Use the English GOG 2.0.0.6 edition.")


def extract_setup(installer, output):
    verify_file(installer, SETUP_SHA256)
    output.mkdir()
    with installer.open("rb") as source:
        for name, start, end, size, checksum in SETUP_MEMBERS:
            decoder = lzma.LZMADecompressor(format=lzma.FORMAT_RAW, filters=[
                dict(id=lzma.FILTER_LZMA2, dict_size=64 * 1024**2)])
            source.seek(start)
            written = 0
            with (output / name).open("xb") as destination:
                while not decoder.eof:
                    chunk = b""
                    if decoder.needs_input:
                        chunk = source.read(min(256 * 1024, end - source.tell()))
                        if not chunk:
                            raise ValueError(f"Incomplete {name} in GOG installer")
                    data = decoder.decompress(chunk, max_length=1024**2)
                    written += len(data)
                    if written > size:
                        raise ValueError(f"Invalid size for {name} in GOG installer")
                    destination.write(data)
            if written != size or source.tell() != end or decoder.unused_data:
                raise ValueError(f"Invalid stream for {name} in GOG installer")
            verify_file(output / name, checksum)


def track_starts(cue, sectors):
    indices = re.findall(r"^\s*INDEX\s+01\s+(\d+):(\d+):(\d+)\s*$", cue, re.M | re.I)
    starts = [(int(m) * 60 + int(s)) * 75 + int(f) for m, s, f in indices]
    if (len(starts) != 28 or starts[0] != 0 or starts[-1] >= sectors
            or any(a >= b for a, b in zip(starts, starts[1:]))):
        raise ValueError("MC2.cfg must contain the disc data track followed by 27 audio tracks")
    return starts + [sectors]


def read_image(image, cd, speech):
    verify_file(image, IMAGE_SHA256)
    cue = child(image.parent, "MC2.cfg")
    if not cue.is_file() or cue.is_symlink():
        raise ValueError("Place the original MC2.cfg next to MC2.dat to read the disc tracks.")
    starts = track_starts(cue.read_text(encoding="utf-8-sig"), image.stat().st_size // SECTOR)
    with image.open("rb") as stream:
        def extent(start, length):
            if (start + (length + 2047) // 2048) > starts[1]:
                raise ValueError("CD file exceeds the data track")
            stream.seek(start * SECTOR)
            while length:
                sector = stream.read(SECTOR)
                if len(sector) != SECTOR or sector[15] != 1:
                    raise ValueError("Expected MODE1/2352 CD sectors")
                count = min(length, 2048)
                yield sector[16:16 + count]
                length -= count

        def directory(record):
            start, size = struct.unpack_from("<I4xI", record, 2)
            data = b"".join(extent(start, size))
            offset = 0
            while offset < size:
                length = data[offset]
                if not length:
                    offset += 2048 - offset % 2048
                    continue
                row = data[offset:offset + length]
                offset += length
                name = row[33:33 + row[32]].split(b";")[0].decode("ascii").upper()
                if re.fullmatch(r"[A-Z0-9_-]+(?:\.[A-Z0-9_-]+)?", name):
                    yield name, row

        def copy_file(row, path):
            if row[25] & 2:
                return
            with path.open("xb") as output:
                output.writelines(extent(*struct.unpack_from("<I4xI", row, 2)))

        volume = next(extent(16, 2048))
        if volume[:7] != b"\x01CD001\x01":
            raise ValueError("Expected a Magic Carpet II ISO9660 volume")
        cd.mkdir()
        for name, row in directory(volume[156:]):
            if name == "NETHERW.EXE":
                copy_file(row, cd / name)
            elif name in FOLDERS and row[25] & 2:
                (cd / name).mkdir()
                for filename, item in directory(row):
                    if name == "DATA" and filename == "SCREENS" and item[25] & 2:
                        screens = cd / name / filename
                        screens.mkdir()
                        for screen, entry in directory(item):
                            copy_file(entry, screens / screen)
                    else:
                        copy_file(item, cd / name / filename)
        speech.mkdir()
        for number, (start, end) in enumerate(zip(starts[1:], starts[2:]), 1):
            stream.seek(start * SECTOR)
            with wave.open(str(speech / f"TRACK{number:02d}.wav"), "wb") as track:
                track.setparams((2, 2, 44100, 0, "NONE", ""))
                track.writeframes(stream.read((end - start) * SECTOR))


def stage_source(selected, work):
    selected = selected.expanduser().resolve(strict=True)
    cd, speech = work / "disc", work / "tracks"
    if selected.is_file() and selected.suffix.lower() == ".exe":
        # Only the setup path owns a temporary disc image. Release it before
        # building any caches, leaving an owner's installed image untouched.
        image_dir = work / "gog"
        extract_setup(selected, image_dir)
        read_image(image_dir / "MC2.dat", cd, speech)
        shutil.rmtree(image_dir)
        return cd, speech
    if selected.is_dir():
        for folder in (selected, child(selected, "app"), child(selected, "game")):
            if not folder.is_dir() or folder.is_symlink():
                continue
            image = child(folder, "MC2.dat")
            if image.is_file() and not image.is_symlink():
                selected = image
                break
    if selected.is_file() and selected.name.lower() == "mc2.dat":
        read_image(selected, cd, speech)
        return cd, speech
    if not selected.is_dir():
        raise ValueError("Choose the GOG setup, MC2.dat, or the retail CD folder.")
    root = child(selected, "CD_Files")
    if not root.is_dir() or root.is_symlink():
        root = selected.parent if selected.name.upper() == "DATA" else selected
    executable = child(root, "NETHERW.EXE")
    if not executable.is_file() or executable.is_symlink():
        raise ValueError("No MC2.dat or NETHERW.EXE found. Select the GOG installation or the root of the CD.")
    cd.mkdir()
    shutil.copyfile(executable, cd / "NETHERW.EXE")
    for name in FOLDERS:
        source = child(root, name)
        if not source.is_dir() or source.is_symlink():
            raise ValueError(f"Missing retail CD directory {name}")
        (cd / name).mkdir()
        for path in source.iterdir():
            if not path.is_symlink() and path.is_file():
                with (cd / name / path.name.upper()).open("xb") as dest, path.open("rb") as src:
                    shutil.copyfileobj(src, dest)
    screens = child(child(root, "DATA"), "SCREENS")
    if screens.is_dir() and not screens.is_symlink():
        screen = child(screens, "HSCREEN0.DAT")
        if not screen.is_file() or screen.is_symlink():
            raise ValueError("Missing retail CD menu file DATA/SCREENS/HSCREEN0.DAT")
        (cd / "DATA/SCREENS").mkdir()
        shutil.copyfile(screen, cd / "DATA/SCREENS/HSCREEN0.DAT")
    for folder in (root, selected, root.parent):
        tracks = child(folder, "speech")
        if tracks.is_dir() and not tracks.is_symlink() and child(tracks, "TRACK01.wav").is_file():
            sources = [child(tracks, f"TRACK{i:02d}.wav") for i in range(1, 28)]
            for source in sources:
                if not source.is_file() or source.is_symlink():
                    raise ValueError(f"Missing {source.name}. Supply all 27 speech files or remove the speech folder.")
            speech.mkdir()
            for i, source in enumerate(sources, 1):
                shutil.copyfile(source, speech / f"TRACK{i:02d}.wav")
            return cd, speech
    return cd, None
