//! Policy selection and operation boundaries for verified MC2 replay history.
//!
//! These policies only choose candidate interpretations; the replay owner
//! still verifies every candidate against the complete recorded receipt.

use super::super::{
    GameDefinition, MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT, CastleEconomyHistory, Mc2CampaignBackend, Mc2CampaignReplaySave,
};
use crate::level_definition::{CreatureKind, LevelEntityKind};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HistoryRule {
    Current,
    Legacy,
}

impl HistoryRule {
    fn boundary(self, recorded: Option<usize>, operation_count: usize) -> usize {
        recorded.unwrap_or(match self {
            Self::Current => 0,
            Self::Legacy => operation_count,
        })
    }

    fn marker(self, recorded: Option<usize>, operation_count: usize) -> Option<usize> {
        recorded.or_else(|| match self {
            Self::Current => None,
            Self::Legacy => Some(operation_count),
        })
    }
}

/// Interpretation used only for fields absent from a recorded envelope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ReplayHistoryPolicy {
    economy_audio: HistoryRule,
    possession_audio: HistoryRule,
    switch_occupancy: HistoryRule,
    worm_body_health: HistoryRule,
}

#[derive(Clone, Copy)]
struct HistoryAvailability {
    economy_unmarked: bool,
    possession_unmarked: bool,
    building_unmarked: bool,
    switch_unmarked: bool,
    custom_worm_unmarked: bool,
}

impl ReplayHistoryPolicy {
    /// The observer historically starts with the old audio producers and
    /// current switch/Worm rules; recorded fields always take precedence.
    pub(super) const fn observed() -> Self {
        Self {
            economy_audio: HistoryRule::Legacy,
            possession_audio: HistoryRule::Legacy,
            switch_occupancy: HistoryRule::Current,
            worm_body_health: HistoryRule::Current,
        }
    }

    fn with_audio(economy_audio: HistoryRule, possession_audio: HistoryRule) -> Self {
        Self {
            economy_audio,
            possession_audio,
            ..Self::observed()
        }
    }

    /// Preserve the established candidate ordering, including the oldest
    /// audio preference and the independently verified source-rule fallbacks.
    pub(super) fn candidates(bytes: &[u8], maximum_bytes: usize) -> Vec<Self> {
        let envelope = (bytes.len() <= maximum_bytes)
            .then(|| serde_json::from_slice::<serde_json::Value>(bytes).ok())
            .flatten();
        let missing = |key| {
            envelope
                .as_ref()
                .is_some_and(|value| value.get(key).is_none_or(serde_json::Value::is_null))
        };
        let worm_missing = missing("worm_body_health_start_operation");
        // Default-health Worms cannot differ between these constructors.
        let custom_worm = worm_missing
            && envelope
                .as_ref()
                .and_then(|value| value.get("definition"))
                .and_then(|value| serde_json::from_value::<GameDefinition>(value.clone()).ok())
                .and_then(|definition| {
                    definition.level_definition().map(|level| {
                        level.entities().iter().any(|entity| {
                            matches!(entity.kind(), LevelEntityKind::Creature(CreatureKind::Worm))
                                && entity.creature_health().is_some_and(|health| {
                                    health.max_life() != health.default_max_life()
                                })
                        })
                    })
                })
                .unwrap_or(false);
        Self::plan(HistoryAvailability {
            economy_unmarked: missing("economy_audio_start_operation"),
            possession_unmarked: missing("possession_audio_start_operation"),
            building_unmarked: missing("building_audio_start_operation"),
            switch_unmarked: missing("switch_occupancy_start_operation"),
            custom_worm_unmarked: custom_worm,
        })
    }

