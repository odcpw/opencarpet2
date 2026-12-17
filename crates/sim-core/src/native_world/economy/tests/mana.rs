use super::*;

#[test]
fn ordinary_public_death_marker_merge_retains_living_claimant() {
    use crate::campaign::spec::CampaignSelection;

    let package = std::env::var_os("MC_CAMPAIGN_PACKAGE").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2"),
        PathBuf::from,
    );
    let mut campaign = crate::campaign::CampaignSession::open(package, CampaignSelection::LEVEL2)
        .expect("actual Level 2 owner package");
    let player = campaign.simulation().state.entity_index;
    let participant = campaign.simulation().nyphur_participant().unwrap();
    let rival = participant.entity_index;
    let rival_holder = participant.possession_holder_index;
    let features = campaign.simulation().mission().authored_features().to_vec();
    let feature_position = |index| features.iter().find(|row| row.index == index).unwrap().world_position(0);
    // These are ordinary authored switch locations, reached by declared
    // positioning; their own scheduled callbacks construct the spheres.
    let mut activated_23 = false;
    let mut activated_24 = false;
    let mut authored_generations = Vec::new();
    for index in [342, 344] {
        let position = feature_position(index);
        for _ in 0..8 {
            campaign.simulation_mut().set_entity_position(player, position).unwrap();
            campaign.step(PlayerCommand::default(), 0);
            activated_23 |= campaign.simulation().dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { group: 23, .. }));
            let group_24_now = campaign.simulation().dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { group: 24, .. }));
            activated_24 |= group_24_now;
            if group_24_now {
                for sphere in campaign.simulation().world_objects().spheres().iter().filter(|sphere| sphere.active) {
                    if (345..=354).any(|feature| {
                        let position = feature_position(feature);
                        (sphere.position.x, sphere.position.y) == (position.x, position.y)
                    }) {
                        if let Some(handle) = campaign.simulation().source_arena().handle(sphere.source_entity_index) {
                            authored_generations.push(handle);
                        }
                    }
                }
            }
            if (index == 342 && activated_23) || (index == 344 && activated_24) { break; }
        }
    }
    assert!(activated_23 && activated_24 && !authored_generations.is_empty(),
        "the actual switch chain must activate groups 23 and 24 and construct model-39 generations");
    // Rival state 6 selects and publicly casts its physical Possession
    // holder. Do not write the selection, projectile or owner relation.
    let mut rival_sphere = None;
    let mut saw_rival_flyer = false;
    for _ in 0..240 {
        rival_sphere = campaign.simulation().world_objects().spheres().iter()
            .find(|sphere| sphere.active && sphere.player_entity_index == rival
                && campaign.simulation().source_arena().handle(sphere.source_entity_index)
                    .is_some_and(|handle| authored_generations.contains(&handle)))
            .map(|sphere| sphere.source_entity_index);
        saw_rival_flyer |= campaign.simulation().world_objects().possession_projectiles().iter()
            .any(|row| row.holder_entity_index == rival_holder && row.source_id_entity_index == rival);
        if rival_sphere.is_some() && saw_rival_flyer { break; }
        campaign.step(PlayerCommand::default(), 0);
    }
    let rival_sphere = rival_sphere.expect("ordinary rival pursuit must really claim a sphere");
    assert!(saw_rival_flyer, "the actual rival holder must create its scheduled Possession flyer");
    let rival_handle = campaign.simulation().source_arena().handle(rival_sphere).unwrap();
    let own_sphere = campaign.simulation().world_objects().spheres().iter()
        .find(|sphere| sphere.active && sphere.player_entity_index == 0
            && campaign.simulation().source_arena().handle(sphere.source_entity_index)
                .is_some_and(|handle| authored_generations.contains(&handle)))
        .expect("a distinct authored sphere remains unclaimed").source_entity_index;
    let own_handle = campaign.simulation().source_arena().handle(own_sphere).unwrap();
    let target = campaign.simulation().possession_guidance_target_top_for_test(own_sphere).unwrap();
    let mut approach = Position { x: target.x.wrapping_sub(768), y: target.y, z: target.z.wrapping_add(512) };
    approach.z = approach.z.max(campaign.simulation().canonical_terrain().ground_height(approach).wrapping_add(256));
    campaign.simulation_mut().set_entity_position(player, approach).unwrap();
    let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(approach, target);
    campaign.simulation_mut().set_level2_player_aim_for_test(yaw, pitch);
    let possession_ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|family| *family == 1).unwrap() as i8;
    campaign.step(PlayerCommand { opcode: 6, argument_1: possession_ui, flags: 0x40,
        ..PlayerCommand::default() }, 0);
    let mut saw_player_flyer = false;
    let mut saw_player_effect = false;
    for _ in 0..64 {
        saw_player_flyer |= campaign.simulation().world_objects().possession_projectiles().iter()
            .any(|row| row.source_id_entity_index == player);
        saw_player_effect |= campaign.simulation().world_objects().possession_effects().iter()
            .any(|row| row.source_id_entity_index == player);
        if campaign.simulation().world_objects().spheres().iter().any(|sphere|
            sphere.source_entity_index == own_sphere && sphere.player_entity_index == player)
            && saw_player_flyer && saw_player_effect { break; }
        campaign.step(PlayerCommand::default(), 0);
    }
    assert!(saw_player_flyer && saw_player_effect, "public Possession must produce its flyer and impact");
    assert!(campaign.simulation().world_objects().spheres().iter().any(|sphere|
        sphere.source_entity_index == own_sphere && sphere.player_entity_index == player),
        "public Possession must actually claim its selected sphere");
    // Controlled travel and an explicitly injured player are prerequisites;
    // normal AI decisions, attacks, damage and marker callback remain untouched.
    let enemy_position = campaign.simulation().entities()[usize::from(rival)].position;
    let mut contact_position = Position { x: enemy_position.x.wrapping_add(512),
        y: enemy_position.y, z: enemy_position.z };
    contact_position.z = contact_position.z.max(
        campaign.simulation().canonical_terrain().ground_height(contact_position).wrapping_add(256));
    campaign.simulation_mut().set_entity_position(player, contact_position).unwrap();
    campaign.step(PlayerCommand { opcode: 0x27, argument_1: 1, ..PlayerCommand::default() }, 0);
    let injured_life = 200;
    {
        let live = &mut campaign.simulation_mut().session.state.live;
        live.player_life = injured_life;
        live.arena.entities[usize::from(player)].set_life(injured_life);
        live.shared_spells.set_player_entity_life(injured_life);
    }
    assert_eq!(campaign.simulation().shared_spells().player_entity().life, injured_life);
    assert_eq!(campaign.simulation().entities()[usize::from(player)].life, injured_life);
    let life_before_contact = campaign.simulation().shared_spells().player_entity().life;
    let damage_start = campaign.simulation().world_objects().events().len();
    let mut marker = None;
    for _ in 0..256 {
        campaign.step(PlayerCommand::default(), 0);
        marker = campaign.simulation().world_objects().player_death_markers().iter()
            .find(|row| row.active && row.trigger_player_entity_index == player).copied();
        if marker.is_some() { break; }
    }
    if marker.is_none() {
        // Declared later-objective prerequisite: invoke the actual imported
        // group-21 producer to construct its authored hostile Bees. This is
        // controlled progression, not a claim of untouched mission play.
        // Actor state, player life, targeting, damage and death stay source-owned.
        let producer = campaign.simulation().entities().iter().find(|row|
            row.active && row.class == 11 && row.model == 32 && row.action == 32 && row.source_id == 21)
            .expect("actual authored group-21 source producer").index;
        campaign.simulation_mut().consume_authored_group(0, producer, 21)
            .expect("canonical group-21 source scan");
        assert!(campaign.simulation().dispatch_events().iter().any(|event| matches!(event,
            Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 21, .. } if *source_slot == producer)),
            "the real group producer must publish its activation");
        let bee = campaign.simulation().world_objects().bee_creatures().iter()
            .find(|row| row.authored_index() == Some(229) && row.life >= 0 && row.drawing_enabled)
            .copied().expect("actual group-21 row229 Bee constructor");
        let bee_handle = campaign.simulation().source_arena().handle(bee.source_entity_index).unwrap();
        let mut approach = bee.position;
        crate::move_entity(&mut approach, bee.yaw, 0, 512);
        campaign.simulation_mut().set_entity_position(player, approach).unwrap();
        campaign.step(PlayerCommand { opcode: 0x27, argument_1: 1, ..PlayerCommand::default() }, 0);
        for _ in 0..256 {
            campaign.step(PlayerCommand::default(), 0);
            marker = campaign.simulation().world_objects().player_death_markers().iter()
                .find(|row| row.active && row.trigger_player_entity_index == player).copied();
            if marker.is_some() { break; }
        }
        assert_eq!(campaign.simulation().source_arena().handle(bee_handle.source_slot), Some(bee_handle),
            "the actual hostile generation must remain present through contact");
    }
    let sim = campaign.simulation();
    let actual_damage = sim.world_objects().events()[damage_start..].iter().filter(|event| matches!(event,
        EconomyEvent::DamageApplied { target_entity_index, .. } if *target_entity_index == player)).collect::<Vec<_>>();
    let marker = marker.unwrap_or_else(|| panic!("real contact did not produce player death: life={life_before_contact}->{} player={:?} rival={:?} ai={:?} damage={actual_damage:?}",
        sim.shared_spells().player_entity().life, sim.state.position,
        sim.entities()[usize::from(rival)], sim.nyphur_common_upkeep()));
    assert!(actual_damage.iter().any(|event| matches!(event,
        EconomyEvent::DamageApplied { lethal: true, .. })),
        "a real scheduled attacker must produce the lethal player damage");
    assert_eq!(campaign.simulation().source_arena().handle(own_sphere), Some(own_handle));
    assert!(campaign.simulation().world_objects().spheres().iter().any(|sphere|
        sphere.source_entity_index == own_sphere && sphere.player_entity_index == marker.source_entity_index),
        "5E310 must rebind the original current sphere to the actual marker");
    assert_eq!(campaign.simulation().source_arena().handle(rival_sphere), Some(rival_handle));
    // Controlled geometry only: bring the two genuinely produced and claimed
    // generations together after the real death. Preserve their owner, mana,
    // life, velocity and all callback state; the ordinary numeric pass must
    // still find the collision and run 36D50 itself.
    let (first_slot, second_slot) = if own_sphere < rival_sphere {
        (own_sphere, rival_sphere)
    } else {
        (rival_sphere, own_sphere)
    };
    let first = *campaign.simulation().world_objects().spheres().iter()
        .find(|row| row.source_entity_index == first_slot && row.active).unwrap();
    let second = *campaign.simulation().world_objects().spheres().iter()
        .find(|row| row.source_entity_index == second_slot && row.active).unwrap();
    let first_claim = campaign.simulation().world_objects().current_owner_resources(
        campaign.simulation().entities(), first.player_entity_index);
    let second_claim = campaign.simulation().world_objects().current_owner_resources(
        campaign.simulation().entities(), second.player_entity_index);
    let merged_mana = first.mana.wrapping_add(second.mana);
    assert!(first.vertical_velocity <= 0, "controlled contact requires an already descending sphere");
    let mut contact = first.position;
    contact.z = campaign.simulation().canonical_terrain().ground_height(contact);
    let first_position = Position {
        x: contact.x.wrapping_add_signed(first.velocity_x.clamp(-MANA_SPHERE_MAX_XY_VELOCITY, MANA_SPHERE_MAX_XY_VELOCITY).wrapping_neg()),
        y: contact.y.wrapping_add_signed(first.velocity_y.clamp(-MANA_SPHERE_MAX_XY_VELOCITY, MANA_SPHERE_MAX_XY_VELOCITY).wrapping_neg()),
        z: contact.z,
    };
    {
        let economy = &mut campaign.simulation_mut().session.state.live.arena.objects;
        for (slot, position) in [(first_slot, first_position), (second_slot, contact)] {
            economy.spheres.iter_mut().find(|row| row.source_entity_index == slot && row.active)
                .unwrap().position = position;
            economy.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot, active: true, x: position.x, y: position.y,
            }).unwrap();
        }
    }
    let before_merge = campaign.simulation().world_objects().events().len();
    for _ in 0..512 {
        if campaign.simulation().world_objects().events()[before_merge..].iter().any(|event| matches!(event,
            EconomyEvent::ManaSpheresMerged { target_sphere_id, source_sphere_id, .. }
                if (*target_sphere_id == u32::from(own_sphere) && *source_sphere_id == u32::from(rival_sphere))
                || (*target_sphere_id == u32::from(rival_sphere) && *source_sphere_id == u32::from(own_sphere)))) { break; }
        campaign.step(PlayerCommand::default(), 0);
    }
    let merged = campaign.simulation().world_objects().events()[before_merge..].iter().find(|event| matches!(event,
        EconomyEvent::ManaSpheresMerged { target_sphere_id, source_sphere_id, .. }
            if (*target_sphere_id == u32::from(own_sphere) && *source_sphere_id == u32::from(rival_sphere))
            || (*target_sphere_id == u32::from(rival_sphere) && *source_sphere_id == u32::from(own_sphere))))
        .unwrap_or_else(|| panic!("real marker-bound and rival-owned sphere generations did not meet: marker={marker:?} spheres={:?}", campaign.simulation().world_objects().spheres()));
    assert!(matches!(merged, EconomyEvent::ManaSpheresMerged { owner_entity_index, .. } if *owner_entity_index == rival),
        "the living class-3 claimant wins over the source class-10 marker: merged={merged:?} first={first:?} second={second:?} claimant_class_max={first_claim:?}/{second_claim:?} marker={marker:?} rival={rival} current={:?}",
        campaign.simulation().world_objects().spheres().iter().filter(|row|
            row.source_entity_index == own_sphere || row.source_entity_index == rival_sphere).collect::<Vec<_>>());
    let (survivor, absorbed) = match merged {
        EconomyEvent::ManaSpheresMerged { target_sphere_id, source_sphere_id, .. } =>
            (*target_sphere_id as u16, *source_sphere_id as u16),
        _ => unreachable!(),
    };
    let absorbed_handle = if absorbed == own_sphere { own_handle } else { rival_handle };
    let survivor_handle = if survivor == own_sphere { own_handle } else { rival_handle };
    assert_ne!(campaign.simulation().source_arena().handle(absorbed), Some(absorbed_handle),
        "the absorbed original generation is immediately reclaimed");
    assert_eq!(campaign.simulation().source_arena().handle(survivor), Some(survivor_handle),
        "the merge retains the other original sphere generation");
    let survivor_row = campaign.simulation().world_objects().spheres().iter()
        .find(|row| row.active && row.source_entity_index == survivor).unwrap();
    assert_eq!((survivor_row.player_entity_index, survivor_row.owner_entity_index, survivor_row.mana),
        (rival, rival, merged_mana));
    campaign.step(PlayerCommand::default(), 0); // next source census
    let sim = campaign.simulation();
    assert_eq!(sim.source_arena().handle(survivor), Some(survivor_handle),
        "the retained generation must still be present for the next census");
    let survivor_credit = sim.world_objects().owner_mana_rows.iter()
        .find(|row| row.active && row.source_entity_index == survivor)
        .expect("the next census must include the actual retained generation");
    assert_eq!((survivor_credit.source_class, survivor_credit.source_model,
        survivor_credit.player_entity_index, survivor_credit.mana), (10, 39, rival, merged_mana));
    let capacity = sim.world_objects().owner_max_mana_capacity(rival);
    let expected_capacity = sim.world_objects().owner_mana_rows.iter()
        .filter(|row| row.active && row.player_entity_index == rival)
        .fold(*sim.world_objects().owner_base_max_mana.get(&rival).unwrap(), |total, row|
            total.saturating_add(row.mana));
    assert_eq!(capacity, expected_capacity, "the rival census must include the merged mana once");
    let rival_raw = &sim.entities()[usize::from(rival)];
    let rival_ai = sim.nyphur_common_upkeep().unwrap();
    assert_eq!(rival_raw.max_mana, capacity, "source census must publish to the surviving raw wizard");
    assert_eq!(rival_ai.max_mana, capacity, "the same capacity must reach rival affordability");
    assert_eq!(rival_ai.mana, rival_raw.mana, "the actual current resource remains the rival's");
    assert!(sim.world_objects().spheres().iter().all(|row| !row.active || row.player_entity_index != player),
        "the dead player must not retain a sphere relation after its marker redirect");
    let hud = sim.day_hud_for(CampaignSelection::LEVEL2).expect("actual local HUD after death");
    let local = sim.shared_spells().player_entity();
    assert_eq!((hud.local_player_mana, hud.local_player_max_mana), (local.mana, local.max_mana));
}

