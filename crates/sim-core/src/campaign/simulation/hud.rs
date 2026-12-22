use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::CanonicalRuntimeState;
use crate::native_world::{
    CampaignSelection, EntitySnapshot, SPELL_TIER_THRESHOLDS, CampaignHudSnapshot,
    CampaignHudSpellSlot, ArenaObjectKind, CampaignSpellState, Mc2Simulation,
    NativeWorldError, Result, campaign_hud_palette_indices, day_player_panel_selector,
    day_spell_draw_admitted, source_target,
};

impl Mc2Simulation {
    /// Build the generation-bound Day HUD projection from the live shared
    /// spell/session state. Unknown hand selectors and broken parent links are
    /// rejected so presentation cannot fall back to a neighboring asset row.
    pub(crate) fn help_enabled(&self) -> bool {
        self.session
            .state
            .live
            .core
            .context
            .spell_fire
            .as_ref()
            .is_some_and(|fire| fire.help_enabled)
    }

    pub(crate) fn set_help_enabled(&mut self, enabled: bool) {
        if let Some(fire) = self.session.state.live.core.context.spell_fire.as_mut() {
            fire.help_enabled = enabled;
        }
    }

    /// The same source sub_68D50/Castle exception used by HUD hint41 and
    /// the spell-menu cycle. This read never activates or reprices a holder.
    pub(super) fn spell_help_unavailable(
        &self,
        holder: &EntitySnapshot,
        family: u8,
    ) -> Result<bool> {
        let live = &self.session.state.live;
        spell_help_unavailable(&live.arena, &live.shared_spells, holder, family)
    }

    /// Source88D40 reads the raw enabled relation independently of the
    /// semantic actor's acquisition validity. Broken Castle ownership refuses
    /// this optional binding rather than inventing affordable menu tiers.
    pub(crate) fn spell_menu_help(&self, family: u8) -> Option<sim_session::SpellMenuHelp> {
        let live = &self.session.state.live;
        let map_type = self.canonical_terrain().map_type().id();
        let title_records = crate::spell_activation::spell_menu_title_records(family, map_type)?;
        let player = live.shared_spells.local_player();
        let index = usize::from(family);
        let holder_slot = *player.enabled_spell_holders.get(index)?;
        let holder = if holder_slot != 0 {
            Some(
                source_target::status_parent(
                    &live.arena,
                    source_target::Context {
                        spells: Some(&live.shared_spells),
                        ..Default::default()
                    },
                    holder_slot,
                )
                .ok()??,
            )
        } else {
            None
        };
        let castle = source_target::status_castle(
            &live.arena,
            &live.shared_spells,
            live.shared_spells.player_entity(),
        )
        .ok()?;
        let castle = castle.filter(|row| row.index != 0);
        let castle_mana = castle.as_ref().map(|row| row.mana);
        Some(sim_session::SpellMenuHelp {
            is_standard: holder_slot != 0 && (family != 25 || map_type == 2),
            title_records,
            castle_blocked: std::array::from_fn(|tier| {
                let required =
                    crate::spell_activation::spell_tier_profile(family, tier as u8)
                        .expect("validated physical family and tier")
                        .mana_regen;
                !live.shared_spells.debug_free_casting
                    && required != 0 && castle_mana.is_none_or(|mana| mana < required)
            }),
            mana_unavailable: match holder.as_ref() {
                Some(holder) => self.spell_help_unavailable(holder, family).ok()?,
                None => false,
            },
            // Every retained source definition has byte_0 != 0; only the
            // explicit Cave-family rule changes DrawSpellMenu's admission.
            definition_enabled: family != 25 || map_type == 2,
            blink_hidden: holder.as_ref().is_some_and(|row| {
                !day_spell_draw_admitted(
                    row.model,
                    row.active_value,
                    self.session.state.scratch.day_hud_color_phase_1,
                )
            }),
            discovered: player.spell_enabled_flags[index] != 0
                || player.acquired_spell_flags[index] != 0,
            tier_mana_costs: std::array::from_fn(|tier| {
                // Use the holder's same source profile: the live Castle stage
                // belongs to its typed root, not the raw NewEvent shadow.
                live.shared_spells
                    .source_spell_profile(&live.arena, family, tier as u8, player.entity_index)
                    .expect("validated physical family and tier")
                    .max_mana
            }),
            experience: player.persistent_spell_experience[index]
                .wrapping_add(player.runtime_spell_experience[index]),
            experience_thresholds: SPELL_TIER_THRESHOLDS[index],
            selected_tier: player.family_selected_tiers[index],
        })
    }

