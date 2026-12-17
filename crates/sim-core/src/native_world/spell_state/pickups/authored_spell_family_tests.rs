use super::*;

#[test]
fn revealed_way_morph_pickup_uses_recycled_slot_93_on_its_first_visit() {
    use crate::campaign::{CampaignSession, spec::CampaignSelection, test_fixtures};

    let mut campaign = CampaignSession::open(
        test_fixtures::installed_ordinary_package(3),
        CampaignSelection::LEVEL3,
    )
    .unwrap();
    let sim = campaign.simulation_mut();
    let live = &mut sim.session.state.live;
    let slot = 93;
    assert_eq!(
        (live.arena.entities[93].class, live.arena.entities[93].model),
        (5, 9)
    );
    crate::world::terrain::cave_features::reclaim(&mut live.arena, &mut live.terrain, slot);

    // Reproduce a retired spell projection at the address the group will reuse.
    let shield = *live
        .mission
        .authored_features()
        .iter()
        .find(|r| r.index == 135)
        .unwrap();
    let old = live
        .shared_spells
        .materialize_authored_spell_pickup(
            &mut live.arena,
            shield,
            &live.terrain,
            &sim.session.definition.presentation.particles,
        )
        .unwrap()
        .unwrap();
    assert_eq!(old, slot);
    live.arena.retire_hidden_spell_source(slot);
    live.arena.reclaim_inactive_slots_at_source_boundary();
    live.shared_spells
        .sync_pickup_from_authority(&live.arena.entities[93]);
    let retired = live.shared_spells.pickup(slot).unwrap().clone();
    assert_eq!(retired.class, 0);
    let old_generation = live.arena.slot_generation(slot);
    crate::world::terrain::cave_features::reclaim(&mut live.arena, &mut live.terrain, 92);

    // Group 4 allocates its switch first and the Morph jar second.
    sim.consume_authored_group(0, 132, 4).unwrap();
    assert_eq!(
        sim.shared_spells().authored_pickup_slots().get(&157),
        Some(&slot)
    );
    assert_ne!(sim.source_arena().slot_generation(slot), old_generation);
    let jar = *sim
        .world_objects()
        .spell_pickups()
        .iter()
        .find(|row| row.active && row.source_entity_index == slot)
        .unwrap();
    assert_eq!((jar.family, jar.action), (4, 13));
    let player = sim.shared_spells().local_player().entity_index;
    sim.set_entity_position(player, jar.position).unwrap();
    let mut first_visit = sim.clone();
    // Old world saves retained the tombstone before the newly appended jar.
    first_visit
        .session
        .state
        .live
        .shared_spells
        .dynamic_pickups
        .insert(0, retired);
    assert!(first_visit.step_dynamic_spell_pickup(0, slot, player, jar.position, &[0]));
    for event in first_visit.dispatch_events() {
        if let Mc2DispatchEvent::Error { message, .. } = event {
            panic!("{message}");
        }
    }
    let packet = &sim.source_arena().entities[93];
    assert_eq!((packet.class, packet.model, packet.action), (15, 4, 13));
    // An older save can also retain the previous holder's raw action until
    // the first visit. The current jar must still receive its pickup callback.
    sim.session.state.live.arena.entities[93].set_source_action(12);
    for _ in 0..4 {
        campaign.step(crate::PlayerCommand::default(), 0);
        for event in campaign.events() {
            if let Mc2DispatchEvent::Error { message, .. } = event {
                panic!("{message}");
            }
        }
        if campaign
            .simulation()
            .shared_spells()
            .local_player()
            .enabled_spell_holders[4]
            == slot
        {
            break;
        }
    }
    let sim = campaign.simulation();
    assert_eq!(
        sim.shared_spells().local_player().enabled_spell_holders[4],
        slot
    );
    let holder = &sim.source_arena().entities[93];
    assert_eq!((holder.class, holder.model, holder.action), (15, 4, 12));
    assert_eq!(
        sim.shared_spells().pickup(slot).unwrap().record_bytes(),
        holder.record_bytes()
    );

    // A dynamic effect may next own the address while the raw and shared
    // spell packets still describe the acquired holder.
    let sim = campaign.simulation_mut();
    let live = &mut sim.session.state.live;
    live.arena.retire_hidden_spell_source(slot);
    live.arena.reclaim_inactive_slots_at_source_boundary();
    assert_eq!(
        live.arena.allocate_speed_trail(jar.position, player),
        Some(slot)
    );
    campaign.step(crate::PlayerCommand::default(), 0);
    assert!(campaign.events().iter().any(|event| matches!(
        event,
        Mc2DispatchEvent::DynamicArena {
            source_slot: 93,
            kind: ArenaObjectKind::SpeedTrail,
            ..
        }
    )));
    assert!(campaign.events().iter().all(|event| !matches!(
        event,
        Mc2DispatchEvent::Error { .. }
            | Mc2DispatchEvent::SpellAcquisition {
                source_slot: 93,
                ..
            }
    )));
}

