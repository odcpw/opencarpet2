//! Opening mission player damage, death, shelter, and scoring.

use crate::campaign::mc2_rules::player::{
    PLAYER_ACTION_ACTIVE, PLAYER_ACTION_BANISHED, PLAYER_ACTION_DYING,
    PLAYER_BANISHED_ACTION_TIMER, PLAYER_BANISHED_PALETTE_REQUEST, PLAYER_COLLISION_HALF_HEIGHT,
    PLAYER_COLLISION_HALF_WIDTH, PLAYER_COLLISION_VERTICAL_OFFSET, PLAYER_DEATH_MARKER_BYTE_38,
    PLAYER_DEATH_MARKER_LIFE, PLAYER_DEATH_MARKER_PARTICLE_PARAMETER, PLAYER_DEATH_SOUND,
    PLAYER_DIED_NOTIFICATION_ID, PLAYER_DIED_NOTIFICATION_STATE, PLAYER_DIED_NOTIFICATION_TIMER,
    PLAYER_HIT_AUX_TICKS, PLAYER_HIT_FRAME_TICKS, PLAYER_LIFECYCLE_TRACE_ALLOCATOR_DECREMENT,
    PLAYER_LIFECYCLE_TRACE_HIDE, PLAYER_LIFECYCLE_TRACE_HOLDER_FAMILY,
    PLAYER_LIFECYCLE_TRACE_MAILBOX_CLEAR, PLAYER_LIFECYCLE_TRACE_MARKER_RESULT,
    PLAYER_LIFECYCLE_TRACE_MENU_CLOSE, PLAYER_LIFECYCLE_TRACE_NOTIFICATION,
    PLAYER_LIFECYCLE_TRACE_PALETTE_REQUEST, PLAYER_LIFECYCLE_TRACE_REBUILD,
    PLAYER_LIFECYCLE_TRACE_REDIRECT, PLAYER_LIFECYCLE_TRACE_SCORE_CHECK, PLAYER_PAIN_SOUND_BASE,
    PLAYER_REGEN_BLOCK_TICKS, PLAYER_SURVIVED_FEEDBACK, PlayerDeathMarker, PlayerHitReaction,
    PlayerLifecycleTraceEntry, ReleasedSpellHolder,
};
use crate::combat::actors::{DamageMailboxMut, DamageWriter};
use crate::combat::collision::{source_entities_overlap, wrapping_xy_distance};
use crate::{
    FlightContext, FlightState, FlightWorld, Position, SourceAudioCallTag, heading_for_positions,
    mark_source_audio_call, pitch_for_delta, turn_toward,
};

use super::events::Level1MissionEvent;
use super::source_pool::{SourceOccupant, bind_dynamic_source_record};
use super::state_hash::Level1Fnv1a64;
use super::{LEVEL1_PALETTE_HIT_REQUEST, Level1MissionState, next_rng16};
use crate::renderable_map_chain::RenderableMapSeed;
use crate::spells::castle::source::{
    CASTLE_STAGE_ONE_COLLISION_HALF_HEIGHT, CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH,
    CASTLE_STAGE_ONE_COLLISION_VERTICAL_OFFSET,
};

impl Level1MissionState {
    /// Commit mission-side player transients after source dispatch.
    ///
    /// `sub_5C870` writes the nearest action-6 distance directly into the
    /// player row, while mission dispatch holds only the source entity.
    pub fn apply_pending_player_transients(&mut self, player: &mut FlightState) {
        if let Some(distance) = self.pending_ambient_loop_5_distance.take()
            && distance <= player.ambient_loop_5_distance
        {
            player.ambient_loop_5_distance = distance;
        }
    }

    /// Compatibility projection retained for the established mission ABI.
    ///
    /// Source action 2 is a live dying dispatcher and action 3 is the human
    /// banished presentation; neither state freezes the rest of the world.
    #[must_use]
    pub const fn player_dead(&self) -> bool {
        self.player_action != PLAYER_ACTION_ACTIVE
    }

    #[must_use]
    pub const fn player_death_marker(&self) -> Option<PlayerDeathMarker> {
        self.player_death_marker
    }

