//! Portable mutable campaign authority, rebound to a preflighted package.

use super::{
    CampaignSession,
    state::{CampaignState, ReplayPolicy, ResetReceipt, ResetState},
};
use crate::native_world::Mc2LiveState;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Both the current state and the staged reset baseline are required: the
/// latter may contain carried player spells and other mission-entry state.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct StoredCampaign {
    state: CampaignState,
    baseline: ResetState,
    source_generation: u64,
    replay_policy: ReplayPolicy,
    speech_enabled: bool,
    show_foreign_objective_text: bool,
}

impl StoredCampaign {
    pub(crate) fn capture(campaign: &CampaignSession) -> Self {
        let session = &campaign.simulation.session;
        Self {
            state: session.state.clone(),
            baseline: session.baseline.as_ref().clone(),
            source_generation: session.generation,
            replay_policy: session.replay_policy.clone(),
            speech_enabled: campaign.speech_enabled,
            show_foreign_objective_text: campaign.show_foreign_objective_text,
        }
    }

    pub(crate) fn fireball_bindings(&self) -> [Option<i32>; 2] {
        [
            self.state.live.shared_spells.local_fireball_mana_cost_binding(),
            self.baseline.shared_spells.local_fireball_mana_cost_binding(),
        ]
    }

    /// Validate and rebind all stored data before replacing the candidate.
    /// `campaign` must have been freshly opened from the bound package and
    /// configured with its entry carry. Nothing changes on failure.
    pub(crate) fn install(
        mut self,
        campaign: &mut CampaignSession,
        neutral_generation: u64,
    ) -> Result<(), String> {
        let admitted = &campaign.simulation.session;
        rebind_live(
            &mut self.state.live,
            &admitted.state.live,
            neutral_generation,
        )?;
        rebind_live(&mut self.baseline, &admitted.baseline, neutral_generation)?;
        let baseline_hash = ResetReceipt::from_state(&self.baseline);
        let session = &mut campaign.simulation.session;
        session.state = self.state;
        session.baseline = Arc::new(self.baseline);
        session.baseline_hash = baseline_hash;
        session.replay_policy = self.replay_policy;
        // Campaign generation is a separate simulation value: zero admits
        // source entry rebasing, whereas the neutral guard starts at one.
        session.generation = self.source_generation;
        campaign.speech_enabled = self.speech_enabled;
        campaign.show_foreign_objective_text = self.show_foreign_objective_text;
        Ok(())
    }
}

impl CampaignSession {
    /// Attach the admitted definition's policy after a historical world has
    /// passed its original receipt check. Existing holder packets stay intact.
    pub(crate) fn rebind_saved_fireball_policy(&mut self, cost: Option<i32>) {
        let session = &mut self.simulation.session;
        session.state.live.shared_spells.bind_local_fireball_mana_cost(cost);
        Arc::make_mut(&mut session.baseline)
            .shared_spells
            .bind_local_fireball_mana_cost(cost);
        session.baseline_hash = ResetReceipt::from_state(&session.baseline);
    }
}

fn rebind_live(
    stored: &mut Mc2LiveState,
    admitted: &Mc2LiveState,
    generation: u64,
) -> Result<(), String> {
    if stored.shared_spells.published_spell_prices() != admitted.shared_spells.published_spell_prices() {
        return Err("saved spell tier prices differ from the admitted definition".into());
    }
    if stored.shared_spells.published_spell_powers() != admitted.shared_spells.published_spell_powers() {
        return Err("saved spell tier powers differ from the admitted definition".into());
    }
    stored.validate_snapshot_against(admitted)?;
    stored.mission.validate_snapshot(&admitted.mission)?;
    stored.mission.rebind_snapshot_profile(&admitted.mission);
    stored
        .source_animations
        .rebind_snapshot_catalog(&admitted.source_animations)?;
    stored
        .source_animation_clocks
        .validate_snapshot(|selector| {
            admitted
                .source_animation_payloads
                .get(usize::from(selector))
                .map(AsRef::as_ref)
        })?;
    stored.rebind_snapshot_assets(admitted, generation);
    stored
        .arena
        .objects
        .restore_authored_goat_targets(&stored.goats);
    Ok(())
}

#[cfg(test)]
#[path = "state_save_tests.rs"]
mod tests;
