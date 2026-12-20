use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    EntitySnapshot, Mc2DispatchEvent, Mc2Simulation, NativeWorldError, Result, SourceAudioCallTag,
    countdown_switch, mark_source_audio_call, source_target,
};
use crate::Position;

mod controller;
mod players;

impl Mc2Simulation {
    pub(in crate::native_world) fn model0_overlap_matches<F>(
        &self,
        switch_position: Position,
        switch_half_width: i16,
        switch_half_depth: i16,
        expected_overlap: bool,
        mut entity_position: F,
    ) -> bool
    where
        F: FnMut(&EntitySnapshot) -> Position,
    {
        let live = &self.session.state.live;
        model0_overlap_matches(
            &live.arena,
            switch_position,
            switch_half_width,
            switch_half_depth,
            expected_overlap,
            entity_position,
        )
    }

    pub(in crate::native_world) fn model0_overlap_owner<F>(
        &self,
        switch_position: Position,
        switch_half_width: i16,
        switch_half_depth: i16,
        mut entity_position: F,
    ) -> Option<u16>
    where
        F: FnMut(&EntitySnapshot) -> Position,
    {
        let live = &self.session.state.live;
        model0_overlap_owner(
            &live.arena,
            switch_position,
            switch_half_width,
            switch_half_depth,
            entity_position,
        )
    }

