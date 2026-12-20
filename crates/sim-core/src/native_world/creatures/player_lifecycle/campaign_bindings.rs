//! Campaign bindings for player lifecycle.
use super::*;

/// `sub_5C950` installs the constructor capacities for both newly made and
/// revived participants. Its callers retain the actual arena publication order.
pub(crate) fn refill_wizard(actor: &mut EntitySnapshot, rules: PlayerLifecycleProperties) {
    actor.set_max_life(rules.revival_max_life);
    actor.set_life(rules.revival_max_life);
    actor.set_max_mana(rules.revival_max_mana);
    actor.set_mana(rules.revival_max_mana);
}

/// Project the same current marker carriers stepped by the source scheduler.
/// Dynamic slots are excluded from the imported-row presentation fallback.
pub(crate) fn presentation_candidates(
    markers: &[crate::native_world::PlayerDeathMarkerRow],
) -> impl Iterator<Item = (u16, u16, u16, i16, Position, u32)> + '_ {
    markers
        .iter()
        .filter(|marker| marker.active && marker.control_flags & 0x421 == 0)
        .map(|marker| {
            (
                marker.source_entity_index,
                marker.source_entity_index,
                marker.particle_parameter_index,
                0,
                marker.position,
                marker.control_flags,
            )
        })
}

/// The eight mutable spawn XY pairs written by constructors 4A820..4A900.
/// PlayerEvents indexes them by the physical player-array row. Source 5C950
/// replaces the stored Z with the current terrain height before using it.
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct PlayerSpawnPositions([(u16, u16); 8]);

impl PlayerSpawnPositions {
    pub(crate) fn write_source_constructor(&mut self, subtype: u16, position: Position) -> bool {
        let Some(index) = subtype.checked_sub(4).filter(|index| *index < 8) else {
            return false;
        };
        self.0[usize::from(index)] = (position.x, position.y);
        true
    }

    pub(crate) fn get(&self, player_row: u16) -> Option<Position> {
        self.0
            .get(usize::from(player_row))
            .map(|&(x, y)| Position { x, y, z: 0 })
    }

    pub(crate) fn append_hash(&self, hash: &mut sha2::Sha256) {
        use sha2::Digest;
        hash.update(b"player-source-spawns-v1");
        for (x, y) in self.0 {
            hash.update(x.to_le_bytes());
            hash.update(y.to_le_bytes());
        }
    }
}

/// Resolve the semantic role from the actual current player A4 carrier.
pub(crate) fn kind(player: &PlayerSnapshot) -> PlayerKind {
    if player.is_ai {
        PlayerKind::Rival
    } else {
        PlayerKind::Human
    }
}

/// The source dying burst uses the global predicted-axis value, not a
/// borrowed player-position address. NewEvent must see the full source arena.
pub(crate) fn spawn_dying_burst(
    arena: &mut crate::campaign::source_arena::SourceArena,
    terrain: &mut crate::native_world::SessionTerrain,
    particles: &[crate::native_world::ParticleParameter],
    player_slot: u16,
    predicted_position: Position,
) -> Result<Option<u16>, String> {
    if usize::from(player_slot) >= arena.entities.len() {
        return Err(format!(
            "dying player address {player_slot} is outside the arena"
        ));
    }
    let Some(slot) = crate::world::effects::allocate(
        arena,
        terrain,
        sim_definition::adapter::mc2_effect_definition(
            crate::level_definition::EffectKind::RadialExplosion,
        ),
        predicted_position,
        particles,
    )?
    else {
        return Ok(None);
    };
    // The source reads the player ID after NewEvent, from its current fixed
    // address, and then writes it and the player-death light bit to the burst.
    let player_id = arena.entities[usize::from(player_slot)].source_id;
    let burst = &mut arena.entities[usize::from(slot)];
    burst.source_id = player_id;
    burst.record[30..32].copy_from_slice(&player_id.to_le_bytes());
    burst.set_control_flags(burst.control_flags | 0x80);
    crate::world::effects::register_death_burst(arena, slot, player_slot)?;
    Ok(Some(slot))
}

