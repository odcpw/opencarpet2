//! Authored arena and damage routing for the shared Fireball mechanics.

use super::{
    PLAYER, archers::Archers, bees::Bees, dragons, fireflies::Fireflies, house::Houses,
    skeletons::Skeletons,
};
use crate::{
    FlightWorld, Position,
    combat::area::Shape,
    goat::GoatFamily,
    level_definition::FIREBALL_PROPERTIES,
    spell_activation::{self, SpellActivationHolder, SpellCasterState},
    spells::fireball::{
        LaunchSpeed, LifetimeBoundary, OverlapArithmetic, ProjectileFlight, TerrainContact, age,
        overlaps, probe_terrain,
    },
};

/// Live Fireball holder, whose activation and cooldown follow the shared
/// source rules. The loadout owns only menu assignment and tier selection.
#[derive(Debug, Default)]
pub(super) struct FireballHolder {
    pub(super) cooldown: u16,
}

impl FireballHolder {
    pub(super) fn visit(
        &mut self,
        spell_tier: u8,
        tier: usize,
        cost: i32,
        held: bool,
        mana: i32,
        alive: bool,
    ) -> Option<(usize, i32)> {
        let rules = FIREBALL_PROPERTIES.tiers[tier];
        let phase = spell_activation::fireball::step(spell_activation::fireball::Input {
            active: self.cooldown as i16,
            duration: rules.cooldown as i16,
            timer: self.cooldown,
            parent_present: true,
            gate: alive,
        });
        self.cooldown = phase.active as u16;
        if !held || !alive || self.cooldown != 0 || mana < cost {
            return None;
        }
        let mut holder = SpellActivationHolder {
            level_gate: spell_tier as i8,
            activation_value: rules.cooldown,
            mana_cost: cost,
            ..Default::default()
        };
        let mut caster = SpellCasterState {
            entity_index: PLAYER,
            mana,
            ..Default::default()
        };
        let activated = spell_activation::activate_spell(
            &mut caster,
            Some(&mut holder),
            0,
            false,
            &mut Vec::new(),
        );
        let fresh = spell_activation::fireball::step(spell_activation::fireball::Input {
            active: holder.active_value,
            duration: rules.cooldown as i16,
            timer: 0,
            parent_present: true,
            gate: activated,
        });
        (fresh.launch && fresh.charge).then_some((tier, cost))
    }

    pub(super) fn launched(&mut self, tier: usize) {
        self.cooldown = FIREBALL_PROPERTIES.tiers[tier].cooldown;
    }
}

const COLLISION_SHAPE: Shape = Shape {
    half_width: 128,
    half_depth: 128,
    vertical_offset: 0,
    half_height: 128,
};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Fireball {
    pub(super) flight: ProjectileFlight,
    pub(super) damage: u16,
}

impl Fireball {
    pub(super) fn launch(position: Position, yaw: i16, pitch: i16, damage: u16) -> Self {
        Self {
            flight: ProjectileFlight::launch(
                FIREBALL_PROPERTIES,
                position,
                yaw,
                pitch,
                LaunchSpeed::Fixed,
            ),
            damage,
        }
    }

    /// Return true when the scheduler should publish impact and retire the shot.
    pub(super) fn advance(&mut self, world: &impl FlightWorld, mut targets: Targets<'_>) -> bool {
        let flight = &mut self.flight;
        ProjectileFlight::advance(&mut flight.position, flight.yaw, flight.pitch, flight.speed);
        let expired = age(&mut flight.life, LifetimeBoundary::Zero);
        targets.hit(flight.position, self.damage)
            || expired
            || probe_terrain(world, flight.position, TerrainContact::Point)
                .contact_height
                .is_some()
    }
}

pub(super) struct Targets<'a> {
    pub(super) god_mode: bool,
    pub(super) goats: &'a mut GoatFamily,
    pub(super) bees: &'a mut Bees,
    pub(super) archers: &'a mut Archers,
    pub(super) skeletons: &'a mut Skeletons,
    pub(super) cave_creatures: &'a mut super::cave_creatures::CaveCreatures,
    pub(super) fireflies: &'a mut Fireflies,
    pub(super) houses: &'a mut Houses,
    pub(super) dragons: &'a mut dragons::Dragons,
}

