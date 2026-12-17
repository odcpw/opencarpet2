//! Advance the shared player death fall and restore the package's authored start.
use super::{AuthoredMission, WorldTerrain};
use crate::{FlightContext, FlightState, FlightWorld, Position};

#[derive(Default, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct Recovery {
    pub velocity: i16,
    pub grounded_visits: i32,
}

impl AuthoredMission {
    pub(super) fn step_fallen_player(&mut self, recover: bool) {
        let world = WorldTerrain {
            planes: &self.world.terrain,
            predicted: &self.predicted,
        };
        let position = self.flight.position;
        let rules = self.world.player_class.lifecycle();
        let fall = crate::native_world::creatures::player_lifecycle::fall(
            rules,
            position,
            self.recovery.velocity,
            world.ground_height(position),
            self.profile.ground_clearance,
        );
        self.flight.position = fall.position;
        self.flight.actual_speed = 0;
        self.flight.target_speed = 0;
        self.flight.strafe_speed = 0;
        self.flight.tick = self.flight.tick.wrapping_add(1);
        self.recovery.velocity = fall.next_velocity;
        if fall.grounded {
            self.recovery.grounded_visits = self.recovery.grounded_visits.saturating_add(1);
        }
        if fall.grounded && (recover || self.recovery.grounded_visits >= rules.revival_wait_visits) {
            let start = self.world.player_start;
            self.flight = FlightState {
                entity_index: self.flight.entity_index,
                tick: self.flight.tick,
                position: Position {
                    x: start.x,
                    y: start.y,
                    z: start.z,
                },
                yaw: start.yaw,
                display_pitch: start.pitch,
                effective_pitch: start.pitch,
                ..FlightState::default()
            };
            self.context = FlightContext::default();
            self.player_life = self.world.player_max_life;
            if let Some(mana) = self.world.player_class.base_mana_capacity {
                self.mana = mana;
            }
            self.player_damage = 0;
            self.player_attacker = 0;
            self.last_attacker = 0;
            self.recovery = Recovery::default();
        }
        self.predicted.set(self.flight.position);
    }
}
