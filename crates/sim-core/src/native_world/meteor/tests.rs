use super::*;
use crate::native_world::ENTITY_DRAW_DISABLED_BIT;

/// Reuse the existing spell-owner fixture for boundary cases. The separate
/// ordinary Mission4 group/pickup regression owns the authored reward proof.
fn ready_holder() -> (super::super::Mc2Simulation, u16, u16) {
    let mut session = super::super::tests::level_two_campaign_session();
    let live = &mut session.session.state.live;
    let tier = RULES.tiers[0];
    assert_eq!(
        RULES.tiers.map(|tier| (
            tier.damage,
            tier.mana_cost,
            tier.castle_mana_required,
            tier.cooldown
        )),
        [
            (4000, 6000, 40000, 3),
            (8000, 10000, 80000, 7),
            (16000, 20000, 150000, 11),
        ],
        "family9 uses the three owner SPELLS.DAT rows"
    );
    let parent = live.core.state.entity_index;
    let slot = live
        .shared_spells
        .pickups()
        .iter()
        .find(|row| row.model == 3)
        .unwrap()
        .index;
    let holder = live.shared_spells.pickup_mut(slot).unwrap();
    holder.model = 9;
    holder.record[68] = 9;
    holder.set_source_action(27);
    holder.active_value = 0;
    put(holder, 50, 0);
    holder.apply_nyphur_spell_profile(
        crate::spell_activation::spell_tier_profile(9, 0).unwrap(),
        0,
    );
    holder.active_value = holder.activation_value as i16;
    put(holder, 50, holder.activation_value);
    put(holder, 44, parent);
    holder.set_control_flags(holder.control_flags & !ENTITY_DRAW_DISABLED_BIT);
    live.arena.entities[usize::from(parent)].set_mana(tier.mana_cost);
    assert!(live.arena.entities[usize::from(parent)].mana >= tier.mana_cost);
    assert!(live.arena.entities[usize::from(parent)].mana_regen >= 0);
    (session, slot, parent)
}

fn exhaust(arena: &mut SourceArena) {
    for row in &mut arena.entities {
        row.set_control_flags(row.control_flags & !crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG);
    }
    arena.objects.exhaust_new_event_capacity_for_test();
    arena.rebuild_source_free_arena();
}

/// Continue a real publicly cast flyer in a cloned session, then visit the
/// existing configured held-water callback without seeding source scratch.
fn public_meteor_feeds_configured_held_water(
    simulation: &super::super::Mc2Simulation,
    flyer: crate::campaign::source_arena::SourceEntityHandle,
) {
    use crate::native_world::{creatures::creature_21, source_target};
    let mut probe = simulation.clone();
    let particles = probe.session.definition.presentation.particles.to_vec();
    let live = &mut probe.session.state.live;
    assert_eq!(live.arena.handle(flyer.source_slot), Some(flyer),
        "the public Meteor generation is still current");
    let original = live.arena.entities[usize::from(flyer.source_slot)].clone();
    assert_eq!((original.class, original.model, original.action), (9, 3, 3));

    // This actor state and water tile are explicit exception controls. The
    // Meteor itself is the actual acquired, publicly produced generation.
    let mut landing = original.position;
    landing.x = landing.x.wrapping_add(0x4000);
    landing.y = landing.y.wrapping_add(0x3000);
    let tile = crate::native_world::terrain_index(landing.x.to_be_bytes()[0], landing.y.to_be_bytes()[0]);
    live.terrain.planes.terrain_types[tile] = 0;
    landing.z = live.terrain.ground_height(landing);
    let actor = creature_21::mc2::allocate_authored(
        &mut live.arena, &mut live.core.runtime, &mut live.terrain, &particles,
        landing, crate::level_definition::CREATURE21_CLASS_PROPERTIES.max_life, None, 65000,
    ).unwrap().expect("configured held-water actor has source capacity");
    {
        let row = &mut live.arena.entities[usize::from(actor)];
        row.set_source_action(169);
        row.set_phase(1);
        row.record[74] = 8;
        row.set_control_flags(row.control_flags | 0x800);
    }
    let prior = live.terrain.source_predicted_position();
    let context = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
    let outcome = super::step_projectile(
        &mut live.arena, &mut live.terrain, &particles, flyer.source_slot, None, context,
    ).expect("the actual Meteor generation runs its source callback");
    assert!(outcome.impact_slot.is_none(), "the sampled public Meteor is still flying");
    assert_eq!(live.arena.handle(flyer.source_slot), Some(flyer));
    let flyer_after = &live.arena.entities[usize::from(flyer.source_slot)];
    assert!(flyer_after.active && !flyer_after.drawing_disabled(),
        "the sampled source visit must be an actual no-hit flight");
    let moved = flyer_after.position;
    assert_ne!((moved.x, moved.y), (original.position.x, original.position.y));
    let ground = live.terrain.ground_height(moved);
    let expected = Position { z: ground, ..moved };
    assert_eq!(live.terrain.ceiling_height(moved), None, "the Level2 owner map is outdoor");
    assert_eq!(live.terrain.source_predicted_position(), expected,
        "the real no-hit Meteor writes moved XY and terrain-probe Z");
    assert_ne!(expected, prior, "the actual Meteor callback changed shared scratch");

    let old_splashes = live.arena.objects.authored_model5_water_splashes.iter()
        .map(|row| (row.source_entity_index, live.arena.slot_generation(row.source_entity_index)))
        .collect::<std::collections::BTreeSet<_>>();
    let mut families = std::array::from_fn(|_| Vec::new());
    families[21].push(actor);
    creature_21::mc2::step_row(
        &mut live.arena, &mut live.core.runtime, &mut live.terrain, &particles,
        actor, &[], &families, context,
    ).expect("configured held-water actor runs its source callback");
    assert_eq!(live.terrain.source_predicted_position(), expected,
        "held ground movement leaves the actual Meteor's scratch untouched");
    let splash = live.arena.objects.authored_model5_water_splashes.iter().find(|row|
        row.active && !old_splashes.contains(&(row.source_entity_index,
            live.arena.slot_generation(row.source_entity_index))))
        .expect("real 10/5 splash is constructed by the held-water callback");
    assert_eq!((splash.position.x, splash.position.y), (expected.x, expected.y));
    assert_eq!(splash.position.z, live.terrain.ground_height(expected));
    assert_ne!((splash.position.x, splash.position.y), (landing.x, landing.y));
}