    #[must_use]
    pub const fn source_pool_rebuild_count(&self) -> u32 {
        self.source_pool_rebuild_count
    }

    #[must_use]
    pub const fn source_pool_replaceable_cursor(&self) -> i32 {
        self.arena.pool.raw_replaceable_cursor
    }

    #[must_use]
    pub const fn player_spell_holder_registry(&self) -> &[u16; 26] {
        &self.player_spell_holder_registry
    }

    #[must_use]
    pub const fn released_spell_holders(&self) -> &[Option<ReleasedSpellHolder>; 26] {
        &self.released_spell_holders
    }

    #[must_use]
    pub fn player_lifecycle_trace(&self) -> &[PlayerLifecycleTraceEntry] {
        &self.player_lifecycle_trace
    }

    #[must_use]
    pub fn player_lifecycle_trace_hash(&self) -> u64 {
        let mut hash = Level1Fnv1a64::new();
        hash.bytes(b"mc2-level1-player-lifecycle-trace-v1\0");
        for entry in &self.player_lifecycle_trace {
            hash.u8(entry.step);
            hash.u32(entry.detail.cast_unsigned());
        }
        hash.finish()
    }

    #[must_use]
    pub fn player_killer_score_awards(&self) -> u16 {
        self.player_scores_by_entity
            .values()
            .flat_map(|scores| scores.iter().copied())
            .fold(0, u16::wrapping_add)
    }

    #[must_use]
    pub fn player_score_for(&self, player_entity_index: u16, victim_color: u8) -> u16 {
        self.player_scores_by_entity
            .get(&player_entity_index)
            .map_or(0, |scores| scores[usize::from(victim_color.min(7))])
    }

    /// Source counter awarded once by the actual PreKill transition.
    #[must_use]
    pub fn player_creature_kills(&self, player_entity_index: u16) -> i32 {
        self.player_creature_kills
            .get(&player_entity_index)
            .copied()
            .unwrap_or(0)
    }

    pub fn set_player_menu_state(&mut self, menu_state: u8) {
        self.player_menu_state = menu_state;
    }

    #[must_use]
    pub fn player_source_entity_rng(&self, player_entity_index: u16) -> u16 {
        self.arena
            .slots
            .get(usize::from(player_entity_index))
            .map_or(0, |record| record.entity_rng)
    }

    #[must_use]
    pub fn player_source_control_flags(&self, player_entity_index: u16) -> u32 {
        self.arena
            .slots
            .get(usize::from(player_entity_index))
            .map_or(0, |record| record.control_flags)
    }

    #[must_use]
    pub fn player_source_active(&self, player_entity_index: u16) -> bool {
        self.arena
            .slots
            .get(usize::from(player_entity_index))
            .is_some_and(|record| record.active)
    }

    /// Take the hit reaction captured by action-0 mailbox processing.
    ///
    /// Production installs its directional fields before the same-turn flight
    /// body; this accessor remains for focused source-state inspection.
    pub fn take_player_hit_reaction(&mut self) -> Option<PlayerHitReaction> {
        self.last_player_hit_reaction.take()
    }

    #[must_use]
    pub const fn player_killer_entity_index(&self) -> u16 {
        self.player_killer_entity_index
    }

    pub fn submit_player_damage(&mut self, damage: i32, attacker: u16) {
        if self.player_action != PLAYER_ACTION_ACTIVE || damage <= 0 || attacker == 0 {
            return;
        }
        DamageMailboxMut::new(
            &mut self.player_pending_damage,
            &mut self.player_pending_attacker,
        )
        .submit(damage, attacker, DamageWriter::Ordinary);
    }

    pub(super) fn submit_player_contact_damage(&mut self, damage: i32, attacker: u16) {
        if self.player_action != PLAYER_ACTION_ACTIVE || damage <= 0 || attacker == 0 {
            return;
        }
        // Firefly charge uses `sub_11900`, whose mailbox behavior differs
        // from the area writer: overwrite an already-owned mailbox, otherwise
        // add to the old payload.
        DamageMailboxMut::new(
            &mut self.player_pending_damage,
            &mut self.player_pending_attacker,
        )
        .submit(damage, attacker, DamageWriter::Contact);
    }

