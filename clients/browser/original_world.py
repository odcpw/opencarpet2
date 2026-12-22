"""Read generation-bound native terrain and source-selected 3D presentation rows."""
from __future__ import annotations

import ctypes as c
import gzip
import struct
from functools import lru_cache


class EntityPresentation(c.Structure):
    _fields_ = [('abi_version', c.c_uint32), ('struct_size', c.c_uint32),
                ('generation', c.c_uint64), ('tick', c.c_uint64),
                ('entity_index', c.c_uint16), ('source_id', c.c_uint16),
                ('render_parameter_index', c.c_uint16), ('base_tmap', c.c_uint16),
                ('selected_tmap', c.c_uint16), ('logical_height', c.c_uint16),
                ('render_mode', c.c_uint8), ('orientation_sector', c.c_uint8),
                ('mirrored', c.c_uint8), ('reserved_0', c.c_uint8),
                ('x', c.c_uint16), ('y', c.c_uint16), ('z', c.c_int16), ('yaw', c.c_int16),
                ('pixel_mode', c.c_uint8), ('owner_color', c.c_uint8), ('brightness', c.c_uint16),
                ('draw_order', c.c_uint32), ('control_flags', c.c_uint32),
                ('primary_depth_adjustment', c.c_int16), ('reserved', c.c_uint16)]


if c.sizeof(EntityPresentation) != 64:
    raise RuntimeError('unsupported native world ABI layout')

_SELECTOR = struct.Struct('<H')
_DRAW_ORDER = struct.Struct('<I')


def presented_selectors(packet: bytes | None, asked: set[int]) -> set[int]:
    """Filter draw receipts through a retained MCW1 publication."""
    if not packet or packet[:4] != b'MCW1':
        return set()
    selectors = set()
    for offset in range(64 + 768, len(packet), c.sizeof(EntityPresentation)):
        selector = _SELECTOR.unpack_from(packet, offset + EntityPresentation.selected_tmap.offset)[0]
        if selector in asked and _DRAW_ORDER.unpack_from(packet, offset + EntityPresentation.draw_order.offset)[0] != 0xffff_ffff:
            selectors.add(selector)
    return selectors


@lru_cache(maxsize=4)
def compressed_terrain(planes: bytes) -> bytes:
    """Cache the HTTP representation only for clients that actually request it."""
    return gzip.compress(planes, compresslevel=1, mtime=0)


