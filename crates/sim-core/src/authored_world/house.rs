//! Standalone House carriers using the same source callbacks as campaign Houses.
use crate::{
    FlightWorld, Position,
    combat::actors::{DamageMailboxMut, DamageWriter},
    house::{HouseParameter, HouseState, HouseStepEvent},
    native_world::{FireballCollisionTarget, creatures::archer::ArrowCollisionTarget},
    spells::castle::source::CastleBuildFootprint,
};
use std::collections::BTreeMap;

fn restrict_house_materials(before: &[u8], after: &mut [u8], bound: &[u8]) {
    for (before, after) in before.iter().zip(after.iter_mut()) {
        if before != after && !bound.contains(after) {
            *after = 1;
        }
    }
}

/// The first authored House policy is deliberately terminal and has no
/// residents. The BUILD cells themselves are package-provided content.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct HouseRecord {
    pub source: HouseState,
    pub footprint: CastleBuildFootprint,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Houses {
    pub rows: BTreeMap<u16, HouseRecord>,
    initialized: bool,
}

impl Houses {
    pub fn insert(
        &mut self,
        slot: u16,
        position: Position,
        global_rng: u32,
        scalar: u16,
        visits: u16,
        footprint: CastleBuildFootprint,
        world: &dyn FlightWorld,
    ) -> Result<Position, String> {
        if slot == 0
            || scalar == 0
            || visits == 0
            || visits > 256
            || (footprint.width, footprint.height) != (5, 5)
            || self.rows.contains_key(&slot)
        {
            return Err("invalid or repeated authored House construction".into());
        }
        let mut source = HouseState::authored_level_one_with_construction_parameters(
            slot,
            slot.wrapping_add(global_rng as u16),
            0,
            position,
            Some(world),
            scalar,
            visits,
        );
        // Flag 8 disables resident production; successor 0 makes this a
        // terminal House. Other policies need their own source consumers.
        source.parameter = HouseParameter::from_source_record(scalar, 8, 0);
        source.building_index = footprint.index;
        let position = source.position;
        self.rows.insert(slot, HouseRecord { source, footprint });
        self.initialized = true;
        Ok(position)
    }

    pub fn submit_damage(&mut self, slot: u16, damage: impl Into<i32>, owner: u16) -> bool {
        let Some(row) = self.rows.get_mut(&slot) else {
            return false;
        };
        let source = &mut row.source;
        if !source.source_retained() || source.source_id == owner {
            return false;
        }
        let mut attacker = source.pending_attacker as u16;
        let accepted = DamageMailboxMut::new(&mut source.pending_damage, &mut attacker).submit(
            damage.into(),
            owner,
            DamageWriter::Ordinary,
        );
        source.pending_attacker = attacker as i16;
        accepted
    }

    pub fn visit<W: FlightWorld>(&mut self, slot: u16, world: &W) -> Vec<HouseStepEvent> {
        self.rows
            .get_mut(&slot)
            .map_or_else(Vec::new, |row| row.source.step_source_action(world))
    }

    pub fn hash(&self, hash: &mut sha2::Sha256, global_rng: u32) {
        use sha2::Digest;
        if !self.initialized {
            return;
        }
        hash.update(b"authored-houses/v1\0");
        hash.update(global_rng.to_le_bytes());
        for (&slot, row) in &self.rows {
            let h = &row.source;
            hash.update(slot.to_le_bytes());
            hash.update([
                u8::from(h.active),
                h.action,
                h.phase,
                h.xtype,
                h.building_index,
            ]);
            hash.update(h.source_id.to_le_bytes());
            hash.update(h.control_flags.to_le_bytes());
            for value in [h.max_life, h.life, h.occupants, h.pending_damage] {
                hash.update(value.to_le_bytes());
            }
            for value in [
                h.rng,
                h.owner_entity_index,
                h.pending_attacker as u16,
                h.position.x,
                h.position.y,
                h.position.z as u16,
            ] {
                hash.update(value.to_le_bytes());
            }
            for value in [
                h.collision_vertical_offset,
                h.collision_half_width,
                h.collision_half_depth,
                h.collision_half_height,
                h.capacity,
            ] {
                hash.update(value.to_le_bytes());
            }
            hash.update([h.build_tail]);
            hash.update(h.pending_possession_owner.to_le_bytes());
            hash.update(h.pending_possession_payload.to_le_bytes());
            hash.update(h.parameter.life_mana_scalar.to_le_bytes());
            hash.update([h.parameter.flags, h.parameter.destruction_successor]);
            hash.update([
                row.footprint.index,
                row.footprint.width,
                row.footprint.height,
            ]);
            for cell in row.footprint.cells() {
                hash.update(cell);
            }
        }
    }
}

