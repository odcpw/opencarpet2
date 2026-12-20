//! Campaign source-arena state, allocation, and retained carrier projections.
use crate::native_world::*;

#[cfg(test)]
thread_local! {
    pub(in crate::native_world) static OWNER_MANA_PUBLICATIONS: std::cell::RefCell<Option<Vec<(i32, Vec<OwnerManaRow>)>>> =
        const { std::cell::RefCell::new(None) };
    pub(in crate::native_world) static PICKUP_BIRTH_RNG: std::cell::RefCell<Option<Vec<(u16, u16, u32)>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(in crate::native_world) fn start_pickup_birth_rng_trace() {
    PICKUP_BIRTH_RNG.with(|trace| *trace.borrow_mut() = Some(Vec::new()));
}

#[cfg(test)]
pub(in crate::native_world) fn take_pickup_birth_rng_trace() -> Vec<(u16, u16, u32)> {
    PICKUP_BIRTH_RNG.with(|trace| trace.borrow_mut().take().unwrap_or_default())
}

impl ParticleParameter {
    pub(crate) fn animation_limit(&self) -> Option<u8> {
        campaign_shared_families::particle_animation_limit(self.render_mode)
    }
}



pub(in crate::native_world) fn step_speed_trail_effect(trail: &mut SpeedTrailEffect) {
    let transition = crate::spell_activation::step_speed_trail(trail.life);
    trail.life = transition.life;
    if transition.disable_drawing {
        trail.control_flags |= ENTITY_DRAW_DISABLED_BIT;
        trail.active = false;
    }
}

#[cfg(test)]
mod source_effect_allocator_tests;

#[cfg(test)]
mod speed_trail_tests;