    fn plan(availability: HistoryAvailability) -> Vec<Self> {
        let prefer_oldest = availability.economy_unmarked
            && availability.possession_unmarked
            && availability.building_unmarked;
        let mut audio = if prefer_oldest {
            vec![
                Self::with_audio(HistoryRule::Legacy, HistoryRule::Legacy),
                Self::with_audio(HistoryRule::Legacy, HistoryRule::Current),
                Self::with_audio(HistoryRule::Current, HistoryRule::Current),
            ]
        } else {
            vec![Self::with_audio(HistoryRule::Current, HistoryRule::Current)]
        };
        if !prefer_oldest {
            if availability.economy_unmarked {
                audio.push(Self::with_audio(HistoryRule::Legacy, HistoryRule::Current));
            }
            if availability.possession_unmarked {
                let economy = if availability.economy_unmarked {
                    HistoryRule::Legacy
                } else {
                    HistoryRule::Current
                };
                audio.push(Self::with_audio(economy, HistoryRule::Legacy));
            }
        }
        let mut attempts = Vec::new();
        for current in audio {
            attempts.push(current);
            if availability.custom_worm_unmarked {
                attempts.push(Self {
                    worm_body_health: HistoryRule::Legacy,
                    ..current
                });
            }
            if availability.switch_unmarked {
                let legacy_switch = Self {
                    switch_occupancy: HistoryRule::Legacy,
                    ..current
                };
                attempts.push(legacy_switch);
                if availability.custom_worm_unmarked {
                    attempts.push(Self {
                        worm_body_health: HistoryRule::Legacy,
                        ..legacy_switch
                    });
                }
            }
        }
        attempts
    }
}

/// Resolved boundaries retain the exact historical markers for re-save.
#[derive(Clone, Copy)]
pub(super) struct ReplayBoundaries {
    hand_flash_start: usize,
    goat_audio_start: usize,
    wind_audio_start: usize,
    building_audio_start: usize,
    switch_occupancy_marker: Option<usize>,
    switch_occupancy_start: usize,
    worm_body_health_marker: Option<usize>,
    worm_body_health_start: usize,
    economy_audio_start: usize,
    possession_audio_start: usize,
    source_results_start: usize,
    spell_pickup_source_start: usize,
    objective_result_start: usize,
    authored_effect_tiers_start: usize,
    recovery_admission_start: usize,
    castle_revival_music_start: usize,
    cave_physics_start: usize,
    cave_flight_clearance_start: usize,
    actor_collision_height_start: usize,
    house_demolition_source_order_start: usize,
    castle: CastleEconomyHistory,
    operation_count: usize,
}

impl ReplayBoundaries {
    pub(super) fn resolve(save: &Mc2CampaignReplaySave, policy: ReplayHistoryPolicy) -> Self {
        let count = save.operations.len();
        let switch_occupancy_marker = policy
            .switch_occupancy
            .marker(save.switch_occupancy_start_operation, count);
        let worm_body_health_marker = policy
            .worm_body_health
            .marker(save.worm_body_health_start_operation, count);
        Self {
            hand_flash_start: if save.save_contract == MC2_CAMPAIGN_REPLAY_SAVE_CONTRACT {
                save.hand_selection_flash_start_operation.unwrap_or(0)
            } else {
                count
            },
            goat_audio_start: save.goat_audio_start_operation.unwrap_or(count),
            wind_audio_start: save.wind_audio_start_operation.unwrap_or(count),
            building_audio_start: save.building_audio_start_operation.unwrap_or(count),
            switch_occupancy_marker,
            switch_occupancy_start: switch_occupancy_marker.unwrap_or(0),
            worm_body_health_marker,
            worm_body_health_start: worm_body_health_marker.unwrap_or(0),
            economy_audio_start: policy
                .economy_audio
                .boundary(save.economy_audio_start_operation, count),
            possession_audio_start: policy
                .possession_audio
                .boundary(save.possession_audio_start_operation, count),
            source_results_start: save.source_results_start_operation.unwrap_or(count),
            spell_pickup_source_start: save.spell_pickup_source_start_operation.unwrap_or(count),
            objective_result_start: save.objective_result_start_operation.unwrap_or(count),
            authored_effect_tiers_start: save
                .authored_effect_tiers_start_operation
                .unwrap_or(count),
            recovery_admission_start: save.recovery_admission_start_operation.unwrap_or(count),
            castle_revival_music_start: save.castle_revival_music_start_operation.unwrap_or(count),
            cave_physics_start: save.cave_physics_start_operation.unwrap_or(count),
            cave_flight_clearance_start: save.cave_flight_clearance_start_operation.unwrap_or(count),
            actor_collision_height_start: save.actor_collision_height_start_operation.unwrap_or(count),
            house_demolition_source_order_start: save.house_demolition_source_order_start_operation.unwrap_or(count),
            castle: save.castle_economy_history.unwrap_or(CastleEconomyHistory {
                live_targets_from: count,
                shared_layouts_from: None,
            }),
            operation_count: count,
        }
    }
}