class OriginalWorld:
    PLANE_NAMES = ('types', 'height', 'shade', 'angle', 'secondary')

    def __init__(self, native):
        self.native = native
        self.epoch = None
        self.terrain = None
        self.revision = 0
        lib = native.lib
        for name, args in {
            'mc_native_campaign_palette_copy': [c.c_uint64, c.c_uint64, c.c_uint64, c.c_void_p, c.c_uint32, c.POINTER(c.c_uint32)],
            'mc_native_campaign_terrain_plane_copy_u8': [c.c_uint64, c.c_uint64, c.c_uint32, c.c_void_p, c.c_uint32, c.c_void_p],
            'mc_native_campaign_world_entity_presentations_copy': [c.c_uint64, c.c_uint64, c.c_uint64, c.c_int16, c.c_void_p, c.c_uint32, c.c_uint32, c.c_void_p],
        }.items():
            fn = getattr(lib, name); fn.argtypes = args; fn.restype = c.c_int32
        self.visuals = getattr(lib, 'mc_native_campaign_spell_visuals_copy_v1', None)
        if self.visuals:
            self.visuals.argtypes = [c.c_uint64, c.c_uint64, c.c_uint64, c.c_void_p,
                                     c.c_uint32, c.c_uint32, c.c_void_p]
            self.visuals.restype = c.c_int32
            self.visual_rows = (c.c_uint16 * (4096 * 8))()
        self.rows = (EntityPresentation * 65536)()
        self.plane_bytes = bytearray(65536 * len(self.PLANE_NAMES))
        self.plane_buffers = [(c.c_uint8 * 65536).from_buffer(self.plane_bytes, i * 65536)
                              for i in range(len(self.PLANE_NAMES))]

    @property
    def terrain_gzip(self):
        return compressed_terrain(self.terrain) if self.terrain is not None else None

    def read_palette(self, generation, tick):
        palette = (c.c_uint8 * 768)()
        written = c.c_uint32()
        self.native.check(self.native.lib.mc_native_campaign_palette_copy(
            self.native.handle, generation, tick, palette, len(palette), c.byref(written)),
            'campaign palette')
        if written.value != len(palette):
            raise RuntimeError('incomplete native campaign palette')
        return bytes(palette)

    def read_terrain(self, generation, tick, epoch):
        native = self.native
        if native.counters()[1:] != (generation, tick):
            raise RuntimeError('stale native terrain read')
        # The mutation counter omits visual changes such as startup lighting.
        # Compare the five displayed planes directly. The canonical terrain hash
        # also traverses the unrelated entity-index plane and voxel state.
        written = c.c_uint32()
        for kind, data in enumerate(self.plane_buffers):
            native.check(native.lib.mc_native_campaign_terrain_plane_copy_u8(
                native.handle, generation, kind, data, len(data), c.byref(written)), 'terrain plane copy')
            if written.value != len(data):
                raise RuntimeError('short native terrain plane')
        if epoch != self.epoch or self.terrain != self.plane_bytes:
            self.terrain = bytes(self.plane_bytes)
            self.epoch = epoch
            self.revision += 1
        return self.revision, self.terrain

    def spell_visuals(self, generation, tick):
        if not self.visuals:
            return []
        count = c.c_uint32()
        self.native.check(self.visuals(self.native.handle, generation, tick, self.visual_rows,
                                       4096, 16, c.byref(count)), 'campaign spell visuals')
        if count.value > 4096:
            raise RuntimeError('invalid spell visual count')
        return self.visual_rows[:count.value * 8]

    def read_entities(self, generation, tick, yaw):
        native = self.native
        written = c.c_uint32()
        native.check(native.lib.mc_native_campaign_world_entity_presentations_copy(native.handle, generation, tick, yaw, self.rows, len(self.rows), c.sizeof(EntityPresentation), c.byref(written)), 'world entity presentations')
        if written.value > len(self.rows): raise RuntimeError('invalid native entity count')
        for row in self.rows[:written.value]:
            if (row.abi_version, row.struct_size, row.generation, row.tick) != (2, 64, generation, tick):
                raise RuntimeError('stale native entity presentation')
        return c.string_at(c.addressof(self.rows), written.value * c.sizeof(EntityPresentation)), written.value

    def read(self, generation, tick, yaw, epoch):
        revision, terrain = self.read_terrain(generation, tick, epoch)
        rows, count = self.read_entities(generation, tick, yaw)
        return revision, terrain, rows, count


class CampaignEntity(c.Structure):
    _fields_ = [('abi', c.c_uint32), ('size', c.c_uint32),
                ('entity_index', c.c_uint16), ('source_id', c.c_uint16),
                ('next_relation', c.c_uint16), ('parameter_relation', c.c_uint16),
                ('authority', c.c_uint8), ('active', c.c_uint8), ('class_id', c.c_uint8),
                ('model', c.c_uint8), ('action', c.c_uint8), ('phase', c.c_uint8),
                ('x', c.c_uint16), ('y', c.c_uint16), ('z', c.c_int16),
                ('yaw', c.c_int16), ('pitch', c.c_int16), ('fov', c.c_int16),
                ('speed', c.c_int16), ('reserved', c.c_uint32 * 4)]


class CharacterBase(c.Structure):
    _fields_ = [('abi', c.c_uint32), ('size', c.c_uint32), ('generation', c.c_uint64), ('tick', c.c_uint64),
                ('slot_generation', c.c_uint32), ('parent_generation', c.c_uint32),
                ('entity_index', c.c_uint16), ('source_id', c.c_uint16), ('parent_index', c.c_uint16), ('parent_id', c.c_uint16),
                ('class_id', c.c_uint8), ('model', c.c_uint8), ('action', c.c_uint8), ('phase', c.c_uint8),
                ('active', c.c_uint8), ('has_target', c.c_uint8), ('has_parent', c.c_uint8), ('stance', c.c_uint8),
                ('x', c.c_uint16), ('y', c.c_uint16), ('z', c.c_int16), ('yaw', c.c_int16),
                ('pitch', c.c_int16), ('speed', c.c_int16), ('life', c.c_int32),
                ('target_index', c.c_uint16), ('target_x', c.c_uint16), ('target_y', c.c_uint16), ('target_z', c.c_int16),
                ('control_flags', c.c_uint32), ('age_ticks', c.c_uint16), ('render_parameter', c.c_uint16)]


class Character(c.Structure):
    _fields_ = [('base', CharacterBase), ('roll', c.c_int16), ('source_half_width', c.c_uint16),
                ('render_height', c.c_uint16), ('previous_index', c.c_uint16), ('next_index', c.c_uint16),
                ('part_index', c.c_uint16), ('lifecycle_flags', c.c_uint32)]


