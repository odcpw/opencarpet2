//! Opening mission spell collection, progression, and holder updates.

use crate::campaign::mc2_rules::exit::EXIT_ACCELERATION_SOUND;
use crate::campaign::mc2_rules::pickups::{
    ABILITY_IMPROVED_NAME_SELECTOR_BASE, ABILITY_IMPROVED_NOTIFICATION_STATE,
    ABILITY_IMPROVED_NOTIFICATION_TIMER, ABILITY_IMPROVED_SOUND,
    ABILITY_IMPROVED_TEMPLATE_SELECTOR, SPELL_FAMILY_COUNT, SPELL_HOLDER_ACTIONS,
    SPELL_PICKUP_CLASS, SPELL_RESPAWNING_PICKUP_ACTIONS, SPELL_WORLD_PICKUP_ACTIONS,
};
use crate::campaign::source_record::SOURCE_DISABLED_FLAG;
use crate::combat::collision::source_entities_overlap;
use crate::ground_creature_motion::relax_to_terrain;
use crate::{
    FlightContext, FlightEvent, FlightState, FlightWorld, Position, SourceAudioCallTag,
    SpellActivationHolder, SpellFireSource, SpellHolder, mark_source_audio_call,
};

use super::Level1MissionState;
use super::events::Level1MissionEvent;
use super::source_pool::{SourceOccupant, bind_dynamic_source_record};
use super::source_views::source_view;
use crate::spell_activation::{SpeedSpellStepInput, step_speed_spell, step_speed_trail};
use crate::spells::castle::source::{
    CASTLE_HOLDER_ACTIVATION_TICKS, CASTLE_INITIAL_MANA_COST, CASTLE_SPELL_FAMILY,
    CASTLE_TIER_THRESHOLDS_SINGLE_PLAYER, CastleCastHand,
};
use crate::spells::fireball::{
    FIREBALL_HOLDER_ACTIVATION_TICKS, FIREBALL_SPELL_FAMILY, FIREBALL_TIER_THRESHOLDS_SINGLE_PLAYER,
};
use crate::spells::possession::{
    POSSESSED_BUILDING_BASE_TMAP, POSSESSED_BUILDING_LOGICAL_HEIGHT,
    POSSESSED_BUILDING_RENDER_INDEX, POSSESSED_BUILDING_RENDER_MODE,
    POSSESSION_HOLDER_ACTIVATION_TICKS, POSSESSION_MANA_COST, POSSESSION_SOUND,
    POSSESSION_SPELL_FAMILY, POSSESSION_TIER_THRESHOLDS_SINGLE_PLAYER,
};
use crate::spells::speed::{
    SPEED_PICKUP_SOUND, SPEED_SPELL_ACTIVATION_TICKS, SPEED_SPELL_FAMILY, SPEED_SPELL_MANA_COST,
    SPEED_TIER_THRESHOLDS_SINGLE_PLAYER, SPEED_TRAIL_ACTION, SPEED_TRAIL_CLASS, SPEED_TRAIL_LIFE,
    SPEED_TRAIL_MODEL, speed_spell_profile,
};
use crate::{
    campaign::source_record::{SourceEntityAuthority, SourceEntityView},
    level1_mission::actors::{
        Level1Actor, Level1ActorKind, Level1PossessedBuilding, Level1SpeedTrail,
        is_collected_castle_holder, select_collected_spell_hand,
    },
};

impl Level1MissionState {
    #[must_use]
    pub fn spell_jar_reward_experience_order(&self) -> &[(u8, i32)] {
        &self.spell_jar_reward_experience_order
    }

    /// Set source class-15 `word_0x4A` for one world pickup.
    ///
    /// Zero is the ordinary empty-hand rule, two forces left, and every other
    /// nonzero value forces right. The value is consumed on acquisition.
    pub fn set_spell_pickup_hand_override(&mut self, source_slot: u16, value: u8) {
        if value == 0 {
            self.spell_pickup_hand_overrides.remove(&source_slot);
        } else {
            self.spell_pickup_hand_overrides.insert(source_slot, value);
        }
    }

