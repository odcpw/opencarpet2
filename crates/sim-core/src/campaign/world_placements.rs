//! Materialize immutable hosted world placements with the original constructors.

use crate::{
    FlightWorld, Position,
    campaign::{
        source_arena::{SourceArena, SourceEntityHandle, SourceEntityView},
        spec::{CampaignDefinition, Mc2EntityRuntimeBinding},
    },
    level_definition::{BuildingKind, ItemKind, LevelDefinition, LevelEntityKind, SceneryKind},
    mission_content::authored_feature::AUTHORED_FEATURE_COUNT,
    native_world::{
        MapType, Mc2LiveState, Mc2Simulation, ParticleParameter, PresentationSelectors,
        source_target,
    },
    world::{items, scenery},
};
use sim_session::{ActorLifecycle, ActorObservation, PresentationPose, RuntimeActorId};

pub(super) fn materialize_hosted(
    live: &mut Mc2LiveState,
    level: &LevelDefinition,
    package: &CampaignDefinition,
    presentation: &PresentationSelectors,
) -> Result<(), String> {
    let particles = &presentation.particles;
    for (ordinal, row) in level.hosted_placements().enumerate() {
        if !row.kind().supports_mc2_hosted_world() {
            continue;
        }
        let ordinal = u16::try_from(ordinal)
            .map_err(|_| "hosted world placement index exceeds source width")?;
        let record = u16::try_from(AUTHORED_FEATURE_COUNT + usize::from(ordinal))
            .map_err(|_| "hosted world record exceeds source width")?;
        let tile = row.position();
        let position = Position {
            x: (tile.x << 8) + 128,
            y: (tile.y << 8) + 128,
            z: 0,
        };
        let position = Position {
            z: live.terrain.ground_height(position),
            ..position
        };
        let slot = match row.kind() {
            LevelEntityKind::Scenery(SceneryKind::Tree) => {
                allocate_tree(live, particles, record, position)
                    .map(|source| source.source_entity_index)
            }
            LevelEntityKind::Scenery(SceneryKind::Stone) => {
                live.allocate_world_stone(particles, position)
            }
            LevelEntityKind::Scenery(SceneryKind::Dolmen) => {
                live.ordinary.allocate_authored_dolmen(
                    &mut live.arena,
                    &mut live.terrain,
                    particles,
                    position,
                    row.dolmen().ok_or("hosted Dolmen lacks properties")?,
                )?
            }
            LevelEntityKind::Scenery(SceneryKind::Mushroom) => {
                let cave = live.terrain.map_type() == MapType::Cave;
                scenery::mushrooms::construct(
                    cave,
                    &mut live.arena,
                    &mut live.terrain,
                    position,
                    row.mushroom().ok_or("hosted Mushroom lacks properties")?,
                    particles,
                )?
            }
            LevelEntityKind::Scenery(SceneryKind::StaticObject) => {
                scenery::static_objects::construct(
                    &mut live.arena,
                    &mut live.terrain,
                    position,
                    scenery::static_objects::Kind::Model4,
                    row.static_scenery()
                        .ok_or("hosted static scenery lacks properties")?,
                    particles,
                )?
            }
            LevelEntityKind::Scenery(SceneryKind::BallisticObject) => {
                use scenery::ballistic::BallisticKind;
                let template = level
                    .hosted_source_template(row.id())
                    .ok_or("hosted ballistic scenery requires a source template")?;
                let source_record = package
                    .authored_scenery_entity_bindings()
                    .into_iter()
                    .find_map(|(record, id)| (&id == template).then_some(record))
                    .ok_or("ballistic template lacks a retained source record")?;
                let kind = live
                    .mission
                    .authored_features()
                    .iter()
                    .find(|f| f.index == source_record)
                    .and_then(|f| match (f.kind, f.subtype) {
                        (2, 7) => Some(BallisticKind::Model7),
                        (2, 8) => Some(BallisticKind::Model8),
                        _ => None,
                    })
                    .ok_or("ballistic template lacks a qualified original constructor")?;
                scenery::ballistic::construct(
                    &mut live.arena,
                    &mut live.terrain,
                    position,
                    kind,
                    row.ballistic_scenery()
                        .ok_or("hosted ballistic scenery lacks properties")?,
                    particles,
                )?
            }
            LevelEntityKind::Building(BuildingKind::House) => {
                let template = level
                    .hosted_source_template(row.id())
                    .ok_or("hosted House requires a source template")?;
                let Some(Mc2EntityRuntimeBinding::AuthoredFeature {
                    authored_record, ..
                }) = package.movable_entity_binding(template)
                else {
                    return Err("hosted House template lacks a retained construction record".into());
                };
                let qualified = live.mission.authored_features().iter().any(|feature| {
                    feature.index == *authored_record
                        && (feature.kind, feature.subtype) == (10, 45)
                        && feature.parameter_1
                            == u16::from(crate::house::AUTHORED_HOUSE_BUILDING_INDEX)
                        && (13..=32).contains(&feature.activation_group)
                });
                if !qualified {
                    return Err("hosted House template lacks its retained BUILD constructor".into());
                }
                let construction = level
                    .entity(template)
                    .and_then(|row| row.house_construction())
                    .ok_or("hosted House template lacks construction properties")?;
                live.allocate_hosted_house(record, position, construction)
            }
            LevelEntityKind::Item(ItemKind::ExperienceScroll) => {
                let award = row
                    .experience_scroll()
                    .ok_or("hosted Scroll lacks reward")?
                    .experience_award();
                let award = i32::try_from(award)
                    .map_err(|_| "hosted Scroll reward exceeds source width")?;
                let slot = live
                    .arena
                    .objects
                    .allocate_authored_class14(record, 5, Some(award), 0, 0, position)
                    .map(|item| item.source_entity_index);
                if let Some(slot) = slot {
                    crate::world::effects::sync_position(
                        &mut live.arena,
                        &mut live.terrain,
                        slot,
                        position,
                        true,
                        false,
                    )?;
                }
                slot
            }
            LevelEntityKind::Item(ItemKind::PassiveItem) => items::construct(
                &mut live.arena,
                &mut live.terrain,
                position,
                row.passive_item()
                    .ok_or("hosted passive item lacks properties")?,
                particles,
            )?,
            LevelEntityKind::Item(ItemKind::RewardJar) => items::reward_source::construct(
                &mut live.arena,
                &mut live.terrain,
                position,
                row.reward_jar()
                    .ok_or("hosted reward jar lacks properties")?,
            )?,
            LevelEntityKind::Item(ItemKind::ManaSphere) => {
                use crate::world::mana::{
                    MANA_SPHERE_NEUTRAL_RENDER_BASE, owned_mana_sphere_render_base,
                };
                let config = row
                    .mana_sphere()
                    .ok_or("hosted Mana Sphere lacks properties")?;
                let (owner, render_base) = if config.owned_by_player {
                    let owner = live.core.state.entity_index;
                    let color = live
                        .core
                        .players
                        .iter()
                        .find(|player| player.entity_index == owner)
                        .and_then(|player| {
                            owned_mana_sphere_render_base(usize::from(player.player_color_index()))
                        })
                        .ok_or("hosted owned Mana Sphere lacks the local source player color")?;
                    (owner, color)
                } else {
                    (0, MANA_SPHERE_NEUTRAL_RENDER_BASE)
                };
                let slot = live
                    .arena
                    .allocate_source_slot_with_terrain(&mut live.terrain)
                    .ok_or("hosted Mana Sphere could not allocate a source slot")?;
                if live
                    .arena
                    .objects
                    .initialize_source_mana_sphere(
                        slot,
                        0,
                        position,
                        config.mana,
                        owner,
                        render_base,
                    )
                    .is_none()
                {
                    return Err("hosted Mana Sphere lost its source carrier".into());
                }
                crate::world::effects::sync_position(
                    &mut live.arena,
                    &mut live.terrain,
                    slot,
                    position,
                    true,
                    false,
                )?;
                Some(slot)
            }
            _ => {
                return Err(format!(
                    "no original constructor for hosted placement {}",
                    row.id().as_str()
                ));
            }
        };
        let slot = slot
            .ok_or_else(|| format!("could not allocate hosted placement {}", row.id().as_str()))?;
        if matches!(
            row.kind(),
            LevelEntityKind::Building(BuildingKind::House)
                | LevelEntityKind::Scenery(SceneryKind::Stone)
        ) {
            let arena = &mut live.arena;
            let position = arena.entities[usize::from(slot)].position;
            crate::world::effects::sync_position(
                arena,
                &mut live.terrain,
                slot,
                position,
                true,
                false,
            )?;
        }
        live.arena.bind_hosted_world(slot, ordinal)?;
    }
    Ok(())
}

