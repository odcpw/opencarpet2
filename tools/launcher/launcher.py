"""Launcher for an offline OpenCarpet2 installation and its local players."""
import argparse
import http.client
import ipaddress
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import subprocess
import sys
import threading
import time
import webbrowser

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path[:0] = [str(HERE), str(ROOT / "tools/import")]
from install_campaign import DESKTOP, LIBRARY, MANIFEST, current, install, smoke, verify, player_environment as native_environment

from portable_io import NO_WINDOW, WINDOWS, exclusive

SHUTDOWN_SIGNALS = (signal.SIGINT, signal.SIGTERM) + (() if WINDOWS else (signal.SIGHUP,))
WEB = ROOT / "target/release/web"
LOBBY = WEB.parent / ("sim-lobby.exe" if WINDOWS else "sim-lobby")
VERSION = (ROOT / "VERSION").read_text().strip() if (ROOT / "VERSION").is_file() else "Development"
LOOKS = {"living": "Living World", "repainted": "Repainted", "original": "Classic", "desktop": "Desktop"}
WEB_LOOKS = {"living": "tribute", "repainted": "repainted", "original": "original"}


def data_home():
    if WINDOWS:
        return Path(os.environ.get("LOCALAPPDATA", Path.home() / "AppData/Local"))
    if sys.platform == "darwin":
        return Path.home() / "Library/Application Support"
    path = Path(os.environ.get("XDG_DATA_HOME", ""))
    return path if path.is_absolute() else Path.home() / ".local/share"


def needs_pvp_sprite_update(root):
    """Earlier installers skipped the graphics boot pass for every roster."""
    for path in (root / "multiplayer").glob("*/rosters/*/package/presentation.bin"):
        try:
            data = path.read_bytes()
        except OSError:
            continue
        # Each particle has a 14-byte record after the 12-byte MCV1 header.
        if data[:4] == b"MCV1" and len(data) >= 4870 and not any(data[24:4870:14]):
            return True
    return False


def home():
    return data_home() / "opencarpet2/private"


def load_receipts():
    return json.loads((current(home()) / "installation.json").read_text())


def player_environment():
    return dict(native_environment(), MC_LAUNCHER_LOCAL=str(ROOT), MC2_STANDALONE="1",
                MC2_FEEDBACK_DIR=str(home() / "playtest-feedback"),
                XDG_DATA_HOME=str(home() / "profiles"), PYTHONDONTWRITEBYTECODE="1")


def shortcut():
    from application import register
    return register(ROOT, data_home())


def stop(process):
    if process.poll() is not None:
        return
    if WINDOWS:
        process.terminate()
    else:
        process.send_signal(signal.SIGINT)
    try:
        process.wait(timeout=8)
    except subprocess.TimeoutExpired:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def watch_window(process, closing):
    # Separate pipes let the bridge exit on supervisor loss as well as window
    # loss. Keep the watchdog outside the bridge in case native startup hangs.
    try:
        os.read(sys.stdin.fileno(), 1)
    finally:
        closing.set()
        process.stdin.close()
        try:
            process.wait(timeout=8)
        except subprocess.TimeoutExpired:
            process.kill()


def wait_for_bridge(process, log, closing, host=None):
    started = time.monotonic()
    deadline = started + 120
    load_limit = started + 600
    port = None
    with log.open(encoding="utf-8", errors="replace") as stream:
        while time.monotonic() < deadline:
            if closing.is_set():
                return None
            if process.poll() is not None:
                detail = log.read_text(errors="replace")[-550:]
                if "Address already in use" in detail:
                    raise ValueError("That port is in use. Omit --port to choose a free port.")
                raise ValueError("The game server stopped. " + detail)
            if port is None:
                # Windows retains EOF after the first read of an empty file.
                # Seek before rescanning the startup lines for the bound port.
                stream.seek(0)
                for line in stream:
                    if host and line.endswith("\n") and line.startswith(f"Lobby listening on http://{host}:"):
                        port = int(line.rsplit(":", 1)[1])
                        return f"http://{host}:{port}/"
                    if line.endswith("\n") and line.startswith("Original native bridge: http://127.0.0.1:"):
                        port = int(line.rsplit(":", 1)[1])
                        break
            if port is not None:
                connection = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
                try:
                    connection.request("GET", "/original-api/status")
                    state = json.loads(connection.getresponse().read())
                    if state["error"]:
                        raise ValueError(state["error"])
                    if state["ready"]:
                        return f"http://127.0.0.1:{port}/"
                    # Cold starts can check tens of thousands of files. Allow
                    # slow storage while the engine continues answering status.
                    deadline = min(load_limit, time.monotonic() + 120)
                except (OSError, json.JSONDecodeError, http.client.HTTPException):
                    # A slow initial asset pass can delay the first HTTP response.
                    pass
                finally:
                    connection.close()
            closing.wait(.15)
    if deadline == load_limit:
        raise ValueError("The campaign took over ten minutes to load. Try Verify files before playing again.")
    raise ValueError("The local server did not respond for two minutes.")


