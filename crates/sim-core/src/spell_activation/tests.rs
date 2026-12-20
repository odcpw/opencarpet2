use super::*;

#[cfg(feature = "mc2")]
#[test]
fn spell_menu_titles_match_owner_table_and_level_init_substitutions() {
    let path = std::env::var_os("MC_SPELLS_DAT").map_or_else(
        || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/remc2-native-runtime/CD_Files/DATA/SPELLS.DAT"),
        std::path::PathBuf::from,
    );
    let bytes = std::fs::read(path).expect("actual loaded owner SPELLS.DAT");
    assert_eq!(bytes.len(), 26 * 80);
    let mut gate_mismatches = Vec::new();
    for family in 0..26_u8 {
        assert_eq!(bytes[usize::from(family) * 80], 3,
            "every loaded source definition has nonzero byte_0");
        let owner = std::array::from_fn(|tier| {
            let offset = usize::from(family) * 80 + 2 + tier * 26 + 20;
            u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
        });
        for map in [1, 2] {
            assert_eq!(spell_menu_title_records(family, map), Some(owner));
        }
        let mut day = owner;
        if family == 4 { day[0] = 198; }
        if family == 19 { day[0] = 244; }
        assert_eq!(spell_menu_title_records(family, 0), Some(day));
        for tier in 0..3_u8 {
            let offset = usize::from(family) * 80 + 2 + usize::from(tier) * 26 + 8;
            let mut required = i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
            if family == 23 { required = [50_000, 70_000, 90_000][usize::from(tier)]; }
            let actual = spell_tier_profile(family, tier).unwrap().mana_regen;
            if actual != required {
                gate_mismatches.push((family, tier, actual, required));
            }
        }
    }
    assert!(gate_mismatches.is_empty(),
        "all78 source gates (family,tier,canonical,owner): {gate_mismatches:?}");
    assert_eq!(spell_menu_title_records(26, 0), None);
    assert_eq!(spell_menu_title_records(0, 3), None);
}

#[test]
fn corrected_owner_castle_gates_reach_holders_and_exact_source_admission() {
    // Independent loaded SPELLS.DAT scalars. Exercise the real shared
    // acquisition/SetSpell field copy and sub_68D50, not menu booleans.
    for (family, tier, required) in [
        (0, 2, 160_000), (1, 1, 1_000), (1, 2, 20_000),
        (3, 2, 20_000), (4, 0, 40_000), (4, 1, 120_000),
        (4, 2, 360_000), (6, 1, 25_000), (6, 2, 60_000),
        (11, 0, 20_000), (11, 1, 30_000), (11, 2, 40_000),
        (12, 1, 20_000), (12, 2, 40_000),
    ] {
        let action = physical_spell_action(family, PhysicalSpellActionRole::OrdinaryPickup).unwrap();
        let mut state = SpellHolderAcquisitionState::new(family, 200, 111, action, tier);
        assert!(matches!(acquire_spell_holder(
            &mut state, PhysicalSpellActionRole::OrdinaryPickup, true,
        ), SpellHolderAcquisitionResult::Acquired(_)));
        assert_eq!(state.mana_regen, required, "family {family} tier {tier}");
        let admission = |castle| spell_pulse_admission(
            state.max_mana, 100, state.max_mana, state.mana_regen, true, castle,
        );
        assert_eq!(admission(None), SpellPulseAdmission::InsufficientCastleMana);
        assert_eq!(admission(Some(required - 1)), SpellPulseAdmission::InsufficientCastleMana);
        assert_eq!(admission(Some(required)), SpellPulseAdmission::Allowed);
        assert_eq!(spell_pulse_admission(
            state.max_mana - 1, 100, state.max_mana, state.mana_regen, true, Some(required),
        ), SpellPulseAdmission::InsufficientCasterMana);
        let mut caster = SpellCasterState { entity_index: 111, mana: state.max_mana,
            ..SpellCasterState::default() };
        let mut holder = SpellActivationHolder { entity_index: 200, model: family,
            level_gate: tier, activation_value: state.word_0x30,
            mana_cost: state.max_mana, ..SpellActivationHolder::default() };
        assert!(activate_spell(&mut caster, Some(&mut holder), 256, false, &mut Vec::new()));
        assert_eq!(holder.active_value, state.word_0x30 as i16);
    }
}

fn caster() -> SpellCasterState {
    SpellCasterState {
        mana: 100,
        control_flags: 0xffff_ffff,
        player_color_index: 3,
        ..SpellCasterState::default()
    }
}

fn holder(model: u8) -> SpellActivationHolder {
    SpellActivationHolder {
        model,
        activation_value: 23,
        mana_cost: 50,
        ..SpellActivationHolder::default()
    }
}

fn assert_source_audio_binding(tag: SourceAudioCallTag, expected_hash: &str) {
    assert_eq!(
        crate::SOURCE_AUDIO_CALL_BINDINGS
            .iter()
            .find(|(candidate, _)| *candidate == tag)
            .map(|(_, hash)| *hash),
        Some(expected_hash)
    );
}

#[test]
fn morph_first_pulse_requests_day_bee_and_preserves_allocation_failure_asymmetry() {
    let outcome = step_morph_spell(MorphSpellStepInput {
        active_value: 201,
        activation_value: 201,
        presentation_timer: 64,
        parent_valid: true,
        source_gate_passed: true,
        parent_mana_regen: 100,
        mana_cost: 5_000,
    });

    assert_eq!(
        outcome,
        MorphSpellStepOutcome {
            active_value: 200,
            presentation_timer: 63,
            first_pulse: true,
            award_experience: true,
            request_creature: true,
            parent_mana_regen: Some(-5_000),
            expired: false,
        }
    );
}

