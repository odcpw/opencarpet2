use super::super::tests::guard;
use super::super::{
    GameCommand, Mc2CampaignAdapter, Mc2CampaignBackend, Mc2CampaignInputs, default_catalog,
    load_mc2_campaign,
};
use super::*;
use crate::game_session::GameSession;
use std::{path::PathBuf, sync::Arc};

#[test]
fn held_buttons_follow_the_current_physical_holder_mode() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2");
    let definition = Arc::new(load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap());
    let held = GameCommand { cast_left_held: true, ..GameCommand::default() };
    let press = GameCommand { cast_left: true, ..GameCommand::default() };
    for tier in 0_u8..=1 {
        let mut session = GameSession::open(
            &Mc2CampaignAdapter, definition.clone(), 913, Mc2CampaignInputs::new(&root),
        ).unwrap();
        if tier == 1 {
            session.backend_mut().campaign.simulation_mut()
                .apply_carried_spell_progression(&[crate::native_world::CarriedSpellProgress {
                    family: 0,
                    persistent_experience: crate::level_definition::SPELL_TIER_THRESHOLDS[0][1],
                    runtime_experience: 0,
                    unlocked_tier: 1,
                    selected_tier: 1,
                }]).unwrap();
        }
        let shared = session.backend().campaign.simulation().shared_spells();
        let slot = shared.local_player().enabled_spell_holders[0];
        assert_ne!(slot, 0, "ordinary startup provides the Fireball holder");
        assert_eq!(shared.local_player().left_spell_slot_raw, 0);
        assert_eq!(acquired_holder(shared, 0).unwrap().byte_3b, 1 - tier);
        if tier == 0 {
            let mut source = acquired_holder(shared, 0).unwrap().clone();
            source.byte_3b = 2;
            source.active_value = 1;
            assert!(held_input_continues(&source), "the source accepts any mode other than one");
        }
        assert_eq!(session.backend().campaign_player_command(&held).unwrap().flags as u8 & 0x10, 0,
            "holding alone cannot arm an inactive holder");
        session.step(guard(&session), press.clone()).unwrap();
        assert!(acquired_holder(session.backend().campaign.simulation().shared_spells(), 0)
            .unwrap().active_value > 0, "the real click arms tier {tier}");
        assert_eq!(session.backend().campaign_player_command(&held).unwrap().flags as u8 & 0x10,
            if tier == 0 { 0 } else { 0x10 }, "held input follows the live source mode");
        for _ in 0..16 {
            session.step(guard(&session), GameCommand::default()).unwrap();
        }
        assert_eq!(session.backend().campaign_player_command(&held).unwrap().flags as u8 & 0x10, 0,
            "holding alone does not restart an expired spell");
    }
    let encoded = serde_json::to_value(GameCommand::default()).unwrap();
    assert!(encoded.get("cast_left_held").is_none() && encoded.get("cast_right_held").is_none(),
        "neutral legacy commands retain their serialized shape");
}

#[test]
fn cave_in_command_and_carry_use_the_same_closed_semantic_binding() {
    let id = SemanticId::parse("spell.cave_in").unwrap();
    assert_eq!(semantic_spell_kind(&id), Some(SpellKind::CaveIn));
    assert_eq!(mc2_spell_family(SpellKind::CaveIn), Some(25));
    assert_eq!(mc2_spell_kind_for_family(25), Some(SpellKind::CaveIn));
    assert!(SOURCE_SPELL_INDEX_MAP.contains(&25));
    assert_eq!(format!("spell.{}", SpellKind::CaveIn.as_str()), id.as_str());

    for (id, kind, family) in [
        ("spell.summon_army", SpellKind::SummonArmy, 19),
        ("spell.magic_mine", SpellKind::MagicMine, 23),
        ("spell.alliance", SpellKind::Alliance, 24),
    ] {
        let id = SemanticId::parse(id).unwrap();
        assert_eq!(semantic_spell_kind(&id), Some(kind));
        assert_eq!(mc2_spell_family(kind), Some(family));
        assert_eq!(mc2_spell_kind_for_family(family), Some(kind));
        assert!(SOURCE_SPELL_INDEX_MAP.contains(&family));
    }

    for kind in SpellKind::ALL {
        let id = kind.semantic_id();
        let family = mc2_spell_family(kind).expect("supported original family");
        assert_eq!(semantic_spell_kind(&id), Some(kind));
        assert_eq!(mc2_spell_kind_for_family(family), Some(kind));
        assert_eq!(
            crate::campaign::mc2_level_definition::Mc2LevelDefinition::authored_kind(15, family),
            Some(crate::level_definition::LevelEntityKind::SpellPickup(kind)),
        );
        assert!(SOURCE_SPELL_INDEX_MAP.contains(&family));
        for tier in 0..3 {
            assert!(crate::spell_activation::spell_tier_profile(family, tier).is_some());
        }
        let saved = serde_json::to_string(&kind).unwrap();
        assert_eq!(saved, format!("\"{}\"", kind.as_str()));
        assert_eq!(serde_json::from_str::<SpellKind>(&saved).unwrap(), kind);
    }

    for unsupported in ["spell.family25", "spell.cavein", "spell.cave_in.projectile"] {
        let id = SemanticId::parse(unsupported).unwrap();
        assert_eq!(semantic_spell_kind(&id), None);
    }
}

