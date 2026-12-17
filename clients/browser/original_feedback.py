"""Private reports for the standalone browser player, using the desktop JSONL spool."""
import json
import os
from pathlib import Path
import re
import secrets
import threading
import time

_lock = threading.Lock()


def save_report(directory, data):
    if not isinstance(data, dict):
        raise ValueError("Expected a report")
    report = {}
    for key, maximum in (("author", 100), ("category", 100), ("title", 200), ("description", 16000)):
        value = data.get(key, "")
        if not isinstance(value, str) or len(value) > maximum:
            raise ValueError(f"Invalid {key}")
        report[key] = value.strip()
    if not report["title"] or not report["description"]:
        raise ValueError("Enter a title and details")
    context = data.get("context")
    if len(json.dumps(context, ensure_ascii=False, allow_nan=False)) > 26000:
        raise ValueError("Report context is too large")
    image = data.get("screenshot_data_url")
    if image is not None:
        if (not isinstance(image, str) or len(image) > 3_500_000
                or not re.fullmatch(r"data:image/(?:jpeg|jpg|png);base64,[A-Za-z0-9+/=\r\n]+", image)):
            raise ValueError("Invalid screenshot")
        report["screenshot_data_url"] = image
    identifier = f"fb-browser-{secrets.token_hex(6)}"
    report.update(id=identifier, timestamp_unix=int(time.time()), source="browser", context=context)
    path = Path(directory) / "feedback.jsonl"
    record = (json.dumps(report, separators=(",", ":"), allow_nan=False) + "\n").encode()
    with _lock:
        path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
        with open(path, "ab", buffering=0, opener=lambda name, flags: os.open(name, flags, 0o600)) as output:
            if os.name == "posix":
                import fcntl
                fcntl.flock(output, fcntl.LOCK_EX)
            start = output.seek(0, os.SEEK_END)
            try:
                if output.write(record) != len(record):
                    raise OSError("Not enough space for a complete report")
                os.fsync(output.fileno())
            except OSError:
                # A partial screenshot must not break the next JSON line.
                output.truncate(start)
                raise
    return identifier