#[test]
fn morph_failed_source_gate_collapses_to_expiry_without_requesting_a_creature() {
    let outcome = step_morph_spell(MorphSpellStepInput {
        active_value: 201,
        activation_value: 201,
        presentation_timer: 64,
        parent_valid: true,
        source_gate_passed: false,
        parent_mana_regen: 100,
        mana_cost: 5_000,
    });

    assert_eq!(
        outcome,
        MorphSpellStepOutcome {
            active_value: 0,
            presentation_timer: 63,
            first_pulse: false,
            award_experience: false,
            request_creature: false,
            parent_mana_regen: None,
            expired: true,
        }
    );
}

#[test]
fn invalid_holder_is_the_source_sentinel_no_op() {
    let mut caster = caster();
    let before = caster;
    assert!(!activate_spell(
        &mut caster,
        None,
        256,
        true,
        &mut Vec::new()
    ));
    assert_eq!(caster, before);
}

#[test]
fn cold_activation_sets_timer_direction_and_pointer_state() {
    let mut caster = caster();
    let mut holder = holder(3);
    let mut events = Vec::new();

    assert!(activate_spell(
        &mut caster,
        Some(&mut holder),
        256,
        true,
        &mut events
    ));

    assert_eq!(holder.active_value, 23);
    assert_eq!(caster.control_flags & DIRECTION_BITS, 256);
    assert_eq!(caster.control_flags & POINTER_ACTION_BIT, 0);
    assert!(events.is_empty());
}

#[test]
fn active_model_one_retriggers_and_returns_success_without_mana() {
    let mut caster = caster();
    caster.mana = 0;
    let mut holder = holder(1);
    holder.active_value = 4;
    let mut events = Vec::new();

    assert!(activate_spell(
        &mut caster,
        Some(&mut holder),
        512,
        true,
        &mut events
    ));

    assert_eq!(holder.active_value, 4);
    assert_eq!(holder.action_marker, 1);
    assert_eq!(caster.control_flags & DIRECTION_BITS, 512);
    assert!(events.is_empty());
}

#[test]
fn active_model_two_reports_sound_but_not_success_or_help() {
    let mut caster = caster();
    let mut holder = holder(2);
    holder.active_value = 1;
    let caster_before = caster;
    let holder_before = holder;
    let mut events = Vec::new();

    // AUD-L2-113: EventsFunctions.cpp:60952, the active model-2
    // sub_5F660 branch prepares local-player sound 29 and returns before
    // the shared mana/help tail.
    assert!(!activate_spell(
        &mut caster,
        Some(&mut holder),
        256,
        true,
        &mut events
    ));
    assert_eq!(
        events,
        vec![FlightEvent::PrepareSound {
            audio_site: MissionAudioSite::NotEnoughMana,
            entity_index: 0,
            player_index: 3,
            sound_id: 29,
        }]
    );
    assert_eq!(caster, caster_before);
    assert_eq!(holder, holder_before);
    assert_source_audio_binding(
        SourceAudioCallTag::NotEnoughManaImmediate,
        "467e5c361e5973cedc57a380dbcf17ea8f8be70f4ee3a5890529e88176a3c58c",
    );
}

#[test]
fn active_rearm_models_preserve_their_exact_timer_values() {
    for model in [4, 6, 8, 0x0b, 0x0c, 0x0e] {
        let mut caster = caster();
        let mut holder = holder(model);
        holder.active_value = 9;

        assert!(!activate_spell(
            &mut caster,
            Some(&mut holder),
            256,
            false,
            &mut Vec::new()
        ));
        assert_eq!(holder.active_value, if model == 4 { 7 } else { 1 });
    }
}

#[test]
fn every_active_blocker_model_returns_without_mana_path() {
    let cases = [
        (0, 2),
        (7, 1),
        (9, 0),
        (0x0a, 0),
        (0x0d, 0),
        (0x0f, 0),
        (0x10, 0),
        (0x11, 0),
        (0x12, 0),
        (0x13, 0),
        (0x14, 0),
        (0x15, 0),
        (0x16, 0),
        (0x17, 0),
        (0x18, 0),
    ];
    for (model, level_gate) in cases {
        let mut caster = caster();
        let mut holder = holder(model);
        holder.level_gate = level_gate;
        holder.active_value = 5;
        holder.activation_value = 99;

        assert!(!activate_spell(
            &mut caster,
            Some(&mut holder),
            256,
            false,
            &mut Vec::new()
        ));
        assert_eq!(holder.active_value, 5, "model {model}");
    }
}

#[test]
fn below_threshold_and_inactive_cases_reach_cold_activation() {
    let cases = [(0, 1, 5), (1, 0, 0), (2, 0, 0), (7, 0, 5), (9, 0, 0)];
    for (model, level_gate, active_value) in cases {
        let mut caster = caster();
        let mut holder = holder(model);
        holder.level_gate = level_gate;
        holder.active_value = active_value;

        assert!(activate_spell(
            &mut caster,
            Some(&mut holder),
            256,
            false,
            &mut Vec::new()
        ));
        assert_eq!(holder.active_value, 23, "model {model}");
    }
}