    pub fn day_hud(&self) -> Result<CampaignHudSnapshot> {
        self.day_hud_for(CampaignSelection::LEVEL2)
    }

    pub fn day_hud_for(&self, selection: CampaignSelection) -> Result<CampaignHudSnapshot> {
        self.validate_campaign_presentation_selection(selection)?;
        let local_player_slot = self.session.state.live.core.runtime.local_player_slot;
        let local_player = &self.session.state.live.shared_spells.local_player;
        let local_entity = &self.session.state.live.shared_spells.player_entity;
        if local_player.slot != local_player_slot
            || local_player.entity_index != self.session.state.live.core.state.entity_index
            || local_entity.index != self.session.state.live.core.state.entity_index
        {
            return Err(NativeWorldError::new(
                "Level 2 Day HUD local player/entity relation is invalid",
            ));
        }

        let global_mana_denominator = self.session.state.live.arena.owner_mana_global();
        if global_mana_denominator <= 0 {
            return Err(NativeWorldError::new(
                "Level 2 Day HUD global mana denominator is not positive",
            ));
        }

        let local_player_color_index = local_player.player_color_index();
        let [
            mana_palette_index,
            mana_max_palette_index,
            life_palette_index,
        ] = campaign_hud_palette_indices(
            local_player_color_index,
            self.canonical_terrain().map_type(),
        )?;
        let spell_slot = |raw_spell_selector: i16| -> Result<CampaignHudSpellSlot> {
            if raw_spell_selector < 0 {
                return Ok(CampaignHudSpellSlot::empty(
                    raw_spell_selector,
                    local_player_color_index,
                ));
            }
            let family_index = usize::try_from(raw_spell_selector).map_err(|_| {
                NativeWorldError::new("Level 2 Day HUD spell selector does not fit usize")
            })?;
            let holder_index = *local_player
                .enabled_spell_holders
                .get(family_index)
                .ok_or_else(|| {
                    NativeWorldError::new(format!(
                        "Level 2 Day HUD spell selector {raw_spell_selector} is unknown"
                    ))
                })?;
            if holder_index == 0 {
                return Err(NativeWorldError::new(format!(
                    "Level 2 Day HUD spell selector {raw_spell_selector} has no holder"
                )));
            }
            // sub_5E310 releases the grounded player's holders and replaces
            // their relations with 1 before hiding the dead player (bit 0x20).
            // That death-state marker is not a live spell entity. Preserve a
            // real slot-1 holder during play; only the released state is empty.
            if holder_index == 1 && local_entity.control_flags & 0x20 != 0 {
                return Ok(CampaignHudSpellSlot::empty(-1, local_player_color_index));
            }
            let holder = self
                .session
                .state
                .live
                .shared_spells
                .holders
                .iter()
                .chain(self.session.state.live.shared_spells.pickups().iter())
                .chain(
                    self.session
                        .state
                        .live
                        .shared_spells
                        .dynamic_pickups()
                        .iter(),
                )
                .find(|holder| holder.index == holder_index)
                .ok_or_else(|| {
                    NativeWorldError::new(format!(
                        "Level 2 Day HUD holder {holder_index} is absent"
                    ))
                })?;
            let parent_entity_index = holder.source_spell_parent_entity_index();
            if parent_entity_index != local_entity.index {
                return Err(NativeWorldError::new(format!(
                    "Level 2 Day HUD holder {holder_index} is owned by entity {parent_entity_index}"
                )));
            }
            let level_text_selector = u8::try_from(holder.level_gate).map_err(|_| {
                NativeWorldError::new(format!(
                    "Level 2 Day HUD holder {holder_index} has an unknown level selector"
                ))
            })?;
            let icon_selector = 123_u16
                .checked_add(u16::from(holder.model))
                .ok_or_else(|| {
                    NativeWorldError::new(format!(
                        "Level 2 Day HUD holder {holder_index} icon selector overflow"
                    ))
                })?;
            let caster_mana = self.session.state.live.shared_spells.player_mana();
            let help_unavailable = self.spell_help_unavailable(holder, holder.model)?;
            Ok(CampaignHudSpellSlot {
                holder_entity_index: holder.index,
                parent_entity_index,
                raw_spell_selector,
                color_index: local_player_color_index,
                model: holder.model,
                tier: holder.level_gate,
                action: holder.action,
                action_marker: holder.action_marker,
                active_value: holder.active_value,
                activation_value: holder.activation_value,
                control_flags: holder.control_flags,
                max_mana: holder.max_mana,
                mana_regen: holder.mana_regen,
                caster_mana,
                frame_selector: if holder.active_value == 0 { 1 } else { 2 },
                icon_selector,
                level_text_selector,
                help_unavailable,
                draw_admitted: day_spell_draw_admitted(
                    holder.model,
                    holder.active_value,
                    self.session.state.scratch.day_hud_color_phase_1,
                ),
            })
        };

        Ok(CampaignHudSnapshot {
            tick: self.campaign_tick(),
            local_player_slot,
            local_player_entity_index: local_entity.index,
            local_player_color_index,
            local_player_active: local_player.active_player_index >= 0 && local_entity.active,
            hit_frame_time_pre_draw: self
                .session
                .state
                .scratch
                .day_hud_hit_frame_time_pre_draw,
            color_phase_1: self.session.state.scratch.day_hud_color_phase_1,
            color_phase_2: self.session.state.scratch.day_hud_color_phase_2,
            local_player_control_flags: local_entity.control_flags,
            local_player_life: local_entity.life,
            local_player_max_life: local_entity.max_life,
            local_player_mana: self.session.state.live.shared_spells.player_mana(),
            local_player_max_mana: local_entity.max_mana,
            global_mana_denominator,
            // DrawTopStatusBar_2D710's direct MSPRD0-0 roots and geometry.
            minimap_panel_selector: 40,
            castle_panel_selector: 54,
            balloon_panel_selector: 54,
            player_panel_selector: self
                .session
                .state
                .scratch
                .day_hud_player_panel_selector,
            player_icon_selector: 43,
            life_mana_icon_selector: 42,
            life_palette_index,
            mana_palette_index,
            mana_max_palette_index,
            left: spell_slot(local_player.left_spell_slot_raw)?,
            right: spell_slot(local_player.right_spell_slot_raw)?,
            nyphur: self.campaign_presentation_opponent(selection)?,
            nyphur_visibility: self.campaign_presentation_visibility(selection)?,
        })
    }