#[test]
fn ordinary_public_creature_reward_reaches_owned_castle_and_funds_spell() {
    use crate::campaign::spec::CampaignSelection;

    let package = std::env::var_os("MC_LEVEL5_PACKAGE").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5"),
        PathBuf::from,
    );
    let selection = CampaignSelection::ordinary(5).unwrap();
    let mut campaign = crate::campaign::CampaignSession::open(package, selection)
        .expect("ordinary Level 5 owner package");
    // Source4 starts after the opening missions and its human reset row has
    // no direct starting holders. Declare only ordinary carried progression;
    // this does not grant mana, a Castle, damage or a sphere.
    campaign.simulation_mut().apply_carried_spell_families(&[0, 1, 2], Some(0))
        .expect("declared opening-spell carry materializes the actual owner holders");
    let player = campaign.simulation().state.entity_index;
    let rival = 266_u16;
    let rival_root = campaign.simulation().world_objects().castle_for_owner(rival)
        .expect("the other actual owner starts with a Castle").source_entity_index;
    let rival_handle = campaign.simulation().source_arena().handle(rival_root).unwrap();
    let initial_player_max = campaign.simulation().shared_spells().player_entity().max_mana;
    let initial_rival_max = campaign.simulation().entities()[usize::from(rival)].max_mana;
    assert_eq!((initial_player_max, initial_rival_max), (1_000, 1_000));
    let goat = campaign.simulation().goats().iter().find(|goat| goat.active && goat.entity_index == 94)
        .expect("the actual ordinary reset Goat 94").clone();
    assert_eq!((goat.life, goat.mana), (600, 300));

    // Controlled travel and aim start the ordinary public Castle producer.
    // Its holder, flyer, root and construction remain source-scheduled.
    let mut launch = Position { x: goat.position.x.wrapping_add(2_304),
        y: goat.position.y.wrapping_add(4_096), z: 0 };
    launch.z = campaign.simulation().canonical_terrain().ground_height(launch).wrapping_add(512);
    campaign.simulation_mut().set_entity_position(player, launch).unwrap();
    campaign.simulation_mut().set_level2_player_aim_for_test(0, 0);
    let castle_ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|family| *family == 2).unwrap() as i8;
    campaign.step(PlayerCommand { opcode: 6, argument_1: castle_ui, flags: 0x40,
        ..PlayerCommand::default() }, 0);
    let mut saw_castle_flyer = campaign.simulation().world_objects().castle_projectiles().iter()
        .any(|row| row.owner_entity_index == player);
    for _ in 0..512 {
        if campaign.simulation().world_objects().castle_for_owner(player)
            .is_some_and(|castle| castle.action == 4 && castle.level == 1) { break; }
        campaign.step(PlayerCommand::default(), 0);
        assert!(campaign.simulation().dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
        saw_castle_flyer |= campaign.simulation().world_objects().castle_projectiles().iter()
            .any(|row| row.owner_entity_index == player);
    }
    assert!(saw_castle_flyer, "public Castle cast must allocate its real flyer");
    let root = *campaign.simulation().world_objects().castle_for_owner(player)
        .filter(|castle| castle.action == 4 && castle.level == 1)
        .expect("public Castle flyer must finish the actual owner's stage-one root");
    let root_handle = campaign.simulation().source_arena().handle(root.source_entity_index).unwrap();
    assert_eq!(campaign.simulation().source_arena().handle(rival_root), Some(rival_handle));
    eprintln!("earned-mana public Castle: owner={player} root={} position={:?} rival={rival} rival_root={rival_root}", root.source_entity_index, root.position);

    // Reposition only the real player for each public Fireball. Goat life,
    // damage, movement, phase and death are never assigned by this check.
    let goat_slot = goat.entity_index;
    let fire_ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|family| *family == 0).unwrap() as i8;
    let fire_holder = campaign.simulation().shared_spells().local_player().enabled_spell_holders[0];
    let events_before = campaign.simulation().world_objects().events().len();
    let mut shots = 0;
    let mut saw_fireball = false;
    let mut saw_goat_damage = false;
    let mut saw_player_goat_attacker = false;
    let mut saw_goat_impact = false;
    let mut reward_slot = None;
    for _ in 0..16 {
        for _ in 0..64 {
            let sim = campaign.simulation();
            let holder = sim.shared_spells().pickup(fire_holder).unwrap();
            if holder.active_value == 0 && sim.shared_spells().player_entity().mana >= holder.max_mana { break; }
            campaign.step(PlayerCommand::default(), 0);
        }
        let Some(current) = campaign.simulation().goats().iter()
            .find(|row| row.entity_index == goat_slot && row.active).cloned() else { break; };
        if current.life < 0 { break; }
        let holder = campaign.simulation().shared_spells().pickup(fire_holder).unwrap();
        assert!(holder.active_value == 0 && campaign.simulation().shared_spells().player_entity().mana >= holder.max_mana,
            "the normal owner must be ready to pay for its public Fireball");
        let position = Position { x: current.position.x.wrapping_add(256),
            y: current.position.y.wrapping_add(384),
            z: current.position.z.wrapping_sub(campaign.simulation().state.entity_fov) };
        campaign.simulation_mut().set_entity_position(player, position).unwrap();
        // Aim the ordinary hand launch at the Goat's current real position.
        // The source offsets the hand sideways before adding the eye height.
        let mut launch = position;
        launch.z = launch.z.wrapping_add(campaign.simulation().state.entity_fov);
        let (initial_yaw, _) = crate::combat::projectile::projectile_guidance_angles(launch, current.position);
        let flags = campaign.simulation().shared_spells().player_entity().control_flags;
        let hand_yaw = if flags & 0x0100 != 0 { Some(initial_yaw.wrapping_sub(512)) }
            else if flags & 0x0200 != 0 { Some(initial_yaw.wrapping_add(512)) } else { None };
        if let Some(hand_yaw) = hand_yaw {
            let mut hand = position;
            crate::move_entity(&mut hand, hand_yaw, 0, 256);
            if campaign.simulation().canonical_terrain().ground_height(hand) <= hand.z {
                launch.x = hand.x;
                launch.y = hand.y;
            }
        }
        let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(launch, current.position);
        campaign.simulation_mut().set_level2_player_aim_for_test(yaw, pitch);
        campaign.step(PlayerCommand { opcode: 6, argument_1: fire_ui, flags: 0x40,
            ..PlayerCommand::default() }, 0);
        shots += 1;
        for _ in 0..24 {
            let sim = campaign.simulation();
            saw_fireball |= sim.world_objects().fireball_projectiles().iter()
                .any(|row| row.owner_entity_index == player);
            saw_goat_impact |= sim.entities().iter().any(|row| row.active
                && row.class == 10 && row.model == 0 && row.source_id == player
                && row.source_word_96() == goat_slot);
            saw_goat_damage |= sim.goats().iter().find(|row| row.entity_index == goat_slot)
                .is_some_and(|row| row.life < 600);
            saw_player_goat_attacker |= sim.goats().iter().find(|row| row.entity_index == goat_slot)
                .is_some_and(|row| (row.pending_damage > 0 && row.pending_attacker == player as i16)
                    || row.current_attacker == player as i16 || row.kill_credit_entity == player as i16);
            reward_slot = sim.world_objects().events()[events_before..].iter().find_map(|event| match event {
                EconomyEvent::ManaSphereSpawned { source_entity_index, sphere_id, mana: 300, .. }
                    if *source_entity_index == goat_slot => u16::try_from(*sphere_id).ok(),
                _ => None,
            });
            if reward_slot.is_some() || sim.goats().iter().find(|row| row.entity_index == goat_slot)
                .is_some_and(|row| row.life < 0) { break; }
            campaign.step(PlayerCommand::default(), 0);
        }
        if reward_slot.is_some() || campaign.simulation().goats().iter()
            .find(|row| row.entity_index == goat_slot).is_some_and(|row| row.life < 0) { break; }
    }
    assert!(shots > 0 && saw_fireball && saw_goat_impact && saw_goat_damage && saw_player_goat_attacker,
        "the real Goat must receive a public Fireball target impact and the actual player's damage relation");
    for _ in 0..32 {
        let sim = campaign.simulation();
        reward_slot = reward_slot.or_else(|| sim.world_objects().events()[events_before..].iter().find_map(|event| match event {
            EconomyEvent::ManaSphereSpawned { source_entity_index, sphere_id, mana: 300, .. }
                if *source_entity_index == goat_slot => u16::try_from(*sphere_id).ok(),
            _ => None,
        }));
        if reward_slot.is_some() { break; }
        campaign.step(PlayerCommand::default(), 0);
    }
    let reward_slot = reward_slot.unwrap_or_else(|| {
        let sim = campaign.simulation();
        let events = sim.world_objects().events();
        panic!("actual Fireball damage and scheduled Goat death must produce its 300-mana sphere: shots={shots}, goat={:?}, live_fireballs={:?}, recent_economy_events={:?}",
            sim.goats().iter().find(|row| row.entity_index == goat_slot),
            sim.world_objects().fireball_projectiles().iter().filter(|row| row.owner_entity_index == player).collect::<Vec<_>>(),
            &events[events.len().saturating_sub(12)..]);
    });
    let reward_event_start = campaign.simulation().world_objects().events().iter().rposition(|event| matches!(event,
        EconomyEvent::ManaSphereSpawned { source_entity_index, sphere_id, mana: 300, .. }
            if *source_entity_index == goat_slot && *sphere_id == u32::from(reward_slot)))
        .expect("the death receipt bounds this sphere generation's event history");
    let reward_handle = campaign.simulation().source_arena().handle(reward_slot).unwrap();
    for _ in 0..128 {
        let sphere = campaign.simulation().world_objects().spheres().iter()
            .find(|row| row.source_entity_index == reward_slot && row.active && !row.pending_delete)
            .expect("real death sphere remains available for ordinary Possession");
        if sphere.velocity_x == 0 && sphere.velocity_y == 0 && sphere.vertical_velocity == 0 { break; }
        campaign.step(PlayerCommand::default(), 0);
    }
    assert_eq!(campaign.simulation().source_arena().handle(reward_slot), Some(reward_handle));
    let sphere = *campaign.simulation().world_objects().spheres().iter()
        .find(|row| row.source_entity_index == reward_slot && row.active && !row.pending_delete)
        .expect("real death sphere remains live");
    assert_eq!((sphere.owner_entity_index, sphere.player_entity_index, sphere.mana), (0, 0, 300));
    eprintln!("earned-mana Goat death: goat={goat_slot} shots={shots} sphere={reward_slot} position={:?} mana={} generation={reward_handle:?}", sphere.position, sphere.mana);
    let capacity_before = campaign.simulation().shared_spells().player_entity().max_mana;
    let castle_mana_before = campaign.simulation().world_objects().castle_for_owner(player).unwrap().mana;
    // Position the actual rival near the real neutral death sphere and limit
    // its available inventory to Possession. Its selector, target relation,
    // holder activation and provisional owner write remain source-scheduled.
    let rival_possession_holder = {
        let live = &mut campaign.simulation_mut().session.state.live;
        let rival_player = live.core.players.iter()
            .find(|row| row.entity_index == rival && row.is_ai)
            .expect("the other actual owner's player row");
        let holder = rival_player.enabled_spell_holders[1];
        assert_ne!(holder, 0, "the actual rival owns a Possession holder");
        for player in live.core.players.iter_mut().chain(live.shared_spells.players.iter_mut())
            .filter(|row| row.entity_index == rival)
        {
            for family in 0..player.enabled_spell_holders.len() {
                if family != 1 {
                    assert!(player.set_enabled_spell_holder_index(family, 0));
                }
            }
            player.spell_unlocked_levels[1] = 0;
            player.record[502 + 1] = 0;
            player.family_selected_tiers[1] = 0;
            player.record[528 + 1] = 0;
            // Keep the declared one-holder inventory and both selected hands
            // coherent with InitialiseSpells' normal menu-order projection.
            player.left_spell_slot_raw = 1;
            player.left_spell_slot = 1;
            player.right_spell_slot_raw = -1;
            player.right_spell_slot = 0;
            player.left_subspell_index = 0;
            player.right_subspell_index = 0;
            player.selected_subspell_index = 0;
            player.selected_spell_ui_index = crate::SOURCE_SPELL_INDEX_MAP.iter()
                .position(|family| *family == 1).unwrap() as u8;
            player.record[554..556].copy_from_slice(&1_i16.to_le_bytes());
            player.record[556..558].copy_from_slice(&(-1_i16).to_le_bytes());
            player.record[558..560].fill(0);
            player.record[561] = player.selected_spell_ui_index;
            player.record[562] = 0;
        }
        holder
    };
    let mut rival_approach = Position {
        x: sphere.position.x.wrapping_sub(1_536),
        y: sphere.position.y,
        z: sphere.position.z.wrapping_add(512),
    };
    rival_approach.z = rival_approach.z.max(
        campaign.simulation().canonical_terrain().ground_height(rival_approach).wrapping_add(256));
    campaign.simulation_mut().set_entity_position(rival, rival_approach).unwrap();
    let (rival_yaw, _) = crate::combat::projectile::projectile_guidance_angles(rival_approach, sphere.position);
    campaign.simulation_mut().session.state.live.arena.entities[usize::from(rival)].set_yaw(rival_yaw);
    let mut saw_rival_mode6 = false;
    let mut saw_rival_flyer = false;
    let mut saw_rival_relation = false;
    let mut rival_states = Vec::new();
    for _ in 0..256 {
        campaign.step(PlayerCommand::default(), 0);
        let sim = campaign.simulation();
        assert_eq!(sim.source_arena().handle(reward_slot), Some(reward_handle),
            "the contested reward must remain the original sphere generation");
        saw_rival_mode6 |= sim.nyphur_dispatch_traces().iter().any(|trace|
            trace.source_slot == rival && trace.state_byte == 6);
        for trace in sim.nyphur_dispatch_traces().iter().filter(|trace| trace.source_slot == rival) {
            let observation = (trace.state_byte, sim.entities()[usize::from(rival)].source_word_96());
            if rival_states.last() != Some(&observation) { rival_states.push(observation); }
        }
        saw_rival_flyer |= sim.world_objects().possession_projectiles().iter().any(|row|
            row.source_id_entity_index == rival && row.holder_entity_index == rival_possession_holder);
        saw_rival_relation |= sim.world_objects().spheres().iter().any(|row|
            row.active && row.source_entity_index == reward_slot && row.player_entity_index == rival);
        if saw_rival_mode6 && saw_rival_flyer && saw_rival_relation { break; }
    }
    assert!(saw_rival_mode6 && saw_rival_flyer && saw_rival_relation,
        "the actual rival must select, cast at and contest this death sphere: mode6={saw_rival_mode6} flyer={saw_rival_flyer} relation={saw_rival_relation} states={rival_states:?} upkeep={:?} inventory={:?} rival={:?} sphere={:?}",
        campaign.simulation().nyphur_common_upkeep(),
        campaign.simulation().players().iter().find(|row| row.entity_index == rival),
        campaign.simulation().entities()[usize::from(rival)],
        campaign.simulation().world_objects().spheres().iter().find(|row| row.source_entity_index == reward_slot));
    // Move the actual rival away after its successful contest; its projectile
    // and impact continue under the ordinary scheduler.
    let mut rival_departure = rival_approach;
    rival_departure.x = rival_departure.x.wrapping_add(16_384);
    rival_departure.z = rival_departure.z.max(
        campaign.simulation().canonical_terrain().ground_height(rival_departure).wrapping_add(512));
    campaign.simulation_mut().set_entity_position(rival, rival_departure).unwrap();
    for _ in 0..256 {
        if !campaign.simulation().world_objects().possession_projectiles().iter().any(|row|
            row.source_id_entity_index == rival && row.active)
            && !campaign.simulation().world_objects().possession_effects().iter().any(|row|
                row.source_id_entity_index == rival && row.active) { break; }
        campaign.step(PlayerCommand::default(), 0);
    }
    assert!(!campaign.simulation().world_objects().possession_projectiles().iter().any(|row|
        row.source_id_entity_index == rival && row.active)
        && !campaign.simulation().world_objects().possession_effects().iter().any(|row|
            row.source_id_entity_index == rival && row.active),
        "the rival's actual flyer and effect must finish before the public reclaim");
    assert_eq!(campaign.simulation().source_arena().handle(reward_slot), Some(reward_handle));
    assert!(campaign.simulation().world_objects().spheres().iter().any(|row|
        row.active && row.source_entity_index == reward_slot && row.player_entity_index == rival),
        "the same generation remains contested before the human reclaims it");
    let possession_ui = crate::SOURCE_SPELL_INDEX_MAP.iter().position(|family| *family == 1).unwrap() as i8;
    let possession_holder = campaign.simulation().shared_spells().local_player().enabled_spell_holders[1];
    for _ in 0..64 {
        let sim = campaign.simulation();
        let holder = sim.shared_spells().pickup(possession_holder).unwrap();
        if holder.active_value == 0 && sim.shared_spells().player_entity().mana >= holder.max_mana { break; }
        campaign.step(PlayerCommand::default(), 0);
    }
    let sim = campaign.simulation();
    let holder = sim.shared_spells().pickup(possession_holder).unwrap();
    assert!(holder.active_value == 0 && sim.shared_spells().player_entity().mana >= holder.max_mana,
        "the real owner must afford its public Possession holder");
    let target = campaign.simulation().possession_guidance_target_top_for_test(reward_slot).unwrap();
    let mut approach = Position { x: target.x.wrapping_sub(768), y: target.y, z: target.z.wrapping_add(512) };
    approach.z = approach.z.max(campaign.simulation().canonical_terrain().ground_height(approach).wrapping_add(256));
    campaign.simulation_mut().set_entity_position(player, approach).unwrap();
    let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(approach, target);
    campaign.simulation_mut().set_level2_player_aim_for_test(yaw, pitch);
    campaign.step(PlayerCommand { opcode: 6, argument_1: possession_ui, flags: 0x40,
        ..PlayerCommand::default() }, 0);
    let mut saw_possession_flyer = false;
    let mut saw_possession_effect = false;
    let mut saw_claim = false;
    let mut possession_flyer_handle = None;
    let mut possession_effect_handle = None;
    for _ in 0..64 {
        let sim = campaign.simulation();
        if let Some(row) = sim.world_objects().possession_projectiles().iter().find(|row| row.source_id_entity_index == player) {
            saw_possession_flyer = true;
            possession_flyer_handle = possession_flyer_handle.or_else(|| sim.source_arena().handle(row.source_entity_index));
        }
        if let Some(row) = sim.world_objects().possession_effects().iter().find(|row| row.source_id_entity_index == player
            && possession_flyer_handle.is_some_and(|handle| handle.source_slot == row.projectile_entity_index)) {
            saw_possession_effect = true;
            possession_effect_handle = possession_effect_handle.or_else(|| sim.source_arena().handle(row.source_entity_index));
        }
        saw_claim |= sim.world_objects().events()[events_before..].iter().any(|event| matches!(event,
            EconomyEvent::ManaSphereClaimed { sphere_id, owner_entity_index }
                if *sphere_id == u32::from(reward_slot) && *owner_entity_index == player));
        if saw_claim { break; }
        campaign.step(PlayerCommand::default(), 0);
    }
    assert!(saw_possession_flyer && saw_possession_effect && saw_claim,
        "the real public Possession flyer/effect must claim this exact death sphere");
    let possession_flyer_handle = possession_flyer_handle.expect("actual Possession flyer generation");
    let possession_effect_handle = possession_effect_handle.expect("actual Possession effect generation");
    assert_eq!(campaign.simulation().source_arena().handle(reward_slot), Some(reward_handle));
    assert!(campaign.simulation().world_objects().spheres().iter().any(|row| {
        row.source_entity_index == reward_slot && row.active
            && row.owner_entity_index == player && row.player_entity_index == player
    }), "the claimed generation must carry the actual player's source relations");
    // Publish the new relation through the next source census before checking
    // owner-capacity rows; the claim itself can occur after the prior census.
    campaign.step(PlayerCommand::default(), 0);
    eprintln!("earned-mana public claim: root={} sphere={} owner={player}", root.source_entity_index, reward_slot);
    let mut collected = None;
    let mut deposited = false;
    let mut saw_capacity = false;
    let mut collector_trace = Vec::new();
    let mut reward_retirement_event_end = None;
    // The observed collector carries real mana toward the Castle at turn
    // 511; allow the remaining ordinary scheduled return trip to finish.
    for turn in 0..768 {
        let sim = campaign.simulation();
        let original_live = sim.source_arena().handle(reward_slot) == Some(reward_handle);
        if !original_live && reward_retirement_event_end.is_none() {
            reward_retirement_event_end = Some(sim.world_objects().events().len());
        }
        if matches!(turn, 0 | 1 | 7 | 31 | 127 | 511 | 767) {
            collector_trace.push((turn,
                sim.world_objects().castle_for_owner(player).map(|row|
                    (row.source_entity_index, row.position, row.level, row.phase, row.mana, row.defender_slots)),
                sim.world_objects().spheres().iter().find(|row| row.source_entity_index == reward_slot).map(|row|
                    (row.position, row.velocity_x, row.velocity_y, row.vertical_velocity, row.player_entity_index,
                        row.assigned_defender_slot, row.pending_delete, row.control_flags)),
                sim.world_objects().castle_children().iter().filter(|row| row.source_class == 3 && row.model == 3)
                    .map(|row| (row.source_entity_index, row.owner_entity_index, row.id_entity_index,
                        row.position, row.action, row.source_byte_3e, row.target_sphere_slot, row.mana, row.life))
                    .collect::<Vec<_>>(),
                sim.shared_spells().player_entity().max_mana));
            eprintln!("earned-mana collector snapshot: {:#?}", collector_trace.last().unwrap());
        }
        if original_live {
            assert!(sim.world_objects().owner_mana_rows.iter().filter(|row| row.source_entity_index == reward_slot)
                .all(|row| row.player_entity_index != rival),
                "the actual claimed sphere generation must never enter the other owner's census");
        }
        saw_capacity |= sim.shared_spells().player_entity().max_mana >= capacity_before + sphere.mana;
        let collection_end = reward_retirement_event_end.unwrap_or_else(|| sim.world_objects().events().len());
        for event in &sim.world_objects().events()[reward_event_start..collection_end] {
            match event {
                EconomyEvent::CastleDefenderCollectedSphere { sphere_id, defender_slot, mana }
                    if *sphere_id == u32::from(reward_slot) && *mana == sphere.mana
                        && sim.world_objects().castle_children().iter().any(|row| row.source_entity_index == *defender_slot
                            && row.source_class == 3 && row.model == 3 && row.id_entity_index == player) => collected = Some(*defender_slot),
                _ => {}
            }
        }
        deposited |= sim.world_objects().events()[reward_event_start..].iter().any(|event| matches!(event,
            EconomyEvent::CastleDefenderArrived { defender_slot, castle_id, mana }
                if Some(*defender_slot) == collected && *castle_id == root.source_entity_index && *mana == sphere.mana));
        if deposited && saw_capacity && sim.source_arena().handle(reward_slot) != Some(reward_handle)
            && sim.source_arena().handle(possession_flyer_handle.source_slot) != Some(possession_flyer_handle)
            && sim.source_arena().handle(possession_effect_handle.source_slot) != Some(possession_effect_handle) { break; }
        campaign.step(PlayerCommand::default(), 0);
        assert!(campaign.simulation().dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    }
    assert!(collected.is_some() && deposited,
        "the actual owned collector must deliver this sphere to its Castle: claim_position={:?}, trace={collector_trace:#?}, matching_events={:?}",
        sphere.position, campaign.simulation().world_objects().events()[reward_event_start..].iter().filter(|event| matches!(event,
            EconomyEvent::ManaSphereClaimed { .. } | EconomyEvent::ManaSphereCollected { .. }
                | EconomyEvent::CastleDefenderCollectedSphere { .. } | EconomyEvent::CastleDefenderArrived { .. }))
            .collect::<Vec<_>>());
    assert!(saw_capacity, "the source owner census must expose the earned mana as capacity");
    assert_ne!(campaign.simulation().source_arena().handle(reward_slot), Some(reward_handle),
        "the collected sphere's original generation must cross ordinary reclaim");
    assert_ne!(campaign.simulation().source_arena().handle(possession_flyer_handle.source_slot), Some(possession_flyer_handle),
        "the actual Possession flyer generation must cross ordinary reclaim");
    assert_ne!(campaign.simulation().source_arena().handle(possession_effect_handle.source_slot), Some(possession_effect_handle),
        "the actual Possession effect generation must cross ordinary reclaim");
    assert_eq!(campaign.simulation().source_arena().handle(root.source_entity_index), Some(root_handle));
    assert_eq!(campaign.simulation().source_arena().handle(rival_root), Some(rival_handle));
    assert_eq!(campaign.simulation().world_objects().castle_for_owner(rival).unwrap().source_entity_index, rival_root);
    let economy = campaign.simulation().world_objects();
    assert_eq!(economy.castle_for_owner(player).unwrap().mana, castle_mana_before + sphere.mana,
        "the actual owned Castle receives this one sphere once");
    let reward_retirement_event_end = reward_retirement_event_end
        .expect("the original sphere generation crosses an observed source boundary");
    eprintln!("earned-mana original sphere event interval: {:?}",
        economy.events()[reward_event_start..reward_retirement_event_end].iter().filter(|event| matches!(event,
            EconomyEvent::ManaSphereSpawned { sphere_id, .. }
                | EconomyEvent::ManaSphereClaimed { sphere_id, .. }
                | EconomyEvent::CastleDefenderCollectedSphere { sphere_id, .. }
                if *sphere_id == u32::from(reward_slot))).collect::<Vec<_>>());
    assert_eq!(economy.events()[reward_event_start..reward_retirement_event_end].iter().filter(|event| matches!(event,
        EconomyEvent::CastleDefenderCollectedSphere { sphere_id, .. }
            if *sphere_id == u32::from(reward_slot))).count(), 1,
        "the original sphere generation must be collected exactly once");
    assert_eq!(economy.events()[reward_event_start..].iter().filter(|event| matches!(event,
        EconomyEvent::CastleDefenderArrived { defender_slot, castle_id, mana }
            if Some(*defender_slot) == collected && *castle_id == root.source_entity_index && *mana == sphere.mana)).count(), 1,
        "the owned collector must deposit this payload exactly once");
    let live = &campaign.simulation().session.state.live;
    if let Some(row) = economy.owner_mana_rows.iter().find(|row| row.source_entity_index == reward_slot) {
        let replacement = campaign.simulation().source_arena().handle(reward_slot)
            .expect("an owner-mana row at the retired slot must belong to a live replacement");
        assert_ne!(replacement, reward_handle, "a retired sphere generation cannot retain owner credit");
        let current = match campaign.simulation().source_arena().resolve(replacement) {
            Some(crate::campaign::source_arena::SourceEntityView::Dynamic(ArenaObjectKind::ManaSphere)) => {
                // Typed sphere ownership retires the raw shadow; inspect the
                // current generation's live sphere, not that zeroed row.
                let sphere = economy.spheres().iter().find(|sphere|
                    sphere.active && sphere.source_entity_index == reward_slot)
                    .expect("current typed sphere");
                (10, 39, sphere.player_entity_index, sphere.mana)
            }
            _ => {
                let raw = &live.arena.entities[usize::from(reward_slot)];
                (raw.class, raw.model, raw.source_player_entity_index(), raw.mana)
            }
        };
        assert_eq!((row.source_class, row.source_model, row.player_entity_index, row.mana), current,
            "a reused slot's census must describe its current physical occupant");
    }
    assert_eq!(live.arena.entities[usize::from(player)].max_mana,
        economy.owner_max_mana_capacity(player), "the actual player uses the source census");
    assert_eq!(live.arena.entities[usize::from(rival)].max_mana,
        economy.owner_max_mana_capacity(rival), "the other actual owner uses its own source census");
    for (owner, baseline) in [(player, initial_player_max), (rival, initial_rival_max)] {
        let expected = economy.owner_mana_rows.iter()
            .filter(|row| row.active && row.player_entity_index == owner)
            .fold(baseline, |total, row| total.saturating_add(row.mana));
        assert_eq!(economy.owner_max_mana_capacity(owner), expected,
            "each owner receives its current source rows exactly once: owner={owner}");
    }

    // Capacity is not current mana. Refill through the ordinary in-Castle
    // source upkeep, then spend the actually earned excess on a public cast.
    let root_position = campaign.simulation().world_objects().castle_for_owner(player).unwrap().position;
    let inside = Position { z: root_position.z.wrapping_add(512), ..root_position };
    campaign.simulation_mut().set_entity_position(player, inside).unwrap();
    for _ in 0..128 {
        if campaign.simulation().shared_spells().player_entity().mana > initial_player_max { break; }
        campaign.step(PlayerCommand::default(), 0);
    }
    let before = campaign.simulation().shared_spells().player_entity().clone();
    assert!(before.mana > initial_player_max, "normal source regeneration must reach earned capacity");
    let hud = campaign.simulation().day_hud_for(selection).expect("actual campaign HUD observation");
    assert_eq!((hud.local_player_mana, hud.local_player_max_mana), (before.mana, before.max_mana));
    let fire_holder_state = campaign.simulation().shared_spells().pickup(fire_holder).unwrap();
    let fire_cost = fire_holder_state.max_mana;
    assert!(fire_holder_state.active_value == 0 && fire_cost > 0 && before.mana >= fire_cost,
        "the actual physical Fireball holder must be cold and affordable");
    assert!(before.mana_regen >= 0, "the owner must not carry an unrelated pending charge");
    let existing_flyers = campaign.simulation().world_objects().fireball_projectiles().iter()
        .filter_map(|row| campaign.simulation().source_arena().handle(row.source_entity_index))
        .collect::<Vec<_>>();
    campaign.simulation_mut().set_level2_player_aim_for_test(0, 0);
    campaign.step(PlayerCommand { opcode: 6, argument_1: fire_ui, flags: 0x40,
        ..PlayerCommand::default() }, 0);
    let after = campaign.simulation().shared_spells().player_entity().clone();
    assert_eq!(after.mana_regen, -fire_cost,
        "the fresh Fireball holder must charge its physical price to actual parent upkeep");
    let fresh_flyer = campaign.simulation().world_objects().fireball_projectiles().iter()
        .filter(|row| row.active && row.owner_entity_index == player)
        .filter_map(|row| campaign.simulation().source_arena().handle(row.source_entity_index))
        .find(|handle| !existing_flyers.contains(handle))
        .expect("the paid public cast must produce a fresh active owner flyer generation");
    let hud = campaign.simulation().day_hud_for(selection).expect("HUD after public spend");
    assert_eq!((hud.local_player_mana, hud.local_player_max_mana), (after.mana, after.max_mana));
    campaign.step(PlayerCommand::default(), 0);
    let player_handle = campaign.simulation().source_arena().handle(player).unwrap();
    let (before_upkeep, after_upkeep) = campaign.simulation().cf10_production_schedule_receipts().into_iter()
        .find_map(|receipt| match receipt {
            crate::campaign::schedule::ScheduleReceipt::EpilogueCompleted {
                slot, original, current: crate::campaign::schedule::CurrentOccupant::Known { selector, .. }, ..
            } if slot == player => {
                let before = original.observed_player_resources()?;
                let after = selector.observed_player_resources()?;
                (before.0 == player_handle && before.2 == -fire_cost).then_some((before, after))
            }
            _ => None,
        }).expect("the actual player callback must consume this holder's pending charge");
    assert_eq!(after_upkeep.0, player_handle);
    assert_eq!(after_upkeep.1, before_upkeep.1.wrapping_add(before_upkeep.2).clamp(0, before_upkeep.3),
        "the scheduled player consumes the actual pending cost before ordinary regeneration");
    let debited = campaign.simulation().shared_spells().player_entity().clone();
    let hud = campaign.simulation().day_hud_for(selection).expect("HUD after source mana debit");
    assert_eq!((hud.local_player_mana, hud.local_player_max_mana), (debited.mana, debited.max_mana));
    for _ in 0..128 {
        let sim = campaign.simulation();
        if sim.shared_spells().pickup(fire_holder).unwrap().active_value == 0
            && sim.source_arena().handle(fresh_flyer.source_slot) != Some(fresh_flyer) { break; }
        campaign.step(PlayerCommand::default(), 0);
        assert!(campaign.simulation().dispatch_events().iter().all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })));
    }
    assert_eq!(campaign.simulation().shared_spells().pickup(fire_holder).unwrap().active_value, 0,
        "the real paid holder must expire through its ordinary callbacks");
    assert_ne!(campaign.simulation().source_arena().handle(fresh_flyer.source_slot), Some(fresh_flyer),
        "the paid Fireball generation must cross normal source reclaim");
}