impl ReplayBoundaries {
    /// Install the recorded prefix policy after the candidate is opened.
    pub(super) fn install(self, backend: &mut Mc2CampaignBackend) {
        backend.hand_selection_flash_start_operation =
            (self.hand_flash_start != 0).then_some(self.hand_flash_start);
        backend
            .campaign
            .simulation_mut()
            .set_historical_hand_selection_flash(self.hand_flash_start != 0);
        backend.goat_audio_start_operation = self.goat_audio_start;
        backend
            .campaign
            .simulation_mut()
            .set_replay_legacy_goat_audio(self.goat_audio_start != 0);
        backend.wind_audio_start_operation = self.wind_audio_start;
        backend
            .campaign
            .simulation_mut()
            .set_replay_legacy_wind_audio(self.wind_audio_start != 0);
        backend.building_audio_start_operation = self.building_audio_start;
        backend
            .campaign
            .simulation_mut()
            .set_replay_legacy_building_audio(self.building_audio_start != 0);
        backend.worm_body_health_start_operation = self.worm_body_health_marker;
        for campaign in [&mut backend.campaign, &mut backend.package_campaign] {
            campaign
                .simulation_mut()
                .set_replay_legacy_worm_body_health(self.worm_body_health_start != 0);
        }
        backend.switch_occupancy_start_operation = self.switch_occupancy_marker;
        backend
            .campaign
            .simulation_mut()
            .set_replay_legacy_switch_occupancy(self.switch_occupancy_start != 0);
        backend.economy_audio_start_operation = self.economy_audio_start;
        backend
            .campaign
            .simulation_mut()
            .set_replay_legacy_economy_audio(self.economy_audio_start != 0);
        backend.possession_audio_start_operation = self.possession_audio_start;
        backend
            .campaign
            .simulation_mut()
            .set_replay_legacy_possession_audio(self.possession_audio_start != 0);
        backend.source_results_start_operation = self.source_results_start;
        backend
            .campaign
            .simulation_mut()
            .set_replay_legacy_source_results(self.source_results_start != 0);
        backend.spell_pickup_source_start_operation = self.spell_pickup_source_start;
        backend
            .campaign
            .simulation_mut()
            .set_replay_legacy_spell_pickup(self.spell_pickup_source_start != 0);
        backend.objective_result_start_operation = self.objective_result_start;
        backend
            .campaign
            .simulation_mut()
            .set_replay_legacy_objective_result(self.objective_result_start != 0);
        backend.authored_effect_tiers_start_operation = self.authored_effect_tiers_start;
        backend
            .campaign
            .simulation_mut()
            .set_replay_legacy_authored_effect_tiers(self.authored_effect_tiers_start != 0);
        backend.recovery_admission_start_operation = self.recovery_admission_start;
        backend.replay_legacy_recovery_admission = self.recovery_admission_start != 0;
        backend.cave_physics_start_operation = self.cave_physics_start;
        backend.cave_flight_clearance_start_operation = self.cave_flight_clearance_start;
        for campaign in [&mut backend.campaign, &mut backend.package_campaign] {
            campaign.simulation_mut().set_replay_legacy_cave_physics(self.cave_physics_start != 0);
            campaign.simulation_mut().set_replay_legacy_cave_collision_extent(self.cave_flight_clearance_start != 0);
        }
        backend.actor_collision_height_start_operation = self.actor_collision_height_start;
        backend.campaign.simulation_mut()
            .set_replay_legacy_actor_collision_height(self.actor_collision_height_start != 0);
        backend.house_demolition_source_order_start_operation = self.house_demolition_source_order_start;
        backend.campaign.simulation_mut()
            .set_replay_legacy_house_demolition_source_order(self.house_demolition_source_order_start != 0);
        backend.castle_revival_music_start_operation = self.castle_revival_music_start;
        backend
            .campaign
            .simulation_mut()
            .set_replay_legacy_castle_revival_music(self.castle_revival_music_start != 0);
        // If this receiver supplies BUILD data for the first time, a new
        // save must record where that data became available in the journal.
        let supplied_layouts = backend.castle_economy_history.shared_layouts_from.is_some();
        backend.castle_economy_history = CastleEconomyHistory {
            live_targets_from: self.castle.live_targets_from,
            shared_layouts_from: self.castle.shared_layouts_from
                .or(supplied_layouts.then_some(self.operation_count)),
        };
        self.apply_castle_rules(backend, 0);
    }

