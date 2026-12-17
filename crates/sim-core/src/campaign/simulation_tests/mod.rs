use super::*;
use crate::campaign::{CampaignSession, spec::CampaignSelection};

    fn creature28_level14_campaign() -> crate::campaign::CampaignSession {
        let (package, cache) = crate::campaign::test_fixtures::level14_package_and_owner_cache();
        crate::campaign::CampaignSession::open_with_owner_cache(package, cache, CampaignSelection::ordinary(14).unwrap())
            .expect("whole owner Level14 with actual source TMAP catalog")
    }

    fn creature28_level14_session() -> crate::native_world::Mc2Simulation {
        creature28_level14_campaign().simulation().clone()
    }

    fn admit_level14_creature28(session: &mut crate::native_world::Mc2Simulation) -> SourceEntityHandle {
        use crate::campaign::source_arena::CreatureRootOrigin;
        let switch = session.source_arena().handle(499).expect("real reset switch499");
        let trigger = &session.entities()[499];
        assert_eq!((trigger.class, trigger.model, trigger.action, trigger.source_id, trigger.level_gate),
            (11, 32, 32, 16, 1));
        assert_eq!(switch.generation, 0);
        for authored_record in [511, 512] {
            assert!(session.mission().authored_features().iter().any(|feature|
                feature.index == authored_record && (feature.kind, feature.subtype, feature.activation_group) == (5, 28, 16)));
            assert!(!session.creature_runtime_census().roots_of_kind(CreatureKind::Creature28)
                .any(|root| root.origin == (CreatureRootOrigin::AuthoredRecord { authored_record })));
        }
        // Declared prior objective completion. The source switch and every
        // member of its original group remain scheduled and unfiltered.
        let color = usize::from(session.players()[0].player_color_index());
        assert_eq!(session.runtime().objectives[color].stage_selectors[1], 1);
        session.session.state.live.core.runtime.set_objective_stage_selector_for(color, 1, 2);
        let mut produced = false;
        for turn in 0..32 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(session.dispatch_events().iter().all(|event|
                !matches!(event, Mc2DispatchEvent::Error { .. })),
                "producer turn{turn}: {:?}", session.dispatch_events());
            if session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 499, group: 16, authored_indices, .. }
                    if authored_indices.contains(&511) && authored_indices.contains(&512)))
            { produced = true; break; }
        }
        assert!(produced, "real switch499 must publish the entire group16");
        let identity = session.creature_runtime_census().roots_of_kind(CreatureKind::Creature28)
            .find(|root| root.origin == (CreatureRootOrigin::AuthoredRecord { authored_record: 511 }))
            .expect("predetermined authored511 source generation");
        assert!(identity.living);
        let root = identity.handle;
        let row = &session.entities()[usize::from(root.source_slot)];
        assert_eq!((row.class, row.model, row.life, row.max_life), (5, 28, 8000, 8000));
        assert_eq!(session.canonical_terrain().terrain_type(row.position), 0);
        root
    }

    fn assert_prepared_boss_sound(
        simulation: &Mc2Simulation,
        call: &BossSoundBoundaryReceipt,
        caller: SourceEntityHandle,
        emitter: u16,
        sample: u16,
        site: creatures::creature_10::mc2::SoundSite,
        audible: bool,
    ) {
        assert_eq!((call.caller, call.emitter, call.sample, call.site),
            (Some(caller), emitter, sample, site));
        assert_eq!(call.rng_before, call.rng_after, "sound preparation only reads source RNG");
        let record = simulation.effect_journal().records().iter()
            .find(|record| record.sequence == call.journal_sequence)
            .expect("actual source call has its prepared journal record");
        let expected_site = match site {
            creatures::creature_10::mc2::SoundSite::Attack if sample == 37 => crate::MissionAudioSite::BossCymmerianSummon,
            creatures::creature_10::mc2::SoundSite::Attack => crate::MissionAudioSite::BossAttack,
            creatures::creature_10::mc2::SoundSite::Pressure => crate::MissionAudioSite::BossPressure,
            creatures::creature_10::mc2::SoundSite::Approach => crate::MissionAudioSite::BossApproach,
            creatures::creature_10::mc2::SoundSite::DeathRumble => crate::MissionAudioSite::BossDeathRumble,
            creatures::creature_10::mc2::SoundSite::DeathPeriodic => crate::MissionAudioSite::BossDeathPeriodic,
        };
        assert!(matches!(record.effect, crate::campaign::journal::CampaignEffect::Flight(
            FlightEvent::PrepareSound { audio_site, entity_index, player_index: -1, sound_id }
        ) if audio_site == expected_site && entity_index == emitter && sound_id == sample));
        if let Some((source, position, source_id, flags)) = call.source {
            assert_eq!(source.source_slot, emitter);
            if flags & 0x80 != 0 {
                assert!(record.audio.is_none(), "muted current emitter cannot create a native voice");
                assert!(call.listener.is_none(), "source silence precedes listener access");
                return;
            }
            let (listener, listener_position, _) = call.listener.expect("nonnull audible policy reads its listener");
            assert_eq!(listener.source_slot, simulation.state.entity_index);
            let audio = record.audio.expect("actual non-muted boss source has a prepared native command");
            assert_eq!((audio.command.relative_x, audio.command.relative_y, audio.command.relative_z),
                (i32::from(position.x) - i32::from(listener_position.x),
                 i32::from(position.y) - i32::from(listener_position.y),
                 i32::from(position.z) - i32::from(listener_position.z)));
            assert_eq!(audio.command.sound_flags,
                if matches!(sample, 42..=44) { 0 } else { source_id.cast_signed() });
            let pitch = if matches!(sample, 42..=44) && audio.command.audible {
                (call.rng_before.wrapping_mul(9_377).wrapping_add(9_439) % 30) as i16 - 15
            } else { 0 };
            assert_eq!(audio.command.rate_delta_percent, pitch,
                "source42/44 uses the actual call-time RNG without advancing it");
            if audible { assert!(audio.command.audible, "declared nearby listener must reach native playback"); }
            assert_eq!(audio.play_type, if matches!(sample, 8 | 37 | 42 | 44) { 3 } else { 1 });
        } else {
            assert_eq!(emitter, 0, "only the source null address bypasses emitter reads");
            assert!(call.listener.is_none());
            let audio = record.audio.expect("source null is centred full-volume playback");
            assert_eq!((audio.command.volume_q15, audio.command.pan_q16,
                audio.command.rate_delta_percent, audio.command.sound_flags, audio.command.audible),
                (0x7fff, 0x7fff, 0, 0, true), "null42/44 must reject the spurious +4 rate from RNG0");
        }
    }

    fn available_castle_upgrade_site(session: &Mc2Simulation, player: u16, stage: u8) -> Position {
        let start = session.state.position;
        let terrain = session.canonical_terrain();
        let mut probe = session.world_objects().clone();
        let slot = probe.build_castle(start, player, terrain).unwrap();
        probe.castle_at_mut(slot).unwrap().level = stage;
        let class3: Vec<_> = probe.live_castles().map(|castle| castle.source_entity_index)
            .chain(session.entities().iter().filter(|row| row.active && row.class == 3 && row.life >= 0)
                .map(|row| row.index)).collect();
        // Scan actual map tiles from the pickup using the same terrain and
        // live Castle checks as the construction callback.
        (0..=u16::MAX).find_map(|tile| {
            let mut site = Position {
                x: start.x.wrapping_add(tile << 8),
                y: start.y.wrapping_add(tile & 0xff00),
                z: 0,
            };
            site.z = terrain.ground_height(site);
            probe.castle_at_mut(slot).unwrap().position = site;
            probe.castle_upgrade_site_checks(slot, terrain, &class3, session.entities())[1]
                .then_some(site)
        }).expect("the mission has a site that accepts the controlled Castle upgrade")
    }

    fn level_one_descriptor_fixture_path() -> PathBuf {
        std::env::var_os("MC_CAMPAIGN_LEVEL1_PACKAGE").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-bhq8-level1-collision-v5-night")
            },
            PathBuf::from,
        )
    }

    fn authored_vault_package_path() -> PathBuf {
        std::env::var_os("MC_LEVEL2_VAULT_PACKAGE")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-level2-vault-successor-closure-20261025")
            })
    }

    fn install_authored_type_two_target(
        session: &mut Mc2Simulation,
        authored_record: u16,
    ) -> (usize, usize) {
        let source_package = crate::campaign::spec::DecodedCampaignPackage::decode(
            authored_vault_package_path(),
            CampaignSelection::LEVEL2,
        )
        .expect("validated Vault fixture retains its source objective operations");
        let stage_count = {
            let runtime = &session.session.state.live.core.runtime;
            usize::from(runtime.stage_index).min(runtime.stages.len())
        };
        let stage_index = (0..stage_count)
            .find(|index| {
                let objective = session
                    .session
                    .definition
                    .semantic_level()
                    .and_then(|level| level.objectives().get(*index));
                let operation = source_package
                    .campaign_spec
                    .objectives
                    .iter()
                    .find(|operation| usize::from(operation.objective_slot) == *index);
                objective.is_some_and(|objective| {
                    matches!(
                        objective.condition(),
                        ObjectiveCondition::NoStandingBuildings
                    )
                }) && operation.is_some_and(|operation| {
                    operation.stage_index == 9
                        && i16::try_from(authored_record).ok() == Some(operation.objective_selector)
                })
            })
            .expect("Vault fixture maps its authored target to the semantic objective");
        let objective_index = session
            .session
            .state
            .live
            .core
            .players
            .iter()
            .find(|player| player.active_player_index >= 0)
            .map_or(0, |player| usize::from(player.player_color_index()));
        let runtime = &mut session.session.state.live.core.runtime;
        // This Type2 carrier is source-language test instrumentation on the
        // actual semantic slot. The package authored kind9/scalar21 here;
        // it did not author Type2 Vault gameplay. Assertions below exercise
        // successor, no-slot, and BUILD-footprint handling through that carrier.
        runtime.stages[stage_index] = RuntimeStage {
            kind: 2,
            flags: 0,
            axis_x: 0,
            axis_y: 0,
            relation: RuntimeRelation::AuthoredFeature(authored_record),
        };
        for index in 0..runtime.objectives.len() {
            for selector in 0..runtime.objectives[index].stage_selectors.len() {
                runtime.set_objective_stage_selector_for(index, selector, 0);
            }
            runtime.set_objective_level_end_for(index, 0);
        }
        runtime.set_objective_text_selector_for(objective_index, stage_index);
        runtime.set_objective_stage_selector_for(objective_index, stage_index, 1);
        (objective_index, stage_index)
    }

    fn level_three_descriptor_fixture_path() -> PathBuf {
        std::env::var_os("MC_CAMPAIGN_PACKAGE_LEVEL3_V1").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-cf14-campaign-package-v1-a/qualified-level3")
            },
            PathBuf::from,
        )
    }

    fn level_two_nyphur_possession_session() -> Mc2Simulation {
        let package = super::super::tests::level_two_fixture_path();
        let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/level2-day-owner-cache/components/gameplay");
        NativeWorld::inspect_level2_with_owner_cache(&package, &gameplay_cache)
            .expect("qualified Level 2 gameplay component")
            .level2_reset_session()
            .expect("qualified Level 2 Nyphur Possession session")
    }

    fn install_nyphur_possession_profile(session: &mut Mc2Simulation, tier: u8) {
        let profile = crate::spell_activation::spell_tier_profile(POSSESSION_SPELL_FAMILY, tier)
            .expect("family-1 profile exists for the physical tier");
        let holder = session
            .arena
            .entities
            .get_mut(usize::from(LEVEL2_NYPHUR_POSSESSION_HOLDER_INDEX))
            .expect("qualified Nyphur Possession holder row");
        holder.level_gate = tier.cast_signed();
        holder.subspell_index = profile.subspell_index;
        holder.activation_value = profile.word_0x30;
        holder.byte_3b = profile.byte_0x3b;
        holder.mana_regen = profile.mana_regen;
        holder.max_mana = profile.max_mana;
        holder.mana = profile.mana;
        holder.active_value = profile.word_0x30.cast_signed();
        holder.record[46..48].copy_from_slice(&profile.subspell_index.to_le_bytes());
        holder.record[50..52].copy_from_slice(&holder.active_value.to_le_bytes());
        holder.record[52..54].copy_from_slice(&profile.word_0x30.to_le_bytes());
        holder.record[63] = profile.byte_0x3b;
        holder.record[74] = tier;
        holder.record[140..144].copy_from_slice(&profile.mana_regen.to_le_bytes());
        holder.record[144..148].copy_from_slice(&profile.max_mana.to_le_bytes());
        holder.record[148..152].copy_from_slice(&profile.mana.to_le_bytes());
    }

include!("audio.rs");

include!("creatures.rs");

include!("spells.rs");

include!("progression.rs");

include!("flight.rs");