/// Source 10/40 constructor. Its position argument points into the current
/// player's record across NewEvent, so a replacement of that same physical
/// address observes NewEvent's cleared position.
pub(crate) fn construct_death_marker(
    arena: &mut crate::campaign::source_arena::SourceArena,
    terrain: &mut crate::native_world::SessionTerrain,
    player_slot: u16,
    player_position: Position,
) -> Result<Option<crate::native_world::PlayerDeathMarkerRow>, String> {
    if usize::from(player_slot) >= arena.entities.len() {
        return Err(format!(
            "dying player address {player_slot} is outside the arena"
        ));
    }
    let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
        return Ok(None);
    };
    let position = if slot == player_slot {
        Position::default()
    } else {
        player_position
    };
    // The marker owns a typed carrier; NewEvent must also erase the old raw
    // projection before any current-address reader can see this birth.
    arena.retire_previous_source_projection(slot);
    let entity_rng = arena.objects.new_event_rng(slot);
    let marker = crate::native_world::PlayerDeathMarkerRow {
        source_entity_index: slot,
        entity_rng,
        trigger_player_entity_index: player_slot,
        pending_damage: 0,
        pending_attacker_entity_index: 0,
        player_entity_index: 0,
        pending_possession_owner: 0,
        pending_possession_payload: 0,
        position,
        dispatch_phase: slot as u8,
        constructor_phase: u32::from(slot % 11),
        byte_38: crate::campaign::mc2_rules::player::PLAYER_DEATH_MARKER_BYTE_38,
        max_life: crate::campaign::mc2_rules::player::PLAYER_DEATH_MARKER_LIFE,
        life: crate::campaign::mc2_rules::player::PLAYER_DEATH_MARKER_LIFE,
        control_flags: 12,
        particle_parameter_index: crate::campaign::mc2_rules::player::PLAYER_DEATH_MARKER_PARTICLE_PARAMETER,
        active: true,
    };
    if let Err(error) =
        crate::world::effects::sync_position(arena, terrain, slot, position, true, false)
    {
        arena.objects.release_slot(slot, None);
        return Err(error);
    }
    arena.objects.source_rng.insert(slot, entity_rng);
    arena.objects.source_owner.insert(slot, 0);
    arena.objects.player_death_markers.push(marker);
    Ok(Some(marker))
}

/// A failed marker birth leaves released-holder sentinel1 in the A4 array.
/// On the next grounded visit, source follows physical slot1 again. When the
/// current slot is a House, its family owns the action, flags, pose and life;
/// writing only the imported row would leave that actual carrier stale.
pub(crate) fn scatter_current_sentinel_house(
    arena: &mut crate::campaign::source_arena::SourceArena,
    houses: &mut crate::house::HouseFamily,
    terrain: &mut crate::native_world::SessionTerrain,
    player_slot: u16,
    player_position: Position,
    rng: &mut u16,
) -> Result<bool, String> {
    let Some(raw) = arena.entities.get(1) else {
        return Ok(false);
    };
    let kind = arena.objects.live_arena_kind(1);
    if (raw.class, raw.model) != (10, 45)
        || kind.is_some_and(|kind| {
            kind != crate::native_world::ArenaObjectKind::AuthoredModel45
        })
    {
        return Ok(false);
    }
    let Some(house) = houses.house_mut(1).filter(|house| house.source_retained()) else {
        return Ok(false);
    };
    house.control_flags &= !1;
    house.action = house.action.wrapping_add(1);
    *rng = crate::campaign::source_rng::next_rng16(*rng);
    arena.entities[usize::from(player_slot)].set_entity_rng(*rng);
    let x = (*rng & 0x01ff) as i16 - 256;
    *rng = crate::campaign::source_rng::next_rng16(*rng);
    arena.entities[usize::from(player_slot)].set_entity_rng(*rng);
    let y = (*rng & 0x01ff) as i16 - 256;
    let position = Position {
        x: player_position.x.wrapping_add_signed(x),
        y: player_position.y.wrapping_add_signed(y),
        z: player_position.z,
    };
    house.position = position;
    house.publish_source(&mut arena.entities[1]);
    if let Some(row) = arena
        .objects
        .authored_model45
        .iter_mut()
        .find(|row| row.active && row.source_entity_index == 1)
    {
        row.control_flags = house.control_flags;
        row.action = house.action;
        row.position = position;
    }
    crate::world::effects::sync_position(arena, terrain, 1, position, true, false)?;
    *rng = crate::campaign::source_rng::next_rng16(*rng);
    arena.entities[usize::from(player_slot)].set_entity_rng(*rng);
    house.life = i32::from(*rng % 90) + 200;
    house.publish_source(&mut arena.entities[1]);
    if let Some(row) = arena
        .objects
        .authored_model45
        .iter_mut()
        .find(|row| row.active && row.source_entity_index == 1)
    {
        row.life = house.life;
    }
    Ok(true)
}