    /// Observational DrawTopStatusBar inputs from this exact live owner.
    /// Stage zero still owns the balloon panel; it does not own Castle bars.
    #[must_use]
    pub fn source_top_status(&self) -> sim_session::SourceTopStatus {
        use sim_session::{SourceBalloonStatus, SourceCastleStatus, SourceTopStatus};
        let live = &self.session.state.live;
        let owner = live.core.state.entity_index;
        let [mana, mana_max, _] = campaign_hud_palette_indices(
            live.shared_spells.local_player.player_color_index(),
            self.canonical_terrain().map_type(),
        )
        .expect("validated current source HUD palette");
        let mut result = SourceTopStatus {
            mana_goal_percent: live.core.runtime.mana_goal_percent,
            goal_palette_index: if self.session.state.scratch.day_hud_color_phase_2 == 0 {
                mana
            } else {
                mana_max
            },
            ..SourceTopStatus::default()
        };
        let Some(castle) = live.arena.castle_for_owner(owner) else {
            return result;
        };
        result.castle = Some(SourceCastleStatus {
            stage: castle.level,
            panel_selector: if castle.level == 0 {
                54
            } else {
                match self.session.state.scratch.source_castle_panel_selector {
                    55 => 55,
                    _ => 41,
                }
            },
            icon_selector: if castle.level == 0 {
                0
            } else {
                u16::from(castle.level) + 43
            },
            life: castle.life,
            max_life: castle.max_life,
            mana: castle.mana,
            max_mana: castle.mana_capacity,
            owner_mana_aggregate: live.arena.owner_mana_aggregate(owner),
        });
        result.balloon_panel_selector =
            match self.session.state.scratch.source_balloon_panel_selector {
                55 => 55,
                _ => 41,
            };
        let count = match castle.level {
            1..=3 => 1,
            4..=5 => 2,
            6..=7 => 3,
            _ => 0,
        };
        result.balloon_icon_selector = 50 + count;
        for index in 0..usize::from(count) {
            let slot = castle.defender_slots[index];
            let Some(child) = live.arena.castle_children().iter().find(|child| {
                slot != 0
                    && child.active
                    && child.source_entity_index == slot
                    && child.source_class == 3
                    && child.model == 3
                    && child.owner_entity_index == owner
                    && live.arena.live_arena_kind(slot)
                        == Some(ArenaObjectKind::CastleDefender)
            }) else {
                continue;
            };
            result.balloons[index] = SourceBalloonStatus {
                present: true,
                life: child.life,
                max_life: child.max_life,
                mana: child.mana,
                max_mana: child.max_mana,
            };
        }
        result
    }

