//! Keep current spatial membership in the same source-order chains as MC2.
use super::{Actor, AuthoredMission, PLAYER};
use crate::{
    Position,
    native_world::mana_sphere,
    renderable_map_chain::{RenderableMapChains, RenderableMapSeed},
    slot_arena::{SlotArena, SlotHandle},
    world::mana::ManaSphere,
};
use std::collections::BTreeMap;

pub(super) fn link(chains: &mut RenderableMapChains, slot: u16, position: Position) {
    chains
        .sync_entity(RenderableMapSeed {
            entity_index: slot,
            active: true,
            x: position.x,
            y: position.y,
        })
        .expect("actor slot belongs to this map");
}

impl AuthoredMission {
    pub(super) fn actor_position(&self, handle: SlotHandle) -> Option<Position> {
        match self.slots.get(handle)? {
            Actor::Goat(_) => self
                .goats
                .goats()
                .iter()
                .find(|g| g.entity_index == handle.slot && g.active && g.control_flags & 0x400 == 0)
                .map(|g| g.position),
            Actor::Bee(_) => self
                .bees
                .0
                .get(&handle.slot)
                .filter(|b| b.drawing_enabled)
                .map(|b| b.position),
            Actor::Archer(_) => self
                .archers
                .0
                .get(&handle.slot)
                .filter(|a| a.source.active && a.source.drawing_enabled)
                .map(|a| a.source.position),
            Actor::Firefly(_) => self
                .fireflies
                .rows
                .get(&handle.slot)
                .filter(|row| row.source.active && row.source.drawing_enabled)
                .map(|row| row.source.position),
            Actor::Skeleton(_) => self
                .skeletons
                .0
                .get(&handle.slot)
                .filter(|row| row.active && !row.drawing_disabled())
                .map(|row| row.position),
            Actor::CaveCreature(_) => self.cave_creatures.rows.get(&handle.slot)
                .filter(|row| row.active && !self.cave_creatures.hidden(row.slot))
                .map(|row| row.position),
            Actor::ArcherArrow(row) | Actor::SkeletonArrow(row) => {
                row.drawing_enabled.then_some(row.position)
            }
            Actor::CreatureShot(shot) => shot.projectile.active.then_some(shot.projectile.position),
            Actor::FireflySplash(splash) => (!splash.hidden()).then_some(splash.position()),
            Actor::AreaEntry(row) => (!row.fired).then_some(row.position),
            Actor::SecretPortal(row) => Some(row.position),
            Actor::Effect(_, row, _) | Actor::SummonExpiryVisual(row) => (!row.drawing_disabled()).then_some(row.position),
            Actor::Stone(row) => Some(row.position),
            Actor::Dragon(_) => self
                .dragons
                .roots
                .get(&handle.slot)
                .filter(|row| row.source.active && row.source.drawing_enabled)
                .map(|row| row.source.position),
            Actor::DragonPart(_) => self
                .dragons
                .parts
                .get(&handle.slot)
                .filter(|row| row.active && row.drawing_enabled)
                .map(|row| row.position),
            Actor::House(_) => self
                .houses
                .rows
                .get(&handle.slot)
                .filter(|row| row.source.source_retained())
                .map(|row| row.source.position),
            Actor::FireballPickup(row) => (!row.hidden && !row.holder).then_some(row.position),
            Actor::Fireball(row) => Some(row.flight.position),
            Actor::ManaSphere(_, row) => Some(row.position),
        }
    }
}

pub(super) fn merge_grounded(
    chains: &mut RenderableMapChains,
    slots: &mut SlotArena<Actor>,
    live: &mut BTreeMap<u16, SlotHandle>,
    handle: SlotHandle,
    sphere: ManaSphere,
    player_max_mana: i32,
) {
    let source_slot = mana_sphere::first_overlap(chains, handle.slot, sphere, |candidate| {
        match slots.get(*live.get(&candidate)?)? {
            Actor::ManaSphere(_, row) => Some(*row),
            _ => None,
        }
    });
    let Some(source_handle) = source_slot.and_then(|s| live.get(&s)).copied() else {
        return;
    };
    let Some(Actor::ManaSphere(_, source)) = slots.remove(source_handle) else {
        unreachable!()
    };
    chains.set_map_entity_unlink(source_handle.slot);
    live.remove(&source_handle.slot);
    let Some(Actor::ManaSphere(_, target)) = slots.get_mut(handle) else {
        unreachable!()
    };
    let resources = |owner| {
        if owner == PLAYER {
            (3, player_max_mana)
        } else {
            (0, 0)
        }
    };
    mana_sphere::absorb(
        target,
        source,
        resources(sphere.player_entity_index),
        resources(source.player_entity_index),
    );
}

impl AuthoredMission {
    /// Current damageable actors projected at the source cursor. Membership
    /// order is supplied separately by the shared map chain.
    pub(super) fn archer_collision_targets(
        &self,
    ) -> Vec<crate::native_world::creatures::archer::ArrowCollisionTarget> {
        self.collision_targets(false)
    }

    pub(super) fn effect_collision_targets(
        &self,
    ) -> Vec<crate::native_world::creatures::archer::ArrowCollisionTarget> {
        self.collision_targets(true)
    }

