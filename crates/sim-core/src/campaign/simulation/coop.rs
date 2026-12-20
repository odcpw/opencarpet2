use crate::native_world::{Mc2LiveState, Mc2Simulation, NativeWorldError};
use sim_definition::{CastleSharingMode, CoopConfig, CoopDifficultyScaling, FriendlyFireMode};

impl Mc2Simulation {
    /// Allocate 2–4 human wizard slots avoiding active AI rival wizards, seed
    /// their bodies and starting spells, and seal the co-op mission state.
    pub fn configure_coop_roster(
        &mut self,
        player_count: u8,
        friendly_fire: FriendlyFireMode,
    ) -> Result<Vec<u8>, String> {
        self.configure_multiplayer_roster(player_count, friendly_fire, false)
    }

    /// Allocate independent wizard authorities and seal their reset state atomically.
    pub fn configure_multiplayer_roster(
        &mut self,
        player_count: u8,
        friendly_fire: FriendlyFireMode,
        free_for_all: bool,
    ) -> Result<Vec<u8>, String> {
        if self.core.state.tick != 0 || self.lockstep_tick.is_some() {
            return Err("multiplayer roster must be configured at mission entry".into());
        }
        if !(2..=4).contains(&player_count) {
            return Err(format!(
                "co-op player count must be between 2 and 4 (got {player_count})"
            ));
        }
        let mut slots = vec![0u8];
        {
            let live = &self.session.state.live;
            for candidate in 1u8..8u8 {
                if slots.len() >= usize::from(player_count) {
                    break;
                }
                let row = &live.core.players[usize::from(candidate)];
                let active_ai_rival = row.is_ai
                    && row.entity_index != 0
                    && live
                        .arena
                        .entities
                        .get(usize::from(row.entity_index))
                        .is_some_and(|entity| entity.active);
                if !active_ai_rival {
                    slots.push(candidate);
                }
            }
        }
        if slots.len() != usize::from(player_count) {
            return Err("not enough free wizard slots for co-op roster".into());
        }
        let mut starting_families: Vec<u8> = self.session.state.live.core.players[0]
            .enabled_spell_holders
            .iter()
            .enumerate()
            .filter_map(|(family, &holder)| (holder != 0).then_some(family as u8))
            .collect();
        if starting_families.is_empty()
            && !free_for_all
            && crate::campaign::spec::CampaignSelection::multiplayer(
                self.mission.profile().internal_level,
            )
            .is_none()
        {
            starting_families.push(0);
        }
        let mut candidate = self.clone();
        candidate.seed_multiplayer_bodies(&slots, free_for_all)?;
        let config = CoopConfig {
            enabled: true,
            player_count,
            friendly_fire: if free_for_all {
                FriendlyFireMode::Full
            } else {
                friendly_fire
            },
            ..CoopConfig::default()
        };
        if free_for_all {
            candidate.admit_human_participants(&slots)?;
            candidate.session.state.live.core.team_ids = crate::campaign::state::DEFAULT_TEAM_IDS;
            candidate.session.state.live.core.coop = Some(config);
        } else {
            candidate.configure_coop(&slots, config)?;
        }
        let default_left = starting_families.first().copied();
        for &slot in &slots[1..] {
            candidate
                .with_human(usize::from(slot), |sim| {
                    sim.install_learned_spell_families(&starting_families, default_left)
                })
                .map_err(|error| error.to_string())?;
        }
        candidate.session.rebase();
        *self = candidate;
        Ok(slots)
    }

    /// Admit the negotiated roster and seal its co-op mission reset state.
    /// The source mission supplies the human bodies, including slot zero.
    pub fn configure_coop(&mut self, slots: &[u8], config: CoopConfig) -> Result<(), String> {
        if !config.enabled {
            return self.configure_human_participants(slots);
        }
        config.validate().map_err(str::to_owned)?;
        if slots.len() != usize::from(config.player_count) {
            return Err("co-op player count must match the admitted roster".into());
        }

        let original = self.session.state.live.clone();
        self.admit_human_participants(slots)?;
        let live = &mut self.session.state.live;
        live.core.coop = Some(config);
        // Each rival retains a distinct team, even when the human team ID
        // differs from the default.
        for (slot, team) in live.core.team_ids.iter_mut().enumerate() {
            *team = if slots.contains(&(slot as u8)) {
                config.team_id
            } else {
                config.team_id.wrapping_add(slot as u8 + 1)
            };
        }
        if let Err(error) = self.apply_coop_difficulty_scaling() {
            self.session.state.live = original;
            return Err(error.to_string());
        }
        self.session.rebase();
        Ok(())
    }

    /// Configured rules at the mission boundary.
    pub fn coop_config(&self) -> Option<CoopConfig> {
        self.core.coop
    }

    pub fn participant_team_id(&self, slot: usize) -> Option<u8> {
        self.core.team_ids.get(slot).copied()
    }

    /// Only the authored objective can award victory. A fallen wizard
    /// waiting for Castle recovery still counts as a contender.
    pub fn arena_result(&self) -> Option<crate::campaign::state::ArenaResult> {
        use crate::campaign::state::ArenaResult;
        if !self.core.free_for_all() {
            return None;
        }
        // Unused player records in older packages may repeat an active
        // wizard's color. The admitted roster is indexed by physical seat.
        let mut contenders = self.core.players.iter().enumerate().filter(|(slot, row)| {
            self.participant_flight(*slot).is_some() && row.objective_player_state() != Some(0)
        });
        let Some((slot, player)) = contenders.next() else {
            return Some(ArenaResult { winner_slot: None });
        };
        let objective = self.runtime.objectives.get(slot)?;
        (contenders.next().is_none() && objective.is_level_end != 0)
            .then_some(ArenaResult { winner_slot: Some(player.slot) })
    }

