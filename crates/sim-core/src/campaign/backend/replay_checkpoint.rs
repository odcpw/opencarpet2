//! Bounded, process-local copies of replay candidates that already verified.
use super::{Arc, Mc2CampaignBackend, Mc2RuntimePackageResolver, MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES};
use crate::game_runtime::DisplaySettings;

// The key is the complete original byte sequence, never a caller-supplied hash.
const MAX_CHECKPOINTS: usize = 2;

#[derive(Debug)]
pub(super) struct ReplayCheckpoint {
    pub(super) bytes: Vec<u8>,
    pub(super) backend: Mc2CampaignBackend,
    pub(super) display: DisplaySettings,
}

impl Mc2CampaignBackend {
    pub(super) fn permits_replay_checkpoint(&self) -> bool {
        // Voxel generations bind the neutral session, not the campaign's
        // journal generation. Until that owner exposes mutable rebinding,
        // keep its saves on the complete replay path.
        self.campaign.simulation().canonical_terrain().voxel_world().is_none()
            && self.package_campaign.simulation().canonical_terrain().voxel_world().is_none()
    }
}

impl ReplayCheckpoint {
    /// Rebind the internal journal generations to the newly opened owner.
    /// Scratch contains current HUD, camera and publication state, so retain it
    /// and translate its epoch instead of resetting it to constructor defaults.
    pub(super) fn rebound_backend(&self, target: &Mc2CampaignBackend) -> Mc2CampaignBackend {
        let live_generation = target.campaign.generation();
        let package_generation = target.package_campaign.generation();
        let mut backend = self.backend.clone();
        for (campaign, generation) in [
            (&mut backend.campaign, live_generation),
            (&mut backend.package_campaign, package_generation),
        ] {
            let session = &mut campaign.simulation_mut().session;
            let old = session.generation;
            session.generation = generation;
            session.state.scratch.validity_epoch = session.state.scratch.validity_epoch
                .wrapping_sub(old).wrapping_add(generation);
        }
        backend
    }
}

impl Mc2RuntimePackageResolver {
    pub(super) fn replay_checkpoint(&self, bytes: &[u8]) -> Option<Arc<ReplayCheckpoint>> {
        self.replay_checkpoints.lock().ok()?.iter().find(|entry| entry.bytes == bytes).cloned()
    }

    pub(super) fn forget_replay_checkpoint(&self, bytes: &[u8]) {
        if let Ok(mut entries) = self.replay_checkpoints.lock() {
            entries.retain(|entry| entry.bytes != bytes);
        }
    }

    pub(super) fn should_capture_replay_checkpoint(&self, bytes: &[u8]) -> bool {
        bytes.len() <= MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES && self.replay_checkpoints.lock().ok()
            .is_some_and(|entries| !entries.iter().any(|entry| entry.bytes == bytes))
    }

    pub(super) fn remember_replay_checkpoint(&self, bytes: &[u8], backend: Mc2CampaignBackend, display: DisplaySettings) {
        if bytes.len() > MAX_MC2_CAMPAIGN_REPLAY_SAVE_BYTES { return; }
        let entry = Arc::new(ReplayCheckpoint { bytes: bytes.to_vec(), backend, display });
        let Ok(mut entries) = self.replay_checkpoints.lock() else { return; };
        if entries.iter().any(|existing| existing.bytes == bytes) { return; }
        if entries.len() == MAX_CHECKPOINTS { entries.remove(0); }
        entries.push(entry);
    }
}
