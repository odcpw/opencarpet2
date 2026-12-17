//! Hidden source10/91 rewards, including the final volcano's real product.
//! Mana spheres enter the existing economy and its ordinary collection path.

use crate::campaign::mc2_rules::pickups::{
    SPELL_JAR_REWARD_GROUND_CLEARANCE, SPELL_JAR_REWARD_MAX_SPEED, SPELL_JAR_REWARD_MIN_SPEED,
    SPELL_JAR_REWARD_SPHERE_COUNT, SPELL_JAR_REWARD_SPHERE_LIFE, SPELL_JAR_REWARD_VERTICAL_BASE,
};
use crate::native_world::{CampaignSpellState, EntitySnapshot, ParticleParameter, SessionTerrain};
use crate::{FlightWorld, Position, campaign::source_arena::SourceArena};
use sim_definition::{
    adapter::REWARD_JAR_SOURCE_BINDING as SOURCE, level_definition::RewardJarDefinition,
};

/// sub_4EF30: no map insertion and no visible particle.
pub(crate) fn construct(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    position: Position,
    properties: RewardJarDefinition,
) -> Result<Option<u16>, String> {
    properties.validate()?;
    let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
        return Ok(None);
    };
    let mut row = crate::world::terrain::cave_features::new_event(
        slot,
        arena.objects.new_event_rng(slot),
        position,
    );
    row.class = SOURCE.class;
    row.model = SOURCE.model;
    row.record[67] = SOURCE.class;
    row.record[68] = SOURCE.model;
    row.set_source_action(SOURCE.action);
    row.set_subspell_index(200);
    row.set_source_dword_10(0);
    row.set_max_life(properties.max_life);
    row.set_life(properties.max_life);
    row.set_control_flags((row.control_flags & !9) | 1);
    arena.objects.source_rng.insert(slot, row.entity_rng);
    arena.entities[usize::from(slot)] = row;
    Ok(Some(slot))
}

fn draw(row: &mut EntitySnapshot) -> u16 {
    let value = crate::campaign::source_rng::next_rng16(row.entity_rng);
    row.set_entity_rng(value);
    value
}

pub(crate) struct RewardSphereLaunch {
    pub(crate) speed: i16,
    pub(crate) vertical_velocity: i16,
    pub(crate) mana: i32,
    pub(crate) particle_index: u16,
    pub(crate) yaw: i16,
}

impl RewardSphereLaunch {
    /// sub_32CF0 uses five draws from the jar after the sphere is allocated.
    pub(crate) fn draw(mut next: impl FnMut() -> u16) -> Self {
        use crate::world::mana::{
            MANA_SPHERE_NEUTRAL_RENDER_BASE, mana_sphere_size_ordinal,
            owned_mana_sphere_render_base,
        };
        let speed =
            ((next() % 0x300) as i16).clamp(SPELL_JAR_REWARD_MIN_SPEED, SPELL_JAR_REWARD_MAX_SPEED);
        let vertical_velocity = ((next() & 0x7f) + SPELL_JAR_REWARD_VERTICAL_BASE) as i16;
        let owner_color = (next() % 9).checked_sub(1);
        let mana = i32::from(next() % 0x0a00) + 1;
        let base = owner_color
            .and_then(|color| owned_mana_sphere_render_base(usize::from(color)))
            .unwrap_or(MANA_SPHERE_NEUTRAL_RENDER_BASE);
        let particle_index = base + u16::from(mana_sphere_size_ordinal(mana));
        let yaw = (next() & 0x07ff) as i16;
        Self {
            speed,
            vertical_velocity,
            mana,
            particle_index,
            yaw,
        }
    }
}

fn sphere(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    source: &mut EntitySnapshot,
    particles: &[ParticleParameter],
) -> Result<(), String> {
    let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
        return Ok(());
    };
    // The generic model39 factory selects 50080 -> 500C0. It retains the
    // child's NewEvent stream; only the five parent draws below advance RNG.
    arena
        .objects
        .initialize_authored_model39(slot, source.index, source.position)
        .ok_or("reward sphere generic constructor failed")?;
    let RewardSphereLaunch {
        speed,
        vertical_velocity,
        mana,
        particle_index,
        yaw,
    } = RewardSphereLaunch::draw(|| draw(source));
    let particle = particles
        .get(usize::from(particle_index))
        .ok_or_else(|| format!("reward sphere needs particle {particle_index}"))?;
    let mut velocity = Position::default();
    crate::move_entity(&mut velocity, yaw, 0, speed);
    let mut position = source.position;
    position.z = terrain
        .ground_height(position)
        .wrapping_add(SPELL_JAR_REWARD_GROUND_CLEARANCE);
    let sphere = arena
        .objects
        .spheres_mut()
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == slot)
        .ok_or("reward sphere constructor lost its typed carrier")?;
    sphere.position = position;
    sphere.velocity_x = velocity.x as i16;
    sphere.velocity_y = velocity.y as i16;
    sphere.vertical_velocity = vertical_velocity;
    sphere.yaw = yaw;
    sphere.roll = yaw;
    sphere.actual_speed = speed;
    sphere.max_life = SPELL_JAR_REWARD_SPHERE_LIFE;
    sphere.life = SPELL_JAR_REWARD_SPHERE_LIFE;
    sphere.mana = mana;
    sphere.control_flags |= 0x2000;
    sphere.particle_index = particle_index;
    let shape = particle.collision_shape();
    sphere.collision_yaw = shape.vertical_offset;
    sphere.collision_pitch = shape.half_width;
    sphere.collision_roll = shape.half_depth;
    sphere.collision_fov = shape.half_height;
    arena
        .objects
        .update_last_mana_sphere_birth_mana(slot, mana)?;
    // Publish the ordinary sphere's existing map chain, including live terrain
    // heads. Dynamic dispatch/phase and reclaim belong to the sphere owner.
    crate::world::effects::sync_position(arena, terrain, slot, position, true, true)?;
    Ok(())
}