#[test]
fn level_two_mana_sphere_claim_synchronizes_the_source_player_relation() {
    let mut session = crate::native_world::tests::level_two_campaign_session();
    let player = session.state.entity_index;
    let producer = session.entities().iter()
        .filter(|row| row.active && row.class == 11 && row.source_id == 1)
        .min_by_key(|row| row.index)
        .expect("real imported group-1 switch producer").index;
    session.consume_authored_group(0, producer, 1)
        .expect("canonical group-1 source scan");
    let target_slot = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.active && !sphere.pending_delete)
        .expect("authored group supplies a mana sphere")
        .source_entity_index;
    let ground = {
        let sphere = session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == target_slot)
            .expect("selected mana sphere remains live");
        session.canonical_terrain().ground_height(sphere.position)
    };
    let baseline_events = session.world_objects().events().len();
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == target_slot)
            .expect("selected mana sphere remains mutable");
        sphere.owner_entity_index = 0;
        sphere.player_entity_index = 112;
        sphere.incoming_owner_entity_index = player;
        sphere.incoming_possession_payload = 0;
        sphere.control_flags &= !0x0020_0000;
        sphere.position.z = ground.saturating_add(1_024);
    }

    assert!(
        session.fixture_world_objects_mut().step_mana_sphere_slot(target_slot),
        "the selected source row executes"
    );
    let sphere = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == target_slot)
        .expect("airborne claimed sphere remains live");
    assert_eq!(sphere.owner_entity_index, player);
    assert_eq!(sphere.player_entity_index, player);
    assert_eq!(sphere.incoming_owner_entity_index, 0);
    assert_eq!(session.world_objects().events().len(), baseline_events + 1);
    assert_eq!(
        session.world_objects().events().last(),
        Some(&EconomyEvent::ManaSphereClaimed {
            sphere_id: sphere.id,
            owner_entity_index: player,
        })
    );
}

