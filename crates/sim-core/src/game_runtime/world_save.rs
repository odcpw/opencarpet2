//! Campaign progress and guarded publication of a directly restored mission.
use super::*;
use flate2::{Compression, bufread::ZlibDecoder, write::ZlibEncoder};
use std::io::{BufWriter, Read};

pub(crate) const MAX_UNPACKED_WORLD_BYTES: usize = 256 * 1024 * 1024;

pub(crate) fn encode_world(value: &impl Serialize) -> Result<Vec<u8>, String> {
    let mut output = BufWriter::new(ZlibEncoder::new(Vec::new(), Compression::fast()));
    serde_cbor::to_writer(&mut output, value).map_err(|e| format!("encode mission: {e}"))?;
    let encoder = output
        .into_inner()
        .map_err(|e| format!("flush mission: {e}"))?;
    if encoder.total_in() > MAX_UNPACKED_WORLD_BYTES as u64 {
        return Err("unpacked world exceeds its size limit".into());
    }
    encoder
        .finish()
        .map_err(|e| format!("compress mission: {e}"))
}

pub(crate) fn decode_world<T: serde::de::DeserializeOwned>(compressed: &[u8]) -> Result<T, String> {
    let mut decoder = ZlibDecoder::new(compressed);
    let mut raw = Vec::new();
    decoder
        .by_ref()
        .take((MAX_UNPACKED_WORLD_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(|e| format!("decompress mission: {e}"))?;
    if raw.len() > MAX_UNPACKED_WORLD_BYTES || decoder.total_in() != compressed.len() as u64 {
        return Err("invalid compressed world extent".into());
    }
    serde_cbor::from_slice(&raw).map_err(|e| format!("decode saved mission: {e}"))
}

#[derive(Serialize, Deserialize)]
pub(crate) struct SavedCampaignProgress {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cheats_used: bool,
    pub(crate) paused: bool,
    display: DisplaySettings,
    free_play: bool,
    played_cutscenes: u8,
    completed_levels: Vec<SemanticLevelId>,
    statistics: Vec<CompletedLevelStatistics>,
    secret: secret_flow::SecretFlowState,
    pub(crate) retained_campaign: Option<CampaignSaveState>,
}

impl SavedCampaignProgress {
    pub(crate) fn retained_campaign_definition(&self) -> Option<&GameDefinition> {
        self.retained_campaign
            .as_ref()
            .map(|state| &state.definition)
    }
}

impl<B: GameSessionBackend> GameRuntime<B> {
    pub(crate) fn saved_campaign_progress(&self) -> SavedCampaignProgress {
        SavedCampaignProgress {
            cheats_used: self.cheats_used(),
            paused: matches!(self.state, RuntimeState::Playing { paused: true, .. }),
            display: self.display_settings,
            free_play: self.free_play_all_missions,
            played_cutscenes: self.played_cutscenes(),
            completed_levels: self.completed_levels.clone(),
            statistics: self.level_statistics.clone(),
            secret: self.secret_flow.clone(),
            retained_campaign: self.retained_campaign.clone(),
        }
    }

    pub(crate) fn restore_campaign_world<A>(
        &mut self,
        guard: RuntimeGuard,
        session_id: u64,
        definition: Arc<GameDefinition>,
        adapter: &A,
        input: A::OpenInput,
        progress: SavedCampaignProgress,
        install: impl FnOnce(&mut GameSession<B>) -> Result<(), String>,
    ) -> Result<RuntimeIdentity, String>
    where
        A: GameAdapter<Backend = B, Error = B::Error>,
        B::Error: std::fmt::Display,
    {
        self.preflight_title_transition(guard)
            .map_err(|e| e.to_string())?;
        let RuntimeState::Title {
            session_generation, ..
        } = &self.state
        else {
            unreachable!()
        };
        let next = self.next_generation().map_err(|e| e.to_string())?;
        let flow = definition
            .runtime_flow()
            .ok_or("save has no campaign flow")?;
        let mut seen = std::collections::BTreeSet::new();
        for level in &progress.completed_levels {
            if !flow.entries().iter().any(|entry| entry.level_id() == level) || !seen.insert(level)
            {
                return Err("save contains an unknown or repeated completed mission".into());
            }
        }
        campaign_menu::validate_statistics(flow, &progress.completed_levels, &progress.statistics)
            .map_err(|e| e.to_string())?;
        Self::validate_secret_restore_fields(
            &definition,
            &progress.secret,
            progress.retained_campaign.as_ref(),
            &progress.completed_levels,
            &progress.statistics,
            progress.free_play,
        )
        .map_err(|e| e.to_string())?;
        if progress.played_cutscenes & !0x3f != 0
            || !(16..=40).contains(&progress.display.viewport_size)
            || progress.display.resolution_mode > 2
        {
            return Err("invalid campaign display or cutscene state".into());
        }
        let mut session = GameSession::open_with_generation(
            adapter,
            definition,
            session_id,
            *session_generation,
            input,
        )
        .map_err(|e| format!("open saved mission: {e}"))?;
        install(&mut session)?;
        self.restore_played_cutscenes(progress.played_cutscenes)
            .map_err(|e| e.to_string())?;
        self.state = RuntimeState::Playing {
            session,
            paused: progress.paused,
        };
        self.display_settings = progress.display;
        self.generation = next;
        self.completed_levels = progress.completed_levels;
        self.level_statistics = progress.statistics;
        self.secret_flow = progress.secret;
        self.retained_campaign = progress.retained_campaign;
        self.free_play_all_missions = progress.free_play;
        self.cheats_used = progress.cheats_used;
        Ok(self.identity())
    }
}
