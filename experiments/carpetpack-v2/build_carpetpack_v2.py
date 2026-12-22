#!/usr/bin/env python3
"""Build presentation-only carpet-visual-pack/v2 packs from installed owner caches."""
import argparse
import hashlib
import json
import struct
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'clients/browser'))
from original_world_assets import _frames

BANKS = {'day': ('BLOCK32', 'SKYD0-0', 'TMAPS0-0'),
         'night': ('BL32N0-0', 'SKYN0-0', 'TMAPS1-0'),
         'fire_night': ('BL32F0-0', 'SKYN0-0', 'TMAPS1-0'),
         'cave': ('BL32C0-0', None, 'TMAPS2-0')}
SHEETS = [('stone', 4, list(range(16))), ('buildings', 4, list(range(16, 32))),
          ('details', 4, [32, 33, 34, 35, 148, 149, 150, 151]),
          ('terrain-a', 8, list(range(36, 92))), ('terrain-b', 8, list(range(92, 148)))]


def sha(data):
    return hashlib.sha256(data).hexdigest()


def scale2(a):
    p = np.pad(a, 1, mode='edge')
    b, d, e, f, h = p[:-2, 1:-1], p[1:-1, :-2], p[1:-1, 1:-1], p[1:-1, 2:], p[2:, 1:-1]
    out = np.empty((a.shape[0]*2, a.shape[1]*2), dtype=np.uint8)
    cond = (b != h) & (d != f)
    out[0::2, 0::2] = np.where(cond & (d == b), d, e)
    out[0::2, 1::2] = np.where(cond & (b == f), f, e)
    out[1::2, 0::2] = np.where(cond & (d == h), d, e)
    out[1::2, 1::2] = np.where(cond & (h == f), f, e)
    return out


def scale4(a):
    return scale2(scale2(a))


def read(root, path):
    p = (root / path).resolve(strict=True)
    if not p.is_relative_to(root.resolve()):
        raise ValueError('cache path escapes environment')
    return p.read_bytes()


def environments(cache):
    result = {}
    for path in sorted(cache.glob('campaign/*/environment/materials/descriptor.json')):
        d = json.loads(path.read_text())
        profile = d['profile']
        bank = profile['blocks']
        if bank in (b[0] for b in BANKS.values()) and bank not in result:
            result[bank] = (path.parent.parent, d)
    return result


