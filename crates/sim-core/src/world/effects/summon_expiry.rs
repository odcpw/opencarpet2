//! Original 10/73 ground visual left when a summoned creature expires.
#[cfg(feature = "mc2")]
use crate::native_world::{
    EntityAuthority, EntitySnapshot, EntitySpecialRelation, ParticleParameter, SessionTerrain,
};
#[cfg(feature = "mc2")]
use crate::{
    FlightWorld, Position, campaign::source_arena::SourceArena,
    renderable_map_chain::RenderableMapSeed,
};

/// sub_51A00 constructs model 73 at action 80 (sub_3A630), not action 73.
#[cfg(feature = "mc2")]
pub(crate) fn spawn_visual(
    arena: &mut SourceArena,
    world: &mut SessionTerrain,
    position: Position,
    particles: &[ParticleParameter],
) -> Result<Option<u16>, String> {
    let particle = particles
        .get(220)
        .ok_or_else(|| "summon expiry requires particle descriptor 220".to_owned())?;
    let Some(slot) = arena.allocate_source_slot_with_terrain(world) else {
        return Ok(None);
    };
    let seed = arena.new_event_rng(slot);
    let mut source = arena.entities[usize::from(slot)].clone();
    let shape = particle.collision_shape();
    init_visual(
        &mut source,
        slot,
        seed,
        Position {
            z: world.ground_height(position),
            ..position
        },
        shape.vertical_offset,
        shape.half_width,
    );
    world.set_source_predicted_position(source.position);
    if let Err(error) = arena.map_chains.sync_entity(RenderableMapSeed {
        entity_index: slot,
        active: true,
        x: source.position.x,
        y: source.position.y,
    }) {
        arena.release_slot(slot, Some(seed));
        return Err(format!("summon expiry map link failed: {error}"));
    }
    arena.source_rng.insert(slot, seed);
    arena.entities[usize::from(slot)] = source;
    Ok(Some(slot))
}

/// Initialise the source 10/73 visual after the adapter resolves the ground
/// and its particle dimensions. The gameplay impact is a distinct allocation.
pub(crate) fn init_visual(
    source: &mut EntitySnapshot,
    slot: u16,
    seed: u16,
    position: Position,
    half_height: i16,
    half_width: i16,
) {
    source.record.fill(0);
    source.index = slot;
    source.source_id = slot;
    source.active = true;
    source.authority = EntityAuthority::FrozenObserved;
    source.class = 10;
    source.model = 73;
    source.next_relation = None;
    source.action_marker = 0;
    source.level_gate = 0;
    source.byte_3b = 0;
    source.byte_3c = 0;
    source.font_type_index = 0;
    source.active_value = 0;
    source.activation_value = 0;
    source.mana_regen = 0;
    source.max_mana = 0;
    source.mana_cost = 0;
    source.mana = 0;
    source.subspell_index = 100;
    source.actual_speed = 16;
    source.parameter_relation = Some(60);
    source.special_relation = EntitySpecialRelation::GlobalSpecialState;
    source.particle_parameter_index = Some(220);
    source.record[0..2].copy_from_slice(&slot.to_le_bytes());
    source.record[2] = 1;
    source.record[30..32].copy_from_slice(&slot.to_le_bytes());
    source.record[46..48].copy_from_slice(&100_u16.to_le_bytes());
    source.record[69] = 255;
    source.record[70] = 255;
    source.record[71] = 10;
    source.record[61] = (-6_i8) as u8;
    source.record[164..168].copy_from_slice(&60_u32.to_le_bytes());
    source.record[67] = 10;
    source.record[68] = 73;
    source.record[94..96].copy_from_slice(&220_u16.to_le_bytes());
    source.set_entity_rng(seed);
    source.set_phase(slot as u8);
    source.set_source_action(80);
    source.set_max_life(16);
    source.set_life(16);
    source.set_control_flags(0);
    source.set_position(position);
    source.clear_orientation();
    source.record[86..88].copy_from_slice(&half_height.to_le_bytes());
    source.record[88..90].copy_from_slice(&half_width.to_le_bytes());
    source.record[90..92].copy_from_slice(&half_width.to_le_bytes());
    source.record[92..94].copy_from_slice(&half_height.to_le_bytes());
}

pub(crate) fn step_visual(source: &mut EntitySnapshot) -> Result<(), String> {
    if source.class != 10 || source.model != 73 || source.action != 80 {
        return Err("invalid summon expiry visual selector".to_owned());
    }
    source.set_life(source.life.wrapping_sub(1));
    if source.life <= 0 {
        source.disable_drawing();
    }
    Ok(())
}

#[cfg(not(feature = "mc2"))]
use crate::{Position, native_world::{EntityAuthority, EntitySnapshot, EntitySpecialRelation}};