    /// Evaluate one authored model-0/model-1 switch against the live model-0
    /// source list using remc2's strict XY comparator. The source scan is the
    /// live class-3/model-0 arena rebuilt by the source turn pre-pass; dead
    /// rows (`life < 0`) are not linked into that player list. Model 0 requires
    /// an overlap; model 1 requires a strict non-overlap. No Z value
    /// participates in this source callback.
    pub fn authored_switch_matches(&self, authored_index: u16) -> Result<bool> {
        let feature = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| feature.index == authored_index)
            .ok_or_else(|| {
                NativeWorldError::new(format!(
                    "Level 2 authored switch row {authored_index} is absent"
                ))
            })?;
        let expected_overlap = match feature.subtype {
            0 => true,
            1 => false,
            other => {
                return Err(NativeWorldError::new(format!(
                    "Level 2 authored switch row {authored_index} has unsupported model {other}"
                )));
            }
        };
        let switch_position = feature.world_position(0);
        let shape = countdown_switch::mc2::authored_shape(feature.subtype as u8, feature.word_10.cast_signed());
        Ok(self.model0_overlap_matches(
            switch_position,
            shape.half_width,
            shape.half_depth,
            expected_overlap,
            |entity| entity.position,
        ))
    }

    pub(super) fn step_activation_switch(
        &mut self,
        pass: u8,
        source_slot: u16,
        source_player_order: &[usize],
        frozen_player_slots: &[u16],
        frozen_creature_slots: &[Vec<u16>; 29],
    ) -> std::result::Result<(), String> {
        use countdown_switch::{
            ActivationObservations, ActivationRule, PlayerTransition, PublicationLifetime,
        };

        let live = &self.session.state.live;
        let controller = controller::Controller::resolve(&live.arena, source_slot)?;
        let coop = live.core.active_coop().is_some();
        let coop_slots = coop.then(|| {
            let living = self.human_targets().map(|(_, entity, _)| entity).collect::<Vec<_>>();
            frozen_player_slots.iter().copied()
                .filter(|entity| living.contains(entity))
                .collect::<Vec<_>>()
        });
        let players = players::SwitchPlayers {
            arena: &live.arena,
            local: &live.core.state,
            participants: &live.core.players,
            runtime: &live.core.runtime,
            current: source_target::Context {
                spells: Some(&live.shared_spells),
                local_player_state: Some(&live.core.state),
                collision_shapes: self.session.definition.collision_shapes(),
                map_type: Some(live.terrain.map_type()),
                ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
            },
        }
        .observe(
            &controller,
            coop_slots.as_deref().unwrap_or(frozen_player_slots),
            source_player_order,
            self.session.replay_policy.legacy_switch_occupancy,
            coop,
        )?;

        let mut arming_ticks = countdown_switch::DEFAULT_ABSENCE_ARMING_TICKS.cast_signed();
        let mut blocking_family_present = false;
        if controller.rule == ActivationRule::AbsenceCountdown {
            blocking_family_present = if self.mechanic_kind_for_source_slot(source_slot).is_some() {
                self.countdown_observed_creature_present(source_slot, frozen_creature_slots)?
            } else {
                countdown_switch::mc2::blocking_family_present(
                    controller.model,
                    &std::array::from_fn(|index| !frozen_creature_slots[index].is_empty()),
                )
                .unwrap_or(false)
            };
            if self.session.definition.semantic_level().is_some() {
                arming_ticks = self.countdown_arming_ticks_for_source_slot(source_slot)?;
            }
        }
        let observations = ActivationObservations {
            matching_human: players.matching_human.is_some()
                && !(coop && live.coop_exit_started()
                    && matches!(controller.rule, ActivationRule::Exit | ActivationRule::SecretEntry)),
            matching_participant: players.matching_participant,
            completion: players.completion,
            blocking_family_present,
            suppress_secret: live.arena.activation_settings.secret_entry_suppressed,
        };
        let live = &mut self.session.state.live;
        let step = controller.visit(&mut live.arena, &live.terrain, observations, arming_ticks);
        if let Some(sound) = controller.sound(step.sound, players.matching_human) {
            self.push_flight_effect(sound);
        }
        if let Some(transition) = step.transition {
            let live = &mut self.session.state.live;
            let player_slot = players
                .matching_human
                .expect("transition requires matching human");
            let portal_slot = match transition {
                PlayerTransition::OrdinaryExit => live.arena.class14_model3_handle,
                PlayerTransition::SecretEntry => live.arena.class14_model4_handle,
            };
            if coop {
                let route = live.level_exit.ordinary_exit_route;
                let slot = self.human_slot_for_entity(player_slot)
                    .expect("co-op exit overlap requires an admitted human");
                self.with_human(slot, |simulation| {
                    let exit = &mut simulation.session.state.live.level_exit;
                    exit.ordinary_exit_route = route;
                    exit.start(source_slot, portal_slot);
                });
            } else {
                live.level_exit.start(source_slot, portal_slot);
            }
            mark_source_audio_call(SourceAudioCallTag::ExitOverlapSwitch);
            self.push_dispatch_effect(Mc2DispatchEvent::LevelExitSequenceStarted {
                pass,
                trigger_entity_index: source_slot,
                portal_entity_index: portal_slot,
            });
            controller::transfer_player(
                &mut self.session.state.live.arena,
                transition,
                player_slot,
                portal_slot,
            );
        }
        if let Some(lifetime) = step.publication {
            if let Some(owner_color) = players.completed_objective_owner {
                let live = &mut self.session.state.live;
                live.objective_pause = 1;
                live.objective_done = true;
                live.core
                    .runtime
                    .mark_level2_objective_done_for(owner_color);
            }
            self.publish_authored_group(
                pass,
                source_slot,
                controller.group,
                lifetime == PublicationLifetime::Consume,
            )?;
        }
        controller.finish_publication(&mut self.session.state.live.arena, step);
        Ok(())
    }

    pub(in crate::native_world) fn step_authored_switch_producer(
        &mut self,
        pass: u8,
        source_slot: u16,
    ) -> bool {
        let players = self.refresh_spell_owner_candidates();
        let frozen_players = self
            .session
            .state
            .live
            .arena
            .entities
            .iter()
            .filter(|row| row.active && row.class == 3 && row.life >= 0)
            .map(|row| row.index)
            .collect::<Vec<_>>();
        let frozen_creatures = self.session.state.live.arena.rebuilt_class5_model_slots();
        match self.step_activation_switch(
            pass,
            source_slot,
            &players,
            &frozen_players,
            &frozen_creatures,
        ) {
            Ok(()) => true,
            Err(message) => {
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot,
                    message,
                });
                false
            }
        }
    }

    /// Run one authored model-32 objective switch. Pinned
    /// `AddSwitch0B_20_6F1C0` gates on `byte_0x46 < stageIndex`, scans only
    /// participating owners, marks the matching objective done, invokes the
    /// stage-tag group scan, and disables drawing exactly once.
    pub(in crate::native_world) fn step_authored_model32(
        &mut self,
        pass: u8,
        source_slot: u16,
    ) -> bool {
        let Some(source) = self
            .session
            .state
            .live
            .arena
            .authored_model32()
            .iter()
            .find(|source| source.active && source.source_entity_index == source_slot)
            .copied()
        else {
            return false;
        };
        if source.fired
            || source.objective_stage_index >= self.session.state.live.core.runtime.stage_index
        {
            return true;
        }
        let runtime = &self.session.state.live.core.runtime;
        let Some(completed_owner_slot) = crate::campaign::objectives::completed_switch_owner(
            &runtime.objectives,
            runtime.stage_index,
            source.objective_stage_index,
        )
        else {
            return true;
        };
        self.session
            .state
            .live
            .activation
            .model32
            .insert(source.authored_index);
        self.session.state.live.objective_pause = 1;
        self.session.state.live.objective_done = true;
        self.session
            .state
            .live
            .core
            .runtime
            .mark_level2_objective_done_for(completed_owner_slot);
        let consume_result = self.consume_authored_group(pass, source_slot, source.stage_tag);
        let Some(_fired_source) = self
            .session
            .state
            .live
            .arena
            .complete_authored_model32(source_slot)
        else {
            return true;
        };
        if let Err(error) = consume_result {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot,
                message: error,
            });
            return false;
        }
        true
    }
}