#[test]
fn authored_meteor_pickup_and_public_hand_reach_scheduled_impact_and_damage() {
    use crate::PlayerCommand;
    use crate::campaign::{CampaignSession, spec::CampaignSelection, test_fixtures::ordinary_package};
    use crate::native_world::{Mc2DispatchEvent, area_damage, source_target};

    let source_package = std::env::var_os("MC_METEOR_LEVEL6_PACKAGE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| ordinary_package(6));
    let mut source = CampaignSession::open(source_package, CampaignSelection::ordinary(6).unwrap())
        .expect("unfiltered Level6 owner campaign opens");
    let player = source.simulation().state.entity_index;
    let pickup = source.simulation().shared_spells().pickups().iter()
        .find(|row| row.index == 5 && (row.class, row.model, row.action) == (15, 9, 28))
        .expect("actual initial Level6 slot5 is the Meteor pickup").index;
    for _ in 0..16 {
        let simulation = source.simulation_mut();
        let position = simulation.entities()[usize::from(pickup)].position;
        simulation.set_entity_position(player, position).unwrap();
        simulation.step_outer_turn(PlayerCommand::default(), 0);
        assert!(simulation.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
            "actual Level6 pickup dispatch: {:?}", simulation.dispatch_events());
        if simulation.shared_spells().local_player().enabled_spell_holders[9] != 0 { break; }
    }
    assert_eq!(source.simulation().shared_spells().local_player().enabled_spell_holders[9],
        pickup, "ordinary overlap acquires the actual Meteor pickup");
    let learned = source.simulation().shared_spells().local_player().enabled_spell_holders
        .iter().enumerate().filter_map(|(family, holder)| (*holder != 0).then_some(family as u8))
        .collect::<Vec<_>>();

    for tier in 0_u8..=2 {
        let mut campaign = CampaignSession::open(ordinary_package(2), CampaignSelection::LEVEL2)
            .expect("unfiltered Level2 target campaign opens");
        assert_eq!(campaign.rebuild_for_spell_carry(&learned, Some(9)).unwrap(), Some(9));
        let simulation = campaign.simulation_mut();
        let caster = simulation.state.entity_index;
        let rule = RULES.tiers[usize::from(tier)];
        for (stage, footprint) in crate::native_world::campaign_castle_stage_footprints().unwrap() {
            simulation.fixture_world_objects_mut().set_castle_stage_footprint(stage, footprint);
        }
        let castle_site = (1_u16..32).flat_map(|y| (1_u16..32).map(move |x| Position {
            x: x * 2048, y: y * 2048, z: 0,
        })).find(|position| !simulation.world_objects().castle_projectile_site_blocked(
            *position, simulation.entities(), simulation.canonical_terrain()))
            .expect("owner terrain has a normal Castle site");
        let castle = simulation.fixture_world_objects_mut().build_castle(castle_site, caster)
            .expect("normal Castle constructor");
        assert!(simulation.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(
            castle, rule.castle_mana_required + 50_000));
        simulation.fixture_shared_spells_mut().award_spell_experience(caster, 9, 5_000);
        {
            let live = &mut simulation.session.state.live;
            let parent = &mut live.arena.entities[usize::from(caster)];
            parent.max_mana = rule.mana_cost + 10_000;
            parent.record[144..148].copy_from_slice(&parent.max_mana.to_le_bytes());
            parent.set_mana(parent.max_mana);
            parent.set_mana_regen(0);
            let parent = parent.clone();
            live.shared_spells.sync_player_entity_from_authority(&parent);
            live.shared_spells.player_mana = parent.mana;
            live.shared_spells.caster.mana = parent.mana;
            live.shared_spells.sync_typed_spell_parent_caches_from_player_entity();
            if let Some(fire) = live.core.context.spell_fire.as_mut() { fire.caster.mana = parent.mana; }
        }
        let ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|family| *family == 9).unwrap() as i8;
        simulation.step_outer_turn(PlayerCommand { opcode: 31, argument_1: ui,
            argument_2: tier as i8, ..Default::default() }, 0);
        let holder = simulation.shared_spells().local_player().enabled_spell_holders[9];
        assert_ne!(holder, 0);
        assert_eq!(simulation.shared_spells().pickup(holder).unwrap().level_gate, tier as i8);

        let (target, origin, yaw, aim) = simulation.goats().iter().filter(|goat| goat.life > 0)
            .flat_map(|goat| [0_i16, 512, 1024, 1536].into_iter().map(move |yaw| (goat, yaw)))
            .find_map(|(goat, yaw)| {
                let mut origin = goat.position;
                move_entity(&mut origin, yaw.wrapping_add(1024) & 2047, 0, 2048);
                let terrain = simulation.canonical_terrain();
                let ground = terrain.ground_height(goat.position);
                let maximum = (0..=8).map(|step| {
                    let mut point = origin;
                    move_entity(&mut point, yaw, 0, step * 256);
                    terrain.ground_height(point)
                }).max().unwrap();
                if terrain.material_mask(goat.position) == 1 || maximum > ground.wrapping_add(1024) {
                    return None;
                }
                origin.z = maximum.wrapping_add(768);
                Some((goat.entity_index, origin, yaw, Position { z: ground, ..goat.position }))
            }).expect("an actual Goat has an open approach");
        let target_handle = simulation.source_arena().handle(target).unwrap();
        simulation.set_entity_position(caster, origin).unwrap();
        simulation.state.actual_speed = 0;
        simulation.state.target_speed = 0;
        let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(origin, aim);
        simulation.set_level2_player_aim_for_test(yaw, pitch);
        let life_before = {
            let live = &simulation.session.state.live;
            source_target::read(&live.arena,
                source_target::Context::from_ordinary(&live.goats, &live.ordinary), target)
                .unwrap().unwrap().life
        };
        let xp_before = simulation.shared_spells().spell_experience()[9];
        let mut prior_mana = simulation.entities()[usize::from(caster)].mana;
        let mut charged = false;
        let mut flyer = None;
        let mut impact = None;
        let mut hidden = [false; 2];
        let mut reclaimed = [false; 2];
        let mut previous_phase = [None; 2];
        let mut phase_advanced = [false; 2];
        let mut presented = false;
        let mut damage = false;
        let mut sound = [false; 2];
        let mut scratch_consumer = false;
        let mut first_visual = None;
        let mut peak_width = 0;
        let audio_start = simulation.effect_journal().cursor(0).next_sequence;
        area_damage::start_effect_damage_trace(target);
        for turn in 0..100 {
            simulation.step_outer_turn(if turn == 0 {
                PlayerCommand { flags: 0x10, ..Default::default() }
            } else { PlayerCommand::default() }, 0);
            assert!(simulation.dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "tier{tier} Meteor dispatch: {:?}", simulation.dispatch_events());
            let live = &simulation.session.state.live;
            let mana = live.arena.entities[usize::from(caster)].mana;
            charged |= prior_mana - mana == rule.mana_cost;
            prior_mana = mana;
            for row in live.arena.entities.iter().filter(|row| row.active && row.source_id == caster) {
                if (row.class, row.model, row.action) == (9, 3, 3) {
                    flyer.get_or_insert((row.index, live.arena.slot_generation(row.index)));
                    assert_eq!(row.subspell_index, rule.damage);
                }
                if (row.class, row.model, row.action) == (10, 17, 17) {
                    impact.get_or_insert((row.index, live.arena.slot_generation(row.index)));
                    first_visual.get_or_insert_with(|| row.meteor_visual());
                    let pulse = live.arena.objects.authored_model17.iter()
                        .find(|s| s.active && s.source_entity_index == row.index).unwrap();
                    peak_width = peak_width.max(pulse.shift_rot_x);
                    assert_eq!(row.subspell_index, rule.damage);
                }
            }
            for (i, saved) in [flyer, impact].into_iter().enumerate() {
                if let Some((slot, generation)) = saved {
                    let same = live.arena.slot_generation(slot) == generation;
                    let current = source_target::read(&live.arena,
                        source_target::Context::from_ordinary(&live.goats, &live.ordinary), slot)
                        .unwrap().unwrap();
                    hidden[i] |= same && current.active && current.drawing_disabled();
                    if same && current.active {
                        let phase = if i == 0 {
                            live.arena.entities[usize::from(slot)].phase
                        } else {
                            live.arena.objects.authored_model17.iter()
                                .find(|row| row.active && row.source_entity_index == slot)
                                .expect("the current impact owns its phase").phase
                        };
                        if let Some(previous) = previous_phase[i] {
                            assert_eq!(phase, u8::wrapping_add(previous, 1),
                                "tier{tier} source phase advances once per live visit for carrier{i}");
                            phase_advanced[i] = true;
                        }
                        previous_phase[i] = Some(phase);
                    }
                    reclaimed[i] |= !same || live.arena.free_source_slots().contains(&slot);
                }
            }
            if live.arena.resolve(target_handle).is_some() {
                let view = source_target::read(&live.arena,
                    source_target::Context::from_ordinary(&live.goats, &live.ordinary), target)
                    .unwrap().unwrap();
                damage |= view.life < life_before && simulation.goats().iter().any(|goat| {
                    goat.entity_index == target && (goat.current_attacker == caster as i16
                        || goat.kill_credit_entity == caster as i16)
                });
            }
            for event in &live.shared_spells.events {
                if let crate::FlightEvent::PrepareSound { entity_index, sound_id, .. } = event {
                    sound[0] |= *entity_index == caster && *sound_id == 15;
                    sound[1] |= *sound_id == 30 && impact.is_some_and(|(slot, _)| slot == *entity_index);
                }
            }
            for view in simulation.campaign_entity_presentations(0).unwrap() {
                if flyer.is_some_and(|(slot, generation)| view.entity_index == slot
                    && live.arena.slot_generation(slot) == generation) {
                    assert_eq!((view.source_id, view.render_parameter_index), (caster, 76));
                    assert_eq!(view.base_tmap, simulation.session.definition.presentation.particles[76].base_tmap);
                    presented = true;
                }
            }
            if tier == 0 && !scratch_consumer
                && let Some((slot, generation)) = flyer
                && simulation.source_arena().handle(slot).is_some_and(|handle|
                    handle.generation == generation && simulation.entities()[usize::from(slot)].active
                        && !simulation.entities()[usize::from(slot)].drawing_disabled())
            {
                public_meteor_feeds_configured_held_water(simulation,
                    crate::campaign::source_arena::SourceEntityHandle { source_slot: slot, generation });
                scratch_consumer = true;
            }
            if reclaimed.iter().all(|done| *done) { break; }
        }
        let receipts = area_damage::take_effect_damage_trace();
        let impact_damage = receipts.iter().any(|receipt| receipt.pulse.owner == caster
            && receipt.pulse.payload == rule.damage / u16::from(rule.impact_duration)
            && receipt.mailbox_after.is_some_and(|(damage, owner)| damage > 0 && owner == caster)
            && receipt.hit_count.is_some_and(|hits| hits > 0));
        assert!(charged && presented && damage && impact_damage,
            "tier{tier}: charge={charged} sprite={presented} target={damage} pulse={impact_damage} flyer={flyer:?} impact={impact:?} receipts={receipts:?}");
        assert!(peak_width > 0);
        assert_eq!(first_visual, Some((tier + 1, peak_width as u16)),
            "a renderer seeing only the first impact must still get the full live reach");
        assert!(tier != 0 || scratch_consumer, "actual public Meteor feeds the held-water consumer");
        assert!(simulation.shared_spells().spell_experience()[9] > xp_before, "Meteor damage awards XP");
        assert_eq!(hidden, [true; 2], "flyer and impact hide before reclaim");
        assert_eq!(reclaimed, [true; 2], "flyer and impact reach following reclaim");
        assert_eq!(phase_advanced, [true; 2], "both source carriers advance through normal visits");
        assert_eq!(sound, [true; 2], "launch and impact sounds reach presentation");
        for (emitter, sound_id) in [(caster, 15), (impact.expect("real impact").0, 30)] {
            let published = simulation.effect_journal().records().iter().filter(|record|
                record.sequence >= audio_start && matches!(record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(crate::FlightEvent::PrepareSound {
                        entity_index, player_index: -1, sound_id: sound, ..
                    }) if entity_index == emitter && sound == sound_id)).collect::<Vec<_>>();
            assert_eq!(published.len(), 1, "one Meteor sound{sound_id} reaches the journal");
            assert!(published[0].audio.is_some(), "the real Meteor sound{sound_id} has prepared audio");
        }
    }
}