impl Targets<'_> {
    fn hit(&mut self, position: Position, damage: u16) -> bool {
        let hit = |target, half_width, vertical_offset, half_height| {
            overlaps(
                position,
                COLLISION_SHAPE,
                target,
                Shape {
                    half_width,
                    half_depth: half_width,
                    vertical_offset,
                    half_height,
                },
                OverlapArithmetic::Wrapping,
            )
        };
        let goat = self
            .goats
            .goats()
            .iter()
            .find(|g| {
                g.active
                    && g.life >= 0
                    && hit(
                        g.position,
                        g.collision_half_width,
                        g.collision_vertical_offset,
                        g.collision_half_height,
                    )
            })
            .map(|g| g.entity_index);
        let bee = self
            .bees
            .0
            .iter()
            .find(|(_, bee)| {
                bee.drawing_enabled
                    && bee.life >= 0
                    && hit(
                        bee.position,
                        bee.shift_rot_x as i16,
                        bee.collision_vertical_offset,
                        bee.shift_rot_y as i16,
                    )
            })
            .map(|(&slot, _)| slot);
        let archer = self
            .archers
            .0
            .iter()
            .find(|(_, row)| {
                let a = &row.source;
                a.active
                    && a.drawing_enabled
                    && a.life >= 0
                    && hit(
                        a.position,
                        a.shift_rot_x,
                        crate::native_world::creatures::archer::collision_vertical_offset(
                            a.particle_index,
                        ),
                        a.shift_rot_y,
                    )
            })
            .map(|(&slot, _)| slot);
        let skeleton = self
            .skeletons
            .0
            .iter()
            .find(|(_, row)| {
                row.active
                    && !row.drawing_disabled()
                    && row.life >= 0
                    && hit(
                        row.position,
                        row.array_pitch(),
                        row.array_yaw(),
                        row.array_fov(),
                    )
            })
            .map(|(&slot, _)| slot);
        let firefly = self.fireflies.rows.iter().find_map(|(&slot, row)| {
            let shape = row.collision_target(slot).target;
            (row.alive()
                && hit(
                    shape.position,
                    shape.half_width,
                    shape.vertical_offset,
                    shape.half_height,
                ))
            .then_some(slot)
        });
        let house = self.houses.rows.iter().find_map(|(&slot, row)| {
            let shape = row.collision_target().target;
            (row.source.active
                && hit(
                    shape.position,
                    shape.half_width,
                    shape.vertical_offset,
                    shape.half_height,
                ))
            .then_some(slot)
        });
        let dragon = self
            .dragons
            .roots
            .values()
            .filter(|row| row.alive())
            .map(|row| row.collision_target().target)
            .chain(
                self.dragons
                    .parts
                    .values()
                    .filter(|row| row.active && row.drawing_enabled && row.life >= 0)
                    .map(|row| dragons::part_collision_target(row).target),
            )
            .filter(|shape| {
                hit(
                    shape.position,
                    shape.half_width,
                    shape.vertical_offset,
                    shape.half_height,
                )
            })
            .map(|shape| shape.source_slot)
            .min();
        let cave_creature = self.cave_creatures.rows.values().find(|row| {
            row.active && row.life >= 0 && !self.cave_creatures.hidden(row.slot)
                && hit(row.position, row.half_width, row.vertical_extent, row.half_height)
        }).map(|row| row.slot);
        // Preserve each family's visit order before taking the lowest slot
        // among family candidates.
        let Some(slot) = [goat, bee, archer, skeleton, firefly, house, dragon, cave_creature]
            .into_iter()
            .flatten()
            .min()
        else {
            return false;
        };
        let damage = if self.god_mode && damage != 0 {
            crate::debug_cheats::LETHAL_DAMAGE
        } else {
            i32::from(damage)
        };
        if Some(slot) == dragon {
            self.dragons.submit_damage(slot, damage, PLAYER);
        } else if Some(slot) == house {
            self.houses.submit_damage(slot, damage, PLAYER);
        } else if Some(slot) == firefly {
            self.fireflies
                .submit_damage(slot, damage, PLAYER);
        } else if Some(slot) == bee {
            self.bees.submit_damage(slot, damage, PLAYER);
        } else if Some(slot) == archer {
            self.archers.submit_damage(slot, PLAYER, damage);
        } else if Some(slot) == skeleton {
            self.skeletons
                .submit_damage(slot, PLAYER, damage);
        } else if Some(slot) == cave_creature {
            self.cave_creatures.submit_damage(
                slot, damage, PLAYER, crate::combat::actors::DamageWriter::Ordinary,
            );
        } else {
            self.goats.submit_source_damage(slot, damage, PLAYER);
        }
        true
    }
}
