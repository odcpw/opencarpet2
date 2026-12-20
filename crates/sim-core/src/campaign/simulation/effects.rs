use super::{audio, world_dispatch};
use crate::FlightEvent;
use crate::campaign::journal::CampaignAudioCue;
use crate::native_world::{
    CastleState, Mc2DispatchEvent, Mc2Simulation, economy_event_source_slot,
    source_target,
};

impl Mc2Simulation {
    /// Borrow the one generation-bound production journal.
    #[must_use]
    pub(crate) fn effect_journal(&self) -> &crate::campaign::journal::EffectJournal {
        &self.session.state.live.core.effect_journal
    }

    pub(super) fn effect_journal_mut(&mut self) -> &mut crate::campaign::journal::EffectJournal {
        &mut self.session.state.live.core.effect_journal
    }

    /// Append to the canonical journal before updating the legacy Level 2
    /// event slice. The latter remains a compatibility projection until the
    /// generic CF-12 reader replaces it.
    pub(super) fn push_dispatch_effect(&mut self, event: Mc2DispatchEvent) {
        self.push_dispatch_effect_with_economy(event, None);
    }

    pub(super) fn push_dispatch_effect_with_economy(
        &mut self,
        event: Mc2DispatchEvent,
        economy: Option<crate::campaign::journal::EconomyEffect>,
    ) {
        self.flush_shared_effects();
        let turn = self.session.state.live.core.runtime.global_turn;
        let tick = self.state.tick;
        self.effect_journal_mut()
            .append_economy_dispatch(turn, event.clone(), tick, economy);
        Vec::push(&mut self.session.state.scratch.dispatch_events, event);
    }

    /// Record an authoritative flight/audio effect before retaining the old
    /// per-subsystem projection consumed by existing qualification tools.
    pub(super) fn push_flight_effect(&mut self, event: FlightEvent) {
        self.push_flight_effect_with_cue(event, None);
    }

    pub(super) fn push_flight_effect_with_cue(
        &mut self,
        event: FlightEvent,
        cue: Option<CampaignAudioCue>,
    ) {
        self.flush_shared_effects();
        let turn = self.session.state.live.core.runtime.global_turn;
        let audio = self.prepare_campaign_audio(event);
        self.effect_journal_mut()
            .append_prepared_flight_with_cue(turn, event, audio, cue);
        Vec::push(&mut self.session.state.live.shared_spells.events, event);
    }

    pub(super) fn campaign_audio_history(&self) -> audio::AudioHistory {
        audio::AudioHistory {
            legacy_economy: self.session.replay_policy.legacy_economy_audio,
            legacy_possession: self.session.replay_policy.legacy_possession_audio,
        }
    }

