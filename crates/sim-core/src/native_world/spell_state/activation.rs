//! Campaign spell activation and event access.
use crate::native_world::*;

#[derive(Clone, Copy)]
pub(in crate::native_world) enum ProjectileLaunch {
    MeteorOrDisaster,
    Field,
    CaveIn,
}

impl CampaignSpellState {
    /// Execute remc2's shared `sub_5F660` activation primitive for the
    /// qualified Level 2 Fireball holder (model 0) or Possession holder
    /// (model 1). Projectile factories remain owned by their existing Level 1
    /// mission implementation; this seam proves the exact mana/gate,
    /// direction, timer, pointer, and audio-event transition on the Level 2
    /// reset data.
    pub fn activate_fireball(&mut self, direction_mask: u16, help_enabled: bool) -> bool {
        self.events.clear();
        let event_start = self.events.len();
        let activated = activate_spell(
            &mut self.caster,
            Some(&mut self.fireball),
            direction_mask,
            help_enabled,
            &mut self.events,
        );
        self.capture_activation_effects(event_start);
        self.player_mana = self.caster.mana;
        activated
    }

    pub fn activate_possession(&mut self, direction_mask: u16, help_enabled: bool) -> bool {
        self.events.clear();
        let event_start = self.events.len();
        let activated = activate_spell(
            &mut self.caster,
            Some(&mut self.possession),
            direction_mask,
            help_enabled,
            &mut self.events,
        );
        self.capture_activation_effects(event_start);
        self.player_mana = self.caster.mana;
        activated
    }

    pub fn activate_speed(&mut self, direction_mask: u16, help_enabled: bool) -> bool {
        self.events.clear();
        let event_start = self.events.len();
        let activated = activate_spell(
            &mut self.caster,
            Some(&mut self.speed),
            direction_mask,
            help_enabled,
            &mut self.events,
        );
        self.capture_activation_effects(event_start);
        self.player_mana = self.caster.mana;
        activated
    }

    #[must_use]
    pub fn fireball_holder(&self) -> SpellActivationHolder {
        self.fireball
    }

    #[must_use]
    pub fn possession_holder(&self) -> SpellActivationHolder {
        self.possession
    }

    #[must_use]
    pub fn speed_holder(&self) -> SpellActivationHolder {
        self.speed
    }

    #[must_use]
    pub fn activation_events(&self) -> &[FlightEvent] {
        &self.events
    }

    #[must_use]
    pub const fn speed_pickup_state(&self) -> SpeedPickupState {
        self.speed_pickup_state
    }

    #[must_use]
    pub fn pickup_events(&self) -> &[SpellEvent] {
        &self.pickup_events
    }

    pub(in crate::native_world) fn drain_pending_effects(
        &mut self,
    ) -> impl Iterator<Item = (
        crate::campaign::journal::CampaignEffect,
        Option<crate::campaign::journal::CampaignAudioCue>,
    )> + use<> {
        let mut cues = std::mem::take(&mut self.pending_audio_cues);
        std::mem::take(&mut self.pending_effects)
            .into_iter()
            .enumerate()
            .map(move |(index, effect)| (effect, cues.remove(&index)))
    }

    pub(crate) fn emit_spell_audio(
        &mut self,
        event: FlightEvent,
        role: sim_definition::CampaignSpellAudioRole,
    ) {
        self.pending_audio_cues.insert(
            self.pending_effects.len(),
            crate::campaign::journal::CampaignAudioCue::Spell(role),
        );
        self.emit_flight_effect(event);
    }

    pub(in crate::native_world) fn emit_projectile_delivery_launch(
        &mut self,
        parent: u16,
        launch: ProjectileLaunch,
    ) {
        mark_source_audio_call(SourceAudioCallTag::ProjectileDeliveryLaunch);
        let event = FlightEvent::PrepareSound {
            #[cfg(test)]
            audio_site: match launch {
                ProjectileLaunch::CaveIn => crate::MissionAudioSite::CaveInLaunch,
                ProjectileLaunch::MeteorOrDisaster | ProjectileLaunch::Field => crate::MissionAudioSite::MeteorLaunch,
            },
            entity_index: parent,
            player_index: -1,
            sound_id: 15,
        };
        if matches!(launch, ProjectileLaunch::MeteorOrDisaster) {
            self.emit_spell_audio(event, sim_definition::CampaignSpellAudioRole::ProjectileDeliveryLaunch);
        } else {
            self.emit_flight_effect(event);
        }
    }

    pub(in crate::native_world) fn emit_flight_effect(&mut self, event: FlightEvent) {
        self.pending_effects
            .push(crate::campaign::journal::CampaignEffect::Flight(event));
        Vec::push(&mut self.events, event);
    }

    pub(in crate::native_world) fn emit_shared_spell_effect(&mut self, event: SpellEvent) {
        self.pending_effects
            .push(crate::campaign::journal::CampaignEffect::SharedSpell(event));
        Vec::push(&mut self.pickup_events, event);
    }

    pub(in crate::native_world) fn capture_activation_effects(&mut self, event_start: usize) {
        self.pending_effects.extend(
            self.events[event_start..]
                .iter()
                .copied()
                .map(crate::campaign::journal::CampaignEffect::Flight),
        );
    }

    #[must_use]
    pub fn spell_experience(&self) -> &[i32; PLAYER_SPELL_COUNT] {
        &self.spell_experience
    }

    #[must_use]
    pub fn spell_levels(&self) -> &[i8; PLAYER_SPELL_COUNT] {
        &self.spell_levels
    }
}