class Building(c.Structure):
    _fields_ = [('abi', c.c_uint32), ('size', c.c_uint32), ('generation', c.c_uint64), ('tick', c.c_uint64),
                ('slot_generation', c.c_uint32), ('source_slot', c.c_uint16), ('source_id', c.c_uint16),
                ('building_index', c.c_uint8), ('action', c.c_uint8), ('active', c.c_uint8), ('drawing', c.c_uint8),
                ('x', c.c_uint16), ('y', c.c_uint16), ('z', c.c_int16), ('reserved', c.c_uint16 * 3)]


class CastleChild(c.Structure):
    _fields_ = [('abi', c.c_uint32), ('size', c.c_uint32), ('generation', c.c_uint64), ('tick', c.c_uint64),
                ('slot_generation', c.c_uint32), ('castle_generation', c.c_uint32), ('target_generation', c.c_uint32),
                ('entity_index', c.c_uint16), ('source_id', c.c_uint16), ('owner_entity_index', c.c_uint16),
                ('player_entity_index', c.c_uint16), ('castle_index', c.c_uint16), ('target_index', c.c_uint16),
                ('x', c.c_uint16), ('y', c.c_uint16), ('z', c.c_int16), ('yaw', c.c_int16), ('speed', c.c_int16),
                ('render_parameter', c.c_uint16), ('render_height', c.c_uint16), ('reserved', c.c_uint16),
                ('life', c.c_int32), ('max_life', c.c_int32), ('mana', c.c_int32), ('max_mana', c.c_int32),
                ('control_flags', c.c_uint32), ('class_id', c.c_uint8), ('model', c.c_uint8),
                ('action', c.c_uint8), ('phase', c.c_uint8), ('active', c.c_uint8), ('drawing', c.c_uint8),
                ('owner_player_color', c.c_uint8), ('relation_flags', c.c_uint8)]


class AuthoredTree(c.Structure):
    _fields_ = [('abi', c.c_uint32), ('size', c.c_uint32), ('generation', c.c_uint64), ('tick', c.c_uint64),
                ('slot_generation', c.c_uint32), ('entity_index', c.c_uint16), ('source_id', c.c_uint16),
                ('authored_index', c.c_uint16), ('render_parameter', c.c_uint16), ('render_height', c.c_uint16),
                ('x', c.c_uint16), ('y', c.c_uint16), ('z', c.c_int16), ('life', c.c_int32),
                ('control_flags', c.c_uint32), ('class_id', c.c_uint8), ('model', c.c_uint8),
                ('action', c.c_uint8), ('drawing', c.c_uint8)]


class ManaSphere(c.Structure):
    _fields_ = [('abi', c.c_uint32), ('size', c.c_uint32), ('sphere_id', c.c_uint32),
                ('source_entity_index', c.c_uint16), ('owner_entity_index', c.c_uint16),
                ('authority', c.c_uint8), ('active', c.c_uint8), ('class_id', c.c_uint8), ('model', c.c_uint8),
                ('action', c.c_uint8), ('phase', c.c_uint8), ('render_mode', c.c_uint8), ('reserved_0', c.c_uint8),
                ('x', c.c_uint16), ('y', c.c_uint16), ('z', c.c_int16), ('yaw', c.c_int16),
                ('velocity_x', c.c_int16), ('velocity_y', c.c_int16), ('vertical_velocity', c.c_int16),
                ('render_parameter_index', c.c_uint16), ('base_tmap', c.c_uint16), ('logical_height', c.c_uint16),
                ('mana', c.c_int32), ('assigned_carrier_id', c.c_uint32), ('source_fields', c.c_uint32 * 3)]


class ManaBatch(c.Structure):
    _fields_ = [('abi', c.c_uint32), ('size', c.c_uint32), ('generation', c.c_uint64), ('tick', c.c_uint64),
                ('live_world_hash', c.c_uint64), ('start', c.c_uint32), ('written', c.c_uint32),
                ('total', c.c_uint32), ('has_more', c.c_uint8), ('reserved_0', c.c_uint8 * 3),
                ('reserved', c.c_uint32 * 4)]


MODERN_HEADER = struct.Struct('<4sHHQQQQQIIIIIIIIIIII')
if tuple(map(c.sizeof, (CampaignEntity, CharacterBase, Character, Building, CastleChild, AuthoredTree, ManaSphere, ManaBatch))) != (52, 80, 96, 48, 96, 56, 64, 64):
    raise RuntimeError('unsupported modern native ABI layout')


