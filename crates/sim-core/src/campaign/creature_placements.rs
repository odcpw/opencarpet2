//! Construct hosted and imported creature placements in the live arena.

use super::{source_arena::SourceArena, spec::CampaignDefinition};
use crate::{FlightWorld, Position};
use crate::level_definition::{BeeClassBinding, CreatureKind, LevelDefinition, LevelEntityKind};
use crate::native_world::creatures::bee::mc2 as bee;
use crate::native_world::{
    BeeCreatureOrigin, ImportedCreature, MapType, Mc2LiveState, PresentationSelectors, creatures,
    is_free_reset_slot,
};
use sim_definition::{
    HostedPlacementLimits, authored_class::AuthoredGroundCreatureProperties,
    authored_world::AuthoredGoatProperties,
};
use std::collections::BTreeMap;

pub(crate) fn allocate_goat(
    live: &mut Mc2LiveState,
    authored_record: Option<u16>,
    position: Position,
    max_life: i32,
    properties: Option<AuthoredGoatProperties>,
) -> Result<Option<ImportedCreature>, String> {
    let Some(source) =
        live.arena
            .objects
            .allocate_placed_goat(authored_record, position, max_life, &live.terrain)
    else {
        return Ok(None);
    };
    live.goats.add_authored_goat(
        source.source_entity_index,
        source.entity_rng,
        source.source_byte_3e,
        source.position,
        max_life,
    )?;
    if let Some(properties) = properties {
        live.goats.bind_authored_movement(
            source.source_entity_index,
            properties.speed,
            properties.perception_radius,
            properties.decision_cadence,
        )?;
    }
    Ok(Some(source))
}

pub(super) fn materialize_hosted(
    live: &mut Mc2LiveState,
    level: &LevelDefinition,
    presentation: &PresentationSelectors,
    source_features: u8,
) -> Result<(), String> {
    let mut placements = level
        .hosted_placements()
        .enumerate()
        .filter(|(_, row)| matches!(row.kind(), LevelEntityKind::Creature(_)))
        .peekable();
    if placements.peek().is_none() {
        return Ok(());
    }
    if live.arena.has_hosted_placements() {
        return Err("hosted placements require a freshly reset arena".into());
    }
    if level.hosted_placement_slot_cost() > live.arena.free_slot_count() {
        return Err("hosted placements exceed the available source arena slots".into());
    }
    let bee_kind = LevelEntityKind::Creature(CreatureKind::Bee);
    let bee_collision_offset = presentation.particles.get(3)
        .map(|particle| (particle.rotation_speed / 2) as i16);
    if level.hosted_placements().any(|row| row.kind() == bee_kind)
        && (live.terrain.map_type() != MapType::Day || bee_collision_offset.is_none())
    {
        return Err("hosted Bees require Day terrain and the family collision profile".into());
    }
    for (ordinal, row) in placements {
        let ordinal =
            u16::try_from(ordinal).map_err(|_| "hosted placement index exceeds source width")?;
        let health = row.creature_health().ok_or_else(|| {
            format!(
                "hosted placement {} lacks creature health",
                row.id().as_str()
            )
        })?;
        let max_life = i32::try_from(health.max_life())
            .map_err(|_| "hosted creature life exceeds source width")?;
        let tile = row.position();
        let position = Position {
            x: (tile.x << 8).wrapping_add(128),
            y: (tile.y << 8).wrapping_add(128),
            z: 0,
        };
        match row.kind() {
            LevelEntityKind::Creature(CreatureKind::Goat) => {
                let source = allocate_goat(
                    live,
                    None,
                    position,
                    max_life,
                    level.owner_goat_properties_for(row),
                )?
                .ok_or_else(|| format!("could not allocate hosted Goat {}", row.id().as_str()))?;
                let slot = source.source_entity_index;
                live.arena.bind_hosted_creature(slot, CreatureKind::Goat, ordinal)?;
                crate::world::effects::sync_position(
                    &mut live.arena,
                    &mut live.terrain,
                    slot,
                    source.position,
                    true,
                    false,
                )?;
            }
            LevelEntityKind::Creature(CreatureKind::Bee) => {
                let source = bee::allocate_placed(
                    &mut live.arena,
                    &mut live.terrain,
                    BeeCreatureOrigin::HostedPlacement { ordinal },
                    position,
                    max_life,
                )
                .ok_or_else(|| format!("could not allocate hosted Bee {}", row.id().as_str()))?;
                bee::bind_placed_profile(
                    &mut live.arena,
                    source.source_entity_index,
                    bee_collision_offset.expect("checked Bee profile"),
                    level.owner_bee_policy(row.id()),
                )
                .ok_or("hosted Bee lost its arena placement")?;
            }
            LevelEntityKind::Creature(kind) => {
                let position = Position { z: live.terrain.ground_height(position), ..position };
                let slot = allocate_hosted_family(
                    live, presentation, kind, position, max_life, source_features,
                    level.owner_ground_properties(row.id()),
                )?
                    .ok_or_else(|| format!("could not allocate hosted {} {}", kind.as_str(), row.id().as_str()))?;
                live.arena.bind_hosted_creature(slot, kind, ordinal)?;
            }
            _ => unreachable!("hosted placements iterator is filtered to creatures"),
        }
    }
    Ok(())
}

