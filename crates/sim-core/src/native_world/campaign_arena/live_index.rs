//! Live source-slot enumeration and indexing.
use crate::native_world::*;

impl WorldObjectState {
    #[must_use]
    /// Read-only incarnation identity for observers of reused source slots.
    pub fn slot_generation(&self, slot: u16) -> u32 {
        self.slots.generation(slot)
    }

    pub(crate) fn source_phase_sidecar(&self, slot: u16) -> Option<u8> {
        self.source_phase_sidecars.get(&slot).copied()
    }

    pub(crate) fn advance_source_phase_sidecar(&mut self, slot: u16) -> Option<u8> {
        let phase = self.source_phase_sidecars.get_mut(&slot)?;
        *phase = phase.wrapping_add(1);
        Some(*phase)
    }

    pub(in crate::native_world) fn for_each_live_arena_slot(
        &self,
        mut visit: impl FnMut(u16, ArenaObjectKind),
    ) {
        for projectile in self
            .castle_projectiles
            .iter()
            .filter(|projectile| projectile.active)
        {
            visit(
                projectile.source_entity_index,
                ArenaObjectKind::CastleProjectile,
            );
        }
        for projectile in self
            .fireball_projectiles
            .iter()
            .filter(|projectile| projectile.active)
        {
            visit(
                projectile.source_entity_index,
                ArenaObjectKind::FireballProjectile,
            );
        }
        for projectile in self
            .possession_projectiles
            .iter()
            .filter(|projectile| projectile.active)
        {
            visit(
                projectile.source_entity_index,
                ArenaObjectKind::PossessionProjectile,
            );
        }
        for effect in self
            .possession_effects
            .iter()
            .filter(|effect| effect.active)
        {
            visit(
                effect.source_entity_index,
                ArenaObjectKind::PossessionEffect,
            );
        }
        for castle in self.live_castles() {
            visit(
                castle.source_entity_index,
                ArenaObjectKind::CastleRoot,
            );
        }
        for child in self.castle_children.iter().filter(|child| child.active) {
            visit(
                child.source_entity_index,
                match child.model {
                    3 => ArenaObjectKind::CastleDefender,
                    79 => ArenaObjectKind::CastleController,
                    _ => ArenaObjectKind::CastleChild,
                },
            );
        }
        for defender in self.castle_defenders.iter().filter(|row| row.active) {
            visit(
                defender.source_entity_index,
                ArenaObjectKind::CastleAuxiliary,
            );
        }
        for sphere in self.spheres.iter().filter(|sphere| sphere.active) {
            visit(
                sphere.source_entity_index,
                ArenaObjectKind::ManaSphere,
            );
        }
        for burst in self.death_bursts.iter().filter(|burst| burst.active) {
            visit(
                burst.source_entity_index,
                ArenaObjectKind::DeathBurst,
            );
        }
        for marker in self
            .player_death_markers
            .iter()
            .filter(|marker| marker.active)
        {
            visit(
                marker.source_entity_index,
                ArenaObjectKind::PlayerDeathMarker,
            );
        }
        for carrier in self.carriers.iter().filter(|carrier| carrier.active) {
            visit(
                carrier.source_entity_index,
                ArenaObjectKind::ManaCarrier,
            );
        }
        for replacement in self
            .spell_replacements
            .iter()
            .filter(|replacement| replacement.active)
        {
            visit(
                replacement.source_entity_index,
                ArenaObjectKind::SpellReplacement,
            );
        }
        for source in self.spell_pickups.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::SpellPickup,
            );
        }
        for trail in self.speed_trails.iter().filter(|trail| trail.active) {
            visit(
                trail.source_entity_index,
                ArenaObjectKind::SpeedTrail,
            );
        }
        for source in self
            .terrain_strip_close_triggers
            .iter()
            .filter(|source| source.active)
        {
            visit(
                source.source_entity_index,
                ArenaObjectKind::TerrainStripCloseTrigger,
            );
        }
        for source in self.authored_model1.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel1,
            );
        }
        for source in self.authored_model45.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel45,
            );
        }
        for source in self.authored_model13.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel13,
            );
        }
        for source in self.bee_creatures.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::BeeCreature,
            );
        }
        for source in self
            .authored_switch_producers
            .iter()
            .filter(|source| source.active)
        {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredSwitchProducer,
            );
        }
        for source in self.authored_trees.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredTree,
            );
        }
        for source in self.authored_model32.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel32,
            );
        }
        for source in self.authored_model59.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel59,
            );
        }
        for child in self
            .model59_smoke_children
            .iter()
            .filter(|child| child.active)
        {
            visit(
                child.source_entity_index,
                ArenaObjectKind::Model59SmokeChild,
            );
        }
        for source in self.authored_model53.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel53,
            );
        }
        for source in self
            .authored_model5_water_splashes
            .iter()
            .filter(|source| source.active)
        {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel5WaterSplash,
            );
        }
        for child in self
            .model13_spawned_children
            .iter()
            .filter(|child| child.active)
        {
            visit(
                child.source_entity_index,
                ArenaObjectKind::Model13SpawnedChild,
            );
        }
        for source in self.authored_model6.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel6,
            );
        }
        for child in self
            .model6_spawned_children
            .iter()
            .filter(|child| child.active)
        {
            visit(
                child.source_entity_index,
                ArenaObjectKind::Model6SpawnedChild,
            );
        }
        for source in self.authored_model17.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel17,
            );
        }
        for child in self
            .model17_spawned_children
            .iter()
            .filter(|child| child.active)
        {
            visit(
                child.source_entity_index,
                ArenaObjectKind::Model17SpawnedChild,
            );
        }
        for source in self
            .fields
            .authored_model22
            .iter()
            .filter(|source| source.active)
        {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel22,
            );
        }
        for child in self
            .fields
            .model22_spawned_children
            .iter()
            .filter(|child| child.active)
        {
            visit(
                child.source_entity_index,
                ArenaObjectKind::Model22SpawnedChild,
            );
        }
        for source in self.authored_model76.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredModel76,
            );
        }
        for child in self.model76_children.iter().filter(|child| child.active) {
            visit(
                child.source_entity_index,
                ArenaObjectKind::Model76Child,
            );
        }
        for tail in self.model76_tail_spawns.iter().filter(|tail| tail.active) {
            visit(
                tail.source_entity_index,
                ArenaObjectKind::Model76TailSpawn,
            );
        }
        for source in self.authored_class14.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredClass14,
            );
        }
        for source in self.authored_class5.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::AuthoredClass5,
            );
        }
        for child in self
            .authored_dragon_parts
            .iter()
            .filter(|child| child.active)
        {
            visit(
                child.source_entity_index,
                ArenaObjectKind::AuthoredDragonPart,
            );
        }
        for child in self
            .authored_class5_archer_children
            .iter()
            .filter(|child| child.active)
        {
            visit(
                child.source_entity_index,
                ArenaObjectKind::AuthoredClass5ArcherChild,
            );
        }
        for child in self
            .authored_class5_model3_children
            .iter()
            .filter(|child| child.active)
        {
            visit(
                child.source_entity_index,
                ArenaObjectKind::AuthoredClass5Model3Child,
            );
        }
        for source in self.house_residents.iter().filter(|source| source.active) {
            visit(
                source.source_entity_index,
                ArenaObjectKind::HouseResident,
            );
        }
        for effect in self
            .beyond_sight_effects
            .iter()
            .filter(|effect| effect.active)
        {
            visit(
                effect.source_entity_index,
                ArenaObjectKind::BeyondSightPulseEffect,
            );
        }
        for field in self
            .mana_attraction_fields
            .iter()
            .filter(|field| field.active)
        {
            visit(
                field.source_entity_index,
                ArenaObjectKind::ManaAttraction,
            );
        }
    }

    /// Return the currently live dynamic source rows in ascending source-slot
    /// order. This is the bounded arena-cursor seam: allocations and releases
    /// are observed from live projections on every pass rather than captured
    /// once at reset. Per-object movement belongs to the economy runtime.
    #[must_use]
    pub fn live_arena_slots(&self) -> Vec<(u16, ArenaObjectKind)> {
        let mut slots = BTreeMap::new();
        self.for_each_live_arena_slot(|slot, kind| {
            slots.insert(slot, kind);
        });
        slots.into_iter().collect()
    }

    /// Hidden flyers still occupy their fixed address until the following
    /// cleanup. A frozen NewEvent cursor can overwrite that current carrier.
    pub(crate) fn retained_projectile_kind(&self, slot: u16) -> Option<ArenaObjectKind> {
        if self.slots.free_slots.contains(&slot) {
            return None;
        }
        macro_rules! retained {
            ($rows:expr, $kind:ident) => {
                if $rows
                    .iter()
                    .any(|row| row.source_entity_index == slot && !row.active)
                {
                    return Some(ArenaObjectKind::$kind);
                }
            };
        }
        retained!(self.fireball_projectiles, FireballProjectile);
        retained!(self.castle_projectiles, CastleProjectile);
        retained!(self.possession_projectiles, PossessionProjectile);
        retained!(self.possession_effects, PossessionEffect);
        None
    }

    #[must_use]
    pub(in crate::native_world) fn live_arena_cursor_rows(&self) -> Vec<ArenaCursorRow> {
        let mut rows = BTreeMap::new();
        self.for_each_live_arena_slot(|slot, kind| {
            rows.insert(
                slot,
                ArenaCursorRow {
                    source_slot: slot,
                    generation: self.slot_generation(slot),
                    kind,
                },
            );
        });
        rows.into_values().collect()
    }

    /// Resolve one numeric slot with the same last-carrier-wins rule as the
    /// ordered cursor census, without allocating the complete arena census.
    #[must_use]
    pub(in crate::native_world) fn live_arena_cursor_row(
        &self,
        source_slot: u16,
    ) -> Option<ArenaCursorRow> {
        let mut final_kind = None;
        self.for_each_live_arena_slot(|slot, kind| {
            if slot == source_slot {
                final_kind = Some(kind);
            }
        });
        final_kind.map(|kind| ArenaCursorRow {
            source_slot,
            generation: self.slot_generation(source_slot),
            kind,
        })
    }

    pub(crate) fn live_arena_kind(&self, slot: u16) -> Option<ArenaObjectKind> {
        self.live_arena_cursor_row(slot).map(|row| row.kind)
    }

    /// Read the live source action-table selector for one typed arena row.
    ///
    /// `UpdateEntities_57730` reads class/action from the fixed numeric row at
    /// the moment its cursor reaches that row.  Keeping this lookup beside the
    /// carrier census prevents the campaign scheduler from dispatching a
    /// pass-start classification after an earlier callback changed the row.
    #[must_use]
    pub(in crate::native_world) fn live_arena_class_action(
        &self,
        source_slot: u16,
        kind: ArenaObjectKind,
    ) -> Option<(u8, u8)> {
        macro_rules! selector {
            ($rows:expr, $class:expr) => {
                $rows
                    .iter()
                    .find(|row| row.active && row.source_entity_index == source_slot)
                    .map(|row| ($class, row.action))
            };
            ($rows:expr) => {
                $rows
                    .iter()
                    .find(|row| row.active && row.source_entity_index == source_slot)
                    .map(|row| (row.source_class, row.action))
            };
        }

        match kind {
            ArenaObjectKind::CastleProjectile => self
                .castle_projectiles
                .iter()
                .any(|row| row.active && row.source_entity_index == source_slot)
                .then_some((9, 10)),
            ArenaObjectKind::FireballProjectile => {
                selector!(self.fireball_projectiles)
            }
            ArenaObjectKind::PossessionProjectile => {
                selector!(self.possession_projectiles)
            }
            ArenaObjectKind::PossessionEffect => selector!(self.possession_effects),
            ArenaObjectKind::CastleRoot => self
                .castle_at(source_slot)
                .map(|row| (row.source_class, row.action)),
            ArenaObjectKind::CastleChild
            | ArenaObjectKind::CastleDefender
            | ArenaObjectKind::CastleController => selector!(self.castle_children),
            ArenaObjectKind::CastleAuxiliary => self
                .castle_defenders
                .iter()
                .find(|row| row.active && row.source_entity_index == source_slot)
                .map(|row| (5, row.action)),
            ArenaObjectKind::ManaSphere => self
                .spheres
                .iter()
                .find(|row| row.active && row.source_entity_index == source_slot)
                .map(|row| (10, row.action)),
            ArenaObjectKind::ManaCarrier => self
                .carriers
                .iter()
                .any(|row| row.active && row.source_entity_index == source_slot)
                .then_some((3, 9)),
            ArenaObjectKind::DeathBurst => self
                .death_bursts
                .iter()
                .any(|row| row.active && row.source_entity_index == source_slot)
                .then_some((10, 1)),
            ArenaObjectKind::PlayerDeathMarker => self
                .player_death_markers
                .iter()
                .any(|row| row.active && row.source_entity_index == source_slot)
                .then_some((10, 42)),
            ArenaObjectKind::SpellReplacement => {
                selector!(self.spell_replacements, 15)
            }
            ArenaObjectKind::SpellPickup => selector!(self.spell_pickups, 15),
            ArenaObjectKind::SpeedTrail => self
                .speed_trails
                .iter()
                .find(|row| row.active && row.source_entity_index == source_slot)
                .map(|row| (row.class, row.action)),
            ArenaObjectKind::TerrainStripCloseTrigger => self
                .terrain_strip_close_triggers
                .iter()
                .find(|row| row.active && row.source_entity_index == source_slot)
                .map(|row| (row.class, row.action)),
            ArenaObjectKind::AuthoredModel1 => selector!(self.authored_model1, 10),
            ArenaObjectKind::AuthoredModel45 => selector!(self.authored_model45),
            ArenaObjectKind::AuthoredModel13 => selector!(self.authored_model13),
            ArenaObjectKind::BeeCreature => selector!(self.bee_creatures),
            ArenaObjectKind::Model13SpawnedChild => {
                selector!(self.model13_spawned_children)
            }
            ArenaObjectKind::AuthoredModel6 => selector!(self.authored_model6, 10),
            ArenaObjectKind::Model6SpawnedChild => {
                selector!(self.model6_spawned_children)
            }
            ArenaObjectKind::AuthoredModel17 => selector!(self.authored_model17),
            ArenaObjectKind::Model17SpawnedChild => {
                selector!(self.model17_spawned_children)
            }
            ArenaObjectKind::AuthoredModel22 => selector!(self.fields.authored_model22),
            ArenaObjectKind::Model22SpawnedChild => {
                selector!(self.fields.model22_spawned_children)
            }
            ArenaObjectKind::AuthoredModel76 => selector!(self.authored_model76),
            ArenaObjectKind::Model76Child => selector!(self.model76_children),
            ArenaObjectKind::Model76TailSpawn => {
                selector!(self.model76_tail_spawns)
            }
            ArenaObjectKind::AuthoredClass14 => selector!(self.authored_class14, 14),
            ArenaObjectKind::AuthoredClass5 => selector!(self.authored_class5, 5),
            ArenaObjectKind::AuthoredDragonPart => {
                selector!(self.authored_dragon_parts, 5)
            }
            ArenaObjectKind::AuthoredClass5ArcherChild => {
                selector!(self.authored_class5_archer_children)
            }
            ArenaObjectKind::AuthoredClass5Model3Child => {
                selector!(self.authored_class5_model3_children, 5)
            }
            ArenaObjectKind::HouseResident => selector!(self.house_residents, 5),
            ArenaObjectKind::AuthoredSwitchProducer => {
                selector!(self.authored_switch_producers)
            }
            ArenaObjectKind::AuthoredTree => selector!(self.authored_trees),
            ArenaObjectKind::AuthoredModel32 => selector!(self.authored_model32),
            ArenaObjectKind::AuthoredModel59 => selector!(self.authored_model59),
            ArenaObjectKind::Model59SmokeChild => {
                selector!(self.model59_smoke_children)
            }
            ArenaObjectKind::AuthoredModel53 => selector!(self.authored_model53),
            ArenaObjectKind::AuthoredModel5WaterSplash => {
                selector!(self.authored_model5_water_splashes)
            }
            ArenaObjectKind::BeyondSightPulseEffect => self
                .beyond_sight_effects
                .iter()
                .find(|row| row.active && row.source_entity_index == source_slot)
                .map(|row| (row.source_class, 72)),
            ArenaObjectKind::ManaAttraction => {
                selector!(self.mana_attraction_fields, 10)
            }
        }
    }

    #[must_use]
    pub const fn map_chains(&self) -> &RenderableMapChains {
        &self.map_chains
    }

    #[must_use]
    pub const fn player_mana(&self) -> i32 {
        self.player_mana
    }
}