#[test]
fn meteor_common_constructor_preserves_tiers_and_source_position_alias() {
    let (session, holder_slot, parent) = ready_holder();
    let particles = session.session.definition.presentation.particles.clone();
    let live = &session.session.state.live;
    let position = Position { x: 0x4000, y: 0x5000, z: 1200 };
    for tier in 0..3_u8 {
        let mut arena = live.arena.clone();
        let mut terrain = live.terrain.clone();
        let slot = construct(&mut arena, &mut terrain, &particles, position, None, 20, tier)
            .unwrap()
            .expect("source constructor allocates its ordinary flyer");
        let row = &arena.entities[usize::from(slot)];
        let rule = RULES.tiers[usize::from(tier)];
        assert_eq!((row.class, row.model, row.action), (9, 3, 3));
        assert_eq!((row.position, row.actual_speed), (position, RULES.projectile_speed + 20));
        assert_eq!((row.subspell_index, row.record[74]), (rule.damage, rule.impact_duration));
        assert_eq!((row.record[71], row.record[72], row.particle_parameter_index), (10, 17, Some(76)));
        assert_eq!((row.source_id, word(row, 42), word(row, 154)), (slot, 0, 0));
        assert_eq!(arena.objects.source_rng.get(&slot), Some(&row.entity_rng));

        let mut arena = live.arena.clone();
        let mut terrain = live.terrain.clone();
        let mut holder = live.shared_spells.pickup(holder_slot).unwrap().clone();
        holder.active_value = 0;
        put(&mut holder, 50, 0);
        holder.apply_nyphur_spell_profile(
            crate::spell_activation::spell_tier_profile(9, tier).unwrap(),
            tier,
        );
        arena.entities[usize::from(holder_slot)] = holder;
        let player_shot = launch(
            &mut arena, &mut terrain, &particles, holder_slot, parent, CastInput::default(),
            None,
        ).unwrap().expect("ordinary player launch allocates its flyer");
        let row = &arena.entities[usize::from(player_shot)];
        assert_eq!((row.subspell_index, row.record[74]), (rule.damage, rule.impact_duration));
        assert_eq!((row.source_id, word(row, 42)), (parent, holder_slot));
    }

    let mut arena = live.arena.clone();
    let mut terrain = live.terrain.clone();
    let before = arena.objects.free_slot_count();
    assert!(construct(&mut arena, &mut terrain, &particles, position, None, 0, 3).is_err());
    assert_eq!(arena.objects.free_slot_count(), before);
    exhaust(&mut arena);
    assert_eq!(construct(&mut arena, &mut terrain, &particles, position, None, 0, 0).unwrap(), None);

    // Adversarial allocator boundary: the position pointer addresses the
    // replacement slot itself. The source clears that row before copying it.
    let flags = arena.entities[usize::from(parent)].control_flags;
    let pointed_position = arena.entities[usize::from(parent)].position;
    arena.entities[usize::from(parent)]
        .set_control_flags(flags | crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG);
    arena.rebuild_source_free_arena();
    let slot = construct(&mut arena, &mut terrain, &particles, pointed_position, Some(parent), 0, 0)
        .unwrap()
        .expect("frozen replacement cursor admits the pointed source row");
    assert_eq!(slot, parent);
    assert_eq!(arena.entities[usize::from(slot)].position, Position::default());
    assert_eq!(arena.entities[usize::from(slot)].subspell_index, RULES.tiers[0].damage);
}

