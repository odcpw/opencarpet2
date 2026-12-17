//! Player, mana-carrier, projectile and Castle views.
use crate::native_world::*;

impl WorldObjectState {
    #[must_use]
    pub fn carrier(&self) -> Option<&ManaCarrier> {
        self.carriers.iter().find(|carrier| carrier.active)
    }

    /// Return source-carrier rows in allocation order, including inactive
    /// rows that remain until the source reclaim pass. The legacy `carrier()`
    /// accessor remains as a single-row active compatibility view for callers
    /// that only render the first live carrier.
    #[must_use]
    pub fn carriers(&self) -> &[ManaCarrier] {
        &self.carriers
    }

    #[must_use]
    pub fn castle_projectiles(&self) -> &[CastleProjectile] {
        &self.castle_projectiles
    }

    #[must_use]
    pub fn possession_projectiles(&self) -> &[PossessionProjectileRow] {
        &self.possession_projectiles
    }

    #[must_use]
    pub fn fireball_projectiles(&self) -> &[FireballProjectileRow] {
        &self.fireball_projectiles
    }

    /// Publish AddEvent2's linked-light flag to the live typed carrier.
    pub(crate) fn mark_fireball_light_linked(&mut self, slot: u16) -> bool {
        let Some(projectile) = self
            .fireball_projectiles
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == slot)
        else {
            return false;
        };
        projectile.control_flags |= 0x0008_0000;
        true
    }

    #[must_use]
    pub fn possession_effects(&self) -> &[PossessionEffect] {
        &self.possession_effects
    }

    #[must_use]
    pub fn player_castle_shift_aabb_overlap(&self, player: &EntitySnapshot) -> bool {
        let Some(castle) = self.castle_at(self.player_castle_entity_index()) else {
            return false;
        };
        model76_sub106c0_matches(
            castle.position,
            castle.shift_yaw,
            castle.shift_pitch,
            castle.shift_roll,
            castle.shift_fov,
            player.position,
            player.array_yaw(),
            player.array_pitch(),
            player.array_roll(),
            player.array_fov(),
        )
    }

    #[must_use]
    pub fn castle_children(&self) -> &[CastleChild] {
        &self.castle_children
    }

    pub fn castle_defenders(&self) -> &[creatures::creature_15::CastleDefenderState] {
        &self.castle_defenders
    }
}
