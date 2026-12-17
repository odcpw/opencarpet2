"""Eight named save/load slots for the Original browser campaign."""
from __future__ import annotations

import json
import os
import tempfile
import time
from pathlib import Path

SLOT_COUNT = 8
MAX_NAME_LENGTH = 24


def sanitize_slot_name(name: str, slot: int) -> str:
    if not isinstance(name, str):
        raise ValueError('slot name must be a string')
    cleaned = ''.join(ch for ch in name.strip() if 32 <= ord(ch) <= 126).strip()
    if not cleaned:
        return f'Slot {slot + 1}'
    if len(cleaned) > MAX_NAME_LENGTH:
        raise ValueError(f'slot name exceeds {MAX_NAME_LENGTH} characters')
    return cleaned


def validate_slot(slot: object) -> int:
    if type(slot) is not int or not 0 <= slot < SLOT_COUNT:
        raise ValueError(f'save slot must be an integer 0..{SLOT_COUNT - 1}')
    return slot


def _atomic_write(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, prefix=f'.{path.name}-', delete=False) as output:
        temporary = Path(output.name)
        try:
            output.write(data)
            output.flush()
            os.fsync(output.fileno())
        except BaseException:
            temporary.unlink(missing_ok=True)
            raise
    os.replace(temporary, path)


class NamedSaveSlots:
    """Persist up to 8 named campaign saves alongside a legacy default slot."""

    def __init__(self, root: Path):
        self.root = Path(root)

    def _index_path(self) -> Path:
        return self.root / 'slots.json'

    def _slot_path(self, slot: int) -> Path:
        return self.root / f'slot-{slot}.mcs'

    def _load_index(self) -> dict[str, dict]:
        path = self._index_path()
        if not path.is_file():
            return {}
        raw = json.loads(path.read_text(encoding='utf-8'))
        if not isinstance(raw, dict):
            return {}
        return {k: v for k, v in raw.items() if isinstance(v, dict)}

    def _save_index(self, index: dict[str, dict]) -> None:
        _atomic_write(self._index_path(), json.dumps(index, separators=(',', ':'), sort_keys=True).encode('utf-8'))

    def list_slots(self) -> list[dict]:
        index = self._load_index()
        result = []
        for slot in range(SLOT_COUNT):
            path = self._slot_path(slot)
            occupied = path.is_file()
            meta = index.get(str(slot)) if occupied else None
            result.append({
                'slot': slot,
                'occupied': occupied,
                'name': (meta or {}).get('name') or (f'Slot {slot + 1}' if occupied else ''),
                'level_id': (meta or {}).get('level_id'),
                'phase': (meta or {}).get('phase'),
                'saved_at': (meta or {}).get('saved_at'),
            })
        return result

    def save(self, slot: int, name: str, payload: bytes, *, level_id: str | None = None, phase: str | None = None) -> dict:
        slot = validate_slot(slot)
        if not isinstance(payload, (bytes, bytearray)) or not payload:
            raise ValueError('empty save payload')
        clean_name = sanitize_slot_name(name, slot)
        _atomic_write(self._slot_path(slot), bytes(payload))
        index = self._load_index()
        entry = {
            'slot': slot,
            'name': clean_name,
            'level_id': level_id,
            'phase': phase,
            'saved_at': int(time.time()),
        }
        index[str(slot)] = entry
        self._save_index(index)
        return {**entry, 'occupied': True}

    def load(self, slot: int) -> bytes:
        slot = validate_slot(slot)
        path = self._slot_path(slot)
        if not path.is_file():
            raise ValueError(f'save slot {slot + 1} is empty')
        return path.read_bytes()