#[test]
fn insufficient_mana_emits_help_then_sound_but_special_caster_suppresses_both() {
    let mut caster = caster();
    caster.mana = 49;
    let mut holder = holder(3);
    let caster_before = caster;
    let holder_before = holder;
    let mut events = Vec::new();

    // AUD-L2-114: EventsFunctions.cpp:61007, the shared insufficient-mana
    // tail prepares the same local-player sound only after sub_88B60's
    // optional help notification.
    assert!(!activate_spell(
        &mut caster,
        Some(&mut holder),
        256,
        true,
        &mut events
    ));
    assert_eq!(
        events,
        vec![
            FlightEvent::ShowHelpHint {
                hint_index: 41,
                state: 6,
            },
            FlightEvent::PrepareSound {
                audio_site: MissionAudioSite::NotEnoughMana,
                entity_index: 0,
                player_index: 3,
                sound_id: 29,
            },
        ]
    );
    assert_eq!(caster, caster_before);
    assert_eq!(holder, holder_before);
    assert_source_audio_binding(
        SourceAudioCallTag::NotEnoughManaFallback,
        "d82a33b9eb1aeff3b62a746b4e8b2e1baf614d561f4b3037ac82d5117bef3e36",
    );

    caster.model = 1;
    events.clear();
    assert!(!activate_spell(
        &mut caster,
        Some(&mut holder),
        256,
        true,
        &mut events
    ));
    assert!(events.is_empty());
}

#[test]
fn level2_mana_audio_negatives_reject_without_forbidden_emission() {
    let mut missing_holder_caster = caster();
    let missing_holder_before = missing_holder_caster;
    let mut missing_holder_events = Vec::new();
    assert!(!activate_spell(
        &mut missing_holder_caster,
        None,
        256,
        true,
        &mut missing_holder_events
    ));
    assert!(missing_holder_events.is_empty());
    assert_eq!(missing_holder_caster, missing_holder_before);

    // A cold holder with enough mana succeeds through the normal
    // activation transition; neither 113 nor 114 is admitted.
    let mut enough_mana_caster = caster();
    let mut cold_holder = holder(3);
    let cold_holder_before = cold_holder;
    let mut enough_mana_events = Vec::new();
    assert!(activate_spell(
        &mut enough_mana_caster,
        Some(&mut cold_holder),
        256,
        true,
        &mut enough_mana_events
    ));
    assert!(enough_mana_events.is_empty());
    assert_ne!(cold_holder, cold_holder_before);

    // The active model-1 retrigger is a direct-success branch and never
    // falls through to either forbidden mana sound.
    let mut active_model_one_caster = caster();
    active_model_one_caster.mana = 0;
    let mut active_model_one = holder(1);
    active_model_one.active_value = 4;
    let mut active_model_one_events = Vec::new();
    assert!(activate_spell(
        &mut active_model_one_caster,
        Some(&mut active_model_one),
        512,
        true,
        &mut active_model_one_events
    ));
    assert!(active_model_one_events.is_empty());

    // A model-2 immediate branch on the special caster is source-silent,
    // just as the fallback branch is; it must not consume AUD-L2-113.
    let mut special_caster = caster();
    special_caster.model = 1;
    let mut active_model_two = holder(2);
    active_model_two.active_value = 1;
    let mut special_events = Vec::new();
    assert!(!activate_spell(
        &mut special_caster,
        Some(&mut active_model_two),
        256,
        true,
        &mut special_events
    ));
    assert!(special_events.is_empty());
}

#[test]
fn special_caster_forces_zero_direction_and_pointer_clear_matches_source_matrix() {
    for (control_mode, model, pointer_clears) in [
        (0, 1, true),
        (1, 1, true),
        (2, 1, false),
        (2, 3, true),
        (3, 3, false),
    ] {
        let mut caster = caster();
        caster.control_mode = control_mode;
        caster.model = u8::from(control_mode == 3);
        let mut holder = holder(model);

        assert!(activate_spell(
            &mut caster,
            Some(&mut holder),
            512,
            false,
            &mut Vec::new()
        ));
        let expected_direction = if caster.model == 1 { 0 } else { 512 };
        assert_eq!(caster.control_flags & DIRECTION_BITS, expected_direction);
        assert_eq!(
            caster.control_flags & POINTER_ACTION_BIT == 0,
            pointer_clears
        );
    }
}

#[test]
fn shield_family6_source_tiers_pin_cost_life_and_activation_values() {
    assert_eq!(
        [0, 1, 2].map(|tier| shield_tier_profile(tier).expect("source Shield tier")),
        [
            ShieldTierProfile {
                mana_cost: 1_000,
                activation_ticks: 101,
                life_mode: 0,
                subspell_index: 100,
            },
            ShieldTierProfile {
                mana_cost: 5_000,
                activation_ticks: 201,
                life_mode: 0,
                subspell_index: 100,
            },
            ShieldTierProfile {
                mana_cost: 10_000,
                activation_ticks: 301,
                life_mode: 1,
                subspell_index: 100,
            },
        ]
    );
    assert!(shield_tier_profile(3).is_none());
}

#[test]
fn shield_activation_uses_model6_mana_gate_and_source_direction() {
    let mut shield = ShieldState::new(0, 113, 2, 999, 100).expect("Shield tier");
    let mut events = Vec::new();
    assert!(!shield.activate(512, true, &mut events));
    assert_eq!(shield.active_value, 0);
    assert_eq!(
        events,
        vec![
            FlightEvent::ShowHelpHint {
                hint_index: 41,
                state: 6,
            },
            FlightEvent::PrepareSound {
                audio_site: MissionAudioSite::NotEnoughMana,
                entity_index: 0,
                player_index: 0,
                sound_id: 29,
            },
        ]
    );

    shield.parent_mana = 1_000;
    shield.parent_status_flags = 0x3;
    events.clear();
    assert!(shield.activate(512, true, &mut events));
    assert_eq!(shield.active_value, 101);
    assert_eq!(shield.parent_status_flags & DIRECTION_BITS, 512);
    assert_eq!(shield.parent_status_flags & 0x3, 0x3);
    assert!(events.is_empty());
}

