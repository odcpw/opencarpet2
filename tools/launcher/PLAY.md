# OpenCarpet2

## Open the launcher

| Download | First launch | Keep the app |
|---|---|---|
| Windows x64 | Use **Extract All** on the ZIP, then open **OpenCarpet2.exe** in the extracted folder. | **Add to Start** installs a copy for your account. |
| Mac Apple Silicon or Intel | Extract the ZIP for your Mac. Drag **OpenCarpet2.app** to Applications and open it. | Keep the app in Applications. |
| Linux x86-64 | Extract the entire tar.gz and open **OpenCarpet2**. | **Add to applications** installs a copy for your account. |

These are community test builds. The Windows executable has no publisher
signature. The Mac application has an ad-hoc signature and has not been
notarized by Apple. Your operating system may block first launch. Check the
download against the matching SHA-256 file before opening it.

On Windows and Linux, close the launcher after adding it to your menu.
You can then remove the extracted download. Keep your original game files
in case you need to reinstall.

The website's **Open launcher** link uses `opencarpet2://play`. Add the app
to your menu first, or open it once from Applications on Mac. The link opens
the launcher window. You choose the files on your computer. If your browser
blocks app links, open OpenCarpet2 directly.

## Install the campaign

Select your English Magic Carpet II game files. You can use the GOG offline
installer (2.0.0.6), an installed GOG folder with MC2.dat and MC2.cfg, or the
matching retail CD root with NETHERW.EXE. For CD voices, include a speech folder
with TRACK01.wav through TRACK27.wav. The GOG image includes the voices.

Once the launcher is unpacked, allow **1.5 GiB free** for setup, including
temporary files. The prepared GOG campaign uses about 1.1 GiB. On drives
without hard links, setup needs **7 GiB free** because each mission gets
its own copies of shared assets. Reinstalling needs the same free space
while the previous campaign stays playable.

Allow several minutes on the first run. No game files
are included in this download. The installer works offline and leaves your
source files alone. Keep the launcher open during setup. A reinstall switches
over only after all 30 missions start, the audio and save checks pass, and all
ten PvP maps pass the two-, three- and four-player checks.

Choose a player and press **Play** or Enter. The launcher remembers your choice.

- **Living World** opens by default with dynamic lighting, weather and vegetation.
- **Repainted** builds true-color surfaces and smoother sprites from your game files
  in the browser. A host with a separate painted pack can supply that artwork instead.
- **Classic** uses the original indexed graphics in your browser.
- **Desktop** opens the native SDL player without a browser.

In browser mode, keep the launcher open. **Open browser** returns to the
running game and **Stop server** ends it. Save before stopping. Press G during
Living World flight to switch between Laptop and Ultra. The download includes the local game server and desktop runtime.
Browser play also needs a WebGL2 browser. The Mac build targets macOS 12
or later. The Linux build requires glibc 2.35 or newer, X11 or XWayland,
Xft, Xss and fontconfig.

## Play with friends

One player installs the campaign. Everyone else needs a WebGL2 browser
and a connection to the same trusted LAN or private VPN.
If the launcher says **Reinstall for PvP** or **Reinstall to update PvP sprites**,
choose **Reinstall** and select your original files again. This rebuilds the
arena data with the original sprite sizes, directions and animations.
Your existing profiles and reports stay in place.

1. Choose **Host friends**. Select or enter the host computer's private IPv4
   address. A Tailscale IPv4 address works for friends on the same tailnet.
2. Choose **Copy password**, then **Open browser**. Sign in as `pilot`.
   Choose **Co-op Campaign** or **PvP**. For PvP, select the room option.
   Pick a map and create the room. Loading begins while the party gathers.
3. Click the four-character room code to copy it. Paste it into **Room code**
   in the launcher and choose **Copy invite**. Send that message privately.
   It contains a direct room link, username and password on separate lines.
   Leave the code blank to share the hub instead. Players who already have
   the sign-in details can use **Copy room link** in the browser.
4. Guests open the link, sign in, enter their name and choose **Join room**.
   Each pilot can pick their own graphics. Ready up and let the host launch.
   If a connection drops in the waiting room, the browser tries to rejoin.
   Check who is hosting and ready up again. A match already in flight has
   fixed seats and cannot accept a new player.
5. Keep the launcher open. **Stop server** ends all hosted games and expires the
   password. Starting again creates a new invitation.

The hub uses HTTP. Use a trusted network and keep it off the public internet.
Invited browsers receive game resources for rendering. Anyone with the invitation
can use the hub and see its feedback. Hosted profiles and reports live under
`private/friends`, separate from solo play.

