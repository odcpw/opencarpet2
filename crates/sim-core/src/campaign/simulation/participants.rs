//! Binds human slots to the campaign's existing player callbacks.

use crate::campaign::source_player_result::SourcePlayerResult;
use crate::campaign::state::ParticipantFlight;
use crate::native_world::{
    CampaignSpellState, HumanParticipantState, LevelExitSequence, Mc2LiveState, Mc2Simulation,
};
use crate::{LatchedCommand, PlayerCommand};
use sim_session::{CameraPose, PARTICIPANT_SLOT_COUNT};

impl Mc2Simulation {
    /// Admit human-controlled bodies already present in the initial source
    /// roster. Slot zero is the campaign participant. Other slots may be sparse.
    pub fn configure_human_participants(&mut self, slots: &[u8]) -> Result<(), String> {
        self.admit_human_participants(slots)?;
        if self.lockstep_tick.is_some() {
            self.session.rebase();
        }
        Ok(())
    }

    pub(super) fn admit_human_participants(&mut self, slots: &[u8]) -> Result<(), String> {
        let live = &mut self.session.state.live;
        if live.core.state.tick != 0 || live.lockstep_tick.is_some() {
            return Err("human participants must be configured at mission entry".into());
        }
        if slots == [live.core.runtime.local_player_slot] {
            return Ok(());
        }
        if live.core.runtime.local_player_slot != 0 || !slots.contains(&0) {
            return Err("campaign lockstep requires a primary human in slot zero".into());
        }
        let mut admitted = [false; PARTICIPANT_SLOT_COUNT];
        let mut bodies = std::collections::BTreeSet::new();
        for &slot in slots {
            let slot = usize::from(slot);
            let Some(player) = live
                .core
                .players
                .get(slot)
                .filter(|row| usize::from(row.slot) == slot)
            else {
                return Err(format!("human participant slot {slot} is out of range"));
            };
            let entity = player.entity_index;
            if admitted[slot] || !bodies.insert(entity) {
                return Err(format!(
                    "human participant slot {slot} duplicates wizard body {entity}"
                ));
            }
            if player.is_ai
                || !live
                    .arena
                    .entities
                    .get(usize::from(entity))
                    .is_some_and(|row| {
                        row.index == entity && row.active && (row.class, row.model) == (3, 0)
                    })
            {
                return Err(format!(
                    "human participant slot {slot} has no active human body at {entity}"
                ));
            }
            admitted[slot] = true;
        }
        for (slot, _) in admitted
            .into_iter()
            .enumerate()
            .skip(1)
            .filter(|&(_, active)| active)
        {
            let player = &live.core.players[slot];
            let entity = live.arena.entities[usize::from(player.entity_index)].clone();
            let mut context = live.core.context.clone();
            context.events.clear();
            context.tether = Default::default();
            context.speed_spell_holder = None;
            context.hand_selection_flash_ticks = [0; 2];
            context.spell_fire = Some(Default::default());
            if let Some(effects) = context.effects.as_mut() {
                effects.local_player_index = player.slot;
                effects.periodic_spell_effect = None;
            }
            let state = crate::FlightState {
                entity_index: entity.index,
                position: entity.position,
                yaw: entity.yaw,
                display_pitch: entity.pitch,
                roll_accumulator: entity.source_roll(),
                target_speed: entity.actual_speed,
                actual_speed: entity.actual_speed,
                entity_fov: entity.fov,
                entity_phase: entity.phase,
                player_color_index: player.player_color_index(),
                ..Default::default()
            };
            live.core.participant_flights[slot] =
                Some(Box::new(ParticipantFlight { state, context }));
            live.human_participants[slot] = Some(Box::new(HumanParticipantState {
                player_life: entity.life,
                player_pending_damage: i32::from_le_bytes(
                    entity.record[98..102].try_into().unwrap(),
                ),
                player_pending_attacker: u16::from_le_bytes(
                    entity.record[102..104].try_into().unwrap(),
                ),
                player_protection_ticks: 100,
                player_menu_state: 0,
                source_player_result: SourcePlayerResult::source_level_start(u16::from(
                    player.slot,
                )),
                level_exit: LevelExitSequence::default(),
                source_menu_admission: None,
                player_lifecycle_notifications: Default::default(),
                player_visibility:
                    crate::native_world::player_visibility::PlayerVisibility::from_reset(
                        &live.arena,
                        player,
                    ),
            }));
            live.shared_spells.admit_human_spells(player, &entity);
        }
        // User brightness can change flight's palette-speed gate on the
        // original single-player path. Lockstep starts from a shared palette.
        live.arena.fields.palette = Default::default();
        live.lockstep_tick = Some(0);
        Ok(())
    }