class ModernWorld:
    """Copy all native projections on the owner thread at one immutable tick."""
    LIMIT = 65536

    def __init__(self, native):
        self.native = native
        u64, u32, ptr = c.c_uint64, c.c_uint32, c.c_void_p
        signatures = {
            'mc_native_campaign_entity_count': [u64, ptr],
            'mc_native_campaign_entities_copy': [u64, u32, ptr, u32, u32, ptr],
            'mc_native_campaign_character_states_copy_v2': [u64, u64, u64, ptr, u32, u32, ptr],
            'mc_game_runtime_buildings_copy_v1': [u64, u64, u64, ptr, u32, u32, ptr],
            'mc_native_campaign_castle_children_copy_v1': [u64, u64, u64, ptr, u32, u32, ptr],
            'mc_native_campaign_authored_trees_copy_v1': [u64, u64, u64, ptr, u32, u32, ptr],
            'mc_native_campaign_mana_spheres_copy': [u64, u64, u32, ptr, u32, u32, ptr, u32],
        }
        for name, args in signatures.items():
            fn = getattr(native.lib, name); fn.argtypes = args; fn.restype = c.c_int32
        self.buffers = [(kind * self.LIMIT)() for kind in (CampaignEntity, Character, Building, CastleChild, AuthoredTree, ManaSphere)]

    def read(self, outer, generation, tick, sequence, epoch):
        native = self.native
        count = c.c_uint32()
        native.check(native.lib.mc_native_campaign_entity_count(native.handle, c.byref(count)), 'modern entity count')
        if count.value > self.LIMIT: raise RuntimeError('modern entity count exceeds limit')
        written = c.c_uint32()
        native.check(native.lib.mc_native_campaign_entities_copy(native.handle, 0, self.buffers[0], count.value,
                     c.sizeof(CampaignEntity), c.byref(written)), 'modern entities')
        if written.value != count.value: raise RuntimeError('short modern entity copy')
        counts = [written.value]
        for name, buffer, kind in zip(('mc_native_campaign_character_states_copy_v2', 'mc_game_runtime_buildings_copy_v1',
                                       'mc_native_campaign_castle_children_copy_v1', 'mc_native_campaign_authored_trees_copy_v1'),
                                      self.buffers[1:], (Character, Building, CastleChild, AuthoredTree)):
            written = c.c_uint32()
            native.check(getattr(native.lib, name)(native.handle, generation, tick, buffer, self.LIMIT,
                         c.sizeof(kind), c.byref(written)), name)
            if written.value > self.LIMIT: raise RuntimeError('modern observation count exceeds limit')
            counts.append(written.value)
        for i, (buffer, count, kind) in enumerate(zip(self.buffers, counts, (CampaignEntity, Character, Building, CastleChild, AuthoredTree))):
            seen = set()
            for row in buffer[:count]:
                base = row.base if i == 1 else row
                if (base.abi, base.size) != (2, c.sizeof(kind)): raise RuntimeError('modern ABI mismatch')
                if i and (base.generation, base.tick) != (generation, tick): raise RuntimeError('stale modern observation')
                key = base.source_slot if i == 2 else base.entity_index
                if key in seen: raise RuntimeError('duplicate modern observation slot')
                seen.add(key)
        batch = ManaBatch()
        native.check(native.lib.mc_native_campaign_mana_spheres_copy(native.handle, generation, 0, self.buffers[5],
                     self.LIMIT, c.sizeof(ManaSphere), c.byref(batch), c.sizeof(batch)), 'modern mana spheres')
        if ((batch.abi, batch.size, batch.generation, batch.tick, batch.start) != (2, 64, generation, tick, 0)
                or batch.written > self.LIMIT or batch.written != batch.total or batch.has_more):
            raise RuntimeError('stale or incomplete modern mana census')
        for row in self.buffers[5][:batch.written]:
            if (row.abi, row.size) != (2, 64): raise RuntimeError('modern mana ABI mismatch')
        counts.append(batch.written)
        sizes = (52, 96, 48, 96, 56, 64)
        # The C Castle-child struct ends at byte 92 and has four alignment
        # bytes. Native struct copies need not initialize padding; never expose it.
        for index in range(counts[3]):
            c.memset(c.addressof(self.buffers[3]) + index * 96 + 92, 0, 4)
        header = MODERN_HEADER.pack(b'MCD1', 1, MODERN_HEADER.size, outer, generation, tick, sequence, epoch,
                                    *(value for pair in zip(counts, sizes) for value in pair))
        return header + b''.join(c.string_at(c.addressof(buffer), count * size)
                                  for buffer, count, size in zip(self.buffers, counts, sizes))