def source(env):
    root, d = env
    b = d['blocks']
    if (b['tile_size'], b['tile_count']) != (32, 152):
        raise ValueError('unexpected terrain geometry')
    atlas = np.frombuffer(read(root, b['atlas_path']), np.uint8).reshape(b['height'], b['width'])
    tiles = np.stack([atlas[(i//(b['width']//32))*32:(i//(b['width']//32)+1)*32,
                            (i%(b['width']//32))*32:(i%(b['width']//32)+1)*32] for i in range(152)])
    palette = np.frombuffer(read(root, d['palette']['rgb8_path']), np.uint8).reshape(256, 3)
    sky = np.frombuffer(read(root, d['sky']['path']), np.uint8).reshape(256, 256) if d.get('sky') and d['sky'].get('path') else None
    return tiles, palette, sky


def sprite_frames(env):
    root, d = env
    for row in d['tmaps']['textures']:
        if row.get('source_empty'):
            continue
        payload = read(root, row['decoded_payload_path'])
        frames = _frames(payload, row['index'], row['width'], row['height'], row['animated'], row['frame_count'])
        for ordinal, data in enumerate(frames):
            yield row['index'], ordinal, np.frombuffer(data, np.uint8).reshape(row['height'], row['width'])


def put(root, name, data, tile_size=None):
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    result = {'path': name, 'sha256': sha(data)}
    if tile_size is not None:
        result['tile_size'] = tile_size
    return result


def png_bytes(image):
    import io
    buf = io.BytesIO()
    image.save(buf, format='PNG')
    return buf.getvalue()


def refs(name, tiles, pal, sky, directory):
    directory.mkdir(parents=True, exist_ok=True)
    for sheet, cols, ids in SHEETS:
        image = Image.new('RGB', (cols*128, len(ids)//cols*128))
        for n, i in enumerate(ids):
            image.paste(Image.fromarray(pal[scale4(tiles[i])]), (n%cols*128, n//cols*128))
        image.save(directory / f'{name}-{sheet}-ref.png')
    if sky is not None:
        Image.fromarray(pal[scale4(sky)]).save(directory / f'{name}-sky-ref.png')


def sprite_references(name, env, palette, directory):
    frames = list(sprite_frames(env))
    for page in range((len(frames)+15)//16):
        image = Image.new('RGB', (512, 512))
        for n, (_, _, frame) in enumerate(frames[page*16:(page+1)*16]):
            cell = Image.fromarray(palette[frame]).resize((128,128), Image.Resampling.NEAREST)
            image.paste(cell, (n%4*128, n//4*128))
        image.save(directory / f'{name}-sprites-{page:03}-ref.png')


def painted_sprites(name, env, palette, sheets):
    frames = list(sprite_frames(env))
    for page in range((len(frames)+15)//16):
        path = sheets / f'{name}-sprites-{page:03}-gen.png'
        if not path.is_file():
            for selector, ordinal, frame in frames[page*16:(page+1)*16]:
                pixels = scale4(frame)
                colors = palette[pixels]
                mask = pixels != 0
                yield selector, ordinal, frame, pixels, colors, mask
            continue
        with Image.open(path) as im:
            if abs(im.width/im.height - 1) > .02:
                raise ValueError(f'{path.name}: incorrect aspect ratio')
            image = im.convert('RGB').resize((512,512), Image.Resampling.LANCZOS)
        for n, (selector, ordinal, frame) in enumerate(frames[page*16:(page+1)*16]):
            width, height = frame.shape[1]*4, frame.shape[0]*4
            cell = image.crop((n%4*128, n//4*128, (n%4+1)*128, (n//4+1)*128)).resize((width,height), Image.Resampling.LANCZOS)
            colors = register(cell, palette[frame])
            pixels = quantize(colors, palette)
            mask = scale4(frame) != 0
            pixels[~mask] = 0
            pixels[mask & (pixels == 0)] = 1
            yield selector, ordinal, frame, pixels, colors, mask


def register(paint, src):
    reference = Image.fromarray(src).resize(paint.size, Image.Resampling.BICUBIC)
    draw = np.asarray(paint, dtype=np.float32)
    low = np.asarray(paint.filter(ImageFilter.GaussianBlur(10)), dtype=np.float32)
    base = np.asarray(reference, dtype=np.float32)
    base_low = np.asarray(reference.filter(ImageFilter.GaussianBlur(10)), dtype=np.float32)
    yy, xx = np.indices(draw.shape[:2]); edge = np.minimum.reduce((xx, yy, draw.shape[1]-1-xx, draw.shape[0]-1-yy))
    blend = np.minimum(edge / 4, 1)[..., None]
    return np.clip(base * (1-blend) + (draw + .65*(base_low-low))*blend, 0, 255).astype(np.uint8)


def quantize(rgb, palette):
    reference = Image.new('P', (1, 1))
    reference.putpalette(palette.reshape(-1).tolist())
    return np.asarray(Image.fromarray(rgb).quantize(palette=reference, dither=Image.Dither.NONE), dtype=np.uint8).copy()


def painted_tiles(name, tiles, palette, sheets):
    indexed, rgb = [], []
    for sheet, cols, ids in SHEETS:
        with Image.open(sheets / f'{name}-{sheet}-gen.png') as im:
            rows = len(ids)//cols
            if abs(im.width/im.height-cols/rows) > .02:
                raise ValueError(f'{name}-{sheet}: incorrect aspect ratio')
            art = im.convert('RGB').resize((cols*128, rows*128), Image.Resampling.LANCZOS)
        for n, i in enumerate(ids):
            tile = register(art.crop((n%cols*128, n//cols*128, (n%cols+1)*128, (n//cols+1)*128)), palette[tiles[i]])
            ix = quantize(tile, palette)
            edge = scale4(tiles[i]); ix[0,:] = edge[0,:]; ix[-1,:] = edge[-1,:]; ix[:,0] = edge[:,0]; ix[:,-1] = edge[:,-1]
            indexed.append((i, ix)); rgb.append((i, tile))
    return np.stack([v for _, v in sorted(indexed)]), np.stack([v for _, v in sorted(rgb)])


def indexed_png(indices, palette, transparent=False):
    image = Image.frombytes('P', (indices.shape[1], indices.shape[0]), indices.tobytes())
    image.putpalette(palette.reshape(-1).tolist())
    if transparent: image.info['transparency'] = 0
    return png_bytes(image)


def material_layers(output, category, bank, indices, colors, palette):
    folder = f'{category}/{bank}'
    result = {'indexed': put(output, f'{folder}/indexed.u8', indices.tobytes(), 128)}
    result['albedo'] = put(output, f'{folder}/albedo.png', png_bytes(Image.fromarray(colors)))
    lum = np.asarray(Image.fromarray(colors).convert('L'), np.float32) / 255
    gy, gx = np.gradient(lum)
    normal = np.stack([np.clip(128-gx*128,0,255), np.clip(128-gy*128,0,255), np.full_like(gx,255), lum*255], axis=2).astype(np.uint8)
    result['normal_height'] = put(output, f'{folder}/normal_height.png', png_bytes(Image.fromarray(normal)))
    result['emissive'] = put(output, f'{folder}/emissive.png', png_bytes(Image.fromarray(np.zeros_like(colors))))
    put(output, f'{folder}/indexed.png', indexed_png(indices, palette))
    return result


def atlas(tiles):
    out = np.zeros((1280, 2048) + tiles.shape[3:], dtype=np.uint8)
    for i, tile in enumerate(tiles):
        out[i//16*128:(i//16+1)*128, i%16*128:(i%16+1)*128] = tile
    return out


def sprite_material_layers(output, bank, painted, palette):
    # Shelf-pack all frames, preserving selector/ordinal coordinates in the sidecar.
    area = sum(frame.shape[0]*frame.shape[1]*16 for _, _, frame, _, _, _ in painted)
    widest = max((frame.shape[1]*4 for _, _, frame, _, _, _ in painted), default=1)
    width = min(8192, max(128, 1 << (max(widest, int(area**.5))-1).bit_length()))
    x = y = row_height = 0
    placements = []
    for selector, ordinal, frame, pixels, colors, mask in painted:
        h, w = colors.shape[:2]
        if w > width: raise ValueError('sprite exceeds atlas width')
        if x+w > width: x=0; y+=row_height; row_height=0
        placements.append((selector, ordinal, x, y, w, h, colors, mask, pixels))
        x += w; row_height=max(row_height,h)
    height = max(1, y+row_height)
    rgba = np.zeros((height, width, 4), dtype=np.uint8)
    mapping = []
    indexed = np.zeros((height, width), dtype=np.uint8)
    for selector, ordinal, x, y, w, h, colors, mask, pixels in placements:
        rgba[y:y+h,x:x+w,:3] = colors
        rgba[y:y+h,x:x+w,3] = mask*255
        indexed[y:y+h,x:x+w] = pixels
        mapping.append({'selector':selector,'ordinal':ordinal,'x':x,'y':y,'width':w,'height':h})
    folder = f'tmap/{bank}'
    put(output, f'{folder}/indexed.png', indexed_png(indexed, palette, transparent=True))
    result = {'albedo': put(output, f'{folder}/albedo.png', png_bytes(Image.fromarray(rgba)))}
    lum = np.asarray(Image.fromarray(rgba).convert('L'), np.float32) / 255
    gy, gx = np.gradient(lum)
    normal = np.stack([np.clip(128-gx*128,0,255), np.clip(128-gy*128,0,255), np.full_like(gx,255), lum*255], axis=2).astype(np.uint8)
    result['normal_height'] = put(output, f'{folder}/normal_height.png', png_bytes(Image.fromarray(normal)))
    result['emissive'] = put(output, f'{folder}/emissive.png', png_bytes(Image.fromarray(np.zeros_like(rgba))))
    return result, mapping


def flight_atlas(output, bank, albedo, mapping, env):
    """Precompute the default browser shelf layout. Keep the original for smaller GPUs."""
    static = {r['index'] for r in env[1]['tmaps']['textures']
              if not r.get('source_empty') and not r['animated'] and r['frame_count'] == 1}
    rows = sorted((r for r in mapping if r['selector'] in static and r['ordinal'] == 0),
                  key=lambda r: -r['height'])
    if not rows:
        return None
    width = 4096
    for divisor in (1, 2, 4):
        x = y = shelf = 0
        layout = []
        for r in rows:
            w, h = r['width']//divisor, r['height']//divisor
            if x+w+2 > width:
                x = 0
                y += shelf
                shelf = 0
            if w+2 > width or y+h+2 > 5120:
                break
            layout.append([r['selector'], r['x'], r['y'], w, h, x+1, y+1])
            x += w+2
            shelf = max(shelf, h+2)
        else:
            break
    else:
        return None
    image = Image.new('RGBA', (width, y+shelf))
    with Image.open(output / 'tmap' / bank / 'albedo.png') as source:
        for _, sx, sy, w, h, dx, dy in layout:
            right, bottom = sx+w*divisor, sy+h*divisor
            if min(sx, sy) < 0 or right > source.width or bottom > source.height:
                raise ValueError('Invalid source sprite bounds')
            tile = source.crop((sx, sy, right, bottom))
            if divisor > 1:
                # At a half-pixel tie Canvas selects the preceding texel, unlike Pillow.
                start = (divisor-1)//2
                tile = Image.fromarray(np.asarray(tile)[start::divisor, start::divisor])
            # Canvas discards RGB under fully transparent pixels. The source mask is binary.
            mask = tile.getchannel('A')
            if any(mask.histogram()[1:255]):
                return None
            image.paste(tile, (dx, dy), mask)
    file = put(output, f'tmap/{bank}/flight.png', png_bytes(image))
    return dict(file, source=albedo['sha256'], layout=sha(json.dumps(layout, separators=(',', ':')).encode()))


def add_flight_atlases(output, envs, manifest, meta):
    # Only day and night use the painted static sprites. Caves use source billboards.
    for bank in ('TMAPS0-0', 'TMAPS1-0'):
        mapping = meta.get('sprite_atlas', {}).get(bank)
        if not mapping:
            continue
        env = next((envs[t] for t, _, b in BANKS.values() if b == bank and t in envs), None)
        if env is None:
            raise ValueError(f'{bank}: missing installed environment cache')
        layer = manifest['banks']['tmap'][bank]['albedo']
        if sha(read(output, f'tmap/{bank}/albedo.png')) != layer['sha256']:
            raise ValueError(f'{bank}: albedo hash mismatch')
        meta.get('flight_atlas', {}).pop(bank, None)
        atlas = flight_atlas(output, bank, layer, mapping, env)
        if atlas:
            meta.setdefault('flight_atlas', {})[bank] = atlas


def build(cache, output, mode, chosen, sheets):
    envs = environments(cache)
    if mode == 'flight':
        # Upgrade an existing repainted pack without the original paint sheets.
        manifest = json.loads((output / 'pack.json').read_text())
        meta = json.loads((output / 'provenance.json').read_text())
        add_flight_atlases(output, envs, manifest, meta)
        if not meta.get('flight_atlas'):
            raise ValueError('No compatible repainted sprite banks found')
        (output / 'provenance.json').write_text(json.dumps(meta, indent=2)+'\n')
        return
    missing = [BANKS[n][0] for n in chosen if BANKS[n][0] not in envs]
    if missing:
        raise ValueError('missing installed environment caches: ' + ', '.join(missing))
    output.mkdir(parents=True, exist_ok=True)
    manifest = {'schema': 'carpet-visual-pack/v2', 'id': 'mc2-' + mode, 'name': 'MC2 ' + mode,
                'version': '1', 'author': 'MagicCarpet', 'game_id': 'magic_carpet_2',
                'banks': {'terrain': {}, 'sky': {}, 'tmap': {}}, 'assets': {}}
    meta = {'mode': mode, 'targets': {'mc2': True, 'games': []}, 'capabilities': ['indexed'], 'terrain_source_sha256': {}, 'provenance': ('Generated from user-owned installed environment caches; source-registered painted sheets.' if mode == 'repainted' else 'Generated from user-owned installed environment caches; Scale2x applied independently per frame.')}
    for name in chosen:
        terrain_bank, sky_bank, tmap_bank = BANKS[name]
        env = envs[terrain_bank]; tiles, pal, sky = source(env)
        if mode == 'references':
            refs(name, tiles, pal, sky, output)
            sprite_references(name, env, pal, output)
            continue
        meta['terrain_source_sha256'][terrain_bank] = sha(tiles.tobytes())
        if mode == 'repainted':
            meta.setdefault('generated_sheet_sha256', {}).update({p.name: sha(p.read_bytes()) for p in sorted(sheets.glob(name + '-*-gen.png'))})
        if mode == 'repainted':
            scaled, colors = painted_tiles(name, tiles, pal, sheets)
        else:
            scaled = np.stack([scale4(tile) for tile in tiles]); colors = None
        if colors is None:
            desc = {'indexed': put(output, f'terrain/{terrain_bank}/indexed.u8', scaled.tobytes(), 128)}
        else:
            desc = material_layers(output, 'terrain', terrain_bank, atlas(scaled), atlas(colors), pal)
            # Terrain indexed.u8 is tile-major; PNG layers use a 16-column atlas.
            desc['indexed'] = put(output, f'terrain/{terrain_bank}/indexed.u8', scaled.tobytes(), 128)
        manifest['banks']['terrain'][terrain_bank] = desc
        if sky_bank and sky_bank not in manifest['banks']['sky']:
            if mode == 'repainted':
                with Image.open(sheets / f'{name}-sky-gen.png') as im:
                    if abs(im.width / im.height - 1) > .02:
                        raise ValueError(f'{name}-sky: incorrect aspect ratio')
                    paint = im.convert('RGB').resize((1024, 1024), Image.Resampling.LANCZOS)
                color = register(paint, pal[sky]); sky_scaled = quantize(color, pal)
                manifest['banks']['sky'][sky_bank] = material_layers(output, 'sky', sky_bank, sky_scaled, color, pal)
            else:
                sky_scaled = scale4(sky)
                manifest['banks']['sky'][sky_bank] = {'indexed': put(output, f'sky/{sky_bank}/indexed.u8', sky_scaled.tobytes(), 128)}
        if tmap_bank not in manifest['banks']['tmap']:
            records = bytearray(b'MC2HDW2\0\0\0\0\0'); count = 0
            painted = list(painted_sprites(name, env, pal, sheets)) if mode == 'repainted' else None
            frames = ((selector, ordinal, frame, pixels) for selector, ordinal, frame, pixels, _, _ in painted) if painted is not None else ((selector, ordinal, frame, scale4(frame)) for selector, ordinal, frame in sprite_frames(env))
            for selector, ordinal, frame, pixels in frames:
                records += struct.pack('<HHHH', selector, ordinal, frame.shape[1], frame.shape[0]); records += pixels.tobytes(); count += 1
            struct.pack_into('<I', records, 8, count)
            sprite_desc = {'indexed': put(output, f'tmap/{tmap_bank}/indexed.bin', bytes(records), 128)}
            if painted is not None:
                layers, mapping = sprite_material_layers(output, tmap_bank, painted, pal)
                sprite_desc.update(layers)
                meta.setdefault('sprite_atlas', {})[tmap_bank] = mapping
            manifest['banks']['tmap'][tmap_bank] = sprite_desc
        print(f'{name}: terrain {len(scaled)} tiles', flush=True)
    if mode == 'repainted':
        add_flight_atlases(output, envs, manifest, meta)
    if mode != 'references':
        (output / 'pack.json').write_text(json.dumps(manifest, indent=2)+'\n')
        (output / 'provenance.json').write_text(json.dumps(meta, indent=2)+'\n')
        (output / 'qa.json').write_text(json.dumps({'terrain_banks': sorted(manifest['banks']['terrain']), 'sky_banks': sorted(manifest['banks']['sky']), 'tmap_banks': sorted(manifest['banks']['tmap']), 'terrain_tiles_per_bank': 152, 'sprite_records': 'selector and frame ordinal; source transparency retained', 'sha256': {layer['path']: layer['sha256'] for banks in manifest['banks'].values() for bank in banks.values() for layer in bank.values()}}, indent=2)+'\n')


def build_salt_meadow(output):
    # The sample source is original, redistributable art. It does not read retail caches.
    sys.path.insert(0, str(ROOT / 'games/salt-meadow'))
    import build_sample as sample
    import landscape
    output.mkdir(parents=True, exist_ok=True)
    palette = np.asarray(landscape.palette(sample.PALETTE, True), dtype=np.uint8)
    original = np.frombuffer(landscape.terrain_atlas(), np.uint8).reshape(608, 256)
    tiles = np.stack([scale4(original[(i//8)*32:(i//8+1)*32, (i%8)*32:(i%8+1)*32]) for i in range(152)])
    terrain = atlas(tiles)
    sky = scale4(np.frombuffer(landscape.sky(True), np.uint8).reshape(256, 256))
    manifest = {'schema': 'carpet-visual-pack/v2', 'id': 'salt-meadow-upscaled', 'name': 'Salt Meadow Upscaled',
                'version': '1', 'author': 'MagicCarpet', 'game_id': sample.GAME, 'banks': {}, 'assets': {}}
    for slot, array in [('terrain.textures', terrain), ('sky.panorama', sky)]:
        path = 'assets/' + slot + '.png'
        put(output, path, png_bytes(Image.fromarray(palette[array])))
        manifest['assets'][slot] = path
    for slot, rows in [('presentation.creature.goat.sprite', sample.GOAT), ('presentation.spell.fireball.projectile_asset', sample.FLAME)]:
        pixels = np.asarray([[0 if c == '.' else int(c, 16) for c in row] for row in rows], dtype=np.uint8)
        pixels = scale4(pixels)
        rgba = np.zeros((*pixels.shape, 4), np.uint8)
        rgba[:,:,:3] = palette[pixels]; rgba[:,:,3] = (pixels != 0)*255
        path = 'assets/' + slot + '.png'; put(output, path, png_bytes(Image.fromarray(rgba)))
        manifest['assets'][slot] = path
    (output / 'pack.json').write_text(json.dumps(manifest, indent=2)+'\n')
    (output / 'provenance.json').write_text(json.dumps({'targets': {'mc2': False, 'games': [sample.GAME]}, 'provenance': 'Original Salt Meadow generated artwork', 'capabilities': ['semantic_assets']}, indent=2)+'\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--mode', required=True, choices=['upscaled','references','repainted','flight'],
                        help='flight adds browser atlases to an existing repainted pack in --output')
    parser.add_argument('--bank', default='all', choices=[*BANKS, 'all'])
    parser.add_argument('--game', choices=['salt-meadow'])
    parser.add_argument('--cache', type=Path, default=ROOT/'private/installed/mc2')
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--sheets', type=Path)
    args = parser.parse_args()
    if args.game:
        if args.mode != 'upscaled':
            parser.error('--game salt-meadow currently supports upscaled mode only')
        build_salt_meadow(args.output)
        return
    if args.mode == 'repainted' and not args.sheets:
        parser.error('--sheets is required for repainted mode')
    build(args.cache, args.output, args.mode, list(BANKS) if args.bank == 'all' else [args.bank], args.sheets)

if __name__ == '__main__':
    main()
