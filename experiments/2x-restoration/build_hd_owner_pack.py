#!/usr/bin/env python3
"""Build a local, source-matched indexed Scale2x pack from retail MC2 data.

Output contains owner data and must remain local. World records retain the
original indexed frame for exact matching, including mutable animation states.
"""
import argparse
import atexit
import ctypes
import os
import shutil
import hashlib
import json
import struct
import sys
import tempfile
from pathlib import Path

import numpy as np

REPO = Path(__file__).resolve().parents[2]
OWNER = REPO / 'private/original/mc2/CD_Files/DATA'
OUTPUT = REPO / 'private/experiments/hd-owner-pack'
sys.path.insert(0, str(REPO / 'tools/import/asset-cache'))
import rnc



def digest(data):
    return hashlib.sha256(data).hexdigest()


def safe_relative(value):
    path = Path(value)
    if path.is_absolute() or not path.parts or '..' in path.parts:
        raise ValueError(f'unsafe menu asset path: {value}')
    return path.as_posix()


def scale2x(data, width, height, channels=1, wrap=False):
    """Scale2x on pixels as indivisible values; no new colors or alpha values."""
    a = np.frombuffer(data, dtype=np.uint8).reshape(height, width, channels)
    p = np.pad(a, ((1, 1), (1, 1), (0, 0)), mode='wrap' if wrap else 'edge')
    b, d, e, f, h = p[:-2, 1:-1], p[1:-1, :-2], a, p[1:-1, 2:], p[2:, 1:-1]
    eq = lambda x, y: np.all(x == y, axis=2)
    active = (~eq(b, h)) & (~eq(d, f))
    out = np.empty((height * 2, width * 2, channels), dtype=np.uint8)
    for yy, xx, x, y in ((0, 0, d, b), (0, 1, b, f), (1, 0, d, h), (1, 1, h, f)):
        out[yy::2, xx::2] = np.where((active & eq(x, y))[:, :, None], x, e)
    return out.tobytes()


def animation_frames(decoded, width, height):
    """Materialize remc2 F1FA/SS2 updates, including one wrap pass."""
    base_end = 6 + width * height
    count, size = struct.unpack_from('<HI', decoded, base_end)
    end = base_end + 6 + size
    if not count or end != len(decoded):
        raise ValueError('invalid animation extent')
    pix = bytearray(decoded[6:base_end])
    states = [bytes(pix)]
    start = base_end + 6
    pos = start
    for frame in range(count * 2):
        if frame == count:
            if pos != end:
                raise ValueError('animation first pass has trailing bytes')
            pos = start
        outer_size, tag, children = struct.unpack_from('<IHH', decoded, pos)
        outer_end = pos + outer_size
        if tag != 0xf1fa or outer_size < 16 or outer_end > end or decoded[pos + 8:pos + 16] != bytes(8):
            raise ValueError('invalid animation outer record')
        child = pos + 16
        for _ in range(children):
            size, typ = struct.unpack_from('<IH', decoded, child)
            child_end = child + size
            if size < 6 or child_end > outer_end:
                raise ValueError('invalid animation child')
            if typ == 7:
                lines, = struct.unpack_from('<h', decoded, child + 6)
                if not 0 <= lines <= height:
                    raise ValueError('invalid animation line count')
                cp, dest = child + 8, 0
                for _ in range(lines):
                    while True:
                        control, = struct.unpack_from('<h', decoded, cp); cp += 2
                        if control >= 0:
                            break
                        if control & 0x4000:
                            dest += width * -control
                            if dest >= len(pix): raise ValueError('line skip exceeds frame')
                        else:
                            if dest + width > len(pix): raise ValueError('last pixel exceeds frame')
                            pix[dest + width - 1] = control & 255
                    row_start, row_end = dest, dest + width
                    if row_end > len(pix): raise ValueError('row exceeds frame')
                    for _ in range(control):
                        skip, span = struct.unpack_from('<Bb', decoded, cp); cp += 2
                        dest += skip
                        length = abs(span) * 2
                        if not span or dest < row_start or dest + length > row_end: raise ValueError('packet exceeds row')
                        if span > 0:
                            if cp + length > child_end: raise ValueError('literal truncated')
                            pix[dest:dest + length] = decoded[cp:cp + length]; cp += length
                        else:
                            if cp + 2 > child_end: raise ValueError('repeat truncated')
                            pix[dest:dest + length] = decoded[cp:cp + 2] * -span; cp += 2
                        dest += length
                    dest = row_end
                if cp != child_end: raise ValueError('animation child trailing bytes')
            elif typ != 4:
                raise ValueError(f'unsupported animation child {typ}')
            child = child_end
        if child != outer_end: raise ValueError('animation outer trailing bytes')
        pos = outer_end
        states.append(bytes(pix))
    if pos != end: raise ValueError('animation wrap trailing bytes')
    return list(dict.fromkeys(states))