#[test]
fn level_two_mana_sphere_reclaims_contended_raw_relation_before_defender_selection() {
    let mut session = crate::native_world::tests::level_two_campaign_session();
    let player = session.state.entity_index;
    let rival = player.wrapping_add(1);
    let producer = session.entities().iter()
        .filter(|row| row.active && row.class == 11 && row.source_id == 1)
        .min_by_key(|row| row.index)
        .expect("real imported group-1 switch producer").index;
    session.consume_authored_group(0, producer, 1)
        .expect("canonical group-1 source scan");
    let target = *session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.active && !sphere.pending_delete)
        .expect("real authored group supplies a model-39 source");
    let neighbor = *session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.active && sphere.source_entity_index != target.source_entity_index)
        .expect("authored group supplies an untouched neighboring sphere");
    let target_slot = target.source_entity_index;
    let generation = session.world_objects().slot_generation(target_slot);
    let ground = session.canonical_terrain().ground_height(target.position);
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == target_slot)
            .unwrap();
        // Actual failed-route state: local semantic owner retained while
        // Nyphur sub_135C0 writes its provisional raw player relation.
        sphere.owner_entity_index = player;
        sphere.player_entity_index = rival;
        sphere.incoming_owner_entity_index = player;
        sphere.incoming_possession_payload = 0;
        sphere.control_flags &= !0x0020_0040;
        sphere.position.z = ground.saturating_add(1_024);
    }
    let before = *session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == target_slot)
        .unwrap();
    // The direct callbacks below run within an UpdateEntities source pass:
    // its prologue links model-39 records before either callback observes them.
    session.fixture_world_objects_mut().rebuild_possession_guidance_source_slots();
    assert!(session
        .world_objects()
        .possession_guidance_source_slots
        .contains(&target_slot));
    let events_before = session.world_objects().events().len();
    assert_ne!(
        session
            .world_objects()
            .select_castle_defender_sphere(before.position, player, 0, 0),
        Some(target_slot),
        "semantic ownership alone cannot satisfy the real defender's raw relation gate"
    );
    assert!(session.fixture_world_objects_mut().step_mana_sphere_slot(target_slot));
    let reclaimed = *session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == target_slot)
        .unwrap();
    assert_eq!(
        (reclaimed.owner_entity_index, reclaimed.player_entity_index),
        (player, player)
    );
    assert_eq!(
        (
            reclaimed.incoming_owner_entity_index,
            reclaimed.incoming_possession_payload
        ),
        (0, 0)
    );
    assert_eq!(
        session.world_objects().events()[events_before..],
        [EconomyEvent::ManaSphereClaimed {
            sphere_id: target.id,
            owner_entity_index: player,
        },]
    );
    assert_eq!(
        session
            .world_objects()
            .select_castle_defender_sphere(reclaimed.position, player, 0, 0),
        Some(target_slot),
        "the reclaimed source relation feeds the ordinary Castle defender selector"
    );
    assert_eq!(reclaimed.mana, before.mana);
    assert_eq!(reclaimed.entity_rng, before.entity_rng);
    assert_eq!(session.world_objects().slot_generation(target_slot), generation);
    assert_eq!(
        session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == neighbor.source_entity_index),
        Some(&neighbor)
    );

    // An already-matching raw relation does not publish another claim.
    let events_before = session.world_objects().events().len();
    session
        .fixture_world_objects_mut()
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == target_slot)
        .unwrap()
        .incoming_owner_entity_index = player;
    assert!(session.fixture_world_objects_mut().step_mana_sphere_slot(target_slot));
    assert_eq!(session.world_objects().events().len(), events_before);

    // Tier zero still cannot reclaim a protected rival relation. A real
    // nonzero incoming source payload is the existing protected override.
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == target_slot)
            .unwrap();
        sphere.player_entity_index = rival;
        sphere.control_flags |= 0x0020_0000;
        sphere.incoming_owner_entity_index = player;
    }
    assert!(session.fixture_world_objects_mut().step_mana_sphere_slot(target_slot));
    assert_eq!(session.world_objects().events().len(), events_before);
    let protected = *session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == target_slot)
        .unwrap();
    assert_eq!(protected.player_entity_index, rival);
    assert_eq!(protected.incoming_owner_entity_index, 0);
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == target_slot)
            .unwrap();
        sphere.incoming_owner_entity_index = player;
        sphere.incoming_possession_payload = 1;
    }
    assert!(session.fixture_world_objects_mut().step_mana_sphere_slot(target_slot));
    let restored = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == target_slot)
        .unwrap();
    assert_eq!(
        (restored.owner_entity_index, restored.player_entity_index),
        (player, player)
    );
    assert_ne!(restored.control_flags & 0x0020_0000, 0);
    assert_eq!(session.world_objects().events().len(), events_before + 1);
    assert_eq!(restored.entity_rng, before.entity_rng);
    assert_eq!(session.world_objects().slot_generation(target_slot), generation);
    assert_eq!(
        session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == neighbor.source_entity_index),
        Some(&neighbor)
    );
}

#[test]
fn model23_mana_sphere_lift_uses_raw_holder_word2c_and_rejects_a_stale_slot() {
    let mut session = crate::native_world::tests::level_two_campaign_session();
    let terrain = session.canonical_terrain().clone();
    let holder_slot = session.state.entity_index;
    let holder_position = Position {
        x: 20_000,
        y: 20_000,
        z: 12_000,
    };
    let sphere = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(
            0,
            0,
            Position {
                z: holder_position.z - 8,
                ..holder_position
            },
        )
        .expect("the ordinary source constructor allocates a sphere");
    let sphere_slot = sphere.source_entity_index;
    let mut entities = session.entities().to_vec();
    let raw_holder = &mut entities[usize::from(holder_slot)];
    raw_holder.active = true;
    raw_holder.index = holder_slot;
    raw_holder.class = 5;
    raw_holder.model = 23;
    raw_holder.position = holder_position;
    raw_holder.record[67] = 5;
    raw_holder.record[68] = 23;
    raw_holder.record[44..46].copy_from_slice(&0x1234_u16.to_le_bytes());
    raw_holder.record[48..50].copy_from_slice(&48_i16.to_le_bytes());
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres_mut()
            .iter_mut()
            .find(|row| row.source_entity_index == sphere_slot)
            .expect("allocated sphere remains live");
        sphere.position = Position {
            z: holder_position.z - 8,
            ..holder_position
        };
        sphere.vertical_velocity = 0;
        sphere.assigned_defender_slot = holder_slot;
        sphere.control_flags |= 0x40;
    }
    let before_lift_proposal = Position {
        x: 17,
        y: 29,
        z: -13,
    };
    terrain.set_source_predicted_position(before_lift_proposal);
    {
        let live = &mut session.session.state.live;
        assert!(live.arena.objects.step_mana_sphere_slot(
            sphere_slot,
            &terrain,
            &mut entities,
            |_| 105,
        ));
    }
    let lifted = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.source_entity_index == sphere_slot)
        .expect("lifted sphere remains live");
    assert_eq!(lifted.position.z, holder_position.z + 40);
    assert_eq!(
        terrain.source_predicted_position(),
        lifted.position,
        "35940 publishes the clamped proposal before the actual position copy"
    );
    assert_ne!(lifted.control_flags & 0x40, 0);
    assert_eq!(lifted.phase, sphere.phase.wrapping_add(1));

    // Configured fixed-record exception: source35940 tests only the holder's
    // current class/model, including a retained inactive/dead/hidden record.
    // This does not assert an ordinary producer for that retained state.
    entities[usize::from(holder_slot)].active = false;
    entities[usize::from(holder_slot)].set_life(-1);
    entities[usize::from(holder_slot)].set_control_flags(0x400);
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres_mut()
            .iter_mut()
            .find(|row| row.source_entity_index == sphere_slot)
            .unwrap();
        sphere.position = Position {
            z: holder_position.z - 8,
            ..holder_position
        };
        sphere.control_flags |= 0x40;
    }
    terrain.set_source_predicted_position(before_lift_proposal);
    assert!(session.session.state.live.arena.objects.step_mana_sphere_slot(
        sphere_slot,
        &terrain,
        &mut entities,
        |_| 105,
    ));
    let retained_lift = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.source_entity_index == sphere_slot)
        .unwrap();
    assert_eq!(retained_lift.position.z, holder_position.z + 40);
    assert_ne!(retained_lift.control_flags & 0x40, 0);
    assert_eq!(terrain.source_predicted_position(), retained_lift.position);

    // A reused raw slot must not be rescued by an older typed relation. The
    // failed holder check consumes this visit and preserves its source tail.
    entities[usize::from(holder_slot)].model = 2;
    entities[usize::from(holder_slot)].record[68] = 2;
    let stale_position = Position {
        z: holder_position.z - 8,
        ..holder_position
    };
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres_mut()
            .iter_mut()
            .find(|row| row.source_entity_index == sphere_slot)
            .expect("sphere remains live for stale-holder case");
        sphere.position = stale_position;
        sphere.vertical_velocity = 0;
        sphere.control_flags |= 0x40;
    }
    let phase_before_stale = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.source_entity_index == sphere_slot)
        .unwrap()
        .phase;
    let rejected_proposal = Position {
        x: 31,
        y: 53,
        z: -23,
    };
    terrain.set_source_predicted_position(rejected_proposal);
    {
        let live = &mut session.session.state.live;
        assert!(live.arena.objects.step_mana_sphere_slot(
            sphere_slot,
            &terrain,
            &mut entities,
            |_| 105,
        ));
    }
    let rejected = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.source_entity_index == sphere_slot)
        .expect("stale-holder sphere remains live");
    assert_eq!(rejected.position, stale_position);
    assert_eq!(rejected.control_flags & 0x40, 0);
    assert_eq!(rejected.phase, phase_before_stale.wrapping_add(1));
    assert_eq!(
        terrain.source_predicted_position(),
        rejected_proposal,
        "a rejected current holder does not write predictedAxis"
    );

    // A valid source holder beyond the exact 1024-unit attraction radius
    // also clears the claim without proposing or applying any movement.
    entities[usize::from(holder_slot)].model = 23;
    entities[usize::from(holder_slot)].record[68] = 23;
    let outside = Position {
        x: holder_position.x + 1_025,
        ..holder_position
    };
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres_mut()
            .iter_mut()
            .find(|row| row.source_entity_index == sphere_slot)
            .unwrap();
        sphere.position = outside;
        sphere.control_flags |= 0x40;
    }
    terrain.set_source_predicted_position(rejected_proposal);
    assert!(session.session.state.live.arena.objects.step_mana_sphere_slot(
        sphere_slot,
        &terrain,
        &mut entities,
        |_| 105,
    ));
    let outside_sphere = session
        .world_objects()
        .spheres()
        .iter()
        .find(|row| row.source_entity_index == sphere_slot)
        .unwrap();
    assert_eq!(outside_sphere.position, outside);
    assert_eq!(outside_sphere.control_flags & 0x40, 0);
    assert_eq!(terrain.source_predicted_position(), rejected_proposal);
}