/// sub_32CF0 has no life decrement or hide. Each failed allocation leaves the
/// parent stream untouched and does not skip later attempts or progression.
pub(crate) fn step(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    shared: &mut CampaignSpellState,
    mission_player: u16,
    slot: u16,
    particles: &[ParticleParameter],
) -> Result<(), String> {
    let mut source = arena
        .entities
        .get(usize::from(slot))
        .filter(|row| {
            row.active
                && (row.class, row.model, row.action) == (SOURCE.class, SOURCE.model, SOURCE.action)
        })
        .cloned()
        .ok_or("reward source callback has no live source91")?;
    for _ in 0..SPELL_JAR_REWARD_SPHERE_COUNT {
        sphere(arena, terrain, &mut source, particles)?;
    }
    // The generic constructor initially published512; retain the amended
    // current sphere rows without advancing the owning-pass global counters.
    arena.objects.refresh_owner_mana_rows();
    if source.phase & 1 == 0 {
        if !shared
            .players()
            .iter()
            .any(|player| player.entity_index == mission_player)
        {
            return Err("reward source mission player is absent".into());
        }
        for family in 0..26 {
            let amount = CampaignSpellState::source_reward_experience_increment(family)
                .expect("the source reward table has all 26 families");
            shared.award_source_spell_experience(arena, mission_player, family, amount)?;
        }
    }
    arena.objects.source_rng.insert(slot, source.entity_rng);
    // NewEvent may have replaced the source's fixed address.
    if let Some(row) = arena.entities.get_mut(usize::from(slot))
        && (row.class, row.model, row.action) == (SOURCE.class, SOURCE.model, SOURCE.action)
    {
        row.set_entity_rng(source.entity_rng);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reward_birth_emits_real_spheres_and_even_phase_experience_without_self_expiry() {
        let package = std::env::var_os("MC_CAMPAIGN_PACKAGE").map_or_else(
            || {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2")
            },
            std::path::PathBuf::from,
        );
        let mut session = crate::campaign::CampaignSession::open(
            package,
            crate::campaign::spec::CampaignSelection::LEVEL2,
        )
        .unwrap();
        let particles = session
            .simulation()
            .session
            .definition
            .presentation
            .particles
            .clone();
        let live = &mut session.simulation_mut().campaign_state_mut().live;
        let player = live.core.state.entity_index;
        let slot = construct(
            &mut live.arena,
            &mut live.terrain,
            live.core.state.position,
            RewardJarDefinition::default(),
        )
        .unwrap()
        .expect("available real source slot");
        let source = &mut live.arena.entities[usize::from(slot)];
        assert_eq!((source.class, source.model, source.action), (10, 91, 98));
        assert_eq!(
            source.control_flags & 9,
            1,
            "source hidden, non-damageable flags"
        );
        assert!(
            !source.drawing_disabled(),
            "hidden source91 remains scheduled"
        );
        source.set_phase(0);
        let rng = source.entity_rng;
        let count = live.arena.spheres().len();
        let global = live.arena.owner_mana_global();
        let xp = live.shared_spells.players()[0].runtime_spell_experience;
        step(
            &mut live.arena,
            &mut live.terrain,
            &mut live.shared_spells,
            player,
            slot,
            &particles,
        )
        .unwrap();
        assert_eq!(live.arena.spheres().len(), count + 3);
        assert_eq!(
            live.arena.owner_mana_global(),
            global,
            "the source owning pass publishes the global mana counter"
        );
        for sphere in &live.arena.spheres()[count..] {
            assert_eq!((sphere.max_life, sphere.life), (140, 140));
            assert!(sphere.mana > 0 && sphere.mana <= 2560);
            assert_ne!(sphere.control_flags & 0x2000, 0);
            let tile = live.arena.map_chains.tile_of(sphere.source_entity_index);
            assert_eq!(
                live.terrain.planes().entity_indices[usize::from(tile)],
                live.arena.map_chains.tile_head(tile) as i16
            );
        }
        let expected_rng = (0..15).fold(rng, |rng, _| rng.wrapping_mul(9377).wrapping_add(9439));
        assert_eq!(
            live.arena.entities[usize::from(slot)].entity_rng,
            expected_rng
        );
        assert_eq!(live.arena.entities[usize::from(slot)].life, 10000);
        assert_eq!(
            live.arena.entities[usize::from(slot)].phase,
            0,
            "scheduler owns phase"
        );
        assert_ne!(live.shared_spells.players()[0].runtime_spell_experience, xp);
        live.arena.entities[usize::from(slot)].set_phase(1);
        let xp = live.shared_spells.players()[0].runtime_spell_experience;
        step(
            &mut live.arena,
            &mut live.terrain,
            &mut live.shared_spells,
            player,
            slot,
            &particles,
        )
        .unwrap();
        assert_eq!(live.arena.spheres().len(), count + 6);
        assert_eq!(live.shared_spells.players()[0].runtime_spell_experience, xp);
    }
}
