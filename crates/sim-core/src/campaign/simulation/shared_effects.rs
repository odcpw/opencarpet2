use super::{award_family_spell_experience, award_source_spell_experience};
use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::CanonicalRuntimeState;
use crate::native_world::{
    ArenaObjectKind, CampaignSpellState, Mc2Simulation, RivalWizardRoster,
    SourceAudioCallTag, area_damage, mark_source_audio_call, source_target,
};
use crate::{FlightEvent, Position};

#[cfg(test)]
use super::test_trace::CREATURE17_TRACE;

impl Mc2Simulation {
    pub(super) fn step_shared_effect_source(
        &mut self,
        source_slot: u16,
        retained: Option<ArenaObjectKind>,
        lists: &area_damage::EffectLists,
        player_slot: u16,
        player_position: Position,
    ) -> std::result::Result<(), String> {
        #[cfg(test)]
        let _source_trace = area_damage::trace_effect_source(source_slot);
        let particles = &self.session.definition.presentation.particles;
        let masks = self.session.definition.collision_masks.as_ref();
        let source_model = match retained {
            Some(ArenaObjectKind::AuthoredModel1 | ArenaObjectKind::DeathBurst) => 1,
            Some(ArenaObjectKind::AuthoredModel5WaterSplash) => 5,
            Some(ArenaObjectKind::AuthoredModel17) => 17,
            Some(ArenaObjectKind::AuthoredModel76) => 76,
            Some(_) => 0,
            None => self.session.state.live.arena.entities[usize::from(source_slot)].model,
        };
        let feedback = {
            let live = &mut self.session.state.live;
            if retained == Some(ArenaObjectKind::AuthoredModel76) {
                let target = live
                    .arena
                    .authored_model76()
                    .iter()
                    // Shrinking chains orbit their last centre. The target
                    // slot can already belong to an unrelated occupant.
                    .find(|s| s.source_entity_index == source_slot && matches!(s.state, 0 | 1))
                    .map_or(0, |s| s.target_entity_index);
                if target != 0 {
                    let context = source_target::Context {
                        spells: Some(&live.shared_spells),
                        collision_shapes: crate::native_world::ParticleCollisionShapes::from_source(particles),
                        map_type: Some(live.terrain.map_type()),
                        player: Some((player_slot, player_position, live.player_life)),
                        player_orientation: Some((
                            live.core.state.yaw,
                            live.core.state.roll_accumulator,
                        )),
                        ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                    };
                    let current = source_target::read(&live.arena, context, target)?
                        .ok_or_else(|| format!("Fire Spheres {source_slot} target {target} is outside the source arena"))?;
                    let (height, width) = current.aim_axes().ok_or_else(|| {
                        format!(
                            "Fire Spheres {source_slot} target {target} lacks current source axes (class={}, model={})",
                            current.class, current.model
                        )
                    })?;
                    if let Some(root) = live
                        .arena
                        .objects
                        .effect_sphere_roots_mut()
                        .iter_mut()
                        .find(|s| s.source_entity_index == source_slot)
                    {
                        root.target_position = current.position;
                        root.target_height_offset = height;
                        root.target_pitch = width;
                        root.target_control_flags = current.control_flags;
                        root.target_life = current.life;
                    }
                }
            }
            let teams = live.core.coop_teams();
            let mut actors = area_damage::ActorDomains::new(&mut live.goats, &mut live.ordinary)
                .with_coop_teams(teams)
                .with_collision_shapes(crate::native_world::ParticleCollisionShapes::from_source(particles))
                .with_map_type(live.terrain.map_type());
            let mut state = std::mem::take(&mut live.arena.effects);
            let mut apply = |arena: &mut SourceArena, pulse| {
                area_damage::apply_effect(
                    arena,
                    Some(actors.reborrow()),
                    Some((player_slot, player_position)),
                    masks,
                    lists,
                    pulse,
                )
            };
            let result = if retained == Some(ArenaObjectKind::AuthoredModel76) {
                crate::world::effects::visit_spheres(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    particles,
                    &mut apply,
                )
            } else if let Some(kind) = retained {
                crate::native_world::effects::visit(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    kind,
                    particles,
                    &mut state,
                    &mut apply,
                )
            } else {
                crate::world::effects::visit(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    particles,
                    &mut state,
                    &mut apply,
                )
            };
            state.retain_current_generations(&live.arena);
            live.arena.effects = state;
            result?
        };
        #[cfg(test)]
        CREATURE17_TRACE.with(|trace| {
            if let Some(trace) = trace.borrow_mut().as_mut() {
                trace
                    .meteor_children
                    .extend(feedback.meteor_children.iter().cloned());
            }
        });
        if let Some(position) = feedback.nearest_fire {
            let distance = crate::distance_3d_wrapped(player_position, position) as i32;
            let current = &mut self.session.state.live.core.state.ambient_loop_5_distance;
            *current = (*current).min(distance);
        }
        for sound_id in feedback.sounds {
            let (tag, _site) = match (source_model, sound_id) {
                (17, _) => (
                    SourceAudioCallTag::MeteorAction17FirstUpdate,
                    crate::MissionAudioSite::MeteorImpact,
                ),
                (76, _) => (
                    SourceAudioCallTag::FireSpheresAction83Collision,
                    crate::MissionAudioSite::FireSphereCollision,
                ),
                (_, 27) => (
                    SourceAudioCallTag::WaterSplashAction05FirstUpdate,
                    crate::MissionAudioSite::WaterSplashFirstUpdate,
                ),
                (1, _) => (
                    SourceAudioCallTag::AmbientFireAction01FirstEligibleSound,
                    crate::MissionAudioSite::AmbientFireStart,
                ),
                _ => (
                    SourceAudioCallTag::Class10Action00FirstEligibleSound,
                    crate::MissionAudioSite::FireballImpact,
                ),
            };
            mark_source_audio_call(tag);
            self.push_flight_effect(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: match (source_model, sound_id) {
                    (17, _) => crate::MissionAudioSite::MeteorImpact,
                    (76, _) => crate::MissionAudioSite::FireSphereCollision,
                    (_, 27) => crate::MissionAudioSite::WaterSplashFirstUpdate,
                    (1, _) => crate::MissionAudioSite::AmbientFireStart,
                    _ => crate::MissionAudioSite::FireballImpact,
                },
                entity_index: source_slot,
                player_index: -1,
                sound_id,
            });
        }
        for (owner, family, hits) in feedback.experience {
            award_source_spell_experience(
                &mut self.session.state.live,
                owner,
                family,
                i32::from(hits),
            );
        }
        Ok(())
    }

    /// sub_5DE30 follows the current A4 holder and fixed target address on
    /// every flight visit, including action2. The binding retains only the
    /// target, initial distance and tier; holder identity is not latched.
    pub(super) fn prepare_duel_tether(
        &mut self,
    ) -> std::result::Result<Option<crate::TetherTarget>, String> {
        let live = &mut self.session.state.live;
        live.core.context.tether = crate::TetherContext::default();
        let target_index = live.core.state.tether_target_index;
        if live.core.state.skip_flight_once || target_index == 0
            || live.core.coop_teams().is_some_and(|teams| {
                teams.allied_targets(&live.arena, live.core.state.entity_index, target_index)
            })
        {
            return Ok(None);
        }
        let context = source_target::Context {
            spells: Some(&live.shared_spells),
            collision_shapes: self.session.definition.collision_shapes(),
            map_type: Some(live.terrain.map_type()),
            player: Some((
                live.core.state.entity_index,
                live.core.state.position,
                live.player_life,
            )),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let Some(row) = source_target::status_parent(&live.arena, context, target_index)? else {
            return Ok(None);
        };
        let holder_index = live.shared_spells.local_player.enabled_spell_holders[14];
        let holder =
            source_target::status_parent(&live.arena, context, holder_index)?.map(|holder| {
                crate::SpellHolder {
                    entity_index: holder_index,
                    active_value: holder.active_value,
                }
            });
        live.core.state.tether_holder_index = holder_index;
        let rule = crate::spells::directional::duel::tether_rule(
            u8::try_from(live.core.state.tether_tier)
                .map_err(|_| "Duel tether has invalid source tier".to_owned())?,
        )
        .ok_or_else(|| "Duel tether has invalid source tier".to_owned())?;
        let admitted = holder.is_some_and(|holder| holder.active_value != 0)
            && row.life >= 0
            && crate::distance_3d_wrapped(live.core.state.position, row.position)
                < u32::from(rule.range);
        let life_regen = if admitted && rule.drains_life {
            if row.index == live.core.state.entity_index {
                live.shared_spells.player_life_regen as i16
            } else if let Some(dispatcher) = live
                .rival_wizards
                .get_in_arena(&live.arena, row.index)
            {
                dispatcher.common_upkeep(row.phase).life_regen
            } else {
                return Err(format!(
                    "Duel target {} has no authoritative player resource carrier",
                    row.index
                ));
            }
        } else {
            0
        };
        let target = crate::TetherTarget {
            entity_index: row.index,
            position: row.position,
            life: row.life,
            mana: row.mana,
            mana_regen: row.mana_regen,
            life_regen,
        };
        live.core.context.tether = crate::TetherContext {
            holder,
            target: Some(target),
        };
        Ok(Some(target))
    }

    pub(super) fn commit_duel_tether_target(&mut self, before: Option<crate::TetherTarget>) {
        let live = &mut self.session.state.live;
        commit_duel_tether_target(
            &mut live.arena,
            &mut live.shared_spells,
            &mut live.core,
            &mut live.rival_wizards,
            &mut live.player_life,
            before,
        )
    }

    pub(super) fn consume_directional_actor_mailbox(
        &mut self,
        pass: u8,
        actor_slot: u16,
    ) -> std::result::Result<
        crate::native_world::directional_spells::DirectionalMailboxOutcome,
        String,
    > {
        let outcome = {
            let live = &mut self.session.state.live;
            if let Some(teams) = live.core.coop_teams() {
                use crate::combat::actors::PlayerEffectLane;
                for lane in [PlayerEffectLane::Duel, PlayerEffectLane::StealMana] {
                    let actor = &live.arena.entities[usize::from(actor_slot)];
                    if actor.pending_player_effect(lane).is_some_and(|hit| {
                        teams.allied_targets(&live.arena, hit.attacker, actor_slot)
                    }) {
                        live.arena.entities[usize::from(actor_slot)].take_player_effect(lane);
                    }
                }
            }
            let castle_slots = live
                .arena
                .live_castles()
                .filter(|castle| {
                    castle.active
                        && live
                            .arena
                            .castle_for_owner(castle.owner_entity_index)
                            .is_some_and(|root| {
                                root.source_entity_index == castle.source_entity_index
                            })
                })
                .map(|castle| (castle.owner_entity_index, castle.source_entity_index))
                .collect::<Vec<_>>();
            let core = &mut live.core;
            let rival_roster = &mut live.rival_wizards;
            crate::native_world::directional_spells::consume_actor_mailbox_with_feedback(
                &mut live.shared_spells,
                &mut live.arena,
                &mut live.terrain,
                actor_slot,
                &castle_slots,
                |shared, arena, feedback| {
                    use crate::native_world::directional_spells::DirectionalFeedback;
                    let (owner, family) = match feedback {
                        DirectionalFeedback::Duel(binding) => {
                            let owner = binding.caster_entity_index;
                            if owner == core.state.entity_index {
                                crate::native_world::directional_spells::install_duel_tether_binding(
                                    &mut core.state,
                                    binding,
                                );
                            } else {
                                let caster =
                                    rival_roster.get_mut_in_arena(arena, owner).ok_or_else(|| {
                                        format!("Duel caster {owner} has no current source carrier")
                                    })?;
                                if !caster.install_duel_tether(binding) {
                                    return Err(format!(
                                        "Duel caster {owner} rejected its source tether"
                                    ));
                                }
                            }
                            (owner, 14)
                        }
                        DirectionalFeedback::Steal(owner) => (owner, 13),
                    };
                    award_family_spell_experience(
                        arena,
                        shared,
                        &mut core.players,
                        core.context.spell_fire.as_mut(),
                        owner,
                        family,
                        1,
                    );
                    Ok(())
                },
            )?
        };
        let live = &mut self.session.state.live;
        if let Some(consumption) = &outcome.steal_mana {
            for owner in [
                consumption.caster_entity_index,
                consumption.target_entity_index,
            ] {
                if let Some(row) = live.arena.entities.get(usize::from(owner))
                    && let Some(dispatcher) = live
                        .rival_wizards
                        .get_mut_in_arena(&live.arena, owner)
                {
                    dispatcher.sync_spell_target_resources(row);
                }
                if owner == live.core.state.entity_index
                    && let Some(row) = live.arena.entities.get(usize::from(owner))
                {
                    let mana = row.mana;
                    live.shared_spells.player_mana = mana;
                    live.shared_spells.caster.mana = mana;
                    live.shared_spells
                        .sync_typed_spell_parent_caches_from_player_entity();
                    if let Some(fire) = live.core.context.spell_fire.as_mut() {
                        fire.caster.mana = mana;
                    }
                }
            }
        }
        self.append_new_economy_events(pass, actor_slot);
        Ok(outcome)
    }
}