#[test]
fn shield_tier0_pulses_quarter_damage_phase_then_cleans_up() {
    let mut shield = ShieldState::new(0, 113, 2, 1_000, 100).expect("Shield tier");
    shield.active_value = 2;
    shield.activation_value = 2;
    let first = shield.step(true, 0);
    assert!(first.sustained);
    assert_eq!(first.active_after, 1);
    assert_eq!(
        first.status_after & SHIELD_MANA_STATUS_BIT,
        SHIELD_MANA_STATUS_BIT
    );
    assert_eq!(shield.countdown, 63);

    let damage = shield.absorb_damage(100);
    assert_eq!(damage.applied_damage, 25);
    assert_eq!(damage.mana_drained, 25);
    assert_eq!(damage.experience_awarded, 1);
    assert_eq!(damage.status_after & SHIELD_MANA_STATUS_BIT, 0);
    assert_eq!(shield.parent_life, 75);
    assert_eq!(shield.parent_mana, 975);

    let expired = shield.step(true, 0);
    assert!(expired.cleanup_requested);
    assert_eq!(expired.active_after, 0);
    assert_eq!(
        expired.status_after & (SHIELD_MANA_STATUS_BIT | SHIELD_INVULNERABLE_STATUS_BIT),
        0
    );
    // Action-20 persistence/acquisition is owned by the separate holder
    // index; action-18 cleanup itself does not rewrite it.
    assert_eq!(shield.action, SHIELD_ACTIVE_ACTION);
}

#[test]
fn shield_tier2_starts_full_invulnerability_then_transitions_to_mana_phase() {
    let mut shield = ShieldState::new(2, 113, 2, 10_000, 100).expect("Shield tier");
    shield.active_value = 2;
    shield.activation_value = 2;
    let first = shield.step(true, 1);
    assert_eq!(
        first.status_after & SHIELD_INVULNERABLE_STATUS_BIT,
        SHIELD_INVULNERABLE_STATUS_BIT
    );
    let blocked = shield.absorb_damage(100);
    assert_eq!(blocked.applied_damage, 0);
    assert_eq!(shield.parent_life, 100);
    assert_eq!(
        blocked.status_after & SHIELD_MANA_STATUS_BIT,
        SHIELD_MANA_STATUS_BIT
    );

    let reduced = shield.absorb_damage(100);
    assert_eq!(reduced.applied_damage, 25);
    assert_eq!(reduced.mana_drained, 25);
    assert_eq!(shield.parent_life, 75);
}

#[test]
fn shield_charge_order_preserves_each_source_life_mode() {
    for (tier, cost) in [(0, 1_000), (1, 5_000)] {
        for old_regen in [100, -250] {
            let mut shield = ShieldState::new(tier, 113, 2, 20_000, 100).unwrap();
            shield.active_value = shield.activation_value;
            shield.parent_mana_regen = old_regen;
            let first = shield.step(true, 0);
            assert!(first.sustained);
            assert_eq!(first.active_after, shield.activation_value - 1);
            assert_eq!(shield.parent_mana_regen, old_regen.min(0) - cost);
            shield.parent_mana_regen = 100;
            shield.step(true, 0);
            assert_eq!(shield.parent_mana_regen, 0);
        }
    }

    // The source's invulnerability branch calls sub_68DE0 after W--,
    // so changing the ordinary branches must retain its no-charge result.
    let mut shield = ShieldState::new(2, 113, 2, 20_000, 100).unwrap();
    shield.active_value = shield.activation_value;
    shield.parent_mana_regen = 100;
    shield.step(true, 1);
    assert_eq!(shield.parent_mana_regen, 0);
}

#[test]
fn shield_step_rejects_dead_or_missing_parent_without_leaking_status() {
    let mut dead = ShieldState::new(0, 113, 2, 1_000, -1).expect("Shield tier");
    dead.active_value = 3;
    dead.parent_status_flags = SHIELD_MANA_STATUS_BIT | SHIELD_INVULNERABLE_STATUS_BIT;
    let result = dead.step(true, 0);
    assert!(!result.sustained);
    assert_eq!(result.active_after, 0);
    assert_eq!(
        result.status_after & (SHIELD_MANA_STATUS_BIT | SHIELD_INVULNERABLE_STATUS_BIT),
        0
    );

    let mut missing = ShieldState::new(0, 113, 0, 1_000, 100).expect("Shield tier");
    missing.active_value = 3;
    missing.parent_status_flags = SHIELD_MANA_STATUS_BIT;
    let result = missing.step(true, 0);
    assert!(!result.sustained);
    assert_eq!(result.active_after, 3);
    assert_eq!(result.countdown_after, 63);
    assert_eq!(result.status_after, SHIELD_MANA_STATUS_BIT);
}

#[test]
fn shield_failed_castle_gate_expires_each_tier_without_clearing_other_flags() {
    for tier in 0..=2 {
        let mut shield = ShieldState::new(tier, 113, 2, 20_000, 100).unwrap();
        shield.active_value = 3;
        shield.parent_mana_regen = -250;
        shield.countdown = -1;
        shield.parent_status_flags =
            SHIELD_MANA_STATUS_BIT | SHIELD_INVULNERABLE_STATUS_BIT | 0x200;
        let result = shield.step(false, u8::from(tier == 2));
        assert!(!result.sustained);
        assert_eq!(result.active_after, 0);
        assert!(result.cleanup_requested);
        assert_eq!(result.status_after, 0x200);
        assert_eq!(shield.parent_mana_regen, -250);
        assert_eq!(result.countdown_after, -2);
    }
}