    pub(crate) fn human_slot_for_entity(&self, entity: u16) -> Option<usize> {
        let live = &self.session.state.live;
        if entity == live.core.state.entity_index {
            return Some(usize::from(live.core.runtime.local_player_slot));
        }
        live.core.participant_flights.iter().position(|row| {
            row.as_ref()
                .is_some_and(|row| row.state.entity_index == entity)
        })
    }

    pub(super) fn human_targets(&self) -> impl Iterator<Item = (usize, u16, crate::Position)> + '_ {
        (0..PARTICIPANT_SLOT_COUNT).filter_map(|slot| {
            let (flight, _) = self.participant_flight(slot)?;
            let actor = self.entities().get(usize::from(flight.entity_index))?;
            (actor.active
                && actor.class == 3
                && actor.model == 0
                && actor.life >= 0
                && !actor.drawing_disabled())
            .then_some((slot, actor.index, flight.position))
        })
    }

    pub(crate) fn participant_spell_view(&self, slot: usize) -> Option<CampaignSpellState> {
        let spells = self.shared_spells();
        spells.participant_spells.get(slot)?.as_ref()?;
        let mut projection = spells.clone();
        projection.swap_participant_spells(slot);
        if let Some(player) = spells
            .players
            .iter()
            .find(|row| usize::from(row.slot) == slot)
        {
            projection.local_player.clone_from(player);
        }
        let entity = self
            .entities()
            .get(usize::from(projection.player_entity.index))?;
        projection.player_entity.clone_from(entity);
        projection.player_mana = entity.mana;
        Some(projection)
    }

    pub(crate) fn participant_exit_and_menu(
        &self,
        slot: usize,
    ) -> (
        LevelExitSequence,
        Option<sim_session::SourceMenuAdmission>,
        bool,
    ) {
        if let Some(row) = self.human_participants.get(slot).and_then(Option::as_deref) {
            return (
                row.level_exit,
                row.source_menu_admission,
                row.source_player_result
                    .is_ordinary_banishment_for(slot as u16),
            );
        }
        (
            self.level_exit_sequence(),
            self.source_menu_admission(),
            self.ordinary_banishment_result(),
        )
    }

    pub(crate) fn participant_camera(&self, slot: usize) -> Option<CameraPose> {
        let live = &self.session.state.live;
        let (flight, _) = live.core.participant_flight(slot)?;
        if slot == usize::from(live.core.runtime.local_player_slot) {
            return Some(self.source_camera_pose());
        }
        let spells = live.shared_spells.participant_spells[slot].as_deref()?;
        Some(
            self.session.state.scratch.participant_cameras[slot].unwrap_or_else(|| {
                crate::render_camera::source_player_view(
                    flight,
                    spells.beyond_sight_auxiliary.next_entity,
                    spells.beyond_sight_auxiliary.entity_index2,
                    crate::native_world::day_color_phases(spells.local_player.turn).0,
                )
            }),
        )
    }

    /// Temporarily bind the captured player callback to a different human.
    /// Only participant rows move. The arena, RNG and ordered effects continue
    /// to have one owner, and the primary binding is restored on callback error.
    pub(crate) fn with_human<T>(&mut self, slot: usize, visit: impl FnOnce(&mut Self) -> T) -> T {
        let primary = self.enter_human(slot);
        let result = visit(self);
        self.leave_human(primary);
        result
    }

    pub(super) fn enter_human(&mut self, slot: usize) -> u8 {
        let primary = self.runtime.local_player_slot;
        if slot != usize::from(primary) {
            let live = &mut self.session.state.live;
            live.swap_human(slot);
            live.core.runtime.local_player_slot = slot as u8;
            // Cross-owner callbacks publish through the roster and raw arena.
            // Refresh the selected callback's compatibility views on entry.
            let spells = &mut live.shared_spells;
            if let Some(player) = spells
                .players
                .iter()
                .find(|row| usize::from(row.slot) == slot)
            {
                spells.local_player.clone_from(player);
                spells.spell_experience = player.runtime_spell_experience;
                spells.spell_levels = player.spell_unlocked_levels;
                spells.persistent_spell_experience = player.persistent_spell_experience;
            }
            let entity = &live.arena.entities[usize::from(live.core.state.entity_index)];
            spells.sync_player_entity_from_authority(entity);
            spells.caster.mana = entity.mana;
            spells.caster.control_flags = entity.control_flags;
            spells.player_mana = entity.mana;
            live.player_life = entity.life;
        }
        primary
    }

    pub(super) fn leave_human(&mut self, primary: u8) {
        let slot = self.runtime.local_player_slot;
        if slot != primary {
            self.session.state.live.swap_human(usize::from(slot));
            self.runtime.local_player_slot = primary;
        }
    }

    /// Switch a presentation-only simulation clone to observe another admitted human slot.
    pub fn switch_presentation_human(&mut self, slot: usize) -> Result<(), String> {
        if slot == usize::from(self.runtime.local_player_slot) {
            return Ok(());
        }
        // The primary flight lives inline. While viewing a guest it is
        // parked in that guest's row, never in participant_flights[0].
        if slot != 0 && self.participant_flight(slot).is_none() {
            return Err(format!("human participant slot {slot} is not admitted"));
        }
        if self.runtime.local_player_slot != 0 {
            self.leave_human(0);
            let scratch = &mut self.session.state.scratch;
            scratch.source_camera_pose = scratch.participant_cameras[0].take();
        }
        if slot != 0 {
            let camera = self.participant_camera(slot);
            self.enter_human(slot);
            let scratch = &mut self.session.state.scratch;
            scratch.participant_cameras[0] = scratch.source_camera_pose;
            scratch.source_camera_pose = camera;
        }
        Ok(())
    }

    /// Return the active menu state for an admitted human participant slot.
    pub fn participant_menu_state(&self, slot: usize) -> u8 {
        if slot == usize::from(self.runtime.local_player_slot) {
            return self.player_menu_state();
        }
        self.human_participants
            .get(slot)
            .and_then(Option::as_deref)
            .map_or_else(|| self.player_menu_state(), |row| row.player_menu_state)
    }

    /// Spawn wizard bodies for additional co-op human slots beyond slot 0.
    pub fn seed_coop_human_bodies(&mut self, slots: &[u8]) -> Result<(), String> {
        self.seed_multiplayer_bodies(slots, false)
    }

    pub(super) fn seed_multiplayer_bodies(
        &mut self,
        slots: &[u8],
        free_for_all: bool,
    ) -> Result<(), String> {
        use crate::campaign::spec::{CampaignSelection, MultiplayerLevel};

        let starts = CampaignSelection::multiplayer(self.mission.profile().internal_level)
            .map(|_| MultiplayerLevel::wizard_starts(self.mission.authored_features()))
            .transpose()?;
        self.seed_wizard_bodies_at_starts(slots, free_for_all, starts)
    }

    pub(super) fn seed_wizard_bodies_at_starts(
        &mut self,
        slots: &[u8],
        free_for_all: bool,
        mut starts: Option<[crate::Position; 8]>,
    ) -> Result<(), String> {
        use crate::FlightWorld;
        if let Some(positions) = &mut starts {
            for position in positions {
                position.z = self.canonical_terrain().ground_height(*position).saturating_add(256);
            }
        }
        let live = &mut self.session.state.live;
        if let Some(positions) = &starts {
            live.place_existing_network_wizard(live.core.state.entity_index, positions[0])?;
        }
        let mut roster_slots = Vec::new();
        for &slot in slots.iter().skip(1) {
            let slot_idx = usize::from(slot);
            if slot_idx >= live.core.players.len() {
                return Err(format!("co-op participant slot {slot} is out of bounds"));
            }
            let player = &live.core.players[slot_idx];
            if !player.is_ai
                && player.entity_index != 0
                && live
                    .arena
                    .entities
                    .get(usize::from(player.entity_index))
                    .is_some_and(|row| {
                        row.active
                            && (row.class, row.model) == (3, 0)
                            && row.special_relation
                                == crate::native_world::EntitySpecialRelation::PlayerState(slot)
                    })
            {
                if let Some(positions) = &starts {
                    live.place_existing_network_wizard(player.entity_index, positions[slot_idx])?;
                }
                continue;
            }
            let index = loop {
                let index = live
                    .arena
                    .allocate_source_slot_with_terrain(&mut live.terrain)
                    .ok_or_else(|| "could not allocate co-op wizard slot".to_owned())?;
                if live
                    .core
                    .players
                    .iter()
                    .all(|row| row.entity_index != index)
                {
                    break index;
                }
                roster_slots.push(index);
            };
            let mut actor = live.arena.entities[usize::from(live.core.state.entity_index)].clone();
            actor.index = index;
            actor.source_id = index;
            actor.record[0..2].copy_from_slice(&index.to_le_bytes());
            actor.record[30..32].copy_from_slice(&index.to_le_bytes());
            actor.special_relation = crate::native_world::EntitySpecialRelation::PlayerState(slot);
            actor.record[172..176].copy_from_slice(&(u32::from(slot) + 1).to_le_bytes());
            // Slot 0 carries first-person self-hide bit 0x01 and placeholder particle 44
            // (`base_tmap = 0`). Give additional co-op wizards a renderable flying-carpet
            // sprite matching their player color and clear bit 0 so peers can see them.
            actor.set_control_flags(actor.control_flags & !1);
            let wizard_particle =
                super::entity_presentation::wizard_particle_for_color(slot);
            actor.particle_parameter_index = Some(wizard_particle);
            actor.record[94..96].copy_from_slice(&(wizard_particle as i16).to_le_bytes());
            actor.set_map_links(0, 0);
            let position = if let Some(positions) = &starts {
                positions[slot_idx]
            } else {
                crate::Position {
                    x: live
                        .core
                        .state
                        .position
                        .x
                        .wrapping_add(u16::from(slot) * 256),
                    ..live.core.state.position
                }
            };
            actor.set_position(position);
            actor.set_yaw(i16::from(slot) * 128);
            if starts.is_none() && !free_for_all {
                actor.set_life(actor.max_life - i32::from(slot));
                let capacity = actor.max_mana.max(4_000);
                actor.set_max_mana(capacity);
                actor.set_mana(actor.mana.max(2_500 + i32::from(slot) * 20).min(capacity));
            }
            live.arena
                .objects
                .bind_wizard_mana_base(index, actor.max_mana);
            live.arena.entities[usize::from(index)] = actor.clone();
            crate::world::effects::sync_position(
                &mut live.arena,
                &mut live.terrain,
                index,
                position,
                true,
                false,
            )
            .map_err(|error| format!("could not place co-op wizard: {error}"))?;

            let mut player = live.core.players[slot_idx].clone();
            player.slot = slot;
            player.record[..2].copy_from_slice(&u16::from(slot).to_le_bytes());
            player.record[40] = slot;
            player.is_ai = false;
            player.entity_index = index;
            player.active_player_index = i16::from(slot);
            player.set_banishment_state(1);
            player.record[2] = 0;
            player.record[4..6].copy_from_slice(&index.to_le_bytes());
            player.record[6..8].copy_from_slice(&i16::from(slot).to_le_bytes());
            player.enabled_spell_holders.fill(0);
            player.spell_enabled_flags.fill(0);
            player.acquired_spell_flags.fill(0);
            player.left_spell_slot_raw = -1;
            player.right_spell_slot_raw = -1;
            player.record[268..320].fill(0);
            player.record[450..502].fill(0);
            player.record[554..558].fill(255);
            live.core.players[slot_idx] = player.clone();
            if live.shared_spells.players.len() <= slot_idx {
                let mut rows = live.shared_spells.players.to_vec();
                while rows.len() <= slot_idx {
                    let next = rows.len();
                    rows.push(live.core.players[next].clone());
                }
                live.shared_spells.players = rows.into_boxed_slice();
            }
            live.shared_spells.players[slot_idx] = player;
            if live.shared_spells.player_entities.len() <= slot_idx {
                let mut rows = live.shared_spells.player_entities.to_vec();
                while rows.len() <= slot_idx {
                    rows.push(live.arena.entities[0].clone());
                }
                live.shared_spells.player_entities = rows.into_boxed_slice();
            }
            live.shared_spells.player_entities[slot_idx] = actor;
        }
        for index in roster_slots {
            live.arena.objects.release_slot(index, None);
        }

        live.arena.objects.rebuild_source_owner_max_mana_projection();
        Ok(())
    }

    pub(super) fn human_spell_owner(&self, source_slot: u16) -> Option<usize> {
        self.lockstep_tick?;
        let row = self.entities().get(usize::from(source_slot))?;
        if !row.active
            || row.class != 15
            || crate::native_world::physical_spell_action(
                row.model,
                crate::native_world::PhysicalSpellActionRole::Active,
            ) != Some(row.action)
        {
            return None;
        }
        self.human_slot_for_entity(row.source_spell_parent_entity_index())
    }

    pub(super) fn latch_additional_humans(
        &mut self,
        commands: [Option<PlayerCommand>; PARTICIPANT_SLOT_COUNT],
    ) -> Result<[LatchedCommand; PARTICIPANT_SLOT_COUNT], (u16, String)> {
        let mut latched = [LatchedCommand::default(); PARTICIPANT_SLOT_COUNT];
        for (slot, command) in commands.into_iter().enumerate().skip(1) {
            if self.core.participant_flights[slot].is_none() {
                continue;
            }
            let command = command.unwrap_or_default();
            self.runtime.player_inputs[slot] = command;
            let (input, camera) = self.with_human(slot, |simulation| {
                let player = simulation.state.entity_index;
                if command.opcode == 0x0f {
                    simulation
                        .revive_player_at_castle()
                        .map_err(|err| (player, err.to_string()))?;
                }
                if command.opcode == 42 {
                    simulation.session.state.live.request_castle_stage_removal();
                }
                let live = &mut simulation.session.state.live;
                live.shared_spells.set_beyond_sight_player_input(
                    player,
                    command.argument_6,
                    command.argument_8,
                );
                let (phase, _) = live.shared_spells.step_day_hud_player_events();
                simulation.sync_day_hud_player_projection();
                simulation.sync_spell_fire_context();
                let core = &mut simulation.session.state.live.core;
                for remaining in &mut core.context.hand_selection_flash_ticks {
                    *remaining = remaining.saturating_sub(1);
                }
                let event_start = core.context.events.len();
                let input =
                    crate::latch_command_with_context(&mut core.state, command, &mut core.context);
                let events = core.context.events[event_start..].to_vec();
                simulation.commit_full_stop_speed(command);
                simulation.append_context_effects(events);
                simulation.reconcile_spell_menu_command(command)?;
                let auxiliary = simulation.shared_spells().beyond_sight_auxiliary();
                let camera = crate::render_camera::source_player_view(
                    &simulation.state,
                    auxiliary.next_entity,
                    auxiliary.entity_index2,
                    phase,
                );
                Ok((input, camera))
            })?;
            latched[slot] = input;
            self.session.state.scratch.participant_cameras[slot] = Some(camera);
        }
        Ok(latched)
    }
}

