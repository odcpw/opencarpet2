#!/usr/bin/env python3
"""Owner-local MC2 FMV import. No original media is shipped with the client."""
from __future__ import annotations
import hashlib
import json
import re
import struct
import tempfile
from pathlib import Path
import build_cache as cache

SCHEMA = 'mc2-frontend-media/v1'

class Reader:
    def __init__(self, data: bytes):
        self.data, self.pos = data, 0
    def take(self, n: int) -> bytes:
        if n < 0 or self.pos + n > len(self.data):
            raise cache.CacheError(f'truncated FMV chunk at byte {self.pos}, need {n}')
        value = self.data[self.pos:self.pos+n]
        self.pos += n
        return value
    def number(self, fmt: str) -> int:
        return struct.unpack(fmt, self.take(struct.calcsize(fmt)))[0]

def decode_frames(payload: bytes):
    """Persistent indexed pixels/palette; all reads and writes are bounded.

    The source's height_17DB48 is the scanline width (header field at 8).
    Normal ReadFrame accepts F1FA only; the final ring frame is not played.
    """
    r = Reader(payload)
    size, magic, count, width, height = struct.unpack('<I4H', r.take(12))
    if size != 12 or magic != 0xAF12 or not 1 < count <= 20000 or not (0 < width <= 640 and 0 < height <= 480):
        raise cache.CacheError('invalid MC2 FMV 12-byte header')
    pixels, palette = bytearray(width*height), bytearray(768)
    def put(y, x, data):
        if y < 0 or y >= height or x < 0 or x + len(data) > width:
            raise cache.CacheError(f'FMV write outside {width}x{height} at {x},{y}')
        pixels[y*width+x:y*width+x+len(data)] = data
    for frame in range(count-1):
        extent, kind, chunks = struct.unpack('<IHH', r.take(8))
        r.take(8)
        if kind != 0xF1FA or extent < 16:
            raise cache.CacheError(f'frame {frame}: invalid frame type {kind:#x} or size {extent}')
        body = Reader(r.take(extent-16))
        try:
            for _ in range(chunks):
                length, kind = struct.unpack('<IH', body.take(6))
                if length < 6:
                    raise cache.CacheError('chunk size smaller than header')
                c = Reader(body.take(length-6))
                if kind in (4, 11):
                    packets, index = c.number('<H'), 0
                    for _ in range(packets):
                        index += c.number('<B')
                        n = c.number('<B') or 256
                        if index+n > 256:
                            raise cache.CacheError('palette packet exceeds 256 colors')
                        palette[index*3:(index+n)*3] = c.take(n*3)
                        index += n
                elif kind == 13:
                    pixels[:] = bytes(len(pixels))
                elif kind == 16:
                    pixels[:] = c.take(len(pixels))
                elif kind == 15:
                    for y in range(height):
                        c.take(1)  # obsolete packet count; stop at scanline width
                        x = 0
                        while x < width:
                            n = c.number('<b')
                            if n == 0: raise cache.CacheError('zero BRUN run')
                            data = c.take(1)*n if n > 0 else c.take(-n)
                            put(y, x, data)
                            x += len(data)
                elif kind == 12:
                    y, lines = c.number('<H'), c.number('<H')
                    for y in range(y, y+lines):
                        x = 0
                        for _ in range(c.number('<B')):
                            x += c.number('<B')
                            n = c.number('<b')
                            data = c.take(n) if n >= 0 else c.take(1)*(-n)
                            put(y, x, data)
                            x += len(data)
                elif kind == 7:
                    lines, y = c.number('<H'), 0
                    while lines:
                        op = c.number('<h')
                        if op < 0:
                            if op & 0x4000: y += -op
                            else: put(y, width-1, bytes([op & 255]))
                            continue
                        x = 0
                        for _ in range(op):
                            x += c.number('<B')
                            n = c.number('<b')
                            data = c.take(n*2) if n >= 0 else c.take(2)*(-n)
                            put(y, x, data)
                            x += len(data)
                        y += 1
                        lines -= 1
                # PSTAMP and unknown sized chunks are deliberately skipped.
        except cache.CacheError as e:
            raise cache.CacheError(f'frame {frame}, chunk {kind}: {e}') from e
        # remc2 installs both palette packet forms as VGA channels, without
        # converting COLOUR256. Preserve that arithmetic at the presentation edge.
        yield width, height, bytes(pixels), bytes(palette)

