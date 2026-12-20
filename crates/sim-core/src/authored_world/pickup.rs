//! Authored spell jar using the source class-15 ground, scan and holder lifecycle.
use crate::{FlightWorld, Position, combat::collision::source_entities_overlap};
use sim_definition::level_definition::LevelEntityId;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct FireballPickup {
    pub id: LevelEntityId,
    pub position: Position,
    pub phase: u8,
    /// A collected jar remains allocated as the spell's hidden holder.
    pub holder: bool,
    /// Other jars become hidden on their four-phase scan after ownership.
    pub hidden: bool,
}

impl FireballPickup {
    pub fn new(id: LevelEntityId, position: Position, slot: u16) -> Self {
        Self {
            id,
            position,
            phase: slot as u8,
            holder: false,
            hidden: false,
        }
    }

    /// `sub_68FF0`: settle the world jar, then scan on phase & 3 == 0.
    /// The caller attaches this very slot as the player's spell holder when
    /// `true` is returned and publishes the corresponding semantic sound.
    pub fn visit<W: FlightWorld>(
        &mut self,
        world: &W,
        player: Position,
        player_alive: bool,
        owned: bool,
    ) -> bool {
        if self.holder {
            return false;
        }
        crate::ground_creature_motion::relax_to_terrain(&mut self.position, world, 0, -128);
        let scan = self.phase & 3 == 0;
        self.phase = self.phase.wrapping_add(1);
        if !scan {
            return false;
        }
        if owned {
            self.hidden = true;
            return false;
        }
        if player_alive
            && source_entities_overlap(self.position, 768, 75, 1280, player, 121, 100, 100)
        {
            self.holder = true;
            self.hidden = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tile;
    struct Flat;
    impl FlightWorld for Flat {
        fn ground_height(&self, _: Position) -> i16 {
            512
        }
        fn ceiling_height(&self, _: Position) -> Option<i16> {
            None
        }
        fn material_mask(&self, _: Position) -> u32 {
            2
        }
        fn angle_flags(&self, _: Tile) -> u8 {
            0
        }
    }
    #[test]
    fn pickup_scans_every_fourth_visit_and_keeps_hidden_holder() {
        let pos = Position {
            x: 32_768,
            y: 32_768,
            z: 512,
        };
        let mut jar = FireballPickup::new(LevelEntityId::parse("entity.jar").unwrap(), pos, 8);
        let far = Position { x: 35_000, ..pos };
        assert!(!jar.visit(&Flat, far, true, false));
        for _ in 0..3 {
            assert!(!jar.visit(&Flat, pos, true, false));
        }
        assert!(jar.visit(&Flat, pos, true, false));
        assert!(jar.holder && jar.hidden);
        assert!(!jar.visit(&Flat, pos, true, true));
        let mut phased =
            FireballPickup::new(LevelEntityId::parse("entity.phased_jar").unwrap(), pos, 2);
        assert!(!phased.visit(&Flat, pos, true, false));
        assert!(!phased.visit(&Flat, pos, true, false));
        assert!(
            phased.visit(&Flat, pos, true, false),
            "slot two first scans at phase four"
        );
        let mut duplicate =
            FireballPickup::new(LevelEntityId::parse("entity.other_jar").unwrap(), pos, 8);
        assert!(!duplicate.visit(&Flat, far, true, true));
        assert!(duplicate.hidden && !duplicate.holder);
    }
}