#[test]
fn reclaimed_pickup_reuse_reads_current_family_and_source_fields() {
    let inspection = NativeWorld::inspect_level2(crate::native_world::tests::level_two_fixture_path())
        .expect("qualified source player/arena package");
    let terrain = SessionTerrain::from_inspection(&inspection);
    let mut shared = CampaignSpellState::from_campaign_parts(
        inspection.entities(), inspection.players(), inspection.runtime(), terrain.map_type(),
    ).unwrap();
    let mut economy = WorldObjectState::from_parts(
        terrain.clone(), inspection.entities(), shared.player_entity.mana,
        shared.player_entity.model, 0, shared.local_player.enabled_spell_holders[2],
        inspection.runtime().random_state,
    ).unwrap();
    let particles = vec![ParticleParameter {
        base_tmap: 0, word_2: 0, word_4: 0, speed: 0, rotation_speed: 0,
        byte_10: 0, byte_11: 0, render_mode: 20, byte_13: 0,
    }; 78];
    let feature = |index, family| AuthoredFeature {
        index, kind: 15, subtype: family, tile_x: 8, tile_y: 9,
        activation_group: 0, word_10: 0, stage_tag: 1,
        parameter_1: 0, parameter_2: 0, parameter_3: 0,
    };
    let player = shared.player_entity.index;
    let away = Position { x: 40_000, y: 40_000, z: 2_048 };
    let old = shared.materialize_authored_spell_pickup(
        &mut economy, feature(50_001, 8), &terrain, &particles,
    ).unwrap().unwrap();
    let old_generation = economy.slot_generation(old);
    let other = shared.materialize_authored_spell_pickup(
        &mut economy, feature(50_002, 7), &terrain, &particles,
    ).unwrap().unwrap();
    assert_ne!(old, other);
    shared.step_spell_replacement_acquisition_with_economy(
        &mut economy, other, 7, player, away, &terrain,
    ).unwrap();
    let other_row = shared.pickup(other).unwrap().clone();
    let other_state = *shared.persistent_acquisition_states().get(&other).unwrap();

    // One declared near-expiry source boundary; the real callback hides
    // the old row, then source reclaim and NewEvent own address reuse.
    shared.pickup_mut(old).unwrap().set_life(1);
    shared.step_spell_replacement_acquisition_with_economy(
        &mut economy, old, 8, player, away, &terrain,
    ).unwrap();
    assert!(shared.pickup(old).unwrap().drawing_disabled());
    assert_eq!(shared.persistent_acquisition_states().get(&old).unwrap().family, 8);
    economy.retire_hidden_spell_source(old);
    economy.reclaim_inactive_slots_at_source_boundary();
    let before_family8 = *shared.acquisitions.iter().find(|state| state.family == 8).unwrap();
    let reused = shared.materialize_authored_spell_pickup(
        &mut economy, feature(50_003, 3), &terrain, &particles,
    ).unwrap().unwrap();
    assert_eq!(reused, old);
    assert_ne!(economy.slot_generation(reused), old_generation);
    assert_eq!(*shared.acquisitions.iter().find(|state| state.family == 8).unwrap(), before_family8,
        "a current family3 source cannot overwrite a family8 mirror at the reused address");
    shared.step_spell_replacement_acquisition_with_economy(
        &mut economy, reused, 3, player, away, &terrain,
    ).unwrap();
    assert_eq!(shared.persistent_acquisition_states().get(&reused).unwrap().family, 3);
    assert_eq!((shared.pickup(other).unwrap(), shared.persistent_acquisition_states().get(&other).unwrap()),
        (&other_row, &other_state), "the other current holder keeps its own lifecycle");

    // Repeat at the same address with the same family, but make the old
    // row's source word distinct: the new callback must read NewEvent's
    // current profile rather than inherit even a same-family cache.
    {
        let row = shared.pickup_mut(reused).unwrap();
        row.record[52..54].copy_from_slice(&0x1234_u16.to_le_bytes());
        row.set_life(1);
    }
    shared.step_spell_replacement_acquisition_with_economy(
        &mut economy, reused, 3, player, away, &terrain,
    ).unwrap();
    assert_eq!(shared.persistent_acquisition_states().get(&reused).unwrap().word_0x30, 0x1234);
    assert!(shared.pickup(reused).unwrap().drawing_disabled());
    let previous_generation = economy.slot_generation(reused);
    economy.retire_hidden_spell_source(reused);
    economy.reclaim_inactive_slots_at_source_boundary();
    let same_family = shared.materialize_authored_spell_pickup(
        &mut economy, feature(50_003, 3), &terrain, &particles,
    ).unwrap().unwrap();
    assert_eq!(same_family, reused);
    assert_ne!(economy.slot_generation(same_family), previous_generation);
    let fresh = shared.pickup(same_family).unwrap();
    let expected_word = fresh.source_spell_word_30();
    assert_ne!(expected_word, 0x1234);
    shared.step_spell_replacement_acquisition_with_economy(
        &mut economy, same_family, 3, player, away, &terrain,
    ).unwrap();
    assert_eq!(shared.persistent_acquisition_states().get(&same_family).unwrap().word_0x30, expected_word);
    assert_eq!((shared.pickup(other).unwrap(), shared.persistent_acquisition_states().get(&other).unwrap()),
        (&other_row, &other_state));
    shared.step_spell_replacement_acquisition_with_economy(
        &mut economy, other, 7, player, away, &terrain,
    ).unwrap();
    assert_eq!(shared.persistent_acquisition_states().get(&other).unwrap().family, 7,
        "the independent current holder still receives its own source callback");
}