    fn apply_coop_difficulty_scaling(&mut self) -> crate::native_world::Result<()> {
        let live = &mut self.session.state.live;
        let Some(config) = live.core.active_coop() else {
            return Ok(());
        };
        let teams = live.core.coop_teams();
        let scale = |life| CoopDifficultyScaling::scale_enemy_max_life(life, config.player_count);
        for row in live.arena.entities.iter_mut().filter(|row| {
            row.active
                && row.max_life > 0
                && row.life >= 0
                && (row.class == 5 || (row.class, row.model) == (3, 1))
                && teams.is_none_or(|teams| teams.team_of(row.source_id) != Some(config.team_id))
        }) {
            row.set_max_life(scale(row.max_life));
            row.set_life(scale(row.life));
        }

        let entities = &live.arena.entities;
        let vitals = |slot: u16| {
            let row = &entities[usize::from(slot)];
            (row.life, row.max_life)
        };
        let objects = &mut live.arena.objects;
        for row in objects.authored_class5.iter_mut().filter(|row| row.active) {
            (row.life, row.max_life) = vitals(row.source_entity_index);
        }
        for row in objects.bee_creatures.iter_mut().filter(|row| row.active) {
            (row.life, row.max_life) = vitals(row.source_entity_index);
        }
        for row in objects
            .authored_dragon_parts
            .iter_mut()
            .filter(|row| row.active)
        {
            (row.life, row.max_life) = vitals(row.source_entity_index);
        }
        for row in objects
            .authored_class5_model3_children
            .iter_mut()
            .filter(|row| row.active)
        {
            (row.life, row.max_life) = vitals(row.source_entity_index);
        }
        for row in objects.house_residents.iter_mut().filter(|row| row.active) {
            (row.life, row.max_life) = vitals(row.source_entity_index);
        }
        for actor in entities
            .iter()
            .filter(|row| row.active && (row.class, row.model) == (3, 1))
        {
            if let Some(rival) = live
                .rival_wizards
                .get_mut_in_arena(&live.arena, actor.index)
            {
                rival.bind_wizard_resources(actor);
                live.shared_spells.sync_player_entity_from_authority(actor);
            }
        }

        // Imported Goats and villagers already have authoritative typed
        // owners when the session is opened.
        if !live.goats.goats().is_empty() {
            live.goats = crate::goat::GoatFamily::from_campaign_entities(
                &live.arena.entities,
                &live.core.runtime.stage_variables,
                live.goats.behavior_config(),
            )
            .map_err(NativeWorldError::new)?;
        }
        for row in live.ordinary.villagers.villagers_mut() {
            if let Some(source) = live.arena.entities.get(usize::from(row.entity_index))
                && source.active
                && source.class == 5
                && source.model == row.model
            {
                row.life = source.life;
                row.max_life = source.max_life;
            }
        }
        Ok(())
    }
}

impl Mc2LiveState {
    pub(super) fn coop_exit_started(&self) -> bool {
        self.level_exit.active
            || self.level_exit.complete
            || self
                .human_participants
                .iter()
                .flatten()
                .any(|participant| participant.level_exit.active || participant.level_exit.complete)
    }

    pub(super) fn coop_roster_is_down(&self, config: CoopConfig) -> bool {
        self.core
            .players
            .iter()
            .filter(|player| self.core.team_ids[usize::from(player.slot)] == config.team_id)
            .all(|player| {
                let actor = &self.arena.entities[usize::from(player.entity_index)];
                !actor.active || (actor.class, actor.model) != (3, 0) || actor.life < 0
            })
    }

    pub(super) fn record_coop_wipe(&mut self) {
        let level = self.mission.profile().internal_level;
        let record_loss =
            |result: &mut crate::campaign::source_player_result::SourcePlayerResult| {
                result.record_player_event_0x1d(result.source_player_slot(), level);
            };
        record_loss(&mut self.source_player_result);
        for participant in self.human_participants.iter_mut().flatten() {
            record_loss(&mut participant.source_player_result);
        }
    }

    pub(super) fn complete_coop_exit(&mut self, action: u8, result_code: u8) {
        for participant in self.human_participants.iter_mut().flatten() {
            participant.level_exit = self.level_exit;
            participant
                .source_player_result
                .record_exit_result(result_code);
        }
        if let Some(config) = self.core.active_coop() {
            for player in &self.core.players {
                if self.core.team_ids[usize::from(player.slot)] == config.team_id {
                    let body = &mut self.arena.entities[usize::from(player.entity_index)];
                    body.set_source_action(action);
                    body.set_source_byte_46(self.level_exit.phase);
                }
            }
        }
    }

    /// Amend the standard reward-jar births before publishing them to the
    /// economy journal. Allocation, RNG and sphere movement stay shared.
    pub(super) fn scale_coop_reward_spheres(&mut self, start: usize, player_count: u8) {
        use crate::native_world::EconomyEvent;
        let objects = &mut self.arena.objects;
        let births = objects.events[start..]
            .iter_mut()
            .filter_map(|event| {
                let EconomyEvent::ManaSphereSpawned {
                    sphere_id, mana, ..
                } = event
                else {
                    return None;
                };
                *mana = CoopDifficultyScaling::scale_mana_reward(*mana, player_count);
                Some((*sphere_id, *mana))
            })
            .collect::<Vec<_>>();
        for sphere in objects
            .spheres_mut()
            .iter_mut()
            .filter(|sphere| sphere.active)
        {
            if let Some((_, mana)) = births.iter().find(|&&(id, _)| id == sphere.id) {
                sphere.mana = *mana;
            }
        }
        objects.refresh_owner_mana_rows();
    }

    /// Team-owned spheres feed the nearest available allied treasury using
    /// the ordinary sphere ownership and collector paths.
    pub(super) fn route_shared_treasury_sphere(&mut self, source_slot: u16) {
        let Some(config) = self.core.active_coop() else {
            return;
        };
        if config.castle_sharing != CastleSharingMode::SharedTreasury {
            return;
        }
        let Some(teams) = self.core.coop_teams() else {
            return;
        };
        let Some(sphere) = self.arena.spheres().iter().find(|sphere| {
            sphere.active
                && sphere.source_entity_index == source_slot
                && sphere.control_flags & 8 != 0
                && teams.team_of(sphere.player_entity_index) == Some(config.team_id)
        }) else {
            return;
        };
        let owner = self
            .allied_castles()
            .filter(|castle| castle.mana < castle.mana_capacity)
            .min_by_key(|castle| {
                (
                    crate::distance_3d_wrapped(sphere.position, castle.position),
                    castle.source_entity_index,
                )
            })
            .map(|castle| castle.owner_entity_index);
        if let Some(owner) = owner.filter(|&owner| owner != sphere.player_entity_index) {
            self.arena.objects.claim_mana_sphere(source_slot, owner);
        }
    }