    pub(in crate::native_world) fn sync_day_hud_player_projection(&mut self) {
        let live = &mut self.session.state.live;
        sync_day_hud_player_projection(&mut live.shared_spells, &mut live.core)
    }

    #[must_use]
    pub fn hand_selection_flash_ticks(&self) -> [u8; 2] {
        self.session
            .state
            .live
            .core
            .context
            .hand_selection_flash_ticks
    }

    pub(crate) fn install_initial_hand_selection_flash(
        &mut self,
        ticks: [u8; 2],
    ) -> std::result::Result<(), String> {
        if self.session.state.live.core.state.tick != 0 || ticks.iter().any(|value| *value > 8) {
            return Err("initial source hand-selection flash is invalid".to_owned());
        }
        self.session
            .state
            .live
            .core
            .context
            .hand_selection_flash_ticks = ticks;
        self.session.rebase();
        Ok(())
    }

    pub(crate) fn set_historical_hand_selection_flash(&mut self, historical: bool) {
        self.session
            .state
            .live
            .core
            .context
            .historical_hand_selection_flash = historical;
    }

    pub(crate) fn apply_warm_hand_selection_flash(&mut self, ticks: [u8; 2]) {
        assert!(
            ticks.iter().all(|value| *value <= 8),
            "validated source flash range"
        );
        self.session
            .state
            .live
            .core
            .context
            .hand_selection_flash_ticks = ticks;
    }

    /// Complete the source DrawGameFrame HUD phase after all entity passes.
    /// DrawTopStatus selects the hit panel from the pre-decrement timer, then
    /// decrements only when colorIndex[1] is set.  Store that final panel
    /// decision so repeated ABI reads are idempotent.
    pub(crate) fn configure_source_hud_tail(&mut self, deferred: bool, legacy: bool) {
        self.session.state.scratch.source_hud_tail_deferred = deferred;
        self.session.state.scratch.source_hud_tail_legacy = legacy;
    }

