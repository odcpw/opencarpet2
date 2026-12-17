//! Initial gameplay identity. Package and artwork identities are bound separately by the save.
use crate::FlightTuning;
use sha2::{Digest, Sha256};
use sim_definition::{
    authored_world::{EffectiveAuthoredWorld, EnvironmentProfile},
    level_definition::LevelDefinition,
};

pub(super) fn initial(
    level: &LevelDefinition,
    world: &EffectiveAuthoredWorld,
    environment: EnvironmentProfile,
    tuning: FlightTuning,
    fireball: Option<(usize, i32)>,
) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"authored-world-state/v1\0");
    let mut structured = |bytes: Vec<u8>| {
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };
    structured(
        serde_json::to_vec(&(
            level,
            world.player_start,
            environment,
            &world.initial_loadout,
            fireball,
        ))
        .expect("validated world rules serialize"),
    );
    for entity in level.entities() {
        structured(
            serde_json::to_vec(&(
                world.goat_properties(entity.id()),
                world.bee_properties(entity.id()),
            ))
            .expect("bound creature rules serialize"),
        );
    }
    if !world.activation_groups.is_empty() {
        structured(
            serde_json::to_vec(&world.activation_groups)
                .expect("validated activation groups serialize"),
        );
    }
    if !world.player_summons.is_empty() {
        structured(serde_json::to_vec(&world.player_summons).expect("validated player summons serialize"));
    }
    if !world.house_footprints.is_empty() {
        structured(
            serde_json::to_vec(&world.house_footprints)
                .expect("validated House footprints serialize"),
        );
    }
    hash.update(world.player_max_life.to_le_bytes());
    hash.update(world.initial_mana.to_le_bytes());
    hash.update(tuning.forward_acceleration.to_le_bytes());
    hash.update(tuning.max_forward_speed.to_le_bytes());
    hash.update(&world.terrain.ground);
    hash.update(&world.terrain.material);
    for plane in [
        &world.terrain.angles,
        &world.terrain.water,
        &world.terrain.ceiling,
    ] {
        hash.update([u8::from(plane.is_some())]);
        if let Some(plane) = plane {
            hash.update(plane);
        }
    }
    hash.finalize().into()
}
