//! MC2 Summon Army holder, ring fan-out and family-owned creature handoff.
//!
//! Source model selectors stay at this adapter boundary. The ring remains the
//! source event until its life reaches zero; only then does the selected
//! creature owner allocate and bind a real `SummonedSpell` root.

#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub(crate) use campaign_bindings::*;

#[cfg(feature = "mc2")]
use super::{
    EntitySnapshot, EntitySpecialRelation, CampaignSpellState, ParticleParameter,
    RuntimeSnapshot, SessionTerrain,
};
#[cfg(feature = "mc2")]
use crate::campaign::source_arena::{
    CreatureRootOrigin, CreatureRuntimeRole, SourceArena, SourceEntityHandle,
};
#[cfg(feature = "mc2")]
use crate::level_definition::{
    SummonArmyEnvironment, SummonArmyMember, SummonArmyProperties, SummonArmyTier,
};
#[cfg(feature = "mc2")]
use crate::native_world::MapType;
#[cfg(feature = "mc2")]
use crate::{FlightWorld, Position, move_entity};

pub(crate) const SUMMONED_STAGE_MODE: u8 = 13;
pub(crate) const SUMMONED_REMAINING_LIFETIME: u16 = 250;

#[cfg(all(test, feature = "mc2"))]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn holder_reused_parent_reads_post_allocation_a4_and_charges() {
        let mut simulation = crate::native_world::tests::level_two_campaign_session();
        simulation
            .apply_carried_spell_families(&[19], Some(19))
            .unwrap();
        let parent_slot = simulation.state.entity_index;
        let holder_slot = simulation
            .shared_spells()
            .local_player
            .enabled_spell_holders[19];
        simulation
            .session
            .state
            .live
            .arena
            .objects
            .exhaust_new_event_capacity_for_test();
        let particles = simulation.session.definition.presentation.particles.clone();
        let live = &mut simulation.session.state.live;
        live.arena.finish_source_group();
        let holder = live.shared_spells.pickup_mut(holder_slot).unwrap();
        holder.active_value = holder.activation_value.cast_signed();
        holder.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
        let cost = holder.max_mana;
        let castle_requirement = holder.mana_regen;
        crate::world::terrain::cave_features::reclaim(
            &mut live.arena,
            &mut live.terrain,
            parent_slot,
        );
        let parent = &mut live.arena.entities[usize::from(parent_slot)];
        parent.set_life(100);
        parent.set_mana(cost);
        parent.set_mana_regen(13);
        live.shared_spells.global_special_state.input_yaw = 37;
        live.shared_spells.global_special_state.input_pitch = -21;
        live.shared_spells.global_special_state.cast_auxiliary = 11;
        let outcome = step_holder(
            &mut live.shared_spells,
            &mut live.arena,
            &mut live.terrain,
            &particles,
            holder_slot,
            CastInput {
                map_type: MapType::Day,
                aim_yaw: 120,
                aim_pitch: 55,
                auxiliary_byte: 7,
                castle_mana: Some(castle_requirement),
            },
            crate::level_definition::MC2_SOURCE_SUMMON_ARMY_PROPERTIES,
        )
        .unwrap();
        assert_eq!(outcome.event_slot, Some(parent_slot));
        assert_eq!(outcome.clear_player_aux, None);
        assert_eq!(outcome.sound, Some((parent_slot, 9)));
        assert_eq!(live.shared_spells.global_special_state.cast_auxiliary, 0);
        let flyer = &live.arena.entities[usize::from(parent_slot)];
        assert_eq!((flyer.class, flyer.model, flyer.action), (9, 24, 25));
        assert_eq!(flyer.position, Position::default());
        assert_eq!(
            (flyer.yaw, flyer.pitch, flyer.source_dword_10()),
            (37, -21, 11)
        );
        assert_eq!(flyer.actual_speed, FLYER_SPEED.wrapping_mul(2));
        assert_eq!(flyer.mana_regen, -cost);
    }

    #[test]
    fn holder_failed_allocation_charges_and_deferred_tier_clamps() {
        let mut simulation = crate::native_world::tests::level_two_campaign_session();
        simulation
            .apply_carried_spell_families(&[19], Some(19))
            .unwrap();
        let parent_slot = simulation.state.entity_index;
        let holder_slot = simulation
            .shared_spells()
            .local_player
            .enabled_spell_holders[19];
        simulation
            .session
            .state
            .live
            .arena
            .objects
            .exhaust_new_event_capacity_for_test();
        let particles = simulation.session.definition.presentation.particles.clone();
        let live = &mut simulation.session.state.live;
        let holder = live.shared_spells.pickup_mut(holder_slot).unwrap();
        holder.active_value = holder.activation_value.cast_signed();
        holder.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
        let cost = holder.max_mana;
        let requirement = holder.mana_regen;
        let parent = &mut live.arena.entities[usize::from(parent_slot)];
        parent.set_life(100);
        parent.set_mana(cost);
        parent.set_mana_regen(13);
        live.shared_spells.global_special_state.cast_auxiliary = 11;
        let input = CastInput {
            map_type: MapType::Day,
            aim_yaw: 0,
            aim_pitch: 0,
            auxiliary_byte: 7,
            castle_mana: Some(requirement),
        };
        let outcome = step_holder(
            &mut live.shared_spells,
            &mut live.arena,
            &mut live.terrain,
            &particles,
            holder_slot,
            input,
            crate::level_definition::MC2_SOURCE_SUMMON_ARMY_PROPERTIES,
        )
        .unwrap();
        assert!(outcome.emission_failed);
        assert_eq!(outcome.clear_player_aux, None);
        assert_eq!(live.shared_spells.global_special_state.cast_auxiliary, 11);
        assert_eq!(
            live.arena.entities[usize::from(parent_slot)].mana_regen,
            -cost
        );

        live.shared_spells.free_spell_usage = true;
        let expected = live
            .shared_spells
            .physical_spell_profile(19, 2, parent_slot, None)
            .unwrap();
        let holder = live.shared_spells.pickup_mut(holder_slot).unwrap();
        holder.active_value = 1;
        holder.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
        holder.set_source_word_2c(129);
        let outcome = step_holder(
            &mut live.shared_spells,
            &mut live.arena,
            &mut live.terrain,
            &particles,
            holder_slot,
            input,
            crate::level_definition::MC2_SOURCE_SUMMON_ARMY_PROPERTIES,
        )
        .unwrap();
        assert!(outcome.expired);
        let holder = live.shared_spells.pickup(holder_slot).unwrap();
        assert_eq!(holder.level_gate, 2);
        assert_eq!(holder.source_word_2c(), 0);
        assert_eq!(
            (holder.max_mana, holder.mana_regen, holder.mana),
            (expected.max_mana, expected.mana_regen, expected.mana)
        );
    }

    #[test]
    fn scheduled_holder_uses_already_reused_parents_shared_a4_and_castle() {
        let mut base = crate::native_world::tests::level_two_campaign_session();
        let earlier_slot = {
            let live = &mut base.session.state.live;
            super::super::alliance_spell::construct_impact(&mut live.arena, &mut live.terrain)
                .expect("reserve a source slot before the holder")
        };
        base.apply_carried_spell_families(&[19], Some(19)).unwrap();
        let parent_slot = base.state.entity_index;
        let holder_slot = base.shared_spells().local_player.enabled_spell_holders[19];
        assert!(earlier_slot < holder_slot && earlier_slot != parent_slot);
        let castle = base
            .fixture_world_objects_mut()
            .build_castle_at(
                Position::default(),
                Position::default(),
                parent_slot,
                false,
                true,
            )
            .expect("controlled owner Castle");
        let requirement = base.shared_spells().pickup(holder_slot).unwrap().mana_regen;
        assert!(requirement > 0);
        assert!(
            base.fixture_world_objects_mut()
                .set_castle_mana_prerequisite_for_test(castle, requirement)
        );
        let cost;
        {
            let live = &mut base.session.state.live;
            live.arena.finish_source_group();
            crate::world::terrain::cave_features::reclaim(
                &mut live.arena,
                &mut live.terrain,
                parent_slot,
            );
            let slot = super::super::alliance_spell::construct_impact(
                &mut live.arena,
                &mut live.terrain,
            )
            .expect("actual impact reuses the parent");
            assert_eq!(slot, parent_slot);
            let holder = live.shared_spells.pickup_mut(holder_slot).unwrap();
            holder.active_value = holder.activation_value.cast_signed();
            holder.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
            cost = holder.max_mana;
            live.arena.entities[usize::from(holder_slot)] = holder.clone();
            let parent = &mut live.arena.entities[usize::from(parent_slot)];
            parent.set_life(100);
            parent.set_mana(cost);
            crate::world::terrain::cave_features::reclaim(
                &mut live.arena,
                &mut live.terrain,
                earlier_slot,
            );
            live.shared_spells.global_special_state.cast_auxiliary = 11;
        }
        for (castle_slot, should_launch) in [(0, false), (castle, true)] {
            let mut simulation = base.clone();
            simulation
                .session
                .state
                .live
                .shared_spells
                .global_special_state
                .castle_entity_index = castle_slot;
            simulation.step_outer_turn(
                crate::PlayerCommand {
                    argument_6: 37,
                    argument_8: (-21_i16).cast_unsigned(),
                    ..Default::default()
                },
                0,
            );
            assert!(
                !simulation
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, super::super::Mc2DispatchEvent::Error { .. })),
                "{:?}",
                simulation.dispatch_events()
            );
            let live = &simulation.session.state.live;
            assert_eq!(
                (
                    live.shared_spells.global_special_state.input_yaw,
                    live.shared_spells.global_special_state.input_pitch
                ),
                (37, -21)
            );
            let flyer = live.arena.entities.iter().find(|row| {
                row.active
                    && (row.class, row.model, row.action) == (9, 24, 25)
                    && word(row, 42) == holder_slot
            });
            assert_eq!(
                flyer.is_some(),
                should_launch,
                "current A4 Castle controls the gate"
            );
            if let Some(flyer) = flyer {
                assert_ne!(flyer.index, parent_slot);
                assert_eq!(
                    (flyer.yaw, flyer.pitch, flyer.source_dword_10()),
                    (37, -21, 11)
                );
                assert_eq!(live.shared_spells.global_special_state.cast_auxiliary, 0);
                assert_eq!(
                    live.arena.entities[usize::from(parent_slot)].mana_regen,
                    -cost
                );
            } else {
                assert_eq!(live.shared_spells.global_special_state.cast_auxiliary, 11);
            }
        }
    }

    pub(crate) fn assert_terrain_death_reclaims(
        original: &super::super::Mc2Simulation,
        child: SourceEntityHandle,
    ) {
        let arena = &original.session.state.live.arena;
        let source = arena
            .objects
            .authored_class5()
            .iter()
            .find(|row| row.active && row.source_entity_index == child.source_slot)
            .unwrap();
        let state = arena
            .objects
            .authored_fireflies()
            .iter()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap();
        assert_eq!(arena.handle(child.source_slot), Some(child));
        assert_eq!(
            (
                source.model,
                source.action,
                source.life,
                source.drawing_enabled
            ),
            (19, 159, -1, true)
        );
        assert_eq!(
            (source.word_0x26, source.pending_word_0x62, state.stage_var2),
            (0, 0, 13)
        );
        assert!(state.movement_blocked && state.word_0x2e.cast_signed() > 1);
        let descriptor = &original.session.definition.presentation.entity_parameters[88];
        assert_ne!(
            descriptor[32] & 1,
            0,
            "source descriptor permits terrain death"
        );
        let limit = i32::from(i16::from_le_bytes([descriptor[16], descriptor[17]]));
        let terrain = &original.session.state.live.terrain;
        // Independently spell out sub_1B8C0's source headings and movement;
        // do not use the shared retry kernel as its own expected result.
        let yaw = source.yaw.wrapping_add(1024) & 2047;
        let headings = [
            yaw,
            yaw.wrapping_add(341) & 2047,
            ((yaw.wrapping_sub(341) & 0x0700) | (yaw.wrapping_sub(85) & 255)),
            source.yaw,
        ];
        for (attempt, heading) in headings.into_iter().enumerate() {
            let mut candidate = source.position;
            move_entity(&mut candidate, heading, 0, source.actual_speed);
            if attempt == 0 {
                assert_ne!(
                    (candidate.x >> 8, candidate.y >> 8),
                    (source.position.x >> 8, source.position.y >> 8)
                );
            }
            let slope = crate::ground_creature_motion::tile_slope_metric(terrain, candidate);
            assert!(
                slope >= limit,
                "source candidate {attempt}, heading {heading}: slope {slope} < {limit}"
            );
        }
        let tile = arena.objects.map_chains.tile_of(child.source_slot);
        assert!(
            arena.objects.map_chains.is_linked(child.source_slot),
            "fatal first visit retains source map membership"
        );
        let assert_no_errors = |session: &super::super::Mc2Simulation| {
            assert!(
                !session
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, super::super::Mc2DispatchEvent::Error { .. })),
                "terrain death must not roll back: {:?}",
                session.dispatch_events()
            );
        };
        let mut follow = original.clone();
        follow.step_level2_source_pass(0);
        assert_no_errors(&follow);
        let arena = &follow.session.state.live.arena;
        assert_eq!(arena.handle(child.source_slot), Some(child));
        let source = arena
            .objects
            .authored_class5()
            .iter()
            .find(|row| row.active && row.source_entity_index == child.source_slot)
            .unwrap();
        let state = arena
            .objects
            .authored_fireflies()
            .iter()
            .find(|row| row.source_entity_index == child.source_slot)
            .unwrap();
        assert_eq!(source.life, -1);
        assert!(
            source.drawing_enabled,
            "negative life reaches timer before the hide visit"
        );
        assert!(state.word_0x2e.cast_signed() <= 1);
        follow.step_level2_source_pass(1);
        assert_no_errors(&follow);
        let arena = &follow.session.state.live.arena;
        assert_eq!(arena.handle(child.source_slot), Some(child));
        assert!(arena.objects.authored_class5().iter().any(|row| row.active
            && row.source_entity_index == child.source_slot
            && !row.drawing_enabled));
        assert_eq!(arena.objects.map_chains.tile_of(child.source_slot), tile);
        assert!(
            !follow
                .campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|row| row.entity_index == child.source_slot)
        );
        follow.step_level2_source_pass(2);
        assert_no_errors(&follow);
        let arena = &follow.session.state.live.arena;
        assert!(
            arena.resolve(child).is_none(),
            "following boundary reclaims the original generation"
        );
        if arena.handle(child.source_slot).is_none() {
            assert!(!arena.objects.map_chains.is_linked(child.source_slot));
        }
    }

    pub(crate) fn assert_clear_terrain_survivors(
        original: &crate::campaign::CampaignSession,
        owner: u16,
        holder: u16,
    ) {
        use std::collections::{BTreeMap, BTreeSet};
        let mut campaign = original.clone();
        let session = campaign.simulation_mut();
        let terrain = &session.session.state.live.terrain;
        let origin = session.state.position;
        let mut candidates = (-32_i16..=32)
            .flat_map(|dy| {
                (-32_i16..=32).map(move |dx| {
                    (
                        i32::from(dx) * i32::from(dx) + i32::from(dy) * i32::from(dy),
                        Position {
                            x: (origin.x & 0xff00)
                                .wrapping_add_signed(dx * 256)
                                .wrapping_add(128),
                            y: (origin.y & 0xff00)
                                .wrapping_add_signed(dy * 256)
                                .wrapping_add(128),
                            z: 0,
                        },
                    )
                })
            })
            .collect::<Vec<_>>();
        candidates.sort_by_key(|(distance, _)| *distance);
        let mut position = candidates
            .into_iter()
            .map(|(_, position)| position)
            .find(|center| {
                (-4_i16..=4).all(|dy| {
                    (-4_i16..=4).all(|dx| {
                        let point = Position {
                            x: center.x.wrapping_add_signed(dx * 256),
                            y: center.y.wrapping_add_signed(dy * 256),
                            z: 0,
                        };
                        terrain.material_mask(point) & 1 == 0
                            && crate::ground_creature_motion::tile_slope_metric(terrain, point) < 20
                    })
                })
            })
            .expect("real nearby owner terrain has a traversable Army landing region");
        position.z = terrain.ground_height(position).wrapping_add(2048);
        session.set_entity_position(owner, position).unwrap();
        let mut rings = BTreeSet::new();
        let mut survivors = BTreeMap::new();
        for turn in 0..64 {
            if turn < 3 {
                campaign
                    .simulation_mut()
                    .set_level2_player_aim_for_test(0, 512);
            }
            campaign.step(
                if turn == 0 {
                    crate::PlayerCommand {
                        opcode: 6,
                        argument_1: 19,
                        flags: 0x40,
                        ..crate::PlayerCommand::default()
                    }
                } else {
                    crate::PlayerCommand::default()
                },
                0,
            );
            let session = campaign.simulation();
            assert!(
                !session
                    .dispatch_events()
                    .iter()
                    .any(|event| matches!(event, super::super::Mc2DispatchEvent::Error { .. })),
                "clear-terrain ordinary Army cast: {:?}",
                session.dispatch_events()
            );
            let arena = &session.session.state.live.arena;
            for row in arena.entities.iter().filter(|row| {
                row.active && (row.class, row.model) == (10, 72) && word(row, 42) == holder
            }) {
                let handle = arena.handle(row.index).unwrap();
                rings.insert((handle.source_slot, handle.generation));
            }
            survivors.clear();
            for identity in session
                .creature_runtime_census()
                .roots_of_kind(crate::level_definition::CreatureKind::Firefly)
            {
                if identity.living
                    && identity.origin
                        == (CreatureRootOrigin::SummonedSpell {
                            holder_slot: holder,
                        })
                {
                    assert_eq!(
                        arena.creature_parent_binding(identity.handle),
                        arena.handle(owner)
                    );
                    survivors.insert(identity.handle.source_slot, identity.handle);
                }
            }
            if survivors.len() == 8 {
                break;
            }
        }
        assert_eq!(
            rings.len(),
            8,
            "safe cast still creates all eight source rings"
        );
        assert_eq!(
            survivors.len(),
            8,
            "ordinary Army on real clear terrain retains eight living Fireflies"
        );
        let sprites = campaign
            .simulation()
            .campaign_entity_presentations(0)
            .unwrap();
        assert!(
            survivors
                .keys()
                .all(|slot| sprites.iter().any(|row| row.entity_index == *slot))
        );
    }

    fn ring_fixture(
        free_slots: usize,
        selector: u8,
    ) -> (SourceArena, SessionTerrain, Vec<ParticleParameter>, u16) {
        let plane = || vec![0; 65_536].into_boxed_slice();
        let terrain = SessionTerrain::from_planes(
            MapType::Day,
            crate::native_world::TerrainPlanes {
                terrain_types: plane(),
                ground_heights: plane(),
                shading: plane(),
                angles: plane(),
                secondary_heights: plane(),
                entity_indices: vec![0; 65_536].into_boxed_slice(),
            },
            0,
        );
        let position = Position {
            x: 32_768,
            y: 32_768,
            z: 1_024,
        };
        let mut entities = Vec::with_capacity(free_slots + 2);
        entities.push(super::super::cave_features::new_event(0, 7, position));
        let mut flyer = super::super::cave_features::new_event(1, 13, position);
        flyer.class = FLYER_CLASS;
        flyer.model = FLYER_MODEL;
        flyer.record[67] = FLYER_CLASS;
        flyer.record[68] = FLYER_MODEL;
        flyer.set_source_action(FLYER_ACTION);
        flyer.record[74] = selector;
        flyer.set_source_byte_46(selector);
        set_owner(&mut flyer, 42);
        put_word(&mut flyer, 42, 5);
        put_word(&mut flyer, 44, 6);
        entities.push(flyer);
        for slot in 2..(free_slots + 2) {
            let mut row = super::super::cave_features::new_event(slot as u16, 0, position);
            row.reclaim_source_row();
            entities.push(row);
        }
        let economy = crate::native_world::WorldObjectState::from_parts(
            terrain.clone(),
            &entities,
            0,
            0,
            0,
            0,
            1,
        )
        .expect("small source arena fixture is valid");
        let arena = SourceArena::new(entities.into_boxed_slice(), economy);
        let particle = ParticleParameter {
            base_tmap: 0,
            word_2: 0,
            word_4: 0,
            speed: 256,
            rotation_speed: 512,
            byte_10: 0,
            byte_11: 0,
            render_mode: 20,
            byte_13: 0,
        };
        let mut particles = vec![particle; 291];
        particles[usize::from(RING_PARTICLE)] = particle;
        (arena, terrain, particles, 1)
    }

    fn campaign_runtime_fixture() -> RuntimeSnapshot {
        let package_root = std::env::var_os("MC_ORDINARY_CAMPAIGN_PACKAGES").map_or_else(
            || {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj")
            },
            std::path::PathBuf::from,
        );
        let package = crate::campaign::spec::DecodedCampaignPackage::decode(
            package_root.join("level18"),
            crate::campaign::spec::CampaignSelection::ordinary(18)
                .expect("ordinary Mission 18 selection"),
        )
        .expect("decode owner-data Mission 18 campaign package");
        let runtime = crate::native_world::parse_runtime(
            package
                .member("runtime.bin")
                .expect("Mission 18 retains its runtime member"),
        )
        .expect("Mission 18 runtime is source-valid");
        assert!(
            runtime.constructor_counters().is_some(),
            "Mission 18 runtime retains the source constructor counter table"
        );
        runtime
    }

    #[test]
    fn flyer_family_selects_source_ring_count() {
        assert_eq!(source_group_size(2), Some(8));
        assert_eq!(source_group_size(19), Some(8));
        assert_eq!(source_group_size(25), Some(4));
        assert_eq!(source_group_size(16), Some(2));
    }

    #[test]
    fn unsupported_source_family_has_no_ring_count() {
        assert_eq!(source_group_size(u8::MAX), None);
    }

    #[test]
    fn ring_group_exhaustion_preflights_without_allocating_a_partial_group() {
        let (mut arena, mut terrain, particles, flyer) = ring_fixture(7, 2);
        let free_before = arena.objects.free_slot_count();

        let group = construct_ring_group(&mut arena, &mut terrain, &particles, flyer).unwrap();

        assert!(group.allocation_failed);
        assert!(group.rings.is_empty());
        assert_eq!(arena.objects.free_slot_count(), free_before);
        assert_eq!(
            arena
                .entities
                .iter()
                .filter(|row| (row.class, row.model, row.action)
                    == (RING_CLASS, RING_MODEL, RING_ACTION))
                .count(),
            0
        );
    }

    #[test]
    fn ring_children_clone_first_ring_rng_and_publish_before_ring_zero() {
        let (mut arena, mut terrain, particles, flyer) = ring_fixture(8, 2);
        assert_eq!(
            ring_map_publication_order(8).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6, 7, 0]
        );

        let group = construct_ring_group(&mut arena, &mut terrain, &particles, flyer).unwrap();

        assert!(group.complete());
        assert_eq!(group.rings.len(), 8);
        assert_eq!(arena.objects.free_slot_count(), 0);
        let slots = group
            .rings
            .iter()
            .map(|ring| ring.source_slot)
            .collect::<Vec<_>>();
        let first_rng = arena.entities[usize::from(slots[0])].entity_rng;
        for (index, slot) in slots.iter().copied().enumerate() {
            let ring = &arena.entities[usize::from(slot)];
            let previous = index
                .checked_sub(1)
                .map(|previous| slots[previous])
                .unwrap_or(0);
            let next = slots.get(index + 1).copied().unwrap_or(0);
            assert_eq!(
                (ring.class, ring.model, ring.action),
                (RING_CLASS, RING_MODEL, RING_ACTION)
            );
            assert_eq!((ring.life, ring.max_life), (RING_LIFE, RING_LIFE));
            assert_eq!(ring.phase, index as u8);
            assert_eq!(ring.record[66], index as u8);
            assert_eq!(ring.entity_rng, first_rng);
            assert_eq!(&ring.record[24..26], &first_rng.to_le_bytes());
            assert_eq!(word(ring, 54), previous);
            assert_eq!(word(ring, 56), next);
            assert_eq!(ring.next_relation, (next != 0).then_some(next));
            assert_eq!(ring.particle_parameter_index, Some(RING_PARTICLE));
            assert_eq!(i16::from_le_bytes([ring.record[88], ring.record[89]]), 128);
            assert_eq!(i16::from_le_bytes([ring.record[90], ring.record[91]]), 128);
            assert_eq!(i16::from_le_bytes([ring.record[92], ring.record[93]]), 256);
        }
        let first_tile = arena.objects.map_chains.tile_of(slots[0]);
        assert_eq!(arena.objects.map_chains.tile_head(first_tile), slots[0]);
    }

    #[test]
    fn post_guided_flyer_payload_reaches_every_word34_ring() {
        let (mut arena, mut terrain, particles, flyer_slot) = ring_fixture(8, 19);
        let group = construct_ring_group(&mut arena, &mut terrain, &particles, flyer_slot).unwrap();
        assert!(group.complete());

        let mut current_flyer = arena.entities[usize::from(flyer_slot)].clone();
        current_flyer.set_source_byte_46(2);
        put_word(&mut current_flyer, 44, 0x4567);
        set_owner(&mut current_flyer, 0x2345);
        arena.entities[usize::from(flyer_slot)] = current_flyer;

        assert_eq!(
            propagate_current_flyer_to_ring_chain(
                &mut arena,
                flyer_slot,
                group.rings[0].source_slot
            )
            .unwrap(),
            8
        );
        for handle in group.rings {
            let ring = &arena.entities[usize::from(handle.source_slot)];
            assert_eq!(ring.record[74], 2);
            assert_eq!(word(ring, 44), 0x4567);
            assert_eq!(ring.source_id, 0x2345);
            assert_eq!(word(ring, 30), 0x2345);
        }
    }

    #[test]
    fn post_guided_selector_change_preserves_the_constructed_chain_size() {
        let (mut arena, mut terrain, particles, flyer_slot) = ring_fixture(8, 19);
        let group = construct_ring_group(&mut arena, &mut terrain, &particles, flyer_slot).unwrap();
        assert!(group.complete());
        arena.entities[usize::from(flyer_slot)].set_source_byte_46(25);

        assert_eq!(
            propagate_current_flyer_to_ring_chain(
                &mut arena,
                flyer_slot,
                group.rings[0].source_slot,
            )
            .unwrap(),
            8
        );
        for handle in group.rings {
            assert_eq!(
                arena.entities[usize::from(handle.source_slot)].record[74],
                25
            );
        }
    }

    #[test]
    fn post_guided_payload_rejects_a_cyclic_ring_chain_before_writing() {
        let (mut arena, mut terrain, particles, flyer_slot) = ring_fixture(8, 19);
        let group = construct_ring_group(&mut arena, &mut terrain, &particles, flyer_slot).unwrap();
        let first = group.rings[0].source_slot;
        put_word(&mut arena.entities[usize::from(first)], 56, first);

        let mut current_flyer = arena.entities[usize::from(flyer_slot)].clone();
        current_flyer.set_source_byte_46(2);
        put_word(&mut current_flyer, 44, 0x4567);
        set_owner(&mut current_flyer, 0x2345);
        arena.entities[usize::from(flyer_slot)] = current_flyer;
        let before = arena.entities[usize::from(first)].clone();

        assert!(propagate_current_flyer_to_ring_chain(&mut arena, flyer_slot, first).is_err());
        let after = &arena.entities[usize::from(first)];
        assert_eq!(after.record[74], before.record[74]);
        assert_eq!(word(after, 44), word(&before, 44));
        assert_eq!(after.source_id, before.source_id);
        assert_eq!(word(after, 30), word(&before, 30));
    }

    #[test]
    fn terminal_ring_dispatches_to_each_real_family_constructor_with_summon_provenance() {
        let campaign_runtime = campaign_runtime_fixture();
        for selector in [2_u8, 19, 25, 16] {
            let requested = usize::from(source_group_size(selector).unwrap());
            let (mut arena, mut terrain, particles, flyer_slot) =
                ring_fixture(requested + 1, selector);
            let group =
                construct_ring_group(&mut arena, &mut terrain, &particles, flyer_slot).unwrap();
            assert!(group.complete(), "family selector {selector}");
            let ring_slot = group.rings[0].source_slot;
            arena.entities[usize::from(ring_slot)].set_life(1);

            let mut runtime = campaign_runtime.clone();
            let cymmerian_counter_at = crate::native_world::RUNTIME_BYTES
                + usize::from(source_model(SummonArmyMember::Cymmerian));
            let initial_cymmerian_counter =
                (selector == 25).then(|| runtime.bytes()[cymmerian_counter_at]);
            let spawned = step_ring_with_family(
                &mut arena,
                &mut runtime,
                &mut terrain,
                &particles,
                ring_slot,
            )
            .unwrap();
            let RingStepOutcome::Spawned { creature } = spawned else {
                panic!("family selector {selector} did not allocate a creature: {spawned:?}");
            };
            assert_eq!(arena.objects.free_slot_count(), 0);
            let identity = arena
                .creature_runtime_identity(
                    creature.source_slot,
                    &std::collections::BTreeMap::new(),
                    &std::collections::BTreeMap::new(),
                )
                .expect("family constructor binds its live generation");
            assert_eq!(identity.handle, creature);
            assert_eq!(
                identity.origin,
                CreatureRootOrigin::SummonedSpell { holder_slot: 5 }
            );
            assert_eq!(identity.role, CreatureRuntimeRole::Root);

            if let Some(initial_counter) = initial_cymmerian_counter {
                let row = &arena.entities[usize::from(creature.source_slot)];
                assert_eq!(row.phase, initial_counter);
                assert_eq!(
                    runtime.bytes()[cymmerian_counter_at],
                    initial_counter.wrapping_add(1)
                );
            }

            if selector == 19 {
                let carrier = arena
                    .objects
                    .authored_class5()
                    .iter()
                    .find(|source| {
                        source.active && source.source_entity_index == creature.source_slot
                    })
                    .expect("Firefly has its typed class-5 carrier");
                let sidecar = arena
                    .objects
                    .authored_fireflies()
                    .iter()
                    .find(|state| state.source_entity_index == creature.source_slot)
                    .expect("Firefly has its authored-family sidecar");
                assert_eq!((carrier.model, carrier.action), (19, 159));
                assert_eq!(
                    sidecar.entity_id, 42,
                    "sub_3A5B0 copies the caster source id"
                );
                assert_eq!(
                    arena.objects.source_owner(creature.source_slot),
                    0,
                    "NewEvent leaves the independent playerEntityIndex at zero"
                );
                assert_eq!(sidecar.authored_index, None);
                assert_eq!(sidecar.parent_entity_index, 6);
                assert_eq!(sidecar.word_0x2e, SUMMONED_REMAINING_LIFETIME);
                assert_eq!(sidecar.stage_var2, SUMMONED_STAGE_MODE);
            }
        }
    }

    #[test]
    fn ring_birth_preserves_caster_generation_when_parent_slot_is_reused() {
        let source_runtime = campaign_runtime_fixture();
        for selector in [2_u8, 19, 25, 16] {
            // 0 keeps the caster, 1 reuses it before impact, and 2 reuses it
            // after ring creation but before the child is born.
            for reuse_phase in 0..=2 {
                let count = usize::from(source_group_size(selector).unwrap());
                let (mut arena, mut terrain, particles, flyer_slot) =
                    ring_fixture(count + 3, selector);
                let parent_slot = arena
                    .allocate_source_slot_with_terrain(&mut terrain)
                    .unwrap();
                let position = arena.entities[usize::from(flyer_slot)].position;
                let mut parent = super::super::cave_features::new_event(parent_slot, 5, position);
                parent.class = 3;
                parent.model = 0;
                parent.record[67] = 3;
                parent.set_life(1000);
                arena.entities[usize::from(parent_slot)] = parent;
                let parent_handle = arena.handle(parent_slot).unwrap();
                put_word(
                    &mut arena.entities[usize::from(flyer_slot)],
                    44,
                    parent_slot,
                );
                let flyer = arena.handle(flyer_slot).unwrap();
                assert!(arena.bind_creature_parent(flyer, parent_handle));
                let replace_parent = |arena: &mut SourceArena, terrain: &mut SessionTerrain| {
                    arena.objects.release_slot(parent_slot, None);
                    assert_eq!(
                        arena.allocate_source_slot_with_terrain(terrain),
                        Some(parent_slot)
                    );
                    let mut replacement =
                        super::super::cave_features::new_event(parent_slot, 6, position);
                    replacement.class = 3;
                    replacement.model = 0;
                    replacement.record[67] = 3;
                    replacement.set_life(1000);
                    arena.entities[usize::from(parent_slot)] = replacement;
                    assert_ne!(arena.handle(parent_slot).unwrap(), parent_handle);
                };
                if reuse_phase == 1 {
                    replace_parent(&mut arena, &mut terrain);
                }
                let group =
                    construct_ring_group(&mut arena, &mut terrain, &particles, flyer_slot).unwrap();
                assert!(group.complete());
                for ring in &group.rings {
                    assert_eq!(arena.creature_parent_binding(*ring), Some(parent_handle));
                }
                if reuse_phase == 2 {
                    replace_parent(&mut arena, &mut terrain);
                }
                let ring = group.rings[0];
                arena.entities[usize::from(ring.source_slot)].set_life(1);
                let mut runtime = source_runtime.clone();
                let RingStepOutcome::Spawned { creature } = step_ring_with_family(
                    &mut arena,
                    &mut runtime,
                    &mut terrain,
                    &particles,
                    ring.source_slot,
                )
                .unwrap() else {
                    panic!("selector {selector}, reuse phase {reuse_phase}: child not created");
                };
                assert_eq!(arena.creature_parent_binding(creature), Some(parent_handle));
                assert_eq!(
                    arena.creature_parent(creature),
                    (reuse_phase == 0).then_some(parent_handle)
                );
                if selector == 19 {
                    let state = arena
                        .objects
                        .authored_fireflies()
                        .iter()
                        .find(|state| state.source_entity_index == creature.source_slot)
                        .unwrap();
                    assert_eq!(state.parent_generation, parent_handle.generation);
                }
            }
        }
    }

    #[test]
    fn terminal_firefly_ring_reports_real_slot_exhaustion_without_fake_success() {
        let (mut arena, mut terrain, particles, flyer_slot) = ring_fixture(8, 19);
        let group = construct_ring_group(&mut arena, &mut terrain, &particles, flyer_slot).unwrap();
        assert!(group.complete());
        assert_eq!(arena.objects.free_slot_count(), 0);
        let ring_slot = group.rings[0].source_slot;
        arena.entities[usize::from(ring_slot)].set_life(1);

        let mut runtime = campaign_runtime_fixture();
        assert_eq!(
            step_ring_with_family(
                &mut arena,
                &mut runtime,
                &mut terrain,
                &particles,
                ring_slot,
            )
            .unwrap(),
            RingStepOutcome::NoCreatureSlot {
                member: SummonArmyMember::Firefly,
            }
        );
        assert_eq!(arena.objects.free_slot_count(), 0);
        assert!(
            !arena
                .objects
                .authored_class5()
                .iter()
                .any(|source| source.active && source.model == 19)
        );
        assert_eq!(arena.entities[usize::from(ring_slot)].life, 0);
    }
}
