//! Restore on a worker while the SDL thread keeps the window responsive.
use crate::gameplay::{MissionAssetContext, PreparedMissionAssets};
use crate::gfx::{FrameBuf, pack_rgba};
use crate::save_slots::SaveSlots;
use crate::sdl::{Event, SdlHost};
use crate::sim::Runtime;
use sim_core::game_runtime::preferences::PlayerPreferences;
use std::collections::HashSet;
use std::time::Instant;

pub(crate) struct RestoredSlot {
    runtime: Runtime,
    assets: Option<PreparedMissionAssets>,
    preferences: Option<PlayerPreferences>,
}

impl RestoredSlot {
    pub(crate) fn prepare(
        store: &SaveSlots,
        index: usize,
        source: &Runtime,
        context: MissionAssetContext,
        missions: &[(String, usize)],
    ) -> Result<Self, String> {
        let slot = store.load(index)?;
        let runtime = source.prepare_saved_session(&slot.payload, slot.preferences.as_ref())?;
        let assets = if matches!(runtime.mode(), "paused" | "playing") {
            runtime.prepare_world_frame()?;
            let id = runtime
                .active_level_id()
                .ok_or("restored flight has no mission")?;
            let index = missions
                .iter()
                .find(|(level, _)| level == &id)
                .map(|(_, index)| *index);
            context.prepare_for(Some(&id), index)?
        } else {
            None
        };
        Ok(Self {
            runtime,
            assets,
            preferences: slot.preferences,
        })
    }

    pub(crate) fn install(
        mut self,
        current: &mut Runtime,
    ) -> Result<Option<PreparedMissionAssets>, String> {
        if let Some(prefs) = self.preferences {
            self.runtime.apply_preferences(&prefs)?;
        }
        *current = self.runtime;
        Ok(self.assets)
    }
}

pub(crate) fn load_with_events(
    current: Runtime,
    store: SaveSlots,
    index: usize,
    context: MissionAssetContext,
    missions: Vec<(String, usize)>,
    sdl: &SdlHost,
    fb: &mut FrameBuf,
    focused: &mut bool,
    held_keys: &mut HashSet<i32>,
) -> Result<Option<(Runtime, Result<RestoredSlot, String>)>, String> {
    let worker = std::thread::Builder::new()
        .name("saved-game-loader".into())
        // Restoring a populated MC2 world constructs the actor arena on this
        // thread. The platform's small default worker stack can abort the player.
        .stack_size(32 * 1024 * 1024)
        .spawn(move || {
            let result = RestoredSlot::prepare(&store, index, &current, context, &missions);
            (current, result)
        })
        .map_err(|e| format!("start saved game loader: {e}"))?;
    let start = Instant::now();
    loop {
        while let Some(event) = sdl.poll_event() {
            match event {
                Event::Quit => return Ok(None),
                Event::FocusLost => {
                    *focused = false;
                    held_keys.clear();
                }
                Event::FocusGained => *focused = true,
                Event::KeyDown { scancode, .. } => {
                    held_keys.insert(scancode);
                }
                Event::KeyUp { scancode, .. } => {
                    held_keys.remove(&scancode);
                }
                _ => {}
            }
        }
        if worker.is_finished() {
            return worker
                .join()
                .map(Some)
                .map_err(|_| "saved game loader stopped unexpectedly".into());
        }
        let x = (fb.width as i32 - 132) / 2;
        let y = (fb.height as i32 - 23) / 2;
        fb.fill_rect(x, y, 132, 23, 28, 22, 16, 255);
        fb.draw_tiny_text(
            "LOADING SAVED GAME",
            x + 12,
            y + 6,
            pack_rgba(251, 230, 186, 255),
        );
        let offset = (start.elapsed().as_millis() / 24 % 96) as i32;
        fb.fill_rect(x + 12 + offset, y + 17, 12, 2, 205, 163, 92, 255);
        sdl.present(&fb.pixels, fb.width, fb.height);
        sdl.delay(16);
    }
}
