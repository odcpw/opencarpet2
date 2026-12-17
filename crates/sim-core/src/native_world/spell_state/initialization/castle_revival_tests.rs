use super::*;
use crate::level_definition::PLAYER_LIFECYCLE_PROPERTIES;

fn fixture() -> (CampaignSpellState, WorldObjectState) {
    let inspection = NativeWorld::inspect_level2(crate::native_world::tests::level_two_fixture_path())
        .expect("qualified source player/arena package");
    let shared = CampaignSpellState::from_campaign_parts(
        inspection.entities(),
        inspection.players(),
        inspection.runtime(),
        SessionTerrain::from_inspection(&inspection).map_type(),
    )
    .unwrap();
    let economy = WorldObjectState::from_parts(
        SessionTerrain::from_inspection(&inspection),
        inspection.entities(),
        shared.player_entity.mana,
        shared.player_entity.model,
        0,
        shared.local_player.enabled_spell_holders[2],
        inspection.runtime().random_state,
    )
    .unwrap();
    (shared, economy)
}

fn revival_arena(economy: WorldObjectState) -> (crate::campaign::source_arena::SourceArena, SessionTerrain) {
    let inspection = NativeWorld::inspect_level2(crate::native_world::tests::level_two_fixture_path())
        .expect("qualified source player/arena package");
    (crate::campaign::source_arena::SourceArena::new(inspection.entities().to_vec().into_boxed_slice(), economy),
        SessionTerrain::from_inspection(&inspection))
}

fn dead_actor(shared: &mut CampaignSpellState) {
    let mut actor = shared.player_entity.clone();
    actor.set_player_death_state();
    actor.set_life(-1);
    actor.set_mana(-200);
    shared.sync_player_entity_from_authority(&actor);
}

#[test]
fn local_directional_feedback_preserves_lane_and_upkeep_semantics() {
    let (mut shared, _) = fixture();
    assert_eq!(shared.player_hit_effect_cooldown, 0);
    let baseline_hash = shared.reset_hash();
    let mut different = shared.clone();
    different.player_hit_effect_cooldown = 1;
    assert_ne!(baseline_hash, different.reset_hash());

    shared.set_player_hit_frame_time(0);
    shared.player_life_regen_cooldown = 0;
    let mut actor = shared.player_entity.clone();
    actor.record[58..60].copy_from_slice(&0_i16.to_le_bytes());
    assert!(shared.apply_directional_feedback(&mut actor, false, true, false));
    assert_eq!(actor.record[58..60], 100_i16.to_le_bytes());
    assert_eq!(shared.player_entity.record[58..60], actor.record[58..60]);
    assert_eq!(shared.local_player.hit_frame_time, 0);
    assert_eq!(shared.player_life_regen_cooldown, 0);
    assert_eq!(shared.player_hit_effect_cooldown, 0);

    assert!(shared.apply_directional_feedback(&mut actor, false, true, true));
    assert_eq!(shared.local_player.hit_frame_time, 4);
    assert_eq!(shared.player_life_regen_cooldown, 16);
    assert_eq!(shared.player_hit_effect_cooldown, 64);
    assert!(shared.step_local_player_unboosted_upkeep(0, false, None));
    assert_eq!(shared.player_life_regen_cooldown, 15);
    assert_eq!(shared.player_hit_effect_cooldown, 63);

    let mut stale = actor.clone();
    stale.index = stale.index.wrapping_add(1);
    assert!(!shared.apply_directional_feedback(&mut stale, true, false, false));
    assert_eq!(shared.player_hit_effect_cooldown, 63);
    dead_actor(&mut shared);
    assert!(!shared.step_local_player_unboosted_upkeep(0, false, None));
    assert_eq!(shared.player_hit_effect_cooldown, 63);
}