pub(crate) fn allocate_tree(
    live: &mut Mc2LiveState,
    particles: &[ParticleParameter],
    authored_record: u16,
    position: Position,
) -> Option<crate::native_world::AuthoredTreeSource> {
    let slot = live
        .arena
        .allocate_source_slot_with_terrain(&mut live.terrain)?;
    let tree =
        live.arena
            .objects
            .initialize_authored_tree(slot, authored_record, position, particles)?;
    crate::world::effects::sync_position(
        &mut live.arena,
        &mut live.terrain,
        slot,
        tree.position,
        true,
        false,
    )
    .ok()?;
    Some(tree)
}

pub(crate) fn semantic_kind(kind: LevelEntityKind) -> Option<String> {
    match kind {
        LevelEntityKind::Scenery(kind) => Some(format!("scenery.{}", kind.as_str())),
        LevelEntityKind::Item(kind) => Some(format!("item.{}", kind.as_str())),
        LevelEntityKind::Building(kind) => Some(format!("building.{}", kind.as_str())),
        _ => None,
    }
}

pub(crate) fn kind_for_slot(
    level: Option<&LevelDefinition>,
    arena: &SourceArena,
    slot: u16,
) -> Option<LevelEntityKind> {
    let (_, ordinal) = arena.hosted_world_placement(slot)?;
    level?
        .hosted_placements()
        .nth(usize::from(ordinal))
        .map(|row| row.kind())
        .filter(|kind| kind.supports_mc2_hosted_world())
}