    fn apply_castle_rules(self, backend: &mut Mc2CampaignBackend, operation: usize) {
        backend.campaign.simulation_mut().set_castle_replay_rules(
            operation < self.castle.live_targets_from,
            self.castle.shared_layouts_from.is_none_or(|start| operation < start),
        );
    }

    /// A save made without shared BUILD data hashes its original layouts.
    /// Install additional layouts only after verifying that exact receipt.
    pub(super) fn finish_verified(self, backend: &mut Mc2CampaignBackend) {
        if self.castle.shared_layouts_from.is_none() && backend.castle_economy_history.shared_layouts_from.is_some() {
            backend.campaign.simulation_mut().set_castle_replay_rules(false, false);
        }
    }

    /// Switch each source owner to its current rule at the recorded boundary.
    pub(super) fn advance(self, backend: &mut Mc2CampaignBackend, operation_index: usize) {
        if operation_index == self.hand_flash_start {
            backend
                .campaign
                .simulation_mut()
                .set_historical_hand_selection_flash(false);
        }
        if operation_index == self.goat_audio_start {
            backend
                .campaign
                .simulation_mut()
                .set_replay_legacy_goat_audio(false);
        }
        if operation_index == self.wind_audio_start {
            backend
                .campaign
                .simulation_mut()
                .set_replay_legacy_wind_audio(false);
        }
        if operation_index == self.building_audio_start {
            backend
                .campaign
                .simulation_mut()
                .set_replay_legacy_building_audio(false);
        }
        if operation_index == self.worm_body_health_start {
            for campaign in [&mut backend.campaign, &mut backend.package_campaign] {
                campaign
                    .simulation_mut()
                    .set_replay_legacy_worm_body_health(false);
            }
        }
        if operation_index == self.switch_occupancy_start {
            backend
                .campaign
                .simulation_mut()
                .set_replay_legacy_switch_occupancy(false);
        }
        if operation_index == self.economy_audio_start {
            backend
                .campaign
                .simulation_mut()
                .set_replay_legacy_economy_audio(false);
        }
        if operation_index == self.possession_audio_start {
            backend
                .campaign
                .simulation_mut()
                .set_replay_legacy_possession_audio(false);
        }
        if operation_index == self.source_results_start {
            backend
                .campaign
                .simulation_mut()
                .set_replay_legacy_source_results(false);
        }
        if operation_index == self.spell_pickup_source_start {
            backend
                .campaign
                .simulation_mut()
                .set_replay_legacy_spell_pickup(false);
        }
        if operation_index == self.objective_result_start {
            backend
                .campaign
                .simulation_mut()
                .set_replay_legacy_objective_result(false);
        }
        if operation_index == self.authored_effect_tiers_start {
            backend
                .campaign
                .simulation_mut()
                .set_replay_legacy_authored_effect_tiers(false);
        }
        if operation_index == self.recovery_admission_start {
            backend.replay_legacy_recovery_admission = false;
        }
        if operation_index != 0 && (operation_index == self.castle.live_targets_from
            || Some(operation_index) == self.castle.shared_layouts_from) {
            self.apply_castle_rules(backend, operation_index);
        }
        if operation_index == self.cave_flight_clearance_start {
            for campaign in [&mut backend.campaign, &mut backend.package_campaign] {
                campaign.simulation_mut().set_replay_legacy_cave_collision_extent(false);
            }
        }
        if operation_index == self.actor_collision_height_start {
            backend.campaign.simulation_mut().set_replay_legacy_actor_collision_height(false);
        }
        if operation_index == self.house_demolition_source_order_start {
            backend.campaign.simulation_mut().set_replay_legacy_house_demolition_source_order(false);
        }
        if operation_index == self.cave_physics_start {
            for campaign in [&mut backend.campaign, &mut backend.package_campaign] {
                campaign.simulation_mut().set_replay_legacy_cave_physics(false);
            }
        }
        if operation_index == self.castle_revival_music_start {
            backend
                .campaign
                .simulation_mut()
                .set_replay_legacy_castle_revival_music(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{HistoryAvailability, HistoryRule, ReplayHistoryPolicy};
    use HistoryRule::{Current, Legacy};

    fn policy(
        economy: HistoryRule,
        possession: HistoryRule,
        switch: HistoryRule,
        worm: HistoryRule,
    ) -> ReplayHistoryPolicy {
        ReplayHistoryPolicy {
            economy_audio: economy,
            possession_audio: possession,
            switch_occupancy: switch,
            worm_body_health: worm,
        }
    }

    #[test]
    fn legacy_candidates_preserve_audio_and_independent_owner_order() {
        let candidates = ReplayHistoryPolicy::plan(HistoryAvailability {
            economy_unmarked: true,
            possession_unmarked: true,
            building_unmarked: true,
            switch_unmarked: true,
            custom_worm_unmarked: true,
        });
        assert_eq!(
            candidates,
            vec![
                policy(Legacy, Legacy, Current, Current),
                policy(Legacy, Legacy, Current, Legacy),
                policy(Legacy, Legacy, Legacy, Current),
                policy(Legacy, Legacy, Legacy, Legacy),
                policy(Legacy, Current, Current, Current),
                policy(Legacy, Current, Current, Legacy),
                policy(Legacy, Current, Legacy, Current),
                policy(Legacy, Current, Legacy, Legacy),
                policy(Current, Current, Current, Current),
                policy(Current, Current, Current, Legacy),
                policy(Current, Current, Legacy, Current),
                policy(Current, Current, Legacy, Legacy),
            ]
        );
        assert_eq!(
            ReplayHistoryPolicy::candidates(br#"{}"#, 2),
            vec![
                policy(Legacy, Legacy, Current, Current),
                policy(Legacy, Legacy, Legacy, Current),
                policy(Legacy, Current, Current, Current),
                policy(Legacy, Current, Legacy, Current),
                policy(Current, Current, Current, Current),
                policy(Current, Current, Legacy, Current),
            ]
        );
        assert_eq!(
            ReplayHistoryPolicy::candidates(br#"{}"#, 1),
            vec![policy(Current, Current, Current, Current)]
        );
    }

    #[test]
    fn recorded_and_unmarked_rules_transition_at_the_operation_count() {
        let count = 17;
        assert_eq!(Current.boundary(None, count), 0);
        assert_eq!(Legacy.boundary(None, count), count);
        assert_eq!(Current.marker(None, count), None);
        assert_eq!(Legacy.marker(None, count), Some(count));
        assert_eq!(Current.boundary(Some(count), count), count);
        assert_eq!(Legacy.boundary(Some(0), count), 0);
        assert_eq!(Current.marker(Some(count), count), Some(count));
        assert_eq!(Legacy.marker(Some(0), count), Some(0));
        assert_eq!(Legacy.boundary(None, 0), 0);
        assert_eq!(Legacy.marker(None, 0), Some(0));
    }
}
