//! Source-ordered construction shared by initial levels and activation groups.
use super::{
    Actor, PLAYER, archers::Archers, bees::Bees, pickup, scenery, spatial, switch, tile_point,
};
use crate::{
    FlightWorld,
    goat::GoatFamily,
    renderable_map_chain::RenderableMapChains,
    slot_arena::{SlotArena, SlotHandle},
};
use sim_definition::{
    authored_world::EffectiveAuthoredWorld,
    level_definition::{
        BuildingKind, CreatureKind, LevelEntityDefinition, LevelEntityKind, SceneryKind, SpellKind, SwitchKind,
    },
};
use std::collections::BTreeMap;

pub(super) struct SpawnContext<'a> {
    pub world: &'a dyn FlightWorld,
    pub effective: &'a EffectiveAuthoredWorld,
    pub slots: &'a mut SlotArena<Actor>,
    pub live: &'a mut BTreeMap<u16, SlotHandle>,
    pub map: &'a mut RenderableMapChains,
    pub goats: &'a mut GoatFamily,
    pub bees: &'a mut Bees,
    pub archers: &'a mut Archers,
    pub fireflies: &'a mut super::fireflies::Fireflies,
    pub dragons: &'a mut super::dragons::Dragons,
    pub houses: &'a mut super::house::Houses,
    pub skeletons: &'a mut super::skeletons::Skeletons,
    pub cave_creatures: &'a mut super::cave_creatures::CaveCreatures,
    pub global_rng: u32,
    pub legacy_initial_pickup_phase: bool,
}
impl SpawnContext<'_> {
    /// Return None on ordinary arena exhaustion, preserving source scan order.
    pub fn spawn(&mut self, entity: &LevelEntityDefinition) -> Result<Option<SlotHandle>, String> {
        if entity.activation_group().is_some() {
            return Err("unsupported source activation relation".into());
        }
        let tile = entity.position();
        if tile.x >= 256 || tile.y >= 256 {
            return Err("entity is outside terrain".into());
        }
        let mut point = tile_point(tile);
        point.z = self.world.ground_height(point);
        let switch_group = if entity.kind() == LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger)
        {
            Some(
                self.effective
                    .activation_groups
                    .iter()
                    .find(|group| &group.trigger == entity.id())
                    .ok_or("area-entry switch has no authored activation group")?
                    .id
                    .clone(),
            )
        } else {
            None
        };
        if entity.kind() == LevelEntityKind::Creature(CreatureKind::Dragon)
            && self.slots.free_slots().len()
                < crate::native_world::creatures::dragon::DRAGON_PART_COUNT
        {
            return Ok(None);
        }
        let handle = self.slots.allocate_with(|handle| {
            if let Some(config) = entity.mana_sphere() {
                let owner = if config.owned_by_player { PLAYER } else { 0 };
                return Actor::ManaSphere(
                    Some(entity.id().clone()),
                    crate::world::mana::ManaSphere::at_rest(
                        handle.slot,
                        handle.slot,
                        point,
                        config.mana,
                        owner,
                    ),
                );
            }
            match entity.kind() {
                LevelEntityKind::Creature(CreatureKind::Dragon) => {
                    Actor::Dragon(entity.id().clone())
                }
                LevelEntityKind::Creature(CreatureKind::Goat) => Actor::Goat(entity.id().clone()),
                LevelEntityKind::Creature(CreatureKind::Bee) => Actor::Bee(entity.id().clone()),
                LevelEntityKind::Creature(CreatureKind::Firefly) => {
                    Actor::Firefly(entity.id().clone())
                }
                LevelEntityKind::Creature(CreatureKind::Archer) => {
                    Actor::Archer(entity.id().clone())
                }
                LevelEntityKind::Creature(CreatureKind::Skeleton) => {
                    Actor::Skeleton(Some(entity.id().clone()))
                }
                LevelEntityKind::Creature(CreatureKind::Creature24) => {
                    Actor::CaveCreature(entity.id().clone())
                }
                LevelEntityKind::Scenery(SceneryKind::Stone) => {
                    Actor::Stone(scenery::Stone::new(entity.id().clone(), point))
                }
                LevelEntityKind::Scenery(SceneryKind::SecretPortal) => {
                    Actor::SecretPortal(super::portal::SecretPortal::new(
                        entity.id().clone(),
                        self.effective.secret_portals.get(entity.id()).expect("validated secret portal").clone(),
                        point, handle.slot,
                    ))
                }
                LevelEntityKind::Building(BuildingKind::House) => Actor::House(entity.id().clone()),
                LevelEntityKind::SpellPickup(SpellKind::Fireball) => {
                    Actor::FireballPickup(pickup::FireballPickup::new(
                        entity.id().clone(),
                        point,
                        if self.legacy_initial_pickup_phase {
                            0
                        } else {
                            handle.slot
                        },
                    ))
                }
                LevelEntityKind::Switch(SwitchKind::AreaEntryTrigger) => {
                    Actor::AreaEntry(switch::AreaEntry::new(
                        entity.id().clone(),
                        switch_group.expect("validated group"),
                        point,
                        entity
                            .switch_overlap()
                            .expect("validated switch overlap")
                            .overlap_extent_tiles(),
                        handle.slot,
                    ))
                }
                _ => unreachable!("authored level validated before construction"),
            }
        });
        let Some(handle) = handle else {
            return Ok(None);
        };
        if entity.kind() == LevelEntityKind::Building(BuildingKind::House) {
            let config = entity.house_construction().ok_or("House lacks construction properties")?;
            let cells = self.effective.house_footprints.get(entity.id()).ok_or("House lacks BUILD footprint")?;
            let footprint = crate::spells::castle::source::CastleBuildFootprint::from_owner_cells(
                crate::house::AUTHORED_HOUSE_BUILDING_INDEX,
                sim_definition::authored_house::AuthoredHouseFootprint::WIDTH,
                sim_definition::authored_house::AuthoredHouseFootprint::HEIGHT,
                &cells.bytes(),
            )?;
            point = self.houses.insert(handle.slot, point, self.global_rng,
                config.life_mana_scalar(), config.construction_visits(), footprint, self.world)?;
        }
        if let LevelEntityKind::Creature(creature) = entity.kind() {
            let max_life = i32::try_from(
                entity
                    .creature_health()
                    .ok_or("authored creature lacks typed health")?
                    .max_life(),
            )
            .map_err(|_| "creature health exceeds gameplay range")?;
            match creature {
                CreatureKind::Creature24 => self.cave_creatures.insert(
                    handle, point, max_life, self.global_rng,
                    self.effective.classes.assigned(entity.id())
                        .and_then(sim_definition::authored_class::AuthoredCreatureClass::ground_properties),
                )?,
                CreatureKind::Archer => self.archers.insert(
                    handle.slot,
                    handle.generation,
                    point,
                    max_life,
                    self.global_rng,
                )?,
                CreatureKind::Dragon => {
                    self.dragons
                        .insert_root(handle.slot, point, max_life, self.global_rng)?;
                    for _ in 0..crate::native_world::creatures::dragon::DRAGON_PART_COUNT {
                        let Some(part) =
                            self.slots.allocate(Actor::DragonPart(entity.id().clone()))
                        else {
                            break;
                        };
                        self.dragons.insert_part(handle.slot, part.slot)?;
                        spatial::link(self.map, part.slot, self.dragons.parts[&part.slot].position);
                        self.live.insert(part.slot, part);
                    }
                }
                CreatureKind::Firefly => {
                    self.fireflies
                        .insert(handle.slot, point, max_life, self.global_rng)?
                }
                CreatureKind::Skeleton => {
                    if crate::native_world::campaign_shared_families::skeleton_placement_blocked(
                        self.world,
                        point,
                        u32::MAX,
                        0,
                    ) {
                        return Err("authored Skeleton placement is blocked".into());
                    }
                    self.skeletons
                        .insert(handle.slot, point, max_life, self.global_rng)?;
                }
                CreatureKind::Bee => {
                    use crate::native_world::creatures::bee::{
                        BeeCreatureOrigin, construct_with_properties,
                    };
                    let properties = self
                        .effective
                        .bee_properties(entity.id())
                        .ok_or("Bee lacks bound class properties")?;
                    let mut row = construct_with_properties(
                        handle.slot,
                        handle.slot,
                        0,
                        BeeCreatureOrigin::InitialPackage,
                        point,
                        max_life,
                        *properties,
                    )
                    .ok_or("invalid Bee constructor")?;
                    if self.effective.player_summons.contains(entity.id()) {
                        crate::native_world::creatures::bee::bind_army_member(&mut row, PLAYER, PLAYER);
                    }
                    self.bees.0.insert(handle.slot, row);
                }
                CreatureKind::Goat => {
                    self.goats
                        .add_authored_goat(handle.slot, handle.slot, 0, point, max_life)?;
                    if let Some(variant) = self.effective.goat_properties(entity.id()) {
                        self.goats.bind_authored_movement(
                            handle.slot,
                            variant.speed,
                            variant.perception_radius,
                            variant.decision_cadence,
                        )?;
                    }
                }
                _ => unreachable!("authored creature validated"),
            }
        }
        spatial::link(self.map, handle.slot, point);
        self.live.insert(handle.slot, handle);
        Ok(Some(handle))
    }
}