def event_table(clip_id: str) -> list[dict]:
    return cache.load_asset_metadata("media-timings.json")[clip_id]


def credit_records() -> list[str]:
    return cache.load_asset_metadata("credits.json")

def build(owner: Path, output: Path, language: int = 1) -> dict:
    owner = owner.resolve(strict=True)
    output.mkdir(parents=True, exist_ok=False)
    outputs = []
    def write(path, data):
        target = output/path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
        outputs.append(dict(path=path, bytes=len(data), sha256=hashlib.sha256(data).hexdigest()))
    clips = []
    clip_sources = [('intro1', 'INTRO.DAT'), ('intro2', 'INTRO2.DAT')]
    clip_sources += [(f'cut{index}', f'CUT{index}.DAT') for index in range(1, 7)]
    for clip_id, name in clip_sources:
        source = cache.confined_source(owner, f'INTRO/{name}').read_bytes()
        frames_path = f'{clip_id}.frames'
        digest = hashlib.sha256()
        count = 0
        with (output/frames_path).open('xb') as target:
            for width,height,pixels,palette in decode_frames(source):
                data = pixels+palette
                digest.update(data)
                target.write(data)
                count += 1
        outputs.append(dict(path=frames_path,bytes=(width*height+768)*count,sha256=digest.hexdigest()))
        clips.append(dict(id=clip_id,width=width,height=height,frame_count=count,frames_path=frames_path,
                          source_sha256=hashlib.sha256(source).hexdigest(),events=event_table(clip_id)))
    with tempfile.TemporaryDirectory(prefix='mc-media-') as temp:
        work = Path(temp)
        decoder, _ = cache.compile_rnc_decoder(work)
        screens = cache.confined_source(owner,'DATA/SCREENS/HSCREEN0.DAT').read_bytes()
        welcome = cache.decode_container_blob(decoder,screens,0x178E5F,64000,work,'welcome')
        pal = cache.decode_container_blob(decoder,screens,0x17C118,768,work,'welcome-pal')
        if len(welcome) != 64000 or len(pal) != 768:
            raise cache.CacheError('welcome screen extent is not 320x200 + 768')
        write('welcome.frames',welcome+pal)
        clips.insert(0,dict(id='welcome',width=320,height=200,frame_count=1,frames_path='welcome.frames',events=[]))
        glyphdata = cache.decode_container_blob(decoder,screens,0x164FCD,struct.unpack_from('>I',screens,0x164FCD+4)[0],work,'intro-font')
        glyphtable = cache.decode_container_blob(decoder,screens,0x165329,struct.unpack_from('>I',screens,0x165329+4)[0],work,'intro-table')
        glyphs=[]
        for index,(offset,width,height) in enumerate(cache.bitmap_records(glyphtable)):
            pixels,mask,_ = cache.materialize_indexed_rle(glyphdata,offset,width,height)
            path=f'glyph-{index}.mask'
            write(path,mask)
            glyphs.append(dict(index=index,width=width,height=height,path=path))
        # Credits use HSCREEN bank6, with the source table advanced by one
        # before character lookup. Keep masks indexed by the unshifted table.
        credits_pixels = cache.decode_container_blob(decoder, screens, 0x16554D, 640*480, work, 'credits-background')
        credits_palette = cache.decode_container_blob(decoder, screens, 0x178B5F, 768, work, 'credits-palette')
        if max(credits_palette) > 63:
            raise cache.CacheError('credits palette is not RGB6')
        write('credits.frames', credits_pixels + credits_palette)
        credits_font_data = cache.decode_container_blob(decoder, screens, 0x1641FC, 12754, work, 'credits-font')
        credits_font_table = cache.bitmap_records(cache.decode_container_blob(
            decoder, screens, 0x1646BA, 1638, work, 'credits-font-table'))
        if len(credits_font_table) != 273 or credits_font_table[66][1:] != (8, 14):
            raise cache.CacheError('pinned credits font table changed')
        credits_mask = bytearray(160 * 252)
        credits_glyphs = []
        for index, (offset, width, height) in enumerate(credits_font_table):
            if width > 10 or height > 14:
                raise cache.CacheError('credits glyph exceeds source atlas cell')
            _, mask, _ = cache.materialize_indexed_rle(credits_font_data, offset, width, height)
            x, y = index % 16 * 10, index // 16 * 14
            for row in range(height):
                credits_mask[(y+row)*160+x:(y+row)*160+x+width] = mask[row*width:(row+1)*width]
            credits_glyphs.append(dict(index=index, width=width, height=height))
        write('credits-font.mask', bytes(credits_mask))
        credits_art = dict(frames_path='credits.frames', width=640, height=480,
            font_path='credits-font.mask', font_width=160, font_height=252,
            advance_x=8, advance_y=14, glyphs=credits_glyphs)
        language_bytes=cache.confined_source(owner,f'LANGUAGE/L{language}.TXT').read_bytes()
        subtitles=[row.decode('cp1252') for row in cache.language_records(language_bytes)]
        audio=[]
        sound_banks = [(bank, range(1,20) if bank == 4 else (1,2) if bank == 9 else (1,2,3))
                       for bank in range(4,10)]
        audio_sources = [('SOUND', bank, 6, 3, slots) for bank, slots in sound_banks]
        audio_sources.append(('MUSIC',0,4,0,[2,4,5,6]))
        for filename,selector,rows,row,slots in audio_sources:
            container=cache.confined_source(owner,f'SOUND/{filename}.DAT').read_bytes()
            _,desc=cache.container_descriptor(container,count_rows=rows,selector=selector,row=row,label=filename)
            label=f'{filename.lower()}-{selector}'
            meta=cache.decode_container_blob(decoder,container,desc['metadata_offset'],desc['metadata_size'],work,label+'-meta')
            data=cache.decode_container_blob(decoder,container,desc['data_offset'],desc['data_size'],work,label+'-data')
            records=cache.packed_audio_records(meta,data,expected_count=(len(meta)-32)//32,label=filename)
            if filename=='MUSIC':
                converter,_=cache.compile_xmi_converter(work)
                renderer,_=cache.compile_adl_renderer()
            for slot in slots:
                record=records[slot-1]
                payload=data[record['relative_data_offset']:record['relative_data_offset']+record['bytes']]
                path=(f'audio/sound-bank{selector}-{slot}.wav' if filename == 'SOUND' and selector != 4
                      else f'audio/{filename.lower()}-{slot}.wav')
                if filename=='MUSIC':
                    midi=cache.transcode_xmi(converter,payload,work,f'media-{slot}')
                    payload=cache.render_midi_wave(renderer,midi,work,f'media-{slot}')
                cache.wav_properties(payload,path)
                write(path,payload)
                audio.append(dict(kind=filename.lower(),bank=selector,id=slot,path=path,filename=record['filename']))
    result=dict(schema=SCHEMA,clips=clips,audio=audio,glyphs=glyphs,subtitles=subtitles,
                credits=credit_records(),credits_art=credits_art,
                subtitles_enabled=language!=2,language=language,outputs=outputs,
                music_renderer='user-installed synth or Python additive synthesis')
    (output/'media.json').write_bytes(cache.canonical_json(result))
    return result