pub(super) fn allocate_hosted_family(
    live: &mut Mc2LiveState,
    presentation: &PresentationSelectors,
    kind: CreatureKind,
    position: Position,
    max_life: i32,
    source_features: u8,
    ground_properties: Option<AuthoredGroundCreatureProperties>,
) -> Result<Option<u16>, String> {
    // These are ordinary source constructors, without a retail group or route.
    const NO_SOURCE_RECORD: u16 = u16::MAX;
    Ok(match kind {
        CreatureKind::Archer => creatures::archer::mc2::construct_campaign_archer(
            &mut live.arena, &mut live.terrain, NO_SOURCE_RECORD, position, max_life,
        ).map(|row| row.source_entity_index),
        CreatureKind::Dragon => live.arena.objects.allocate_authored_dragon(
            NO_SOURCE_RECORD, position, max_life, &live.terrain,
        ).map(|row| row.source_entity_index),
        CreatureKind::Firefly => live.arena.allocate_authored_firefly_unbound(
            NO_SOURCE_RECORD, position, max_life as u32, &live.terrain,
        ).map(|row| row.source_entity_index),
        CreatureKind::Skeleton => {
            let descriptor = usize::from(
                crate::native_world::campaign_shared_families::MC2_SKELETON_ASSETS.descriptor,
            );
            let descriptor = presentation.entity_parameters.get(descriptor)
                .ok_or("hosted Skeleton requires its source descriptor")?;
            live.arena.allocate_authored_skeleton_raw(
                NO_SOURCE_RECORD, position, max_life, None, &mut live.terrain,
                &presentation.particles, descriptor,
            )?
        }
        CreatureKind::Trader => live.arena.allocate_authored_trader(
            NO_SOURCE_RECORD, position, max_life, &live.terrain,
        ).map(|row| row.source_entity_index),
        CreatureKind::Builder | CreatureKind::Villager => live.arena.allocate_placed_resident(
            kind, position, max_life, &mut live.terrain,
        ),
        CreatureKind::CastleDefender => live.arena.objects.allocate_campaign_castle_defender(
            NO_SOURCE_RECORD, position, max_life,
        ).map(|row| row.source_entity_index),
        CreatureKind::Worm => creatures::worm::dynamic::construct_authored_with_body_policy(
            &mut live.arena, &mut live.terrain, NO_SOURCE_RECORD,
            position, max_life, &presentation.particles, false,
        ).map(|row| row.source_entity_index),
        CreatureKind::Creature22 => allocate_creature22(
            live, presentation, position, max_life,
            crate::level_definition::CREATURE22_CLASS_PROPERTIES.default_length as u8,
            None, NO_SOURCE_RECORD,
        )?,
        CreatureKind::FinalBoss => {
            let slot = creatures::creature_10::mc2::allocate_authored(
                &mut live.arena, &mut live.core.runtime, &mut live.terrain, &presentation.particles,
                position, max_life, source_features,
            )?;
            if let Some(slot) = slot {
                let handle = live.arena.handle(slot).ok_or("hosted Final Boss lost its source slot")?;
                if !live.arena.bind_raw_creature_origin(
                    handle, kind, super::source_arena::CreatureRootOrigin::AuthoredRecord {
                        authored_record: NO_SOURCE_RECORD,
                    },
                ) {
                    return Err("hosted Final Boss lost its source identity".into());
                }
            }
            slot
        }
        kind => allocate_raw_creature(
            live, presentation, kind, position, max_life, None, NO_SOURCE_RECORD, ground_properties,
        )?,
    })
}