#[test]
fn beyond_sight_public_pickup_readiness_cast_and_failed_gate() {
    let root = std::env::var_os("MC_CAMPAIGN_PACKAGE").map_or_else(
        || {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2")
        },
        PathBuf::from,
    );
    let definition = Arc::new(load_mc2_campaign(&root, &default_catalog().unwrap()).unwrap());
    let mut session = GameSession::open(
        &Mc2CampaignAdapter,
        definition,
        912,
        Mc2CampaignInputs::new(&root),
    )
    .unwrap();
    let (slot, position, parent) = {
        let simulation = session.backend().campaign.simulation();
        let pickup = simulation
            .shared_spells()
            .pickups()
            .iter()
            .find(|holder| holder.model == 12 && holder.action == 37)
            .expect("ordinary Beyond Sight pickup from the owner package");
        (pickup.index, pickup.position, simulation.state.entity_index)
    };
    session
        .backend_mut()
        .campaign
        .simulation_mut()
        .set_entity_position(parent, position)
        .unwrap();
    for _ in 0..2 {
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
    }
    let spell = |session: &GameSession<Mc2CampaignBackend>| {
        session
            .snapshot()
            .value
            .player_spells
            .into_iter()
            .find(|spell| spell.id.as_str() == "spell.beyond_sight")
            .unwrap()
    };
    let acquired = spell(&session);
    assert!(acquired.acquired);
    let help = acquired.menu_help.as_ref().expect("source menu help binding");
    assert!(help.is_standard);
    assert_eq!(help.title_records, [223, 224, 225]);
    assert_eq!(help.castle_blocked, [false, true, true]);
    let before = session.snapshot();
    assert_eq!(before, session.snapshot(), "help observations cannot advance source state");
    let rendered = session.backend().render_observation();
    assert_eq!(rendered.player_spells, before.value.player_spells);
    assert!(before.value.spell_menu_has_any_spell);
    assert_eq!(rendered.spell_menu_has_any_spell, before.value.spell_menu_has_any_spell);
    assert_eq!(rendered.spell_menu_wizard_colors, before.value.spell_menu_wizard_colors);
    assert!(!rendered.spell_menu_panels_opaque, "actual Day source panels blend");
    assert_eq!(rendered.spell_menu_panels_opaque, before.value.spell_menu_panels_opaque);
    for row in &before.value.player_spells {
        assert!(row.menu_help.is_some(), "every physical menu category has native metadata");
    }
    assert_eq!(
        (acquired.tier, acquired.unlocked_tier, acquired.mana_cost),
        (0, 0, 10_000)
    );
    for tier in [1, 2] {
        let rejected = session.step(
            guard(&session),
            GameCommand {
                assign_spell: Some(sim_session::SpellAssignment {
                    spell_id: acquired.id.clone(),
                    tier,
                    hand: sim_session::SpellAssignmentHand::Left,
                    holder_actor: acquired.holder_actor,
                }),
                ..GameCommand::default()
            },
        );
        assert!(rejected.is_err(), "unearned tier {tier} must remain locked");
    }
    session
        .step(
            guard(&session),
            GameCommand {
                assign_spell: Some(sim_session::SpellAssignment {
                    spell_id: acquired.id.clone(),
                    tier: 0,
                    hand: sim_session::SpellAssignmentHand::Left,
                    holder_actor: acquired.holder_actor,
                }),
                ..GameCommand::default()
            },
        )
        .unwrap();
    let simulation = session.backend_mut().campaign.simulation_mut();
    let castle = simulation
        .fixture_world_objects_mut()
        .build_castle(crate::Position::default(), parent)
        .unwrap();
    assert!(
        simulation
            .fixture_world_objects_mut()
            .set_castle_mana_prerequisite_for_test(castle, 10_000)
    );
    // Controlled resource boundary; no acquired/unlocked state is injected.
    let set_mana = |simulation: &mut crate::native_world::Mc2Simulation, mana: i32| {
        let entity = &mut simulation.arena.entities[usize::from(parent)];
        entity.mana = mana;
        entity.record[148..152].copy_from_slice(&mana.to_le_bytes());
        simulation
            .fixture_shared_spells_mut()
            .set_local_player_mana_for_test(mana);
        if let Some(fire) = simulation
            .session
            .state
            .live
            .core
            .context
            .spell_fire
            .as_mut()
        {
            fire.caster.mana = mana;
        }
    };
    set_mana(simulation, acquired.mana_cost - 1);
    assert_eq!(
        spell(&session).availability,
        SpellAvailability::InsufficientMana
    );
    session
        .step(
            guard(&session),
            GameCommand {
                select_spell: Some(acquired.id.clone()),
                ..GameCommand::default()
            },
        )
        .expect("source selection does not require enough mana to cast");
    assert!(spell(&session).selected, "the live low-mana holder remains selectable");
    assert!(!spell(&session).menu_help.unwrap().mana_unavailable,
        "idle source68D50 omits the fresh-pulse cost check; activation readiness does not");
    set_mana(session.backend_mut().campaign.simulation_mut(), -1);
    assert!(spell(&session).menu_help.unwrap().mana_unavailable,
        "source68D50 always rejects negative caster mana");
    set_mana(
        session.backend_mut().campaign.simulation_mut(),
        acquired.mana_cost + 1_000,
    );
    assert_eq!(spell(&session).availability, SpellAvailability::Ready);
    assert!(!spell(&session).menu_help.unwrap().mana_unavailable);
    session
        .step(
            guard(&session),
            GameCommand {
                select_spell: Some(acquired.id),
                cast_selected: true,
                ..GameCommand::default()
            },
        )
        .unwrap();
    assert_eq!(spell(&session).availability, SpellAvailability::Active);
    assert_eq!(
        session.backend().campaign.simulation().arena.entities[usize::from(slot)]
            .active_value,
        151
    );
    set_mana(session.backend_mut().campaign.simulation_mut(), 0);
    session
        .step(guard(&session), GameCommand::default())
        .unwrap();
    let ended = spell(&session);
    assert!(ended.acquired, "expired holders remain in inventory");
    assert_eq!(ended.availability, SpellAvailability::InsufficientMana);
    assert_eq!(
        session.backend().campaign.simulation().arena.entities[usize::from(slot)]
            .active_value,
        0
    );

    // Use the ordinary mark command on the acquired holder. Cycling is a
    // source selection action and remains valid when the caster lacks mana.
    session
        .step(
            guard(&session),
            GameCommand {
                mark_spell: Some(sim_session::SpellMark {
                    spell_id: ended.id.clone(),
                    hand: sim_session::SpellMarkHand::Right,
                    holder_actor: ended.holder_actor,
                }),
                ..GameCommand::default()
            },
        )
        .unwrap();
    set_mana(session.backend_mut().campaign.simulation_mut(), 0);
    assert_eq!(spell(&session).availability, SpellAvailability::InsufficientMana);
    let marked = session.snapshot();
    let right_marked: Vec<_> = marked.value.player_spells.iter()
        .filter(|row| row.acquired && row.marked_hand == sim_session::SpellMarkHand::Right)
        .collect();
    assert_eq!(right_marked.len(), 1, "the actual fixture has one live right-hand mark");
    assert_eq!(right_marked[0].id, ended.id);
    let cycle = GameCommand {
        longitudinal: sim_session::LongitudinalControl::Accelerate,
        cycle_marked_spell: Some(sim_session::MarkedSpellCycle {
            hand: sim_session::SpellAssignmentHand::Right,
            direction: sim_session::SpellCycleDirection::Next,
        }),
        ..GameCommand::default()
    };
    let live_cycle = session.backend().campaign_player_command(&cycle).unwrap();
    assert_eq!(live_cycle.opcode, 32, "low mana does not block source cycling");
    assert_eq!(live_cycle.argument_1, SOURCE_SPELL_INDEX_MAP.iter()
        .position(|&family| family == 12).unwrap() as i8);
    assert_eq!(live_cycle.flags & 1, 1, "cycling retains ordinary movement input");
    assert_eq!(session.snapshot(), marked, "translating a cycle cannot advance state");

    // Controlled stale-reference boundary from the existing source-arena
    // reuse check: preserve the row bytes but advance its incarnation.
    // This does not claim that ordinary play reached this exact geometry.
    {
        let simulation = session.backend_mut().campaign.simulation_mut();
        let arena = &mut simulation.session.state.live.arena;
        let old = arena.handle(slot).expect("the acquired Beyond Sight holder is live");
        let payload = arena.entities[usize::from(slot)].clone();
        arena.entities[usize::from(slot)].reclaim_source_row();
        arena.objects.release_slot(slot, None);
        assert_eq!(arena.objects.allocate_slot(), Some(slot));
        arena.entities[usize::from(slot)] = payload;
        let replacement = arena.handle(slot).expect("the numeric slot was reused");
        assert_ne!(replacement.generation, old.generation);
        assert!(arena.resolve(old).is_none());
    }
    assert!(session.backend().campaign.simulation().current_beyond_sight_holder().is_none());
    let before_stale = session.snapshot();
    let stale = spell(&session);
    assert!(!stale.acquired);
    assert_eq!(stale.availability, SpellAvailability::InvalidHolder);
    assert!(stale.holder_actor.is_none());
    assert_eq!(stale.marked_hand, sim_session::SpellMarkHand::Right,
        "the remembered source mark survives holder reuse");
    let stale_cycle = session.backend().campaign_player_command(&cycle).unwrap();
    assert_eq!(stale_cycle, super::super::campaign_player_command(&cycle),
        "no live marked holder leaves the complete incoming input unchanged");
    assert_eq!(session.snapshot(), before_stale, "stale cycling is read-only");
    let rejected = session.step(
        guard(&session),
        GameCommand {
            select_spell: Some(stale.id.clone()),
            ..GameCommand::default()
        },
    );
    assert!(rejected.is_err(), "an advertised stale holder cannot be selected");
    assert_eq!(session.snapshot(), before_stale, "stale selection is atomic");
    let rejected = session.step(
        guard(&session),
        GameCommand {
            assign_spell: Some(sim_session::SpellAssignment {
                spell_id: stale.id.clone(),
                tier: 0,
                hand: sim_session::SpellAssignmentHand::Left,
                holder_actor: None,
            }),
            ..GameCommand::default()
        },
    );
    assert!(rejected.is_err(), "semantic-only assignment cannot revive a stale holder");
    assert_eq!(session.snapshot(), before_stale, "stale assignment is atomic");
    let rejected = session.step(
        guard(&session),
        GameCommand {
            mark_spell: Some(sim_session::SpellMark {
                spell_id: stale.id,
                hand: sim_session::SpellMarkHand::Left,
                holder_actor: None,
            }),
            ..GameCommand::default()
        },
    );
    assert!(rejected.is_err(), "semantic-only marking cannot revive a stale holder");
    assert_eq!(session.snapshot(), before_stale, "stale marking is atomic");
}

