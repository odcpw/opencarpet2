use super::*;
use crate::campaign::{CampaignSession, spec::CampaignSelection};

#[test]
fn real_jaleen_secret_constructor_suppression_and_exhaustion_do_not_announce() {
    let package = std::env::var_os("MC_JALEEN_PACKAGE").map_or_else(|| {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/archer-20261105-integration/level12-owner-current/level12")
    }, std::path::PathBuf::from);
    let baseline = CampaignSession::open(&package, CampaignSelection::ordinary(12).unwrap()).unwrap();
    for suppressed in [true, false] {
        let mut candidate = baseline.clone();
        let simulation = candidate.simulation_mut();
        // Declared source setting/allocation failure controls. The
        // announcement flag/count and phase are never written here.
        if suppressed {
            simulation.session.state.live.arena.activation_settings.secret_entry_suppressed = true;
        } else {
            // A group publication reclaims hidden rows before rebuilding
            // NewEvent's arena. Drain that real source boundary first;
            // clearing only its old free stack is not exhaustion.
            assert!(!simulation.mission().authored_features().iter()
                .any(|row| row.kind != 0 && row.activation_group == i16::MAX));
            simulation.activate_authored_group_prerequisite_for_test(i16::MAX as u16).unwrap();
            simulation.fixture_world_objects_mut().exhaust_new_event_capacity_for_test();
            let mut allocation_probe = simulation.session.state.live.arena.objects.clone();
            assert_eq!(allocation_probe.allocate_slot(), None,
                "declared exhaustion must remove ordinary AND replaceable NewEvent candidates");
        }
        let before = (simulation.secret_announcement(), simulation.runtime().objective_presentation_phase);
        let _ = simulation.activate_authored_group_prerequisite_for_test(44);
        assert!(!simulation.world_objects().authored_switch_producers().iter()
            .any(|row| row.active && row.authored_index == 755 && row.model == 31),
            "real model31 was admitted: suppression={suppressed}, rows={:?}",
            simulation.world_objects().authored_switch_producers().iter()
                .filter(|row| row.authored_index == 755).collect::<Vec<_>>());
        assert_eq!((simulation.secret_announcement(), simulation.runtime().objective_presentation_phase), before,
            "failed actual model31 construction cannot publish phase1 or flag1; suppression={suppressed}");
        assert_eq!(simulation.secret_announcement().text_record(), None);
    }
}

fn arena() -> crate::campaign::source_arena::SourceArena {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
    let session = CampaignSession::open(path, CampaignSelection::LEVEL2).unwrap();
    session.simulation().source_arena().clone()
}

#[test]
fn smoke14_constructor_advances_global_rng_before_allocation() {
    let mut economy = arena().objects;
    economy.global_rng = 0x1234_5678;
    let expected_rng = next_rng32(economy.global_rng);
    let mut exhausted = economy.clone();
    exhausted.exhaust_new_event_capacity_for_test();
    let count = exhausted.model13_spawned_children.len();
    assert_eq!(
        exhausted.allocate_model13_spawned_child(0, 0, Position::default(), 0),
        None
    );
    assert_eq!(exhausted.global_rng, expected_rng);
    assert_eq!(exhausted.model13_spawned_children.len(), count);

    let slot = economy
        .allocate_model13_spawned_child(0, 0, Position::default(), 0)
        .expect("ordinary SetParticleSmoke3C has a free source slot");
    let row = economy
        .model13_spawned_children
        .iter()
        .find(|child| child.source_entity_index == slot)
        .unwrap();
    assert_eq!(economy.global_rng, expected_rng);
    assert_eq!(row.parent_entity_id, slot);
    assert_eq!(row.max_life, (expected_rng % 33 + 28) as i16);

    let emitter_slot = 77;
    let emitted = economy
        .allocate_model13_spawned_child(emitter_slot, 123, Position::default(), 512)
        .expect("eruption emits another smoke14 child");
    let row = economy
        .model13_spawned_children
        .iter()
        .find(|child| child.source_entity_index == emitted)
        .unwrap();
    assert_eq!(row.parent_entity_id, 123);
    assert_eq!(row.yaw, 512);
}

#[test]
fn firefly_parent_and_countdown_change_reset_state() {
    let campaign = CampaignSession::open(
        crate::campaign::test_fixtures::installed_ordinary_package(4),
        CampaignSelection::ordinary(4).unwrap(),
    )
    .expect("installed Spider Cave with imported Fireflies");
    let mut arena = campaign.simulation().source_arena().clone();
    let state = *arena
        .objects
        .authored_fireflies
        .first()
        .expect("actual Level 4 reset adopts Fireflies into their typed owner");
    let original = arena.objects.reset_hash();
    arena.objects.authored_fireflies[0].parent_entity_index =
        state.parent_entity_index.wrapping_add(1);
    assert_ne!(arena.objects.reset_hash(), original);
    arena.objects.authored_fireflies[0] = state;
    assert_eq!(arena.objects.reset_hash(), original);
    arena.objects.authored_fireflies[0].word_0x2e = state.word_0x2e.wrapping_add(1);
    assert_ne!(arena.objects.reset_hash(), original);
    arena.objects.authored_fireflies[0] = state;
    assert_eq!(arena.objects.reset_hash(), original);
    arena.objects.authored_fireflies[0].authored_index =
        Some(state.authored_index.unwrap_or(0).wrapping_add(1));
    assert_ne!(arena.objects.reset_hash(), original);
    arena.objects.authored_fireflies[0] = state;
    assert_eq!(arena.objects.reset_hash(), original);
}