/// Source player pose after the human's banished-camera visit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Camera {
    pub position: Position,
    pub yaw: i16,
    pub entity_roll: Option<i16>,
    pub entity_fov: Option<i16>,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CameraReceipt {
    pub player: crate::campaign::source_arena::SourceEntityHandle,
    pub killer_slot: u16,
    pub player_position: Position,
    pub player_yaw: i16,
    pub target_position: Option<Position>,
    pub altitude: i16,
    pub result: Camera,
}

#[cfg(test)]
thread_local! {
    static CAMERA_TRACE: std::cell::RefCell<Option<(crate::campaign::source_arena::SourceEntityHandle, Vec<CameraReceipt>)>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn start_camera_trace(player: crate::campaign::source_arena::SourceEntityHandle) {
    CAMERA_TRACE.with(|trace| *trace.borrow_mut() = Some((player, Vec::new())));
}

#[cfg(test)]
pub(crate) fn record_camera_visit(receipt: CameraReceipt) {
    CAMERA_TRACE.with(|trace| {
        if let Some((wanted, entries)) = trace.borrow_mut().as_mut()
            && *wanted == receipt.player
            && entries.len() < 64
        {
            entries.push(receipt);
        }
    });
}

#[cfg(test)]
pub(crate) fn take_camera_trace() -> Vec<CameraReceipt> {
    CAMERA_TRACE.with(|trace| {
        trace
            .borrow_mut()
            .take()
            .map_or_else(Vec::new, |(_, entries)| entries)
    })
}

/// Run `sub_5E6C0` with the already-resolved current killer position. A
/// nonzero unavailable source address is an error at the caller, not None.
pub(crate) fn camera(
    mut position: Position,
    yaw: i16,
    target: Option<Position>,
    terrain_altitude: i16,
) -> Camera {
    if let Some(target) = target {
        let heading = crate::heading_for_positions(position, target) as i16;
        let dx = i32::from(target.x.wrapping_sub(position.x).cast_signed());
        let dy = i32::from(target.y.wrapping_sub(position.y).cast_signed());
        let horizontal = crate::legacy_sqrt(
            dx.wrapping_mul(dx)
                .cast_unsigned()
                .wrapping_add(dy.wrapping_mul(dy).cast_unsigned()),
        ) as i32;
        let pitch =
            crate::pitch_for_delta(horizontal, i32::from(target.z.wrapping_sub(position.z)));
        position.z = terrain_altitude;
        Camera {
            position,
            yaw: yaw.wrapping_add(crate::turn_toward(yaw, heading, 22)) & 0x07ff,
            entity_roll: Some(heading),
            entity_fov: Some(pitch),
        }
    } else {
        position.z = terrain_altitude.wrapping_add(256);
        Camera {
            position,
            yaw: yaw.wrapping_add(5) & 0x07ff,
            entity_roll: None,
            entity_fov: None,
        }
    }
}

/// Consequence of a reached AI action-3 visit. The caller performs the
/// source-addressed Castle revival or publishes the player's notification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AiBanishment {
    Waiting,
    Revive { castle_slot: u16 },
    Banished { announce: bool },
}

/// `sub_5E7C0` reads this actor's current A4 Castle word on every visit.
/// A nonzero word remains a source address; resolving its current occupant
/// and position is deferred until the zero-timer revival branch is reached.
pub(crate) fn step_ai_banished(
    actor: &mut EntitySnapshot,
    player: &PlayerSnapshot,
) -> Result<AiBanishment, String> {
    if kind(player) != PlayerKind::Rival
        || actor.special_relation != EntitySpecialRelation::PlayerState(player.slot)
    {
        return Err(format!(
            "player {} has no matching AI A4 carrier",
            actor.index
        ));
    }
    let castle_slot = u16::from_le_bytes([player.record[42], player.record[43]]);
    if castle_slot != 0 {
        let timer = actor.source_dword_10();
        if timer != 0 {
            actor.set_source_dword_10(timer.wrapping_sub(1));
            return Ok(AiBanishment::Waiting);
        }
        return Ok(AiBanishment::Revive { castle_slot });
    }
    let state = player
        .banishment_state_0x006
        .ok_or_else(|| format!("player {} has no banishment-state carrier", actor.index))?;
    Ok(AiBanishment::Banished {
        announce: state != 0,
    })
}

/// Called after the reached banishment announcement has been published.
pub(crate) fn finish_ai_banishment(player: &mut PlayerSnapshot) -> Result<(), String> {
    if !player.set_banishment_state(0) {
        return Err(format!(
            "player {} has no banishment-state carrier",
            player.entity_index
        ));
    }
    Ok(())
}