def check_replaceable(destination):
    """Rebuilding may retire only a previous generated collection."""
    if not destination.exists():
        return
    if not destination.is_dir() or destination.is_symlink():
        raise ValueError(f'{destination} must be a pack directory')
    if not any(destination.iterdir()):
        return
    descriptor = destination / 'manifest.json'
    if not descriptor.is_file():
        raise ValueError(f'{destination} already contains unrelated files')
    previous = json.loads(descriptor.read_text())
    if previous.get('schema') != 'mc2-owner-scale2x/v1':
        raise ValueError(f'{destination} contains a different collection')
    owned = {Path('manifest.json')}
    for section in ('world', 'terrain', 'sky', 'hud', 'menu', 'menu_indexed'):
        for entry in previous.get(section, {}).values():
            for key in ('path', 'mask_path'):
                if key in entry:
                    owned.add(Path(safe_relative(entry[key])))
    directories = {parent for path in owned for parent in path.parents}
    for path in destination.rglob('*'):
        expected = directories if path.is_dir() else owned
        if path.is_symlink() or path.relative_to(destination) not in expected:
            raise ValueError(f'preserve unrelated file or directory: {path}')


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--owner', type=Path, default=OWNER, help='retail DATA directory')
    ap.add_argument('--output', type=Path, default=OUTPUT)
    ap.add_argument('--menu', type=Path, default=REPO / 'private/installed/mc2/frontend/menu', help='prepared desktop menu cache directory')
    args = ap.parse_args()
    destination = args.output.absolute()
    check_replaceable(destination)
    destination.parent.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix='.hd-owner-pack-stage-', dir=destination.parent))
    atexit.register(shutil.rmtree, out, ignore_errors=True)
    (out / 'world').mkdir(parents=True, exist_ok=True)
    (out / 'terrain').mkdir(parents=True, exist_ok=True)
    manifest = {'schema': 'mc2-owner-scale2x/v1', 'algorithm': 'Scale2x', 'world': {}, 'terrain': {}, 'sky': {}, 'hud': {}, 'menu': {}, 'menu_indexed': {}}
    for name in ('BLOCK32', 'BL32N0-0', 'BL32F0-0', 'BL32C0-0'):
        source = (args.owner / (name + '.DAT')).read_bytes()
        if len(source) != 152 * 1024: raise ValueError(f'{name} is not 152 tiles')
        atlas = np.frombuffer(source, np.uint8).reshape(-1, 256)
        tiles = []
        for selector in range(152):
            x, y = selector % 8 * 32, selector // 8 * 32
            tiles.append(scale2x(atlas[y:y+32, x:x+32].tobytes(), 32, 32))
        payload = b''.join(tiles)
        path = f'terrain/{name}.scale2x.u8'
        (out / path).write_bytes(payload)
        manifest['terrain'][name] = {'source_sha256': digest(source), 'output_sha256': digest(payload), 'path': path, 'count': 152, 'width': 64, 'height': 64}
    (out / 'sky').mkdir(exist_ok=True)
    for name in ('SKYD0-0', 'SKYN0-0'):
        source = (args.owner / (name + '.DAT')).read_bytes()
        if len(source) != 256 * 256: raise ValueError(f'{name} invalid dimensions')
        payload = scale2x(source, 256, 256, wrap=True)
        path = f'sky/{name}.scale2x.u8'
        (out / path).write_bytes(payload)
        manifest['sky'][name] = {'source_sha256': digest(source), 'output_sha256': digest(payload), 'path': path, 'width': 512, 'height': 512, 'wrap': 'both'}
    with tempfile.TemporaryDirectory(prefix='mc2-hd-rnc-', dir=out) as td:
        work = Path(td)
        for bank in range(3):
            name = f'TMAPS{bank}-0'
            data = (args.owner / (name + '.DAT')).read_bytes()
            tab = (args.owner / (name + '.TAB')).read_bytes()
            if len(tab) != 5050: raise ValueError(f'{name} has invalid TAB')
            rows = list(struct.iter_unpack('<iiH', tab))
            records, animations, placeholders = [], 0, 0
            for selector in range(504):
                length, offset, _ = rows[selector]
                end = rows[selector + 1][1]
                if not 0 <= offset <= end <= len(data): raise ValueError(f'{name} invalid span {selector}')
                packed = data[offset:end]
                if packed == b'0' and length == 1:
                    placeholders += 1; continue
                decoded = rnc.decompress(packed)
                if len(decoded) != length or len(decoded) < 6: raise ValueError(f'{name} invalid decoded length {selector}')
                flags, width, height = struct.unpack_from('<HHH', decoded)
                if not width or not height or 6 + width * height > len(decoded): raise ValueError(f'{name} invalid extent {selector}')
                frames = [decoded[6:6 + width * height]]
                if flags & 1:
                    animations += 1
                    try:
                        frames = animation_frames(decoded, width, height)
                    except (ValueError, struct.error, IndexError) as e:
                        raise ValueError(f'{name} animation {selector}: {e}') from e
                for frame in frames:
                    records.append(struct.pack('<HHH', selector, width, height) + frame + scale2x(frame, width, height))
            payload = b'MC2HDW1\0' + struct.pack('<I', len(records)) + b''.join(records)
            path = f'world/{name}.scale2x.bin'
            (out / path).write_bytes(payload)
            manifest['world'][name] = {'dat_sha256': digest(data), 'tab_sha256': digest(tab), 'output_sha256': digest(payload), 'path': path, 'records': len(records), 'animated_selectors': animations, 'placeholders': placeholders, 'animation_errors': []}
    (out / 'hud').mkdir(exist_ok=True)
    for family in ('MSPR', 'HSPR', 'MWEB', 'HWEB', 'FONT1', 'HFONT3'):
        for letter in ('X' if family in ('FONT1', 'HFONT3') else 'NDC'):
            name = family if family in ('FONT1', 'HFONT3') else f'{family}{letter}0-0'
            data = (args.owner / (name + '.DAT')).read_bytes()
            tab = (args.owner / (name + '.TAB')).read_bytes()
            if len(tab) % 6: raise ValueError(f'{name} invalid TAB')
            records = []
            for selector, (cursor, w, h) in enumerate(struct.iter_unpack('<IBB', tab)):
                if not w or not h: continue
                pix, mask = bytearray(w * h), bytearray(w * h)
                for y in range(h):
                    x = 0
                    while True:
                        if cursor >= len(data): raise ValueError(f'{name} RLE truncated')
                        token = data[cursor]; cursor += 1
                        if not token: break
                        if token & 128:
                            x += 256 - token
                            if x > w: raise ValueError(f'{name} RLE transparent run overflow')
                        else:
                            if x + token > w or cursor + token > len(data): raise ValueError(f'{name} RLE literal overflow')
                            pos = y * w + x
                            pix[pos:pos + token] = data[cursor:cursor + token]
                            mask[pos:pos + token] = bytes([1]) * token
                            x += token; cursor += token
                pairs = np.column_stack((np.frombuffer(pix, np.uint8), np.frombuffer(mask, np.uint8))).tobytes()
                enhanced = np.frombuffer(scale2x(pairs, w, h, 2), np.uint8).reshape(-1, 2)
                records.append(struct.pack('<HHH', selector, w, h) + bytes(pix) + bytes(mask) + enhanced[:, 0].tobytes() + enhanced[:, 1].tobytes())
            payload = b'MC2HDH1\0' + struct.pack('<I', len(records)) + b''.join(records)
            path = f'hud/{name}.scale2x.bin'
            (out / path).write_bytes(payload)
            manifest['hud'][name] = {'dat_sha256': digest(data), 'tab_sha256': digest(tab), 'output_sha256': digest(payload), 'path': path, 'records': len(records)}
    if args.menu:
        menu = args.menu
        descriptor = json.loads((menu / 'manifest.json').read_text())
        entries = {}
        def collect(node):
            if isinstance(node, dict):
                if 'width' in node and 'height' in node:
                    for key in ('path', 'background_path', 'disabled_path'):
                        if str(node.get(key, '')).endswith('.rgba8'):
                            entries[safe_relative(node[key])] = (node['width'], node['height'])
                for v in node.values(): collect(v)
            elif isinstance(node, list):
                for v in node: collect(v)
        collect(descriptor)
        indexed = {}
        def collect_indexed(node):
            if isinstance(node, dict):
                if all(k in node for k in ('indices_path', 'width', 'height')):
                    indexed[safe_relative(node['indices_path'])] = (node['width'], node['height'], safe_relative(node['mask_path']) if node.get('mask_path') else None)
                for v in node.values(): collect_indexed(v)
            elif isinstance(node, list):
                for v in node: collect_indexed(v)
        collect_indexed(descriptor)
        for key in ('startup', 'language_screen'):
            section = descriptor[key]
            indexed[safe_relative(section['background_path'])] = (section['width'], section['height'], None)
        indexed['world-map.indices.u8'] = (1280, 960, None)
        motion = descriptor['campaign']['motion']
        indexed[safe_relative(motion['border_indices_path'])] = (640, 480, safe_relative(motion['border_mask_path']))
        expected = {row['path'] for row in descriptor.get('outputs', [])
                    if row['path'].endswith(('.rgba8', 'indices.u8'))}
        missing = expected.difference(entries, indexed)
        if missing:
            raise ValueError(f'menu images missing dimensions: {sorted(missing)}')
        (out / 'menu').mkdir(exist_ok=True)
        for name, (w, h, mask_name) in sorted(indexed.items()):
            if not w or not h: continue
            raw = (menu / name).read_bytes()
            if len(raw) != w * h: raise ValueError(f'{name} invalid indexed extent')
            info = {'source_sha256': digest(raw), 'width': w, 'height': h}
            if mask_name:
                mask = (menu / mask_name).read_bytes()
                if len(mask) != len(raw): raise ValueError(f'{mask_name} invalid mask extent')
                pairs = np.column_stack((np.frombuffer(raw, np.uint8), np.frombuffer(mask, np.uint8))).tobytes()
                scaled = np.frombuffer(scale2x(pairs, w, h, 2), np.uint8).reshape(-1, 2)
                enhanced, enhanced_mask = scaled[:, 0].tobytes(), scaled[:, 1].tobytes()
                mask_path = 'menu/' + mask_name + '.scale2x.u8'
                target = out / mask_path; target.parent.mkdir(parents=True, exist_ok=True); target.write_bytes(enhanced_mask)
                info.update(mask_path=mask_path, mask_source_sha256=digest(mask), mask_output_sha256=digest(enhanced_mask))
            else:
                enhanced = scale2x(raw, w, h)
            rel = 'menu/' + name + '.scale2x.u8'
            target = out / rel; target.parent.mkdir(parents=True, exist_ok=True); target.write_bytes(enhanced)
            info.update(path=rel, output_sha256=digest(enhanced))
            manifest['menu_indexed'][name] = info
        for name, (w, h) in sorted(entries.items()):
            raw = (menu / name).read_bytes()
            if len(raw) != w * h * 4: raise ValueError(f'{name} invalid RGBA extent')
            enhanced = scale2x(raw, w, h, 4)
            rel = 'menu/' + name + '.scale2x.rgba8'
            target = out / rel
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(enhanced)
            manifest['menu'][name] = {'source_sha256': digest(raw), 'output_sha256': digest(enhanced), 'width': w, 'height': h, 'path': rel}
    (out / 'manifest.json').write_text(json.dumps(manifest, indent=2, sort_keys=True) + '\n')
    # Linux rename-exchange publishes a completed tree in one operation; a
    # killed build never leaves a mixture of old and new banks.
    if destination.exists():
        check_replaceable(destination)
        libc = ctypes.CDLL(None, use_errno=True)
        renameat2 = libc.renameat2
        renameat2.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint]
        if renameat2(-100, os.fsencode(out), -100, os.fsencode(destination), 2) != 0:
            error = ctypes.get_errno()
            raise OSError(error, os.strerror(error))
        shutil.rmtree(out)
    else:
        os.replace(out, destination)
    print(json.dumps({'world': {k: {'records': v['records'], 'animated_selectors': v['animated_selectors'], 'errors': len(v['animation_errors'])} for k,v in manifest['world'].items()}, 'terrain_tiles': 608, 'hud_records': sum(x['records'] for x in manifest['hud'].values()), 'menu': len(manifest['menu']), 'menu_indexed': len(manifest['menu_indexed'])}, indent=2))

if __name__ == '__main__': main()