fn model0_overlap_matches<F>(
    arena: &SourceArena,
    switch_position: Position,
    switch_half_width: i16,
    switch_half_depth: i16,
    expected_overlap: bool,
    mut entity_position: F,
) -> bool
where
    F: FnMut(&EntitySnapshot) -> Position,
{
    arena.entities.iter().any(|entity| {
        entity.active
            && source_target::status_kind(arena, entity.index).is_none()
            && entity.class == 3
            && entity.model == 0
            && entity.life >= 0
            && (crate::combat::collision::source_entities_overlap_xy(
                switch_position,
                switch_half_width,
                switch_half_depth,
                entity_position(entity),
                i16::from_le_bytes(
                    entity.record_bytes()[88..90]
                        .try_into()
                        .expect("player render half-width extent"),
                ),
                i16::from_le_bytes(
                    entity.record_bytes()[90..92]
                        .try_into()
                        .expect("player render half-depth extent"),
                ),
            ) == expected_overlap)
    })
}

fn model0_overlap_owner<F>(
    arena: &SourceArena,
    switch_position: Position,
    switch_half_width: i16,
    switch_half_depth: i16,
    mut entity_position: F,
) -> Option<u16>
where
    F: FnMut(&EntitySnapshot) -> Position,
{
    arena
        .entities
        .iter()
        .find(|entity| {
            entity.active
                && entity.class == 3
                && entity.model == 0
                && entity.life >= 0
                && crate::combat::collision::source_entities_overlap_xy(
                    switch_position,
                    switch_half_width,
                    switch_half_depth,
                    entity_position(entity),
                    i16::from_le_bytes(
                        entity.record_bytes()[88..90]
                            .try_into()
                            .expect("player render half-width extent"),
                    ),
                    i16::from_le_bytes(
                        entity.record_bytes()[90..92]
                            .try_into()
                            .expect("player render half-depth extent"),
                    ),
                )
        })
        .map(|entity| entity.index)
}