pub(crate) fn observations<'a>(
    simulation: &'a Mc2Simulation,
    actor: impl Fn(SourceEntityHandle) -> RuntimeActorId + 'a,
) -> impl Iterator<Item = ActorObservation> + 'a {
    let live = &simulation.session.state.live;
    let level = simulation.semantic_level_definition();
    let context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
    live.arena
        .hosted_world_placements()
        .filter_map(move |(handle, ordinal)| {
            let row = level?.hosted_placements().nth(usize::from(ordinal))?;
            let view = source_target::read(&live.arena, context, handle.source_slot).ok()??;
            if !view.active {
                return None;
            }
            let (pitch, max_life) = match live.arena.resolve(handle)? {
                SourceEntityView::Imported(source) => (source.pitch, Some(source.max_life)),
                SourceEntityView::Dynamic(crate::native_world::ArenaObjectKind::AuthoredTree) => (
                    0,
                    live.arena
                        .objects
                        .authored_trees()
                        .iter()
                        .find(|tree| tree.source_entity_index == handle.source_slot)
                        .map(|tree| tree.max_life),
                ),
                SourceEntityView::Dynamic(crate::native_world::ArenaObjectKind::ManaSphere) => (
                    0,
                    live.arena
                        .objects
                        .spheres()
                        .iter()
                        .find(|sphere| sphere.source_entity_index == handle.source_slot)
                        .map(|sphere| sphere.max_life),
                ),
                SourceEntityView::Dynamic(
                    crate::native_world::ArenaObjectKind::AuthoredClass14,
                ) => (0, Some(view.life)),
                SourceEntityView::Dynamic(_) => (0, None),
            };
            let lifecycle = if view.drawing_disabled()
                || (row.kind() == LevelEntityKind::Item(ItemKind::RewardJar)
                    && view.control_flags & 1 != 0)
            {
                ActorLifecycle::Hidden
            } else if view.life < 0 {
                ActorLifecycle::Dying
            } else {
                ActorLifecycle::Alive
            };
            Some(ActorObservation {
                actor: actor(handle),
                kind: crate::game_definition::SemanticId::parse(&semantic_kind(row.kind())?)
                    .ok()?,
                entity_id: Some(row.id().clone()),
                pose: PresentationPose {
                    x: view.position.x,
                    y: view.position.y,
                    z: view.position.z,
                    yaw: view.yaw.unwrap_or(0),
                    pitch,
                },
                roll: view.roll.unwrap_or(0),
                life: Some(view.life),
                max_life,
                target: None,
                parent: None,
                lifecycle,
            })
        })
}
