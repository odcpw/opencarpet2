"""Install just the verified program files, independent of the unpacked download."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "import"))
from portable_io import WINDOWS, exclusive, sync_path


def application_files(root):
    for path in sorted(root.rglob("*")):
        if path.is_symlink() or "private" in path.relative_to(root).parts:
            raise ValueError(f"Unexpected application entry {path.name}")
        if path.is_file() and path != root / "application.json":
            with path.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            yield path.relative_to(root).as_posix(), digest


def install_application(root, data):
    # Only copy files declared by the builder. A user may have unpacked the
    # archive next to their installer, a playtest report or other personal files.
    receipt = (root / "application.json").read_bytes()
    files = json.loads(receipt)
    version = "build-" + hashlib.sha256(receipt).hexdigest()[:20]
    app = data / "opencarpet2"
    app.mkdir(parents=True, exist_ok=True)
    destination = app / version
    link = app / "app"
    if link.exists() and not link.is_symlink():
        raise ValueError(f"Move the existing directory {link} before adding the shortcut.")
    with (app / ".install.lock").open("a") as lock, tempfile.TemporaryDirectory(dir=app) as work:
        exclusive(lock)
        stage = Path(work) / "program"
        if destination.is_symlink():
            raise ValueError("The player installation directory cannot be a symbolic link.")
        if not destination.exists():
            for name in files:
                relative = Path(name)
                if (relative.anchor or ":" in name or "\\" in name or ".." in relative.parts
                        or "private" in relative.parts or relative.as_posix() != name):
                    raise ValueError("Invalid application path")
                target = stage / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(root / relative, target)
            (stage / "application.json").write_bytes(receipt)
            if dict(application_files(stage)) != files:
                raise ValueError("Application files changed. Extract a fresh copy of the download.")
            sync_path(stage / "application.json")
            sync_path(stage)
            stage.rename(destination)
            sync_path(app)
        elif dict(application_files(destination)) != files:
            raise ValueError(f"The installed application has changed. Check {destination}.")
        if WINDOWS:
            # A Start menu link can point directly at the immutable build.
            return destination
        next_link = Path(work) / "next"
        next_link.symlink_to(version)
        next_link.replace(link)
        sync_path(app)
    return link


def register(root, data):
    if sys.platform == "darwin":
        raise ValueError("Drag OpenCarpet2.app into Applications in Finder.")
    if not (root / "application.json").is_file():
        raise ValueError("Extract the complete download before adding the launcher to your menu.")
    if any(c in str(data) for c in "\r\n"):
        raise ValueError("The application directory cannot contain line breaks.")
    app = install_application(root, data)
    if WINDOWS:
        target = start_menu_shortcut(app)
        register_windows_url(app)
        return target
    command = "".join(("\\" if c in '\\"$`' else "") + c for c in str(app / "OpenCarpet2"))
    command = command.replace("\\", "\\\\").replace("%", "%%")
    icon = str(app / "tools/launcher/carpet.svg").replace("\\", "\\\\")
    target = data / "applications/opencarpet2.desktop"
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target.parent) as work:
        shortcut = Path(work) / target.name
        shortcut.write_text('[Desktop Entry]\nType=Application\nName=OpenCarpet2\n'
                            f'Exec="{command}" %u\nIcon={icon}\n'
                            'MimeType=x-scheme-handler/opencarpet2;\n'
                            'Terminal=false\nCategories=Game;ActionGame;\n')
        sync_path(shortcut)
        shortcut.replace(target)
        sync_path(target.parent)
    if cache := shutil.which("update-desktop-database"):
        subprocess.run([cache, str(target.parent)], check=False)
    return target


def register_windows_url(app):
    """The browser can open the window. Never interpolate a URL into a command."""
    import winreg

    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, r"Software\Classes\opencarpet2") as key:
        winreg.SetValueEx(key, "", 0, winreg.REG_SZ, "URL:OpenCarpet2")
        winreg.SetValueEx(key, "URL Protocol", 0, winreg.REG_SZ, "")
        with winreg.CreateKey(key, r"shell\open\command") as command:
            winreg.SetValueEx(command, "", 0, winreg.REG_SZ, f'"{app / "OpenCarpet2.exe"}"')


def start_menu_shortcut(app):
    """Create a per-user Shell Link with the Windows Shell's native COM API."""
    import ctypes as c
    import uuid

    def guid(value):
        return (c.c_ubyte * 16).from_buffer_copy(uuid.UUID(value).bytes_le)

    def invoke(obj, slot, *args):
        table = c.cast(obj, c.POINTER(c.POINTER(c.c_void_p))).contents
        method = c.WINFUNCTYPE(c.HRESULT, c.c_void_p, *args)
        return method(table[slot])

    ole = c.OleDLL("ole32")
    folder = c.create_unicode_buffer(260)
    # CSIDL_PROGRAMS respects redirected Start menu folders.
    c.OleDLL("shell32").SHGetFolderPathW(None, 2, None, 0, folder)
    target = Path(folder.value) / "OpenCarpet2.lnk"
    target.parent.mkdir(parents=True, exist_ok=True)
    shell = c.c_void_p()
    persist = c.c_void_p()
    ole.CoInitialize(None)
    try:
        ole.CoCreateInstance(guid("00021401-0000-0000-c000-000000000046"), None, 1,
                             guid("000214f9-0000-0000-c000-000000000046"), c.byref(shell))
        # IShellLinkW.SetPath and SetWorkingDirectory.
        invoke(shell, 20, c.c_wchar_p)(shell, str(app / "OpenCarpet2.exe"))
        invoke(shell, 9, c.c_wchar_p)(shell, str(app))
        invoke(shell, 0, c.c_void_p, c.c_void_p)(
            shell, guid("0000010b-0000-0000-c000-000000000046"), c.byref(persist))
        with tempfile.TemporaryDirectory(dir=target.parent) as stage:
            link = Path(stage) / target.name
            invoke(persist, 6, c.c_wchar_p, c.c_int)(persist, str(link), 1)
            link.replace(target)
    finally:
        for obj in (persist, shell):
            if obj.value:
                invoke(obj, 2)(obj)
        c.windll.ole32.CoUninitialize()
    return target