#[test]
fn level_two_economy_conformance_death_split_and_merge_vectors() {
    // Pinned remc2 6806c72, EventsFunctions.cpp:26867-26915
    // (TransformEntityToManaSphere_36BA0): the inner fraction shadows the
    // outer loop bound, so even true creates ONE sphere with all mana.
    // The source also advances the sphere-local RNG
    // twice before deriving yaw and speed and clears the dying owner.
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut split = inspection
        .level2_reset_session()
        .expect("economy split session");
    // InitialiseSpells_54A50 reserves the live family-0..3 holder rows
    // before the economy's first ordinary allocation.  Derive the
    // remaining stack from the inspected inactive census rather than
    // baking the pre-holder baseline into this conformance vector.
    let holder_slots = split
        .shared_spells()
        .dynamic_pickups()
        .iter()
        .map(|holder| holder.index)
        .collect::<Vec<_>>();
    let mut expected_free_stack = inspection
        .entities()
        .iter()
        .filter(|entity| {
            entity.index != 0 && !entity.active && !holder_slots.contains(&entity.index)
        })
        .map(|entity| entity.index)
        .collect::<Vec<_>>();
    expected_free_stack.sort_unstable_by(|left, right| right.cmp(left));
    assert_eq!(split.world_objects().slots.free_slots, expected_free_stack);
    let expected_slots = split
        .world_objects()
        .slots.free_slots
        .iter()
        .rev()
        .take(1)
        .copied()
        .collect::<Vec<_>>();
    let first_slot = expected_slots[0];
    let first_seed = first_slot.wrapping_add(split.runtime().random_state as u16);
    let first_rng = next_rng16(first_seed);
    let second_rng = next_rng16(first_rng);
    let baseline_hash = split.world_objects().reset_hash();
    split.fixture_world_objects_mut().begin_turn();
    let sphere_ids = split.fixture_world_objects_mut().spawn_mana_spheres_from_death(
        42,
        Position {
            x: 384,
            y: 62_080,
            z: 1_024,
        },
        0x120,
        0x4321,
        17_000,
        121,
        true,
    );
    assert_eq!(
        sphere_ids,
        expected_slots
            .iter()
            .map(|slot| u32::from(*slot))
            .collect::<Vec<_>>()
    );
    assert_eq!(split.world_objects().source_rng.get(&42), Some(&0x4321));
    assert_eq!(split.world_objects().source_owner(42), 0);
    assert_eq!(split.world_objects().events().len(), 1);
    let first = split
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.id == sphere_ids[0])
        .expect("first spawned sphere");
    assert_eq!(first.entity_rng, second_rng);
    assert_eq!(
        first.yaw,
        i16::try_from((i32::from(first_rng % 0x71) + i32::from(0x120_i16) - 56) & 0x07ff)
            .expect("source yaw fits")
    );
    assert_eq!(first.mana, 17_000);
    assert_eq!(
        split
            .world_objects()
            .spheres()
            .iter()
            .map(|sphere| sphere.mana)
            .collect::<Vec<_>>(),
        vec![17_000]
    );
    for (event, &sphere_id) in split.world_objects().events().iter().zip(&sphere_ids) {
        assert_eq!(
            *event,
            EconomyEvent::ManaSphereSpawned {
                sphere_id,
                source_entity_index: 42,
                mana: split
                    .world_objects()
                    .spheres()
                    .iter()
                    .find(|sphere| sphere.id == sphere_id)
                    .expect("spawned sphere")
                    .mana,
            }
        );
    }
    split.reset();
    assert_eq!(split.world_objects().reset_hash(), baseline_hash);
    assert!(split.world_objects().spheres().is_empty());
    let mut invalid_merge = inspection
        .level2_reset_session()
        .expect("invalid merge session");
    invalid_merge.fixture_world_objects_mut().begin_turn();
    assert!(!invalid_merge.fixture_world_objects_mut().merge_mana_spheres(0, 1));
    assert!(invalid_merge.world_objects().events().is_empty());

    // Pinned remc2 6806c72, EventsFunctions.cpp:26919-26997
    // (sub_36D50): neutral ownership adopts the other side, class-10
    // owners yield to non-class-10 owners, and non-class-10 ties choose
    // the source side when maxMana is equal.
    struct MergeVector {
        target_owner: u16,
        source_owner: u16,
        target_class: u8,
        source_class: u8,
        target_max_mana: i32,
        source_max_mana: i32,
        expected_owner: u16,
    }
    let vectors = [
        MergeVector {
            target_owner: 0,
            source_owner: 201,
            target_class: 0,
            source_class: 3,
            target_max_mana: 0,
            source_max_mana: 0,
            expected_owner: 201,
        },
        MergeVector {
            target_owner: 200,
            source_owner: 201,
            target_class: 10,
            source_class: 3,
            target_max_mana: 900,
            source_max_mana: 100,
            expected_owner: 201,
        },
        MergeVector {
            target_owner: 200,
            source_owner: 201,
            target_class: 3,
            source_class: 10,
            target_max_mana: 900,
            source_max_mana: 100,
            expected_owner: 200,
        },
        MergeVector {
            target_owner: 200,
            source_owner: 201,
            target_class: 10,
            source_class: 10,
            target_max_mana: 100,
            source_max_mana: 900,
            expected_owner: 200,
        },
        MergeVector {
            target_owner: 200,
            source_owner: 201,
            target_class: 3,
            source_class: 3,
            target_max_mana: 100,
            source_max_mana: 100,
            expected_owner: 201,
        },
    ];
    for vector in vectors {
        let mut session = inspection
            .level2_reset_session()
            .expect("merge vector session");
        session
            .fixture_world_objects_mut()
            .owner_class
            .insert(vector.target_owner, vector.target_class);
        session
            .fixture_world_objects_mut()
            .owner_class
            .insert(vector.source_owner, vector.source_class);
        session
            .fixture_world_objects_mut()
            .set_owner_max_mana(vector.target_owner, vector.target_max_mana);
        session
            .fixture_world_objects_mut()
            .set_owner_max_mana(vector.source_owner, vector.source_max_mana);
        let target_id = session
            .fixture_world_objects_mut()
            .spawn_mana_sphere_from_death(
                45,
                Position::default(),
                0,
                0x1111,
                100,
                vector.target_owner,
            )
            .expect("merge target");
        let source_id = session
            .fixture_world_objects_mut()
            .spawn_mana_sphere_from_death(
                46,
                Position::default(),
                0,
                0x2222,
                50,
                vector.source_owner,
            )
            .expect("merge source");
        session.fixture_world_objects_mut().begin_turn();
        assert!(session.fixture_world_objects_mut().merge_mana_spheres(
            u16::try_from(target_id).expect("target slot"),
            u16::try_from(source_id).expect("source slot"),
        ));
        let target = session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.id == target_id)
            .expect("merged target");
        assert_eq!(
            (
                target.owner_entity_index,
                target.player_entity_index,
                target.mana,
            ),
            (vector.expected_owner, vector.expected_owner, 150),
            "sub_36D50 keeps the semantic owner and raw player relation on the same winning side"
        );
        assert!(
            session
                .world_objects()
                .spheres()
                .iter()
                .all(|sphere| sphere.id != source_id)
        );
        assert_eq!(
            session.world_objects().events(),
            &[EconomyEvent::ManaSpheresMerged {
                target_sphere_id: target_id,
                source_sphere_id: source_id,
                owner_entity_index: vector.expected_owner,
                mana: 50,
            }]
        );
    }
}

#[test]
fn level_two_death_marker_redirect_follows_current_frozen_mana_chain() {
    // Controlled source-order check. The public test above supplies the
    // actual death/claim producer; this one isolates 5E310's list walk.
    let session = crate::native_world::tests::level_two_campaign_session();
    let player = session.state.entity_index;
    let position = session.state.position;
    let terrain = session.canonical_terrain().clone();
    let mut arena = session.source_arena().clone();
    let spawn = |arena: &mut crate::campaign::source_arena::SourceArena, owner| {
        arena.objects.spawn_mana_sphere_from_death(901, position, 0, 1, 50, owner, &terrain).unwrap() as u16
    };
    let hidden = spawn(&mut arena, player);
    let freed = spawn(&mut arena, player);
    let tail = spawn(&mut arena, player);
    let spare = spawn(&mut arena, 0);
    let mut slots = vec![hidden, freed, tail, spare];
    slots.sort_unstable();
    assert_eq!(slots, vec![hidden, freed, tail, spare], "the controlled chain must retain its ordered tail");
    let chain = crate::campaign::source_arena::SourceManaChain::capture(&mut arena, slots);
    {
        let row = arena.objects.spheres_mut().iter_mut().find(|row| row.source_entity_index == hidden).unwrap();
        row.pending_delete = true;
        row.control_flags |= ENTITY_DRAW_DISABLED_BIT;
    }
    let born = spawn(&mut arena, player); // born after the frozen list was built
    assert!(arena.objects.merge_mana_spheres_with_entities(born, freed, Some(&mut arena.entities)));
    assert!(arena.objects.merge_mana_spheres_with_entities(born, spare, Some(&mut arena.entities)));
    assert_eq!((arena.entities[usize::from(freed)].class, arena.entities[usize::from(freed)].model), (0, 39));
    let mut marker_terrain = terrain.clone();
    let marker = crate::native_world::creatures::player_lifecycle::construct_death_marker(
        &mut arena, &mut marker_terrain, player, position,
    ).unwrap().unwrap().source_entity_index;
    assert_eq!(marker, spare, "the later freed slot is reused by the real marker constructor");
    assert_eq!(arena.redirect_mana_chain_to_marker(&chain, player, marker), 3,
        "hidden, freed and later live rows remain reachable in source order");
    assert_eq!(arena.objects.spheres().iter().find(|row| row.source_entity_index == hidden).unwrap().player_entity_index, marker);
    assert_eq!(arena.entities[usize::from(freed)].source_player_entity_index(), marker);
    assert_eq!(arena.objects.spheres().iter().find(|row| row.source_entity_index == tail).unwrap().player_entity_index, marker);
    assert_eq!(arena.objects.spheres().iter().find(|row| row.source_entity_index == born).unwrap().player_entity_index, player,
        "a same-pass birth absent from dword38523 is not redirected");
}

#[test]
fn level_two_marker_merge_resolves_current_slot_class_after_reuse() {
    // Controlled arbitration/reuse check. The connected gameplay test owns
    // the producer and consumer evidence; these values isolate 36D50's
    // class precedence even when maxMana would select the opposite side.
    let mut session = crate::native_world::tests::level_two_campaign_session();
    let victim = session.state.entity_index;
    let rival = session.players.iter().find(|row| row.entity_index != victim)
        .expect("actual rival owner").entity_index;
    let position = session.state.position;
    let marker = {
        let live = &mut session.session.state.live;
        crate::native_world::creatures::player_lifecycle::construct_death_marker(
            &mut live.arena, &mut live.terrain, victim, position,
        ).unwrap().expect("controlled marker allocation").source_entity_index
    };
    let marker_generation = session.world_objects().slot_generation(marker);
    let target = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(901, position, 0, 1, 100, victim).unwrap() as u16;
    let source = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(902, position, 0, 2, 50, rival).unwrap() as u16;
    {
        let arena = &mut session.session.state.live.arena;
        let chain = crate::campaign::source_arena::SourceManaChain::capture(arena, vec![target, source]);
        assert_eq!(arena.redirect_mana_chain_to_marker(&chain, victim, marker), 1);
    }
    session.fixture_world_objects_mut().set_owner_max_mana(marker, 2_000);
    session.fixture_world_objects_mut().set_owner_max_mana(rival, 0);
    let mut reverse = session.clone();
    let mut entities = session.entities().to_vec();
    entities[usize::from(source)].next_relation = Some(333);
    assert!(session.session.state.live.arena.objects
        .merge_mana_spheres_with_entities(target, source, Some(&mut entities)));
    let retained = &entities[usize::from(source)];
    assert_eq!((retained.class, retained.model, retained.mana,
        retained.source_player_entity_index(), retained.next_relation), (0, 39, 50, rival, Some(333)),
        "sub_57F20 clears only class and keeps the current model39 payload and chain link");
    let merged = session.world_objects().spheres().iter().find(|row| row.source_entity_index == target).unwrap();
    assert_eq!((merged.player_entity_index, merged.owner_entity_index, merged.mana), (rival, rival, 150));
    let mut entities = reverse.entities().to_vec();
    assert!(reverse.session.state.live.arena.objects
        .merge_mana_spheres_with_entities(source, target, Some(&mut entities)));
    let merged = reverse.world_objects().spheres().iter().find(|row| row.source_entity_index == source).unwrap();
    assert_eq!((merged.player_entity_index, merged.owner_entity_index, merged.mana), (rival, rival, 150),
        "the living claimant wins regardless of which sphere absorbs the other");

    // The marker's slot now becomes a class-3 carrier. No marker identity
    // may survive in the class used by a later source relation.
    session.fixture_world_objects_mut().player_death_markers.iter_mut()
        .find(|row| row.source_entity_index == marker).unwrap().active = false;
    session.fixture_world_objects_mut().reclaim_inactive_slots_at_source_boundary();
    let reused = session.fixture_world_objects_mut().spawn_mana_carrier(position, rival, 0).unwrap();
    assert_eq!(reused, marker);
    assert_ne!(session.world_objects().slot_generation(reused), marker_generation);
    let new_target = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(903, position, 0, 3, 100, reused).unwrap() as u16;
    let new_source = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(904, position, 0, 4, 50, rival).unwrap() as u16;
    // Make the old sidecar values prefer the rival, while the current class-3
    // carrier's real maxMana is larger than the current rival record. The
    // source compares current physical records, not the previous census.
    session.fixture_world_objects_mut().set_owner_max_mana(reused, 0);
    session.fixture_world_objects_mut().set_owner_max_mana(rival, 2_000);
    let mut entities = session.entities().to_vec();
    let carrier = session.world_objects().carriers().iter().find(|row| row.source_entity_index == reused).unwrap();
    assert!(carrier.max_mana > entities[usize::from(rival)].max_mana);
    assert!(session.session.state.live.arena.objects
        .merge_mana_spheres_with_entities(new_target, new_source, Some(&mut entities)));
    let merged = session.world_objects().spheres().iter().find(|row| row.source_entity_index == new_target).unwrap();
    assert_eq!((merged.player_entity_index, merged.owner_entity_index, merged.mana), (reused, reused, 150));
}

#[test]
fn level_two_mana_sphere_merge_reclaims_source_slot_immediately() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("Level 2 merge reclaim session");
    let baseline_free_slots = session.world_objects().free_slot_count();
    let target_slot = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(903, Position::default(), 0, 0x5678, 100, 0)
        .expect("target sphere allocation");
    let source_slot = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(904, Position::default(), 0, 0x6789, 50, 0)
        .expect("source sphere allocation");
    let target_generation = session
        .world_objects()
        .slot_generation(u16::try_from(target_slot).expect("target slot fits"));
    assert_eq!(session.world_objects().free_slot_count(), baseline_free_slots - 2);
    session.fixture_world_objects_mut().begin_turn();
    assert!(session.fixture_world_objects_mut().merge_mana_spheres(
        u16::try_from(target_slot).expect("target slot fits"),
        u16::try_from(source_slot).expect("source slot fits"),
    ));
    let neutral = session
        .world_objects()
        .spheres()
        .iter()
        .filter(|sphere| {
            sphere.active
                && !sphere.pending_delete
                && sphere.owner_entity_index == 0
                && sphere.player_entity_index == 0
        })
        .collect::<Vec<_>>();
    assert_eq!(neutral.len(), 1);
    assert_eq!(
        (
            neutral[0].source_entity_index,
            session
                .world_objects()
                .slot_generation(neutral[0].source_entity_index),
            neutral[0].mana,
        ),
        (
            u16::try_from(target_slot).expect("target slot fits"),
            target_generation,
            150,
        ),
        "a current-neutral census reselects the surviving target with the exact merged payload"
    );
    assert_eq!(
        session.world_objects().free_slot_count(),
        baseline_free_slots - 1,
        "sub_57F20 makes the absorbed source slot available immediately"
    );
    assert!(
        !session
            .world_objects()
            .map_chains()
            .linked_entity_indices()
            .contains(&u16::try_from(source_slot).expect("source slot fits"))
    );
    session.fixture_world_objects_mut().reclaim_inactive_slots();
    assert_eq!(
        session.world_objects().free_slot_count(),
        baseline_free_slots - 1,
        "reclaim pass must not double-release an already absorbed slot"
    );
}