#[test]
fn shield_uses_current_configured_life_mode_on_each_visit() {
    let mut shield = ShieldState::new(0, 113, 2, 20_000, 100).unwrap();
    shield.active_value = shield.activation_value;
    shield.parent_mana_regen = -250;
    let first = shield.step(true, 1);
    assert!(first.sustained);
    assert_ne!(first.status_after & SHIELD_INVULNERABLE_STATUS_BIT, 0);
    assert_eq!(shield.parent_mana_regen, -250);
    let later = shield.step(true, 0);
    assert!(later.sustained);
    assert_ne!(later.status_after & SHIELD_MANA_STATUS_BIT, 0);
}

#[test]
fn level_two_physical_spell_actions_match_source_formula() {
    assert_eq!(
        physical_spell_action(6, PhysicalSpellActionRole::Active),
        Some(18)
    );
    assert_eq!(
        physical_spell_action(6, PhysicalSpellActionRole::OrdinaryPickup),
        Some(19)
    );
    assert_eq!(
        physical_spell_action(11, PhysicalSpellActionRole::PersistentPickup),
        Some(35)
    );
    assert_eq!(
        physical_spell_action(12, PhysicalSpellActionRole::OrdinaryPickup),
        Some(37)
    );
    assert_eq!(
        physical_spell_action(12, PhysicalSpellActionRole::DetachedReturn),
        Some(78)
    );
    assert_eq!(
        physical_spell_action(26, PhysicalSpellActionRole::Active),
        None
    );
}

#[test]
fn level_two_setspell_profiles_follow_pinned_spells_rows() {
    let expected = [
        (0, 0, 250, 5, 1, 0, 100, 20),
        (0, 1, 160, 11, 0, 0, 250, 22),
        (0, 2, 180, 15, 1, 160_000, 2_500, 166),
        (1, 0, 10, 3, 1, 0, 100, 33),
        (1, 1, 15, 41, 1, 1_000, 250, 6),
        (1, 2, 20, 51, 1, 20_000, 1_000, 19),
        (2, 0, 0, 101, 1, 0, 1_000, 9),
        (2, 1, 0, 101, 1, 0, 1_250, 12),
        (2, 2, 1, 101, 1, 0, 5_000, 49),
        (3, 0, 2, 301, 1, 0, 1_000, 3),
        (3, 1, 3, 451, 1, 0, 2_500, 5),
        (3, 2, 4, 501, 1, 20_000, 5_000, 9),
        (4, 0, 100, 201, 1, 40_000, 10_000, 49),
        (4, 1, 100, 301, 1, 120_000, 20_000, 66),
        (4, 2, 100, 455, 1, 360_000, 40_000, 87),
        (5, 0, 1, 11, 1, 0, 500, 45),
        (5, 1, 1, 21, 1, 40_000, 10_000, 476),
        (5, 2, 10, 41, 1, 160_000, 50_000, 1_219),
        (6, 0, 100, 101, 1, 0, 1_000, 9),
        (6, 1, 100, 201, 1, 25_000, 5_000, 24),
        (6, 2, 100, 301, 1, 60_000, 10_000, 33),
        (8, 0, 0, 125, 1, 40_000, 5_000, 40),
        (8, 1, 0, 251, 1, 80_000, 15_000, 59),
        (8, 2, 0, 125, 1, 160_000, 25_000, 200),
        // Loaded owner SPELLS.DAT, not the compiled fallback Spells.cpp.
        (7, 0, 200, 5, 0, 30_000, 1_000, 200),
        (7, 1, 300, 35, 1, 90_000, 10_000, 285),
        (7, 2, 800, 45, 1, 120_000, 20_000, 444),
        (9, 0, 4_000, 3, 1, 40_000, 6_000, 2_000),
        (9, 1, 8_000, 7, 1, 80_000, 10_000, 1_428),
        (9, 2, 16_000, 11, 1, 150_000, 20_000, 1_818),
        (13, 0, 2000, 5, 1, 10000, 10000, 2000),
        (13, 1, 4000, 7, 1, 16000, 20000, 2857),
        (13, 2, 10, 21, 1, 32000, 30000, 1428),
        (14, 0, 5170, 195, 1, 10000, 10000, 51),
        (14, 1, 7720, 395, 1, 16000, 20000, 50),
        (14, 2, 7720, 603, 1, 36000, 40000, 66),
        (15, 0, 200, 31, 1, 80_000, 4_000, 129),
        (15, 1, 300, 41, 1, 140_000, 6_000, 146),
        (15, 2, 800, 61, 1, 180_000, 10_000, 163),
        (16, 0, 250, 31, 1, 100_000, 6_000, 193),
        (16, 1, 400, 41, 1, 150_000, 9_000, 219),
        (16, 2, 900, 51, 1, 200_000, 12_000, 235),
        (17, 0, 300, 21, 1, 150_000, 10_000, 476),
        (17, 1, 500, 31, 1, 200_000, 12_000, 387),
        (17, 2, 1_000, 41, 1, 250_000, 15_000, 365),
        (18, 0, 400, 23, 1, 200_000, 12_000, 521),
        (18, 1, 800, 33, 1, 250_000, 15_000, 454),
        (18, 2, 1_200, 43, 1, 350_000, 18_000, 418),
        (19, 0, 100, 299, 1, 150_000, 10_000, 33),
        (19, 1, 100, 399, 1, 200_000, 20_000, 50),
        (19, 2, 100, 499, 1, 300_000, 40_000, 80),
        (20, 0, 750, 11, 1, 300_000, 15_000, 1_363),
        (20, 1, 1_500, 21, 1, 350_000, 20_000, 952),
        (20, 2, 3_000, 27, 1, 400_000, 30_000, 1_111),
        (21, 0, 100, 7, 1, 60_000, 2_000, 285),
        (21, 1, 180, 11, 1, 90_000, 2_500, 227),
        (21, 2, 240, 21, 1, 120_000, 5_000, 238),
        (22, 0, 500, 25, 1, 30_000, 15_000, 600),
        (22, 1, 1_000, 25, 1, 40_000, 20_000, 800),
        (22, 2, 2_000, 25, 1, 50_000, 25_000, 1_000),
        // SetDefaultSpells overrides family23's castle gate, retaining
        // the owner table's payload, cost and cooldown.
        (23, 0, 1_000, 47, 1, 50_000, 10_000, 212),
        (23, 1, 5_000, 67, 1, 70_000, 12_000, 179),
        (23, 2, 10_000, 87, 1, 90_000, 24_000, 275),
        (24, 0, 610, 23, 1, 200_000, 10_000, 434),
        (24, 1, 1_100, 29, 1, 300_000, 18_000, 620),
        (24, 2, 2_710, 63, 1, 400_000, 30_000, 476),
        (10, 0, 0, 11, 1, 5_000, 5_000, 454),
        (10, 1, 0, 11, 1, 40_000, 20_000, 1_818),
        (10, 2, 0, 11, 1, 60_000, 40_000, 3_636),
        (11, 0, 0, 181, 1, 20_000, 9_000, 49),
        (11, 1, 0, 183, 1, 30_000, 18_000, 98),
        (11, 2, 0, 183, 1, 40_000, 36_000, 196),
        (12, 0, 0, 151, 1, 0, 10_000, 66),
        (12, 1, 0, 261, 1, 20_000, 20_000, 76),
        (12, 2, 0, 361, 1, 40_000, 30_000, 83),
    ];
    for (family, tier, subspell_index, word_0x30, byte_0x3b, mana_regen, max_mana, mana) in
        expected
    {
        assert_eq!(
            spell_tier_profile(family, tier),
            Some(SpellTierProfile {
                subspell_index,
                word_0x30,
                byte_0x3b,
                mana_regen,
                max_mana,
                mana,
            })
        );
    }
    assert_eq!(spell_tier_profile(6, 3), None);
    assert_eq!(spell_tier_profile(7, 3), None);
}

