//! A campaign save restores the current world and its mission-entry baseline.
//! Command recording has a separate API.
use super::{
    GameDefinition, GameSessionBackend, Mc2CampaignAdapter, Mc2CampaignBackend,
    Mc2CampaignReplaySaveError, Mc2RuntimePackageResolver,
    RetrySpellBook, SourceProcessContext,
};
use crate::campaign::StoredCampaign;
use crate::game_runtime::{
    GameRuntime, RuntimeGuard, RuntimeIdentity, RuntimeMode,
    world_save::{SavedCampaignProgress, decode_world, encode_world},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;

#[cfg(test)]
#[path = "world_save_tests.rs"]
mod tests;

pub const MC2_WORLD_SAVE_CONTRACT: &str = "magic-carpet-2-world-save/v1";
pub const MAX_MC2_WORLD_SAVE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorldFile {
    save_contract: String,
    paused: bool,
    /// SHA-256 of the compressed, versioned CBOR world.
    sha256: String,
    world: String,
}

#[derive(Serialize, Deserialize)]
struct World {
    definition: GameDefinition,
    progress: SavedCampaignProgress,
    mission: StoredCampaign,
    package_mission: StoredCampaign,
    initial_final_reward: bool,
    fresh_help_profile_pending: bool,
    pending_brightness: Option<[u8; 3]>,
    hud_admission: Option<bool>,
    pending_hud_top_bar: Option<bool>,
    /// Version 0 predates the definition-bound Fireball profile. Its stored
    /// state is checked before the admitted policy is attached on restore.
    #[serde(default)]
    fireball_policy_version: u8,
    receipt: WorldReceipt,
}

#[derive(Serialize, Deserialize, PartialEq, Debug)]
struct WorldReceipt {
    tick: u64,
    state: u64,
    terrain: u64,
    effects: u64,
    journal: String,
}

impl WorldReceipt {
    fn from_backend(backend: &Mc2CampaignBackend) -> Self {
        let observation = backend.snapshot();
        Self {
            tick: observation.tick,
            state: observation.state_hash,
            terrain: observation.terrain_hash,
            effects: observation.effect_head,
            journal: observation.effect_journal_sha256,
        }
    }
}

impl WorldFile {
    fn encode(world: &World) -> Result<Vec<u8>, String> {
        let bytes = encode_world(world)?;
        if bytes.len().div_ceil(3) * 4 + 512 > MAX_MC2_WORLD_SAVE_BYTES {
            return Err("world save exceeds its size limit".into());
        }
        serde_json::to_vec(&Self {
            save_contract: MC2_WORLD_SAVE_CONTRACT.into(),
            paused: world.progress.paused,
            sha256: format!("{:x}", Sha256::digest(&bytes)),
            world: STANDARD.encode(bytes),
        })
        .map_err(|e| e.to_string())
    }

    fn decode(bytes: &[u8]) -> Result<World, String> {
        if bytes.len() > MAX_MC2_WORLD_SAVE_BYTES {
            return Err("world save exceeds its size limit".into());
        }
        let header: Self =
            serde_json::from_slice(bytes).map_err(|e| format!("read world save: {e}"))?;
        if header.save_contract != MC2_WORLD_SAVE_CONTRACT {
            return Err("unsupported world save version".into());
        }
        let compressed = STANDARD
            .decode(header.world)
            .map_err(|e| format!("read world payload: {e}"))?;
        if format!("{:x}", Sha256::digest(&compressed)) != header.sha256 {
            return Err("world save checksum differs from its contents".into());
        }
        let world: World = decode_world(&compressed)?;
        if world.progress.paused != header.paused {
            return Err("world save pause state is inconsistent".into());
        }
        Ok(world)
    }
}

impl Mc2RuntimePackageResolver {
    /// Identify the environment required by a saved world before opening it.
    /// The normal load still checks the definition against the installed game.
    pub fn saved_world_level(bytes: &[u8]) -> Result<super::SemanticLevelId, String> {
        if bytes.len() > MAX_MC2_WORLD_SAVE_BYTES {
            return Err("world save exceeds its size limit".into());
        }
        let world = WorldFile::decode(bytes)?;
        let flow = world.definition.runtime_flow().ok_or("missing saved runtime flow")?;
        Ok(flow.bound_level_id().clone())
    }

    pub fn save_game_state(
        &self,
        runtime: &GameRuntime<Mc2CampaignBackend>,
    ) -> Result<Vec<u8>, String> {
        if matches!(
            runtime.identity().mode,
            RuntimeMode::Campaign | RuntimeMode::Title
        ) {
            return self.save_campaign_map(runtime).map_err(|e| e.to_string());
        }
        let session = runtime.session().ok_or("no mission to save")?;
        let backend = session.backend();
        WorldFile::encode(&World {
            definition: session.definition().as_ref().clone(),
            progress: runtime.saved_campaign_progress(),
            mission: StoredCampaign::capture(&backend.campaign),
            package_mission: StoredCampaign::capture(&backend.package_campaign),
            initial_final_reward: backend.initial_final_reward,
            fresh_help_profile_pending: backend.fresh_help_profile_pending,
            pending_brightness: backend.pending_palette_brightness,
            hud_admission: backend.hud_admission,
            pending_hud_top_bar: backend.pending_hud_top_bar,
            fireball_policy_version: 1,
            receipt: WorldReceipt::from_backend(backend),
        })
    }

    /// Restore a normal save, including recordings written by older clients.
    pub fn load_game_state(
        &self,
        runtime: &mut GameRuntime<Mc2CampaignBackend>,
        guard: RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
        context: Option<SourceProcessContext>,
    ) -> Result<RuntimeIdentity, Mc2CampaignReplaySaveError> {
        if bytes.len() > MAX_MC2_WORLD_SAVE_BYTES {
            return Err(Mc2CampaignReplaySaveError::InvalidSave {
                message: "world save exceeds its size limit".into(),
            });
        }
        #[derive(Deserialize)]
        struct Header<'a> {
            save_contract: &'a str,
        }
        let header: Header<'_> = serde_json::from_slice(bytes)
            .map_err(|error| Mc2CampaignReplaySaveError::InvalidSave {
                message: format!("read saved game: {error}"),
            })?;
        if header.save_contract == MC2_WORLD_SAVE_CONTRACT {
            return self.load_world_state(runtime, guard, session_id, bytes, context)
                .map_err(|message| Mc2CampaignReplaySaveError::InvalidSave { message });
        }
        match context {
            Some(context) => self.load_replay_with_source_context(runtime, guard, session_id, bytes, context),
            None => self.load_replay(runtime, guard, session_id, bytes),
        }
    }

    pub fn load_world_state(
        &self,
        runtime: &mut GameRuntime<Mc2CampaignBackend>,
        guard: RuntimeGuard,
        session_id: u64,
        bytes: &[u8],
        context: Option<SourceProcessContext>,
    ) -> Result<RuntimeIdentity, String> {
        runtime
            .preflight_title_transition(guard)
            .map_err(|e| e.to_string())?;
        let world = WorldFile::decode(bytes)?;
        world
            .definition
            .verify_identity()
            .map_err(|e| e.to_string())?;
        let package = self
            .package_for_flight_save(&world.definition)
            .map_err(|error| error.to_string())?;
        if let Some(parent) = world.progress.retained_campaign_definition() {
            self.exact_package_for_definition(parent)
                .map_err(|error| error.to_string())?;
        }
        if world.initial_final_reward && package.selection.internal_level != 24 {
            return Err("final reward belongs to another mission".into());
        }
        if world
            .pending_brightness
            .is_some_and(|values| values.iter().any(|v| *v > 4))
        {
            return Err("invalid saved palette brightness".into());
        }
        if world.fireball_policy_version > 1 {
            return Err("unsupported saved Fireball policy version".into());
        }
        let fireball_policy_version = world.fireball_policy_version;
        let input = package.inputs.clone();
        let mut carries = self
            .pending_spell_carries
            .lock()
            .map_err(|_| "campaign carry is unavailable")?;
        let mut contexts = self
            .detached_source_contexts
            .lock()
            .map_err(|_| "process context is unavailable")?;
        let context = context.or_else(|| contexts.get(&guard.runtime_id).copied());
        runtime.restore_campaign_world(
            guard,
            session_id,
            Arc::new(world.definition),
            &Mc2CampaignAdapter,
            input,
            world.progress,
            |session| {
                let generation = session.identity().generation;
                let backend = session.backend_mut();
                let policy = backend.campaign.simulation().shared_spells()
                    .local_fireball_mana_cost_binding();
                let package_policy = backend.package_campaign.simulation().shared_spells()
                    .local_fireball_mana_cost_binding();
                let valid_policy = |stored: [Option<i32>; 2], expected: Option<i32>| {
                    stored.into_iter().all(|value| {
                        value == expected || (fireball_policy_version == 0 && value.is_none())
                    })
                };
                if !valid_policy(world.mission.fireball_bindings(), policy)
                    || !valid_policy(world.package_mission.fireball_bindings(), package_policy)
                {
                    return Err("saved Fireball policy differs from the admitted definition".into());
                }
                world.mission.install(&mut backend.campaign, generation)?;
                world.package_mission.install(&mut backend.package_campaign, generation)?;
                backend.initial_final_reward = world.initial_final_reward;
                backend.fresh_help_profile_pending = world.fresh_help_profile_pending;
                backend.pending_palette_brightness = world.pending_brightness;
                backend.hud_admission = world.hud_admission;
                backend.pending_hud_top_bar = world.pending_hud_top_bar;
                backend.restored_world_origin = true;
                let actual = WorldReceipt::from_backend(backend);
                if actual != world.receipt {
                    return Err(format!(
                        "restored world differs from the saved mission: expected {:?}, received {:?}",
                        world.receipt, actual
                    ));
                }
                if fireball_policy_version == 0 {
                    backend.campaign.rebind_saved_fireball_policy(policy);
                    backend.package_campaign.rebind_saved_fireball_policy(package_policy);
                    if policy.is_some()
                        && backend.package_campaign.simulation().source_exit_result_byte() == 4
                    {
                        // Historical retry saves copied the published holder
                        // into the package baseline. Rebuild that unpublished
                        // retry entry from its source package and spell book,
                        // after validating the original world receipt. The
                        // live mission and its in-flight packets stay intact.
                        let book = RetrySpellBook::from_campaign(&backend.package_campaign);
                        let source_generation = backend.package_campaign.generation();
                        book.install(&mut backend.package_campaign)
                            .map_err(|error| format!("cannot restore retry package: {error}"))?;
                        backend.package_campaign.simulation_mut().mark_mission_retry_entry();
                        backend.package_campaign.set_runtime_generation(source_generation);
                    }
                }
                if let Some(context) = context {
                    backend.apply_process_context_change(
                        context.shared,
                        Some(context.hand_selection_flash_ticks),
                        Some(context.source_speed_index),
                    );
                } else {
                    let context = backend.campaign.source_global_context();
                    backend.apply_process_context_change(context, None, Some(0));
                }
                Ok(())
            },
        )?;
        runtime.restore_player_names_visibility(context.is_none_or(|c| c.source_player_names_visible));
        carries.remove(&guard.runtime_id);
        contexts.remove(&guard.runtime_id);
        Ok(runtime.identity())
    }
}