def private_address(value):
    try:
        ip = ipaddress.IPv4Address(value)
        if any(ip in ipaddress.IPv4Network(block) for block in (
            "127.0.0.0/8", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "100.64.0.0/10",
        )):
            return str(ip)
    except ipaddress.AddressValueError:
        pass
    raise argparse.ArgumentTypeError("Choose this computer's private LAN or Tailscale IPv4 address.")


def local_addresses():
    candidates = []
    try:
        entries = socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET, socket.SOCK_STREAM)
        candidates.extend(entry[4][0] for entry in entries)
    except OSError:
        pass
    # Linux hostnames often resolve only to loopback, and a VPN may not
    # register a hostname at all. Query the interfaces without sending traffic.
    if sys.platform == "linux":
        import fcntl
        import struct
        try:
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
                for _, name in socket.if_nameindex():
                    try:
                        request = struct.pack("256s", os.fsencode(name)[:15])
                        reply = fcntl.ioctl(sock, 0x8915, request)  # SIOCGIFADDR
                        candidates.append(socket.inet_ntoa(reply[20:24]))
                    except OSError:
                        continue
        except OSError:
            pass
    result = []
    for candidate in candidates:
        try:
            addr = private_address(candidate)
        except argparse.ArgumentTypeError:
            continue
        if not addr.startswith("127.") and addr not in result:
            result.append(addr)
    return result


def bridge_command(root, entry, port, look):
    if not (WEB / "original.html").is_file():
        raise ValueError("Missing browser files. Build or extract the complete download.")
    return [sys.executable, "-EsB", "-X", "utf8", ROOT / "clients/browser/original_bridge.py",
            "--library", LIBRARY, "--web-root", WEB, "--desktop-frontend",
            "--game", root / MANIFEST, "--entry-choice", entry,
            "--host", "127.0.0.1", "--port", str(port),
            "--renderer", "indexed" if look == "original" else "geometry",
            "--default-look", WEB_LOOKS[look]]


def command(args, root):
    if args.desktop:
        return [DESKTOP, "--game", root / MANIFEST, "--menu"]
    if not args.host:
        return bridge_command(root, args.entry, args.port, args.look)
    # Bind one explicitly selected interface. Only the lobby is reachable
    # there. The per-room bridges stay on loopback with separate profiles.
    address = f"{args.host}:{args.port}"
    hub = home() / "friends"
    hub.mkdir(exist_ok=True)
    python, *bridge = bridge_command(root, args.entry, "{port}", "living")
    lobby = [LOBBY, "--supervised", "--bind", address, "--title", "OpenCarpet2",
             "--feedback-dir", hub / "feedback", "--stats-dir", hub / "stats",
             "--mc2-profile-root", hub / "profiles", "--mc2-pool-max", "3", "--mc2-spawn-bin", python]
    if not (root / "multiplayer").is_dir():
        lobby.append("--campaign-only")
    for option in bridge:
        lobby.extend(("--mc2-spawn-arg", option))
    return lobby