#[test]
fn queued_status_cleanup_preserves_the_current_free_spell_profile() {
    let (mut baseline, mut economy) = fixture();
    baseline
        .materialize_carried_spell_families(&mut economy, &[(6, 0), (11, 0)])
        .expect("ordinary carried status constructors");
    for free in [false, true] {
        for family in [6, 11] {
            let mut shared = baseline.clone();
            shared.free_spell_usage = free;
            let owner = shared.player_entity.index;
            let holder = shared.local_player.enabled_spell_holders[usize::from(family)];
            shared.pickup_mut(holder).unwrap().set_source_word_2c(3);
            if family == 6 {
                shared.shield = Some(ShieldState::new(0, holder, owner, 10_000, 100).unwrap());
                shared.apply_shield_cleanup();
            } else {
                shared.invisible = Some(InvisibleState::new(0, holder, owner, 10_000, 100).unwrap());
                shared.apply_invisible_cleanup();
            }
            let expected = shared.physical_spell_profile(family, 2, owner, None).unwrap();
            let current = shared.pickup(holder).unwrap();
            assert_eq!(current.level_gate, 2);
            assert_eq!(current.source_word_2c(), 0);
            assert_eq!(current.mana_regen, expected.mana_regen);
            assert_eq!(current.max_mana, expected.max_mana);
            assert_eq!(current.mana, expected.mana);
            if free {
                assert_eq!((current.mana_regen, current.mana), (0, 1));
            }
        }
    }
}

#[test]
fn castle_revival_restores_same_actor_and_rebuilds_holders_without_resetting_progress() {
    let (mut shared, mut economy) = fixture();
    // This raw reset package has no bound starting Fireball. Produce its
    // holder through the ordinary carry constructor before dropping it;
    // from_campaign_parts only imports existing source relations.
    shared
        .materialize_carried_spell_families(&mut economy, &[(0, 0)])
        .expect("ordinary starting Fireball holder is materialized");
    let old_holder = shared
        .pickup(shared.local_player.enabled_spell_holders[0])
        .expect("starting Fireball relation resolves to its constructed holder");
    let mut dropped = old_holder.clone();
    dropped.set_source_action(1);
    dropped.set_control_flags(dropped.control_flags & !1);
    dropped.set_life(217);
    shared.sync_released_holder(&dropped);
    for family in 0..PLAYER_SPELL_COUNT {
        shared.set_enabled_spell_holder_index(family, 0);
    }
    shared.set_enabled_spell_holder_index(0, 1);
    shared.set_enabled_spell_holder_index(3, 1);
    shared.local_player.persistent_spell_experience[0] = 12_000;
    shared.local_player.runtime_spell_experience[0] = 123;
    shared.local_player.family_selected_tiers[0] = 1;
    shared.local_player.runtime_spell_experience[3] = 400;
    shared.local_player.family_selected_tiers[3] = 2;
    shared.local_player.runtime_spell_experience[2] = 99;
    shared.local_player.left_spell_slot_raw = 0;
    shared.local_player.right_spell_slot_raw = 3;
    shared.local_player.left_subspell_index = 2;
    shared.local_player.right_subspell_index = 2;
    shared.local_player.record[345..347].copy_from_slice(&0x5a73_u16.to_le_bytes());
    let before = shared.local_player.clone();
    dead_actor(&mut shared);
    let dead = shared.player_entity.clone();
    let position = Position {
        x: 4352,
        y: 6272,
        z: -123,
    };
    let (mut arena, mut terrain) = revival_arena(economy);
    let holders = shared
        .revive_local_player_at_castle(&mut arena, &mut terrain, 0, position, false, PLAYER_LIFECYCLE_PROPERTIES)
        .unwrap();

    let actor = &shared.player_entity;
    assert_eq!(actor.index, dead.index);
    assert_eq!(actor.source_id, dead.source_id);
    assert_eq!(
        actor.position, position,
        "source uses Castle z without an offset"
    );
    assert_eq!(
        (actor.max_life, actor.life, actor.max_mana, actor.mana),
        (10_000, 10_000, 1_000, 1_000)
    );
    assert_eq!(actor.action, 0);
    assert_eq!(actor.control_flags, (dead.control_flags & !0x20) | 1);
    assert_eq!(actor.actual_speed, dead.actual_speed);
    assert_eq!(actor.entity_rng, dead.entity_rng);
    assert_eq!(actor.mana_regen, dead.mana_regen);
    assert_eq!(shared.player_mana, 1_000);
    assert_eq!(
        shared.pickup(dropped.index),
        Some(&dropped),
        "released holder stays in the world"
    );
    assert_eq!(
        holders.iter().map(|row| row.model).collect::<Vec<_>>(),
        [0, 3]
    );
    assert!(holders.iter().all(|row| row.index != dropped.index));
    for holder in &holders {
        assert_eq!(holder.position, position);
        assert_eq!(holder.source_spell_parent_entity_index(), dead.index);
        assert_eq!(holder.action, holder.model * 3);
        assert_eq!(holder.control_flags, 5);
        assert_eq!(holder.level_gate, 1);
        assert_eq!(
            shared.local_player.enabled_spell_holders[usize::from(holder.model)],
            holder.index
        );
    }
    let player = &shared.local_player;
    assert_eq!(
        player.persistent_spell_experience,
        before.persistent_spell_experience
    );
    assert_eq!(
        player.runtime_spell_experience,
        before.runtime_spell_experience
    );
    assert_eq!(
        (
            player.family_selected_tiers[0],
            player.family_selected_tiers[3]
        ),
        (1, 1)
    );
    assert_eq!(
        (
            player.spell_unlocked_levels[0],
            player.spell_unlocked_levels[3]
        ),
        (2, 1)
    );
    assert_eq!(
        (player.left_spell_slot_raw, player.right_spell_slot_raw),
        (0, 3)
    );
    assert_eq!(
        (player.left_subspell_index, player.right_subspell_index),
        (1, 1)
    );
    assert_eq!(player.spell_hand_eligibility, before.spell_hand_eligibility);
    assert_eq!(player.acquired_spell_flags, before.acquired_spell_flags);
    assert_eq!(player.spell_enabled_flags, before.spell_enabled_flags);
    assert_eq!(player.learned_spell_flags, before.learned_spell_flags);
    assert_eq!(player.banishment_state_0x006, before.banishment_state_0x006);
    assert_eq!(
        &player.record[345..347],
        &before.record[345..347],
        "word159 is not a compact record offset"
    );
    assert_eq!(&player.record[20..24], &[0; 4]);
    assert_eq!(&player.record[32..38], &[0; 6]);
    assert_eq!(
        player.type_str_164_auxiliary.unwrap().dword_0x16D_365,
        2_000
    );
    assert!(
        shared.pending_effects.is_empty(),
        "sub_6DB50(0,0) does not announce improvements"
    );
}