#[test]
fn meteor_admission_uses_source_parent_and_castle_thresholds() {
    let (session, slot, parent_slot) = ready_holder();
    let live = &session.session.state.live;
    let holder = live.shared_spells.pickup(slot).unwrap();
    let mut parent = live.arena.entities[usize::from(parent_slot)].clone();
    let first_pulse = holder.activation_value as i16;
    let castle = holder.mana_regen;
    assert_eq!(admission(holder, &parent, Some(castle), first_pulse), Admission::Allowed);
    assert_eq!(
        admission(holder, &parent, None, first_pulse),
        Admission::InsufficientCastleMana
    );
    assert_eq!(
        admission(holder, &parent, Some(castle - 1), first_pulse),
        Admission::InsufficientCastleMana
    );
    parent.set_mana(holder.max_mana - 1);
    assert_eq!(
        admission(holder, &parent, Some(castle), first_pulse),
        Admission::InsufficientCasterMana
    );
    assert_eq!(
        admission(holder, &parent, Some(castle), first_pulse - 1),
        Admission::Allowed
    );
    parent.set_life(-1);
    assert_eq!(
        admission(holder, &parent, Some(castle), first_pulse),
        Admission::ParentUnavailable
    );
}

#[test]
fn failed_meteor_allocation_still_charges_and_decrements_without_clearing_auxiliary() {
    let (mut session, slot, parent) = ready_holder();
    let particles = session.session.definition.presentation.particles.clone();
    let live = &mut session.session.state.live;
    exhaust(&mut live.arena);
    let phase = live.shared_spells.pickup(slot).unwrap().phase;
    let outcome = step_holder(
        &mut live.shared_spells,
        &mut live.arena,
        &mut live.terrain,
        &particles,
        slot,
        CastInput {
            auxiliary_byte: 3,
            castle_mana: Some(RULES.tiers[0].castle_mana_required),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(outcome, HolderOutcome::default());
    assert_eq!(
        live.arena.entities[usize::from(parent)].mana_regen,
        -RULES.tiers[0].mana_cost
    );
    assert_eq!(
        live.shared_spells.pickup(slot).unwrap().active_value,
        RULES.tiers[0].cooldown as i16 - 1
    );
    assert_eq!(
        live.shared_spells.pickup(slot).unwrap().phase,
        phase,
        "root owns common phase"
    );
}

#[test]
fn successful_meteor_holder_uses_source_mana_and_returns_real_launch_projection() {
    let (mut session, slot, parent) = ready_holder();
    let particles = session.session.definition.presentation.particles.clone();
    let live = &mut session.session.state.live;
    let mana = live.arena.entities[usize::from(parent)].mana;
    let outcome = step_holder(
        &mut live.shared_spells,
        &mut live.arena,
        &mut live.terrain,
        &particles,
        slot,
        CastInput {
            auxiliary_byte: 2,
            castle_mana: Some(RULES.tiers[0].castle_mana_required),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(outcome.clear_player_aux, Some(parent));
    let projectile = &live.arena.entities[usize::from(outcome.projectile.unwrap())];
    assert_eq!(
        (projectile.class, projectile.model, projectile.action),
        (9, 3, 3)
    );
    assert_eq!(
        (
            projectile.source_id,
            word(projectile, 42),
            word(projectile, 154)
        ),
        (parent, slot, 0)
    );
    assert_eq!(projectile.source_dword_10(), 2);
    assert_eq!(
        live.shared_spells.pickup(slot).unwrap().active_value,
        RULES.tiers[0].cooldown as i16 - 1
    );
    // The source expenditure mailbox is consumed by the ordinary player,
    // rather than deducting/inventing mana in this holder callback.
    assert_eq!(live.arena.entities[usize::from(parent)].mana, mana);
    assert_eq!(
        live.arena.entities[usize::from(parent)].mana_regen,
        -RULES.tiers[0].mana_cost
    );
}

#[test]
fn failed_meteor_predicate_runs_cleanup_and_restores_deferred_tier() {
    let (mut session, slot, parent) = ready_holder();
    let particles = session.session.definition.presentation.particles.clone();
    let live = &mut session.session.state.live;
    let regen = live.arena.entities[usize::from(parent)].mana_regen;
    live.arena.entities[usize::from(parent)].set_life(-1);
    let holder = live.shared_spells.pickup_mut(slot).unwrap();
    holder.set_source_word_2c(2);
    put(holder, 58, 3);
    let outcome = step_holder(
        &mut live.shared_spells,
        &mut live.arena,
        &mut live.terrain,
        &particles,
        slot,
        CastInput {
            castle_mana: Some(RULES.tiers[0].castle_mana_required),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(outcome, HolderOutcome::default());
    let holder = live.shared_spells.pickup(slot).unwrap();
    assert_eq!(
        (holder.active_value, holder.level_gate, holder.max_mana),
        (0, 1, RULES.tiers[1].mana_cost)
    );
    assert_eq!((holder.source_word_2c(), word(holder, 58)), (0, 2));
    assert_eq!(live.arena.entities[usize::from(parent)].mana_regen, regen);
}

#[test]
fn meteor_launch_and_trail_keep_source_payload_two_draws_and_failed_birth_progress() {
    let (mut session, holder, parent) = ready_holder();
    let particles = session.session.definition.presentation.particles.clone();
    let live = &mut session.session.state.live;
    live.arena.entities[usize::from(holder)] = live.shared_spells.pickup(holder).unwrap().clone();
    let input = CastInput {
        aim_yaw: 17,
        aim_pitch: -31,
        auxiliary_byte: 2,
        castle_mana: Some(RULES.tiers[0].castle_mana_required),
    };
    let slot = launch(
        &mut live.arena,
        &mut live.terrain,
        &particles,
        holder,
        parent,
        input,
        None,
    )
    .unwrap()
    .unwrap();
    let row = &live.arena.entities[usize::from(slot)];
    assert_eq!((row.class, row.model, row.action, row.life), (9, 3, 3, 21));
    assert_eq!(
        (
            row.record[71],
            row.record[72],
            row.subspell_index,
            row.record[74]
        ),
        (10, 17, RULES.tiers[0].damage, 2)
    );
    assert_eq!(
        (row.particle_parameter_index, row.parameter_relation),
        (Some(76), Some(60))
    );
    assert_eq!(word(row, 42), holder);
    let position = row.position;
    let first = row.entity_rng.wrapping_mul(9377).wrapping_add(9439);
    let second = first.wrapping_mul(9377).wrapping_add(9439);
    after_projectile(&mut live.arena, &mut live.terrain, &particles, slot, None).unwrap();
    assert_eq!(live.arena.entities[usize::from(slot)].entity_rng, second);
    let trail = live
        .arena
        .entities
        .iter()
        .find(|row| {
            row.active
                && row.class == 10
                && row.model == 0
                && row.control_flags & 0x10080 == 0x10080
        })
        .unwrap();
    assert_eq!(
        trail.position,
        Position {
            x: position.x.wrapping_add(first % 129).wrapping_sub(160),
            y: position.y.wrapping_add(second % 129).wrapping_sub(160),
            z: position.z,
        }
    );
    assert_eq!(
        (trail.life, trail.record[96], trail.source_id),
        (4, 3, parent)
    );
    let next = second
        .wrapping_mul(9377)
        .wrapping_add(9439)
        .wrapping_mul(9377)
        .wrapping_add(9439);
    exhaust(&mut live.arena);
    after_projectile(&mut live.arena, &mut live.terrain, &particles, slot, None).unwrap();
    assert_eq!(live.arena.entities[usize::from(slot)].entity_rng, next);
}

#[test]
fn meteor_terminal_projectile_uses_existing_model17_damage_and_lifetime_consumer() {
    let (mut session, holder, parent) = ready_holder();
    let particles = session.session.definition.presentation.particles.clone();
    let live = &mut session.session.state.live;
    live.arena.entities[usize::from(holder)] = live.shared_spells.pickup(holder).unwrap().clone();
    let slot = launch(
        &mut live.arena,
        &mut live.terrain,
        &particles,
        holder,
        parent,
        CastInput {
            castle_mana: Some(RULES.tiers[0].castle_mana_required),
            ..Default::default()
        },
        None,
    )
    .unwrap()
    .unwrap();
    // Pin the ordinary source expiry boundary, rather than waiting through
    // a gameplay/input route. The real flyer constructs the real impact.
    let position = live.arena.entities[usize::from(slot)].position;
    let position = Position {
        z: live.terrain.ground_height(position).wrapping_add(512),
        ..position
    };
    let row = &mut live.arena.entities[usize::from(slot)];
    row.set_position(position);
    row.set_yaw(231);
    row.set_pitch(37);
    row.set_actual_speed(0);
    put(row, 136, 0);
    row.set_life(0);
    crate::world::effects::sync_position(
        &mut live.arena,
        &mut live.terrain,
        slot,
        position,
        true,
        false,
    )
    .unwrap();
    let outcome = step_projectile(
        &mut live.arena,
        &mut live.terrain,
        &particles,
        slot,
        None,
        crate::native_world::source_target::Context {
            spells: Some(&live.shared_spells),
            ..crate::native_world::source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        },
    )
    .unwrap();
    let impact = outcome.impact_slot.unwrap();
    let effect = live
        .arena
        .authored_model17
        .iter()
        .find(|row| row.source_entity_index == impact)
        .unwrap();
    let projectile = &live.arena.entities[usize::from(slot)];
    assert_eq!(
        (effect.yaw, effect.pitch, effect.source_byte_46, effect.target_source_entity_index),
        (projectile.yaw, projectile.pitch, projectile.record[74], 0),
        "the live typed impact retains the post-allocation source payload"
    );
    let current = super::super::source_target::read(
        &live.arena,
        super::super::source_target::Context::default(),
        impact,
    ).unwrap().unwrap();
    assert_eq!((current.yaw, current.relations.target), (Some(effect.yaw), Some(0)));
    assert_eq!(
        (
            effect.entity_id,
            effect.subspell_index,
            effect.life,
            effect.max_life
        ),
        (parent, RULES.tiers[0].damage, 2, 2)
    );
    assert_eq!(
        (
            live.arena.entities[usize::from(impact)].life,
            live.arena.entities[usize::from(impact)].max_life
        ),
        (2, 2)
    );
    let mut pulses = Vec::new();
    let mut state = crate::world::effects::State::default();
    let visit = super::super::effects::visit(
        &mut live.arena,
        &mut live.terrain,
        impact,
        super::super::ArenaObjectKind::AuthoredModel17,
        &particles,
        &mut state,
        |_, pulse| {
            pulses.push(pulse);
            Ok(0)
        },
    )
    .unwrap();
    assert_eq!(visit.sounds, vec![30]);
    assert_eq!(pulses.len(), 1);
    assert_eq!((pulses[0].owner, pulses[0].payload), (parent, 2000));
    let effect = live
        .arena
        .authored_model17
        .iter()
        .find(|row| row.source_entity_index == impact)
        .unwrap();
    assert_eq!(effect.life, 1);
    super::super::effects::visit(
        &mut live.arena,
        &mut live.terrain,
        impact,
        super::super::ArenaObjectKind::AuthoredModel17,
        &particles,
        &mut state,
        |_, pulse| {
            pulses.push(pulse);
            Ok(0)
        },
    )
    .unwrap();
    super::super::effects::visit(
        &mut live.arena,
        &mut live.terrain,
        impact,
        super::super::ArenaObjectKind::AuthoredModel17,
        &particles,
        &mut state,
        |_, pulse| {
            pulses.push(pulse);
            Ok(0)
        },
    )
    .unwrap();
    assert_eq!(pulses.len(), 2, "expiry emits no third damage pulse");
    assert!(
        live.arena
            .authored_model17
            .iter()
            .find(|row| row.source_entity_index == impact)
            .unwrap()
            .control_flags
            & ENTITY_DRAW_DISABLED_BIT
            != 0
    );
    let before = super::super::source_target::read(
        &live.arena,
        super::super::source_target::Context::default(),
        impact,
    )
    .unwrap()
    .unwrap();
    assert!(
        before.active,
        "the hidden impact remains at its source address during this pass"
    );
    let impact_handle = live.arena.handle(impact).unwrap();
    let mut arena = live.arena.clone();
    let mut terrain = live.terrain.clone();
    arena
        .rebuild_source_arena_with_terrain(&mut terrain, &[])
        .unwrap();
    let retired = super::super::source_target::read(
        &arena,
        super::super::source_target::Context::default(),
        impact,
    )
    .unwrap()
    .unwrap();
    assert!(
        !retired.active,
        "the following source boundary reclaims the address"
    );
    let row = &arena.entities[usize::from(impact)];
    assert_eq!(
        (row.class, row.pitch, row.source_word_96(), row.record[74]),
        (0, 37, 0, 2)
    );
    session.step_outer_turn(crate::PlayerCommand::default(), 0);
    assert_ne!(
        session.session.state.live.arena.handle(impact),
        Some(impact_handle),
        "the normal next pass also retires the hidden incarnation"
    );
    assert!(
        session.dispatch_events().iter().all(|event| !matches!(
            event,
            crate::native_world::Mc2DispatchEvent::Error { .. }
        )),
        "the next ordinary pass must remain dispatchable: {:?}",
        session.dispatch_events()
    );
}

#[test]
fn eruption_impact_retains_current_payload_and_self_replacement_reads_new_row() {
    for replace_self in [false, true] {
        let (mut session, holder, parent) = ready_holder();
        let particles = session.session.definition.presentation.particles.clone();
        let live = &mut session.session.state.live;
        let mut position = Position { x: 0x4000, y: 0x5000, z: 0 };
        position.z = live.terrain.ground_height(position).wrapping_add(2048);
        let slot = live.arena.spawn_eruption_projectile(
            &mut live.terrain, position, 231, position, parent, holder,
        ).expect("ordinary volcano eruption creates its flyer");
        let flyer = live.arena.objects.fireball_projectiles.iter_mut()
            .find(|row| row.active && row.source_entity_index == slot).unwrap();
        flyer.life = 0;
        flyer.actual_speed = 0;
        flyer.minimum_speed = 0;
        flyer.acquisition_attempted = true;
        flyer.yaw = 231;
        flyer.pitch = 37;
        flyer.roll = 231;
        flyer.fov = 37;
        flyer.source_subspell_index = 211;
        if replace_self {
            flyer.control_flags |= crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG;
            live.arena.rebuild_source_free_arena();
            while live.arena.objects.free_slot_count() != 0 {
                live.arena.allocate_source_slot_with_terrain(&mut live.terrain).unwrap();
            }
            loop {
                let mut probe = live.arena.clone();
                let mut probe_terrain = live.terrain.clone();
                let candidate = probe.allocate_source_slot_with_terrain(&mut probe_terrain)
                    .expect("frozen source cursor reaches the eruption flyer");
                if candidate == slot { break; }
                assert_eq!(live.arena.allocate_source_slot_with_terrain(&mut live.terrain), Some(candidate));
            }
        }
        let outcome = super::super::effects::step_projectile(
            &mut live.arena, &mut live.terrain, &particles, slot,
            super::super::source_target::Context::from_ordinary(&live.goats, &live.ordinary),
            &[], 0, None,
        ).unwrap();
        let impact = outcome.impact_slot.expect("ordinary terminal impact allocates");
        assert_eq!(impact == slot, replace_self);
        let effect = live.arena.objects.authored_model17.iter()
            .find(|row| row.active && row.source_entity_index == impact).unwrap();
        if replace_self {
            assert_eq!((effect.entity_id, effect.yaw, effect.pitch, effect.subspell_index), (slot, 0, 0, 3000));
            assert_eq!(effect.position, Position::default());
            assert_ne!(effect.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
        } else {
            assert_eq!((effect.entity_id, effect.yaw, effect.pitch, effect.subspell_index), (parent, 231, 37, 211));
            assert_eq!(effect.position, position);
            assert_eq!(effect.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
        }
        assert_eq!((effect.target_source_entity_index, effect.source_byte_46), (0, 0));
    }
}

#[test]
fn meteor_acquires_current_typed_dragon_despite_stale_raw_header() {
    let (mut session, holder, parent) = ready_holder();
    let particles = session.session.definition.presentation.particles.clone();
    let live = &mut session.session.state.live;
    live.arena.entities[usize::from(holder)] = live.shared_spells.pickup(holder).unwrap().clone();
    let projectile = launch(
        &mut live.arena,
        &mut live.terrain,
        &particles,
        holder,
        parent,
        CastInput::default(),
        None,
    )
    .unwrap()
    .unwrap();
    let mut position = live.arena.entities[usize::from(projectile)].position;
    move_entity(&mut position, 0, 0, 1536);
    let dragon = live
        .arena
        .objects
        .allocate_authored_dragon(575, position, 1000, &live.terrain)
        .unwrap();
    let dragon_slot = dragon.source_entity_index;
    assert_ne!(dragon.source_byte_39, 0);
    let frozen = live.arena.rebuilt_class5_model_slots();
    assert!(frozen[0].contains(&dragon_slot));
    // Isolate this candidate from the existing spell-owner fixture. Its
    // membership comes from the actual Dragon constructor and frozen head.
    let mut families = std::array::from_fn(|_| Vec::new());
    families[0].push(dragon_slot);
    let targets = super::super::guided_projectile::Targets {
        class3: &[],
        class5: &families,
        class10: &[],
        owner_target_range: 8192,
    };
    let actor =
        super::super::area_damage::source_actor(&mut live.arena, None, dragon_slot).unwrap();
    let centre = Position {
        z: actor.position.z.wrapping_add(actor.shape.vertical_offset),
        ..actor.position
    };
    let mut origin = live.arena.entities[usize::from(projectile)].position;
    origin.z = centre.z;
    let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(origin, centre);
    let row = &mut live.arena.entities[usize::from(projectile)];
    row.set_position(origin);
    row.set_actual_speed(0);
    put(row, 136, 0);
    row.set_yaw(yaw);
    row.set_pitch(pitch);
    let phase = row.phase;
    crate::world::effects::sync_position(
        &mut live.arena,
        &mut live.terrain,
        projectile,
        origin,
        true,
        false,
    )
    .unwrap();
    // A typed birth does not publish its decoded packet. Poison the old
    // packet's ownership/cadence/stage to reject this valid current target.
    let stale = &mut live.arena.entities[usize::from(dragon_slot)];
    stale.reclaim_source_row();
    set_owner(stale, parent);
    stale.record[61] = 0;
    stale.record[77] = 14;
    put(stale, 44, parent);
    let outcome = step_projectile(
        &mut live.arena,
        &mut live.terrain,
        &particles,
        projectile,
        Some(&targets),
        crate::native_world::source_target::Context {
            spells: Some(&live.shared_spells),
            ..crate::native_world::source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        },
    )
    .unwrap();
    assert_eq!(outcome.impact_slot, None);
    let row = &live.arena.entities[usize::from(projectile)];
    assert_eq!(word(row, 154), dragon_slot);
    assert_eq!((row.yaw, row.pitch, row.phase), (yaw, pitch, phase));
    assert_eq!(live.arena.entities[usize::from(dragon_slot)].class, 0);
    assert_eq!(
        live.arena
            .objects
            .authored_dragons
            .iter()
            .find(|state| state.source_entity_index == dragon_slot)
            .unwrap()
            .font_type_index,
        32
    );
    // The reverse mismatch must still reject: a stale positive cadence is
    // not permission to acquire a current zero-cadence typed target.
    live.arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|source| source.source_entity_index == dragon_slot)
        .unwrap()
        .source_byte_39 = 0;
    live.arena.entities[usize::from(dragon_slot)].record[61] = 255;
    let row = &mut live.arena.entities[usize::from(projectile)];
    row.set_control_flags(row.control_flags & !2);
    put(row, 154, 0);
    step_projectile(
        &mut live.arena,
        &mut live.terrain,
        &particles,
        projectile,
        Some(&targets),
        crate::native_world::source_target::Context {
            spells: Some(&live.shared_spells),
            ..crate::native_world::source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        },
    )
    .unwrap();
    assert_eq!(
        word(&live.arena.entities[usize::from(projectile)], 154),
        0
    );
}
