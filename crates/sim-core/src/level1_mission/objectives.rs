//! NightSpire objective progression, switches, and exit sequence.

use crate::campaign::mc2_rules::exit::{
    EXIT_MOVEMENT_ACCEPTED, EXIT_MOVEMENT_REDIRECTED, EXIT_MOVEMENT_REJECTED,
    EXIT_PALETTE_BLACK_REQUEST, EXIT_PALETTE_EFFECT_BLACK, EXIT_PALETTE_EFFECT_ENTRY_FLASH,
    EXIT_PALETTE_EFFECT_NONE, EXIT_PALETTE_ENTRY_FLASH_REQUEST, EXIT_PALETTE_FADE_BACK,
    EXIT_PALETTE_FADE_TO_BLACK, EXIT_PALETTE_NONE, EXIT_PLAYER_ACTION, EXIT_SWITCH_SOUND,
    EXIT_TARGET_CLASS, EXIT_TARGET_MODEL_ALTERNATE, EXIT_TARGET_MODEL_PRIMARY,
};
use crate::campaign::mc2_rules::firefly::FIREFLY_STAGE_ACTION;
use crate::campaign::mc2_rules::multipart::{MULTIPART_INITIAL_SPEED, MULTIPART_SEGMENT_ACTION};
use crate::campaign::mc2_rules::pickups::OBJECTIVE_ANNOUNCEMENT_SOUND;
use crate::campaign::mc2_rules::player::{
    PLAYER_BANISHED_PALETTE_EFFECT, PLAYER_BANISHED_PALETTE_REQUEST, PLAYER_COLLISION_HALF_WIDTH,
};
use crate::campaign::mc2_rules::scenery::{
    CHECKPOINT_EMITTER_MIN_LIFE, STONE_BASE_TMAP, STONE_RENDER_INDEX, TREE_LIFE,
};
use crate::combat::collision::{positions_within_xy, source_entities_overlap_xy};
use crate::{
    FlightContext, FlightProfile, FlightState, FlightWorld, Position, SourceAudioCallTag,
    mark_source_audio_call,
};

use super::actors::Level1ActorKind;
use super::events::Level1MissionEvent;
use super::source_pool::{
    AuthoredAllocation, AuthoredAllocationState, SourceOccupant, authored_source_shape,
};
use super::targeting::class_5_counts_toward_census;
use super::{
    LEVEL1_CASTLE_MANA_PERCENT, LEVEL1_FIRST_WAYPOINT, LEVEL1_PALETTE_EFFECT_HIT,
    LEVEL1_PALETTE_EFFECT_OBJECTIVE, LEVEL1_PALETTE_EFFECT_SLOWING, LEVEL1_PALETTE_HIT_REQUEST,
    LEVEL1_PALETTE_OBJECTIVE_FADE, LEVEL1_PALETTE_OBJECTIVE_REQUEST,
    LEVEL1_PALETTE_SLOWING_REQUEST, LEVEL1_REACH_TOLERANCE, LEVEL1_SECOND_WAYPOINT,
    Level1MissionState, mark_exit_acceleration_source_call, next_rng16,
};

pub(super) fn synthetic_initial_switch(
    authored_index: u16,
    source_entity_index: u16,
    model: u8,
    stage_tag: i16,
    extent_tiles: u16,
    position: Position,
    phase: u8,
) -> AuthoredAllocation {
    AuthoredAllocation {
        authored_index,
        kind: 11,
        subtype: i16::from(model),
        activation_group: 0,
        word_10: extent_tiles,
        stage_tag,
        parameter_1: 0,
        parameter_2: 0,
        parameter_3: 0,
        position,
        source_entity_index,
        phase,
        state_timer: 0,
        consumed: false,
        state: AuthoredAllocationState::Active,
    }
}

pub(super) const fn switch_extent(word_10: u16) -> i16 {
    word_10.wrapping_shl(8).cast_signed()
}