#[test]
fn level_two_castle_four_passes_collect_a_disabled_sphere_once() {
    // Pinned remc2 6806c72, EndOfCastleProjectile_5F8F0 adds the first
    // owned model-39 row from the live chain and immediately calls
    // DisableEntityDrawing04_57F10. Later UpdateEntities passes cannot
    // find that disabled row again before its following-boundary reclaim.
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("four-pass Castle session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("action-4 Castle");
    let castle_position = session.world_objects().castle().expect("Castle").position;
    let sphere_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(51, castle_position, 0, 0x7777, 500, 111)
        .expect("owned Castle sphere");
    session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("action-4 Castle")
        .phase = 0;
    session.fixture_world_objects_mut().begin_turn();

    assert!(session.fixture_world_objects_mut().step_castle_action(castle_slot));
    let sphere = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.id == sphere_id)
        .expect("disabled sphere remains allocated until source-boundary reclaim");
    assert!(sphere.pending_delete);
    assert_ne!(sphere.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);

    for _ in 1..4 {
        let mut economy = session.fixture_world_objects_mut();
        economy.reclaim_inactive_slots_at_source_boundary();
        assert!(economy.step_castle_action(castle_slot));
    }
    assert!(!session.world_objects().spheres().iter().any(|sphere| sphere.id == sphere_id));

    assert_eq!(session.world_objects().castle().expect("Castle").mana, 500);
    assert_eq!(
        session
            .world_objects()
            .events()
            .iter()
            .filter(|event| matches!(
                event,
                EconomyEvent::ManaSphereCollected {
                    sphere_id: collected,
                    carrier_id,
                    mana: 500,
                } if *collected == sphere_id && *carrier_id == u32::from(castle_slot)
            ))
            .count(),
        1
    );
    // The current source player relation, not the sphere's earlier owner,
    // controls which Castle may collect it after a relation change.
    let foreign = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(51, castle_position, 0, 0x7778, 300, 111)
        .expect("sphere with a changed rival relation");
    let owned = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(51, castle_position, 0, 0x7779, 700, 112)
        .expect("sphere with a changed local relation");
    {
        let mut economy = session.fixture_world_objects_mut();
        economy.spheres.iter_mut().find(|sphere| sphere.id == foreign)
            .unwrap().player_entity_index = 112;
        economy.spheres.iter_mut().find(|sphere| sphere.id == owned)
            .unwrap().player_entity_index = 111;
        economy.castle.first_mut().expect("action-4 Castle").phase = 0;
        economy.begin_turn();
        assert!(economy.step_castle_action(castle_slot));
    }
    assert_eq!(session.world_objects().castle().unwrap().mana, 1_200);
    assert!(session.world_objects().events().iter().any(|event| matches!(event,
        EconomyEvent::ManaSphereCollected { sphere_id, mana: 700, .. } if *sphere_id == owned
    )));
    assert!(!session.world_objects().spheres().iter()
        .find(|sphere| sphere.id == foreign).unwrap().pending_delete);
    assert!(session.world_objects().spheres().iter()
        .find(|sphere| sphere.id == owned).unwrap().pending_delete);
}

#[test]
fn level_two_mana_sphere_retains_birth_particle_until_color_callback() {
    let mut session = level_two_possession_lifecycle_session();
    let id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(
            42,
            Position {
                x: 30_000,
                y: 30_000,
                z: 12_000,
            },
            0,
            0x4321,
            128,
            0,
        )
        .expect("ordinary death sphere");
    let slot = u16::try_from(id).unwrap();
    let read = |session: &Mc2Simulation| {
        *session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == slot)
            .unwrap()
    };
    let born = read(&session);
    assert_eq!(born.collision_yaw, POSSESSION_TARGET_Z_SHIFT);
    assert_eq!(
        (born.mana, born.particle_index, born.collision_pitch),
        (128, 53, 28)
    );
    assert_eq!(
        possession_guidance_target_top(&born).z,
        born.position.z + 28
    );
    let mut peer = born;
    peer.position.x += 40;
    assert!(
        born.overlaps_source_axes(peer.position, 13, 13, 28, 13),
        "birth collision uses28 even though actual mana128 would select13"
    );
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == slot)
            .unwrap();
        sphere.control_flags |= 0x800;
    }
    assert!(session.fixture_world_objects_mut().step_mana_sphere_slot(slot));
    assert_eq!(
        read(&session).particle_index,
        53,
        "source skip bit defers36920"
    );
    assert!(session.fixture_world_objects_mut().step_mana_sphere_slot(slot));
    let updated = read(&session);
    assert_eq!(
        (
            updated.particle_index,
            updated.collision_yaw,
            updated.collision_pitch,
            updated.collision_roll,
            updated.collision_fov
        ),
        (52, 13, 13, 13, 13)
    );
    // A real sphere's particle callback changed its axis from 28 to 13.
    // Source sub_65580 uses that current value for the flyer's contact Z.
    let owner = session.state.entity_index;
    let projectile_slot = session.fixture_world_objects_mut().spawn_possession_projectile(
        updated.position, owner, 116, 0, 0, -POSSESSION_PROJECTILE_SPEED, updated.position,
    ).expect("source arena admits possession contact probe");
    let projectile = *session.world_objects().possession_projectiles().iter()
        .find(|row| row.source_entity_index == projectile_slot).unwrap();
    let (contact_slot, contact_position) = first_possession_target(
        session.world_objects().map_chains(), &[updated], &[], projectile,
    ).expect("updated real sphere remains a contact candidate");
    assert_eq!(contact_slot, slot);
    assert_eq!(contact_position.z, updated.position.z.wrapping_add(updated.collision_yaw));

    let baseline_hash = session.world_objects().reset_hash();
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == slot)
            .unwrap();
        sphere.collision_roll = 31;
        sphere.apply_particle_color(52);
        assert_eq!(
            sphere.collision_roll, 31,
            "unchanged particle preserves stored axes"
        );
    }
    assert_ne!(
        session.world_objects().reset_hash(),
        baseline_hash,
        "retained axes participate in replay state"
    );
    let mut same_particle = read(&session);
    same_particle.mana = 1_025;
    same_particle.apply_particle_color(52);
    assert_eq!(
        (
            same_particle.particle_index,
            same_particle.collision_yaw,
            same_particle.collision_pitch,
            same_particle.collision_roll,
            same_particle.collision_fov
        ),
        (55, 56, 56, 56, 56)
    );
    same_particle.position.z = i16::MAX;
    assert!(
        !same_particle.overlaps_source_axes(
            Position {
                z: i16::MIN,
                ..same_particle.position
            },
            56,
            56,
            56,
            56
        ),
        "source Z arithmetic promotes before addition, unlike wrapped X/Y"
    );
}

#[test]
fn level_two_mana_sphere_new_event_life_fades_and_reclaims_on_source_boundaries() {
    let mut session = level_two_possession_lifecycle_session();
    let sphere = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(348, 344, Position::default())
        .expect("NewEvent-backed model-39 allocation");
    let slot = sphere.source_entity_index;
    assert_eq!((sphere.max_life, sphere.life), (300, 300));
    let peer_slot = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(349, 344, Position::default())
        .expect("overlapping model-39 merge discriminator")
        .source_entity_index;

    {
        let mut economy = session.fixture_world_objects_mut();
        for sphere in economy
            .spheres
            .iter_mut()
            .filter(|sphere| [slot, peer_slot].contains(&sphere.source_entity_index))
        {
            sphere.position = Position::default();
            sphere.velocity_x = 0;
            sphere.velocity_y = 0;
            sphere.vertical_velocity = 0;
            if sphere.source_entity_index == slot {
                sphere.control_flags |= MANA_SPHERE_TARGET_SUPPRESSION_BIT;
                sphere.life = 13;
            }
        }
    }
    let rng_before = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == slot)
        .expect("fading model-39 carrier")
        .entity_rng;

    assert!(session.fixture_world_objects_mut().step_mana_sphere_slot(slot));
    let at_twelve = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == slot)
        .expect("life-12 model-39 carrier");
    assert_eq!(at_twelve.life, 12);
    assert_ne!(at_twelve.control_flags & 0x0100_0000, 0);
    assert_eq!(at_twelve.entity_rng, rng_before);
    assert!(
        session
            .world_objects()
            .spheres()
            .iter()
            .any(|sphere| sphere.source_entity_index == peer_slot),
        "source byte[1] bit 0x20 suppresses the current sphere's collision/merge call"
    );

    session
        .fixture_world_objects_mut()
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == slot)
        .expect("life-7 model-39 carrier")
        .life = 7;
    assert!(session.fixture_world_objects_mut().step_mana_sphere_slot(slot));
    let at_six = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == slot)
        .expect("life-6 model-39 carrier");
    assert_eq!(at_six.life, 6);
    assert_ne!(at_six.control_flags & 0x0080_0000, 0);
    assert_eq!(at_six.control_flags & 0x0100_0000, 0);

    session
        .fixture_world_objects_mut()
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == slot)
        .expect("life-1 model-39 carrier")
        .life = 1;
    assert!(session.fixture_world_objects_mut().step_mana_sphere_slot(slot));
    let hidden = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == slot)
        .expect("hidden model-39 remains reserved for this pass");
    assert_eq!(hidden.life, 0);
    assert_ne!(hidden.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert!(!session.world_objects().slots.free_slots.contains(&slot));

    session
        .fixture_world_objects_mut()
        .reclaim_inactive_slots_at_source_boundary();
    assert!(
        session
            .world_objects()
            .spheres()
            .iter()
            .all(|sphere| sphere.source_entity_index != slot)
    );
    assert!(session.world_objects().slots.free_slots.contains(&slot));
}

#[test]
fn level_two_mana_sphere_fade_hides_then_reclaims_through_production_scheduler() {
    let mut session = level_two_possession_lifecycle_session();
    let sphere = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(348, 344, Position::default())
        .expect("scheduled model-39 allocation");
    let slot = sphere.source_entity_index;
    let generation = session.world_objects().slot_generation(slot);
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == slot)
            .expect("scheduled model-39 carrier");
        sphere.control_flags |= MANA_SPHERE_TARGET_SUPPRESSION_BIT;
        sphere.life = 1;
        sphere.vertical_velocity = 0;
    }

    session.step_outer_turn(PlayerCommand::default(), 0);
    let hidden = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == slot)
        .expect("callback-hidden sphere remains reserved until the next source boundary");
    assert_eq!(hidden.life, 0);
    assert_ne!(hidden.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert_eq!(session.world_objects().slot_generation(slot), generation);
    assert!(!session.world_objects().slots.free_slots.contains(&slot));
    assert!(
        session
            .cf10_production_schedule_receipts()
            .iter()
            .any(|receipt| matches!(
                receipt,
                crate::campaign::schedule::ScheduleReceipt::CallbackCompleted {
                    slot: visited,
                    ..
                } if *visited == slot
            ))
    );

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session
            .world_objects()
            .spheres()
            .iter()
            .all(|sphere| sphere.source_entity_index != slot)
    );
    assert!(session.world_objects().slots.free_slots.contains(&slot));
}
#[test]
fn level_two_castle_frozen_scan_keeps_sphere_hidden_by_earlier_carrier() {
    // Controlled same-pass ordering check: the preceding carrier callback
    // hides the actual model-39 row, but source 5F810/5F8F0 still walk the
    // frozen list until the following UpdateEntities prologue.
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let position = Position { x: 10_000, y: 10_000, z: 0 };
    let owner = 111;
    let castle = session.fixture_world_objects_mut().build_castle(position, owner).unwrap();
    session.fixture_world_objects_mut().castle_at_mut(castle).unwrap().phase = 0;
    let sphere = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(901, position, 0, 1, 300, owner).unwrap() as u16;
    let carrier = session.fixture_world_objects_mut().spawn_mana_carrier(position, owner, sphere.into()).unwrap();
    session.fixture_world_objects_mut().rebuild_possession_guidance_source_slots();
    assert!(session.fixture_world_objects_mut().absorb_sphere_into_carrier(sphere, carrier));
    assert_eq!(session.world_objects().select_castle_defender_sphere(position, owner, 0, 0), Some(sphere));
    session.fixture_world_objects_mut().spheres.iter_mut().find(|row| row.source_entity_index == sphere)
        .unwrap().control_flags |= MANA_SPHERE_TARGET_SUPPRESSION_BIT;
    assert_eq!(session.world_objects().select_castle_defender_sphere(position, owner, 0, 0), None,
        "5F810 checks byte1 bit 0x20, unlike the Castle's own 5F8F0 scan");
    assert!(session.fixture_world_objects_mut().step_castle_action(castle));
    assert_eq!(session.world_objects().castle_at(castle).unwrap().mana, 300);
    assert_eq!(session.world_objects().carriers().iter().find(|row| row.source_entity_index == carrier).unwrap().carried_mana, 300);
    session.fixture_world_objects_mut().reclaim_inactive_slots_at_source_boundary();
    session.fixture_world_objects_mut().rebuild_possession_guidance_source_slots();
    assert_eq!(session.world_objects().select_castle_defender_sphere(position, owner, 0, 0), None);
    assert!(session.world_objects().spheres().iter().all(|row| row.source_entity_index != sphere));
}