    #[must_use]
    pub fn castle_holder_active_value(&self) -> i16 {
        self.actors
            .iter()
            .find(|actor| is_collected_castle_holder(actor))
            .map_or(0, |actor| {
                i16::try_from(actor.state_value).expect("Castle holder active value fits i16")
            })
    }

    pub fn set_castle_holder_active_value(&mut self, value: i16) {
        if let Some(holder) = self
            .actors
            .iter_mut()
            .find(|actor| is_collected_castle_holder(actor))
        {
            holder.state_value = i32::from(value);
        }
    }

    #[must_use]
    pub fn speed_holder_active_value(&self) -> i16 {
        self.actors
            .iter()
            .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar && actor.collected)
            .map_or(0, |actor| {
                i16::try_from(actor.state_value).expect("Speed holder active value fits i16")
            })
    }

    pub fn capture_spell_holder_active_values(&mut self, context: &FlightContext) {
        let Some(fire) = context.spell_fire.as_ref() else {
            return;
        };
        self.player_spell_holder_registry = fire.enabled_holder_indices;
        if let Some(castle_holder) = self
            .actors
            .iter()
            .find(|actor| is_collected_castle_holder(actor))
            && let Some(holder) = fire
                .holders
                .iter()
                .find(|holder| holder.entity_index == castle_holder.source_entity_index)
            && i32::from(holder.active_value) != castle_holder.state_value
            && let Some(source) = context.events.iter().find_map(|event| match event {
                FlightEvent::RequestSpellActivation {
                    source,
                    holder_entity_index,
                    ..
                } if *holder_entity_index == castle_holder.source_entity_index => Some(*source),
                _ => None,
            })
        {
            self.pending_castle_cast_hand = Some(match source {
                SpellFireSource::Right => CastleCastHand::Right,
                SpellFireSource::Left | SpellFireSource::Selected => CastleCastHand::Left,
            });
        }
        for actor in self.actors.iter_mut().filter(|actor| actor.collected) {
            if let Some(holder) = fire
                .holders
                .iter()
                .find(|holder| holder.entity_index == actor.source_entity_index)
            {
                if actor.kind == Level1ActorKind::SpeedSpellJar {
                    if actor.state_value <= 0 && holder.active_value > 0 {
                        self.active_speed_profile = Some(speed_spell_profile(holder.level_gate));
                    } else if holder.active_value <= 0 {
                        self.active_speed_profile = None;
                    }
                }
                actor.state_value = i32::from(holder.active_value);
            }
        }
    }

    pub(super) fn award_spell_experience(&mut self, family: u8, amount: i32) -> Option<u8> {
        if amount <= 0 {
            return None;
        }
        let (enabled, source_family) = match family {
            FIREBALL_SPELL_FAMILY => (self.has_fireball, 0),
            POSSESSION_SPELL_FAMILY => (self.has_possession, 1),
            CASTLE_SPELL_FAMILY => (self.has_castle_spell, 16),
            SPEED_SPELL_FAMILY => (self.has_speed_spell, 3),
            _ => return None,
        };
        let (experience, tier, thresholds) = match family {
            FIREBALL_SPELL_FAMILY => (
                &mut self.fireball_experience,
                &mut self.fireball_tier,
                &FIREBALL_TIER_THRESHOLDS_SINGLE_PLAYER,
            ),
            POSSESSION_SPELL_FAMILY => (
                &mut self.possession_experience,
                &mut self.possession_tier,
                &POSSESSION_TIER_THRESHOLDS_SINGLE_PLAYER,
            ),
            CASTLE_SPELL_FAMILY => (
                &mut self.castle_experience,
                &mut self.castle_tier,
                &CASTLE_TIER_THRESHOLDS_SINGLE_PLAYER,
            ),
            SPEED_SPELL_FAMILY => (
                &mut self.speed_experience,
                &mut self.speed_tier,
                &SPEED_TIER_THRESHOLDS_SINGLE_PLAYER,
            ),
            _ => unreachable!("supported Level 1 family selected above"),
        };
        let previous_tier = *tier;
        *experience = experience.saturating_add(amount);
        *tier = thresholds
            .iter()
            .rposition(|threshold| *experience >= *threshold)
            .unwrap_or(0) as i8;
        (enabled && *tier != previous_tier).then_some(source_family)
    }

    pub(super) fn emit_ability_improved(&mut self, source_family: u8, player_position: Position) {
        let ability_name_selector =
            ABILITY_IMPROVED_NAME_SELECTOR_BASE.wrapping_add(u16::from(source_family));
        // `SetCurrentNotificationMessage` overwrites the local player's one
        // notification slot. Repeated tier crossings therefore leave the
        // final source-family name authoritative while their sound-61
        // preparations remain available to the keyed audio pool.
        self.player_notification_active = true;
        self.player_notification_id = ability_name_selector;
        self.player_notification_state = ABILITY_IMPROVED_NOTIFICATION_STATE;
        self.player_notification_timer = ABILITY_IMPROVED_NOTIFICATION_TIMER;
        mark_source_audio_call(SourceAudioCallTag::AbilityImprovedTier);
        self.events.push(Level1MissionEvent::AbilityImproved {
            source_family,
            notification_template_selector: ABILITY_IMPROVED_TEMPLATE_SELECTOR,
            ability_name_selector,
            notification_state: ABILITY_IMPROVED_NOTIFICATION_STATE,
            notification_timer: ABILITY_IMPROVED_NOTIFICATION_TIMER,
        });
        self.events.push(Level1MissionEvent::MissionSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::AbilityImproved,
            sound_id: ABILITY_IMPROVED_SOUND,
            source_entity_index: 0,
            position: player_position,
            random_state: self.global_rng,
        });
    }

    /// Project collected mission-owned spell jars into the live player spell
    /// registry without changing the immutable reset-conformance context.
    pub fn sync_collected_spell_holders(&self, context: &mut FlightContext) {
        let Some(fire) = context.spell_fire.as_mut() else {
            return;
        };
        fire.caster.mana = self.player_mana;
        fire.spell_experience[usize::from(FIREBALL_SPELL_FAMILY)] = self.fireball_experience;
        fire.spell_levels[usize::from(FIREBALL_SPELL_FAMILY)] = self.fireball_tier;
        fire.spell_experience[usize::from(POSSESSION_SPELL_FAMILY)] = self.possession_experience;
        fire.spell_levels[usize::from(POSSESSION_SPELL_FAMILY)] = self.possession_tier;
        fire.spell_experience[usize::from(CASTLE_SPELL_FAMILY)] = self.castle_experience;
        fire.spell_levels[usize::from(CASTLE_SPELL_FAMILY)] = self.castle_tier;
        fire.spell_experience[usize::from(SPEED_SPELL_FAMILY)] = self.speed_experience;
        fire.spell_levels[usize::from(SPEED_SPELL_FAMILY)] = self.speed_tier;
        let mut ordered_holder_slots = self.spell_acquisition_order.clone();
        for source_slot in self
            .actors
            .iter()
            .filter(|actor| {
                actor.active
                    && actor.collected
                    && actor.class == SPELL_PICKUP_CLASS
                    && usize::from(actor.model) < SPELL_FAMILY_COUNT
                    && actor.source_entity_index != 0
            })
            .map(|actor| actor.source_entity_index)
        {
            if !ordered_holder_slots.contains(&source_slot) {
                ordered_holder_slots.push(source_slot);
            }
        }
        for holder_index in ordered_holder_slots {
            let Some(actor) = self.actors.iter().find(|actor| {
                actor.source_entity_index == holder_index
                    && actor.active
                    && actor.collected
                    && actor.class == SPELL_PICKUP_CLASS
                    && usize::from(actor.model) < SPELL_FAMILY_COUNT
            }) else {
                continue;
            };
            let family = actor.model;
            let (activation_value, mana_cost) = match family {
                FIREBALL_SPELL_FAMILY => {
                    (FIREBALL_HOLDER_ACTIVATION_TICKS, self.fireball_mana_cost)
                }
                POSSESSION_SPELL_FAMILY => (
                    POSSESSION_HOLDER_ACTIVATION_TICKS.cast_unsigned(),
                    POSSESSION_MANA_COST,
                ),
                CASTLE_SPELL_FAMILY => (
                    CASTLE_HOLDER_ACTIVATION_TICKS.cast_unsigned(),
                    CASTLE_INITIAL_MANA_COST,
                ),
                SPEED_SPELL_FAMILY => (SPEED_SPELL_ACTIVATION_TICKS, SPEED_SPELL_MANA_COST),
                _ => continue,
            };
            let existing = fire
                .holders
                .iter()
                .position(|holder| holder.entity_index == holder_index);
            if let Some(index) = existing {
                let holder = &mut fire.holders[index];
                holder.active_value =
                    i16::try_from(actor.state_value).expect("spell holder active value fits i16");
                if family == SPEED_SPELL_FAMILY && actor.state_value <= 0 {
                    let profile = speed_spell_profile(holder.level_gate);
                    holder.activation_value = profile.activation_ticks;
                    holder.mana_cost = profile.mana_cost;
                }
            } else {
                fire.holders.push(SpellActivationHolder {
                    entity_index: holder_index,
                    model: family,
                    level_gate: 0,
                    active_value: i16::try_from(actor.state_value)
                        .expect("spell holder active value fits i16"),
                    activation_value,
                    mana_cost,
                    action_marker: 0,
                });
                fire.family_selected_tiers[usize::from(family)] = 0;
                let hand_override = self
                    .spell_acquisition_hand_overrides
                    .get(&holder_index)
                    .copied()
                    .unwrap_or(0);
                select_collected_spell_hand(fire, holder_index, hand_override);
                fire.selected_holder_index = holder_index;
                fire.selected_spell_ui_index = family;
                fire.selected_subspell_index = 0;
            }
            fire.enabled_holder_indices[usize::from(family)] = holder_index;
        }
    }

    pub fn sync_speed_holder_projection(
        &self,
        state: &mut FlightState,
        context: &mut FlightContext,
    ) {
        let Some(actor) = self.actors.iter().find(|actor| {
            actor.kind == Level1ActorKind::SpeedSpellJar
                && actor.active
                && actor.collected
                && actor.source_entity_index != 0
        }) else {
            state.speed_spell_holder_index = 0;
            context.speed_spell_holder = None;
            return;
        };
        state.speed_spell_holder_index = actor.source_entity_index;
        context.speed_spell_holder = Some(SpellHolder {
            entity_index: actor.source_entity_index,
            active_value: i16::try_from(actor.state_value)
                .expect("Speed holder active value fits i16"),
        });
    }

    /// Dispatch the collected Speed holder (`GetScroll_69DB0`) at its own
    /// source-entity cursor.
    ///
    /// The source writes both requested and actual speed, uses a one-tick
    /// tier-specific launch and sustain impulse until the frozen holder
    /// counter expires.
    #[expect(
        clippy::too_many_lines,
        reason = "the source-shaped Speed dispatcher keeps gate, latch, trail, mana, and countdown order explicit"
    )]
    pub fn dispatch_speed_holder_slot(
        &mut self,
        source_slot: u16,
        state: &mut FlightState,
        context: &mut FlightContext,
    ) {
        let Some(actor_index) = self.actors.iter().position(|actor| {
            actor.kind == Level1ActorKind::SpeedSpellJar
                && actor.active
                && actor.collected
                && actor.source_entity_index == source_slot
        }) else {
            return;
        };
        let Some(fire) = context.spell_fire.as_mut() else {
            return;
        };
        let Some(holder_index) = fire
            .holders
            .iter()
            .position(|holder| holder.entity_index == self.actors[actor_index].source_entity_index)
        else {
            return;
        };
        let holder = fire.holders[holder_index];
        self.actors[actor_index].state_value = i32::from(holder.active_value);
        if self.actors[actor_index].state_value <= 0 {
            self.active_speed_profile = None;
            return;
        }
        let profile = *self
            .active_speed_profile
            .get_or_insert_with(|| speed_spell_profile(holder.level_gate));
        let first_active_tick =
            self.actors[actor_index].state_value == i32::from(profile.activation_ticks);
        let source_gate_passed = self.player_life >= 0
            && self.player_mana >= 0
            && (profile.max_mana_requirement == 0
                || (self.castle_exists && self.castle_mana >= profile.max_mana_requirement))
            && (!first_active_tick || self.player_mana >= profile.mana_cost);
        let transition = step_speed_spell(SpeedSpellStepInput {
            active_value: i16::try_from(self.actors[actor_index].state_value)
                .expect("Speed holder active value fits i16"),
            activation_value: profile.activation_ticks.cast_signed(),
            holder_phase: self.actors[actor_index].phase,
            holder_control_flags: self.arena.slots[usize::from(source_slot)].control_flags,
            presentation_timer: 0,
            parent_valid: true,
            source_gate_passed,
            speed_changed: state.speed_changed_flag != 0,
            direction: if state.target_speed < 0 { -1 } else { 1 },
            minimum_speed: crate::PLAYER_MIN_SPEED,
            multiplier: profile.selector,
            parent_mana_regen: self.player_mana_regen,
            mana_cost: profile.mana_cost,
            latch_clear_offset: 2,
        });
        self.arena.slots[usize::from(source_slot)].control_flags = transition.holder_control_flags;
        if transition.prepare_sound_19 {
            mark_source_audio_call(SourceAudioCallTag::SpeedSpellActivation);
            context.events.push(crate::FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::SpeedSpellActivation,
                entity_index: state.entity_index,
                player_index: -1,
                sound_id: EXIT_ACCELERATION_SOUND,
            });
        }
        if transition.award_experience
            && let Some(improved_family) = self.award_spell_experience(SPEED_SPELL_FAMILY, 1)
        {
            self.emit_ability_improved(improved_family, state.position);
        }
        if let Some(speed) = transition.requested_speed {
            state.target_speed = speed;
        }
        if let Some(speed) = transition.actual_speed {
            state.actual_speed = speed;
        }
        if transition.request_trail {
            // `GetScroll_69DB0` allocates a class-10/model-2 source entity
            // before decrementing the holder. Allocation failure does not
            // skip the remaining transition writes.
            if let Some((id, source_entity_index)) =
                self.allocate_effect_source(SourceOccupant::SpeedTrail)
            {
                self.arena.slots[usize::from(source_entity_index)].phase =
                    source_entity_index.to_le_bytes()[0];
                self.speed_trails.push(Level1SpeedTrail {
                    id,
                    source_entity_index,
                    position: state.position,
                    owner_entity_index: state.entity_index,
                    class: SPEED_TRAIL_CLASS,
                    model: SPEED_TRAIL_MODEL,
                    action: SPEED_TRAIL_ACTION,
                    life: SPEED_TRAIL_LIFE,
                    active: true,
                });
            }
        }
        if let Some(mana_regen) = transition.parent_mana_regen {
            self.player_mana_regen = mana_regen;
        }
        self.actors[actor_index].state_value = i32::from(transition.active_value);
        if transition.expired {
            self.active_speed_profile = None;
        }
        fire.holders[holder_index].active_value =
            i16::try_from(self.actors[actor_index].state_value)
                .expect("Speed holder countdown fits i16");
        if let Some(projected) = context.speed_spell_holder.as_mut() {
            projected.active_value = fire.holders[holder_index].active_value;
        }
    }

    pub(super) fn consume_building_possession_mailbox(
        &mut self,
        player: &FlightState,
        source_slot: u16,
    ) {
        let Some((owner_entity_index, payload)) =
            self.take_building_possession_mailbox(source_slot)
        else {
            return;
        };
        self.apply_building_possession(player, source_slot, owner_entity_index, payload);
    }

    pub fn take_building_possession_mailbox(&mut self, source_slot: u16) -> Option<(u16, u32)> {
        let mailbox_index = self
            .building_mailboxes
            .iter()
            .position(|mailbox| mailbox.target_entity_index == source_slot)?;
        let mailbox = self.building_mailboxes.remove(mailbox_index);
        Some((mailbox.owner_entity_index, u32::from(mailbox.payload)))
    }

    pub fn apply_building_possession(
        &mut self,
        player: &FlightState,
        source_slot: u16,
        owner_entity_index: u16,
        payload: u32,
    ) {
        let Some(target) = self
            .initial_possession_targets
            .iter()
            .find(|target| target.entity_index == source_slot)
            .copied()
        else {
            return;
        };
        debug_assert!(payload <= 1);
        let source_control_flags = self
            .arena
            .slots
            .get(usize::from(source_slot))
            .map_or(0, |source| source.control_flags);
        let owner_changed = self
            .possessed_buildings
            .iter()
            .find(|building| building.entity_index == source_slot)
            .is_none_or(|building| building.owner_entity_index != owner_entity_index);
        // `AddHouse0A_2D_38330` treats the variant-one mailbox as the strong
        // ownership result: it may replace an already protected owner and
        // sets byte-2 bit 0x20. Variant zero is ignored once that bit is set.
        if !owner_changed || (payload == 0 && source_control_flags & 0x0020_0000 != 0) {
            return;
        }
        let player_color_index = if owner_entity_index == player.entity_index {
            player.player_color_index
        } else {
            0
        };
        if let Some(building) = self
            .possessed_buildings
            .iter_mut()
            .find(|building| building.entity_index == source_slot)
        {
            building.owner_entity_index = owner_entity_index;
            building.player_color_index = player_color_index;
            building.render_parameter_index =
                POSSESSED_BUILDING_RENDER_INDEX + u16::from(player_color_index);
            building.base_tmap = POSSESSED_BUILDING_BASE_TMAP + u16::from(player_color_index);
            building.active = true;
        } else {
            self.possessed_buildings.push(Level1PossessedBuilding {
                entity_index: source_slot,
                position: target.position,
                owner_entity_index,
                player_color_index,
                render_parameter_index: POSSESSED_BUILDING_RENDER_INDEX
                    + u16::from(player_color_index),
                base_tmap: POSSESSED_BUILDING_BASE_TMAP + u16::from(player_color_index),
                render_mode: POSSESSED_BUILDING_RENDER_MODE,
                logical_height: POSSESSED_BUILDING_LOGICAL_HEIGHT,
                active: true,
            });
        }
        if let Some(source) = self.arena.slots.get_mut(usize::from(source_slot)) {
            source.control_flags &= !1;
            if payload != 0 {
                source.control_flags = (source.control_flags & !0x0020_0000) | 0x0020_0000;
            }
        }
        mark_source_audio_call(if payload == 0 {
            SourceAudioCallTag::HousePossessionUnlatchedTransfer
        } else {
            SourceAudioCallTag::HousePossessionFlaggedTransfer
        });
        self.events.push(Level1MissionEvent::MissionSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::PossessionResolution,
            sound_id: POSSESSION_SOUND,
            source_entity_index: owner_entity_index,
            position: player.position,
            random_state: self.global_rng,
        });
    }

    pub(super) fn has_spell_family(&self, family: u8) -> bool {
        match family {
            FIREBALL_SPELL_FAMILY => self.has_fireball,
            POSSESSION_SPELL_FAMILY => self.has_possession,
            CASTLE_SPELL_FAMILY => self.has_castle_spell,
            SPEED_SPELL_FAMILY => self.has_speed_spell,
            _ => false,
        }
    }

    pub(super) fn set_spell_family_owned(&mut self, family: u8) {
        match family {
            FIREBALL_SPELL_FAMILY => self.has_fireball = true,
            POSSESSION_SPELL_FAMILY => self.has_possession = true,
            CASTLE_SPELL_FAMILY => self.has_castle_spell = true,
            SPEED_SPELL_FAMILY => self.has_speed_spell = true,
            _ => {}
        }
    }

    pub(super) fn spawn_respawning_spell_pickup(
        &mut self,
        family: u8,
        family_index: usize,
        collected_actor: Level1Actor,
    ) {
        let occupant = SourceOccupant::SpellPickup { family };
        let Some(replacement_slot) = self.allocate_source_slot(occupant) else {
            return;
        };
        bind_dynamic_source_record(
            &mut self.arena.slots,
            replacement_slot,
            occupant,
            self.global_rng,
        );
        let replacement_phase = replacement_slot.to_le_bytes()[0];
        self.arena.slots[usize::from(replacement_slot)].phase = replacement_phase;
        let replacement = Level1Actor {
            authored_index: 0,
            source_entity_index: replacement_slot,
            kind: if family == SPEED_SPELL_FAMILY {
                Level1ActorKind::SpeedSpellJar
            } else {
                Level1ActorKind::CastleSpellJar
            },
            class: SPELL_PICKUP_CLASS,
            model: family,
            action: SPELL_RESPAWNING_PICKUP_ACTIONS[family_index],
            activation_group: 0,
            owner_id: replacement_slot.cast_signed(),
            position: collected_actor.position,
            max_life: 0,
            life: 0,
            pending_damage: 0,
            pending_attacker: 0,
            entity_rng: self.arena.slots[usize::from(replacement_slot)].entity_rng,
            yaw: 0,
            desired_heading: 0,
            min_speed: 0,
            actual_speed: 0,
            max_speed: 0,
            target_entity_index: 0,
            linked_entity_index: 0,
            multipart_first_segment_index: 0,
            movement_blocked: false,
            stage_var_1: 0,
            stage_var_2: 0,
            attack_substate: 0,
            state_value: 0,
            phase: replacement_phase,
            state_timer: 0,
            animation_frame: 0,
            collision_half_width: collected_actor.collision_half_width,
            collision_vertical_offset: collected_actor.collision_vertical_offset,
            collision_half_height: collected_actor.collision_half_height,
            render_parameter_index: collected_actor.render_parameter_index,
            base_tmap: collected_actor.base_tmap,
            render_mode: collected_actor.render_mode,
            logical_height: collected_actor.logical_height,
            active: true,
            collected: false,
            visible: true,
        };
        self.actors.push(replacement);
    }

    pub(super) fn update_spell_pickup_slot<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_views: &[SourceEntityView],
        source_slot: u16,
    ) {
        let Some(actor_index) = self.actors.iter().position(|actor| {
            actor.source_entity_index == source_slot
                && actor.active
                && actor.class == SPELL_PICKUP_CLASS
                && usize::from(actor.model) < SPELL_FAMILY_COUNT
        }) else {
            return;
        };
        let family_index = usize::from(self.actors[actor_index].model);
        let pickup_action = matches!(
            self.actors[actor_index].action,
            action
                if action == SPELL_WORLD_PICKUP_ACTIONS[family_index]
                    || action == SPELL_RESPAWNING_PICKUP_ACTIONS[family_index]
        );
        if pickup_action {
            // `sub_68FF0` settles the class-15 body before its cadence and
            // source-player-list scan.
            relax_to_terrain(&mut self.actors[actor_index].position, world, 0, -128);
        }
        if self.actors[actor_index].state_timer > 0 {
            self.actors[actor_index].state_timer -= 1;
        }
        let pickup_tick = self.actors[actor_index].phase.is_multiple_of(4);
        self.actors[actor_index].phase = self.actors[actor_index].phase.wrapping_add(1);
        if !pickup_action {
            return;
        }
        let actor = self.actors[actor_index];
        let family = actor.model;
        if pickup_tick && self.has_spell_family(family) {
            // The local-player scan also hides other world jars of a spell
            // already owned, even when the player is nowhere near that jar.
            self.arena.slots[usize::from(source_slot)].control_flags |= 1;
            self.actors[actor_index].visible = false;
        }
        let eligible_player = self.arena.targeting.players().find_map(|candidate_slot| {
            source_view(source_views, candidate_slot).filter(|candidate| {
                candidate.active
                    && candidate.model == 0
                    && candidate.life >= 0
                    && candidate.authority == SourceEntityAuthority::Player
                    && candidate.source_id == player.entity_index
                    && !self.has_spell_family(family)
                    && source_entities_overlap(
                        actor.position,
                        actor.collision_half_width,
                        actor.collision_vertical_offset,
                        actor.collision_half_height,
                        candidate.position,
                        candidate.collision_half_width,
                        candidate.collision_vertical_offset,
                        candidate.collision_half_height,
                    )
            })
        });
        if actor.collected || !pickup_tick || eligible_player.is_none() {
            return;
        }
        let eligible_player = eligible_player.expect("checked above");
        let respawning = actor.action == SPELL_RESPAWNING_PICKUP_ACTIONS[family_index];
        self.set_spell_family_owned(family);
        let collected_actor = {
            let actor = &mut self.actors[actor_index];
            actor.action = SPELL_HOLDER_ACTIONS[family_index];
            actor.owner_id = eligible_player.source_entity_index.cast_signed();
            actor.collected = true;
            actor.visible = false;
            // `sub_68FF0` preserves this class-15 entity as the player's holder.
            actor.state_timer = 64;
            actor.state_value = 0;
            *actor
        };
        self.spell_acquisition_order.push(source_slot);
        // `sub_68FF0` retains the picked-up entity as a holder, with byte
        // 0x0c bit zero set. The minimap consumes this same source flag.
        self.arena.slots[usize::from(source_slot)].control_flags |= 1;
        if let Some(hand_override) = self.spell_pickup_hand_overrides.remove(&source_slot) {
            self.spell_acquisition_hand_overrides
                .insert(source_slot, hand_override);
        }
        self.events.push(Level1MissionEvent::SpellCollected {
            family,
            authored_index: collected_actor.authored_index,
        });
        mark_source_audio_call(SourceAudioCallTag::SpellPickup);
        self.events.push(Level1MissionEvent::MissionSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::SpellPickup,
            sound_id: SPEED_PICKUP_SOUND,
            source_entity_index: eligible_player.source_entity_index,
            position: eligible_player.position,
            random_state: self.global_rng,
        });

        // The paired `sub_69250` variants call the family constructor only
        // after the old jar has become a holder. Allocation failure therefore
        // keeps the acquisition but creates no replacement.
        if respawning {
            self.spawn_respawning_spell_pickup(family, family_index, collected_actor);
        }
    }

    /// Dispatch the class-10/model-2 entity created by `GetScroll_69DB0`.
    ///
    /// Its signed life is decremented by the normal source action and deletion
    /// is requested only after it has crossed below -1. The shared arena then
    /// reclaims the disabled slot at the start of the next source turn.
    pub(super) fn step_speed_trail_slot(&mut self, source_slot: u16) {
        let Some(trail) = self
            .speed_trails
            .iter_mut()
            .find(|trail| trail.active && trail.source_entity_index == source_slot)
        else {
            return;
        };
        let transition = step_speed_trail(i32::from(trail.life));
        trail.life = transition
            .life
            .try_into()
            .expect("Speed trail source life remains i16-sized");
        if transition.disable_drawing {
            trail.active = false;
            self.arena
                .pool
                .disable_occupant(SourceOccupant::SpeedTrail(trail.id));
            self.arena.slots[usize::from(source_slot)].control_flags |= SOURCE_DISABLED_FLAG;
        }
    }
}