pub(crate) fn allocate_creature22(
    live: &mut Mc2LiveState,
    presentation: &PresentationSelectors,
    position: Position,
    max_life: i32,
    length: u8,
    stage: Option<u8>,
    authored_record: u16,
) -> Result<Option<u16>, String> {
    let families = std::array::from_fn(|_| Vec::new());
    let mut context = creatures::creature_22::mc2::Context {
        arena: &mut live.arena,
        runtime: &mut live.core.runtime,
        terrain: &mut live.terrain,
        particles: &presentation.particles,
        players: &live.core.players,
        families: &families,
        class3: &[],
        outcome: Default::default(),
        error: None,
    };
    let slot = creatures::creature_22::mc2::allocate_authored(
        &mut context, position, max_life, length, stage, authored_record,
    )?;
    context.finish()?;
    Ok(slot)
}

/// Ordinary raw constructors shared by original group births and hosted placements.
pub(crate) fn allocate_raw_creature(
    live: &mut Mc2LiveState,
    presentation: &PresentationSelectors,
    kind: CreatureKind,
    position: Position,
    max_life: i32,
    stage: Option<u8>,
    authored_record: u16,
    ground_properties: Option<AuthoredGroundCreatureProperties>,
) -> Result<Option<u16>, String> {
    if kind == CreatureKind::Creature27 {
        let Some(allocation) = creatures::creature_27::mc2::allocate_authored(
            &mut live.arena, &mut live.core.runtime, &mut live.terrain,
            &presentation.particles, position, max_life, authored_record,
        )? else { return Ok(None); };
        if let Some(stage_index) = stage {
            creatures::creature_27::mc2::bind_authored_stage(
                &mut live.arena, &mut live.core.runtime, allocation.root, stage_index,
            )?;
        }
        return Ok(Some(allocation.root.source_slot));
    }
    let allocate: fn(
        &mut SourceArena,
        &mut crate::native_world::RuntimeSnapshot,
        &mut crate::native_world::SessionTerrain,
        &[crate::native_world::ParticleParameter],
        Position, i32, Option<u8>, u16,
    ) -> Result<Option<u16>, String> = match kind {
        CreatureKind::Wyvern => creatures::creature_16::mc2::allocate_authored,
        CreatureKind::Creature17 => creatures::creature_17::mc2::allocate_authored,
        CreatureKind::Creature18 => creatures::creature_18::mc2::allocate_authored,
        CreatureKind::Spider => creatures::spider::mc2::allocate_authored,
        CreatureKind::Creature21 => creatures::creature_21::mc2::allocate_authored,
        CreatureKind::Creature23 => creatures::creature_23::mc2::allocate_authored,
        CreatureKind::Creature24 => creatures::creature_24::mc2::allocate_authored,
        CreatureKind::Cymmerian => creatures::creature_25::mc2::allocate_authored,
        CreatureKind::Creature26 => creatures::creature_26::mc2::allocate_authored,
        CreatureKind::Creature28 => creatures::creature_28::mc2::allocate_authored,
        _ => return Err(format!("no ordinary raw constructor for {}", kind.as_str())),
    };
    let slot = allocate(
        &mut live.arena, &mut live.core.runtime, &mut live.terrain,
        &presentation.particles, position, max_life, stage, authored_record,
    )?;
    if let Some((slot, properties)) = slot.zip(ground_properties) {
        bind_ground_carrier(&mut live.arena.entities[usize::from(slot)], properties, true);
    }
    Ok(slot)
}

fn bind_ground_carrier(
    row: &mut crate::native_world::EntitySnapshot,
    properties: AuthoredGroundCreatureProperties,
    fresh: bool,
) {
    if let Some(speed) = properties.minimum_speed {
        row.record[136..138].copy_from_slice(&speed.to_le_bytes());
    }
    if let Some(speed) = properties.maximum_speed {
        row.record[138..140].copy_from_slice(&speed.to_le_bytes());
    }
    let constructor_speed = match row.model {
        creatures::spider::SOURCE_MODEL => properties.minimum_speed,
        creatures::creature_24::SOURCE_MODEL => properties.maximum_speed,
        _ => None,
    };
    if let Some(speed) = properties.initial_speed.or(if fresh { constructor_speed } else { None }) {
        row.set_actual_speed(speed);
    }
    if let Some(damage) = properties.attack_damage {
        row.set_subspell_index(damage);
    }
}

