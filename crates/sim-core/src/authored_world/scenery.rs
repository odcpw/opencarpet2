//! Source stone scenery: a persistent grounded, visible world actor.
use crate::{FlightWorld, Position};
use sim_definition::level_definition::LevelEntityId;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct Stone {
    pub id: LevelEntityId,
    pub position: Position,
    pub hidden: bool,
}
impl Stone {
    pub fn new(id: LevelEntityId, position: Position) -> Self {
        Self { id, position, hidden: false }
    }
    /// `AddStatue02_01_65040` snaps the live stone to terrain each visit.
    pub fn visit<W: FlightWorld>(&mut self, world: &W) {
        self.position.z = world.ground_height(self.position);
    }
}