    /// The actual DrawTopStatusBar tail: it runs after objective/menu state is
    /// published, and only the world view with TopBar enabled consumes clocks.
    pub(crate) fn finish_source_hud_frame(&mut self, top_bar: bool) {
        if !top_bar || !matches!(self.player_menu_state(), 0 | 3 | 5 | 9 | 10 | 13) {
            return;
        }
        let live = &mut self.session.state.live;
        let root = live
            .arena
            .castle_for_owner(live.core.state.entity_index)
            .map(|castle| castle.level);
        let phase = self.session.state.scratch.day_hud_color_phase_1 != 0;
        self.session.state.scratch.source_castle_panel_selector =
            if root.is_some_and(|stage| stage != 0) {
                if phase && live.arena.objects.consume_castle_hud_hit_frame() {
                    55
                } else {
                    41
                }
            } else {
                54
            };
        self.session.state.scratch.source_balloon_panel_selector = if root.is_some() {
            let remaining = live.shared_spells.local_player.balloon_hit_frame_time;
            if remaining > 0 && phase {
                let owner = live.shared_spells.local_player.entity_index;
                live.shared_spells.local_player.balloon_hit_frame_time = remaining - 1;
                for player in &mut live.shared_spells.players {
                    if player.entity_index == owner {
                        player.balloon_hit_frame_time = remaining - 1;
                    }
                }
                55
            } else {
                41
            }
        } else {
            54
        };
        self.advance_player_hit_indicator();
    }

    pub(super) fn advance_player_hit_indicator(&mut self) {
        let hit_frame_time = self
            .session
            .state
            .live
            .shared_spells
            .local_player
            .hit_frame_time;
        self.session
            .state
            .scratch
            .day_hud_hit_frame_time_pre_draw = hit_frame_time;
        self.session
            .state
            .scratch
            .day_hud_player_panel_selector = day_player_panel_selector(
            hit_frame_time,
            self.session.state.scratch.day_hud_color_phase_1,
        );
        if hit_frame_time > 0 && self.session.state.scratch.day_hud_color_phase_1 != 0 {
            self.session
                .state
                .live
                .shared_spells
                .set_player_hit_frame_time(hit_frame_time - 1);
        }
        self.sync_day_hud_player_projection();
    }
}

fn spell_help_unavailable(
    arena: &SourceArena,
    spells: &CampaignSpellState,
    holder: &EntitySnapshot,
    family: u8,
) -> Result<bool> {
    let caster = spells.player_entity();
    let caster_mana = spells.player_mana();
    if family == 2 {
        return Ok(caster_mana < holder.max_mana);
    }
    let castle_mana = if holder.mana_regen != 0 {
        source_target::status_castle_mana(arena, spells, caster).map_err(NativeWorldError::new)?
    } else {
        None
    };
    Ok(crate::spell_activation::spell_pulse_admission(
        caster_mana,
        caster.life,
        holder.max_mana,
        holder.mana_regen,
        holder.active_value == holder.activation_value as i16,
        castle_mana,
    ) != crate::spell_activation::SpellPulseAdmission::Allowed)
}

fn sync_day_hud_player_projection(
    spells: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
) {
    let local_player_slot = spells.local_player.slot;
    let turn = spells.local_player.turn;
    let hit_frame_time = spells.local_player.hit_frame_time;
    let balloon_hit_frame_time = spells.local_player.balloon_hit_frame_time;
    if let Some(player) = core
        .players
        .iter_mut()
        .find(|player| player.slot == local_player_slot)
    {
        player.turn = turn;
        player.record[8..12].copy_from_slice(&turn.to_le_bytes());
        player.hit_frame_time = hit_frame_time;
        player.balloon_hit_frame_time = balloon_hit_frame_time;
    }
}