    pub(super) fn submit_archer_arrow_damage(&mut self, target: u16, damage: i32, attacker: u16) {
        if self
            .arena
            .slots
            .get(usize::from(target))
            .is_some_and(|record| record.active && (record.class, record.model) == (3, 0))
        {
            self.submit_player_damage(damage, attacker);
            return;
        }
        if let Some(actor) = self
            .actors
            .iter_mut()
            .find(|actor| actor.source_entity_index == target && actor.active)
        {
            DamageMailboxMut::new(&mut actor.pending_damage, &mut actor.pending_attacker).submit(
                damage,
                attacker,
                DamageWriter::Ordinary,
            );
            return;
        }
        if let Some(resident) = self.dynamic_residents[usize::from(target)].as_mut() {
            DamageMailboxMut::new(&mut resident.pending_damage, &mut resident.pending_attacker)
                .submit(damage, attacker, DamageWriter::Ordinary);
            return;
        }
        if let Some(house) = self.authored_houses[usize::from(target)].as_mut() {
            let mut owner = house.pending_attacker.cast_unsigned();
            DamageMailboxMut::new(&mut house.pending_damage, &mut owner).submit(
                damage,
                attacker,
                DamageWriter::Ordinary,
            );
            house.pending_attacker = owner.cast_signed();
            return;
        }
        if self.castle_exists && self.castle_source_entity_index == target {
            self.submit_castle_damage(damage, attacker);
            return;
        }
        if let Some(carrier) = self
            .mana_carrier
            .as_mut()
            .filter(|carrier| carrier.active && carrier.source_entity_index == target)
        {
            DamageMailboxMut::new(
                &mut carrier.pending_damage,
                &mut carrier.pending_attacker_entity_index,
            )
            .submit(damage, attacker, DamageWriter::Ordinary);
        }
    }

    pub(super) fn submit_castle_damage(&mut self, damage: i32, attacker: u16) {
        if !self.castle_exists || self.castle_life < 0 || damage <= 0 || attacker == 0 {
            return;
        }
        DamageMailboxMut::new(
            &mut self.castle_pending_damage,
            &mut self.castle_pending_attacker,
        )
        .submit(damage, attacker, DamageWriter::Ordinary);
    }

    pub(super) fn player_inside_stage_one_castle(&self, player_start_position: Position) -> bool {
        self.castle_exists
            && source_entities_overlap(
                player_start_position,
                PLAYER_COLLISION_HALF_WIDTH,
                PLAYER_COLLISION_VERTICAL_OFFSET,
                PLAYER_COLLISION_HALF_HEIGHT,
                self.castle_position,
                CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH,
                CASTLE_STAGE_ONE_COLLISION_VERTICAL_OFFSET,
                CASTLE_STAGE_ONE_COLLISION_HALF_HEIGHT,
            )
    }

    pub(super) fn forward_sheltered_player_damage_to_castle(&mut self) {
        if self.player_pending_attacker != 0 {
            self.submit_castle_damage(self.player_pending_damage, self.player_pending_attacker);
        }
        // `AddPlayer03_00` installs two suppression passes while the
        // start-of-turn player AABB overlaps its linked castle.
        self.player_damage_suppression = 2;
    }

    pub(super) fn consume_castle_damage_mailbox(&mut self) {
        if !self.castle_exists || self.castle_pending_attacker == 0 {
            return;
        }
        let attacker = self.castle_pending_attacker;
        self.castle_life = self.castle_life.wrapping_sub(self.castle_pending_damage);
        if self.castle_life < 0 {
            self.castle_killer_entity_index = attacker;
            self.castle_owner_hit_feedback = 0;
        } else {
            self.castle_owner_hit_feedback = 4;
            self.castle_pending_damage = 0;
        }
        self.castle_pending_attacker = 0;
    }

