use super::*;

#[test]
fn arena_reward_classifies_current_typed_carriers_before_raw_shadows() {
    let mut simulation = crate::native_world::tests::level_two_campaign_session();
    let live = &mut simulation.session.state.live;
    let owner = live.core.state.entity_index;
    let slot = live.arena.allocate_source_slot_with_terrain(&mut live.terrain).unwrap();
    live.arena.objects.initialize_authored_model39(slot, owner, live.core.state.position)
        .expect("actual ordinary sphere constructor");
    // Deliberate negative discriminator, not a natural alias producer:
    // the raw header falsely looks human while the real carrier is39.
    let raw = &mut live.arena.entities[usize::from(slot)];
    raw.class = 3;
    raw.model = 0;
    raw.record[67] = 3;
    raw.record[68] = 0;
    let before = live.shared_spells.players.clone();
    live.shared_spells.award_source_spell_experience(&mut live.arena, slot, 0, 1).unwrap();
    assert_eq!(live.shared_spells.players, before, "typed sphere is not a human reward owner");

    let index = live.shared_spells.players.iter().position(|row| row.entity_index == owner).unwrap();
    assert!(live.shared_spells.players[index].set_enabled_spell_holder_index(2, slot));
    let before = live.shared_spells.players.clone();
    let packet = live.arena.entities[usize::from(slot)].clone();
    let error = live.shared_spells.award_source_spell_experience(
        &mut live.arena, owner, CASTLE_SPELL_FAMILY, 1,
    ).unwrap_err();
    assert!(error.contains("unsupported current typed carrier"), "{error}");
    assert_eq!(live.shared_spells.players, before);
    assert_eq!(live.arena.entities[usize::from(slot)], packet);
}

#[test]
fn source_rewards_use_current_human_cap_context_and_map_announcement_gate() {
    let inspection = NativeWorld::inspect_level2(crate::native_world::tests::level_two_fixture_path())
        .expect("qualified source player records");
    for map_type in [MapType::Day, MapType::Cave] {
        // Declared progression-boundary controls. The ordinary jar check
        // owns production and scheduled reward calls, without these edits.
        let mut shared = CampaignSpellState::from_campaign_parts(
            inspection.entities(),
            inspection.players(),
            inspection.runtime(),
            map_type,
        ).unwrap();
        let player = shared.local_player.entity_index;
        let owner_index = shared.players.iter().position(|row| row.entity_index == player).unwrap();
        let mut owner = shared.players[owner_index].clone();
        owner.runtime_spell_experience[2] = 11;
        owner.record[172..176].copy_from_slice(&11_i32.to_le_bytes());
        owner.runtime_spell_experience[25] = 0;
        owner.record[264..268].copy_from_slice(&0_i32.to_le_bytes());
        owner.persistent_spell_experience[25] = SPELL_TIER_THRESHOLDS[25][1] - 1;
        owner.record[160..164].copy_from_slice(&owner.persistent_spell_experience[25].to_le_bytes());
        owner.spell_unlocked_levels[25] = 0;
        owner.record[527] = 0;
        owner.spell_enabled_flags[25] = 1;
        owner.record[475] = 1;
        shared.players[owner_index] = owner.clone();
        shared.local_player = owner.clone();
        shared.spell_experience = owner.runtime_spell_experience;
        shared.persistent_spell_experience = owner.persistent_spell_experience;
        shared.spell_levels = owner.spell_unlocked_levels;
        let before = shared.pickup_events.len();
        shared.award_spell_experience(player, 25, 1);
        let owner = &shared.players[owner_index];
        assert_eq!(owner.runtime_spell_experience[25], 1);
        assert_eq!(owner.spell_unlocked_levels[25], 1);
        assert_eq!(owner.runtime_spell_experience[2], 7);
        assert_eq!(&owner.record[172..176], &7_i32.to_le_bytes());
        assert_eq!(shared.spell_experience[2], 7, "same cap in local projection");
        let announced = shared.pickup_events[before..].iter().any(|event|
            matches!(event, SpellEvent::AbilityImproved { source_family: 25, tier: 1 }));
        assert_eq!(announced, map_type == MapType::Cave);

        // The internal revival call retains its explicit uncapped context.
        shared.players[owner_index].runtime_spell_experience[2] = 11;
        shared.players[owner_index].record[172..176].copy_from_slice(&11_i32.to_le_bytes());
        shared.update_spell_experience(player, 0, 0, false, false);
        assert_eq!(shared.players[owner_index].runtime_spell_experience[2], 11);

        let before = shared.players[owner_index].clone();
        let header = shared.player_entities.iter_mut().find(|row| row.index == player).unwrap();
        header.model = 1;
        header.record[68] = 1;
        shared.award_spell_experience(player, 0, 3);
        shared.award_spell_experience(0, 0, 3);
        assert_eq!(shared.players[owner_index], before, "sub6D8B0 requires non-null class3/model0");
    }
}