    pub(super) fn allied_castles(
        &self,
    ) -> impl Iterator<Item = &crate::native_world::CastleState> + '_ {
        let teams = self.core.coop_teams();
        let team = self.core.active_coop().map(|config| config.team_id);
        self.arena.live_castles().filter(move |castle| {
            castle.life >= 0
                && castle.level > 0
                && castle.action != 6
                && teams.and_then(|teams| teams.team_of(castle.owner_entity_index)) == team
                && team.is_some()
                && self
                    .arena
                    .castle_for_owner(castle.owner_entity_index)
                    .is_some_and(|root| root.source_entity_index == castle.source_entity_index)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::{CampaignSession, spec::CampaignSelection};
    use crate::native_world::{ArenaObjectKind, FireballProjectileOrigin, area_damage};
    use crate::{PlayerCommand, Position};
    use sim_definition::{CastleSharingMode, FriendlyFireMode};

    fn open() -> Mc2Simulation {
        CampaignSession::open(
            crate::campaign::test_fixtures::installed_level_two_package(),
            CampaignSelection::LEVEL2,
        )
        .unwrap()
        .simulation()
        .clone()
    }

    fn configure(sim: &mut Mc2Simulation, slots: &[u8], config: CoopConfig) {
        sim.seed_human_bodies(slots);
        sim.configure_coop(
            slots,
            CoopConfig {
                player_count: slots.len() as u8,
                ..config
            },
        )
        .unwrap();
    }

    fn add_castle(sim: &mut Mc2Simulation, owner: u16, position: Position, mana: i32) -> u16 {
        let live = &mut sim.session.state.live;
        let slot = live
            .arena
            .build_castle(position, owner, &live.terrain)
            .unwrap();
        let castle = live.arena.castle_at_mut(slot).unwrap();
        castle.level = 1;
        castle.action = 4;
        castle.mana = mana;
        castle.mana_capacity = 1_000;
        slot
    }

    fn wizard(sim: &Mc2Simulation, slot: usize) -> u16 {
        sim.participant_flight(slot).unwrap().0.entity_index
    }

    fn set_downed(sim: &mut Mc2Simulation, slot: usize) {
        sim.with_human(slot, |sim| {
            let live = &mut sim.session.state.live;
            let actor = &mut live.arena.entities[usize::from(live.core.state.entity_index)];
            actor.set_life(-1);
            actor.set_source_action(3);
            actor.set_source_dword_10(0);
            actor.set_player_death_hidden_bit();
            live.shared_spells.sync_player_entity_from_authority(actor);
            live.player_life = -1;
        });
    }

    #[test]
    fn pvp_no_castle_recovery_banishes_each_seat_without_respawning() {
        let mut sim = open_mission_one();
        sim.configure_multiplayer_roster(2, FriendlyFireMode::Full, true).unwrap();
        for slot in [1, 0] {
            set_downed(&mut sim, slot);
            assert_eq!(sim.arena_result(), None);
            sim.with_human(slot, |sim| {
                assert!(!sim.revive_player_at_castle().unwrap());
                assert!(!sim.revive_player_at_castle().unwrap());
                assert!(sim.player_life < 0);
                assert_eq!(sim.shared_spells.local_player.objective_player_state(), Some(0));
            });
            assert_eq!(sim.core.players[slot].objective_player_state(), Some(0));
        }
        assert_eq!(sim.arena_result().unwrap().winner_slot, None);
    }

    #[test]
    fn coop_friendly_fire_modes_gate_real_mailboxes() {
        for (mode, expected) in [
            (FriendlyFireMode::Off, (7, 123)),
            (FriendlyFireMode::Reduced25, (25, 0)),
            (FriendlyFireMode::Full, (103, 0)),
        ] {
            let mut sim = open();
            configure(
                &mut sim,
                &[0, 7],
                CoopConfig {
                    friendly_fire: mode,
                    ..CoopConfig::default()
                },
            );
            let owner = wizard(&sim, 0);
            let ally = wizard(&sim, 7);
            let rival = sim.core.players[1].entity_index;
            let live = &mut sim.session.state.live;
            let teams = live.core.coop_teams();
            let hit = |live: &mut Mc2LiveState, slot, damage, attacker| {
                let actors = area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                    .with_coop_teams(teams);
                area_damage::contact(&mut live.arena, Some(actors), slot, damage, attacker)
                    .unwrap();
            };
            hit(live, ally, 7, 123);
            hit(live, ally, 103, owner);
            let actor = &live.arena.entities[usize::from(ally)];
            assert_eq!(
                (actor.source_upkeep_payload(), actor.source_upkeep_word_62()),
                if expected.1 == 0 {
                    (expected.0, owner)
                } else {
                    expected
                }
            );
            hit(live, rival, 103, owner);
            assert_eq!(
                live.arena.entities[usize::from(rival)].source_upkeep_payload(),
                103
            );
        }
    }

    #[test]
    fn coop_projectile_homing_reacquires_an_enemy_after_allied_lock() {
        // Full damage still excludes allies from homing.
        let mut sim = open();
        configure(
            &mut sim,
            &[0, 7],
            CoopConfig {
                friendly_fire: FriendlyFireMode::Full,
                ..CoopConfig::default()
            },
        );
        let owner = wizard(&sim, 0);
        let ally = wizard(&sim, 7);
        let rival = sim.core.players[1].entity_index;
        let origin = Position {
            x: 20_000,
            y: 20_000,
            z: 8_000,
        };
        sim.set_entity_position(
            ally,
            Position {
                y: 19_000,
                ..origin
            },
        )
        .unwrap();
        sim.set_entity_position(
            rival,
            Position {
                x: 20_250,
                y: 18_000,
                ..origin
            },
        )
        .unwrap();
        let live = &mut sim.session.state.live;
        let slot = live
            .arena
            .objects
            .spawn_fireball_projectile_with_payload(
                crate::native_world::economy::fireball::FireballProjectileLaunchPayload {
                    origin: FireballProjectileOrigin::PlayerSpell,
                    position: origin,
                    yaw: 0,
                    pitch: 0,
                    axis_position: origin,
                    source_id_entity_index: owner,
                    holder_entity_index: 0,
                    source_subspell_index: 100,
                    source_mana: 0,
                    source_dword_0x10: 0,
                    target_source_entity_index: ally,
                    target_class: u8::MAX,
                    target_model: u8::MAX,
                },
                0,
            )
            .unwrap();
        let lists = area_damage::capture_effect_lists(&mut live.arena, None);
        sim.visit_fireball_projectile(
            0,
            slot,
            ArenaObjectKind::FireballProjectile,
            &[],
            &[ally, rival],
            &std::array::from_fn(|_| Vec::new()),
            &lists,
        )
        .unwrap();
        let projectile = sim
            .world_objects()
            .fireball_projectiles()
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert_eq!(projectile.target_source_entity_index, rival);
    }

    #[test]
    fn coop_two_and_four_players_share_reach_and_castle_mana() {
        for (slots, mode) in [
            (&[0, 7][..], CastleSharingMode::SharedTreasury),
            (
                &[0, 3, 5, 7][..],
                CastleSharingMode::PersonalWithAlliedShelter,
            ),
        ] {
            let mut sim = open();
            configure(
                &mut sim,
                slots,
                CoopConfig {
                    castle_sharing: mode,
                    ..CoopConfig::default()
                },
            );
            let first = wizard(&sim, 0);
            let second = wizard(&sim, usize::from(slots[1]));
            let point = Position {
                x: 20_480,
                y: 20_480,
                z: 8_000,
            };
            sim.set_entity_position(first, Position { x: 12_000, ..point })
                .unwrap();
            sim.set_entity_position(second, point).unwrap();
            let first_castle = add_castle(&mut sim, first, Position { x: 12_000, ..point }, 360);
            let second_castle = add_castle(&mut sim, second, point, 440);

            let mut level =
                serde_json::to_value(sim.session.definition.semantic_level().unwrap()).unwrap();
            level["objectives"] = serde_json::json!([
                {
                    "id": "objective.coop.reach",
                    "default_condition": {"reach_location": {"x": 80, "y": 80}},
                    "condition": {"reach_location": {"x": 80, "y": 80}}
                },
                {
                    "id": "objective.coop.mana",
                    "default_condition": {"castle_mana_percent": 70},
                    "condition": {"castle_mana_percent": 70}
                }
            ]);
            std::sync::Arc::make_mut(&mut sim.session.definition)
                .adopt_authored_portal_level(serde_json::from_value(level).unwrap());
            let live = &mut sim.session.state.live;
            let runtime = &mut live.core.runtime;
            runtime.stage_index = 2;
            for i in 0..runtime.objectives.len() {
                for stage in 0..2 {
                    runtime.set_objective_stage_selector_for(i, stage, 1);
                }
                runtime.set_objective_level_end_for(i, 0);
                runtime.set_objective_text_selector_for(i, 0);
            }
            // Two allied banks and 300 neutral/non-castle mana.
            live.arena.objects.owner_mana_global = 1_100;
            live.arena.castle_at_mut(second_castle).unwrap().mana = 0;
            sim.advance_objectives(&[false; 29], &[]).unwrap();
            assert_eq!(sim.runtime.objectives[0].stage_selectors[..2], [2, 1]);
            assert_eq!(
                sim.runtime.objectives[usize::from(slots[1])].stage_selectors[..2],
                [1, 1]
            );
            assert_eq!(sim.runtime.objectives[0].is_level_end, 0);
            let live = &mut sim.session.state.live;
            live.arena.castle_at_mut(first_castle).unwrap().mana = 360;
            live.arena.castle_at_mut(second_castle).unwrap().mana = 440;
            sim.advance_objectives(&[false; 29], &[]).unwrap();
            assert_eq!(sim.runtime.objectives[0].stage_selectors[..2], [2, 2]);
            assert_eq!(sim.runtime.objectives[0].is_level_end, 1);
        }
    }

    #[test]
    fn coop_allied_castle_respawn_and_team_wipe() {
        let mut sim = open();
        configure(
            &mut sim,
            &[0, 7],
            CoopConfig {
                revive_policy: sim_definition::CoopRevivePolicy {
                    revive_mana_cost_pct: 10,
                    ..Default::default()
                },
                ..CoopConfig::default()
            },
        );
        let first = wizard(&sim, 0);
        let second = wizard(&sim, 7);
        let site = sim.state.position;
        set_downed(&mut sim, 0);
        sim.step_outer_turn(PlayerCommand::default(), u8::MAX);
        assert!(!sim.ordinary_banishment_result());
        assert!(!sim.revive_player_at_castle().unwrap());

        let castle = add_castle(&mut sim, second, site, 200);
        let site = sim.world_objects().castle_at(castle).unwrap().position;
        set_downed(&mut sim, 7);
        sim.step_outer_turn(PlayerCommand::default(), u8::MAX);
        assert!(!sim.ordinary_banishment_result());
        assert!(sim.revive_player_at_castle().unwrap());
        assert_eq!(sim.state.position, site);
        assert!(sim.entities()[usize::from(first)].life > 0);
        assert_eq!(sim.world_objects().castle_at(castle).unwrap().mana, 100);
        assert_eq!(sim.session.state.live.flight_castle_index(), castle);
        assert!(sim.world_objects().castle_for_owner(first).is_none());

        set_downed(&mut sim, 0);
        sim.session
            .state
            .live
            .arena
            .castle_at_mut(castle)
            .unwrap()
            .life = -1;
        sim.step_outer_turn(PlayerCommand::default(), u8::MAX);
        assert!(sim.ordinary_banishment_result());
        assert!(sim.participant_exit_and_menu(7).2);
    }

    #[test]
    fn coop_heal_cast_revives_an_ally_and_retires_the_marker() {
        let mut sim = open();
        configure(&mut sim, &[0, 7], CoopConfig::default());
        let caster = wizard(&sim, 0);
        let ally = wizard(&sim, 7);
        sim.install_learned_spell_families(&[5], Some(5)).unwrap();
        set_downed(&mut sim, 7);

        let mut position = sim.state.position;
        position.z = crate::FlightWorld::ground_height(sim.canonical_terrain(), position);
        sim.set_entity_position(
            caster,
            Position {
                z: position.z.wrapping_add(256),
                ..position
            },
        )
        .unwrap();
        sim.set_entity_position(ally, position).unwrap();
        let live = &mut sim.session.state.live;
        let marker = crate::native_world::creatures::player_lifecycle::construct_death_marker(
            &mut live.arena,
            &mut live.terrain,
            ally,
            position,
        )
        .unwrap()
        .unwrap();
        let holder = live.shared_spells.local_player.enabled_spell_holders[5];
        assert_ne!(holder, 0);
        for frame in 0..4 {
            sim.step_outer_turn(
                PlayerCommand {
                    flags: if frame == 0 { 0x40 } else { 0 },
                    ..Default::default()
                },
                0,
            );
            assert!(
                sim.dispatch_events().iter().all(|event| {
                    !matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })
                }),
                "{:?}",
                sim.dispatch_events().last()
            );
            if sim.entities()[usize::from(ally)].life > 0 {
                break;
            }
        }
        assert!(sim.entities()[usize::from(ally)].life > 0);
        assert!(
            sim.session
                .state
                .live
                .arena
                .player_death_markers
                .iter()
                .any(|row| {
                    row.source_entity_index == marker.source_entity_index
                        && row.control_flags & crate::native_world::ENTITY_DRAW_DISABLED_BIT != 0
                })
        );
    }

