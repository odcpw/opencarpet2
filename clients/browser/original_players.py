"""Read authoritative native wizard slots and opponent vitals for F8 world labels."""
from __future__ import annotations

import ctypes as c


class CampaignPlayer(c.Structure):
    _fields_ = [
        ('abi_version', c.c_uint32),
        ('struct_size', c.c_uint32),
        ('slot', c.c_uint8),
        ('is_ai', c.c_uint8),
        ('active', c.c_uint8),
        ('reserved_0', c.c_uint8),
        ('entity_index', c.c_uint16),
        ('active_player_index', c.c_int16),
        ('turn', c.c_int32),
        ('left_spell_slot_raw', c.c_int16),
        ('right_spell_slot_raw', c.c_int16),
        ('left_subspell_index', c.c_int8),
        ('right_subspell_index', c.c_int8),
        ('selected_spell_ui_index', c.c_uint8),
        ('selected_subspell_index', c.c_int8),
        ('reserved_1', c.c_uint8 * 2),
        ('reserved', c.c_uint32 * 4),
    ]


class CampaignOpponent(c.Structure):
    _fields_ = [
        ('abi_version', c.c_uint32),
        ('struct_size', c.c_uint32),
        ('generation', c.c_uint64),
        ('active', c.c_uint8),
        ('player_slot', c.c_uint8),
        ('is_ai', c.c_uint8),
        ('color_index', c.c_uint8),
        ('entity_index', c.c_uint16),
        ('entity_class', c.c_uint8),
        ('entity_model', c.c_uint8),
        ('entity_action', c.c_uint8),
        ('reserved_0', c.c_uint8),
        ('entity_source_id', c.c_uint16),
        ('entity_next_relation', c.c_uint16),
        ('entity_next_entity', c.c_uint16),
        ('reserved_1', c.c_uint16),
        ('entity_control_flags', c.c_uint32),
        ('entity_life', c.c_int32),
        ('entity_max_life', c.c_int32),
        ('entity_mana', c.c_int32),
        ('entity_max_mana', c.c_int32),
        ('fireball_holder_index', c.c_uint16),
        ('fireball_action', c.c_uint8),
        ('reserved_2', c.c_uint8),
        ('fireball_parent_entity_index', c.c_uint16),
        ('fireball_next_entity', c.c_uint16),
        ('possession_holder_index', c.c_uint16),
        ('possession_action', c.c_uint8),
        ('reserved_3', c.c_uint8),
        ('possession_parent_entity_index', c.c_uint16),
        ('possession_next_entity', c.c_uint16),
        ('objective_relation_domain', c.c_uint8),
        ('reserved_4', c.c_uint8 * 3),
        ('objective_relation_value', c.c_uint16),
        ('reserved_5', c.c_uint16),
        ('visibility_flags', c.c_uint32),
        ('reserved', c.c_uint32 * 4),
    ]


class CampaignSorcererLabel(c.Structure):
    _fields_ = [
        ('abi_version', c.c_uint32),
        ('struct_size', c.c_uint32),
        ('generation', c.c_uint64),
        ('tick', c.c_uint64),
        ('entity_index', c.c_uint16),
        ('player_color_index', c.c_uint8),
        ('name_len', c.c_uint8),
        ('reserved_0', c.c_uint32),
        ('life', c.c_int32),
        ('max_life', c.c_int32),
        ('name_bytes', c.c_uint8 * 32),
        ('reserved', c.c_uint32 * 2),
    ]


if c.sizeof(CampaignPlayer) != 48 or c.sizeof(CampaignOpponent) != 104 or c.sizeof(CampaignSorcererLabel) != 80:
    raise RuntimeError('unsupported native campaign player/opponent ABI layout')


def read_wizard_entities(lib, handle: int, generation: int, tick: int | None = None) -> list[dict]:
    """Return active wizard entity bindings and authoritative sorcerer vitals."""
    labels_fn = getattr(lib, 'mc_native_campaign_world_sorcerer_labels_copy', None) if tick is not None else None
    if labels_fn is not None:
        labels_fn.argtypes = [c.c_uint64, c.c_uint64, c.c_uint64, c.c_void_p, c.c_uint32, c.c_uint32, c.POINTER(c.c_uint32)]
        labels_fn.restype = c.c_int32
        buf = (CampaignSorcererLabel * 16)()
        written = c.c_uint32()
        if labels_fn(handle, generation, tick, buf, 16, c.sizeof(CampaignSorcererLabel), c.byref(written)) == 0:
            if written.value > 16:
                raise RuntimeError('invalid native sorcerer label count')
            rows = []
            for index in range(written.value):
                row = buf[index]
                if (row.abi_version != 2 or row.struct_size != c.sizeof(CampaignSorcererLabel)
                        or row.generation != generation or row.tick != tick):
                    raise RuntimeError('stale or invalid native sorcerer label snapshot')
                if row.entity_index == 0:
                    continue
                slot = int(row.player_color_index)
                rows.append({
                    'source_slot': slot,
                    'entity': int(row.entity_index),
                    'is_ai': slot != 0,
                    'life': int(row.life),
                    'max_life': int(row.max_life),
                })
            return rows

    players_fn = getattr(lib, 'mc_native_campaign_players_copy', None)
    if players_fn is None:
        return []
    players_fn.argtypes = [c.c_uint64, c.c_uint32, c.c_void_p, c.c_uint32, c.c_uint32, c.POINTER(c.c_uint32)]
    players_fn.restype = c.c_int32
    buf = (CampaignPlayer * 8)()
    written = c.c_uint32()
    if players_fn(handle, 0, buf, 8, c.sizeof(CampaignPlayer), c.byref(written)) != 0:
        return []
    if written.value > 8:
        raise RuntimeError('invalid native campaign player count')

    opponent_vitals: dict[int, tuple[int, int]] = {}
    opp_fn = getattr(lib, 'mc_native_campaign_opponent_state', None)
    if opp_fn is not None:
        opp_fn.argtypes = [c.c_uint64, c.c_uint64, c.c_void_p, c.c_uint32]
        opp_fn.restype = c.c_int32
        opp = CampaignOpponent()
        if (opp_fn(handle, generation, c.byref(opp), c.sizeof(CampaignOpponent)) == 0
                and opp.abi_version == 2 and opp.struct_size == c.sizeof(CampaignOpponent)
                and opp.generation == generation and opp.active == 1 and opp.entity_index):
            opponent_vitals[int(opp.entity_index)] = (int(opp.entity_life), int(opp.entity_max_life))

    rows = []
    for index in range(written.value):
        row = buf[index]
        if row.abi_version != 2 or row.struct_size != c.sizeof(CampaignPlayer):
            raise RuntimeError('invalid native campaign player snapshot')
        if row.active != 1 or row.entity_index == 0:
            continue
        entity = int(row.entity_index)
        vitals = opponent_vitals.get(entity)
        rows.append({
            'source_slot': int(row.slot),
            'entity': entity,
            'is_ai': bool(row.is_ai),
            'life': vitals[0] if vitals is not None else None,
            'max_life': vitals[1] if vitals is not None else None,
        })
    return rows