fn raw_effect(arena: &mut crate::campaign::source_arena::SourceArena) -> u16 {
    let slot = arena.allocate_source_slot().unwrap();
    let position = Position {
        x: 4096,
        y: 4096,
        z: 128,
    };
    let mut row = cave_features::new_event(slot, arena.objects.new_event_rng(slot), position);
    row.class = 10;
    row.model = 0;
    row.set_control_flags(SOURCE_REPLACEABLE_FLAG);
    arena
        .objects
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: slot,
            active: true,
            x: position.x,
            y: position.y,
        })
        .unwrap();
    row.set_map_links(
        arena.objects.map_chains.old_map_entity(slot),
        arena.objects.map_chains.next_entity(slot),
    );
    arena.entities[usize::from(slot)] = row;
    slot
}

#[test]
fn group_rebuild_preserves_raw_birth_even_after_generation_wrap() {
    let mut arena = arena();
    let baseline = arena.objects.slots.free_slots.clone();
    let expected = *baseline.last().unwrap();
    arena.objects.slots.slot_generations.insert(expected, u32::MAX);
    let born = raw_effect(&mut arena);
    assert_eq!(born, expected);
    assert_eq!(arena.objects.slot_generation(born), 0);
    arena.objects.rebuild_free_arena(&baseline);
    assert!(!arena.objects.slots.free_slots.contains(&born));
    assert_ne!(arena.allocate_source_slot(), Some(born));
    assert!(arena.entities[usize::from(born)].active);
}

#[test]
fn smoke13_capacity_arbitrates_raw_and_typed_rows_without_free_stack_shim() {
    let mut arena = arena();
    for row in &mut arena.entities {
        row.set_control_flags(row.control_flags & !SOURCE_REPLACEABLE_FLAG);
    }
    let raw = raw_effect(&mut arena);
    let position = arena.entities[usize::from(raw)].position;
    let typed = arena.allocate_smoke13(position).unwrap();
    assert!(raw < typed);
    arena.rebuild_source_free_arena();
    arena.objects.slots.free_slots.clear();
    let mut excluded = arena.clone();
    excluded.decrement_replacement_cursor_after_player_contact();
    assert_eq!(excluded.allocate_smoke13(position), Some(typed));
    assert!(excluded.entities[usize::from(raw)].active);

    let rng = arena.objects.global_rng;
    let generation = arena.objects.slot_generation(raw);
    let epoch = arena.objects.replacement_list_epoch;
    assert_eq!(arena.allocate_smoke13(position), Some(raw));
    assert_eq!(arena.objects.global_rng, next_rng32(rng));
    assert_eq!(
        arena.objects.slot_generation(raw),
        generation.wrapping_add(1)
    );
    assert_eq!(arena.objects.replacement_list_epoch, epoch.wrapping_add(1));
    assert_eq!(arena.objects.free_slot_count(), 0);
    assert!(!arena.entities[usize::from(raw)].active);
    assert!(
        arena
            .objects
            .model59_smoke_children
            .iter()
            .any(|row| row.active && row.source_entity_index == typed)
    );
    let child = arena
        .objects
        .model59_smoke_children
        .iter()
        .find(|row| row.active && row.source_entity_index == raw)
        .unwrap();
    assert_eq!(child.max_life, (arena.objects.global_rng % 23 + 17) as i16);
    assert_eq!(
        child.entity_rng,
        next_rng16(raw.wrapping_add(arena.objects.global_rng as u16))
    );
    assert_eq!(arena.objects.map_chains.tile_head(0x1010), raw);
    let mut ended = arena.clone();
    ended.finish_source_group();
    assert_eq!(
        ended.allocate_smoke13(position),
        None,
        "the group epilogue disables unconsumed fallback pointers"
    );
    assert_eq!(
        arena.allocate_smoke13(position),
        Some(typed),
        "the frozen next address wins over the replaceable newborn"
    );
    arena.finish_source_group();
    let rng = arena.objects.global_rng;
    assert_eq!(arena.allocate_smoke13(position), None);
    assert_eq!(arena.objects.global_rng, next_rng32(rng));
    assert_eq!(arena.objects.free_slot_count(), 0);
}
