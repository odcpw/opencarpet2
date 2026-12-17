use super::award_source_spell_experience;
use crate::FlightEvent;
use crate::native_world::{
    GoatBehaviorConfig, GoatPlayerTarget, GoatStepEvent, Mc2DispatchEvent, Mc2Simulation,
    NativeWorldError, REMC2_SPEC_COMMIT, Result, source_target,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

impl Mc2Simulation {
    pub(super) fn visit_goat(
        &mut self,
        pass: u8,
        source_slot: u16,
        goat_players: &[GoatPlayerTarget],
        goat_begin_events: &mut BTreeMap<u16, Vec<GoatStepEvent>>,
    ) -> std::result::Result<(), String> {
        let mut events = goat_begin_events.remove(&source_slot).unwrap_or_default();
        let awards = {
            let live = &mut self.session.state.live;
            let result = live.goats.step_runtime_slot(
                source_slot,
                &mut live.terrain,
                goat_players,
                &mut live.arena,
                &live.core.runtime,
                &self.session.definition.presentation.particles,
            )?;
            events.extend(result.events);
            result.spell_awards
        };
        for (owner, family) in awards {
            award_source_spell_experience(&mut self.session.state.live, owner, family, 1);
        }
        self.apply_goat_economy_events(&events)?;
        self.append_new_economy_events(pass, source_slot);
        self.push_dispatch_effect(Mc2DispatchEvent::Goat {
            pass,
            source_slot,
            events: events.into_boxed_slice(),
        });
        Ok(())
    }

    /// Queue one source-authoritative Goat hit for the next outer turn.
    /// Damage is written into the Goat family's pending mailbox; the normal
    /// Level 2 source pass consumes it and owns life/death/economy effects.
    pub fn submit_goat_damage(
        &mut self,
        target_entity_index: u16,
        damage: i32,
        attacker_entity_index: u16,
    ) -> Result<()> {
        self.session
            .state
            .live
            .goats
            .inject_damage(
                target_entity_index,
                damage,
                attacker_entity_index.cast_signed(),
            )
            .map_err(NativeWorldError::new)
    }

    #[must_use]
    pub const fn goat_outer_tick(&self) -> u32 {
        self.session.state.live.goats.outer_tick()
    }

    #[must_use]
    pub(crate) const fn goat_behavior_config(&self) -> GoatBehaviorConfig {
        self.session.state.live.goats.behavior_config()
    }

    #[must_use]
    pub fn goat_hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(REMC2_SPEC_COMMIT.as_bytes());
        self.session.state.live.goats.hash_actor_state(&mut hasher);
        format!("{:x}", hasher.finalize())
    }

    pub(super) fn spawn_source_death_burst(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<Option<u16>, String> {
        let live = &mut self.session.state.live;
        let context = source_target::Context {
            spells: Some(&live.shared_spells),
            collision_shapes: self.session.definition.collision_shapes(),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let parent = source_target::read(&live.arena, context, source_slot)?
            .ok_or_else(|| format!("death burst source address {source_slot} is absent"))?;
        if parent.control_flags & 0x0010_0000 != 0 {
            return Ok(None);
        }
        crate::world::effects::spawn_death_burst(
            &mut live.arena,
            &mut live.terrain,
            &self.session.definition.presentation.particles,
            source_slot,
            parent.position,
            parent.source_id,
        )
    }

    /// Publish Goat sound preparation and apply the source `KillEntity_1C930`
    /// effects in callback order. Mana conversion allocates the model-39
    /// sphere before the extra-sphere request allocates the death burst. The
    /// live-arena cursor owns subsequent updates and reclaim.
    pub(in crate::native_world) fn apply_goat_economy_events(
        &mut self,
        events: &[GoatStepEvent],
    ) -> std::result::Result<(), String> {
        for event in events {
            match *event {
                GoatStepEvent::Bleat {
                    #[cfg(test)]
                    audio_site,
                    entity_index,
                    sound_id,
                    ..
                } if !self.session.replay_policy.legacy_goat_audio => {
                    // The Goat callback has already projected its current
                    // source row into the arena. Prepare in this slot visit
                    // before the pending sound slots drain.
                    self.push_flight_effect(FlightEvent::PrepareSound {
                        #[cfg(test)]
                        audio_site,
                        entity_index,
                        player_index: -1,
                        sound_id,
                    });
                }
                GoatStepEvent::ManaConverted { entity_index, mana } => {
                    if let Some((position, yaw, rng)) = self
                        .session
                        .state
                        .live
                        .goats
                        .goats()
                        .iter()
                        .find(|goat| goat.entity_index == entity_index)
                        .map(|goat| (goat.position, goat.yaw, goat.rng))
                    {
                        let live = &mut self.session.state.live;
                        let owner = live.arena.source_owner(entity_index);
                        live.arena.source_rng.insert(entity_index, rng);
                        crate::world::effects::spawn_death_mana_sphere(
                            &mut live.arena,
                            &mut live.terrain,
                            entity_index,
                            position,
                            yaw,
                            mana,
                            owner,
                        )?;
                        if !crate::world::effects::clear_replacement_mana_owner(
                            &mut live.arena,
                            entity_index,
                        )? {
                            live.arena.entities[usize::from(entity_index)]
                                .set_source_player_entity_index(0);
                        }
                        live.arena.source_owner.insert(entity_index, 0);
                    }
                }
                GoatStepEvent::ExtraManaSphereRequested { entity_index } => {
                    let newborn = self.spawn_source_death_burst(entity_index)?;
                    crate::world::effects::hide_birth_replacement(
                        &mut self.session.state.live.arena,
                        entity_index,
                        newborn,
                    )?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