impl Mc2LiveState {
    fn place_existing_network_wizard(
        &mut self,
        entity: u16,
        start: crate::Position,
    ) -> Result<(), String> {
        let position = self.arena.entities[usize::from(entity)].position;
        if (position.x, position.y) == (start.x, start.y) {
            return Ok(());
        }
        crate::world::effects::sync_position(&mut self.arena, &mut self.terrain, entity, start, true, false)?;
        let actor = &mut self.arena.entities[usize::from(entity)];
        actor.set_position(start);
        self.shared_spells.sync_player_entity_from_authority(actor);
        if entity == self.core.state.entity_index {
            self.core.state.position = start;
        }
        Ok(())
    }

    pub(super) fn flight_castle_index(&self) -> u16 {
        if self.core.active_coop().is_some() {
            let actor = &self.arena.entities[usize::from(self.core.state.entity_index)];
            return self.allied_castles()
                .filter(|castle| Self::castle_overlaps_actor(castle, actor))
                .min_by_key(|castle| castle.source_entity_index)
                .map_or(0, |castle| castle.source_entity_index);
        }
        if self.lockstep_tick.is_none() {
            return self.arena.player_castle_entity_index();
        }
        self.arena
            .castle_for_owner(self.core.state.entity_index)
            .map_or(0, |castle| castle.source_entity_index)
    }