#[test]
fn spell_readiness_checks_the_live_castle_price_at_every_tier() {
    use crate::{Position, spell_activation::spell_tier_profile, world::terrain::cave_features::new_event};
    use sim_session::SpellAvailability::{InsufficientMana, InvalidCaster, Ready};

    let origin = Position { x: 0, y: 0, z: 0 };
    let mut caster = new_event(1, 0, origin);
    caster.class = 3;
    caster.life = 10_000;
    let mut holder = new_event(2, 0, origin);
    holder.class = 15;
    holder.record[44..46].copy_from_slice(&caster.index.to_le_bytes());
    for &(family, _, _) in &MC2_SPELL_BINDINGS {
        holder.model = family;
        for tier in 0..=2 {
            let rule = spell_tier_profile(family, tier).unwrap();
            holder.level_gate = tier as i8;
            holder.max_mana = rule.max_mana;
            holder.activation_value = rule.word_0x30;
            holder.mana_regen = rule.mana_regen;
            let price = rule.mana_regen;
            caster.mana = rule.max_mana;
            let status = |parent, bank| emission_availability(&holder, parent, bank);
            if price == 0 {
                assert_eq!(status(Some(&caster), None), Ready, "{family}/{tier}");
                continue;
            }
            assert_eq!(status(None, Some(price)), InvalidCaster, "{family}/{tier}");
            assert_eq!(status(Some(&caster), None), InsufficientMana, "{family}/{tier}");
            assert_eq!(status(Some(&caster), Some(price - 1)), InsufficientMana, "{family}/{tier}");
            assert_eq!(status(Some(&caster), Some(price)), Ready, "{family}/{tier}");
            caster.mana -= 1;
            assert_eq!(
                emission_availability(&holder, Some(&caster), Some(price)),
                InsufficientMana,
                "{family}/{tier}",
            );
        }
    }
}