#[test]
fn level_two_owner_mana_projection_matches_source_filters_and_reset() {
    let rows = vec![
        OwnerManaRow {
            source_entity_index: 1,
            source_class: 3,
            source_model: 2,
            player_entity_index: 111,
            mana: 7,
            active: true,
        },
        OwnerManaRow {
            source_entity_index: 2,
            source_class: 3,
            source_model: 3,
            player_entity_index: 111,
            mana: 11,
            active: true,
        },
        OwnerManaRow {
            source_entity_index: 3,
            source_class: 5,
            source_model: 15,
            player_entity_index: 111,
            mana: 13,
            active: true,
        },
        OwnerManaRow {
            source_entity_index: 4,
            source_class: 10,
            source_model: 39,
            player_entity_index: 111,
            mana: 17,
            active: true,
        },
        OwnerManaRow {
            source_entity_index: 5,
            source_class: 10,
            source_model: 45,
            player_entity_index: 111,
            mana: 19,
            active: true,
        },
        OwnerManaRow {
            source_entity_index: 6,
            source_class: 10,
            source_model: 58,
            player_entity_index: 111,
            mana: 23,
            active: true,
        },
        // A zero player relation still contributes to the source global
        // counter but cannot enter an owner's dword_0x13C bucket.
        OwnerManaRow {
            source_entity_index: 7,
            source_class: 10,
            source_model: 45,
            player_entity_index: 0,
            mana: 29,
            active: true,
        },
        // Unsupported class/model rows are skipped entirely.
        OwnerManaRow {
            source_entity_index: 8,
            source_class: 10,
            source_model: 40,
            player_entity_index: 111,
            mana: 31,
            active: true,
        },
        OwnerManaRow {
            source_entity_index: 9,
            source_class: 3,
            source_model: 2,
            player_entity_index: 111,
            mana: 37,
            active: false,
        },
    ];
    let (aggregate, global) = owner_mana_projection(&rows);
    assert_eq!(aggregate.get(&111), Some(&19));
    assert_eq!(aggregate.get(&0), None);
    assert_eq!(global, 1 + 7 + 11 + 13 + 17 + 19 + 23 + 29);

    // `sub_61000` feeds every qualifying row into the owner's maxMana;
    // model-39 is deliberately distinct from the model-45 aggregate
    // assertion above.
    let baseline = BTreeMap::from([(111_u16, 100_i32), (222_u16, 50_i32)]);
    let projected = owner_max_mana_projection(&baseline, &rows);
    assert_eq!(projected.get(&111), Some(&190));
    assert_eq!(projected.get(&222), Some(&50));

    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("owner aggregate session");
    // Helper-only controlled census rows above: a repeated scan must restart
    // from the separate base, never from its previously published aggregate.
    let mut controlled = session.world_objects().clone();
    controlled.owner_base_max_mana = baseline.clone();
    controlled.owner_mana_rows = rows;
    controlled.rebuild_source_owner_max_mana_projection();
    assert_eq!(controlled.owner_max_mana_capacity(111), 190);
    controlled.rebuild_source_owner_max_mana_projection();
    assert_eq!(controlled.owner_max_mana_capacity(111), 190);
    controlled.owner_max_mana.insert(111, 9_000);
    controlled.rebuild_source_owner_max_mana_projection();
    assert_eq!(controlled.owner_max_mana_capacity(111), 190);
    controlled.bind_source_wizard_mana_bases(inspection.players(), inspection.entities());
    assert_eq!(controlled.owner_max_mana_capacity(111), 1_090);
    assert_eq!(controlled.owner_max_mana_capacity(222), 50, "explicit non-roster base remains unchanged");
    assert_eq!(session.world_objects().owner_mana_global(), 12_835);
    assert_eq!(session.world_objects().owner_mana_aggregate(111), 0);
    let baseline_hash = session.world_objects().reset_hash();

    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);
    assert_eq!(session.world_objects().owner_mana_aggregate(111), 0);
    assert_eq!(session.world_objects().owner_mana_global(), 12_835);

    // A controlled ordinary constructor uses the actual typed Firefly
    // carrier. Its retired raw shadow cannot supply its current mana.
    let terrain = SessionTerrain::from_inspection(&inspection);
    let mut economy = session.world_objects().clone();
    economy.rebuild_owner_mana_projection_at_source_boundary(inspection.entities());
    economy.rebuild_owner_max_mana_projection(&BTreeMap::new());
    let owner = inspection.players()[0].entity_index;
    let before = (
        economy.owner_mana_global(),
        economy.owner_max_mana_capacity(owner),
    );
    let firefly = economy
        .allocate_authored_firefly_unbound(0, Position::default(), 600, &terrain)
        .expect("ordinary Firefly constructor allocates its typed carrier");
    assert_eq!(firefly.mana, 300);
    economy
        .source_owner
        .insert(firefly.source_entity_index, owner);
    economy.rebuild_owner_mana_projection_at_source_boundary(inspection.entities());
    economy.rebuild_owner_max_mana_projection(&BTreeMap::new());
    assert_eq!(economy.owner_mana_global(), before.0 + 300);
    assert_eq!(economy.owner_max_mana_capacity(owner), before.1 + 300);

    // Keep the same packet and owner relation, retiring only its authoritative
    // carrier. A stale typed record must not survive the next boundary scan.
    economy
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == firefly.source_entity_index)
        .unwrap()
        .active = false;
    economy.rebuild_owner_mana_projection_at_source_boundary(inspection.entities());
    economy.rebuild_owner_max_mana_projection(&BTreeMap::new());
    assert_eq!(economy.owner_mana_global(), before.0);
    assert_eq!(economy.owner_max_mana_capacity(owner), before.1);
}

#[test]
fn level_two_sphere_capacity_follows_current_credit_relation_at_source_boundary() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection.level2_reset_session().expect("Level 2 session");
    let first_owner = inspection.players()[0].entity_index;
    let second_owner = inspection.players()[1].entity_index;
    assert_ne!(first_owner, second_owner);
    let mana = 17;
    let sphere_slot = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(
            first_owner,
            Position::default(),
            0,
            0x5678,
            mana,
            first_owner,
        )
        .expect("ordinary death sphere") as u16;
    let mut economy = session.fixture_world_objects_mut();
    economy.rebuild_owner_mana_projection_at_source_boundary(inspection.entities());
    economy.rebuild_owner_max_mana_projection(&BTreeMap::new());
    let first_before = economy
        .owner_max_mana
        .get(&first_owner)
        .copied()
        .unwrap_or(0);
    let second_before = economy
        .owner_max_mana
        .get(&second_owner)
        .copied()
        .unwrap_or(0);
    let global = economy.owner_mana_global();
    let sphere = economy
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .unwrap();
    assert_eq!(sphere.owner_entity_index, first_owner);
    sphere.player_entity_index = second_owner;
    economy.refresh_owner_mana_rows();
    assert_eq!(
        economy.owner_max_mana.get(&first_owner),
        Some(&first_before),
        "the current source pass retains its published capacity"
    );
    economy.rebuild_owner_mana_projection_at_source_boundary(inspection.entities());
    economy.rebuild_owner_max_mana_projection(&BTreeMap::new());
    assert_eq!(
        economy
            .owner_max_mana
            .get(&first_owner)
            .copied()
            .unwrap_or(0),
        first_before - mana
    );
    assert_eq!(
        economy.owner_max_mana.get(&second_owner),
        Some(&(second_before + mana))
    );
    assert_eq!(economy.owner_mana_global(), global);

    // The same active sphere with a neutral credit relation contributes to
    // the global count, but neither owner's capacity.
    let sphere = economy
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .unwrap();
    assert_eq!(sphere.owner_entity_index, first_owner);
    sphere.player_entity_index = 0;
    economy.rebuild_owner_mana_projection_at_source_boundary(inspection.entities());
    economy.rebuild_owner_max_mana_projection(&BTreeMap::new());
    assert_eq!(
        economy
            .owner_max_mana
            .get(&first_owner)
            .copied()
            .unwrap_or(0),
        first_before - mana
    );
    assert_eq!(
        economy
            .owner_max_mana
            .get(&second_owner)
            .copied()
            .unwrap_or(0),
        second_before
    );
    assert_eq!(economy.owner_mana_global(), global);
}

#[test]
fn level_two_castle_defender_arbitration_tracks_nearest_sphere_and_aggregate() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("defender arbitration session");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(Position::default(), 111)
        .expect("defender arbitration Castle");
    {
        let mut economy = session.fixture_world_objects_mut();
        let castle = economy
            .castle
            .first_mut()
            .expect("defender arbitration Castle");
        castle.level = 1;
        castle.phase = 1;
        castle.mana = 0;
        castle.mana_capacity = 10_000;
    }
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let defender_slot = session
        .world_objects()
        .castle()
        .expect("defender arbitration Castle")
        .defender_slots[0];
    {
        let mut economy = session.fixture_world_objects_mut();
        let defender = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("model-3 defender");
        defender.mana = 7;
        defender.max_mana = 100;
    }
    let sphere_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(
            77,
            Position {
                x: 256,
                y: 128,
                z: 0,
            },
            0,
            0x1234,
            50,
            111,
        )
        .expect("nearest defender sphere");
    session.fixture_world_objects_mut().rebuild_possession_guidance_source_slots();
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    let castle = session
        .world_objects()
        .castle()
        .expect("defender arbitration Castle");
    assert_eq!(
        (castle.defender_total_mana, castle.defender_total_max_mana),
        (7, 100)
    );
    assert_eq!(
        castle.defender_target_spheres[0],
        u16::try_from(sphere_id).unwrap()
    );
    let sphere_slot = u16::try_from(sphere_id).unwrap();
    {
        let mut economy = session.fixture_world_objects_mut();
        economy
            .castle
            .first_mut()
            .expect("defender arbitration Castle")
            .mana_capacity = 10_000;
        let defender = economy
            .castle_children
            .iter_mut()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("model-3 defender");
        defender.mana = defender.max_mana;
        defender.target_sphere_slot = 0;
        economy.maintain_castle_defenders(castle_slot);
    }
    assert_eq!(
        session
            .world_objects()
            .castle()
            .expect("defender arbitration Castle")
            .defender_target_spheres[0],
        castle_slot
    );
    assert_eq!(
        session
            .world_objects()
            .castle()
            .expect("defender arbitration Castle")
            .defender_total_mana,
        100
    );
    assert!(
        session
            .world_objects()
            .spheres()
            .iter()
            .any(|sphere| sphere.source_entity_index == sphere_slot)
    );
}
#[test]
fn level_two_castle_defender_uses_new_current_sphere_at_reused_numeric_target() {
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let position = Position { x: 10_000, y: 10_000, z: 0 };
    let root = session.fixture_world_objects_mut().build_castle(position, 111).unwrap();
    session.fixture_world_objects_mut().castle_at_mut(root).unwrap().level = 1;
    session.fixture_world_objects_mut().maintain_castle_defenders(root);
    let holder = session.world_objects().castle_at(root).unwrap().defender_slots[0];
    // Odd parent phase leaves the holder's word96 intact on this pass.
    session.fixture_world_objects_mut().castle_at_mut(root).unwrap().phase = 1;
    let target_position = Position { z: 256, ..position };
    session.fixture_world_objects_mut().castle_children.iter_mut()
        .find(|row| row.source_entity_index == holder).unwrap().position = position;
    let old = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(901, target_position, 0, 1, 300, 111).unwrap() as u16;
    let sink = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(902, target_position, 0, 2, 100, 0).unwrap() as u16;
    let old_handle = session.source_arena().handle(old).unwrap();
    session.fixture_world_objects_mut().castle_children.iter_mut()
        .find(|row| row.source_entity_index == holder).unwrap().target_sphere_slot = old;
    {
        let arena = &mut session.session.state.live.arena;
        assert!(arena.objects.merge_mana_spheres_with_entities(sink, old, Some(&mut arena.entities)));
    }
    let replacement = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(903, target_position, 0, 3, 500, 111).unwrap() as u16;
    assert_eq!(replacement, old);
    let replacement_handle = session.source_arena().handle(replacement).unwrap();
    assert_ne!(replacement_handle, old_handle);
    let events_before = session.world_objects().events().len();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.world_objects().events()[events_before..].iter().any(|event| matches!(event,
        EconomyEvent::CastleDefenderCollectedSphere { defender_slot, sphere_id, mana: 500 }
            if *defender_slot == holder && *sphere_id == u32::from(replacement))),
        "60AB0 must consume the actual replacement's 500, not the old generation's 300");
    assert_eq!(session.world_objects().castle_children().iter().find(|row| row.source_entity_index == holder).unwrap().mana, 500);
}

#[test]
fn level_two_castle_defender_consumes_sphere_hidden_by_earlier_root_in_same_pass() {
    // Controlled ordering: the real root callback runs before its actual
    // holder in one numeric pass. No collector result is assigned by setup.
    let inspection = NativeWorld::inspect_level2(level_two_fixture_path()).unwrap();
    let mut session = inspection.level2_reset_session().unwrap();
    let position = Position { x: 10_000, y: 10_000, z: 0 };
    let root = session.fixture_world_objects_mut().build_castle(position, 111).unwrap();
    session.fixture_world_objects_mut().castle_at_mut(root).unwrap().level = 1;
    session.fixture_world_objects_mut().castle_at_mut(root).unwrap().phase = 0;
    session.fixture_world_objects_mut().maintain_castle_defenders(root);
    let holder = session.world_objects().castle_at(root).unwrap().defender_slots[0];
    assert!(root < holder, "the root must visit before its actual collector");
    let mut target = position;
    target.z = 256;
    session.fixture_world_objects_mut().castle_children.iter_mut()
        .find(|row| row.source_entity_index == holder).unwrap().position = position;
    let sphere = session.fixture_world_objects_mut().spawn_mana_sphere_from_death(901, target, 0, 1, 300, 111).unwrap();
    let events_before = session.world_objects().events().len();
    session.step_outer_turn(PlayerCommand::default(), 0);
    let events = &session.world_objects().events()[events_before..];
    let root_visit = events.iter().position(|event| matches!(event,
        EconomyEvent::ManaSphereCollected { sphere_id, carrier_id, mana: 300 }
            if *sphere_id == sphere && *carrier_id == u32::from(root)))
        .expect("the actual earlier root must hide and credit the sphere");
    let holder_visit = events.iter().position(|event| matches!(event,
        EconomyEvent::CastleDefenderCollectedSphere { defender_slot, sphere_id, mana: 300 }
            if *defender_slot == holder && *sphere_id == sphere))
        .expect("60AB0 must still read the current hidden class10 target");
    assert!(root_visit < holder_visit);
    assert_eq!(session.world_objects().castle_at(root).unwrap().mana, 300);
    assert_eq!(session.world_objects().castle_children().iter().find(|row| row.source_entity_index == holder).unwrap().mana, 300);
    let handle = session.source_arena().handle(sphere as u16).unwrap();
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_ne!(session.source_arena().handle(handle.source_slot), Some(handle),
        "following source boundary reclaims the hidden sphere generation");
}

