"""Owner-thread access to the optional native voxel world."""
from __future__ import annotations

import ctypes as c
import json
import math
import struct

from original_world import CampaignEntity


class VoxelState(c.Structure):
    _fields_ = [('abi', c.c_uint32), ('size', c.c_uint32),
                ('generation', c.c_uint64), ('tick', c.c_uint64),
                ('revision', c.c_uint64), ('content_hash', c.c_uint64),
                ('enabled', c.c_uint32), ('removed_count', c.c_uint32),
                ('impact_head', c.c_uint64), ('world_generation', c.c_uint64)]


class OriginalVoxels:
    """Cache only immutable projections, refreshing on native revision or epoch."""
    def __init__(self, native):
        self.native = native
        if c.sizeof(VoxelState) != 64:
            raise RuntimeError('unsupported voxel ABI layout')
        u64, u32, ptr = c.c_uint64, c.c_uint32, c.c_void_p
        for name, args in {
            'mc_game_runtime_voxel_state_v1': [u64, u64, u64, ptr, u32],
            'mc_game_runtime_voxel_snapshot_json_v1': [u64, u64, u64, u32, u64, ptr, u32, ptr],
            'mc_game_runtime_voxel_delta_v2': [u64, u64, u64, u64, ptr, u32, ptr],
            'mc_game_runtime_voxel_enable_json_v1': [u64, u64, u64, ptr, u32],
            'mc_native_campaign_entity_count': [u64, ptr],
            'mc_native_campaign_entities_copy': [u64, u32, ptr, u32, u32, ptr],
        }.items():
            fn = getattr(native.lib, name); fn.argtypes = args; fn.restype = c.c_int32
        self.key = None
        self.projection = None
        self.clusters = []

    def state(self, generation, tick):
        state = VoxelState()
        self.native.check(self.native.lib.mc_game_runtime_voxel_state_v1(
            self.native.handle, generation, tick, c.byref(state), c.sizeof(state)), 'voxel state')
        if (state.abi, state.size, state.generation, state.tick) != (2, 64, generation, tick) or state.enabled not in (0, 1):
            raise RuntimeError('invalid native voxel state')
        return state

    def enable_seed(self, seed, height_plane, generation, tick):
        """Use retained seam samples only if the live house and local terrain match."""
        if len(height_plane) != 65536 or len(seed.get('height_plane', [])) != 65536 or len(seed.get('modern_heights', [])) != 82277:
            raise ValueError('invalid retained voxel seed')
        selected = seed.get('selected_slot')
        houses = [house for house in seed.get('houses', []) if house.get('slot') == selected]
        if len(houses) != 1:
            raise ValueError('retained voxel house missing or ambiguous')
        house = houses[0]
        width, height, cells = house['width'], house['height'], house['cells']
        if not (1 <= width <= 33 and 1 <= height <= 33 and len(cells) == width * height):
            raise ValueError('invalid retained house footprint')
        visible = [(i % width, i // width) for i, cell in enumerate(cells) if 16 <= cell[0] < 255]
        if not visible:
            raise ValueError('empty retained house footprint')
        sx = ((house['x'] + 128) >> 8) - width // 2
        sy = ((house['y'] + 128) >> 8) - height // 2
        cx = (sx + (min(x for x, _ in visible) + max(x for x, _ in visible) + 1) / 2) * 4
        cy = (sy + (min(y for _, y in visible) + max(y for _, y in visible) + 1) / 2) * 4
        # The patch plus its interpolation halo must use the same live plane as
        # the sampled seed.  Unrelated changes elsewhere do not affect it.
        for y in range(math.floor((cy - 24) / 4), math.ceil((cy + 24) / 4) + 1):
            for x in range(math.floor((cx - 20) / 4), math.ceil((cx + 20) / 4) + 1):
                i = (y & 255) * 256 + (x & 255)
                if height_plane[i] != seed['height_plane'][i]:
                    raise ValueError('retained voxel seam does not match live terrain')
        count, written = c.c_uint32(), c.c_uint32()
        lib = self.native.lib
        self.native.check(lib.mc_native_campaign_entity_count(self.native.handle, c.byref(count)), 'voxel entity count')
        if count.value > 65536: raise ValueError('invalid voxel entity count')
        rows = (CampaignEntity * count.value)()
        self.native.check(lib.mc_native_campaign_entities_copy(self.native.handle, 0, rows, count.value,
                          c.sizeof(CampaignEntity), c.byref(written)), 'voxel house identity')
        matches = [row for row in rows[:written.value] if row.entity_index == selected
                   and (row.class_id, row.model, row.action, row.x, row.y) == (10, 45, 52, house['x'], house['y'])]
        if written.value != count.value or len(matches) != 1:
            raise ValueError('retained voxel house does not match live entity')
        request = json.dumps({'selected_slot': selected, 'modern_heights': seed['modern_heights']}, separators=(',', ':')).encode()
        self.native.check(lib.mc_game_runtime_voxel_enable_json_v1(
            self.native.handle, generation, tick, request, len(request)), 'enable voxel world')

    def enable_current(self, _package, height_plane, generation, tick):
        """Enable chunked voxels from the native live BUILD and terrain census."""
        if len(height_plane) != 65536:
            raise ValueError('invalid live terrain plane')
        self._enable_chunked(generation, tick)

    def _enable_chunked(self, generation, tick):
        request = b'{"selected_slot":0,"modern_heights":[]}'
        self.native.check(self.native.lib.mc_game_runtime_voxel_enable_json_v1(
            self.native.handle, generation, tick, request, len(request)), 'enable voxel world')

    @staticmethod
    def _decode_identity(row):
        # Projection v1 has only a legacy kind and a u16 slot. The native
        # simulation reserves these ranges outside its entity-slot pool.
        if row['kind'] != 1:
            return
        slot = row['slot']
        if 0xa000 <= slot < 0xe000:
            row.update(kind=4, slot=slot & 0x7ff, stage=1 + ((slot - 0xa000) >> 11))
        elif 0xe000 <= slot < 0xe800:
            row.update(kind=5, slot=slot & 0x7ff)
        elif 0xf000 <= slot < 0xf200:
            row.update(kind=2 + ((slot - 0xf000) >> 8), slot=slot & 0xff)

    def _delta(self, generation, tick, revision):
        fn = self.native.lib.mc_game_runtime_voxel_delta_v2
        length = c.c_uint32()
        status = fn(self.native.handle, generation, tick, revision, None, 0, c.byref(length))
        if status == 13:  # MC_STATUS_CURSOR_EXPIRED
            return None
        if status != 10:  # MC_STATUS_BOUNDS, the expected size probe
            self.native.check(status, 'voxel delta size')
            raise RuntimeError('invalid voxel delta size response')
        if not 48 <= length.value <= 64_000_000:
            raise RuntimeError('invalid voxel delta length')
        data = (c.c_ubyte * length.value)()
        self.native.check(fn(self.native.handle, generation, tick, revision, data, len(data), c.byref(length)), 'voxel delta')
        raw = bytes(data[:length.value])
        at = 0
        def unpack(fmt):
            nonlocal at
            size = struct.calcsize(fmt)
            if at + size > len(raw): raise RuntimeError('truncated voxel delta')
            value = struct.unpack_from(fmt, raw, at)
            at += size
            return value
        def identity():
            kind, slot, stage = unpack('<BHB')
            return {'kind': kind, 'slot': slot, 'stage': stage}
        def cell():
            row = identity()
            row.update(zip(('x', 'y', 'z'), unpack('<HHH')))
            return row
        magic, start, end, base_hash, content_hash, nv, nc, nd = unpack('<4sQQQQIII')
        if magic != b'MVD2' or start != revision:
            raise RuntimeError('invalid voxel delta header')
        volumes = []
        for _ in range(nv):
            row = identity()
            x, y, z, size, dx, dy, dz, kind, count = unpack('<iiiH3HBI')
            row.update(origin_x=x, origin_y=y, origin_z=z, cell_size=size, dimensions=[dx, dy, dz])
            if kind == 0:
                row['terrain_columns'] = list(unpack('<' + str(count) + 'H'))
                row['building_bytes'] = []
            elif kind == 1:
                if at + count > len(raw): raise RuntimeError('truncated voxel occupancy')
                row['terrain_columns'] = None
                row['building_bytes'] = list(raw[at:at + count])
                at += count
            else: raise RuntimeError('invalid voxel occupancy type')
            volumes.append(row)
        removed = [cell() for _ in range(nc)]
        clusters = []
        for _ in range(nd):
            sequence, rev = unpack('<QQ')
            row = identity()
            decision, count = unpack('<BI')
            def uint128():
                low, high = unpack('<QQ')
                return str(low + (high << 64))
            mass = uint128()
            com = list(unpack('<3q'))
            inertia = [uint128() for _ in range(3)]
            row.update(sequence=str(sequence), revision=str(rev), decision=('ShedDetached', 'Topple', 'Collapse')[decision],
                       mass_microkg=mass, com_um=com, inertia_diag=inertia, cells=[cell() for _ in range(count)])
            clusters.append(row)
        if at != len(raw): raise RuntimeError('trailing voxel delta bytes')
        return {'from_revision': str(start), 'to_revision': str(end), 'base_hash': str(base_hash),
                'content_hash': str(content_hash), 'added_volumes': volumes, 'removed_cells': removed,
                'detached_clusters': clusters}

    def read(self, generation, tick):
        state = self.state(generation, tick)
        # This adapter is only attached when voxel mode was explicitly
        # requested. Establish it on the first playable publication if the
        # caller did not already install a retained seed.
        if not state.enabled and self.native.identity_value.get('mode') == 'playing':
            self._enable_chunked(generation, tick)
            self.native.identity_value = self.native.identity()
            state = self.state(generation, tick)
        if not state.enabled:
            self.key = self.projection = None
            self.clusters = []
            return None, None
        key = (state.world_generation, state.revision, state.content_hash)
        if key != self.key:
            if self.key is None or self.key[0] != state.world_generation:
                self.clusters = []
            delta = None
            if self.key is not None and self.key[0] == state.world_generation:
                delta = self._delta(generation, tick, self.key[1])
            if delta is None:
                projection = self.native.read_json(self.native.lib.mc_game_runtime_voxel_snapshot_json_v1,
                                                   self.native.handle, generation, tick, 1, state.impact_head)
                projection['detached_clusters'] = list(self.clusters)
                projection['delta'] = None
            else:
                projection = dict(self.projection)
                projection['volumes'] = projection['volumes'] + delta['added_volumes']
                projection['removed'] = projection['removed'] + delta['removed_cells']
                self.clusters = (self.clusters + delta['detached_clusters'])[-256:]
                projection.update(revision=delta['to_revision'], base_hash=delta['base_hash'],
                                  content_hash=delta['content_hash'], detached_clusters=list(self.clusters), delta=delta)
            if (projection['revision'] != str(state.revision) or projection['content_hash'] != str(state.content_hash)
                    or len(projection['removed']) != state.removed_count):
                raise RuntimeError('inconsistent native voxel snapshot')
            if delta is None:
                for row in projection['volumes'] + projection['removed']:
                    self._decode_identity(row)
            projection['world_generation'] = str(state.world_generation)
            self.key, self.projection = key, projection
        summary = {'world_generation': str(state.world_generation), 'revision': str(state.revision),
                   'content_hash': str(state.content_hash), 'removed_count': state.removed_count}
        return summary, self.projection
