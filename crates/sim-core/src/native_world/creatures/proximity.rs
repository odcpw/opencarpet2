//! Class-5 root countdown in remc2's proximity prepass (sub_68BF0 / sub_68C70).

use crate::Position;

/// Return the nearest live human position in wrapped 2D coordinates.
/// Single-element slices return that exact position without changing tie-breaks.
pub(crate) fn nearest_player_position(origin: Position, players: &[Position]) -> Option<Position> {
    if players.len() <= 1 {
        return players.first().copied();
    }
    players.iter().copied().min_by_key(|&player| {
        let dx = i32::from(origin.x.wrapping_sub(player.x) as i16);
        let dy = i32::from(origin.y.wrapping_sub(player.y) as i16);
        dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy)) as u32
    })
}

pub(crate) struct ProximityCountdown {
    pub(crate) remaining: u8,
    pub(crate) delay: u8,
}

impl ProximityCountdown {
    /// Return the inherited child countdown when the source visits the child chain.
    pub(crate) fn step(
        &mut self,
        life: i32,
        control_flags: u32,
        position: Position,
        player: Position,
    ) -> Option<u8> {
        if life < 0 {
            self.remaining = 250;
            self.delay = 0;
            return None;
        }
        if self.remaining != 0 {
            let prior = self.remaining;
            self.remaining = prior.wrapping_sub(1);
            return Some(prior);
        }
        if control_flags & 1 != 0 {
            return None;
        }
        if self.delay != 0 {
            self.delay -= 1;
            return None;
        }
        let dx = i32::from(position.x.wrapping_sub(player.x) as i16);
        let dy = i32::from(position.y.wrapping_sub(player.y) as i16);
        let distance = dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy)) as u32;
        if distance < 0x0240_0000 {
            self.remaining = 16;
            Some(18)
        } else {
            None
        }
    }
}