    #[test]
    fn coop_exit_hud_tracks_the_shared_turn_for_every_seat() {
        let mut sim = open();
        configure(&mut sim, &[0, 6, 7], CoopConfig::default());
        let live = &mut sim.session.state.live;
        let actor = live.core.state.entity_index;
        live.arena.entities[usize::from(actor)]
            .set_source_action(crate::world::portals::EXIT_PLAYER_ACTION);
        live.level_exit.start(actor, 0);
        let before = sim.campaign_tick();
        sim.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(sim.campaign_tick(), before + 1);
        assert_ne!(sim.state.tick, sim.campaign_tick());
        let cameras = [0, 6, 7].map(|slot| sim.participant_camera(slot).unwrap());
        for (index, slot) in [(0, 0), (1, 6), (2, 7), (2, 7), (0, 0)] {
            sim.switch_presentation_human(slot).unwrap();
            assert!(sim.switch_presentation_human(8).is_err());
            assert_eq!(sim.source_camera_pose(), cameras[index]);
            let hud = sim.day_hud_for(CampaignSelection::LEVEL2).unwrap();
            assert_eq!(hud.tick, sim.campaign_tick());
            assert_eq!(usize::from(hud.local_player_slot), slot);
        }
    }

    #[test]
    fn coop_secondary_exit_completes_for_the_team() {
        let mut sim = open();
        configure(&mut sim, &[0, 7], CoopConfig::default());
        let action = crate::world::portals::EXIT_PLAYER_ACTION;
        sim.with_human(7, |sim| {
            let live = &mut sim.session.state.live;
            let actor = live.core.state.entity_index;
            live.arena.entities[usize::from(actor)].set_source_action(action);
            live.level_exit.start(actor, 0);
            live.level_exit.phase = 12;
            sim.step_level_exit_player_action(0, actor).unwrap();
        });
        assert_eq!(sim.exit_player_action(), Some(action));
        let (secondary, _, _) = sim.participant_exit_and_menu(7);
        assert_eq!(sim.level_exit_sequence(), secondary);
        assert!(secondary.complete);
        assert_eq!(secondary.result_code, 10);
    }