#[test]
fn authored_starting_army_mine_and_alliance_rows_use_source_constructors_and_acquisition() {
    let inspection = NativeWorld::inspect_level2(crate::native_world::tests::level_two_fixture_path())
        .expect("qualified source player/arena package");
    let mut shared = CampaignSpellState::from_campaign_parts(
        inspection.entities(),
        inspection.players(),
        inspection.runtime(),
        SessionTerrain::from_inspection(&inspection).map_type(),
    )
    .unwrap();
    let terrain = SessionTerrain::from_inspection(&inspection);
    let mut economy = WorldObjectState::from_parts(
        terrain.clone(),
        inspection.entities(),
        shared.player_entity.mana,
        shared.player_entity.model,
        0,
        shared.local_player.enabled_spell_holders[2],
        inspection.runtime().random_state,
    )
    .unwrap();
    let particle = ParticleParameter {
        base_tmap: 0,
        word_2: 0,
        word_4: 0,
        speed: 0,
        rotation_speed: 0,
        byte_10: 0,
        byte_11: 0,
        render_mode: 20,
        byte_13: 0,
    };
    let particles = vec![particle; 78];

    for family in [0_u8, 1, 19, 23, 24] {
        let authored_index = 50_000 + u16::from(family);
        let feature = crate::mission_content::authored_feature::AuthoredFeature {
            index: authored_index,
            kind: 15,
            subtype: i16::from(family),
            tile_x: 8,
            tile_y: 9,
            activation_group: 0,
            word_10: 0,
            stage_tag: 1,
            parameter_1: 0,
            parameter_2: 0,
            parameter_3: 0,
        };
        if family == 0 {
            let before_shared = shared.clone();
            let before_economy = economy.clone();
            let invalid = AuthoredFeature {
                subtype: 26,
                ..feature
            };
            assert!(
                shared
                    .materialize_authored_spell_pickup(
                        &mut economy,
                        invalid,
                        &terrain,
                        &particles,
                    )
                    .is_err()
            );
            assert_eq!(shared, before_shared);
            assert_eq!(economy, before_economy);
        }
        let slot = shared
            .materialize_authored_spell_pickup(&mut economy, feature, &terrain, &particles)
            .unwrap()
            .expect("authored source slot allocated");
        let profile = spell_tier_profile(family, 0)
            .expect("typed family has its source SetSpell profile");
        let pickup = shared
            .pickup(slot)
            .expect("ordinary source constructor published the pickup row");
        assert_eq!(
            (pickup.class, pickup.model, pickup.action),
            (15, family, family * 3 + 1)
        );
        assert_eq!(pickup.subspell_index, profile.subspell_index);
        assert_eq!(pickup.activation_value, profile.word_0x30);
        assert_eq!(
            pickup.control_flags, 4,
            "AddSpellXX clears bit 8 and AddEventToMap sets map membership bit 4"
        );
        assert!(
            !pickup.drawing_disabled(),
            "an ordinary pickup remains visible until acquisition"
        );
        assert_eq!(
            (pickup.mana, pickup.max_mana, pickup.mana_regen),
            (profile.mana, profile.max_mana, profile.mana_regen)
        );
        let acquisition = shared
            .acquisitions
            .iter()
            .find(|state| state.family == family)
            .expect("ordinary source pickup registered its acquisition state");
        assert_eq!(acquisition.source_slot, slot);
        assert_eq!(acquisition.source_action, family * 3 + 1);
        assert_eq!(acquisition.subspell_index, profile.subspell_index);
        let replacement = economy
            .allocate_spell_replacement(family, slot, pickup.position)
            .expect("AddSpellXX persistent replacement uses the ordinary allocator");
        shared
            .materialize_spell_replacement_pickup(replacement)
            .expect("the real family constructor supplies its retained prototype");
        let replacement_row = shared.pickup(replacement.source_entity_index).unwrap();
        assert_eq!(replacement_row.action, family * 3 + 2);
        assert_eq!(replacement_row.control_flags, 4);
        assert!(
            !replacement_row.drawing_disabled(),
            "the replacement remains collectible"
        );
        if family == 0 {
            // Controlled missing-inventory setup. Collection still runs
            // the real source collision and acquisition transition.
            shared.set_enabled_spell_holder_index(0, 0);
            let state = shared
                .acquisitions
                .iter_mut()
                .find(|state| state.family == 0)
                .unwrap();
            state.holder_relation = 0;
            let position = shared.pickup(slot).unwrap().position;
            let pickup = shared.pickup_mut(slot).unwrap();
            pickup.phase = 1;
            pickup.record[66] = 1;
            assert!(
                shared
                    .step_spell_acquisition_with_economy(
                        &mut economy,
                        0,
                        shared.player_entity.index,
                        position,
                        &terrain,
                    )
                    .unwrap()
                    .is_none()
            );
            assert_eq!(shared.local_player.enabled_spell_holders[0], 0);
            let pickup = shared.pickup_mut(slot).unwrap();
            pickup.phase = 0;
            pickup.record[66] = 0;
            shared
                .step_spell_acquisition_with_economy(
                    &mut economy,
                    0,
                    shared.player_entity.index,
                    position,
                    &terrain,
                )
                .unwrap()
                .expect("visible source Fireball is acquired through its ordinary callback");
            assert_eq!(shared.local_player.enabled_spell_holders[0], slot);
            assert_eq!(shared.pickup(slot).unwrap().action, 0);
            let phase = shared.pickup(slot).unwrap().phase;
            shared
                .finish_dynamic_starting_spell_holder(&mut economy, slot)
                .unwrap();
            assert_eq!(shared.pickup(slot).unwrap().phase, phase.wrapping_add(1));
            assert_eq!(
                economy
                    .spell_pickups
                    .iter()
                    .find(|row| row.source_entity_index == slot)
                    .unwrap()
                    .phase,
                phase.wrapping_add(1)
            );
            let before = shared.clone();
            let mut retired = economy.clone();
            retired
                .spell_pickups
                .iter_mut()
                .find(|row| row.source_entity_index == slot)
                .unwrap()
                .active = false;
            assert!(
                shared
                    .finish_dynamic_starting_spell_holder(&mut retired, slot)
                    .is_err()
            );
            assert_eq!(
                shared, before,
                "a retired typed carrier cannot mutate the shared holder"
            );
        }
    }
}
