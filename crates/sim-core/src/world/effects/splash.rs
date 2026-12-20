//! Water-splash construction and source action-5 transition.

use crate::native_world::AuthoredModel5WaterSplashSource;
use crate::Position;

/// Source action-5 state transition shared by MC2 and standalone splashes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SplashVisit {
    pub life: i32,
    pub frame: u8,
    pub flags: u32,
    pub hidden: bool,
    pub sound: bool,
}

pub(crate) fn step_splash_source(life: i32, frame: u8, limit: u8, flags: u32) -> SplashVisit {
    let hidden = life < 0;
    let sound = !hidden && flags & 2 == 0;
    SplashVisit {
        life: life.wrapping_sub(1),
        frame: if !hidden && frame < limit { frame + 1 } else { frame },
        flags: if sound { flags | 2 } else { flags },
        hidden,
        sound,
    }
}

pub(crate) fn new_splash_source(
    slot: u16, rng: u16, owner: u16, position: Position,
    animation_limit: Option<u8>,
) -> AuthoredModel5WaterSplashSource {
    AuthoredModel5WaterSplashSource {
        source_entity_index: slot, entity_id: owner, entity_rng: rng,
        source_class: 10, model: 5, action: 5, max_life: 8, life: 8,
        subspell_index: 0, dword_0x10: 0, control_flags: 0x20_000,
        sprite_index: 244, animation_frame: 0, animation_limit,
        actual_speed: 16, collision_axes: None, last_sound_id: 0,
        position, phase: slot as u8, drawing_enabled: true, active: true,
    }
}