#[test]
fn level_two_generic_acquisition_binds_beyond_sight_reset_row_and_hand() {
    // Reset census slot 38 is class-15/model-12/action-37, i.e. the
    // ordinary-pickup row for family 12.
    let mut state = SpellHolderAcquisitionState::new(12, 38, 111, 37, 2);
    let result =
        acquire_spell_holder(&mut state, PhysicalSpellActionRole::OrdinaryPickup, true);
    let SpellHolderAcquisitionResult::Acquired(outcome) = result else {
        panic!("source row must acquire");
    };
    assert_eq!(outcome.holder_action, 36);
    assert_eq!(outcome.replacement_action, None);
    assert_eq!(outcome.parent_entity_index, 111);
    assert_eq!(outcome.presentation_timer, 64);
    assert_eq!(outcome.hand, SpellHand::Left);
    assert_eq!(state.source_action, 36);
    assert_eq!(state.holder_relation, 38);
    assert_eq!(state.eligibility, 1);
    assert_eq!(state.learned, 1);
    assert_eq!(state.left_spell_slot, 12);
    assert_eq!(state.left_subspell_index, 2);
}

#[test]
fn level_two_persistent_acquisition_reports_replacement_and_right_hand() {
    let mut state = SpellHolderAcquisitionState::new(6, 200, 111, 20, 1);
    state.left_spell_slot = 3;
    state.right_spell_slot = -1;
    let result = acquire_spell_holder(
        &mut state,
        PhysicalSpellActionRole::PersistentPickup,
        true,
    );
    let SpellHolderAcquisitionResult::Acquired(outcome) = result else {
        panic!("persistent source row must acquire");
    };
    assert_eq!(outcome.holder_action, 18);
    assert_eq!(outcome.replacement_action, Some(20));
    assert_eq!(outcome.hand, SpellHand::Right);
    assert_eq!(state.right_spell_slot, 6);
    assert_eq!(state.right_subspell_index, 1);
}

#[test]
fn level_two_generic_acquisition_rejects_out_of_range_duplicate_and_no_overlap() {
    // The generic action relation admits all 26 physical source families;
    // the next family has no authored action or SetSpell profile.
    let mut out_of_range = SpellHolderAcquisitionState::new(26, 200, 111, 79, 0);
    let out_of_range_before = out_of_range;
    assert_eq!(
        acquire_spell_holder(
            &mut out_of_range,
            PhysicalSpellActionRole::OrdinaryPickup,
            true,
        ),
        SpellHolderAcquisitionResult::Rejected(
            SpellHolderAcquisitionFailure::UnsupportedFamily
        )
    );
    assert_eq!(out_of_range, out_of_range_before);

    let mut no_overlap = SpellHolderAcquisitionState::new(11, 201, 111, 34, 0);
    assert_eq!(
        acquire_spell_holder(
            &mut no_overlap,
            PhysicalSpellActionRole::OrdinaryPickup,
            false,
        ),
        SpellHolderAcquisitionResult::Rejected(SpellHolderAcquisitionFailure::NoOverlap)
    );
    assert_eq!(no_overlap.holder_relation, 0);

    let mut duplicate = SpellHolderAcquisitionState::new(11, 202, 111, 34, 0);
    duplicate.holder_relation = 77;
    assert_eq!(
        acquire_spell_holder(
            &mut duplicate,
            PhysicalSpellActionRole::OrdinaryPickup,
            true,
        ),
        SpellHolderAcquisitionResult::Rejected(SpellHolderAcquisitionFailure::AlreadyOwned)
    );
    assert_eq!(duplicate.left_spell_slot, -1);
}