#[test]
fn level_two_castle_defender_sphere_target_consumes_through_outer_dispatch() {
    let inspection =
        NativeWorld::inspect_level2(level_two_fixture_path()).expect("qualified Level 2 package");
    let setup = || {
        let mut session = inspection
            .level2_reset_session()
            .expect("Castle defender sphere session");
        let baseline_hash = session.world_objects().reset_hash();
        let castle_slot = session
            .fixture_world_objects_mut()
            .build_castle(Position::default(), 111)
            .expect("Castle defender sphere Castle");
        session
            .fixture_world_objects_mut()
            .castle
            .first_mut()
            .expect("Castle defender sphere Castle")
            .level = 1;
        session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
        let defender_slot = session
            .world_objects()
            .castle()
            .expect("Castle defender sphere Castle")
            .defender_slots[0];
        let holder_position = session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("Castle defender sphere holder")
            .position;
        let holder = session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("Castle defender sphere holder");
        assert_eq!(
            (holder.max_life, holder.max_mana, holder.speed),
            (
                CASTLE_DEFENDER_MAX_LIFE,
                CASTLE_DEFENDER_MAX_MANA,
                CASTLE_DEFENDER_SPEED
            )
        );
        (
            session,
            baseline_hash,
            castle_slot,
            defender_slot,
            holder_position,
        )
    };

    // Positive production route: source arbitration installs a sphere
    // outside the defender AABB but inside AddBallon's Day attraction
    // radius. The lower-slot defender first moves 48 and marks the sphere;
    // the higher-slot model-39 callback then consumes that relation and
    // moves 16 back toward the defender in the same numeric source pass.
    // Repeated ordinary passes converge, transfer the payload, and leave
    // the hidden sphere allocated until the following source boundary.
    let (mut session, baseline_hash, castle_slot, defender_slot, _) = setup();
    let holder_position = Position {
        x: 4_096,
        y: 4_096,
        z: 0,
    };
    session
        .fixture_world_objects_mut()
        .castle_children
        .iter_mut()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("Castle defender sphere holder")
        .position = holder_position;
    let target_position = Position {
        x: holder_position.x.wrapping_add(800),
        ..holder_position
    };
    let sphere_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(77, target_position, 0, 0x1234, 321, 111)
        .expect("defender target sphere");
    let sphere_slot = u16::try_from(sphere_id).expect("sphere slot fits");
    session
        .fixture_world_objects_mut()
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .expect("defender target sphere")
        .velocity_x = 0;
    session
        .fixture_world_objects_mut()
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .expect("defender target sphere")
        .velocity_y = 0;
    session
        .fixture_world_objects_mut()
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .expect("defender target sphere")
        .vertical_velocity = 0;
    session.fixture_world_objects_mut().rebuild_possession_guidance_source_slots();
    session.fixture_world_objects_mut().maintain_castle_defenders(castle_slot);
    assert_eq!(
        session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("defender holder")
            .target_sphere_slot,
        sphere_slot
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    let first_child = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .copied()
        .expect("live attracted-sphere defender");
    let first_sphere = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .copied()
        .expect("attracted sphere remains after the first pass");
    assert_eq!(first_child.mana, 0);
    assert_ne!(first_sphere.control_flags & 0x40, 0);
    assert_eq!(first_sphere.assigned_defender_slot, defender_slot);
    assert_eq!(first_sphere.vertical_velocity, 128);
    assert_eq!(
        wrapping_target_distance(first_child.position, first_sphere.position),
        736,
        "one source pass must close by defender speed 48 plus sphere attraction 16"
    );
    // The two rows close 64 XY units per pass until they share an axis
    // (defender 48 + attracted sphere 16). Only then does the sphere's
    // later numeric callback climb 32 Z units toward the defender. This
    // geometry needs 13 XY visits, the later-slot sphere's 32-unit
    // vertical visits to enter the strict AABB, and one following
    // defender visit to consume it. Thirty-two visits bound that exact
    // staged route without substituting a direct overlap.
    for _ in 0..32 {
        if session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == defender_slot)
            .is_some_and(|child| child.mana == 321)
        {
            break;
        }
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            !session
                .dispatch_events()
                .iter()
                .any(|event| matches!(event, Mc2DispatchEvent::Error { .. })),
            "Castle defender pursuit must commit without scheduler rollback: {:?}",
            session.dispatch_events()
        );
    }
    let child = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("live defender holder");
    let current_sphere = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .copied();
    assert_eq!(
        child.mana, 321,
        "defender pursuit did not collect within the bounded route: child={child:?}, sphere={current_sphere:?}"
    );
    assert_eq!(child.player_entity_index, child.id_entity_index);
    assert_eq!(child.target_sphere_slot, 0);
    assert_ne!(child.position.x, target_position.x);
    let hidden_sphere = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .copied()
        .expect("collected defender sphere remains allocated through the callback pass");
    assert_ne!(hidden_sphere.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
    assert!(hidden_sphere.pending_delete);
    assert!(session.world_objects().map_chains().is_linked(sphere_slot));
    assert!(!session.world_objects().slots.free_slots.contains(&sphere_slot));
    let economy_index = session
        .dispatch_events()
        .iter()
        .position(|event| {
            matches!(
                event,
                Mc2DispatchEvent::Economy {
                    event: EconomyEvent::CastleDefenderCollectedSphere {
                        defender_slot: event_defender,
                        sphere_id: event_sphere,
                        mana,
                    },
                    ..
                } if *event_defender == defender_slot
                    && *event_sphere == sphere_id
                    && *mana == 321
            )
        })
        .expect("defender sphere economy dispatch");
    let defender_index = session
        .dispatch_events()
        .iter()
        .position(|event| {
            matches!(
                event,
                Mc2DispatchEvent::DynamicArena {
                    source_slot: event_slot,
                    kind: ArenaObjectKind::CastleDefender,
                    ..
                } if *event_slot == defender_slot
            )
        })
        .expect("defender dynamic dispatch");
    assert!(economy_index < defender_index);
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        session
            .world_objects()
            .spheres()
            .iter()
            .all(|sphere| sphere.source_entity_index != sphere_slot)
    );
    assert!(!session.world_objects().map_chains().is_linked(sphere_slot));
    assert!(session.world_objects().slots.free_slots.contains(&sphere_slot));
    assert_ne!(session.world_objects().reset_hash(), baseline_hash);
    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);

    // Wrong player relation is rejected even when the target slot is
    // installed manually, matching AddBallon's class-10 owner gate.
    let (mut session, _, _, defender_slot, holder_position) = setup();
    let wrong_owner_position = Position {
        x: holder_position.x.wrapping_add(64),
        ..holder_position
    };
    let sphere_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(77, wrong_owner_position, 0, 0x1234, 321, 222)
        .expect("wrong-owner sphere");
    let sphere_slot = u16::try_from(sphere_id).expect("sphere slot fits");
    session
        .fixture_world_objects_mut()
        .castle_children
        .iter_mut()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("wrong-owner holder")
        .target_sphere_slot = sphere_slot;
    let wrong_owner_before = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("wrong-owner holder")
        .position;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_defender_slot(defender_slot)
    );
    let wrong_owner_after = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("wrong-owner holder");
    assert_eq!(wrong_owner_after.mana, 0);
    assert_eq!(wrong_owner_after.position.x, wrong_owner_before.x);
    assert_eq!(wrong_owner_after.position.y, wrong_owner_before.y);
    assert!(
        session
            .world_objects()
            .spheres()
            .iter()
            .any(|sphere| sphere.source_entity_index == sphere_slot && sphere.active)
    );
    // The Day attraction threshold is strict on the positive side: a
    // sphere at 1025 source units is not consumed and clears byte-0 bit
    // 0x40 before the holder moves toward it.
    let (mut session, _, _, defender_slot, holder_position) = setup();
    let far_position = Position {
        x: holder_position.x.wrapping_add(1_025),
        ..holder_position
    };
    let sphere_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(77, far_position, 0, 0x1234, 321, 111)
        .expect("far sphere");
    let sphere_slot = u16::try_from(sphere_id).expect("sphere slot fits");
    session
        .fixture_world_objects_mut()
        .castle_children
        .iter_mut()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("far holder")
        .target_sphere_slot = sphere_slot;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_defender_slot(defender_slot)
    );
    let sphere = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .expect("far sphere remains");
    assert!(sphere.active);
    assert_eq!(sphere.control_flags & 0x40, 0);

    // `sub_106C0` is strict. Read the actual death constructor's particle
    // axes: its pitch is28, not the old visual-size assumption13. Equality
    // at sphere.pitch + defender.pitch must not consume it.
    let (mut session, _, _, defender_slot, holder_position) = setup();
    let sphere_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(77, holder_position, 0, 0x1234, 1, 111)
        .expect("boundary sphere");
    let sphere_slot = u16::try_from(sphere_id).expect("sphere slot fits");
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy.spheres.iter_mut().find(|row| row.source_entity_index == sphere_slot)
            .expect("actual boundary sphere");
        let boundary = sphere.collision_pitch + CASTLE_DEFENDER_COLLISION_HALF_WIDTH;
        sphere.position.x = holder_position.x.wrapping_add_signed(boundary);
        assert!(!castle_defender_sphere_overlap(holder_position, sphere));
        let mut inside = *sphere;
        inside.position.x = inside.position.x.wrapping_sub(1);
        assert!(castle_defender_sphere_overlap(holder_position, &inside));
    }
    session
        .fixture_world_objects_mut()
        .castle_children
        .iter_mut()
        .find(|child| child.source_entity_index == defender_slot)
        .expect("boundary holder")
        .target_sphere_slot = sphere_slot;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_castle_defender_slot(defender_slot)
    );
    assert!(
        session
            .world_objects()
            .spheres()
            .iter()
            .any(|sphere| sphere.source_entity_index == sphere_slot && sphere.active)
    );
    assert_eq!(
        session
            .world_objects()
            .castle_children()
            .iter()
            .find(|child| child.source_entity_index == defender_slot)
            .expect("boundary holder")
            .mana,
        0
    );

    // The source stores Z as signed 16-bit coordinates before the AABB
    // arithmetic.  Equal high-bit coordinates must therefore retain the
    // same overlap result as zero-based coordinates (a raw-u16 compare
    // would incorrectly see a ~65k-unit separation).
    let (mut session, _, _, _defender_slot, holder_position) = setup();
    let sphere_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(77, holder_position, 0, 0x1234, 1, 111)
        .expect("signed-Z sphere");
    let sphere_slot = u16::try_from(sphere_id).expect("sphere slot fits");
    let mut economy_view = session.fixture_world_objects_mut();
    let sphere = economy_view
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .expect("signed-Z sphere");
    sphere.position.z = i16::MIN;
    let defender_position = Position {
        z: i16::MIN,
        ..holder_position
    };
    assert!(castle_defender_sphere_overlap(
        defender_position,
        sphere
    ));
}

#[test]
fn level_two_mana_sphere_vertical_velocity_uses_signed_source_adjustment() {
    assert_eq!(mana_sphere_vertical_velocity(0), 127);
    assert_eq!(mana_sphere_vertical_velocity(1_024), 0);
    assert_eq!(mana_sphere_vertical_velocity(2_048), -128);
}

#[test]
fn cave_mana_sphere_source_dispatch_preserves_recovery_and_current_projection() {
    use crate::campaign::{CampaignSession, spec::CampaignSelection};
    let package = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj/level16");
    let mut campaign = CampaignSession::open(package, CampaignSelection::ordinary(16).unwrap())
        .expect("unfiltered Cave mission opens");
    let origin = Position { x: 8_192, y: 8_192, z: 100 };
    let slot = {
        let live = &mut campaign.simulation_mut().session.state.live;
        assert_eq!(live.terrain.map_type, MapType::Cave);
        // Controlled collision planes isolate sub_35940's literal boundaries.
        live.terrain.planes.ground_heights.fill(0);
        live.terrain.planes.secondary_heights.fill(255);
        live.terrain.planes.angles.fill(8);
        let slot = live.arena.allocate_source_slot_with_terrain(&mut live.terrain).unwrap();
        live.arena.objects.initialize_death_mana_sphere_at_slot(
            slot, live.core.state.entity_index, origin, 0, 500, 0, &live.terrain,
        );
        crate::world::effects::sync_position(&mut live.arena, &mut live.terrain,
            slot, origin, true, true).unwrap();
        let sphere = live.arena.objects.spheres.iter_mut()
            .find(|sphere| sphere.source_entity_index == slot).unwrap();
        sphere.velocity_x = 64;
        sphere.velocity_y = 64;
        sphere.vertical_velocity = 128; // 61050's post-constructor write.
        sphere.yaw = 0;
        sphere.roll = 7;
        sphere.actual_speed = 37;
        slot
    };
    let baseline = campaign.simulation().clone();
    let step = |simulation: &mut Mc2Simulation| {
        let before = *simulation.session.state.live.arena.objects.spheres.iter()
            .find(|sphere| sphere.source_entity_index == slot).unwrap();
        let handle = simulation.session.state.live.arena.handle(slot).unwrap();
        assert!(simulation.step_dynamic_arena(0, slot, ArenaObjectKind::ManaSphere));
        let live = &simulation.session.state.live;
        assert_eq!(live.arena.handle(slot), Some(handle));
        let sphere = *live.arena.objects.spheres.iter()
            .find(|sphere| sphere.source_entity_index == slot).unwrap();
        let view = source_target::read(&live.arena, Default::default(), slot).unwrap().unwrap();
        let row = source_target::status_parent(&live.arena, Default::default(), slot).unwrap().unwrap();
        assert_eq!((view.position, view.yaw, view.roll),
            (sphere.position, Some(sphere.yaw), Some(sphere.roll)));
        assert_eq!((row.position, row.source_roll(), row.actual_speed),
            (sphere.position, sphere.roll, sphere.actual_speed));
        assert_eq!((sphere.entity_rng, sphere.mana), (before.entity_rng, before.mana),
            "Cave movement consumes no RNG or mana");
        sphere
    };

    let mut equality = baseline.clone();
    {
        let live = &mut equality.session.state.live;
        live.terrain.planes.secondary_heights.fill(1); // ceiling32
        let sphere = live.arena.objects.spheres.iter_mut()
            .find(|sphere| sphere.source_entity_index == slot).unwrap();
        sphere.collision_fov = 32; // controlled exact-equality source extent
        sphere.velocity_x = 0;
        sphere.velocity_y = 0;
    }
    let sphere = step(&mut equality);
    assert_eq!((sphere.position, sphere.vertical_velocity),
        (Position { z: 0, ..origin }, -112), "equal clearance permits movement, then roof caps it");
    assert_eq!((sphere.yaw, sphere.roll, sphere.actual_speed), (0, 7, 37),
        "strict equality and angle bit8 do not enter recovery");

    let mut retry = baseline.clone();
    {
        let live = &mut retry.session.state.live;
        // sub_B5D68 samples tile_x+2 on the even x_fraction>y_fraction
        // triangle, so closing only the four geometric corners is insufficient.
        for (x, y) in [(32, 32), (33, 32), (34, 32), (32, 33), (33, 33), (34, 33)] {
            live.terrain.planes.secondary_heights[terrain_index(x, y)] = 0;
        }
        let mut first = origin;
        crate::move_entity(&mut first, 682, 0, 256);
        let mut second = origin;
        crate::move_entity(&mut second, 342, 0, 256);
        assert!(live.terrain.ceiling_height(first).unwrap() < 28);
        assert!(live.terrain.ceiling_height(second).unwrap() >= 28);
    }
    let sphere = step(&mut retry);
    let mut recovered = origin;
    crate::move_entity(&mut recovered, 342, 0, 256);
    recovered.z = 0;
    assert_eq!((sphere.position, sphere.yaw, sphere.roll, sphere.actual_speed),
        (recovered, 342, 342, 256), "+170 fails; -170 is the first open retry");
    assert_eq!(sphere.vertical_velocity, -128);

    let mut blocked = baseline.clone();
    blocked.session.state.live.terrain.planes.secondary_heights.fill(0);
    let sphere = step(&mut blocked);
    assert_eq!(sphere.position, Position { x: origin.x + 64, y: origin.y + 64, z: -28 });
    assert_eq!((sphere.velocity_x, sphere.velocity_y, sphere.vertical_velocity), (64, 64, -128),
        "all retries fail; roof cap follows ground and prevents grounded damping");
    assert_eq!((sphere.yaw, sphere.roll, sphere.actual_speed), (0, 7, 256));

    let mut attracted = baseline;
    let former_field = {
        let live = &mut attracted.session.state.live;
        let field = live.arena.objects.allocate_mana_attraction_field(
            u16::MAX, Position { x: origin.x - 2_000, ..origin }, 1, MANA_ATTRACTION_ACTION,
        ).unwrap();
        live.arena.objects.mana_attraction_fields.iter_mut()
            .find(|row| row.source_entity_index == field).unwrap().life = -1;
        field
    };
    let _ = attracted.step_dynamic_arena(0, former_field, ArenaObjectKind::ManaAttraction);
    {
        let live = &mut attracted.session.state.live;
        live.terrain.planes.secondary_heights.fill(0);
        assert!(live.arena.objects.mana_attraction_fields.iter()
            .any(|row| row.source_entity_index == former_field && !row.active));
        let old_generation = live.arena.slot_generation(former_field);
        live.arena.rebuild_source_arena_with_terrain(&mut live.terrain, &[]).unwrap();
        // Controlled source allocation consumes the real free-stack prefix
        // until NewEvent reuses the expired field's exact numeric address.
        let mut reused = false;
        for _ in 0..live.arena.entities.len() {
            let next = live.arena.allocate_source_slot_with_terrain(&mut live.terrain).unwrap();
            assert_ne!(next, slot);
            if next == former_field {
                reused = true;
                break;
            }
        }
        assert!(reused);
        assert_ne!(live.arena.slot_generation(former_field), old_generation);
        live.arena.entities[usize::from(former_field)] = crate::world::terrain::cave_features::new_event(
            former_field, live.arena.objects.new_event_rng(former_field),
            Position { x: origin.x + 2_000, ..origin },
        );
        let sphere = live.arena.objects.spheres.iter_mut()
            .find(|sphere| sphere.source_entity_index == slot).unwrap();
        sphere.attraction_source_entity_index = former_field;
        sphere.attraction_step = 42;
    }
    let sphere = step(&mut attracted);
    assert_eq!(sphere.position, Position { z: -28, ..origin },
        "an attracted blocked sphere rolls back instead of searching");
    assert_eq!((sphere.velocity_x, sphere.velocity_y), (42, 0),
        "the current fixed-address occupant supplies attraction direction");
    assert_eq!((sphere.yaw, sphere.roll, sphere.actual_speed), (512, 7, 37));
    assert_eq!(sphere.attraction_source_entity_index, 0);
}