def play(args, root):
    # Background shells can pass down an ignored SIGINT. Restore it before
    # spawning so the child also receives the normal interrupt disposition.
    for sig in SHUTDOWN_SIGNALS:
        signal.signal(sig, signal.default_int_handler)
    env = player_environment()
    cmd = command(args, root)
    if args.supervised and not args.host:
        env["MC2_SERVER_PIPE"] = "1"
    log = home() / "player.log"
    with log.open("w") as output:
        closing = threading.Event()
        process = subprocess.Popen(cmd, cwd=ROOT, env=env, creationflags=NO_WINDOW,
                                   stdin=subprocess.PIPE if args.supervised or args.host else None, stdout=output,
                                   stderr=subprocess.STDOUT, start_new_session=True)
        try:
            if args.host:
                invitation = secrets.token_urlsafe(12)
                process.stdin.write((invitation + "\n").encode("ascii"))
                process.stdin.flush()
            if args.supervised:
                threading.Thread(target=watch_window, args=(process, closing), daemon=True).start()
            if not args.desktop:
                url = wait_for_bridge(process, log, closing, args.host)
                if url and not closing.is_set():
                    print(f"{url} {invitation}" if args.host else url, flush=True)
                    if args.browser:
                        webbrowser.open(url)
            if process.wait() and not closing.is_set():
                raise ValueError("Player exited. " + log.read_text(errors="replace")[-550:])
        except KeyboardInterrupt:
            # Stopping the server from the launcher is a normal exit.
            pass
        finally:
            for sig in SHUTDOWN_SIGNALS:
                signal.signal(sig, signal.SIG_IGN)
            if args.host and process.poll() is None:
                process.stdin.close()
                try:
                    process.wait(timeout=8)
                except subprocess.TimeoutExpired:
                    pass
            stop(process)


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(prog="OpenCarpet2", description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--install", type=Path, metavar="GAME")
    mode.add_argument("--desktop", action="store_true")
    mode.add_argument("--browser", action="store_true", help="open a local game in your browser")
    mode.add_argument("--serve", action="store_true", help="serve on loopback and print the game URL")
    mode.add_argument("--host", type=private_address, metavar="IP", help="host friends on a trusted private IPv4 network")
    mode.add_argument("--verify", action="store_true", help="check installed files and player startup")
    mode.add_argument("--shortcut", action="store_true", help="install the player and its applications menu shortcut")
    parser.add_argument("--look", choices=WEB_LOOKS, default="living")
    parser.add_argument("--entry", choices=("Full intro", "Title disc", "Quick flight"), default="Title disc")
    parser.add_argument("--port", type=int, default=0, help="local web port, automatically chosen by default")
    parser.add_argument("--supervised", action="store_true", help=argparse.SUPPRESS)
    # The desktop entry can send one URI. It carries no paths, flags or room details.
    argv = sys.argv[1:]
    if argv in (["opencarpet2://play"], ["opencarpet2://play/"]):
        argv = []
    args = parser.parse_args(argv)
    if args.supervised and not (args.serve or args.host):
        parser.error("Only a server can be supervised.")
    if not 0 <= args.port <= 65535:
        parser.error("Port must be between 0 and 65535.")
    if args.shortcut:
        print(shortcut())
        return
    base = home()
    base.mkdir(mode=0o700, parents=True, exist_ok=True)
    if not any((args.install, args.verify, args.desktop, args.browser, args.serve, args.host)):
        from window import show
        return show(sys.modules[__name__])
    with (base / "session.lock").open("a") as lock:
        try:
            exclusive(lock)
        except BlockingIOError:
            parser.error("OpenCarpet2 is already running. Close the player or installer first.")
        if args.install:
            result = install(args.install, base, lambda pct, label: print(f"{pct}% {label}", flush=True))
            print(result / MANIFEST)
            return
        root = current(base)
        if not root:
            parser.error("Install your game first with OpenCarpet2 --install GAME.")
        if args.verify:
            import tempfile
            verify(root)
            with tempfile.TemporaryDirectory(dir=base) as work:
                smoke(root, Path(work))
            print("Verified installed files, startup of all 30 missions, audio and save slots.")
            if (root / "multiplayer").is_dir():
                print("Verified all 10 PvP maps for 2, 3 and 4 players.")
                if needs_pvp_sprite_update(root):
                    print("Reinstall with your original files to update PvP sprite animations.")
            else:
                print("Reinstall with your original files to add the 10 PvP maps.")
            return
        play(args, root)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.exit(130)
    except Exception as error:
        print(f"OpenCarpet2 could not continue. {error}", file=sys.stderr)
        sys.exit(1)
