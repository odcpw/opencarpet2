"""Encode the owner-provided campaign opening, first return and music for static playback.

This is an offline packaging tool. The native runtime schedules the video,
palette fades, captions and audio events. No decoder runs on a game server.
"""

import argparse
import os
import subprocess as sp
import tempfile
from pathlib import Path

import numpy as np
from authored_bridge import resolve_manifest
from original_bridge import Native
from original_media import OriginalMedia
from original_speech import SpeechCache


def ff(*args):
    return ["ffmpeg", "-nostdin", "-loglevel", "error", "-y", *map(str, args)]


def soundtrack(root, score, music, out):
    def transcode(src, name):
        sp.run(
            ff(
                "-i",
                src,
                "-c:a",
                "aac",
                "-b:a",
                "160k",
                "-movflags",
                "+faststart",
                out / name,
            ),
            check=True,
        )

    with music.open_title_music()[0] as audio:
        transcode(audio.name, "title.m4a")
    for idx in range(1, 4):
        src = next((score / "campaign").glob(f"*/environment/audio/music/C2GAME{idx}-*.wav"))
        assert (
            src.with_name(f"C2GAME{idx}.xmi").read_bytes()
            == next((root / "campaign").glob(f"*/environment/audio/music/C2GAME{idx}.xmi")).read_bytes()
        )
        transcode(src, f"music{idx}.m4a")


def briefing(speech, menu, folder):
    cue = menu["briefing_speech"]
    number = cue["track"]
    if not 1 <= number <= 5 or cue["segment"] != 0:
        raise ValueError("unexpected campaign speech")
    encode_speech(speech.segment(number, cue["start_ms"], cue["length_ms"]), folder / f"briefing{number}.mp3")


def encode_speech(audio, target):
    sp.run(
        ff("-i", "pipe:0", "-ac", 1, "-b:a", "96k", target),
        input=audio,
        check=True,
    )


def objective_clips(speech, folder):
    # Use the same CD table and millisecond truncation as objective_speech.rs.
    table = Path(__file__).resolve().parents[2] / "crates/sim-core/src/campaign/mc2_speech_tracks.tsv"
    rows = (line for line in table.read_text().splitlines() if line and not line.startswith("#"))
    for track in range(1, 6):
        values = list(map(int, next(rows).split()))
        if len(values) != 21 or values[0] != track:
            raise ValueError("unexpected demo speech table")
        for segment in range(1, 10):
            start, length = values[1 + 2 * segment:3 + 2 * segment]
            if length:
                audio = speech.segment(track, int(start * 13.33333333333), int(length * 13.33333333333))
                encode_speech(audio, folder / f"speech{track}-{segment}.mp3")