#[test]
fn scroll_recomputes_disabled_rows_without_awarding_them_or_announcing_unowned_spells() {
    let inspection = NativeWorld::inspect_level2(crate::native_world::tests::level_two_fixture_path())
        .expect("qualified source player records");
    let baseline = CampaignSpellState::from_campaign_parts(
        inspection.entities(),
        inspection.players(),
        inspection.runtime(),
        SessionTerrain::from_inspection(&inspection).map_type(),
    )
    .unwrap();
    for is_cave in [false, true] {
        let mut shared = baseline.clone();
        let player = shared.player_entity.clone();
        let owner_index = shared
            .players
            .iter()
            .position(|row| row.entity_index == player.index)
            .unwrap();
        let mut owner = shared.players[owner_index].clone();
        // Declared reward-consumer boundary controls, not an ordinary
        // scroll acquisition. The connected item check owns that path.
        owner.enabled_spell_holders.fill(0);
        owner.spell_enabled_flags.fill(0);
        owner.persistent_spell_experience.fill(0);
        owner.runtime_spell_experience.fill(0);
        owner.spell_unlocked_levels.fill(0);
        owner.family_selected_tiers.fill(2);
        owner.enabled_spell_holders[0] = 1;
        owner.runtime_spell_experience[0] = 396;
        owner.runtime_spell_experience[2] = 11;
        owner.persistent_spell_experience[5] = 400;
        owner.persistent_spell_experience[7] = 1_000;
        owner.spell_enabled_flags[7] = 1;
        owner.persistent_spell_experience[25] = 400;
        owner.enabled_spell_holders[25] = 1;
        for family in 0..PLAYER_SPELL_COUNT {
            owner.record[60 + family * 4..64 + family * 4]
                .copy_from_slice(&owner.persistent_spell_experience[family].to_le_bytes());
            owner.record[164 + family * 4..168 + family * 4]
                .copy_from_slice(&owner.runtime_spell_experience[family].to_le_bytes());
            owner.record[268 + family * 2..270 + family * 2]
                .copy_from_slice(&owner.enabled_spell_holders[family].to_le_bytes());
            owner.record[450 + family] = owner.spell_enabled_flags[family];
            owner.record[502 + family] = 0;
            owner.record[528 + family] = 2;
        }
        shared.persistent_spell_experience = owner.persistent_spell_experience;
        shared.spell_experience = owner.runtime_spell_experience;
        shared.spell_levels = owner.spell_unlocked_levels;
        shared.local_player = owner.clone();
        shared.players[owner_index] = owner;
        let first_flight = shared.events.len();
        let first_pickup = shared.pickup_events.len();
        assert!(shared.collect_experience_scroll(
            1,
            4,
            player.position,
            shared.local_player.player_color_index(),
            player.index,
            player.position,
            player.life,
            inspection.entities(),
            is_cave,
        ));
        let owner = &shared.players[owner_index];
        assert_eq!(owner.runtime_spell_experience[0], 400);
        assert_eq!(
            owner.runtime_spell_experience[2], 7,
            "normal Castle cap also visits disabled Castle"
        );
        assert_eq!(owner.runtime_spell_experience[5], 0);
        assert_eq!(owner.runtime_spell_experience[7], 0);
        assert_eq!(owner.runtime_spell_experience[25], 4);
        for family in [0, 5, 7, 25] {
            assert_eq!(owner.spell_unlocked_levels[family], 1);
            assert_eq!(owner.family_selected_tiers[family], 1);
            assert_eq!(owner.record[502 + family], 1);
            assert_eq!(owner.record[528 + family], 1);
        }
        assert_eq!(owner.spell_unlocked_levels[2], 0);
        assert_eq!(owner.family_selected_tiers[2], 0);
        assert_eq!(&shared.local_player, owner);
        let improved = shared.pickup_events[first_pickup..]
            .iter()
            .filter_map(|event| match event {
                SpellEvent::AbilityImproved {
                    source_family,
                    tier,
                } => Some((*source_family, *tier)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut expected = vec![(0, 1), (7, 1)];
        if is_cave {
            expected.push((25, 1));
        }
        assert_eq!(
            improved, expected,
            "ownership/Cave gate announcements, never tier recomputation"
        );
        let sounds = shared.events[first_flight..]
            .iter()
            .filter_map(|event| match event {
                FlightEvent::PrepareSound { entity_index, player_index, sound_id, .. } =>
                    Some((*entity_index, *player_index, *sound_id)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            sounds,
            if is_cave {
                vec![(0, -1, 63), (0, -1, 61), (0, -1, 61), (0, -1, 61)]
            } else {
                vec![(0, -1, 63), (0, -1, 61), (0, -1, 61)]
            }
        );
    }
}