    pub(super) fn prepare_campaign_audio(
        &self,
        event: FlightEvent,
    ) -> Option<crate::PreparedEventSoundCommand> {
        let live = &self.session.state.live;
        let arena = &live.arena;
        // Resolve every live typed dynamic carrier (all 46 ArenaObjectKind
        // variants, retained hidden flyers, external actor families, and raw
        // rows) through the canonical source_target reader so no sound ever
        // reads a retired zeroed shadow at (0,0,0) and gets suppressed.
        let targets = source_target::Context {
            spells: Some(&live.shared_spells),
            map_type: Some(live.terrain.map_type()),
            player: Some((
                self.state.entity_index,
                self.state.position,
                live.player_life,
            )),
            player_orientation: Some((self.state.yaw, self.state.roll_accumulator)),
            collision_shapes: self.session.definition.collision_shapes(),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        audio::prepare(
            &self.state,
            arena,
            targets,
            event,
            self.campaign_audio_history(),
        )
    }

    pub(super) fn push_scene_change_effect(&mut self, scene: u8) {
        self.flush_shared_effects();
        let turn = self.session.state.live.core.runtime.global_turn;
        self.effect_journal_mut().append_scene_change(turn, scene);
    }

    pub(super) fn append_context_effects(&mut self, events: Vec<FlightEvent>) {
        if events.is_empty() {
            return;
        }
        self.flush_shared_effects();
        let turn = self.session.state.live.core.runtime.global_turn;
        for event in events {
            let audio = self.prepare_campaign_audio(event);
            self.effect_journal_mut()
                .append_prepared_flight(turn, event, audio);
        }
    }

    pub(super) fn flush_shared_effects(&mut self) {
        let effects = self
            .session
            .state
            .live
            .shared_spells
            .drain_pending_effects();
        let turn = self.session.state.live.core.runtime.global_turn;
        for (effect, cue) in effects {
            let audio = match &effect {
                crate::campaign::journal::CampaignEffect::Flight(event) => {
                    self.prepare_campaign_audio(*event)
                }
                _ => None,
            };
            let journal = self.effect_journal_mut();
            match effect {
                crate::campaign::journal::CampaignEffect::Dispatch(event) => {
                    journal.append_dispatch(turn, event);
                }
                crate::campaign::journal::CampaignEffect::SharedSpell(event) => {
                    journal.append_shared_spell(turn, event);
                }
                crate::campaign::journal::CampaignEffect::Flight(event) => {
                    journal.append_prepared_flight_with_cue(turn, event, audio, cue);
                }
                crate::campaign::journal::CampaignEffect::SceneChange { scene } => {
                    journal.append_scene_change(turn, scene);
                }
                crate::campaign::journal::CampaignEffect::ObjectivePresentation(actions) => {
                    journal.append_objective_presentation(turn, actions);
                }
            }
        }
    }

    /// Publish only economy events created since the last source-handler
    /// boundary. Direct economy API calls may populate the retained event
    /// history before an outer turn; the turn-start cursor deliberately
    /// excludes those stale entries from dispatcher output.
    pub(super) fn mark_last_economy_sound_published(&mut self) {
        if let Some(index) = self
            .session
            .state
            .live
            .arena
            .events()
            .len()
            .checked_sub(1)
        {
            self.session
                .state
                .scratch
                .economy_publication
                .mark_sound(index);
        }
    }

    pub(super) fn mark_economy_sounds_published_from(&mut self, start: usize) {
        let end = self.session.state.live.arena.events().len();
        self.session
            .state
            .scratch
            .economy_publication
            .mark_sounds(start..end);
    }

    pub(in crate::native_world) fn append_new_economy_events(
        &mut self,
        pass: u8,
        fallback_source_slot: u16,
    ) {
        self.append_new_economy_events_with_castle_source(pass, fallback_source_slot, None, None);
    }

    pub(super) fn append_new_economy_events_with_castle_source(
        &mut self,
        pass: u8,
        fallback_source_slot: u16,
        castle_source: Option<CastleState>,
        collector_source: Option<crate::native_world::CastleChild>,
    ) {
        let history = self.campaign_audio_history();
        let events = self.session.state.live.arena.events();
        let (start, pending) = self
            .session
            .state
            .scratch
            .economy_publication
            .pending(events);
        let next_cursor = events.len();
        for (offset, event) in pending.into_iter().enumerate() {
            let event_index = start + offset;
            let already_published = self
                .session
                .state
                .scratch
                .economy_publication
                .is_published(event_index);
            if let Some((flight, audio)) = audio::prepare_castle_sound(
                &self.state,
                &self.session.state.live.arena,
                event,
                castle_source,
                collector_source,
            ) {
                self.flush_shared_effects();
                let turn = self.session.state.live.core.runtime.global_turn;
                self.effect_journal_mut()
                    .append_prepared_flight(turn, flight, audio);
            }
            world_dispatch::apply_castle_progression(&mut self.session.state.live, event);
            if let Some(sound) = history.economy_sound(event, already_published) {
                self.push_flight_effect(sound);
            }
            let source_slot = economy_event_source_slot(event, fallback_source_slot);
            let economy =
                world_dispatch::capture_economy_effect(self.source_arena(), self.players(), event);
            self.push_dispatch_effect_with_economy(
                Mc2DispatchEvent::Economy {
                    pass,
                    source_slot,
                    event,
                },
                economy,
            );
        }
        self.session
            .state
            .scratch
            .economy_publication
            .finish(next_cursor);
    }
}
