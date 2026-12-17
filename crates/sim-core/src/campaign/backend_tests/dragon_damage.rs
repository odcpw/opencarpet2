

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct DragonFireballTarget {
        source_slot: u16,
        generation: u32,
        root_slot: u16,
        life: i32,
        attacker: u16,
        position: crate::Position,
        half_width: i16,
        vertical_offset: i16,
        half_height: i16,
    }

    #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
    enum DragonDamageAttribution {
        Player,
        Dragon(u16),
    }

    fn level_three_direct_dragon_damage_attribution_for_test(
        prior: DragonFireballTarget,
        current: DragonFireballTarget,
        current_targets: &[DragonFireballTarget],
        player: u16,
        corroborated_player_recipients: &BTreeSet<(u16, u32)>,
    ) -> Option<DragonDamageAttribution> {
        if current.life == prior.life - crate::spells::fireball::FIREBALL_PAYLOAD
            && current.attacker == player
            && corroborated_player_recipients
                .contains(&(current.source_slot, current.generation))
        {
            return Some(DragonDamageAttribution::Player);
        }
        let attacker_is_live_dragon_root = current_targets.iter().any(|target| {
            target.source_slot == current.attacker
                && target.source_slot == target.root_slot
                && target.life >= 0
        });
        (current.life == prior.life - 500 && current.attacker != 0 && attacker_is_live_dragon_root)
            .then_some(DragonDamageAttribution::Dragon(current.attacker))
    }

    fn level_three_dragon_fireball_targets(
        session: &GameSession<Mc2CampaignBackend>,
    ) -> Vec<DragonFireballTarget> {
        level_three_dragon_fireball_targets_from_economy(
            session.backend().campaign.simulation().world_objects(),
        )
    }

    fn level_three_dragon_fireball_targets_from_economy(
        economy: &crate::native_world::WorldObjectState,
    ) -> Vec<DragonFireballTarget> {
        let mut targets = economy
            .authored_class5()
            .iter()
            .filter(|root| root.active && root.drawing_enabled && root.life >= 0 && root.model == 0)
            .filter_map(|root| {
                let render = economy
                    .authored_dragons()
                    .iter()
                    .find(|render| render.source_entity_index == root.source_entity_index)?;
                Some(DragonFireballTarget {
                    source_slot: root.source_entity_index,
                    generation: economy.slot_generation(root.source_entity_index),
                    root_slot: root.source_entity_index,
                    life: root.life,
                    attacker: if root.word_0x26 != 0 {
                        root.word_0x26
                    } else {
                        root.word_0x96_150
                    },
                    position: root.position,
                    half_width: render.render_pitch,
                    vertical_offset: render.render_yaw,
                    half_height: render.render_fov,
                })
            })
            .collect::<Vec<_>>();
        targets.extend(economy.authored_dragon_parts().iter().filter_map(|part| {
            (part.active && part.drawing_enabled && part.life >= 0).then_some(
                DragonFireballTarget {
                    source_slot: part.source_entity_index,
                    generation: economy.slot_generation(part.source_entity_index),
                    root_slot: part.entity_id,
                    life: part.life,
                    attacker: part.word_0x26,
                    position: part.position,
                    half_width: part.render_pitch,
                    vertical_offset: part.render_yaw,
                    half_height: part.render_fov,
                },
            )
        }));
        targets.sort_unstable_by_key(|target| target.source_slot);
        targets
    }

    fn level_three_dragon_targets_at_impact(
        targets: &[DragonFireballTarget],
        impact: crate::Position,
    ) -> Vec<DragonFireballTarget> {
        targets
            .iter()
            .copied()
            .filter(|target| {
                crate::combat::collision::source_entities_overlap(
                    impact,
                    48,
                    50,
                    50,
                    target.position,
                    target.half_width,
                    target.vertical_offset,
                    target.half_height,
                )
            })
            .collect()
    }

    fn nearest_level_three_dragon_target_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        desired_root: Option<u16>,
    ) -> Option<DragonFireballTarget> {
        let targets = level_three_dragon_fireball_targets(session);
        let player = session.backend().campaign.simulation().state.position;
        targets
            .iter()
            .copied()
            // Each body retains independent health. The source root only
            // adopts a lower linked-child life; damage across healthier
            // segments is not summed. Aim at the root's current kill carrier.
            .filter(|target| target.source_slot == target.root_slot)
            .filter(|target| desired_root.is_none_or(|root| target.root_slot == root))
            .min_by_key(|target| {
                let dx = i64::from(i32::from(
                    target.position.x.wrapping_sub(player.x).cast_signed(),
                ));
                let dy = i64::from(i32::from(
                    target.position.y.wrapping_sub(player.y).cast_signed(),
                ));
                dx * dx + dy * dy
            })
    }

    #[test]
    fn campaign_backend_guardian_public_targeting_uses_root_health_carrier() {
        let root = level_three_descriptor_fixture_path();
        let catalog = default_catalog().unwrap();
        let definition = Arc::new(load_mc2_campaign(&root, &catalog).unwrap());
        let mut session = GameSession::open(
            &Mc2CampaignAdapter,
            definition,
            65,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap();
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(1)
            .unwrap();
        let targets = level_three_dragon_fireball_targets(&session);
        assert_eq!(targets.len(), 34);
        let roots = targets
            .iter()
            .filter(|target| target.source_slot == target.root_slot)
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(roots.len(), 2);
        let hash_before = session.backend().campaign.state_hash();
        for root in roots {
            let bodies = targets
                .iter()
                .filter(|target| {
                    target.root_slot == root.source_slot && target.source_slot != root.source_slot
                })
                .collect::<Vec<_>>();
            assert_eq!(bodies.len(), 16);
            assert!(bodies.iter().all(|body| body.life == root.life));
            assert_eq!(
                nearest_level_three_dragon_target_for_test(&session, Some(root.source_slot)),
                Some(root),
                "public aim must concentrate damage in this root's source kill carrier"
            );
            assert_eq!(
                level_three_dragon_launch_gap_for_test(
                    session.backend().campaign.simulation(),
                    Some(root.source_slot),
                )
                .map(|(target, _, _)| target),
                Some(root),
                "ordinary pursuit and hand-launch admission must use the same current root"
            );
            let body_slot = bodies[0].source_slot;
            assert!(
                nearest_level_three_dragon_target_for_test(&session, Some(body_slot)).is_none()
            );
            assert!(
                level_three_dragon_launch_gap_for_test(
                    session.backend().campaign.simulation(),
                    Some(body_slot),
                )
                .is_none(),
                "a body source slot may not substitute for the requested root identity"
            );
        }
        assert_eq!(session.backend().campaign.state_hash(), hash_before);
    }

    #[derive(Debug, Eq, PartialEq)]
    enum DragonFireballCastOutcome {
        AllocationRace,
        Miss,
        Damage(Vec<SkeletonFireballDamageReceipt>),
    }

    fn settle_level_three_dragon_damage_for_test(session: &mut GameSession<Mc2CampaignBackend>) {
        let player = session.backend().campaign.simulation().state.entity_index;
        let mut history = Vec::new();
        for _ in 0..=16 {
            let economy = session.backend().campaign.simulation().world_objects();
            let pending_roots = economy
                .authored_class5()
                .iter()
                .filter(|root| {
                    root.active
                        && root.model == 0
                        && root.life >= 0
                        && root.pending_word_0x62 == player
                })
                .map(|root| root.source_entity_index)
                .collect::<BTreeSet<_>>();
            let pending_parts = economy
                .authored_dragon_parts()
                .iter()
                .filter(|part| part.active && part.life >= 0 && part.pending_word_0x62 == player)
                .map(|part| part.source_entity_index)
                .collect::<BTreeSet<_>>();
            let unsettled_roots = economy
                .authored_class5()
                .iter()
                .filter(|root| root.active && root.model == 0 && root.life >= 0)
                .filter(|root| {
                    economy.authored_dragon_parts().iter().any(|part| {
                        part.active
                            && part.entity_id == root.source_entity_index
                            && part.life < root.life
                    })
                })
                .map(|root| root.source_entity_index)
                .collect::<BTreeSet<_>>();
            history.push(
                economy
                    .authored_class5()
                    .iter()
                    .filter(|root| root.active && root.model == 0)
                    .map(|root| (root.source_entity_index, root.action, root.life))
                    .collect::<Vec<_>>(),
            );
            if pending_roots.is_empty() && pending_parts.is_empty() && unsettled_roots.is_empty() {
                return;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        panic!("Dragon damage did not settle across its 16-part source chain: {history:?}");
    }

    const DRAGON_FIREBALL_TRAVEL_RANGE: u32 = 0x2000;