    #[test]
    fn campaign_fingerprints_agree_across_execution_modes_and_reset() {
        for multiplayer in [false, true] {
            let mut sim = open();
            if multiplayer {
                configure(&mut sim, &[0, 3, 5, 7], CoopConfig::default());
            }
            let initial = sim.campaign_hashes_with_parallelism(false);
            for turn in 0..4 {
                let serial = sim.campaign_hashes_with_parallelism(false);
                assert_eq!(serial, sim.campaign_hashes_with_parallelism(true));
                assert_eq!(serial, (sim.campaign_state_hash(), sim.terrain_hash()));
                if turn > 0 {
                    assert_ne!(serial.0, initial.0);
                }
                sim.step_outer_turn(PlayerCommand::default(), 0);
            }
            sim.reset();
            assert_eq!(sim.campaign_hashes(), initial);
        }
    }

    #[test]
    fn coop_difficulty_preserves_peer_digest_and_reset() {
        let mut first = open();
        let mut second = open();
        let rival = usize::from(first.core.players[1].entity_index);
        let creature = first
            .entities()
            .iter()
            .position(|row| {
                row.active && row.class == 5 && row.life == row.max_life && row.max_life > 0
            })
            .unwrap();
        let initial = [
            first.entities()[rival].max_life,
            first.entities()[creature].max_life,
        ];
        let player_life = first.player_life;
        for peer in [&mut first, &mut second] {
            configure(peer, &[0, 3, 5, 7], CoopConfig::default());
        }
        for (slot, base) in [(rival, initial[0]), (creature, initial[1])] {
            let actor = &first.entities()[slot];
            assert_eq!(
                actor.max_life,
                CoopDifficultyScaling::scale_enemy_max_life(base, 4)
            );
        }
        assert_eq!(first.player_life, player_life);
        let digest = first.shared_gameplay_digest();
        assert_eq!(digest, first.gameplay_digest_with_parallelism(false));
        assert_eq!(second.shared_gameplay_digest(), digest);
        first.step_outer_turn(PlayerCommand::default(), 0);
        second.step_outer_turn(PlayerCommand::default(), 0);
        assert_eq!(
            first.shared_gameplay_digest(),
            second.shared_gameplay_digest()
        );
        assert_ne!(first.shared_gameplay_digest(), digest);
        assert_eq!(
            first.shared_gameplay_digest(),
            first.gameplay_digest_with_parallelism(false)
        );
        first.reset();
        assert_eq!(first.shared_gameplay_digest(), digest);
    }

    fn open_mission_one() -> Mc2Simulation {
        CampaignSession::open(
            crate::campaign::test_fixtures::installed_ordinary_package(1),
            CampaignSelection::ordinary(1).unwrap(),
        )
        .unwrap()
        .simulation()
        .clone()
    }

    #[test]
    fn authored_starts_reposition_existing_wizards_and_seed_empty_slots() {
        let mut sim = open_mission_one();
        sim.seed_multiplayer_bodies(&[0, 1], true).unwrap();
        let existing = [sim.core.players[0].entity_index, sim.core.players[1].entity_index];
        let starts = std::array::from_fn(|slot| Position {
            x: 4_224 + slot as u16 * 1_024,
            y: 8_320 + slot as u16 * 2_048,
            z: 0,
        });
        let slots = [0, 1, 2, 3];
        sim.seed_wizard_bodies_at_starts(&slots, true, Some(starts)).unwrap();
        sim.configure_human_participants(&slots).unwrap();
        assert_eq!([wizard(&sim, 0), wizard(&sim, 1)], existing);
        for &slot in &slots {
            let actor = &sim.entities()[usize::from(wizard(&sim, slot.into()))];
            let start = starts[usize::from(slot)];
            assert_eq!((actor.position.x, actor.position.y), (start.x, start.y));
            assert_eq!(sim.participant_flight(slot.into()).unwrap().0.position, actor.position);
            assert_eq!(actor.position.z, crate::FlightWorld::ground_height(sim.canonical_terrain(), start) + 256);
        }
    }

