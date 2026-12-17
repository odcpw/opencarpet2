//! Resolve a mission's semantic target to its current occupant and source parent.
use super::{Actor, PLAYER, bees::Bees, tile_point};
use crate::{
    campaign::objectives::delivery_collection::owned_target_reached_destination,
    slot_arena::{SlotArena, SlotHandle},
};
use sim_definition::level_definition::{LevelEntityId, TilePosition};

pub(super) fn at_destination(
    target: &LevelEntityId,
    location: TilePosition,
    live: impl Iterator<Item = SlotHandle>,
    slots: &SlotArena<Actor>,
    bees: &Bees,
) -> bool {
    let destination = tile_point(location);
    for handle in live {
        let (owned, position) = match slots.get(handle) {
            Some(Actor::FireballPickup(jar)) if &jar.id == target => (jar.holder, jar.position),
            Some(Actor::Bee(id)) if id == target => {
                let Some(bee) = bees.0.get(&handle.slot) else {
                    return false;
                };
                (
                    bee.active && bee.parent_entity_index == PLAYER,
                    bee.position,
                )
            }
            _ => continue,
        };
        return owned_target_reached_destination(
            owned,
            (position.x as i16, position.y as i16),
            (destination.x as i16, destination.y as i16),
        );
    }
    false
}