    pub(super) fn source_entity_position(
        &self,
        entity_index: u16,
        player: &FlightState,
    ) -> Option<Position> {
        if entity_index == player.entity_index {
            return Some(player.position);
        }
        if entity_index == self.castle_source_entity_index && self.castle_exists {
            return Some(self.castle_position);
        }
        if self
            .player_death_marker
            .is_some_and(|marker| marker.source_entity_index == entity_index && marker.active)
        {
            return self.player_death_marker.map(|marker| marker.position);
        }
        self.actors
            .iter()
            // Damage mailboxes are consumed after source dispatch. An
            // attacker can therefore die or deactivate later in the same
            // turn while its position is still required for recoil.
            .find(|actor| actor.source_entity_index == entity_index)
            .map(|actor| actor.position)
            .or_else(|| {
                self.dynamic_residents
                    .get(usize::from(entity_index))
                    .and_then(Option::as_ref)
                    .map(|resident| resident.position)
            })
            .or_else(|| {
                self.authored_houses
                    .get(usize::from(entity_index))
                    .and_then(Option::as_ref)
                    .map(|house| house.position)
            })
            .or_else(|| {
                self.external_collision_targets
                    .iter()
                    .find(|target| target.entity_index == entity_index)
                    .map(|target| target.position)
            })
    }