    pub(super) fn flight_castle_overlap(
        &self,
        actor: &crate::native_world::EntitySnapshot,
    ) -> bool {
        if self.lockstep_tick.is_none() {
            return self.arena.player_castle_shift_aabb_overlap(actor);
        }
        self.arena.castle_at(self.flight_castle_index())
            .is_some_and(|castle| Self::castle_overlaps_actor(castle, actor))
    }

    fn castle_overlaps_actor(
        castle: &crate::native_world::CastleState,
        actor: &crate::native_world::EntitySnapshot,
    ) -> bool {
        crate::native_world::model76_sub106c0_matches(
            castle.position,
            castle.shift_yaw,
            castle.shift_pitch,
            castle.shift_roll,
            castle.shift_fov,
            actor.position,
            actor.array_yaw(),
            actor.array_pitch(),
            actor.array_roll(),
            actor.array_fov(),
        )
    }

    fn swap_human(&mut self, slot: usize) {
        let flight = self.core.participant_flights[slot]
            .as_deref_mut()
            .expect("admitted human flight row");
        std::mem::swap(&mut self.core.state, &mut flight.state);
        std::mem::swap(&mut self.core.context, &mut flight.context);
        let row = self.human_participants[slot]
            .as_deref_mut()
            .expect("admitted human lifecycle row");
        std::mem::swap(&mut self.player_life, &mut row.player_life);
        std::mem::swap(
            &mut self.player_pending_damage,
            &mut row.player_pending_damage,
        );
        std::mem::swap(
            &mut self.player_pending_attacker,
            &mut row.player_pending_attacker,
        );
        std::mem::swap(
            &mut self.player_protection_ticks,
            &mut row.player_protection_ticks,
        );
        std::mem::swap(&mut self.player_menu_state, &mut row.player_menu_state);
        std::mem::swap(
            &mut self.source_player_result,
            &mut row.source_player_result,
        );
        std::mem::swap(&mut self.level_exit, &mut row.level_exit);
        std::mem::swap(
            &mut self.source_menu_admission,
            &mut row.source_menu_admission,
        );
        std::mem::swap(
            &mut self.player_lifecycle_notifications,
            &mut row.player_lifecycle_notifications,
        );
        std::mem::swap(&mut self.player_visibility, &mut row.player_visibility);
        self.shared_spells.swap_participant_spells(slot);
    }
}