fn commit_duel_tether_target(
    arena: &mut SourceArena,
    spells: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
    rivals: &mut RivalWizardRoster,
    player_life: &mut i32,
    before: Option<crate::TetherTarget>,
) {
    let Some(target) = core.context.tether.target else {
        return;
    };
    if !before.is_some_and(|before| {
        before.entity_index == target.entity_index
            && (before.life != target.life || before.mana != target.mana)
    }) {
        return;
    }
    let Some(authority) = arena.entities.get_mut(usize::from(target.entity_index)) else {
        return;
    };
    authority.set_life(target.life);
    authority.set_mana(target.mana);
    let handle = crate::campaign::source_arena::SourceEntityHandle {
        source_slot: authority.index,
        generation: arena.objects.slot_generation(authority.index),
    };
    if let Some(dispatcher) = rivals.get_mut(handle) {
        dispatcher.sync_spell_target_resources(authority);
    }
    spells.sync_player_entity_from_authority(authority);
    if target.entity_index == core.state.entity_index {
        (*player_life) = target.life;
        spells.player_mana = target.mana;
        spells.caster.mana = target.mana;
        spells.sync_typed_spell_parent_caches_from_player_entity();
        if let Some(fire) = core.context.spell_fire.as_mut() {
            fire.caster.mana = target.mana;
        }
    }
}
