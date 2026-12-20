"""Native first-run and player controls. All long operations use the same CLI."""
import os
import queue
import random
import re
import signal
import subprocess
import sys
import threading
import time
import tkinter as tk
from tkinter import filedialog, messagebox, simpledialog, ttk
import webbrowser
from urllib.parse import urlencode

INK, PANEL, GOLD = "#0b1722", "#173140", "#f6c67a"
IVORY, MUTED, SEA = "#fff3dd", "#afc6cc", "#80d5c6"


class HostAddress(simpledialog.Dialog):
    def __init__(self, parent, addresses):
        self.addresses = addresses
        super().__init__(parent, "Host friends")

    def body(self, master):
        ttk.Label(master, text="Choose this computer’s LAN or Tailscale IPv4 address.").pack(anchor="w")
        self.field = ttk.Combobox(master, values=self.addresses, width=36)
        self.field.pack(fill="x", pady=8)
        if self.addresses:
            self.field.current(0)
        ttk.Label(master, text="You can also type an address. Use a trusted private network.\n"
                  "Invited browsers receive game resources over HTTP.").pack(anchor="w")
        return self.field

    def apply(self):
        self.result = self.field.get().strip()


SANS, SERIF = {"darwin": ("Helvetica Neue", "Georgia"), "win32": ("Segoe UI", "Georgia")}.get(
    sys.platform, ("Liberation Sans", "Liberation Serif"))


class AquaButton(tk.Label):
    """Keep the palette and focus ring when Aqua overrides native button colors."""
    def __init__(self, parent, *, command, **kwargs):
        super().__init__(parent, takefocus=True, **kwargs)
        self.invoke = lambda: command() if self.cget("state") != "disabled" else None
        self.bind("<ButtonRelease-1>", self.release)
        self.bind("<space>", lambda _: self.invoke())

    def release(self, event):
        if 0 <= event.x < self.winfo_width() and 0 <= event.y < self.winfo_height():
            self.invoke()