    #[test]
    #[ignore = "requires installed retail network roster packages"]
    fn retail_multiplayer_trapox_rings_and_zephulum_persistent_morph_execute() {
        use std::path::PathBuf;
        let root = std::env::var_os("MC2_MULTIPLAYER_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/installed/mc2/multiplayer")
            });
        let open = |map, level: &str| {
            let mut campaign = CampaignSession::open(
                root.join(level).join("rosters/4/package"),
                CampaignSelection::multiplayer(map).unwrap(),
            )
            .unwrap();
            campaign
                .simulation_mut()
                .configure_multiplayer_roster(4, FriendlyFireMode::Full, true)
                .unwrap();
            campaign
        };
        let mut trapox = open(53, "level.magic_carpet_2.trapox");
        let sim = trapox.simulation_mut();
        sim.consume_authored_group(0, 0, 1).unwrap();
        let rings: Vec<_> = sim
            .entities()
            .iter()
            .filter(|row| row.active && (row.class, row.model, row.action) == (10, 11, 11))
            .map(|row| {
                assert_eq!((row.max_life, row.life, row.subspell_index), (40, 21, 2051));
                row.index
            })
            .collect();
        assert_eq!(rings.len(), 4);
        sim.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            rings
                .iter()
                .all(|&slot| sim.entities()[usize::from(slot)].life < 21)
        );
        let mut zephulum = open(58, "level.magic_carpet_2.zephulum");
        let sim = zephulum.simulation_mut();
        let jar = &sim.entities()[24];
        assert_eq!((jar.class, jar.model, jar.action), (15, 4, 14));
        let position = jar.position;
        let owner = wizard(sim, 0);
        sim.set_entity_position(owner, position).unwrap();
        for _ in 0..4 {
            sim.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                sim.dispatch_events().iter().all(|event| !matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::Error { .. }
                )),
                "{:?}",
                sim.dispatch_events()
            );
            if sim.shared_spells().local_player().enabled_spell_holders[4] == 24 {
                break;
            }
        }
        assert_eq!(
            sim.shared_spells().local_player().enabled_spell_holders[4],
            24
        );
        assert_eq!(sim.entities()[24].action, 12);
        assert!(
            sim.world_objects()
                .spell_replacements()
                .iter()
                .any(|row| row.active && row.family == 4)
        );
    }

    #[test]
    fn retail_multiplayer_hud_and_web_follow_the_second_wizard() {
        use crate::level_definition::{FieldKind, TilePosition};
        use crate::native_world::{EntitySpecialRelation, source_target};
        use crate::world::fields::{Callback, status};

        let mut sim = open_mission_one();
        sim.configure_multiplayer_roster(2, FriendlyFireMode::Full, true)
            .unwrap();
        let primary = wizard(&sim, 0);
        let second = wizard(&sim, 1);
        let selection = CampaignSelection::ordinary(1).unwrap();
        let opponent = sim.day_hud_for(selection).unwrap().nyphur;
        assert_eq!(
            (opponent.player_slot, opponent.entity_index, opponent.is_ai),
            (1, second, false)
        );

        let mut position = sim.state.position;
        let web = {
            let live = &mut sim.session.state.live;
            let definition = sim_definition::adapter::mc2_field_definition(
                FieldKind::Web,
                TilePosition { x: 0, y: 0 },
            );
            let web = status::construct(&mut live.arena, &mut live.terrain, position, definition)
                .unwrap()
                .unwrap();
            live.arena.entities[usize::from(web)].set_source_word_96(second);
            web
        };
        sim.visit_field(0, web, primary, &mut position, Callback::Web)
            .unwrap();
        let live = &sim.session.state.live;
        let context = source_target::Context {
            spells: Some(&live.shared_spells),
            local_player_state: Some(&live.core.state),
            participant_flights: &live.core.participant_flights,
            ..Default::default()
        };
        assert_eq!(
            source_target::spider_immobilize_counter(&live.arena, context, second).unwrap(),
            1
        );
        assert_eq!(
            source_target::spider_immobilize_counter(&live.arena, context, primary).unwrap(),
            0
        );

        sim.session.state.live.arena.entities[usize::from(second)].special_relation =
            EntitySpecialRelation::PlayerState(0);
        assert!(sim.campaign_presentation_opponent(selection).is_err());
    }

    #[test]
    fn pvp_fireball_acquires_and_scores_against_another_human() {
        use super::super::fireball::autoaim_tests::spawn_player_fireball_with_offset;
        use crate::campaign::backend::source_scoreboard;

        let mut sim = open_mission_one();
        // A reset may already contain a second human wizard. Keep that body and
        // its owned entities when admitting the remaining participants.
        sim.seed_multiplayer_bodies(&[0, 1], true).unwrap();
        let existing_body = sim.core.players[1].entity_index;
        let slots = sim
            .configure_multiplayer_roster(4, FriendlyFireMode::Off, true)
            .unwrap();
        assert_eq!(wizard(&sim, 1), existing_body);
        assert_eq!(slots, [0, 1, 2, 3]);
        assert_eq!(
            slots
                .iter()
                .map(|&s| sim.participant_team_id(s.into()).unwrap())
                .collect::<Vec<_>>(),
            slots
        );
        assert_eq!(
            sim.coop_config().unwrap().friendly_fire,
            FriendlyFireMode::Full
        );
        let shooter = wizard(&sim, 0);
        let victim = wizard(&sim, 1);
        assert_ne!(shooter, victim);
        assert_eq!(
            sim.entities()[usize::from(shooter)].max_mana,
            sim.entities()[usize::from(victim)].max_mana
        );
        let base = Position {
            x: 20_000,
            y: 20_000,
            z: 0,
        };
        let own_castle = add_castle(&mut sim, shooter, base, 600);
        let rival_castle = add_castle(&mut sim, victim, Position { x: 24_096, ..base }, 350);
        assert_eq!(
            sim.source_arena()
                .castle_for_owner(shooter)
                .unwrap()
                .source_entity_index,
            own_castle
        );
        assert_eq!(
            sim.source_arena()
                .castle_for_owner(victim)
                .unwrap()
                .source_entity_index,
            rival_castle
        );
        assert_eq!(sim.source_arena().castle_at(own_castle).unwrap().mana, 600);
        assert_eq!(
            sim.source_arena().castle_at(rival_castle).unwrap().mana,
            350
        );

        for _ in 0..105 {
            sim.step_outer_turn(PlayerCommand::default(), 0);
        }
        for (castle, owner) in [(own_castle, shooter), (rival_castle, victim)] {
            let collector = sim.world_objects().castle_at(castle).unwrap().defender_slots[0];
            let balloon = sim.world_objects().castle_children().iter().find(|row| {
                row.active && row.source_entity_index == collector && (row.source_class, row.model) == (3, 3)
            }).expect("each wizard's castle raises its own mana balloon");
            assert_eq!(balloon.id_entity_index, owner);
        }
        let target = Position {
            x: 36_864,
            y: 36_864,
            z: 8_000,
        };
        sim.set_entity_position(victim, target).unwrap();
        sim.with_human(1, |sim| {
            let live = &mut sim.session.state.live;
            let actor = &mut live.arena.entities[usize::from(victim)];
            actor.set_life(1);
            live.shared_spells.sync_player_entity_from_authority(actor);
            live.player_life = 1;
        });
        let height = sim.entities()[usize::from(victim)].array_fov();
        let shot = spawn_player_fireball_with_offset(&mut sim, target, height, 0, 12, 0, 0, false)
            .expect("slot zero casts its equipped Fireball");
        let mut locked = false;
        for _ in 0..100 {
            locked |= sim.world_objects().fireball_projectiles().iter().any(|p| {
                p.active && p.source_entity_index == shot && p.target_source_entity_index == victim
            });
            sim.step_outer_turn(PlayerCommand::default(), 0);
            if sim.entities()[usize::from(victim)].action == 3 {
                break;
            }
        }
        assert!(locked, "the cast must acquire the opposing human");
        assert!(sim.entities()[usize::from(victim)].life < 0);
        assert_eq!(sim.entities()[usize::from(victim)].action, 3);
        let scores = source_scoreboard::observe(&sim, &source_scoreboard::source_names()).unwrap();
        assert_eq!(scores.players.len(), 4);
        assert_eq!(scores.players[0].kills8[1], 1);
        assert_eq!(scores.players[1].kills8[0], 0);
    }

    #[test]
    fn coop_mission1_ally_is_visible_in_presentations_labels_and_scoreboard() {
        let mut sim = open_mission_one();
        let slots = sim.configure_coop_roster(2, FriendlyFireMode::Off).unwrap();
        assert_eq!(slots, vec![0, 1]);
        let e0 = wizard(&sim, 0);
        let e1 = wizard(&sim, 1);

        // Viewing from slot 0: slot 0 is hidden (first-person), slot 1 is visible
        // with a real non-zero flying-carpet wizard sprite, height, and position.
        let presentations = sim.campaign_entity_presentations(0).unwrap();
        assert!(
            !presentations.iter().any(|row| row.entity_index == e0),
            "observer slot 0 must stay hidden from its own first-person view"
        );
        let ally_sprite = presentations
            .iter()
            .find(|row| row.entity_index == e1)
            .expect("co-op ally slot 1 must appear in 3D entity presentations");
        assert_ne!(ally_sprite.base_tmap, 0);
        assert_ne!(ally_sprite.selected_tmap, 0);
        assert_eq!(ally_sprite.render_mode, 17);
        assert_eq!(ally_sprite.logical_height, 200);
        assert_eq!(ally_sprite.control_flags & 0x21, 0);
        assert_eq!(ally_sprite.position, sim.entities()[usize::from(e1)].position);
        let label = ally_sprite
            .player_label
            .as_ref()
            .expect("co-op ally sprite carries sorcerer label");
        assert_eq!(label.player_color_index, 1);
        assert_eq!(label.life, sim.entities()[usize::from(e1)].life);
        assert!(sim.campaign_player_label(e1).unwrap().is_some());

        // Scoreboard includes both slot 0 and slot 1 even though Mission 1's
        // single-player runtime.player_count is 1.
        let scoreboard = crate::campaign::backend::source_scoreboard::observe(
            &sim,
            &crate::campaign::backend::source_scoreboard::source_names(),
        )
        .unwrap();
        assert_eq!(
            scoreboard
                .players
                .iter()
                .map(|row| row.source_slot)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );

        // Switching presentation view to slot 1 hides slot 1 and reveals slot 0
        // with a valid flying-carpet wizard sprite (not placeholder base_tmap=0).
        let mut peer_view = sim.clone();
        peer_view.switch_presentation_human(1).unwrap();
        let peer_presentations = peer_view.campaign_entity_presentations(0).unwrap();
        assert!(!peer_presentations.iter().any(|row| row.entity_index == e1));
        let lead_sprite = peer_presentations
            .iter()
            .find(|row| row.entity_index == e0)
            .expect("slot 0 must be visible when viewed from slot 1");
        assert_ne!(lead_sprite.base_tmap, 0);
        assert_ne!(lead_sprite.selected_tmap, 0);
        assert_eq!(lead_sprite.render_mode, 17);
        assert_eq!(lead_sprite.logical_height, 200);
        assert_eq!(lead_sprite.control_flags & 0x21, 0);
    }

    #[test]
    fn coop_mission1_ally_can_be_targeted_damaged_and_downed() {
        let mut sim = open_mission_one();
        let slots = sim.configure_coop_roster(2, FriendlyFireMode::Off).unwrap();
        assert_eq!(slots, vec![0, 1]);
        let e0 = wizard(&sim, 0);
        let e1 = wizard(&sim, 1);

        // Advance past opening spawn protection (100 passes).
        for _ in 0..105 {
            sim.step_outer_turn(PlayerCommand::default(), 0);
        }
        assert_eq!(
            sim.session.state.live.human_participants[1]
                .as_ref()
                .unwrap()
                .player_protection_ticks,
            0
        );

        // Verify enemy creature targeting & proximity prepass consider slot 1 even
        // when slot 0 is far away.
        let far_pos = Position {
            x: 4_096,
            y: 4_096,
            z: crate::FlightWorld::ground_height(
                sim.canonical_terrain(),
                Position {
                    x: 4_096,
                    y: 4_096,
                    z: 0,
                },
            )
            .wrapping_add(256),
        };
        let ally_xy = Position {
            x: 36_864,
            y: 36_864,
            z: 0,
        };
        let ally_pos = Position {
            z: crate::FlightWorld::ground_height(sim.canonical_terrain(), ally_xy)
                .wrapping_add(256),
            ..ally_xy
        };
        sim.session.state.live.core.state.position = far_pos;
        sim.set_entity_position(e0, far_pos).unwrap();
        sim.with_human(1, |s| {
            s.session.state.live.core.state.position = ally_pos;
            s.set_entity_position(e1, ally_pos).unwrap();
        });
        assert!(
            sim.bee_class3_targets()
                .iter()
                .any(|&(id, _, _)| id == e1),
            "co-op ally must be in creature class-3 target list"
        );
        assert!(
            sim.goat_player_targets()
                .iter()
                .any(|target| target.entity_index == e1),
            "co-op ally must be in goat target list"
        );

        // Spawn an Archer near slot 1 (far from slot 0) and confirm proximity
        // prepass wakes it (source_byte_39 = 16) and ArcherVisit feeds slot 1's
        // alert ticks and acquires slot 1.
        let archer_pos = Position {
            x: ally_pos.x.wrapping_add(512),
            y: ally_pos.y,
            z: crate::FlightWorld::ground_height(sim.canonical_terrain(), ally_pos),
        };
        let archer_slot = {
            let live = &mut sim.session.state.live;
            let slot = live
                .arena
                .allocate_source_slot_with_terrain(&mut live.terrain)
                .unwrap();
            let source = crate::native_world::ImportedCreature {
                source_entity_index: slot,
                entity_rng: 1,
                authored_index: 0,
                model: crate::native_world::creatures::archer::mc2::ARCHER_MODEL,
                action: crate::native_world::creatures::archer::ARCHER_ACTION_IDLE_VISUAL,
                minimum_speed: 0,
                maximum_speed: 20,
                actual_speed: 0,
                max_life: 500,
                life: 500,
                mana: 0,
                max_mana: 0,
                subspell_index: 0,
                dword_0x10: 0,
                pending_word_0x62: 0,
                word_0x26: 0,
                word_0x24: 0,
                byte_0x3b: 0,
                word_0x96_150: 0,
                byte_0x46_70: 0,
                particle_index: 285,
                source_byte_3e: 0,
                source_byte_39: 0,
                yaw: crate::heading_for_positions(archer_pos, ally_pos) as i16,
                pitch: 0,
                roll: 0,
                fov: 0,
                shift_rot_x: 100,
                shift_rot_y: 100,
                position: archer_pos,
                phase: 0,
                drawing_enabled: true,
                active: true,
            };
            live.arena.objects.authored_class5.push(source);
            live.arena.objects.authored_class5_archer.push(
                crate::native_world::creatures::archer::ArcherRuntime {
                    source_entity_index: slot,
                    entity_id: slot,
                    origin: crate::native_world::creatures::archer::ArcherOrigin::HouseSpawn(0),
                    slot_generation: live.arena.slot_generation(slot),
                    word_0x32: 0,
                    word_0x34: 0,
                    descriptor_index: 75,
                    byte_0x38: 1,
                    xtype: 3,
                    pending_damage: 0,
                    last_child_root_phase: 0,
                    control_flags: 0x0c,
                    xsubtype: 0,
                    stage: crate::native_world::creatures::archer::ArcherStageState {
                        index: 0,
                        mode: 2,
                        relation: 0,
                        parent: 0,
                        remaining: 0,
                        duration: 0,
                    },
                    proximity_delay: 0,
                },
            );
            slot
        };
        let mut frozen: [Vec<u16>; 29] = std::array::from_fn(|_| Vec::new());
        frozen[usize::from(crate::native_world::creatures::archer::mc2::ARCHER_MODEL)]
            .push(archer_slot);
        {
            let live = &mut sim.session.state.live;
            crate::native_world::creatures::archer::mc2::prepare_archer_source_pass(
                &mut live.arena,
                &mut live.core.runtime,
                &frozen,
            );
        }
        let woken = sim
            .world_objects()
            .authored_class5()
            .iter()
            .find(|row| row.source_entity_index == archer_slot)
            .unwrap();
        assert_eq!(
            woken.source_byte_39, 16,
            "guard archer near slot 1 must wake up even when slot 0 is far away"
        );
        // Step the guard archer: it must acquire slot 1 and enter attack action!
        sim.step_archer_source(archer_slot, &frozen, &[e0, e1])
            .unwrap();
        let attacked = sim
            .world_objects()
            .authored_class5()
            .iter()
            .find(|row| row.source_entity_index == archer_slot)
            .unwrap();
        assert_eq!(attacked.word_0x96_150, e1);
        assert_eq!(
            attacked.action,
            crate::native_world::creatures::archer::ARCHER_ACTION_ATTACK
        );

        // Also confirm a roaming Archer (action 33) receives slot 1's alert ticks
        // through ArcherVisit::step and acquires slot 1.
        {
            let live = &mut sim.session.state.live;
            let row = live
                .arena
                .objects
                .authored_class5
                .iter_mut()
                .find(|row| row.source_entity_index == archer_slot)
                .unwrap();
            row.action = crate::native_world::creatures::archer::ARCHER_ACTION;
            row.word_0x96_150 = 0;
            row.source_byte_3e = 0;
            crate::native_world::creatures::archer::mc2::set_player_alert_ticks(
                &mut live.arena,
                e1,
            );
        }
        sim.step_archer_source(archer_slot, &frozen, &[e0, e1])
            .unwrap();
        let roaming = sim
            .world_objects()
            .authored_class5()
            .iter()
            .find(|row| row.source_entity_index == archer_slot)
            .unwrap();
        assert_eq!(
            roaming.word_0x96_150, e1,
            "roaming archer must target alerted co-op ally slot 1"
        );
        assert_eq!(
            roaming.action,
            crate::native_world::creatures::archer::ARCHER_ACTION_ATTACK
        );

        // Remove the synthetic archer before stepping full outer turns.
        {
            let live = &mut sim.session.state.live;
            live.arena
                .objects
                .authored_class5
                .retain(|row| row.source_entity_index != archer_slot);
            live.arena
                .objects
                .authored_class5_archer
                .retain(|row| row.source_entity_index != archer_slot);
        }

        // Verify enemy contact damage reduces slot 1's life and lethal enemy damage
        // transitions slot 1 into downed/banished state (action 3, life < 0, hidden).
        let enemy = sim
            .entities()
            .iter()
            .find(|row| row.active && row.class == 5)
            .unwrap()
            .index;
        let life_before = sim.entities()[usize::from(e1)].life;
        {
            let live = &mut sim.session.state.live;
            let teams = live.core.coop_teams();
            let actors = area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                .with_coop_teams(teams);
            area_damage::contact(&mut live.arena, Some(actors), e1, 2_000, enemy).unwrap();
        }
        sim.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            sim.entities()[usize::from(e1)].life < life_before,
            "non-lethal enemy hit must drop co-op ally life"
        );

        // FriendlyFireMode::Off suppresses slot 0's fireball pulse against slot 1.
        let life_before_ff_off = sim.entities()[usize::from(e1)].life;
        let pulse_off = crate::native_world::economy::damage::Class10Model0Step {
            position: sim.entities()[usize::from(e1)].position,
            owner_entity_index: e0,
            payload: 1_500,
            first_impact: true,
            damage_pulse: true,
            live: true,
        };
        sim.apply_class10_model0_damage(pulse_off);
        sim.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            sim.entities()[usize::from(e1)].life >= life_before_ff_off,
            "FriendlyFireMode::Off must not let slot 0 hurt slot 1"
        );

        // Lethal enemy damage downs slot 1 (action 2 -> ground contact -> action 3).
        {
            let live = &mut sim.session.state.live;
            let teams = live.core.coop_teams();
            let actors = area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                .with_coop_teams(teams);
            area_damage::contact(&mut live.arena, Some(actors), e1, 20_000, enemy).unwrap();
        }
        for _ in 0..40 {
            sim.step_outer_turn(PlayerCommand::default(), 0);
            if sim.entities()[usize::from(e1)].action == 3 {
                break;
            }
        }
        let downed = &sim.entities()[usize::from(e1)];
        assert!(downed.life < 0, "lethal damage must leave ally life negative");
        assert_eq!(downed.action, 3, "downed ally must enter banished action 3");
        assert_ne!(
            downed.control_flags & 0x20,
            0,
            "downed ally must set hidden bit 0x20"
        );
        assert!(
            !sim.campaign_entity_presentations(0)
                .unwrap()
                .iter()
                .any(|row| row.entity_index == e1),
            "downed ally sprite must be hidden while banished"
        );

        // FriendlyFireMode::Full lets slot 0 damage and down slot 1.
        let mut sim_ff = open_mission_one();
        sim_ff.configure_coop_roster(2, FriendlyFireMode::Full).unwrap();
        let e0_ff = wizard(&sim_ff, 0);
        let e1_ff = wizard(&sim_ff, 1);
        for _ in 0..105 {
            sim_ff.step_outer_turn(PlayerCommand::default(), 0);
        }
        let life_before_ff = sim_ff.entities()[usize::from(e1_ff)].life;
        let pulse_full = crate::native_world::economy::damage::Class10Model0Step {
            position: sim_ff.entities()[usize::from(e1_ff)].position,
            owner_entity_index: e0_ff,
            payload: 15_000,
            first_impact: true,
            damage_pulse: true,
            live: true,
        };
        sim_ff.apply_class10_model0_damage(pulse_full);
        for _ in 0..40 {
            sim_ff.step_outer_turn(PlayerCommand::default(), 0);
            if sim_ff.entities()[usize::from(e1_ff)].action == 3 {
                break;
            }
        }
        assert!(sim_ff.entities()[usize::from(e1_ff)].life < life_before_ff);
        assert!(sim_ff.entities()[usize::from(e1_ff)].life < 0);
        assert_eq!(sim_ff.entities()[usize::from(e1_ff)].action, 3);
    }
}