impl Level1MissionState {
    /// Selected normalized conformance profile: single-player, outdoor,
    /// ordinary/non-secret objective, speech disabled, and no CD lookup.
    /// Selection is explicit and fail-closed because the owner package does
    /// not serialize the speech/CD inputs.
    /// remc2's `PresentObjective` clears the pending phase, installs the
    /// 200-tick textbox, and prepares sound 61 for every objective after row
    /// zero. It does not request the old objective palette effect in this
    /// profile.
    pub(super) fn service_objective_presentation_normalized_speech_disabled(
        &mut self,
        player_position: Position,
    ) {
        if self.objective_presentation_phase == 0 || self.objective_presentation_palette_mod < 3 {
            return;
        }
        self.objective_presentation_phase = 0;
        self.objective_textbox_ticks = 200;
        if self.current_stage != 0 {
            mark_source_audio_call(SourceAudioCallTag::ObjectiveAnnouncementNoSpeech);
            self.events.push(Level1MissionEvent::MissionSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::ObjectiveAnnouncement,
                sound_id: OBJECTIVE_ANNOUNCEMENT_SOUND,
                source_entity_index: 0,
                position: player_position,
                random_state: self.global_rng,
            });
        }
    }

    /// Advance remc2's frame-level palette state. `PaletteChanges_47760` runs
    /// once before input/entity dispatch, independently from the number of
    /// source-entity passes in that rendered frame.
    pub fn advance_exit_palette_frame(&mut self) {
        self.objective_presentation_palette_mod = self
            .objective_presentation_palette_mod
            .saturating_add(1)
            .min(3);
        match self.exit_palette_submode {
            LEVEL1_PALETTE_HIT_REQUEST => {
                self.begin_palette_fade_back(LEVEL1_PALETTE_EFFECT_HIT);
            }
            LEVEL1_PALETTE_SLOWING_REQUEST => {
                self.begin_palette_fade_back(LEVEL1_PALETTE_EFFECT_SLOWING);
            }
            EXIT_PALETTE_ENTRY_FLASH_REQUEST => {
                self.begin_palette_fade_back(EXIT_PALETTE_EFFECT_ENTRY_FLASH);
            }
            PLAYER_BANISHED_PALETTE_REQUEST => {
                self.begin_palette_fade_back(PLAYER_BANISHED_PALETTE_EFFECT);
            }
            EXIT_PALETTE_FADE_BACK => {
                if self.exit_palette_fade_started {
                    self.exit_palette_step = self.exit_palette_step.saturating_add(1).min(4);
                } else {
                    self.exit_palette_fade_started = true;
                }
                self.exit_palette_effect = self.exit_palette_fade_effect;
                self.exit_palette_weight = 4_u8.saturating_sub(self.exit_palette_step);
                self.exit_palette_denominator = 4;
                if self.exit_palette_step == 4 {
                    self.exit_palette_submode = EXIT_PALETTE_NONE;
                    self.exit_palette_effect = EXIT_PALETTE_EFFECT_NONE;
                    self.exit_palette_weight = 0;
                    self.exit_palette_denominator = 0;
                    self.exit_palette_fade_started = false;
                    self.exit_palette_fade_effect = EXIT_PALETTE_EFFECT_NONE;
                }
            }
            LEVEL1_PALETTE_OBJECTIVE_REQUEST => {
                self.exit_palette_submode = LEVEL1_PALETTE_OBJECTIVE_FADE;
                self.exit_palette_effect = LEVEL1_PALETTE_EFFECT_OBJECTIVE;
                self.exit_palette_weight = 16;
                self.exit_palette_denominator = 16;
                self.exit_palette_step = 0;
                self.exit_palette_fade_started = false;
                self.exit_palette_fade_effect = LEVEL1_PALETTE_EFFECT_OBJECTIVE;
            }
            LEVEL1_PALETTE_OBJECTIVE_FADE => {
                if self.exit_palette_fade_started {
                    self.exit_palette_step = self.exit_palette_step.saturating_add(1).min(16);
                } else {
                    self.exit_palette_fade_started = true;
                }
                self.exit_palette_effect = LEVEL1_PALETTE_EFFECT_OBJECTIVE;
                self.exit_palette_weight = 16_u8.saturating_sub(self.exit_palette_step);
                self.exit_palette_denominator = 16;
                if self.exit_palette_step == 16 {
                    self.exit_palette_submode = EXIT_PALETTE_NONE;
                    self.exit_palette_effect = EXIT_PALETTE_EFFECT_NONE;
                    self.exit_palette_weight = 0;
                    self.exit_palette_denominator = 0;
                    self.exit_palette_fade_started = false;
                    self.exit_palette_fade_effect = EXIT_PALETTE_EFFECT_NONE;
                }
            }
            EXIT_PALETTE_BLACK_REQUEST => {
                self.exit_palette_submode = EXIT_PALETTE_FADE_TO_BLACK;
                self.exit_palette_effect = EXIT_PALETTE_EFFECT_NONE;
                self.exit_palette_weight = 0;
                self.exit_palette_denominator = 28;
                self.exit_palette_step = 0;
                self.exit_palette_fade_started = false;
            }
            EXIT_PALETTE_FADE_TO_BLACK => {
                if self.exit_palette_fade_started {
                    self.exit_palette_step = self.exit_palette_step.saturating_add(1).min(28);
                } else {
                    self.exit_palette_fade_started = true;
                }
                self.exit_palette_effect = EXIT_PALETTE_EFFECT_BLACK;
                self.exit_palette_weight = self.exit_palette_step;
                self.exit_palette_denominator = 28;
                if self.exit_palette_step == 28 {
                    self.exit_palette_submode = EXIT_PALETTE_NONE;
                    self.exit_palette_fade_started = false;
                }
            }
            _ => {}
        }
    }

    pub(super) fn begin_palette_fade_back(&mut self, effect: u8) {
        self.exit_palette_submode = EXIT_PALETTE_FADE_BACK;
        self.exit_palette_effect = effect;
        self.exit_palette_weight = 4;
        self.exit_palette_denominator = 4;
        self.exit_palette_step = 0;
        self.exit_palette_fade_started = false;
        self.exit_palette_fade_effect = effect;
    }

    /// Materialize the exact effective VGA palette for the current Level 1
    /// palette state. Input and output are RGB6 bytes; callers may expand each
    /// channel by four for SDL/Unity RGB8 upload.
    #[must_use]
    pub fn effective_palette_rgb6(&self, original: &[u8; 768]) -> [u8; 768] {
        let mut flashed = [0_u8; 768];
        if self.exit_palette_effect == EXIT_PALETTE_EFFECT_NONE {
            return *original;
        }
        for index in 1..256 {
            let offset = index * 3;
            let red = i32::from(original[offset]);
            let green = i32::from(original[offset + 1]);
            let blue = i32::from(original[offset + 2]);
            let (effect_red, effect_green, effect_blue) = match self.exit_palette_effect {
                EXIT_PALETTE_EFFECT_ENTRY_FLASH => (
                    (blue + 48).clamp(0, 63),
                    (green + 32).clamp(0, 63),
                    (blue + 32).clamp(0, 63),
                ),
                EXIT_PALETTE_EFFECT_BLACK => (0, 0, 0),
                LEVEL1_PALETTE_EFFECT_HIT => ((red + 40).clamp(0, 63), green, blue),
                LEVEL1_PALETTE_EFFECT_SLOWING => {
                    let offset = (-56_i32 * i32::from(self.exit_palette_count)) >> 8;
                    (
                        (red + offset).clamp(0, 63),
                        green,
                        (blue + offset).clamp(0, 63),
                    )
                }
                LEVEL1_PALETTE_EFFECT_OBJECTIVE => (
                    (red + 48).clamp(0, 63),
                    (green + 48).clamp(0, 63),
                    (blue + 48).clamp(0, 63),
                ),
                PLAYER_BANISHED_PALETTE_EFFECT => {
                    let grayscale = (red + green + blue) / 3;
                    (grayscale, grayscale, grayscale)
                }
                _ => (red, green, blue),
            };
            let denominator = i32::from(self.exit_palette_denominator.max(1));
            let weight = i32::from(self.exit_palette_weight);
            flashed[offset] = u8::try_from(red + (effect_red - red) * weight / denominator)
                .expect("red RGB6 channel");
            flashed[offset + 1] =
                u8::try_from(green + (effect_green - green) * weight / denominator)
                    .expect("green RGB6 channel");
            flashed[offset + 2] = u8::try_from(blue + (effect_blue - blue) * weight / denominator)
                .expect("blue RGB6 channel");
        }
        flashed
    }

    #[must_use]
    pub const fn palette_count(&self) -> i16 {
        self.exit_palette_count
    }

    #[must_use]
    pub const fn exit_sequence_owns_player_action(&self) -> bool {
        self.exit_sequence_active || self.exit_sequence_complete
    }

    /// Dispatch remc2 player action 12 at the player's source-arena slot.
    /// Palette advancement is deliberately separate because the source runs
    /// it once per rendered frame, before any entity update.
    pub fn advance_exit_sequence<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &mut FlightState,
        context: &mut FlightContext,
        camera_fov: &mut i16,
    ) {
        let phase_before = self.exit_sequence_phase;
        let mut sequence = crate::world::portals::LevelExitSequence {
            ordinary_exit_route: crate::world::portals::OrdinaryExitRoute::CampaignMap,
            active: self.exit_sequence_active,
            complete: self.exit_sequence_complete,
            phase: self.exit_sequence_phase,
            timer: self.exit_sequence_timer,
            trigger_entity_index: 0,
            portal_entity_index: self.exit_target_source_entity_index,
            portal_valid: self.exit_target_valid,
            end_sequence: self.exit_end_sequence_flag,
            player_status_flags: self.exit_player_status_flags,
            palette_submode: self.exit_palette_submode,
            last_movement: match self.exit_last_movement_resolution {
                EXIT_MOVEMENT_ACCEPTED => crate::world::portals::ExitMovementResolution::Accepted,
                EXIT_MOVEMENT_REDIRECTED => {
                    crate::world::portals::ExitMovementResolution::Redirected
                }
                EXIT_MOVEMENT_REJECTED => crate::world::portals::ExitMovementResolution::Rejected,
                _ => crate::world::portals::ExitMovementResolution::NotAttempted,
            },
            display_blank: self.exit_display_blank,
            blur_mode: self.exit_blur_mode,
            result_code: self.exit_result_code,
            camera_fov: *camera_fov,
        };
        let portal_position = self
            .actors
            .iter()
            .find(|actor| {
                actor.source_entity_index == self.exit_target_source_entity_index
                    && actor.active
                    && actor.class == EXIT_TARGET_CLASS
                    && matches!(
                        actor.model,
                        EXIT_TARGET_MODEL_PRIMARY | EXIT_TARGET_MODEL_ALTERNATE
                    )
            })
            .map(|actor| actor.position);
        let effects = sequence.advance(
            world,
            FlightProfile::OUTDOOR,
            player,
            context,
            portal_position,
        );

        self.exit_sequence_active = sequence.active;
        self.exit_sequence_complete = sequence.complete;
        self.exit_sequence_phase = sequence.phase;
        self.exit_sequence_timer = sequence.timer;
        self.exit_result_code = sequence.result_code;
        self.exit_target_source_entity_index = sequence.portal_entity_index;
        self.exit_target_valid = sequence.portal_valid;
        self.exit_end_sequence_flag = sequence.end_sequence;
        self.exit_player_status_flags = sequence.player_status_flags;
        self.exit_palette_submode = sequence.palette_submode;
        self.exit_last_movement_resolution = sequence.last_movement as u8;
        self.exit_display_blank = sequence.display_blank;
        self.exit_blur_mode = sequence.blur_mode;
        *camera_fov = sequence.camera_fov;

        if phase_before == 0
            && let Some(actor) = self
                .actors
                .iter_mut()
                .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar && actor.collected)
        {
            actor.state_value = 0;
        }
        for effect in effects {
            match effect {
                crate::world::portals::LevelExitEffect::PrepareSound { sound_id, position } => {
                    if sound_id == EXIT_SWITCH_SOUND {
                        mark_source_audio_call(SourceAudioCallTag::ExitSequenceSwitch);
                    } else {
                        mark_exit_acceleration_source_call();
                    }
                    self.events.push(Level1MissionEvent::MissionSound {
                        #[cfg(test)]
                        audio_site: if sound_id == EXIT_SWITCH_SOUND {
                            crate::MissionAudioSite::ExitSequenceSwitch
                        } else if self.exit_sequence_phase == 7 {
                            crate::MissionAudioSite::ExitAccelerationPhase6
                        } else {
                            crate::MissionAudioSite::ExitAccelerationPhase8
                        },
                        sound_id,
                        source_entity_index: player.entity_index,
                        position,
                        random_state: self.global_rng,
                    });
                }
                crate::world::portals::LevelExitEffect::Completed { result_code } => {
                    self.events
                        .push(Level1MissionEvent::ExitSequenceCompleted { result_code });
                }
            }
        }
    }

    #[must_use]
    pub fn secured_mana_percent(&self) -> i32 {
        if !self.castle_exists || self.global_mana_denominator <= 0 {
            return 0;
        }
        100 * self.secured_mana_component.saturating_add(self.castle_mana)
            / self.global_mana_denominator
    }

    pub(super) fn evaluate_objective(
        &mut self,
        player: Position,
        archers_present_at_update_start: bool,
        fireflies_present_at_update_start: bool,
    ) {
        if self.objective_pause != 0 {
            self.objective_pause -= 1;
            return;
        }

        // remc2's type-0 castle/mana predicate is the one Level 1 objective
        // that may complete before it becomes the current presentation row.
        if self.objective_states[3] == 1
            && self.castle_exists
            && self.secured_mana_percent() >= i32::from(LEVEL1_CASTLE_MANA_PERCENT)
        {
            self.objective_states[3] = 2;
        }

        let completed_stage = self.current_stage;
        let complete = match completed_stage {
            0 => positions_within_xy(player, LEVEL1_FIRST_WAYPOINT, LEVEL1_REACH_TOLERANCE),
            1 => positions_within_xy(player, LEVEL1_SECOND_WAYPOINT, LEVEL1_REACH_TOLERANCE),
            2 => !archers_present_at_update_start,
            3 => self.objective_states[3] == 2,
            4 => !fireflies_present_at_update_start,
            _ => false,
        };
        if !complete {
            return;
        }

        self.objective_states[usize::from(completed_stage)] = 2;
        self.current_stage = self
            .objective_states
            .iter()
            .position(|state| *state == 1)
            .map_or(5, |index| {
                u8::try_from(index).expect("five Level 1 objectives")
            });
        self.objective_presentation_phase = 1;
        if self.current_stage >= 5 {
            self.current_text_selector = 53;
            self.level_completed = true;
            self.events.push(Level1MissionEvent::LevelCompleted);
        } else {
            self.current_text_selector = 48 + self.current_stage;
        }
        self.events.push(Level1MissionEvent::ObjectiveAdvanced {
            completed_stage,
            text_selector: self.current_text_selector,
        });
    }

    pub(super) fn step_switch_slot_in_world<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_slot: u16,
    ) {
        self.step_switch_slot_with_world(Some(world), player, source_slot);
    }

    pub(super) fn step_switch_slot_with_world(
        &mut self,
        world: Option<&dyn FlightWorld>,
        player: &FlightState,
        source_slot: u16,
    ) {
        let Some(index) = self.authored_allocations.iter().position(|allocation| {
            allocation.kind == 11
                && allocation.source_entity_index == source_slot
                && allocation.state == AuthoredAllocationState::Active
        }) else {
            return;
        };
        let allocation = self.authored_allocations[index];
        let (model, action) = self
            .arena
            .slots
            .get(usize::from(source_slot))
            .filter(|record| record.class == 11)
            .map_or(
                (allocation.subtype as u8, allocation.subtype as u8),
                |record| (record.model, record.action),
            );
        let phase = allocation.phase;
        let mut target_group = None;
        let mut consume_group = true;
        let mut disable_self = true;
        let mut objective_switch = false;

        match (model, action) {
            // `AddSwitch0B_00_6F030`: overlap is the positive comparator.
            (0, 0) if phase & 7 == 0 => {
                if self.shared_switch_overlap_matches(index, player, true) {
                    target_group = Some(allocation.stage_tag);
                }
            }
            // `CheckpointArrived_6F070`: the same helper with inverted
            // polarity, so the strict boundary is a model-1 match.
            (1, 1) if phase & 7 == 0 => {
                if self.shared_switch_overlap_matches(index, player, false) {
                    target_group = Some(allocation.stage_tag);
                }
            }
            // Level-completion switch body `AddSwitch0B_04_6F150`.
            (4, 4) if self.level_completed => {
                target_group = Some(allocation.stage_tag);
            }
            // Objective switch body `AddSwitch0B_20_6F1C0`. The authored
            // stage tag identifies the completed Level 1 objective without
            // coupling dispatch to a feature-table index.
            (32, 32) => {
                let objective = match allocation.stage_tag {
                    2 => Some(0),
                    3 => Some(1),
                    5 => Some(2),
                    6 => Some(3),
                    _ => None,
                };
                if objective.is_some_and(|objective| self.objective_states[objective] == 2) {
                    target_group = Some(allocation.stage_tag);
                    objective_switch = true;
                }
            }
            // `sub_6F100`: non-overlap broadcasts without consuming the
            // authored group and arms the ten-tick overlap cooldown.
            (3, 3) => {
                consume_group = false;
                disable_self = false;
                if self.authored_allocations[index].state_timer == 0 {
                    if phase & 7 == 0 && self.shared_switch_overlap_matches(index, player, false) {
                        target_group = Some(allocation.stage_tag);
                        self.authored_allocations[index].state_timer = 10;
                    }
                } else if source_entities_overlap_xy(
                    allocation.position,
                    switch_extent(allocation.word_10),
                    switch_extent(allocation.word_10),
                    player.position,
                    PLAYER_COLLISION_HALF_WIDTH,
                    PLAYER_COLLISION_HALF_WIDTH,
                ) {
                    self.authored_allocations[index].state_timer -= 1;
                }
            }
            // Class-11/model-16 action 16 (`sub_6F480`): model-3 heads occupy
            // the family list while alive. Action-232 body nodes are omitted,
            // but pre-kill changes them to action 29, so the countdown cannot
            // begin until the complete dying chain has left the list.
            (16, 16) => {
                let model_three_present = self.actors.iter().any(|actor| {
                    actor.kind == Level1ActorKind::MultipartHead && actor.active && actor.life >= 0
                }) || self.multipart_segments.iter().any(|segment| {
                    segment.active
                        && segment.life >= 0
                        && segment.action != MULTIPART_SEGMENT_ACTION
                });
                if !model_three_present {
                    let timer = self.authored_allocations[index].state_timer;
                    if timer == 0 {
                        self.authored_allocations[index].state_timer = 16;
                    } else if timer == 1 {
                        target_group = Some(allocation.stage_tag);
                        self.emit_switch_sound(model, allocation);
                    } else {
                        self.authored_allocations[index].state_timer -= 1;
                    }
                }
            }
            // `AddSwitch0B_11_6F4A0` passes model 4 to `sub_6F300`.
            // `UpdateEntities_57730` rebuilds that class-5 list once before
            // ascending source dispatch, so a live authored, imported, or
            // house-spawned Archer freezes (but does not reset) the counter.
            (17, 17) if !self.archers_present_at_turn_start => {
                let timer = self.authored_allocations[index].state_timer;
                if timer == 0 {
                    self.authored_allocations[index].state_timer = 16;
                } else if timer == 1 {
                    target_group = Some(allocation.stage_tag);
                    self.emit_switch_sound(model, allocation);
                } else {
                    self.authored_allocations[index].state_timer -= 1;
                }
            }
            (12, 12)
                if !self.exit_sequence_active && !self.exit_sequence_complete && phase & 7 == 0 =>
            {
                let switch_half_width = self
                    .actors
                    .iter()
                    .find(|actor| actor.kind == Level1ActorKind::ExitSwitch)
                    .map_or(0, |actor| actor.collision_half_width);
                if source_entities_overlap_xy(
                    player.position,
                    PLAYER_COLLISION_HALF_WIDTH,
                    PLAYER_COLLISION_HALF_WIDTH,
                    allocation.position,
                    switch_half_width,
                    switch_half_width,
                ) {
                    self.exit_sequence_active = true;
                    self.exit_sequence_phase = 0;
                    self.exit_sequence_timer = 0;
                    self.exit_player_action = EXIT_PLAYER_ACTION;
                    self.exit_target_source_entity_index = self
                        .actors
                        .iter()
                        .find(|actor| {
                            actor.kind == Level1ActorKind::ExitTarget
                                && actor.active
                                && actor.class == EXIT_TARGET_CLASS
                                && matches!(
                                    actor.model,
                                    EXIT_TARGET_MODEL_PRIMARY | EXIT_TARGET_MODEL_ALTERNATE
                                )
                        })
                        .map_or(0, |actor| actor.source_entity_index);
                    self.exit_target_valid = self.exit_target_source_entity_index != 0;
                    // `InitSwitchChainZaxisAndSound_6F850` resolves the
                    // overlapping model-0 player and passes that matched
                    // entity to PrepareEventSound. The exit switch is only
                    // the trigger; the immediate sound belongs to the player.
                    mark_source_audio_call(SourceAudioCallTag::ExitOverlapSwitch);
                    self.events.push(Level1MissionEvent::MissionSound {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::ExitOverlap,
                        sound_id: EXIT_SWITCH_SOUND,
                        source_entity_index: player.entity_index,
                        position: player.position,
                        random_state: self.global_rng,
                    });
                    self.events.push(Level1MissionEvent::ExitSequenceStarted);
                    if let Some(target) = self
                        .actors
                        .iter_mut()
                        .find(|actor| actor.kind == Level1ActorKind::ExitTarget)
                    {
                        target.visible = true;
                    }
                    self.mark_allocation_pending_delete(allocation.authored_index);
                }
            }
            _ => {}
        }

        if let Some(group) = target_group {
            self.activate_group_with_consume_impl(world, group, consume_group);
            if objective_switch {
                self.objective_pause = 1;
            }
            if disable_self {
                self.mark_allocation_pending_delete(allocation.authored_index);
            }
        }
        self.authored_allocations[index].phase =
            self.authored_allocations[index].phase.wrapping_add(1);
        self.arena.slots[usize::from(source_slot)].phase = self.authored_allocations[index].phase;
    }

    pub(super) fn shared_switch_overlap_matches(
        &mut self,
        allocation_index: usize,
        player: &FlightState,
        expected_overlap: bool,
    ) -> bool {
        let allocation = self.authored_allocations[allocation_index];
        let extent = switch_extent(allocation.word_10);
        let overlap = source_entities_overlap_xy(
            allocation.position,
            extent,
            extent,
            player.position,
            PLAYER_COLLISION_HALF_WIDTH,
            PLAYER_COLLISION_HALF_WIDTH,
        );
        if overlap != expected_overlap {
            return false;
        }
        true
    }

    pub(super) fn emit_switch_sound(&mut self, model: u8, allocation: AuthoredAllocation) {
        mark_source_audio_call(match model {
            16 => SourceAudioCallTag::CountdownSwitchModel16,
            17 => SourceAudioCallTag::CountdownSwitchModel17,
            _ => unreachable!("only model-16/17 countdown switches emit this source call"),
        });
        self.events.push(Level1MissionEvent::MissionSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::CountdownSwitch,
            sound_id: EXIT_SWITCH_SOUND,
            source_entity_index: allocation.source_entity_index,
            position: allocation.position,
            random_state: self.global_rng,
        });
    }

    pub(super) fn activate_group(&mut self, group: i16) {
        self.activate_group_with_consume_impl(None, group, true);
    }

    pub(super) fn activate_group_with_consume_impl(
        &mut self,
        world: Option<&dyn FlightWorld>,
        group: i16,
        consume: bool,
    ) {
        // `sub_4A1E0` starts with `sub_49F90`: disabled rows are reclaimed in
        // ascending source-slot order, then free/replaceable chains are
        // rebuilt by a descending 999..1 scan before the stage broadcast and
        // authored-table constructor scan.
        self.cleanup_pending_allocations();
        self.arena.pool.rebuild_free_stack();
        self.source_pool_rebuild_count = self.source_pool_rebuild_count.wrapping_add(1);
        self.stage_group_broadcasts.push(group);
        if group == 7 {
            // remc2's kind-7 activation flag is serviced by the class-5
            // stage pre-pass before the following ascending source turn.
            self.group_7_villager_release_pending = true;
        }
        let activating = self
            .authored_allocations
            .iter()
            .enumerate()
            .filter_map(|(index, allocation)| {
                (allocation.activation_group == group
                    && !allocation.consumed
                    && matches!(
                        allocation.state,
                        AuthoredAllocationState::Dormant | AuthoredAllocationState::Released
                    ))
                .then_some(index)
            })
            .collect::<Vec<_>>();
        for index in activating {
            if self.authored_allocations[index].kind == 5
                && class_5_counts_toward_census(self.authored_allocations[index].subtype)
            {
                self.class_5_census = self.class_5_census.wrapping_add(1);
            }
            let authored_index = self.authored_allocations[index].authored_index;
            let source_entity_index =
                self.allocate_source_slot(SourceOccupant::Authored(authored_index));
            if consume {
                self.authored_allocations[index].consumed = true;
            }
            let Some(source_entity_index) = source_entity_index else {
                // Every remc2 authored constructor returns immediately when
                // `NewEvent_4A050` cannot allocate. Consumption and census
                // still occur after that constructor call in `sub_4A1E0`.
                continue;
            };
            self.authored_allocations[index].source_entity_index = source_entity_index;
            self.authored_allocations[index].state = AuthoredAllocationState::Active;
            let actor_shape = self
                .actors
                .iter()
                .find(|actor| actor.authored_index == authored_index)
                .map(|actor| (actor.class, actor.model, actor.action));
            let authored_shape = authored_source_shape(self.authored_allocations[index]);
            let (class, model, action) = actor_shape.unwrap_or(authored_shape);
            let record = &mut self.arena.slots[usize::from(source_entity_index)];
            record.active = true;
            record.class = class;
            record.model = model;
            record.action = action;
            record.phase = source_entity_index as u8;
            record.entity_rng = source_entity_index.wrapping_add(self.global_rng as u16);
            record.control_flags = 8;
            if self.construct_authored_group_entity(world, index, source_entity_index) {
                continue;
            }
            let Some(actor) = self
                .actors
                .iter_mut()
                .find(|actor| actor.authored_index == authored_index)
            else {
                continue;
            };
            actor.source_entity_index = source_entity_index;
            actor.active = true;
            actor.owner_id = if actor.class == 11 {
                self.authored_allocations[index].stage_tag
            } else {
                source_entity_index.cast_signed()
            };
            if matches!(
                actor.kind,
                Level1ActorKind::Archer | Level1ActorKind::Firefly | Level1ActorKind::MultipartHead
            ) {
                let model_counter = &mut self.model_phase_counters[usize::from(actor.model)];
                actor.phase = *model_counter;
                *model_counter = model_counter.wrapping_add(1);
                let seed = source_entity_index.wrapping_add(self.global_rng as u16);
                actor.entity_rng = next_rng16(seed);
                let heading = ((actor.entity_rng & 0x07ff) as i16).wrapping_sub(1);
                actor.yaw = heading;
                actor.desired_heading = heading;
                actor.actual_speed = if actor.kind == Level1ActorKind::MultipartHead {
                    MULTIPART_INITIAL_SPEED
                } else {
                    actor.min_speed
                };
                if actor.kind == Level1ActorKind::Firefly {
                    // The Level 1 row-8 stage variable broadcasts subtype 19
                    // to kind 1 at destination (242,184). `sub_12330` replaces
                    // constructor action 153 before the first dispatch.
                    actor.action = FIREFLY_STAGE_ACTION;
                    actor.stage_var_1 = 8;
                    actor.stage_var_2 = 1;
                    actor.attack_substate = 0;
                    actor.state_value = 0;
                }
            } else if actor.kind == Level1ActorKind::Tree {
                let birth = crate::world::scenery::trees::tree_birth(
                    source_entity_index,
                    source_entity_index.wrapping_add(self.global_rng as u16),
                    actor.position,
                );
                actor.state_value = birth.state_value;
                actor.max_life = TREE_LIFE;
                actor.life = TREE_LIFE;
                actor.position = birth.position;
                actor.entity_rng = birth.rng;
                actor.render_parameter_index = Some(birth.particle);
                actor.base_tmap = Some(birth.base_tmap);
            } else if actor.kind == Level1ActorKind::Stone {
                // `AddStone_4AD70` keeps NewEvent's 300 life and stores the
                // slot-modulo-eleven phase counter before selecting row 79.
                actor.state_value = i32::from(source_entity_index % 11);
                actor.max_life = 300;
                actor.life = 300;
                actor.render_parameter_index = Some(STONE_RENDER_INDEX);
                actor.base_tmap = Some(STONE_BASE_TMAP);
            } else if actor.kind == Level1ActorKind::CheckpointSmokeEmitter {
                // `ArriveCheckpoint_4EB50`: two entity-local RNG advances
                // select the 800..899 lifetime and 0..16 inherited speed.
                let mut rng = next_rng16(source_entity_index.wrapping_add(self.global_rng as u16));
                actor.max_life = i32::from(rng % 0x64).wrapping_add(CHECKPOINT_EMITTER_MIN_LIFE);
                actor.life = actor.max_life;
                rng = next_rng16(rng);
                actor.entity_rng = rng;
                actor.actual_speed =
                    i16::try_from(rng % 0x11).expect("checkpoint emitter speed fits i16");
                actor.visible = false;
            } else if actor.kind == Level1ActorKind::SpeedSpellJar {
                // `NewEvent_4A050` initializes byte_0x3E from the allocated
                // source slot. This holder does not run a creature
                // constructor that replaces that phase.
                actor.phase = source_entity_index.to_le_bytes()[0];
            }
            let record = &mut self.arena.slots[usize::from(source_entity_index)];
            record.action = actor.action;
            record.phase = actor.phase;
            record.entity_rng = actor.entity_rng;
            let multipart_head = (actor.kind == Level1ActorKind::MultipartHead)
                .then_some((actor.authored_index, actor.source_entity_index));
            if let Some((head_authored_index, head_source_entity_index)) = multipart_head {
                self.construct_multipart_segments(head_authored_index, head_source_entity_index);
            }
        }
    }
}