#[test]
fn level_two_generic_acquisition_rejects_tampered_source_action_without_mutation() {
    let mut state = SpellHolderAcquisitionState::new(12, 38, 111, 38, 0);
    let before = state;
    assert_eq!(
        acquire_spell_holder(&mut state, PhysicalSpellActionRole::OrdinaryPickup, true,),
        SpellHolderAcquisitionResult::Rejected(
            SpellHolderAcquisitionFailure::InvalidSourceAction
        )
    );
    assert_eq!(state, before);
}

#[test]
fn level_two_generic_acquisition_rejects_invalid_tier_without_mutation() {
    let mut state = SpellHolderAcquisitionState::new(12, 38, 111, 37, -1);
    let before = state;
    assert_eq!(
        acquire_spell_holder(&mut state, PhysicalSpellActionRole::OrdinaryPickup, true,),
        SpellHolderAcquisitionResult::Rejected(SpellHolderAcquisitionFailure::InvalidTier)
    );
    assert_eq!(state, before);
}

#[test]
fn source_life_treats_negative_values_as_nonzero_source_prefix() {
    let mut state = SpellHolderAcquisitionState::new(12, 38, 111, 37, 0);
    state.source_life = -1;
    assert!(state.step_source_life());
    assert_eq!(state.source_life, -2);
    assert!(state.source_draw_enabled);
    state.source_life = 2;
    assert!(state.step_source_life());
    assert_eq!(state.source_life, 1);
    assert!(state.source_draw_enabled);
    assert!(!state.step_source_life());
    assert_eq!(state.source_life, 0);
    assert!(!state.source_draw_enabled);
}

#[test]
fn invisible_family11_source_tiers_pin_cost_timer_life_and_experience() {
    assert_eq!(
        [0, 1, 2].map(|tier| invisible_tier_profile(tier).expect("source Invisible tier")),
        [
            InvisibleTierProfile {
                mana_cost: 9_000,
                mana_regen_requirement: 20_000,
                activation_ticks: 181,
                owner_visibility_mode: 1,
                experience_award: 1,
            },
            InvisibleTierProfile {
                mana_cost: 18_000,
                mana_regen_requirement: 30_000,
                activation_ticks: 183,
                owner_visibility_mode: 2,
                experience_award: 1,
            },
            InvisibleTierProfile {
                mana_cost: 36_000,
                mana_regen_requirement: 40_000,
                activation_ticks: 183,
                owner_visibility_mode: 3,
                experience_award: 1,
            },
        ]
    );
    assert!(invisible_tier_profile(3).is_none());
}

#[test]
fn invisible_authoritative_predicate_matches_source_mana_life_castle_branches() {
    let mut invisible = InvisibleState::new(0, 513, 7, 9_000, 100).expect("tier");
    invisible.active_value = invisible.activation_value;
    assert!(invisible.authoritative_predicate(Some(20_000)));
    assert!(!invisible.authoritative_predicate(Some(19_999)));
    assert!(!invisible.authoritative_predicate(None));

    // The source only checks the parent's mana against maxMana on the
    // first pulse; subsequent pulses remain authoritative with less mana.
    invisible.active_value -= 1;
    invisible.parent_mana = 0;
    assert!(invisible.authoritative_predicate(Some(20_000)));

    invisible.parent_life = -1;
    assert!(!invisible.authoritative_predicate(Some(20_000)));
}

#[test]
fn invisible_activation_obeys_family11_mana_gate_and_repeated_termination() {
    let mut invisible = InvisibleState::new(1, 513, 7, 17_999, 100).expect("tier");
    let mut events = Vec::new();
    assert!(!invisible.activate(256, true, &mut events));
    assert_eq!(invisible.active_value, 0);
    assert_eq!(
        events,
        vec![
            FlightEvent::ShowHelpHint {
                hint_index: 41,
                state: 6,
            },
            FlightEvent::PrepareSound {
                audio_site: MissionAudioSite::NotEnoughMana,
                entity_index: 0,
                player_index: 0,
                sound_id: 29,
            },
        ]
    );

    invisible.parent_mana = 18_000;
    invisible.parent_status_flags = 0x3;
    events.clear();
    assert!(invisible.activate(256, true, &mut events));
    assert_eq!(invisible.active_value, 183);
    assert_eq!(invisible.parent_status_flags & 0x3, 0x3);
    assert!(events.is_empty());

    // A missing castle makes sub_68D50 fail at the authoritative first
    // pulse, forcing a one-tick cooldown and immediate cleanup.
    let expired = invisible.step(None);
    assert_eq!(expired.active_before, 183);
    assert_eq!(expired.active_after, 0);
    assert!(!expired.sustained);
    assert!(expired.cleanup_requested);
    assert_eq!(invisible.countdown, 63);

    // Repeated termination is idempotent: no second experience award or
    // status mutation is emitted while the removed entity is still inert.
    let repeated = invisible.step(None);
    assert_eq!(repeated.active_before, 0);
    assert_eq!(repeated.active_after, 0);
    assert_eq!(repeated.experience_awarded, 0);
    assert!(repeated.cleanup_requested);
    assert_eq!(invisible.countdown, 62);
}

