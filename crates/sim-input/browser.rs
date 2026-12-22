//! Standalone input ABI for browser clients, including remote multiplayer
//! where the authoritative simulation runs on the host. One instance per player.

#[allow(dead_code)] // Native-only integer movement helpers share this module.
#[path = "src/flight.rs"]
mod flight;
use flight::{FlightMouse, StickFlight, press_edges, stick, trigger};
use std::cell::Cell;

thread_local! {
    static POINTER: Cell<FlightMouse> = Cell::default();
}

#[unsafe(no_mangle)]
pub extern "C" fn clear() {
    POINTER.with(|p| p.set(FlightMouse::default()));
}

#[unsafe(no_mangle)]
pub extern "C" fn motion(dx: f64, dy: f64, sensitivity: u16, low: bool) -> bool {
    POINTER.with(|p| {
        let mut pointer = p.get();
        let changed = pointer.move_by(dx, dy, sensitivity, low);
        p.set(pointer);
        changed
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn axes(invert: bool, low: bool) -> u32 {
    let (roll, pitch) = POINTER.with(|p| p.get().axes(invert, low));
    u32::from_le_bytes([roll as u8, pitch as u8, 0, 0])
}

#[unsafe(no_mangle)]
pub extern "C" fn observation(invert: bool, low: bool, vertical: bool) -> u32 {
    POINTER.with(|p| p.get().observation(invert, low)[usize::from(vertical)])
}

fn axis(value: f64) -> i16 {
    (value.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

#[unsafe(no_mangle)]
pub extern "C" fn sticks(
    x: f64,
    y: f64,
    u: f64,
    v: f64,
    invert: bool,
    dead_zone: u8,
    digital: bool,
) -> u32 {
    let steering = if digital {
        let step = |value: f64| {
            if value.abs() > 0.5 {
                value.signum() as f32
            } else {
                0.0
            }
        };
        (step(u), step(v))
    } else {
        flight::stick_with_dead_zone(axis(u), axis(v), dead_zone)
    };
    let Some(s) = StickFlight::sample(stick(axis(x), axis(y)), steering, invert) else {
        return 0;
    };
    u32::from_le_bytes([
        s.roll as u8,
        s.pitch as u8,
        s.strafe as u8,
        s.throttle as u8,
    ])
}

#[unsafe(no_mangle)]
pub extern "C" fn triggers(left: f64, right: f64, previous: u32) -> u32 {
    let held = [trigger(axis(left)), trigger(axis(right))];
    let edge = press_edges([previous & 1 != 0, previous & 2 != 0], held);
    let bits = |pair: [bool; 2]| u32::from(pair[0]) | (u32::from(pair[1]) << 1);
    bits(held) | (bits(edge) << 2)
}