#[cfg(test)]
impl Mc2Simulation {
    pub(super) fn seed_human_bodies(&mut self, slots: &[u8]) {
        self.seed_coop_human_bodies(slots)
            .expect("free source slot for the test wizard");
    }

    pub(crate) fn seed_lockstep_wizards(&mut self, slots: &[u8]) {
        self.seed_human_bodies(slots);
        self.configure_human_participants(slots).unwrap();
        for &slot in &slots[1..] {
            // Use genuine campaign holder allocation for each wizard. Keep
            // Fireball for every wizard, with Shield only on slot seven.
            let families: &[u8] = if slot == 7 { &[0, 6] } else { &[0] };
            self.with_human(usize::from(slot), |simulation| {
                simulation
                    .install_learned_spell_families(families, Some(0))
                    .unwrap();
            });
        }
        self.session.rebase();
    }

    pub(crate) fn perturb_remote_flight(&mut self, slot: usize) {
        let row = self.session.state.live.core.participant_flights[slot]
            .as_deref_mut()
            .unwrap();
        row.state.target_speed = row.state.target_speed.wrapping_add(1);
    }

    pub(crate) fn perturb_viewer_feedback(&mut self, slot: usize) {
        let state = &mut self.session.state;
        state.scratch.day_hud_player_panel_selector = 73;
        state.scratch.source_hud_tail_deferred = true;
        state.live.player_menu_state = 8;
        state.live.core.context.hand_selection_flash_ticks = [7, 3];
        state.live.core.runtime.apply_objective_input(true);
        state.scratch.participant_cameras[slot] = Some(CameraPose {
            x: 15,
            y: 284,
            z: 201,
            yaw: 35,
            pitch: 0,
            roll: 0,
        });
    }
}