#[derive(Default)]
pub(super) struct CapturedClassBindings {
    pub bees: BTreeMap<u16, (u32, BeeClassBinding)>,
    pub ground: BTreeMap<u16, (u32, AuthoredGroundCreatureProperties)>,
}

/// Apply explicit class overrides to captured carriers and retain their life
/// identities so later allocations at the same source slot start independently.
pub(super) fn bind_captured_classes(
    arena: &mut SourceArena,
    level: &LevelDefinition,
    package: &CampaignDefinition,
) -> Result<CapturedClassBindings, String> {
    let mut policies = CapturedClassBindings::default();
    if let Some(classes) = level.owner_creature_classes() {
        for id in classes.placements.keys() {
            let Some(super::spec::Mc2EntityRuntimeBinding::InitialSource { initial_source_slot, .. }) =
                package.movable_entity_binding(id) else { continue; };
            let bee = level.owner_bee_policy(id);
            let ground = level.owner_ground_properties(id);
            if bee.is_none() && ground.is_none() { continue; }
            let handle = arena.handle(*initial_source_slot).ok_or_else(|| {
                format!("missing captured creature lifetime for {}", id.as_str())
            })?;
            let row = &mut arena.entities[usize::from(handle.source_slot)];
            if let Some(binding) = bee {
                bee::bind_captured_class(row, binding);
                policies.bees.insert(handle.source_slot, (handle.generation, binding));
            }
            if let Some(properties) = ground {
                bind_ground_carrier(row, properties, false);
                policies.ground.insert(handle.source_slot, (handle.generation, properties));
            }
        }
    }
    Ok(policies)
}

/// Qualify slots from the same captured rows the arena uses at reset. Reserve
/// space for the full supported spell book so a continuation can still equip
/// its carried spells before constructing the same hosted placements.
pub fn hosted_placement_limits(
    package: &std::path::Path,
    definition: &sim_definition::GameDefinition,
) -> sim_definition::Result<Option<HostedPlacementLimits>> {
    use sim_definition::{DefinitionError, DefinitionErrorCode};

    if !definition.supports_hosted_spell_pickups() && !definition.supports_hosted_creatures()
        && !definition.supports_hosted_world_placements()
    {
        return Ok(None);
    }
    let error = |message| DefinitionError {
        code: DefinitionErrorCode::DependencyFailed,
        path_or_id: "world.placements".into(),
        message,
    };
    let selection = CampaignDefinition::declared_selection(package)
        .map_err(|cause| error(cause.to_string()))?;
    let campaign =
        CampaignDefinition::preflight(package, selection, &super::CAMPAIGN_BEHAVIOR_REGISTRY)
            .map_err(|cause| error(cause.to_string()))?;
    if !definition.artifacts().iter().any(|artifact| {
        artifact.id == "campaign.package" && artifact.sha256 == campaign.package_sha256
    }) {
        return Err(error(
            "hosted reset source differs from the loaded campaign definition".into(),
        ));
    }
    let bytes = campaign
        .read_member(&campaign.campaign_spec.reset_sources.entities.member)
        .map_err(|cause| error(cause.to_string()))?;
    let entities =
        crate::native_world::parse_entities(&bytes).map_err(|cause| error(cause.to_string()))?;
    let count = entities
        .iter()
        .filter(|entity| is_free_reset_slot(entity))
        .count()
        .saturating_sub(crate::SOURCE_SPELL_INDEX_MAP.len());
    let slots = u16::try_from(count)
        .map_err(|_| error("hosted reset slot count exceeds arena width".into()))?;
    Ok(Some(HostedPlacementLimits {
        slots,
        day_bees: selection.map_type_id == MapType::Day.id(),
        cave_creatures: Some(selection.map_type_id == MapType::Cave.id()),
        final_encounter: Some(campaign.campaign_spec.presentation_recipe.terrain_graphics_flag_2),
    }))
}