## Flying and aiming

Press **W** or **Up** to accelerate. Pull the mouse toward you to raise the
nose and push it away to dive. With the default controls, one movement sets
your aim. Leave the mouse still to keep aiming at a dragon or an archer.
To level out, move back toward center. **Backspace** brakes and centers.

Hold **Ctrl** to pick a spell. While the grid is open, the pointer controls
the spell cursor. In solo play, **F2** toggles flight assistance. When enabled,
it centers the pointer on opening the grid and after a short idle period.
Leave it off to hold your aim through a spell change.

## Flight menu

Press **?** or **F10** and choose **Help** for a short guide to flying,
spells, gathering mana, enemies and respawning. **Invert mouse** reverses
vertical steering in flight. In multiplayer each pilot sets it independently.

In the browser player, open **Controls** to choose your graphics,
aspect ratio and resolution here. Solo play also offers cheats. Press the
backtick key to open **Console** directly. Pick missions on the campaign map.
In a shared game the other pilots keep flying while your menu is open.
Press **Esc** or click **×** to return to flight.

## Recording your flight

In Living World, press **Shift+F8** during flight to start, then press it again
to download the clip. **F10 → Record flight** also works. The timer stays out
of the video. The clip includes the game canvas, HUD and game sound only.
Nothing is uploaded. The browser saves MP4 or WebM depending on its encoders.

With **Laptop** quality and **Auto** resolution, large windows temporarily
use a smaller canvas during capture to keep up with the 30 fps encoder.
A 1920×1200 screen records at 1440×900 and returns to full size on stop.
The 3D scene keeps its usual Laptop resolution.

A clip ends at five minutes or about 256 MiB, whichever comes first. Stop
before closing the tab or server. If the download is blocked, open **F10 →
Save last clip** before leaving the page or finishing another recording.

## Reporting a bug

Press **F9** in OpenCarpet2 or choose **F10 → Report a bug** in the browser.
You can also type `bug` or `bug <short description>` in the console. For setup
and connection problems, use **Report a bug** in the launcher or lobby.

In the game, check the screenshot preview. It includes the HUD and leaves
out the console and report panel. If you want to include the image, choose
**Copy screenshot** (**C** on desktop). Once you see **Copied**, choose
**Open GitHub issue** (**Enter** on desktop). You can skip the copy step.
Multiplayer keeps running.

Sign in to GitHub if needed. Paste the screenshot into the issue description
with Ctrl+V or ⌘V. GitHub uploads the image when you paste. Add steps to
reproduce the problem and check the draft before you click **Create**.
Issues are public. Keep passwords, invitation links, game files and personal
details out of your report.

If copying is blocked, save the PNG and attach it on GitHub. On desktop,
press **S** to save it under **Reports**. If a tab was blocked, choose
**Open GitHub issue** in the game. If the native desktop player cannot open
a browser, look for `issue-links.txt` under **Reports**.
That folder also holds reports from previous versions.

Use **Verify files** to check the installed campaign. **Reinstall** keeps your
profiles and reports. The launcher's local browser player and native desktop
player keep separate saves. On the public website, save from the pause menu
before leaving. Load from the title screen in the same browser profile.
For the full campaign, choose your game folder again first. Clearing site data
deletes both demo and full-game browser saves.
The launcher stores your campaign, profiles, reports and the latest session
log, player.log, in the private directory for your system.

- Windows uses `%LOCALAPPDATA%\opencarpet2\private`.
- macOS uses `~/Library/Application Support/opencarpet2/private`.
- Linux uses `$XDG_DATA_HOME/opencarpet2/private` or `~/.local/share/opencarpet2/private`.

## Optional terminal controls

Run these commands from the directory containing the launcher. In PowerShell
use `.\OpenCarpet2.exe` and on macOS use `./OpenCarpet2.app/Contents/MacOS/OpenCarpet2`.
The shortcut command applies to Windows and Linux.

```sh
./OpenCarpet2 --install /path/to/your/game
./OpenCarpet2 --verify
./OpenCarpet2 --browser --look living
./OpenCarpet2 --browser --look repainted
./OpenCarpet2 --browser --look original
./OpenCarpet2 --desktop
./OpenCarpet2 --serve
./OpenCarpet2 --host <private-ipv4-address>
./OpenCarpet2 --shortcut
```

The solo server chooses a free loopback port and prints the URL when ready.
Hosting prints the hub URL and password. The username can be `pilot`.
Use Ctrl+C to shut it down. Add `--entry "Quick flight"` to skip the title
screen in browser mode, or `--entry "Full intro"` to see the opening sequence.