impl HouseRecord {
    /// Apply the source event through the same terrain owner used by MC2.
    /// The caller publishes the changed planes before the next source slot.
    pub fn apply_terrain(
        &mut self,
        terrain: &mut super::impact_terrain::AuthoredImpactTerrain<'_>,
        event: HouseStepEvent,
    ) -> Result<(), String> {
        match event {
            HouseStepEvent::ConstructionPass {
                position,
                remaining,
                ..
            } => terrain.edit(|world| {
                world.apply_house_construction_with_clearance(
                    position,
                    Some(remaining),
                    &self.footprint,
                    self.source.parameter.flags & 4 == 0,
                )
            }),
            HouseStepEvent::ConstructionCompleted { position, .. } => terrain.edit(|world| {
                world.apply_house_construction_with_clearance(
                    position,
                    None,
                    &self.footprint,
                    self.source.parameter.flags & 4 == 0,
                )
            }),
            HouseStepEvent::RemoveFootprint {
                position,
                rng,
                occupants,
                ..
            } => {
                let mut removal = None;
                terrain.edit(|world| {
                    removal = Some(world.apply_house_removal(
                        position,
                        rng,
                        occupants,
                        false,
                        &self.footprint,
                    )?);
                    Ok(())
                })?;
                let removal = removal.ok_or("House terrain removal did not run")?;
                if !removal.residents.is_empty() {
                    return Err("terminal House unexpectedly produced residents".into());
                }
                self.source.rng = removal.final_rng;
                self.source.occupants = removal.final_occupants;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub fn collision_target(&self) -> ArrowCollisionTarget {
        let row = &self.source;
        ArrowCollisionTarget {
            target: FireballCollisionTarget {
                source_slot: row.entity_index,
                source_id: row.source_id,
                class: crate::house::HOUSE_CLASS,
                model: crate::house::HOUSE_MODEL,
                position: row.position,
                half_width: row.collision_half_width,
                vertical_offset: row.collision_vertical_offset,
                half_height: row.collision_half_height,
            },
            half_depth: row.collision_half_depth,
            control_flags: row.control_flags,
            mana: 0,
        }
    }
}

impl super::AuthoredMission {
    fn bury_house_footprint(&mut self, owner: u16, position: Position) {
        use super::Actor;
        let cells = crate::world::terrain::disasters::mc2::burial::footprint_tiles(position, 5, 5);
        for (x, y) in cells {
            for slot in self.map_chains.entity_chain(x, y) {
                if slot == owner {
                    continue;
                }
                let Some(&handle) = self.live.get(&slot) else {
                    continue;
                };
                match self.slots.get(handle) {
                    Some(Actor::Goat(_)) => self.goats.apply_house_construction_kill(slot, owner),
                    Some(Actor::Bee(_)) => {
                        if let Some(row) = self.bees.0.get_mut(&slot).filter(|row| row.active) {
                            row.life = -1;
                            row.kill_credit_entity_index = owner;
                            row.damage_attacker_entity_index = owner;
                        }
                    }
                    Some(Actor::Archer(_)) => {
                        if let Some(row) = self
                            .archers
                            .0
                            .get_mut(&slot)
                            .filter(|row| row.source.active)
                        {
                            row.source.life = -1;
                            row.source.word_0x24 = owner;
                            row.source.word_0x26 = owner;
                        }
                    }
                    Some(Actor::Dragon(_)) => {
                        if let Some(row) = self
                            .dragons
                            .roots
                            .get_mut(&slot)
                            .filter(|row| row.source.active)
                        {
                            row.source.life = -1;
                            row.source.word_0x24 = owner;
                            row.source.word_0x26 = owner;
                        }
                    }
                    Some(Actor::DragonPart(_)) => {
                        if let Some(row) =
                            self.dragons.parts.get_mut(&slot).filter(|row| row.active)
                        {
                            row.life = -1;
                            row.word_0x24 = owner;
                            row.word_0x26 = owner;
                        }
                    }
                    Some(Actor::Firefly(_)) => {
                        if let Some(row) = self
                            .fireflies
                            .rows
                            .get_mut(&slot)
                            .filter(|row| row.source.active)
                        {
                            row.source.life = -1;
                            row.source.word_0x24 = owner;
                            row.source.word_0x26 = owner;
                        }
                    }
                    Some(Actor::Skeleton(_)) => {
                        if let Some(row) = self.skeletons.0.get_mut(&slot).filter(|row| row.active)
                        {
                            row.set_life(-1);
                            row.set_damage_result_words(owner, owner);
                        }
                    }
                    Some(Actor::CaveCreature(_)) => {
                        if let Some(row) = self.cave_creatures.rows.get_mut(&slot).filter(|row| row.active) {
                            row.life = -1;
                            row.killer = owner;
                            row.attacker = owner;
                        }
                    }
                    Some(Actor::Stone(_)) => {
                        if let Some(Actor::Stone(stone)) = self.slots.get_mut(handle) {
                            stone.hidden = true;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Visit at the normal source cursor. A hidden action-53 row is reclaimed
    /// on its following visit, leaving the original identity observable for
    /// the rest of the demolition pass.
    pub(super) fn visit_authored_house(&mut self, slot: u16) -> Result<bool, String> {
        let previous = self
            .houses
            .rows
            .get(&slot)
            .ok_or("authored House lost its slot")?
            .clone();
        if !previous.source.active {
            self.houses.rows.remove(&slot);
            return Ok(true);
        }
        let events = {
            let world = super::terrain::WorldTerrain {
                planes: &self.world.terrain,
                predicted: &self.predicted,
            };
            self.houses.visit(slot, &world)
        };
        for event in &events {
            if let HouseStepEvent::ConstructionPass {
                position,
                source_id,
                first_pass: true,
                ..
            } = *event
            {
                self.bury_house_footprint(source_id, position);
            }
        }
        let mut terrain = super::impact_terrain::AuthoredImpactTerrain {
            base: &self.world.terrain,
            changed: None,
            predicted: &self.predicted,
            environment: self.package.environment,
            rng: self.effect_terrain_rng,
        };
        for event in events {
            if let Err(error) = self
                .houses
                .rows
                .get_mut(&slot)
                .ok_or("authored House changed identity during its visit")?
                .apply_terrain(&mut terrain, event)
            {
                self.houses.rows.insert(slot, previous);
                return Err(error);
            }
        }
        self.effect_terrain_rng = terrain.rng;
        if let Some(mut changed) = terrain.changed {
            // Source BUILD topology selects MC2 material indices. A standalone
            // package binds only its own subset, so retain every bound result
            // and map newly produced, unbound indices to its required House
            // construction material 1. Unchanged cells remain untouched.
            restrict_house_materials(
                &self.world.terrain.material,
                &mut changed.material,
                &self.package.materials.material_ids,
            );
            self.world.terrain = changed;
            self.presentation
                .refresh_terrain_planes(&self.world.terrain);
            self.effect_terrain_revision = self.effect_terrain_revision.wrapping_add(1);
            self.effect_terrain_digest = super::effects::terrain_digest(&self.world.terrain);
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authored_world::{impact_terrain::AuthoredImpactTerrain, terrain::WorldTerrain};
    use sim_definition::authored_world::{AuthoredTerrain, EnvironmentProfile};
    use std::cell::Cell;

    #[test]
    fn house_terrain_maps_only_new_unbound_source_materials() {
        let before = [2, 2, 2, 8];
        let mut after = [8, 3, 2, 8];
        restrict_house_materials(&before, &mut after, &[1, 2, 3]);
        assert_eq!(after, [1, 3, 2, 8]);
    }

    #[test]
    #[ignore = "requires the generated independent authored House package"]
    fn occupied_house_build_buries_source_actors_and_keeps_bound_terrain() {
        use super::super::{Actor, AuthoredMission};
        use sim_definition::authored_world::AuthoredWorldPackage;
        use std::sync::Arc;

        let path = std::env::var_os("MC_AUTHORED_HOUSE_OCCUPIED")
            .expect("set MC_AUTHORED_HOUSE_OCCUPIED to the occupied House package");
        let package = Arc::new(
            AuthoredWorldPackage::load(
                std::path::Path::new(&path),
                &sim_definition::engine_capabilities().unwrap(),
                &sim_definition::default_catalog().unwrap(),
            )
            .unwrap(),
        );
        let mut mission = AuthoredMission::open(&package.definition, package.clone()).unwrap();
        let mut goat = None;
        let mut stone = None;
        let mut house = None;
        for (&slot, &handle) in &mission.live {
            match mission.slots.get(handle).unwrap() {
                Actor::Goat(_) => goat = Some((slot, handle)),
                Actor::Stone(_) => stone = Some((slot, handle)),
                Actor::House(_) => house = Some((slot, handle)),
                _ => {}
            }
        }
        let (goat_slot, _) = goat.expect("fixture Goat");
        let (stone_slot, stone_handle) = stone.expect("fixture Stone");
        let (house_slot, _) = house.expect("fixture House");
        assert!(
            goat_slot < house_slot && stone_slot < house_slot,
            "earlier source actors visit before the House burial"
        );
        let check_materials = |mission: &AuthoredMission| {
            assert!(
                mission
                    .world
                    .terrain
                    .material
                    .iter()
                    .all(|material| package.materials.material_ids.contains(material))
            )
        };
        check_materials(&mission);
        mission.advance(crate::PlayerCommand::default()).unwrap();
        let goat = mission
            .goats
            .goats()
            .iter()
            .find(|row| row.entity_index == goat_slot)
            .unwrap();
        assert_eq!(
            (goat.life, goat.kill_credit_entity, goat.current_attacker),
            (-1, house_slot as i16, house_slot as i16)
        );
        assert!(matches!(mission.slots.get(stone_handle), Some(Actor::Stone(row)) if row.hidden));
        assert!(
            mission.map_chains.is_linked(stone_slot),
            "hidden scenery retains its same-pass map link"
        );
        assert!(!mission.completed());
        check_materials(&mission);
        mission.advance(crate::PlayerCommand::default()).unwrap();
        assert!(
            mission.slots.get(stone_handle).is_none(),
            "hidden scenery reclaims at the next boundary"
        );
        check_materials(&mission);
        mission.advance(crate::PlayerCommand::default()).unwrap();
        assert_eq!(mission.houses.rows[&house_slot].source.life, 1000);
        check_materials(&mission);
        assert!(mission.houses.submit_damage(house_slot, 1001, 1));
        mission.advance(crate::PlayerCommand::default()).unwrap();
        assert!(
            !mission.completed(),
            "lethal House damage keeps its source removal tail"
        );
        mission.advance(crate::PlayerCommand::default()).unwrap();
        assert!(
            !mission.completed(),
            "hidden House survives the current pass"
        );
        check_materials(&mission);
        mission.advance(crate::PlayerCommand::default()).unwrap();
        assert!(
            mission.completed(),
            "target-death completes only after source reclaim"
        );
        check_materials(&mission);
    }

    #[test]
    fn terminal_house_uses_source_build_damage_and_removal_on_authored_terrain() {
        let mut planes = AuthoredTerrain {
            ground: vec![20; 65536].into_boxed_slice(),
            material: vec![26; 65536].into_boxed_slice(),
            shade: None,
            angles: None,
            water: None,
            ceiling: None,
        };
        let original = planes.clone();
        let predicted = Cell::new(Position { x: 0, y: 0, z: 0 });
        let footprint =
            CastleBuildFootprint::from_owner_cells(37, 5, 5, &[1, 8].repeat(25)).unwrap();
        let mut houses = Houses::default();
        let position = Position {
            x: 20 << 8,
            y: 20 << 8,
            z: 0,
        };
        houses
            .insert(
                7,
                position,
                99,
                1,
                3,
                footprint,
                &WorldTerrain {
                    planes: &planes,
                    predicted: &predicted,
                },
            )
            .unwrap();
        assert_eq!(
            (houses.rows[&7].source.action, houses.rows[&7].source.life),
            (crate::house::HOUSE_TERRAIN_TO_LIVE_ACTION, 3)
        );
        let mut rng = 0;
        for _ in 0..3 {
            let events = houses.visit(
                7,
                &WorldTerrain {
                    planes: &planes,
                    predicted: &predicted,
                },
            );
            let mut terrain = AuthoredImpactTerrain {
                base: &planes,
                changed: None,
                predicted: &predicted,
                environment: EnvironmentProfile::Day,
                rng,
            };
            for event in events {
                houses
                    .rows
                    .get_mut(&7)
                    .unwrap()
                    .apply_terrain(&mut terrain, event)
                    .unwrap();
            }
            rng = terrain.rng;
            if let Some(changed) = terrain.changed {
                planes = changed;
            }
        }
        assert_ne!(planes.ground, original.ground);
        assert_eq!(
            (houses.rows[&7].source.action, houses.rows[&7].source.life),
            (crate::house::HOUSE_LIVE_ACTION, 1000)
        );
        assert!(houses.submit_damage(7, 1001, 1));
        let events = houses.visit(
            7,
            &WorldTerrain {
                planes: &planes,
                predicted: &predicted,
            },
        );
        assert!(matches!(
            events.as_slice(),
            [HouseStepEvent::DestructionStarted {
                attacker_entity_index: 1,
                ..
            }]
        ));
        assert_eq!(
            houses.rows[&7].source.action,
            crate::house::HOUSE_REMOVE_ACTION
        );
        let events = houses.visit(
            7,
            &WorldTerrain {
                planes: &planes,
                predicted: &predicted,
            },
        );
        assert!(matches!(
            events.as_slice(),
            [HouseStepEvent::RemoveFootprint { .. }]
        ));
        let mut terrain = AuthoredImpactTerrain {
            base: &planes,
            changed: None,
            predicted: &predicted,
            environment: EnvironmentProfile::Day,
            rng,
        };
        for event in events {
            houses
                .rows
                .get_mut(&7)
                .unwrap()
                .apply_terrain(&mut terrain, event)
                .unwrap();
        }
        assert!(terrain.changed.is_some());
        assert!(!houses.rows[&7].source.active);
        assert_eq!(houses.rows[&7].source.parameter.destruction_successor, 0);
    }
}