    pub(super) fn cave_creature_targets(
        &self,
    ) -> Vec<crate::native_world::creatures::creature_24::Target> {
        self.archer_collision_targets().into_iter().map(|entry| {
            let collision = entry.target;
            if let Some(row) = self.cave_creatures.rows.get(&collision.source_slot) {
                return super::cave_creatures::target(row);
            }
            crate::native_world::creatures::creature_24::Target {
                slot: collision.source_slot,
                source_id: collision.source_id,
                class: collision.class,
                model: collision.model,
                life: if collision.source_slot == PLAYER { self.player_life } else { 1 },
                flags: entry.control_flags,
                position: collision.position,
                half_width: collision.half_width,
                ..Default::default()
            }
        }).collect()
    }

    fn collision_targets(
        &self,
        include_dying: bool,
    ) -> Vec<crate::native_world::creatures::archer::ArrowCollisionTarget> {
        use crate::native_world::{
            FireballCollisionTarget as Target,
            creatures::archer::ArrowCollisionTarget as Entry,
        };
        let mut targets = Vec::new();
        if self.player_life >= 0 || include_dying {
            targets.push(Entry {
                target: Target {
                    source_slot: PLAYER,
                    source_id: PLAYER,
                    class: 3,
                    model: 0,
                    position: self.flight.position,
                    half_width: 128,
                    vertical_offset: 0,
                    half_height: 128,
                },
                half_depth: 128,
                control_flags: 12,
                mana: self.mana,
            });
        }
        for (&slot, &handle) in &self.live {
            match self.slots.get(handle) {
                Some(Actor::Dragon(_)) => {
                    if let Some(row) = self.dragons.roots.get(&slot).filter(|row| {
                        row.source.active
                            && row.source.drawing_enabled
                            && (include_dying || row.source.life >= 0)
                    }) {
                        targets.push(row.collision_target());
                    }
                }
                Some(Actor::DragonPart(_)) => {
                    if let Some(row) = self.dragons.parts.get(&slot).filter(|row| {
                        row.active && row.drawing_enabled && (include_dying || row.life >= 0)
                    }) {
                        targets.push(super::dragons::part_collision_target(row));
                    }
                }
                Some(Actor::House(_)) => {
                    if let Some(row) = self.houses.rows.get(&slot)
                        .filter(|row| row.source.active && (include_dying || row.source.life >= 0))
                    {
                        targets.push(row.collision_target());
                    }
                }
                Some(Actor::Goat(_)) => {
                    if let Some(g) = self.goats.goats().iter().find(|g| {
                        g.entity_index == slot
                            && g.active
                            && (g.life >= 0 || include_dying)
                            && g.control_flags & 0x400 == 0
                    }) {
                        targets.push(Entry {
                            target: Target {
                                source_slot: slot,
                                source_id: g.source_id,
                                class: 5,
                                model: 1,
                                position: g.position,
                                half_width: g.collision_half_width,
                                vertical_offset: g.collision_vertical_offset,
                                half_height: g.collision_half_height,
                            },
                            half_depth: g.collision_half_depth,
                            control_flags: g.control_flags,
                            mana: g.mana,
                        });
                    }
                }
                Some(Actor::Bee(_)) => {
                    if let Some(b) =
                        self.bees.0.get(&slot).filter(|b| {
                            b.active && b.drawing_enabled && (b.life >= 0 || include_dying)
                        })
                    {
                        targets.push(Entry {
                            target: Target {
                                source_slot: slot,
                                source_id: b.entity_id,
                                class: 5,
                                model: 2,
                                position: b.position,
                                half_width: b.shift_rot_x as i16,
                                vertical_offset: b.collision_vertical_offset,
                                half_height: b.shift_rot_y as i16,
                            },
                            half_depth: b.shift_rot_x as i16,
                            control_flags: b.control_flags,
                            mana: b.mana,
                        });
                    }
                }
                Some(Actor::Firefly(_)) => {
                    if let Some(row) = self.fireflies.rows.get(&slot).filter(|r| {
                        r.source.active && r.source.drawing_enabled && (include_dying || r.alive())
                    }) {
                        targets.push(row.collision_target(slot));
                    }
                }
                Some(Actor::Skeleton(_)) => {
                    if let Some(row) = self.skeletons.0.get(&slot).filter(|row| {
                        row.active && !row.drawing_disabled() && (row.life >= 0 || include_dying)
                    }) {
                        targets.push(Entry {
                            target: Target {
                                source_slot: slot,
                                source_id: row.source_id,
                                class: 5,
                                model: 9,
                                position: row.position,
                                half_width: row.array_pitch(),
                                vertical_offset: row.array_yaw(),
                                half_height: row.array_fov(),
                            },
                            half_depth: row.array_roll(),
                            control_flags: row.control_flags,
                            mana: row.mana,
                        });
                    }
                }
                Some(Actor::CaveCreature(_)) => {
                    if let Some(row) = self.cave_creatures.rows.get(&slot).filter(|row| {
                        row.active && !self.cave_creatures.hidden(slot) && (row.life >= 0 || include_dying)
                    }) {
                        targets.push(super::cave_creatures::collision_target(row));
                    }
                }
                Some(Actor::Archer(_)) => {
                    if let Some(a) = self.archers.0.get(&slot).filter(|a| {
                        a.source.active
                            && a.source.drawing_enabled
                            && (a.source.life >= 0 || include_dying)
                    }) {
                        let s = &a.source;
                        targets.push(Entry {target:Target {source_slot:slot,source_id:a.state.entity_id,class:5,model:4,position:s.position,
                            half_width:s.shift_rot_x,vertical_offset:crate::native_world::creatures::archer::collision_vertical_offset(s.particle_index),half_height:s.shift_rot_y},
                            half_depth:s.shift_rot_x,control_flags:a.state.control_flags,mana:s.mana});
                    }
                }
                _ => {}
            }
        }
        targets
    }
}