#[test]
fn castle_revival_exhaustion_keeps_earlier_holders_and_caps_only_ordinary_castle_xp() {
    let (mut shared, mut economy) = fixture();
    for family in 0..PLAYER_SPELL_COUNT {
        shared.set_enabled_spell_holder_index(family, 0);
    }
    for family in [0, 3, 25] {
        shared.set_enabled_spell_holder_index(family, 1);
    }
    shared.local_player.runtime_spell_experience[2] = 101;
    shared.local_player.persistent_spell_experience[2] = 42;
    let only_slot = *economy.slots.free_slots.last().unwrap();
    economy.slots.free_slots = vec![only_slot];
    dead_actor(&mut shared);
    let (mut arena, mut terrain) = revival_arena(economy);
    let holders = shared
        .revive_local_player_at_castle(
            &mut arena,
            &mut terrain,
            0,
            Position {
                x: 1024,
                y: 2048,
                z: 1024,
            },
            true,
            PLAYER_LIFECYCLE_PROPERTIES,
        )
        .unwrap();
    assert_eq!(holders.len(), 1);
    assert_eq!((holders[0].model, holders[0].index), (0, only_slot));
    assert_eq!(shared.local_player.enabled_spell_holders[0], only_slot);
    assert_eq!(shared.local_player.enabled_spell_holders[3], 0);
    assert_eq!(shared.local_player.enabled_spell_holders[25], 0);
    assert_eq!(arena.objects.free_slot_count(), 0);
    assert_eq!(shared.local_player.runtime_spell_experience[2], 7);
    assert_eq!(shared.local_player.persistent_spell_experience[2], 42);
    assert_eq!(shared.local_player.spell_unlocked_levels[2], 1);
}