#[test]
fn invisible_first_pulse_sets_spell_flag_awards_experience_and_charges_regen() {
    let mut invisible = InvisibleState::new(2, 513, 7, 36_000, 100).expect("tier");
    invisible.active_value = invisible.activation_value;
    invisible.parent_mana_regen = 777;
    invisible.parent_status_flags = INVISIBLE_STATUS_BIT | 0x400;

    let first = invisible.step(Some(40_000));
    assert!(first.sustained);
    assert_eq!(first.active_after, 182);
    assert_eq!(first.experience_awarded, 1);
    assert_eq!(invisible.experience_awarded, 1);
    assert_eq!(
        first.spell_flags_after & INVISIBLE_STATUS_BIT,
        INVISIBLE_STATUS_BIT
    );
    assert_eq!(first.special_state_write.unwrap().visibility_mode, 3);
    assert_eq!(invisible.parent_mana_regen, -36_000);
    assert_eq!(invisible.countdown, 63);

    // Exhausting the short countdown clears only the owner bit.  The
    // spell-entity bit remains set until source `sub_6D880` removes it.
    invisible.active_value = 1;
    invisible.countdown = -1;
    let end = invisible.step(Some(40_000));
    assert_eq!(end.active_after, 0);
    assert_eq!(end.countdown_after, -2);
    assert_eq!(end.owner_flags_after & INVISIBLE_STATUS_BIT, 0);
    assert_eq!(end.owner_flags_after & 0x400, 0x400);
    assert_eq!(
        end.spell_flags_after & INVISIBLE_STATUS_BIT,
        INVISIBLE_STATUS_BIT
    );
    assert_eq!(end.special_state_write.unwrap().visibility_mode, 0);
}

#[test]
fn beyond_sight_first_pulse_matches_castle_gate_and_regen_charge() {
    let mut beyond_sight = BeyondSightState::new(1, 513, 7, 20_000, 100).expect("tier");
    beyond_sight.active_value = beyond_sight.activation_value;
    beyond_sight.parent_mana_regen = 777;
    assert!(!beyond_sight.authoritative_predicate(None));
    assert!(!beyond_sight.authoritative_predicate(Some(19_999)));
    assert!(beyond_sight.authoritative_predicate(Some(20_000)));

    let first = beyond_sight.step(Some(20_000));
    assert!(first.sustained);
    assert_eq!(first.active_after, 260);
    assert_eq!(first.experience_awarded, 1);
    assert_eq!(beyond_sight.experience_awarded, 1);
    assert_eq!(beyond_sight.parent_mana_regen, -20_000);
    assert_eq!(beyond_sight.countdown, 63);

    beyond_sight.active_value = 1;
    beyond_sight.countdown = -1;
    let end = beyond_sight.step(Some(20_000));
    assert_eq!(end.active_after, 0);
    assert_eq!(end.countdown_after, -2);
    assert!(end.cleanup_requested);
}

#[test]
fn beyond_sight_first_pulse_awards_before_failed_predicate_without_downstream_effect() {
    let mut beyond_sight = BeyondSightState::new(1, 513, 7, 20_000, 100).expect("tier");
    beyond_sight.active_value = beyond_sight.activation_value;

    let first = beyond_sight.step(Some(19_999));

    assert!(!first.sustained);
    assert_eq!(first.experience_awarded, 1);
    assert_eq!(beyond_sight.experience_awarded, 1);
    assert_eq!(first.active_after, 0);
    assert!(first.cleanup_requested);
}

#[test]
fn beyond_sight_xp_projection_uses_wrapping_total_and_exact_thresholds() {
    assert_eq!(beyond_sight_unlocked_tier(0), 0);
    assert_eq!(beyond_sight_unlocked_tier(359), 0);
    assert_eq!(beyond_sight_unlocked_tier(360), 1);
    assert_eq!(beyond_sight_unlocked_tier(1_079), 1);
    assert_eq!(beyond_sight_unlocked_tier(1_080), 2);
    assert_eq!(
        beyond_sight_unlocked_tier(i32::MAX.wrapping_add(1)),
        0,
        "the source i32 sum wraps before threshold selection"
    );
}

#[test]
fn invisible_reset_restores_cold_holder_without_touching_identity_or_tier() {
    let mut invisible = InvisibleState::new(0, 513, 7, 9_000, 100).expect("tier");
    invisible.active_value = invisible.activation_value;
    let active = invisible.step(Some(20_000));
    assert!(active.sustained);
    invisible.parent_status_flags |= 0x400;
    invisible.reset();

    assert_eq!(invisible.holder_entity_index, 513);
    assert_eq!(invisible.parent_entity_index, 7);
    assert_eq!(invisible.tier, 0);
    assert_eq!(invisible.action, INVISIBLE_ACTIVE_ACTION);
    assert_eq!(invisible.active_value, 0);
    assert_eq!(invisible.parent_mana_regen, 0);
    assert_eq!(invisible.parent_status_flags, 0);
    assert_eq!(invisible.spell_status_flags, 0);
    assert_eq!(invisible.countdown, 64);
    assert_eq!(invisible.experience_awarded, 0);
    assert!(!invisible.cleanup_requested);
}