def clip(n, media, music, target, temporary, returning, speech):
    n.media_command(
        {
            "operation": "install",
            "catalog": media.catalog,
            "startup": not returning,
            "audio_available": True,
        }
    )
    if returning:
        # Advance the isolated build-time instance to the first story milestone.
        for _ in range(5):
            n.media_command(
                {
                    "operation": "frame",
                    "elapsed_us": 50000,
                    "input": False,
                    "escape": False,
                }
            )
        n.open_campaign_map()
        for ix in range(5):
            briefing(speech, n.identity_value["campaign_menu"], target)
            n.campaign_menu("start_mission")
            n.open_pending()
            n.debug_command({"operation": "execute", "line": "win"})
            n.finish_if_ready()
            if ix < 4:
                n.campaign_menu("dismiss_results")
        if n.identity_value["frontend_media"]["clip_id"] != "cut1":
            raise ValueError("Unexpected campaign milestone")
    glyphs = {
        g["index"]: np.frombuffer(media.read(g["path"]), np.uint8).reshape(g["height"], g["width"]) > 0
        for g in media.catalog["glyphs"]
    }
    h, w = glyphs[65].shape

    def frame(v):
        raw = media.frame(v)
        pixels = np.zeros(64000, dtype=np.uint8)
        offset = v["subtitle_viewport_offset"]
        pixels[: 64000 - offset] = np.frombuffer(raw, np.uint8, count=64000 - offset, offset=offset)
        rgb = np.frombuffer(raw, np.uint8, offset=64000).reshape(256, 3).astype("i4")
        pixels = pixels.reshape(200, 320)
        if offset and v.get("subtitle"):
            white = np.argmin(((63 - rgb) ** 2).sum(axis=1))
            lines = [""]
            for word in v["subtitle"].split():
                line = (lines[-1] + " " + word).strip()
                if len(line) > 315 // w - 3:
                    lines.append(word)
                else:
                    lines[-1] = line
            for i, line in enumerate(lines):
                x = (315 - w * len(line)) // 2
                y = 170 + h * i
                for ch in line:
                    mask = glyphs.get(ord(ch))
                    if (
                        mask is not None
                        and x >= 0
                        and x + mask.shape[1] <= 320
                        and y + mask.shape[0] <= 200
                    ):
                        pixels[y : y + mask.shape[0], x : x + mask.shape[1]][mask] = white
                    x += w
        rgb = rgb * v["fade_in_level"] // 32
        rgb = (rgb - (rgb * v["fade_out_level"] // 16)) * 4
        return rgb.astype("u1")[pixels].tobytes()

    fps = 40

    def start_video():
        return sp.Popen(
            ff(
                "-f",
                "rawvideo",
                "-s",
                "320x200",
                "-pix_fmt",
                "rgb24",
                "-r",
                fps,
                "-i",
                "pipe:0",
                "-vf",
                "scale=640:400:flags=neighbor,setsar=5/6",
                "-c:v",
                "libx264",
                "-threads",
                4,
                "-pix_fmt",
                "yuv420p",
                "-preset",
                "medium",
                "-crf",
                16,
                temporary,
            ),
            stdin=sp.PIPE,
        )

    def finish_video(video, scene, begin, end):
        video.stdin.close()
        if video.wait():
            raise RuntimeError("video encoder failed")
        sp.run(
            ff(
                "-i",
                temporary,
                "-f",
                "f32le",
                "-ar",
                hz,
                "-ac",
                2,
                "-i",
                "pipe:0",
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                "160k",
                "-af",
                "alimiter=limit=0.91",
                "-movflags",
                "+faststart",
                "-shortest",
                target / (scene + ".mp4"),
            ),
            input=mix[begin * hz // fps : end * hz // fps].tobytes(),
            check=True,
        )

    video = None
    scene = None
    begin = 0
    scenes = []
    last = bytes(192000)
    hz = 44100
    mix = np.zeros((144 * hz, 2), np.float32)
    voices = {}
    for i in range(144 * fps):
        n.media_command(
            {
                "operation": "frame",
                "elapsed_us": 1000000 // fps,
                "input": (not returning and i == 2 * fps),
                "escape": False,
            }
        )
        v = n.identity_value["frontend_media"]
        if not v["active"]:
            break
        # Follow the runtime's boundaries. Each scene is independently
        # playable, so skipping never needs a distant HTTP byte range.
        if v["clip_id"] != scene:
            if video:
                finish_video(video, scene, begin, i)
            scene = v["clip_id"]
            if scene not in ("welcome", "intro1", "intro2", "cut1"):
                raise ValueError("unexpected frontend scene")
            scenes.append(scene)
            begin = i
            video = start_video()
        if v["frame_index"] >= 0:
            last = frame(v)
        video.stdin.write(last)
        for act in v["actions"]:
            op = act["op"]
            k = act["value"]
            if op in "EXT":
                if op == "X":
                    voices.pop("music", None)
                if op == "E":
                    voices = {a: b for a, b in voices.items() if a == "music"}
                if op == "T":
                    voices.pop(k, None)
            if op == "G" and k in voices:
                voices[k][2] = act["volume_units"] / 127
            if op in ("S", "D", "H", "R") and act["asset_path"]:
                loc = music if op == "D" else media
                data = loc.read(act["asset_path"])
                samples = sp.check_output(
                    ff("-i", "pipe:0", "-ar", hz, "-ac", 2, "-f", "f32le", "pipe:1"),
                    input=data,
                )
                voices["music" if op == "D" else k] = [
                    np.frombuffer(samples, "f4").reshape(-1, 2),
                    0,
                    0.62 if op == "D" else 0 if op == "H" else 1,
                ]
        a, b = i * hz // fps, (i + 1) * hz // fps
        for key, (src, pos, gain) in list(voices.items()):
            chunk = src[pos : pos + b - a]
            mix[a : a + len(chunk)] += chunk * gain
            voices[key][1] += len(chunk)
            if pos + len(chunk) == len(src):
                del voices[key]
    expected = ["cut1"] if returning else ["welcome", "intro1", "intro2"]
    if not video or scenes != expected or i <= (12 if returning else 60) * fps:
        raise ValueError("incomplete frontend sequence")
    finish_video(video, scene, begin, i)


def browser_formats(out):
    # Some Chromium and Firefox builds have no system H.264/AAC decoder.
    for name in ("welcome", "intro1", "intro2", "cut1"):
        sp.run(
            ff(
                "-i",
                out / f"{name}.mp4",
                "-c:v",
                "libvpx-vp9",
                "-threads",
                4,
                "-row-mt",
                1,
                "-speed",
                4,
                "-crf",
                24,
                "-b:v",
                0,
                "-c:a",
                "libopus",
                "-b:a",
                "128k",
                out / f"{name}.webm",
            ),
            check=True,
        )
    for name in ("title", "music1", "music2", "music3"):
        sp.run(
            ff(
                "-i",
                out / f"{name}.m4a",
                "-c:a",
                "libopus",
                "-b:a",
                "128k",
                out / f"{name}.ogg",
            ),
            check=True,
        )
    for name, scene, seconds in (("welcome", "welcome", 1), ("title", "intro2", 2)):
        sp.run(
            ff(
                "-ss",
                seconds,
                "-i",
                out / f"{scene}.mp4",
                "-frames:v",
                1,
                "-vf",
                "scale=640:480:flags=neighbor,setsar=1",
                out / f"{name}.png",
            ),
            check=True,
        )


def prepare(root, score, lib, out):
    os.environ["MC2_STANDALONE"] = "1"
    packages = resolve_manifest(lib, root / "game-manifest.json")["packages"][:5]
    media = OriginalMedia(root / "frontend/media")
    music = OriginalMedia(score / "frontend/media")
    out.mkdir(parents=True, exist_ok=True)
    soundtrack(root, score, music, out)
    speech = SpeechCache(root / "frontend/speech")
    objective_clips(speech, out)
    with tempfile.TemporaryDirectory(dir=out.parent) as temp:
        for name in ("intro", "cut1"):
            native = Native(lib, packages, start_at_title=True)
            try:
                clip(
                    native,
                    media,
                    music,
                    out,
                    Path(temp) / "clip.mp4",
                    name == "cut1",
                    speech,
                )
            finally:
                native.close()
    browser_formats(out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("installation", type=Path)
    parser.add_argument(
        "score",
        type=Path,
        help="Matching owner installation with reviewed FM music renders",
    )
    parser.add_argument("library", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if not args.output.resolve().is_relative_to(Path(__file__).resolve().parents[2] / "private"):
        parser.error("output must stay under private/")
    prepare(
        args.installation.resolve(),
        args.score.resolve(),
        args.library.resolve(),
        args.output.resolve(),
    )