def horizon(canvas):
    """A layered dusk landscape drawn directly with the window toolkit."""
    rng = random.Random(27)
    colors = [(11, 24, 42), (26, 53, 79), (118, 70, 90), (251, 168, 101)]
    for y in range(202):
        i, t = divmod(y * 3, 202)
        channels = tuple(a + (b - a) * t // 202 for a, b in zip(colors[i], colors[i + 1]))
        canvas.create_line(0, y, 800, y, fill="#%02x%02x%02x" % channels)
    for _ in range(105):
        x, y = rng.randrange(800), rng.randrange(115)
        canvas.create_line(x, y, x + rng.choice([1, 2]), y, fill=rng.choice([IVORY, "#8bb3bc", "#647e91"]))
    for r, color in [(44, "#c9896e"), (41, GOLD), (38, "#ffe1a0")]:
        canvas.create_oval(612-r, 89-r, 612+r, 89+r, fill=color, outline="")
    for i, color in enumerate(["#764d64", "#45394f", "#242d41"]):
        points = [(0, 212)]
        for x in range(0, 831, 26):
            points.append((x, 154 + 16*i - rng.randrange(38)))
        canvas.create_polygon(points + [(800, 212)], fill=color, outline="")
    for x, h, w in [(470, 66, 9), (483, 50, 15), (501, 86, 16), (521, 71, 11),
                    (537, 49, 12), (554, 57, 9), (653, 31, 9), (676, 52, 9)]:
        y = 176-h
        canvas.create_rectangle(x, y, x+w, 190, fill=INK, outline="")
        canvas.create_polygon(x-2, y, x+w//2, y-w-6, x+w+2, y, fill=INK)
        canvas.create_line(x+w//2, y-w-12, x+w//2, y, fill=INK)
        for j in range(3):
            canvas.create_rectangle(x+w//2-1, y+6+j*11, x+w//2+1, y+9+j*11, fill=GOLD, outline="")
    for x in range(0, 801, 4):
        canvas.create_line(x, 172 + rng.randrange(7), x, 213, fill=INK, width=5)
    # Carpet, braid and fringe above the ridge.
    c = canvas.create_polygon
    c(559, 83, 582, 85, 627, 69, 649, 71, 629, 85, 580, 99, fill=INK)
    canvas.create_line(565, 85, 582, 90, 628, 74, 644, 73, fill=GOLD, width=2)
    for x in range(561, 580, 4):
        y = 85 + (x-561)*.65
        canvas.create_line(x, y, x-5, y+4, fill=GOLD)
    c(586, 88, 604, 67, 610, 67, 612, 80, 622, 81, fill=INK)
    canvas.create_oval(603, 60, 611, 69, fill=INK, outline="")
    canvas.create_polygon(598, 66, 606, 53, 614, 66, fill=INK)
    canvas.create_line(598, 72, 575, 69, 567, 71, fill=GOLD, width=2)
    canvas.create_text(40, 51, text="C A R P E T   E N G I N E", font=(SANS, -12, "bold"),
                       fill=SEA, anchor="w")
    canvas.create_text(37, 95, text="OpenCarpet2", font=(SERIF, -44, "bold"),
                       fill=IVORY, anchor="w")
    canvas.create_text(41, 140, text="Magic Carpet II    /    Campaign", font=(SANS, -16),
                       fill=IVORY, anchor="w")


class Window:
    def __init__(self, app):
        self.app = app
        self.root = tk.Tk()
        if sys.platform == "darwin":
            self.root.createcommand("::tk::mac::OpenURL", lambda *_: self.root.lift())
        self.root.title("OpenCarpet2")
        self.root.configure(bg=INK)
        self.root.resizable(False, False)
        self.root.protocol("WM_DELETE_WINDOW", self.close)
        if sys.platform == "darwin":
            self.root.createcommand("::tk::mac::Quit", self.close)
        self.root.bind("<Return>", self.enter)
        self.events = queue.Queue()
        self.child = None
        self.url = None
        self.job = None
        self.closing = False
        self.stopping = False
        self.exit_requested = False
        self.preference = app.home() / "player-choice"
        selected = self.preference.read_text().strip() if self.preference.is_file() else "living"
        self.look = selected if selected in app.LOOKS else "living"
        self.ready = bool(app.current(app.home()))
        canvas = tk.Canvas(self.root, width=800, height=200, highlightthickness=0, bg=INK)
        canvas.pack()
        horizon(canvas)
        self.body = tk.Frame(self.root, width=800, height=310, bg=INK)
        self.body.pack()
        self.draw()
        self.root.after(100, self.poll)

    def label(self, text, x, y, size=15, color=IVORY, bold=False):
        item = tk.Label(self.body, text=text, bg=INK, fg=color, anchor="w", justify="left",
                        font=(SANS, -size, "bold" if bold else "normal"))
        item.place(x=x, y=y)
        return item

    def button(self, text, x, y, width, action, primary=False, height=46, active=False):
        bg, fg = (GOLD, INK) if primary else ("#22505b" if active else PANEL, SEA if active else IVORY)
        widget = AquaButton if sys.platform == "darwin" else tk.Button
        button = widget(self.body, text=text, command=action, font=(SANS, -15, "bold"),
                           activebackground=IVORY, activeforeground=INK, bg=bg, fg=fg, bd=0,
                           highlightthickness=1, highlightbackground=SEA if active else bg,
                           highlightcolor=IVORY, cursor="hand2", relief="flat")
        button.place(x=x, y=y, width=width, height=height)
        button.bind("<Enter>", lambda _: button.configure(bg="#ffda94" if primary else "#285061"))
        button.bind("<Leave>", lambda _: button.configure(bg=bg))
        return button

    def draw(self):
        for item in self.body.winfo_children():
            item.destroy()
        if self.child:
            playing = self.job in ("desktop", "browser")
            title = "Playing " + self.app.LOOKS[self.look] if playing else self.job
            self.label(title, 40, 8, 23, bold=True)
            self.elapsed = self.label("00:00", 700, 16, 15, SEA)
            self.status = self.label({"desktop": "Opening the game window…",
                                      "browser": "Loading the campaign. Your browser will open when the game is ready.",
                                      "Checking game files": "Checking files and opening all 30 missions. This takes a few minutes."}
                                     .get(self.job, "Starting…"), 40, 66, 15, MUTED)
            self.bar = tk.Canvas(self.body, width=720, height=5, highlightthickness=0, bg=PANEL)
            self.bar.place(x=40, y=115)
            if self.job in ("browser", "Hosting friends"):
                self.stop_button = self.button("Stop server", 40, 154, 216, self.stop_server)
            elif self.job == "desktop":
                self.label("Close the game window to return here.", 40, 155, color=MUTED)
            else:
                self.label("Keep this window open. Your saves are stored separately.", 40, 155, color=MUTED)
        elif self.ready:
            self.label("Choose your player", 40, 4, 23, bold=True)
            root = self.app.current(self.app.home())
            status = "30 missions  ·  10 PvP maps"
            if not (root / "multiplayer").is_dir():
                status = "30 missions  ·  Reinstall for PvP"
            elif self.app.needs_pvp_sprite_update(root):
                status = "Reinstall to update PvP sprites"
            self.label(status, 544, 10, 14, SEA)
            for i, (look, name) in enumerate(self.app.LOOKS.items()):
                self.button(name, 40+i*182, 55, 174, lambda key=look: self.select(key),
                            active=look == self.look)
            self.label({"living": "3D terrain and dynamic lighting in your browser.",
                        "repainted": "True-color terrain and smoother sprites made from your game files.",
                        "original": "Classic indexed graphics in your browser.",
                        "desktop": "Native SDL player with the classic software renderer."}[self.look],
                       40, 114, 15, MUTED)
            self.label("In game, press F9 or type bug in the console to open a GitHub draft.", 40, 211, 13, MUTED)
            self.button("Play", 40, 160, 174, self.launch, True)
            self.button("Host friends…", 222, 160, 174, self.host)
            self.button("Verify files", 404, 160, 174, lambda: self.start("Checking game files", "--verify"))
            self.button("Reinstall…", 586, 160, 174, self.setup)
        else:
            self.label("Install your campaign", 40, 4, 23, bold=True)
            self.label("Choose the English GOG installer or a folder containing MC2.dat or the retail CD files.",
                       40, 54, 15, MUTED)
            self.label("Allow 1.5 GiB free for setup, or 7 GiB on drives without hard links.",
                       40, 84, 15, MUTED)
            self.label("Your files stay on this computer. Setup can take several minutes.",
                       40, 110, 15, MUTED)
            self.button("Choose GOG installer…", 40, 146, 270, self.file, True)
            self.button("Choose folder…", 322, 146, 218, self.folder)
            if self.app.current(self.app.home()):
                self.button("Back", 552, 146, 208, self.back)
        tk.Frame(self.body, bg=PANEL).place(x=40, y=236, width=720, height=1)
        self.label(self.app.VERSION, 40, 259, 13, MUTED)
        self.button("Report a bug", 262, 249, 134, self.report_bug, height=38)
        if self.ready:
            self.button("Reports", 410, 249, 116, self.reports, height=38)
        base = self.app.data_home() / "opencarpet2"
        program = self.app.ROOT / ("OpenCarpet2.exe" if self.app.WINDOWS else "OpenCarpet2")
        installed = (self.app.ROOT.parent == base if self.app.WINDOWS
                     else (base / "app").resolve() == self.app.ROOT)
        if not self.child and program.is_file() and not installed:
            self.button("Add to Start" if self.app.WINDOWS else "Add to applications",
                        540, 249, 220, self.register, height=38)

    def select(self, look):
        self.look = look
        self.preference.write_text(look)
        self.draw()

    def enter(self, event):
        if isinstance(event.widget, (tk.Button, AquaButton)):
            event.widget.invoke()
        elif not self.child:
            self.launch() if self.ready else self.file()
        return "break"

    def launch(self):
        if self.look == "desktop":
            self.start("desktop", "--desktop")
        else:
            self.start("browser", "--serve", "--look", self.look)

    def host(self):
        address = HostAddress(self.root, self.app.local_addresses()).result
        if address:
            self.start("Hosting friends", "--host", address.strip(), "--entry", "Full intro")

    def copy_invite(self):
        code = self.room_code.get().strip().upper()
        if code and not re.fullmatch(r"[2-9A-HJ-NP-Z]{4}", code):
            self.room_code.focus_set()
            messagebox.showerror("Room code", "Enter the four characters shown in your room, or leave this blank to share the hub.")
            return
        address = self.url + ("?room=" + code if code else "")
        self.root.clipboard_clear()
        self.root.clipboard_append(f"{address}\nUsername: pilot\nPassword: {self.invitation}")
        self.copy_button.config(text="Room copied" if code else "Hub copied")

    def copy_password(self):
        self.root.clipboard_clear()
        self.root.clipboard_append(self.invitation)
        self.password_button.config(text="Copied")

    def report_bug(self):
        query = urlencode({
            "title": "[Bug] Desktop launcher",
            "body": "## What happened\n\n## Steps to reproduce\n1. \n\n## Expected behavior\n\n"
                    f"## Game details\n- Launcher: {self.app.VERSION}\n- Platform: {sys.platform}",
        })
        url = "https://github.com/odcpw/opencarpet2/issues/new?" + query
        if not webbrowser.open_new_tab(url):
            messagebox.showinfo("Report a bug", "Open https://github.com/odcpw/opencarpet2/issues/new in your browser.")

    def reports(self):
        path = self.app.home() / "playtest-feedback"
        path.mkdir(exist_ok=True)
        try:
            if self.app.WINDOWS:
                os.startfile(path)
            else:
                subprocess.Popen(["open" if sys.platform == "darwin" else "xdg-open", str(path)])
        except OSError:
            messagebox.showinfo("Reports", str(path))

    def register(self):
        self.start("Adding to applications", "--shortcut")

    def setup(self):
        self.ready = False
        self.draw()

    def back(self):
        self.ready = True
        self.draw()

    def file(self):
        path = filedialog.askopenfilename(title="Choose the GOG offline installer or disc image",
                                          filetypes=[("Magic Carpet II", "*.exe *.EXE *.dat *.DAT"), ("All files", "*")])
        if path:
            self.start("Installing Magic Carpet II", "--install", path)

    def folder(self):
        path = filedialog.askdirectory(title="Choose the GOG installation or retail CD", mustexist=True)
        if path:
            self.start("Installing Magic Carpet II", "--install", path)

    def start(self, job, *flags):
        self.job = job
        self.url = None
        self.stopping = False
        self.started = time.monotonic()
        try:
            supervise = job in ("browser", "Hosting friends")
            if supervise:
                flags = (*flags, "--supervised")
            self.child = subprocess.Popen([sys.executable, "-IB", "-X", "utf8", str(self.app.HERE / "launcher.py"), *flags],
                                          stdin=subprocess.PIPE if supervise else None,
                                          creationflags=self.app.NO_WINDOW,
                                          cwd=self.app.ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                          encoding="utf-8", errors="replace", start_new_session=True)
        except OSError as error:
            messagebox.showerror("OpenCarpet2", str(error))
            return
        self.draw()
        threading.Thread(target=self.watch, args=(self.child,), daemon=True).start()

    def watch(self, child):
        lines = []
        try:
            with child.stdout:
                for line in child.stdout:
                    if not line.startswith("http://"):
                        lines.append(line)
                    self.events.put(line.strip())
        finally:
            self.events.put((child.wait(), "".join(lines)[-850:]))

    def poll(self):
        if self.exit_requested:
            self.exit_requested = False
            if not self.child or self.job == "desktop":
                self.root.destroy()
                return
            self.closing = True
            if self.job in ("browser", "Hosting friends"):
                self.stop_server()
        if self.child:
            minutes, seconds = divmod(int(time.monotonic() - self.started), 60)
            self.elapsed.config(text=f"{minutes:02}:{seconds:02}")
        while not self.events.empty():
            event = self.events.get()
            if isinstance(event, tuple):
                code, detail = event
                self.child = None
                if self.closing:
                    self.root.destroy()
                    return
                self.ready = bool(self.app.current(self.app.home()))
                self.draw()
                if code and not self.stopping:
                    messagebox.showerror("OpenCarpet2", detail or "Could not start the game.")
                elif self.job == "Adding to applications":
                    menu = "Start" if self.app.WINDOWS else "your applications menu"
                    messagebox.showinfo("OpenCarpet2", f"OpenCarpet2 is in {menu}. Close this window before removing the extracted download.")
                elif self.job == "Checking game files":
                    messagebox.showinfo("OpenCarpet2", "All files passed verification and all 30 missions started.")
                elif self.job.startswith("Installing") and self.ready:
                    info = self.app.load_receipts()
                    if not info["speech"]:
                        messagebox.showinfo("CD audio", "Installed without speech. To add voices, reinstall from the GOG disc image or supply the 27 WAV tracks.")
            elif not self.stopping and event.startswith("http://"):
                self.url, _, self.invitation = event.partition(" ")
                self.open_button = self.button("Open browser", 268, 154, 216, self.open_browser, True)
                if self.job == "Hosting friends":
                    self.status.config(text=f"{self.url}    •    Username  pilot    •    Password  {self.invitation}")
                    self.password_button = self.button("Copy password", 610, 58, 150, self.copy_password, height=38)
                    self.room_code = tk.Entry(self.body, bg=PANEL, fg=IVORY, insertbackground=IVORY,
                                              font=(SANS, -18, "bold"), justify="center", relief="flat")
                    self.label("Room code", 496, 127, 13, MUTED)
                    self.room_code.place(x=496, y=154, width=94, height=46)
                    self.copy_button = self.button("Copy invite", 602, 154, 158, self.copy_invite)
                    self.room_code.bind("<KeyPress>", lambda e: self.copy_button.config(text="Copy invite"))
                    self.room_code.bind("<Return>", lambda e: self.copy_invite())
                    self.label("Create a room in the browser. Enter its code here to invite friends directly, or leave it blank for the hub.",
                               40, 211, 13, MUTED)
                else:
                    self.status.config(text=event + "    •    Keep this window open while playing.")
                    self.open_browser()
            elif match := re.fullmatch(r"(\d+)% (.*)", event):
                progress = int(match[1])
                self.status.config(text=event)
                self.bar.create_rectangle(0, 0, 720*progress/100, 5, fill=SEA, outline="")
        self.root.after(100, self.poll)

    def open_browser(self):
        # Only the launcher's own browser starts on the hosting controls.
        # Guests still receive the hub address or their direct room link.
        target = self.url + "#host" if self.job == "Hosting friends" else self.url
        if not webbrowser.open(target):
            self.root.clipboard_clear()
            self.root.clipboard_append(target)
            if self.job != "Hosting friends":
                self.status.config(text="Paste this address into your browser. Copied " + self.url)

    def stop_server(self):
        if not self.stopping:
            self.stopping = True
            self.stop_button.config(state="disabled")
            if self.url:
                self.open_button.config(state="disabled")
                if self.job == "Hosting friends":
                    self.copy_button.config(state="disabled")
            self.status.config(text="Stopping the local game server…")
            self.child.stdin.close()

    def close(self):
        if self.child and self.job in ("browser", "Hosting friends"):
            self.closing = True
            self.stop_server()
            return
        elif self.child and self.job != "desktop":
            messagebox.showinfo("OpenCarpet2", "Please wait for the current operation to finish.")
            return
        self.root.destroy()


def show(app):
    window = Window(app)
    # Tk calls must run on the event loop, including during session logout.
    def request_exit(*_):
        window.exit_requested = True

    for sig in app.SHUTDOWN_SIGNALS:
        signal.signal(sig, request_exit)
    window.root.mainloop()
