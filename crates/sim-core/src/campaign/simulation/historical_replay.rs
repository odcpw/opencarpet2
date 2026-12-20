use crate::native_world::Mc2Simulation;

impl Mc2Simulation {
    /// Select the exact pre-fix cave behavior during a verified replay prefix.
    /// Both live and reset baselines retain the policy; no entity is rewritten.
    pub(crate) fn set_replay_legacy_cave_physics(&mut self, historical: bool) {
        self.session.state.live.terrain.set_legacy_cave_interpolation(historical);
        self.session.state.live.arena.objects.set_historical_collector_cave_speed(historical);
        let baseline = std::sync::Arc::make_mut(&mut self.session.baseline);
        baseline.terrain.set_legacy_cave_interpolation(historical);
        baseline.arena.objects.set_historical_collector_cave_speed(historical);
    }

    /// Retain the former view-FOV clearance only during a recorded prefix.
    pub(crate) fn set_replay_legacy_cave_collision_extent(&mut self, historical: bool) {
        self.session.state.live.core.context.historical_cave_collision_extent = historical;
        std::sync::Arc::make_mut(&mut self.session.baseline).core.context.historical_cave_collision_extent = historical;
    }

    pub(crate) fn bind_supplemental_castle_layouts(
        &mut self,
        layouts: std::collections::BTreeMap<u8, crate::spells::castle::source::CastleBuildFootprint>,
    ) {
        if !layouts.is_empty() {
            std::sync::Arc::make_mut(&mut self.session.definition).supplemental_castle_footprints = layouts;
            self.set_historical_castle_economy(false);
        }
    }

    /// Select the old recorded prefix without altering any live Castle row.
    /// Only layouts absent from the original package are toggled.
    pub(crate) fn set_historical_castle_economy(&mut self, historical: bool) {
        self.set_castle_replay_rules(historical, historical);
    }

    pub(crate) fn set_castle_replay_rules(&mut self, historical_targets: bool, historical_layouts: bool) {
        let supplemental = &self.session.definition.supplemental_castle_footprints;
        self.session.state.live.arena.objects
            .set_castle_replay_rules(supplemental, historical_targets, historical_layouts);
        std::sync::Arc::make_mut(&mut self.session.baseline).arena.objects
            .set_castle_replay_rules(supplemental, historical_targets, historical_layouts);
        self.session.baseline_hash = crate::campaign::state::ResetReceipt::from_state(&self.session.baseline);
    }

    pub(crate) fn set_replay_legacy_worm_body_health(&mut self, legacy: bool) {
        self.session.replay_policy.legacy_worm_body_health = legacy;
    }

    pub(crate) fn set_replay_legacy_actor_collision_height(&mut self, historical: bool) {
        self.session.replay_policy.legacy_actor_collision_height = historical;
    }

    pub(crate) fn set_replay_legacy_house_demolition_source_order(&mut self, historical: bool) {
        self.session.replay_policy.legacy_house_demolition_source_order = historical;
    }

    pub(crate) fn set_replay_legacy_goat_audio(&mut self, historical: bool) {
        self.session.replay_policy.legacy_goat_audio = historical;
    }

    pub(crate) fn set_replay_legacy_wind_audio(&mut self, historical: bool) {
        self.session.replay_policy.legacy_wind_audio = historical;
    }

    pub(crate) fn set_replay_legacy_building_audio(&mut self, historical: bool) {
        self.session.replay_policy.legacy_building_audio = historical;
    }

    pub(crate) fn set_replay_legacy_switch_occupancy(&mut self, historical: bool) {
        self.session.replay_policy.legacy_switch_occupancy = historical;
    }

    pub(crate) fn set_replay_legacy_economy_audio(&mut self, historical: bool) {
        self.session.replay_policy.legacy_economy_audio = historical;
    }

    pub(crate) fn set_replay_legacy_possession_audio(&mut self, historical: bool) {
        self.session.replay_policy.legacy_possession_audio = historical;
    }

    pub(crate) fn set_replay_legacy_spell_pickup(&mut self, historical: bool) {
        if !historical && self.session.replay_policy.legacy_spell_pickup {
            // The old slot-75 Speed visitor advanced a typed projection while
            // its raw reset row retained its old phase and terrain height. Do
            // not change the verified prefix at the boundary: defer joining
            // that row until the next live source pass.
            let live = &self.session.state.live;
            let typed = live.shared_spells.pickup(75).filter(|row| {
                row.active && row.class == 15 && row.model == 3 && matches!(row.action, 9 | 10)
            });
            let raw = live.arena.entities.get(75).filter(|row| {
                row.active && row.class == 15 && row.model == 3 && matches!(row.action, 9 | 10)
            });
            self.session.replay_policy.pending_spell_pickup_handoff = typed
                .zip(raw)
                .and_then(|_| live.arena.handle(75));
        } else if historical {
            self.session.replay_policy.pending_spell_pickup_handoff = None;
        }
        self.session.replay_policy.legacy_spell_pickup = historical;
    }

    /// Publish the old visitor's retained state only to the original live
    /// incarnation. A replacement or reclaimed source is never overwritten.
    pub(super) fn reconcile_legacy_spell_pickup(&mut self) -> std::result::Result<(), String> {
        use crate::campaign::source_arena::SourceEntityView;
        let Some(handle) = self.session.replay_policy.pending_spell_pickup_handoff.take() else {
            return Ok(());
        };
        let live = &self.session.state.live;
        let valid_raw = matches!(live.arena.resolve(handle), Some(SourceEntityView::Imported(row))
            if row.class == 15 && row.model == 3 && matches!(row.action, 9 | 10));
        let valid_typed = live.shared_spells.pickup(handle.source_slot).is_some_and(|row| {
            row.active && row.class == 15 && row.model == 3 && matches!(row.action, 9 | 10)
        });
        if valid_raw && valid_typed {
            self.commit_imported_spell_source_projection(handle.source_slot)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub(crate) fn set_replay_legacy_source_results(&mut self, historical: bool) {
        self.session.replay_policy.legacy_source_results = historical;
    }

    pub(crate) fn set_replay_legacy_castle_revival_music(&mut self, historical: bool) {
        self.session.replay_policy.legacy_castle_revival_music = historical;
    }

    pub(crate) fn set_replay_legacy_objective_result(&mut self, historical: bool) {
        self.session.replay_policy.legacy_objective_result = historical;
    }

    pub(crate) fn set_replay_legacy_authored_effect_tiers(&mut self, historical: bool) {
        self.session.replay_policy.legacy_authored_effect_tiers = historical;
    }
}
