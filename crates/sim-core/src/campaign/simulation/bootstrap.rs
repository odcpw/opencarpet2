use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::{CampaignDefinition, CampaignSession, CanonicalRuntimeState};
use crate::native_world::{
    CASTLE_SPELL_FAMILY, CollisionMaskBank, EntitySnapshot, GoatFamily, BadStone,
    WorldObjectState, Group10Switch25State, ImportedSwitchRoot,
    SettlementState, CampaignSpellState, LevelExitSequence, Mc2LiveState,
    Mc2Simulation, MissionContentSession, NativeWorldError, PlayerSnapshot, PresentationSelectors,
    Result, RivalWizardRoster, RuntimeSnapshot, SOURCE_SPELL_INDEX_MAP, SessionTerrain,
    SpellActivationHolder, SpellCasterState, SpellFireContext, creatures, player_visibility,
};
use crate::{FlightContext, FlightEffectsContext, FlightProfile, FlightState, FlightWorld};
use std::collections::BTreeSet;
use std::sync::Arc;

impl Mc2Simulation {
    pub(in crate::native_world) fn new(
        profile: FlightProfile,
        package_sha256: String,
        state: FlightState,
        terrain: SessionTerrain,
        entities: Box<[EntitySnapshot]>,
        mut players: Box<[PlayerSnapshot]>,
        runtime: RuntimeSnapshot,
        presentation: PresentationSelectors,
        source_terrain_graphics_flags: u32,
        bad_stones: Box<[BadStone]>,
        shared_spells: CampaignSpellState,
        economy: WorldObjectState,
        ordinary: SettlementState,
        goats: GoatFamily,
        mission: MissionContentSession,
        collision_masks: Option<CollisionMaskBank>,
    ) -> Result<Self> {
        // Pinned `sub_56D60` reset order (6806c7204d17):
        // ClearSettings -> LevelDecompress -> GenerateLevelMap /
        // GenerateFeatures -> InitStages -> InitStageVars -> Init0x3664C /
        // sub_4A1E0(0,1) -> sub_53160 -> sub_60F00. The package export has
        // already captured the resulting six terrain planes, arenas, runtime
        // stages, and player rows; this constructor only projects that
        // qualified frame zero into the generic flight session.
        let local_player = shared_spells.local_player.clone();
        for player in &mut players {
            if let Some(authoritative) = shared_spells
                .players()
                .iter()
                .find(|candidate| candidate.entity_index == player.entity_index)
            {
                player.clone_from(authoritative);
            }
        }
        let caster = shared_spells.caster;
        let enabled_holder_indices = local_player.enabled_spell_holders;
        let selected_family = SOURCE_SPELL_INDEX_MAP
            .get(usize::from(local_player.selected_spell_ui_index))
            .copied()
            .unwrap_or(CASTLE_SPELL_FAMILY);
        let mut holders = Vec::new();
        for holder in shared_spells
            .pickups
            .iter()
            .chain(shared_spells.holders.iter())
            .chain(shared_spells.dynamic_pickups.iter())
        {
            if !enabled_holder_indices.contains(&holder.index)
                || holders
                    .iter()
                    .any(|candidate: &SpellActivationHolder| candidate.entity_index == holder.index)
            {
                continue;
            }
            holders.push(SpellActivationHolder {
                entity_index: holder.index,
                model: holder.model,
                level_gate: holder.level_gate,
                active_value: holder.active_value,
                activation_value: holder.activation_value,
                mana_cost: holder.mana_cost,
                action_marker: holder.action_marker,
            });
        }
        let context = FlightContext {
            effects: Some(FlightEffectsContext {
                global_rng: runtime.random_state,
                local_player_index: runtime.local_player_slot,
                ..FlightEffectsContext::default()
            }),
            spell_fire: Some(SpellFireContext {
                left_holder_index: enabled_holder_indices
                    [usize::from(local_player.left_spell_slot)],
                right_holder_index: enabled_holder_indices
                    [usize::from(local_player.right_spell_slot)],
                selected_holder_index: enabled_holder_indices[usize::from(selected_family)],
                left_subspell_index: local_player.left_subspell_index,
                right_subspell_index: local_player.right_subspell_index,
                selected_spell_ui_index: local_player.selected_spell_ui_index,
                selected_subspell_index: local_player.selected_subspell_index,
                enabled_holder_indices,
                family_selected_tiers: local_player.family_selected_tiers,
                spell_experience: shared_spells.spell_experience,
                spell_levels: shared_spells.spell_levels,
                caster: SpellCasterState {
                    entity_index: caster.entity_index,
                    model: caster.model,
                    mana: caster.mana,
                    control_flags: caster.control_flags,
                    player_color_index: state.player_color_index,
                    control_mode: 0,
                },
                holders,
                ..SpellFireContext::default()
            }),
            ..FlightContext::default()
        };
        let initial_level2_objective_stage_state = runtime
            .objectives
            .first()
            .map_or(1, |objective| objective.stage_selectors[3]);
        let initial_level2_group10_switch25 = entities
            .iter()
            .find(|entity| {
                entity.index == 25
                    && entity.active
                    && entity.class == 11
                    && entity.model == 0
                    && entity.source_id == 10
                    && !entity.drawing_disabled()
            })
            .map(|entity| Group10Switch25State {
                source_slot: entity.index,
                authored_index: 112,
                target_group: 10,
                position: entity.position,
                phase: entity.phase,
            });
        let initial_level2_imported_switch_roots = mission
            .authored_features()
            .iter()
            .copied()
            .filter(|feature| {
                feature.activation_group == 0
                    && feature.kind == 11
                    && matches!(feature.subtype, 0 | 1)
                    // Row 111 is the imported source for the dedicated
                    // model-76 switch-25 path below.
                    && feature.index != 111
            })
            .filter_map(|feature| {
                let model = u8::try_from(feature.subtype).ok()?;
                let target_group = u16::try_from(feature.stage_tag).ok()?;
                let position = feature.world_position(0);
                let entity = entities.iter().find(|entity| {
                    entity.active
                        && entity.class == 11
                        && entity.model == model
                        && entity.source_id == target_group
                        && entity.position.x == position.x
                        && entity.position.y == position.y
                })?;
                Some(ImportedSwitchRoot {
                    source_slot: entity.index,
                    authored_index: feature.index,
                    model,
                    target_group,
                    word_10: i16::try_from(feature.word_10).unwrap_or(i16::MAX),
                    position: entity.position,
                    phase: entity.phase,
                    cooldown: 0,
                    drawing_enabled: !entity.drawing_disabled(),
                    active: true,
                })
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let initial_player = &entities[usize::from(state.entity_index)];
        let initial_player_pending_damage = i32::from_le_bytes(
            initial_player.record_bytes()[98..102]
                .try_into()
                .expect("player damage mailbox bytes"),
        );
        let initial_player_pending_attacker = u16::from_le_bytes(
            initial_player.record_bytes()[102..104]
                .try_into()
                .expect("player attacker mailbox bytes"),
        );
        let initial_player_life = initial_player.life;
        let definition = CampaignDefinition::new(
            profile,
            package_sha256,
            collision_masks,
            presentation,
            source_terrain_graphics_flags,
        );
        let mut economy = SourceArena::new(entities, economy);
        creatures::creature_27::mc2::adopt_imported(&mut economy).map_err(NativeWorldError::new)?;
        economy
            .objects
            .adopt_imported_castles(&players, &mut economy.entities);
        let mut terrain = terrain;
        // Direct-start constructors allocate these holders before the live
        // arena is assembled. Publish their complete records and cell heads
        // before exposing the session or sealing its reset baseline.
        for holder in &shared_spells.dynamic_pickups {
            economy.entities[usize::from(holder.index)].clone_from(holder);
            crate::world::effects::sync_position(
                &mut economy,
                &mut terrain,
                holder.index,
                holder.position,
                holder.active,
                holder.drawing_disabled(),
            )
            .expect("source-allocated starting holder retains a valid map slot");
        }
        economy.effects = crate::native_world::effects::reset_state(&runtime);
        let source_model45_building_selectors = economy.rebuilt_model45_building_selectors();
        let source_player_result =
            crate::campaign::source_player_result::SourcePlayerResult::source_level_start(
                u16::from(runtime.local_player_slot),
            );
        let mut player_spawn_positions =
            creatures::player_lifecycle::PlayerSpawnPositions::default();
        for feature in crate::campaign::authored_spawn::source_group_rows(
            mission.authored_features(),
            0,
            &BTreeSet::new(),
        ) {
            if feature.kind == 3 && (4..=11).contains(&feature.subtype) {
                let mut position = feature.world_position(0);
                position.z = terrain.ground_height(position);
                player_spawn_positions.write_source_constructor(feature.subtype as u16, position);
            }
        }
        let rival_wizards = RivalWizardRoster::from_source_reset(&economy, &players, &mission)?;
        let player_visibility = player_visibility::PlayerVisibility::from_reset(
            &economy,
            &players[usize::from(runtime.local_player_slot)],
        );
        let live = Mc2LiveState {
            debug_cheats: Default::default(),
            core: CanonicalRuntimeState {
                state,
                players,
                runtime,
                context,
                effect_journal: crate::campaign::journal::EffectJournal::default(),
                participant_flights: Default::default(),
                coop: None,
                team_ids: crate::campaign::state::DEFAULT_TEAM_IDS,
            },
            terrain,
            arena: economy,
            bad_stones,
            shared_spells,
            ordinary,
            goats,
            mission,
            fireball_launch_sound_id: crate::spells::fireball::FIREBALL_LAUNCH_SOUND,
            rival_wizards,
            player_visibility,
            source_animations: crate::source_animation::SourceAnimationResidency::default(),
            source_animation_payloads: Arc::default(),
            source_animation_owner: None,
            source_animation_clocks: crate::source_animation::SourceAnimationClocks::default(),
            source_frame_timing_index: 0,
            source_setting_30: crate::campaign::source_setting::SourceSetting30::new(),
            source_model45_building_selectors,
            player_pending_damage: initial_player_pending_damage,
            player_protection_ticks: 100,
            elapsed_centiseconds: 0,
            source_spell_census_override: None,
            player_pending_attacker: initial_player_pending_attacker,
            player_life: initial_player_life,
            player_menu_state: 0,
            source_player_result,
            player_spawn_positions,
            source_menu_admission: None,
            player_lifecycle_notifications: Default::default(),
            level_exit: LevelExitSequence::default(),
            activation: Default::default(),
            // The qualified frame-zero model-32 row observes stage index 3's
            // source state 1; the switch completes only after that state is 2.
            selected_objective_stage_state: initial_level2_objective_stage_state,
            objective_pause: 0,
            objective_done: false,
            imported_switch_roots: initial_level2_imported_switch_roots,
            level2_group10_switch25: initial_level2_group10_switch25,
            human_participants: Default::default(),
            lockstep_tick: None,
        };
        Ok(Self {
            session: CampaignSession::new(definition, live),
        })
    }
}