#[test]
fn castle_revival_rejects_invalid_local_actor_before_mutating_inventory_or_arena() {
    // Source5C950 has no life gate: input cases1/3/15 can reinitialize
    // a living human. These are the actual invalid local-owner contracts,
    // distinct from the AI/death entry and the null/new-actor factory.
    for invalid in ["inactive", "ai", "identity", "missing-player"] {
        let (mut shared, economy) = fixture();
        match invalid {
            "inactive" => {
                shared.player_entity.active = false;
                shared.player_entity.record[2] = 0;
            }
            "ai" => shared.local_player.is_ai = true,
            "identity" => {
                shared.local_player.entity_index = shared.player_entity.index.wrapping_add(1);
            }
            "missing-player" => {
                let owner = shared.player_entity.index;
                shared.players = shared.players.iter()
                    .filter(|player| player.entity_index != owner)
                    .cloned()
                    .collect::<Vec<_>>()
                    .into_boxed_slice();
            }
            _ => unreachable!(),
        }
        let before_shared = shared.clone();
        let actor = shared.player_entity.clone();
        let player = shared.local_player.clone();
        let rng = economy.global_rng;
        let slots = economy.slots.free_slots.clone();
        let (mut arena, mut terrain) = revival_arena(economy);
        let before_arena = arena.clone();
        let before_terrain = terrain.clone();
        assert!(
            shared
                .revive_local_player_at_castle(&mut arena, &mut terrain, 0, actor.position, true, PLAYER_LIFECYCLE_PROPERTIES)
                .is_err(),
            "invalid local revival admission: {invalid}"
        );
        assert_eq!(shared.player_entity, actor, "actor: {invalid}");
        assert_eq!(shared.local_player, player, "player: {invalid}");
        assert_eq!(arena.objects.global_rng, rng, "RNG: {invalid}");
        assert_eq!(arena.objects.slots.free_slots, slots, "allocator: {invalid}");
        assert_eq!(shared, before_shared, "all shared spell state: {invalid}");
        assert_eq!(arena, before_arena, "all arena state: {invalid}");
        assert_eq!(terrain, before_terrain, "all terrain state: {invalid}");
    }
}

#[test]
fn castle_revival_admits_a_living_human_and_preserves_same_actor_progress() {
    let (mut shared, mut economy) = fixture();
    shared
        .materialize_carried_spell_families(&mut economy, &[(0, 0)])
        .unwrap();
    let mut actor = shared.player_entity.clone();
    assert_eq!((actor.class, actor.model), (3, 0));
    actor.set_life(1); // Positive life is legal for source input15, not death-only.
    shared.sync_player_entity_from_authority(&actor);
    shared.local_player.persistent_spell_experience[0] = 12_000;
    shared.local_player.runtime_spell_experience[0] = 123;
    shared.local_player.family_selected_tiers[0] = 1;
    let before = shared.local_player.clone();
    let old_holder = shared
        .pickup(before.enabled_spell_holders[0])
        .unwrap()
        .clone();
    let expected_families = before
        .enabled_spell_holders
        .iter()
        .enumerate()
        .filter_map(|(family, holder)| (*holder != 0).then_some(family as u8))
        .collect::<Vec<_>>();
    let (mut arena, mut terrain) = revival_arena(economy);
    let actor_handle = arena.handle(actor.index).unwrap();
    let holders = shared
        .revive_local_player_at_castle(&mut arena, &mut terrain, 0, actor.position, true, PLAYER_LIFECYCLE_PROPERTIES)
        .unwrap();
    let current = shared.player_entity();
    assert_eq!(
        (current.index, current.source_id, current.entity_rng),
        (actor.index, actor.source_id, actor.entity_rng)
    );
    assert_eq!(arena.handle(actor.index), Some(actor_handle));
    assert_eq!(
        (
            current.class,
            current.model,
            current.action,
            current.position
        ),
        (3, 0, 0, actor.position)
    );
    assert_eq!(
        (
            current.max_life,
            current.life,
            current.max_mana,
            current.mana
        ),
        (10_000, 10_000, 1_000, 1_000)
    );
    assert_eq!(
        holders.iter().map(|row| row.model).collect::<Vec<_>>(),
        expected_families
    );
    let fireball = holders.iter().find(|row| row.model == 0).unwrap();
    assert_ne!(fireball.index, old_holder.index);
    assert_eq!(fireball.source_spell_parent_entity_index(), actor.index);
    assert_eq!(fireball.level_gate, 1);
    assert_eq!(shared.pickup(old_holder.index), Some(&old_holder));
    let owner = shared.local_player();
    assert_eq!(owner.enabled_spell_holders[0], fireball.index);
    assert_eq!(
        owner.persistent_spell_experience,
        before.persistent_spell_experience
    );
    let mut expected_runtime = before.runtime_spell_experience;
    expected_runtime[2] = expected_runtime[2].min(7);
    assert_eq!(owner.runtime_spell_experience, expected_runtime);
    assert_eq!(
        (
            owner.spell_unlocked_levels[0],
            owner.family_selected_tiers[0]
        ),
        (2, 1)
    );
    assert_eq!(owner.banishment_state_0x006, before.banishment_state_0x006);
    assert_eq!(owner.spell_enabled_flags, before.spell_enabled_flags);
    assert_eq!(owner.acquired_spell_flags, before.acquired_spell_flags);
    assert!(
        shared.pending_effects.is_empty(),
        "source6DB50(0,0) is quiet"
    );
}