    pub(super) fn consume_player_damage_mailbox(&mut self, player: &FlightState) {
        if self.player_action != PLAYER_ACTION_ACTIVE || self.player_pending_attacker == 0 {
            return;
        }
        let attacker = self.player_pending_attacker;
        let damage = self.player_pending_damage;
        let attacker_position = self
            .source_entity_position(attacker, player)
            .expect("Level 1 damage mailbox attacker must retain a typed position");
        let recoil_yaw = i16::try_from(heading_for_positions(attacker_position, player.position))
            .expect("11-bit player recoil yaw");
        let horizontal = i32::try_from(wrapping_xy_distance(attacker_position, player.position))
            .expect("wrapped Level 1 horizontal distance fits i32");
        let recoil_pitch = pitch_for_delta(
            horizontal,
            i32::from(player.position.z.wrapping_sub(attacker_position.z)),
        );
        let recoil_speed = i16::try_from((damage / 10).clamp(0, 80))
            .expect("clamped player recoil speed fits i16");

        self.player_life = self.player_life.wrapping_sub(damage);
        self.player_life_regen_cooldown = PLAYER_REGEN_BLOCK_TICKS;
        self.player_hit_frame_ticks = PLAYER_HIT_FRAME_TICKS;
        self.player_hit_aux_ticks = PLAYER_HIT_AUX_TICKS;
        if !self.exit_sequence_owns_player_action() {
            self.exit_palette_submode = LEVEL1_PALETTE_HIT_REQUEST;
        }
        let player_rng = &mut self.arena.slots[usize::from(player.entity_index)].entity_rng;
        *player_rng = next_rng16(*player_rng);
        let pain_sound_id = PLAYER_PAIN_SOUND_BASE + (*player_rng & 3);
        let lethal = self.player_life < 0;
        let (survived_feedback, killer_entity_index) = if lethal {
            self.player_killer_entity_index = attacker;
            (0, attacker)
        } else {
            self.player_survived_feedback = PLAYER_SURVIVED_FEEDBACK;
            self.player_pending_attacker = 0;
            (PLAYER_SURVIVED_FEEDBACK, 0)
        };
        let reaction = PlayerHitReaction {
            attacker_entity_index: attacker,
            raw_damage: damage,
            applied_damage: damage,
            recoil_yaw,
            recoil_pitch,
            recoil_speed,
            pain_sound_id,
            hit_frame_ticks: PLAYER_HIT_FRAME_TICKS,
            regen_block_ticks: PLAYER_REGEN_BLOCK_TICKS,
            hit_aux_ticks: PLAYER_HIT_AUX_TICKS,
            survived_feedback,
            killer_entity_index,
            lethal,
        };
        self.pending_player_hit_reaction = Some(reaction);
        self.last_player_hit_reaction = Some(reaction);
        self.events.push(Level1MissionEvent::PlayerDamaged {
            damage,
            life: self.player_life,
        });
        mark_source_audio_call(SourceAudioCallTag::PlayerPain);
        self.events.push(Level1MissionEvent::MissionSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::PlayerPain,
            sound_id: pain_sound_id,
            source_entity_index: player.entity_index,
            position: player.position,
            random_state: self.global_rng,
        });
    }

    pub(super) fn enter_player_dying(&mut self, player: &FlightState) {
        self.player_action = PLAYER_ACTION_DYING;
        self.player_fall_velocity = 0;
        let source = &mut self.arena.slots[usize::from(player.entity_index)];
        source.action = PLAYER_ACTION_DYING;
        self.events.push(Level1MissionEvent::PlayerDied);
        mark_source_audio_call(SourceAudioCallTag::PlayerDeath);
        self.events.push(Level1MissionEvent::MissionSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::PlayerDeath,
            sound_id: PLAYER_DEATH_SOUND,
            source_entity_index: player.entity_index,
            position: player.position,
            random_state: self.global_rng,
        });
    }

    /// Consume action-0 mailbox state before the production player flight body.
    pub fn prepare_player_action_before_flight(&mut self, player: &mut FlightState) {
        if self.exit_sequence_owns_player_action() || self.player_action != PLAYER_ACTION_ACTIVE {
            return;
        }
        let sheltered = self.player_inside_stage_one_castle(self.source_turn_player_start_position);
        if sheltered {
            self.forward_sheltered_player_damage_to_castle();
        }
        if self.player_damage_suppression != 0 {
            self.player_pending_damage = 0;
            self.player_pending_attacker = 0;
            self.player_damage_suppression -= 1;
        } else {
            self.consume_player_damage_mailbox(player);
        }
        if let Some(reaction) = self.pending_player_hit_reaction.take() {
            player.recoil_yaw = reaction.recoil_yaw;
            player.recoil_speed = reaction.recoil_speed;
        }
        self.player_action0_prepared_for_flight = true;
    }

    /// Run the action-specific tail after an isolated/focused flight body.
    pub fn advance_player_lifecycle_after_flight<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &mut FlightState,
        context: &mut FlightContext,
    ) {
        let flight_proposed = player.position;
        self.advance_player_lifecycle_after_flight_with_proposed(
            world,
            player,
            context,
            flight_proposed,
        );
    }

    /// Run the action-specific tail after the production flight body.
    ///
    /// `predictedAxis_EB398ar` retains the body's proposed position even when
    /// legacy movement rejects or redirects it. Action 2 constructs its
    /// per-tick burst from that value before applying its separate fall.
    ///
    /// # Panics
    ///
    /// Panics if source-owned entity indices, angles, or map-chain coordinates
    /// do not fit their recovered fixed-width representations.
    pub fn advance_player_lifecycle_after_flight_with_proposed<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &mut FlightState,
        context: &mut FlightContext,
        flight_proposed: Position,
    ) {
        if self.player_action == PLAYER_ACTION_ACTIVE && self.player_life < 0 {
            self.enter_player_dying(player);
            return;
        }
        match self.player_action {
            PLAYER_ACTION_DYING => {
                self.player_lifecycle_trace.clear();
                if self.source_color_phase_6 {
                    self.exit_palette_submode = PLAYER_BANISHED_PALETTE_REQUEST;
                }
                self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
                    step: PLAYER_LIFECYCLE_TRACE_PALETTE_REQUEST,
                    detail: if self.source_color_phase_6 {
                        i32::from(PLAYER_BANISHED_PALETTE_REQUEST)
                    } else {
                        0
                    },
                });
                let prior_menu_state = self.player_menu_state;
                if self.player_menu_state != 0 {
                    self.player_menu_state = 0;
                    self.player_menu_close_requested = true;
                    if let Some(fire) = context.spell_fire.as_mut() {
                        fire.spell_menu_stage = 0;
                    }
                }
                self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
                    step: PLAYER_LIFECYCLE_TRACE_MENU_CLOSE,
                    detail: i32::from(prior_menu_state),
                });

                let fall = crate::native_world::creatures::player_lifecycle::fall(
                    crate::level_definition::PLAYER_LIFECYCLE_PROPERTIES,
                    player.position,
                    self.player_fall_velocity,
                    world.ground_height(player.position),
                    PLAYER_COLLISION_VERTICAL_OFFSET,
                );
                player.position = fall.position;
                self.player_fall_velocity = fall.next_velocity;
                let _ = self.spawn_death_burst_from_death(player.entity_index, flight_proposed);
                if fall.grounded {
                    self.complete_player_dying_contact(player, context);
                }
            }
            PLAYER_ACTION_BANISHED => {
                player.recoil_speed = 0;
                self.exit_palette_submode = PLAYER_BANISHED_PALETTE_REQUEST;
                self.player_banished_camera_active = true;
                let killer_position = (self.player_killer_entity_index != 0)
                    .then(|| self.source_entity_position(self.player_killer_entity_index, player))
                    .flatten();
                if let Some(target) = killer_position {
                    let desired_yaw = i16::try_from(heading_for_positions(player.position, target))
                        .expect("11-bit banished camera yaw");
                    let horizontal = i32::try_from(wrapping_xy_distance(player.position, target))
                        .expect("wrapped Level 1 camera distance fits i32");
                    let desired_pitch = pitch_for_delta(
                        horizontal,
                        i32::from(target.z.wrapping_sub(player.position.z)),
                    );
                    self.player_entity_roll = desired_yaw;
                    player.entity_fov = desired_pitch;
                    player.yaw = player
                        .yaw
                        .wrapping_add(turn_toward(player.yaw, desired_yaw, 22))
                        & 0x07ff;
                    player.pitch_accumulator = player.pitch_accumulator.wrapping_add(turn_toward(
                        player.pitch_accumulator & 0x07ff,
                        desired_pitch,
                        22,
                    )) & 0x07ff;
                    player.position.z = world.ground_height(player.position);
                } else {
                    player.yaw = player.yaw.wrapping_add(5) & 0x07ff;
                    player.position.z = world.ground_height(player.position).wrapping_add(256);
                }
                player.display_pitch = 0;
                player.pitch_accumulator = 0;
                player.roll_accumulator = 0;
                player.entity_phase = player.entity_phase.wrapping_add(1);
                player.tick = player.tick.wrapping_add(1);
            }
            _ => {}
        }
    }

    pub(super) fn complete_player_dying_contact(
        &mut self,
        player: &FlightState,
        context: &mut FlightContext,
    ) {
        // `sub_49F90` precedes every contact attempt, including retries after
        // a failed model-40 constructor.
        self.cleanup_pending_allocations();
        self.arena.pool.rebuild_free_stack();
        self.source_pool_rebuild_count = self.source_pool_rebuild_count.wrapping_add(1);
        self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
            step: PLAYER_LIFECYCLE_TRACE_REBUILD,
            detail: self.arena.pool.raw_replaceable_cursor,
        });

        let killer = self.player_killer_entity_index;
        let qualifying_killer = self
            .arena
            .slots
            .get(usize::from(killer))
            .is_some_and(|source| {
                killer != 0 && source.class == 3 && matches!(source.model, 0 | 1)
            });
        if qualifying_killer {
            let victim_color = usize::from(player.player_color_index.min(7));
            let scores = self.player_scores_by_entity.entry(killer).or_insert([0; 8]);
            scores[victim_color] = scores[victim_color].wrapping_add(1);
        }
        self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
            step: PLAYER_LIFECYCLE_TRACE_SCORE_CHECK,
            detail: if qualifying_killer {
                i32::from(killer)
            } else {
                -i32::from(killer)
            },
        });

        self.player_pending_damage = 0;
        self.player_pending_attacker = 0;
        self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
            step: PLAYER_LIFECYCLE_TRACE_MAILBOX_CLEAR,
            detail: 0,
        });
        self.player_notification_active = true;
        self.player_notification_id = PLAYER_DIED_NOTIFICATION_ID;
        self.player_notification_state = PLAYER_DIED_NOTIFICATION_STATE;
        self.player_notification_timer = PLAYER_DIED_NOTIFICATION_TIMER;
        self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
            step: PLAYER_LIFECYCLE_TRACE_NOTIFICATION,
            detail: i32::from(PLAYER_DIED_NOTIFICATION_ID),
        });
        self.release_player_spell_holders(player, context);

        if let Some(marker) = self.allocate_player_death_marker(player) {
            self.player_action = PLAYER_ACTION_BANISHED;
            self.player_action_timer = PLAYER_BANISHED_ACTION_TIMER;
            self.player_death_marker = Some(marker);
            self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
                step: PLAYER_LIFECYCLE_TRACE_MARKER_RESULT,
                detail: i32::from(marker.source_entity_index),
            });
            let source_pool = &self.arena.pool;
            for sphere in &mut self.mana_spheres {
                if sphere.active
                    && !sphere.pending_delete
                    && sphere.owner_entity_index == player.entity_index
                    && source_pool.occupant(sphere.source_entity_index)
                        == Some(SourceOccupant::ManaSphere(sphere.id))
                {
                    sphere.owner_entity_index = marker.source_entity_index;
                    sphere.player_entity_index = marker.source_entity_index;
                    self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
                        step: PLAYER_LIFECYCLE_TRACE_REDIRECT,
                        detail: i32::from(sphere.source_entity_index),
                    });
                }
            }
        } else {
            self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
                step: PLAYER_LIFECYCLE_TRACE_MARKER_RESULT,
                detail: 0,
            });
        }

        let source = &mut self.arena.slots[usize::from(player.entity_index)];
        source.action = self.player_action;
        source.control_flags |= 0x20;
        self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
            step: PLAYER_LIFECYCLE_TRACE_HIDE,
            detail: i32::from(player.entity_index),
        });
        self.arena
            .pool
            .decrement_replaceable_cursor_after_player_contact();
        self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
            step: PLAYER_LIFECYCLE_TRACE_ALLOCATOR_DECREMENT,
            detail: self.arena.pool.raw_replaceable_cursor,
        });
    }

    pub(super) fn release_player_spell_holders(
        &mut self,
        player: &FlightState,
        context: &mut FlightContext,
    ) {
        let enabled_before = self.player_spell_holder_registry;
        let mut released_slots = Vec::new();
        for (family, holder_index) in enabled_before.into_iter().enumerate() {
            let valid =
                holder_index != 0 && self.arena.slots.get(usize::from(holder_index)).is_some();
            if !valid {
                self.player_spell_holder_registry[family] = 0;
                self.released_spell_holders[family] = None;
                self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
                    step: PLAYER_LIFECYCLE_TRACE_HOLDER_FAMILY,
                    detail: i32::try_from(family << 16).expect("spell family trace fits i32"),
                });
                continue;
            }
            self.player_spell_holder_registry[family] = 1;
            let player_rng = &mut self.arena.slots[usize::from(player.entity_index)].entity_rng;
            *player_rng = next_rng16(*player_rng);
            let x_offset = i16::try_from(i32::from(*player_rng & 0x01ff) - 256)
                .expect("nine-bit holder x offset");
            *player_rng = next_rng16(*player_rng);
            let y_offset = i16::try_from(i32::from(*player_rng & 0x01ff) - 256)
                .expect("nine-bit holder y offset");

            let position = Position {
                x: player.position.x.wrapping_add_signed(x_offset),
                y: player.position.y.wrapping_add_signed(y_offset),
                z: player.position.z,
            };
            let next_action = self
                .actors
                .iter()
                .find(|actor| actor.source_entity_index == holder_index)
                .map_or_else(
                    || {
                        self.arena.slots[usize::from(holder_index)]
                            .action
                            .wrapping_add(1)
                    },
                    |actor| actor.action.wrapping_add(1),
                );
            let source = &mut self.arena.slots[usize::from(holder_index)];
            source.control_flags &= !1;
            source.action = next_action;
            if let Some(actor) = self
                .actors
                .iter_mut()
                .find(|actor| actor.source_entity_index == holder_index)
            {
                actor.collected = false;
                actor.visible = true;
                actor.action = next_action;
                actor.position = position;
            }
            self.arena
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: holder_index,
                    active: true,
                    x: position.x,
                    y: position.y,
                })
                .expect("released spell holder source slot fits the source map");
            let player_rng = &mut self.arena.slots[usize::from(player.entity_index)].entity_rng;
            *player_rng = next_rng16(*player_rng);
            let life = i32::from(*player_rng % 90) + 200;
            if let Some(actor) = self
                .actors
                .iter_mut()
                .find(|actor| actor.source_entity_index == holder_index)
            {
                actor.life = life;
            }
            self.released_spell_holders[family] = Some(ReleasedSpellHolder {
                family: u8::try_from(family).expect("spell family fits u8"),
                source_entity_index: holder_index,
                position,
                action: next_action,
                life,
            });
            released_slots.push(holder_index);
            self.spell_acquisition_order
                .retain(|source_slot| *source_slot != holder_index);
            self.player_lifecycle_trace.push(PlayerLifecycleTraceEntry {
                step: PLAYER_LIFECYCLE_TRACE_HOLDER_FAMILY,
                detail: i32::try_from((family << 16) | usize::from(holder_index))
                    .expect("spell holder trace fits i32"),
            });
        }
        if let Some(fire) = context.spell_fire.as_mut() {
            fire.enabled_holder_indices = self.player_spell_holder_registry;
            fire.holders
                .retain(|holder| !released_slots.contains(&holder.entity_index));
            if released_slots.contains(&fire.left_holder_index) {
                fire.left_holder_index = 0;
            }
            if released_slots.contains(&fire.right_holder_index) {
                fire.right_holder_index = 0;
            }
            if released_slots.contains(&fire.selected_holder_index) {
                fire.selected_holder_index = 0;
            }
        }
    }

    pub(super) fn allocate_player_death_marker(
        &mut self,
        player: &FlightState,
    ) -> Option<PlayerDeathMarker> {
        let occupant = SourceOccupant::PlayerDeathMarker(player.entity_index);
        let source_entity_index = self.allocate_source_slot(occupant)?;
        bind_dynamic_source_record(
            &mut self.arena.slots,
            source_entity_index,
            occupant,
            self.global_rng,
        );
        let dispatch_phase = source_entity_index.to_le_bytes()[0];
        self.arena.slots[usize::from(source_entity_index)].phase = dispatch_phase;
        let constructor_phase = u32::from(source_entity_index % 11);
        self.arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: player.position.x,
                y: player.position.y,
            })
            .expect("player death marker source slot fits the source map");
        Some(PlayerDeathMarker {
            source_entity_index,
            trigger_player_entity_index: player.entity_index,
            position: player.position,
            dispatch_phase,
            constructor_phase,
            byte_38: PLAYER_DEATH_MARKER_BYTE_38,
            max_life: PLAYER_DEATH_MARKER_LIFE,
            life: PLAYER_DEATH_MARKER_LIFE,
            particle_parameter_index: PLAYER_DEATH_MARKER_PARTICLE_PARAMETER,
            active: true,
        })
    }

    /// Source `PlayerHitFrameTime_406`, consumed by the HUD hit-panel draw.
    #[must_use]
    pub const fn player_hit_frame_ticks(&self) -> u8 {
        self.player_hit_frame_ticks
    }

    /// Source owner-side castle hit feedback consumed by the top-bar draw.
    #[must_use]
    pub const fn castle_hit_frame_ticks(&self) -> u8 {
        self.castle_owner_hit_feedback
    }

    /// Apply the state mutation performed by the preceding qualified HUD draw.
    ///
    /// `DrawTopStatusBar_2D710` decrements hit counters only on animated
    /// `colorIndex[1]` phases. Calling this at the next source turn preserves
    /// the just-rendered value while keeping simulation state independent of
    /// Unity frame rate.
    pub fn finish_hud_draw(&mut self, completed_turn: u64) {
        if completed_turn == 0 || completed_turn & 1 == 0 {
            return;
        }
        self.player_hit_frame_ticks = self.player_hit_frame_ticks.saturating_sub(1);
        if self.castle_exists {
            self.castle_owner_hit_feedback = self.castle_owner_hit_feedback.saturating_sub(1);
        }
    }
}
