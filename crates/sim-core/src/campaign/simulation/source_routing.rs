//! Read-only source carrier selection, callback routing, and phase lookup.

use super::{
    ResolvedSourcePlan, ResolvedSourceVisit, SourceRoute, dynamic_phase, fireball, morph,
    possession, rival_spells, update_key,
};
use crate::campaign::dispatch::{CAMPAIGN_BEHAVIOR_REGISTRY, ExistingHandler};
use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    ArenaCursorRow, ArenaObjectKind, BadStone, CASTLE_SPELL_FAMILY, CampaignSpellState, GoatFamily,
    PhysicalSpellActionRole, SettlementState, creatures, physical_spell_action,
};

pub(super) struct SourceVisitLookup<'a> {
    pub(super) arena: &'a SourceArena,
    pub(super) spells: &'a CampaignSpellState,
    pub(super) ordinary: &'a SettlementState,
    pub(super) goats: &'a GoatFamily,
    pub(super) bad_stones: &'a [BadStone],
    pub(super) replay_legacy_spell_pickup: bool,
    #[cfg(test)]
    pub(super) local_player: u16,
}

impl SourceVisitLookup<'_> {
    pub(super) fn is_rival_holder(&self, slot: u16) -> bool {
        rival_spells::is_rival_holder(self.arena, self.spells, slot)
    }

    pub(super) fn resolve(
        &self,
        source_slot: u16,
        player_entity_index: u16,
    ) -> Option<ResolvedSourcePlan> {
        let dynamic_row = self.arena.live_arena_cursor_row(source_slot);
        // Raw entities retain parse_entities' slot/index invariant through
        // allocation and reclaim. Read the current slot directly; route and
        // phase are still resolved afresh at every scheduler visit.
        // The fixed player address can be reused by NewEvent. Only the
        // current raw player callback belongs to the player route; a live
        // replacement carrier keeps its own route and authoritative phase.
        let current_player_callback = source_slot == player_entity_index
            && dynamic_row.is_none()
            && self
                .arena
                .entities
                .get(usize::from(source_slot))
                .is_some_and(|row| {
                    row.active
                        && row.index == source_slot
                        && row.class == 3
                        && CAMPAIGN_BEHAVIOR_REGISTRY
                            .entry(&update_key(row.class, row.action))
                            .is_some_and(|entry| entry.handler == ExistingHandler::PlayerFlight)
                });

        let dynamic_spell = dynamic_row.filter(|row| {
            matches!(
                row.kind,
                ArenaObjectKind::SpellPickup | ArenaObjectKind::SpellReplacement
            )
        });
        // A dynamic actor owns the address even if the raw record still
        // contains an imported spell. Only the current spell can be visited.
        let raw_spell = self
            .arena
            .entities
            .get(usize::from(source_slot))
            .filter(|row| {
                (dynamic_row.is_none() || dynamic_spell.is_some())
                    && row.active
                    && row.index == source_slot
                    && row.class == 15
            });
        let shared_spell = raw_spell.and_then(|raw| {
            self.spells.pickup(source_slot).filter(|row| {
                row.active
                    && (row.class, row.model, row.action) == (raw.class, raw.model, raw.action)
            })
        });

        let route_and_selector = if current_player_callback {
            self.arena
                .entities
                .get(usize::from(source_slot))
                .filter(|row| row.active && row.index == source_slot)
                .map(|row| (SourceRoute::Player, row.class, row.action))
        } else if let Some(holder) = shared_spell.filter(|row| row.model < 26 && row.action == 78) {
            // Model26 theft changes the existing holder into the shared
            // detached-return callback, independently of its spell family.
            Some((SourceRoute::ImportedSpellSource, holder.class, holder.action))
        } else if let Some(row) = dynamic_spell {
            // A NewEvent-backed pickup or replacement is already authoritative in the
            // shared dynamic arena. Keep it on that route so the imported-row
            // projection below cannot replace it with the inactive reset row
            // at the same numeric slot. Descriptor-imported pickups have no
            // dynamic arena identity and continue through ImportedSpellSource.
            self.arena
                .objects
                .live_arena_class_action(source_slot, row.kind)
                .map(|(class, action)| (SourceRoute::Dynamic(row), class, action))
        } else if let Some(holder) = raw_spell.filter(|row| morph::is_morph_holder(row)) {
            Some((SourceRoute::ImportedSpellSource, holder.class, holder.action))
        } else if let Some(pickup) = shared_spell.filter(|row| {
            self.replay_legacy_spell_pickup && (source_slot, row.model, row.action) == (75, 3, 10)
        }) {
            // Historical recordings retain the old slot-75 callback. Current
            // recordings use the source-ordered generic class-15 path.
            Some((SourceRoute::SpeedPickup, pickup.class, pickup.action))
        } else if let Some(pickup) = shared_spell.filter(|row| {
            row.model < 26
                && ((row.model >= 3
                    && physical_spell_action(row.model, PhysicalSpellActionRole::Active)
                        == Some(row.action))
                    || physical_spell_action(
                        row.model,
                        PhysicalSpellActionRole::OrdinaryPickup,
                    ) == Some(row.action)
                    || (CAMPAIGN_BEHAVIOR_REGISTRY
                        .entry(&update_key(row.class, row.action))
                        .is_some_and(|entry| entry.handler == ExistingHandler::SpellHolderAndPickup)
                        && physical_spell_action(
                            row.model,
                            PhysicalSpellActionRole::PersistentPickup,
                        ) == Some(row.action)))
        }) {
            Some((
                SourceRoute::ImportedSpellSource,
                pickup.class,
                pickup.action,
            ))
        } else if raw_spell.is_some()
            && let Some(holder) = possession::source_holder(self.arena, self.spells, source_slot, false)
        {
            Some((SourceRoute::PossessionHolder, holder.class, holder.action))
        } else if raw_spell.is_some()
            && let Some(holder) = fireball::source_holder(self.arena, self.spells, source_slot, false)
        {
            Some((SourceRoute::FireballHolder, holder.class, holder.action))
        } else if let Some(holder) = shared_spell.filter(|row| {
            row.model == CASTLE_SPELL_FAMILY && row.action == CASTLE_SPELL_FAMILY.saturating_mul(3)
        }) {
            Some((SourceRoute::CastleHolder, holder.class, holder.action))
        } else if let Some(stone) = self.bad_stones
            .iter()
            .find(|stone| stone.entity.active && stone.entity.index == source_slot)
        {
            Some((
                SourceRoute::BadStone,
                stone.entity.class,
                stone.entity.action,
            ))
        } else if let Some(exit_switch) = self.arena.entities.get(usize::from(source_slot)).filter(|entity| {
            entity.active && entity.index == source_slot && entity.class == 11 && entity.model == 4
        }) {
            Some((
                SourceRoute::ExitSwitch,
                exit_switch.class,
                exit_switch.action,
            ))
        } else if let Some(house) = self.ordinary
            .houses()
            .iter()
            .find(|house| house.active && house.entity_index == source_slot)
        {
            Some((SourceRoute::House, 10, house.action))
        } else if let Some(villager) = self.ordinary
            .villagers()
            .iter()
            .find(|villager| villager.active && villager.entity_index == source_slot)
        {
            Some((SourceRoute::Villager, 5, villager.action))
        } else if let Some(dolmen) = self.ordinary
            .dolmens()
            .iter()
            .find(|dolmen| dolmen.entity.active && dolmen.entity.index == source_slot)
        {
            Some((
                SourceRoute::Dolmen,
                dolmen.entity.class,
                dolmen.entity.action,
            ))
        } else if let Some(castle) = self.arena
            .castle_at(source_slot)
        {
            Some((
                SourceRoute::CastleRoot,
                castle.source_class,
                castle.action,
            ))
        } else if let Some(goat) = self.goats
            .goats()
            .iter()
            .find(|goat| goat.active && goat.entity_index == source_slot)
        {
            Some((SourceRoute::Goat, 5, goat.action))
        } else if let Some(nyphur) = self.arena.entities.get(usize::from(source_slot)).filter(|entity| {
            entity.active && entity.index == source_slot && entity.class == 3 && entity.model == 1
        }) {
            Some((SourceRoute::Nyphur, nyphur.class, nyphur.action))
        } else if let Some(body) = self.arena.entities.get(usize::from(source_slot))
            .filter(|row| creatures::morph::is_body(row)) {
            Some((SourceRoute::Imported, body.class, body.action))
        } else if let Some(row) = dynamic_row {
            self.arena
                .objects
                .live_arena_class_action(source_slot, row.kind)
                .map(|(class, action)| (SourceRoute::Dynamic(row), class, action))
        } else if let Some(entity) =
            self.arena
                .entities
                .get(usize::from(source_slot))
                .filter(|entity| {
                    entity.active
                        && (matches!(
                            (entity.class, entity.model, entity.action),
                            (10, 73, 80) | (10, 74, 81)
                        )
                            || matches!(
                            (entity.class, entity.action),
                            (2, 0 | 1 | 2 | 3 | 9 | 12 | 15 | 18 | 19 | 20 | 21)
                                | (
                                    5,
                                    24 | 25 | 26 | 27 | 28 | 29 | 31 | 72 | 73 | 74 | 75 | 76 | 77 | 79 | 80..=87 | 128..=133 | 135..=141 | 143 | 144..=149 | 151 | 160..=167 | 168..=173 | 175 | 176..=181 | 183..=189 | 191..=205 | 207..=213 | 215 | 216..=221 | 223 | 224..=229 | 231 | 232
                                )
                                | (9, 2 | 3 | 4 | 5 | 7 | 8 | 9 | 12 | 14 | 21 | 22 | 23 | 24 | 25 | 26 | 27 | 30 | 31)
                                | (10, 0..=7 | 9 | 10 | 11 | 13 | 14 | 15 | 16 | 18 | 19 | 22 | 23 | 25 | 26 | 27..=38 | 40 | 54 | 55 | 62 | 65 | 66 | 67 | 68..=74 | 77 | 78 | 79 | 85 | 87..=94 | 96 | 98)
                                | (11, 0..=44)
                                | (14, 0 | 6..=10)
                        ))
                })
        {
            Some((SourceRoute::Imported, entity.class, entity.action))
        } else {
            None
        };

        let Some((route, class, action)) = route_and_selector else {
            return None;
        };
        let key = update_key(class, action);
        let phase = self.phase(source_slot, route);
        if matches!(
            route,
            SourceRoute::Dynamic(ArenaCursorRow {
                kind: ArenaObjectKind::AuthoredClass5ArcherChild,
                ..
            })
        ) && class == crate::native_world::creatures::archer::mc2::ARCHER_CHILD_SOURCE_CLASS
            && action == crate::native_world::creatures::archer::mc2::ARCHER_ACTION_KILL
            || matches!(
                route,
                SourceRoute::Dynamic(ArenaCursorRow {
                    kind: ArenaObjectKind::ManaSphere,
                    ..
                })
            ) && class == 10
                && action == 205
        {
            return Some(ResolvedSourcePlan::InvalidSelectorHide { key, route, phase });
        }
        if (class == 10 && matches!(action, 82 | 84)) || (class == 5 && action == 38) {
            return Some(ResolvedSourcePlan::NoCallback { key, route, phase });
        }
        let Some(entry) = CAMPAIGN_BEHAVIOR_REGISTRY.entry(&key) else {
            return Some(ResolvedSourcePlan::Unknown {
                key,
                route,
                phase,
                message: format!(
                    "unregistered UpdateEntities selector {class}:{action} at source slot {source_slot}"
                ),
            });
        };
        Some(ResolvedSourcePlan::Callback(ResolvedSourceVisit {
            key,
            handler: entry.handler,
            route,
            phase,
            #[cfg(test)]
            player_resources: {
                let slot = self.local_player;
                self.arena.handle(slot).map(|handle| {
                    let player = &self.arena.entities[usize::from(slot)];
                    (handle, player.mana, player.mana_regen, player.max_mana)
                })
            },
        }))
    }

    pub(super) fn phase(&self, source_slot: u16, route: SourceRoute) -> Option<u8> {
        if route == SourceRoute::FireballHolder
            && let Some(row) = self
                .arena
                .entities
                .get(usize::from(source_slot))
                .filter(|row| fireball::is_source_holder(row))
        {
            return Some(row.phase);
        }
        if route == SourceRoute::ImportedSpellSource
            && self.morph_holder_is_raw(source_slot)
            && let Some(row) = self
                .arena
                .entities
                .get(usize::from(source_slot))
                .filter(|row| morph::is_morph_holder(row))
        {
            return Some(row.phase);
        }
        match route {
            SourceRoute::Player | SourceRoute::Nyphur | SourceRoute::ExitSwitch => self
                .arena
                .entities
                .get(usize::from(source_slot))
                .filter(|row| row.active && row.index == source_slot)
                .map(|row| row.phase),
            SourceRoute::SpeedPickup
            | SourceRoute::ImportedSpellSource
            | SourceRoute::CastleHolder => self
                .spells
                .pickup(source_slot)
                .filter(|row| row.active)
                .map(|row| row.phase)
                .or_else(|| {
                    self.arena
                        .entities
                        .get(usize::from(source_slot))
                        .filter(|row| row.active && row.index == source_slot)
                        .map(|row| row.phase)
                }),
            SourceRoute::PossessionHolder | SourceRoute::FireballHolder => {
                if self.is_rival_holder(source_slot) {
                    self.arena
                        .entities
                        .get(usize::from(source_slot))
                        .filter(|row| row.active && row.index == source_slot)
                        .map(|row| row.phase)
                } else {
                    self.spells
                        .pickup(source_slot)
                        .filter(|row| row.active)
                        .map(|row| row.phase)
                }
            }
            SourceRoute::BadStone => self
                .bad_stones
                .iter()
                .find(|row| row.entity.active && row.entity.index == source_slot)
                .map(|row| row.entity.phase),
            SourceRoute::House => self
                .ordinary
                .houses()
                .iter()
                .find(|row| row.active && row.entity_index == source_slot)
                .map(|row| row.phase),
            SourceRoute::Villager => self
                .ordinary
                .villagers()
                .iter()
                .find(|row| row.active && row.entity_index == source_slot)
                .map(|row| row.phase),
            SourceRoute::Dolmen => self
                .ordinary
                .dolmens()
                .iter()
                .find(|row| row.entity.active && row.entity.index == source_slot)
                .map(|row| row.entity.phase),
            SourceRoute::CastleRoot => self.arena.castle_at(source_slot).map(|row| row.phase),
            SourceRoute::Goat => self
                .goats
                .goats()
                .iter()
                .find(|row| row.active && row.entity_index == source_slot)
                .map(|row| row.phase),
            SourceRoute::Dynamic(cursor) => dynamic_phase::read(
                &self.arena.objects,
                source_slot,
                cursor.kind,
                dynamic_phase::Rows::Active,
            ),
            SourceRoute::Imported => self
                .arena
                .entities
                .get(usize::from(source_slot))
                .filter(|row| row.active && row.index == source_slot)
                .map(|row| row.phase),
        }
    }

    /// Read byte 0x3E from a retained tombstone after a callback disables its
    /// row. `UpdateEntities_57730` advances that same numeric row before the
    /// following pass reclaims it, so active-only selector resolution is too
    /// narrow for epilogue verification.
    pub(super) fn retained_phase(&self, source_slot: u16, route: SourceRoute) -> Option<u8> {
        match route {
            SourceRoute::SpeedPickup
            | SourceRoute::ImportedSpellSource
            | SourceRoute::CastleHolder => self
                .spells
                .pickup(source_slot)
                .map(|row| row.phase)
                .or_else(|| {
                    self.arena
                        .entities
                        .iter()
                        .find(|row| row.index == source_slot)
                        .map(|row| row.phase)
                }),
            SourceRoute::PossessionHolder | SourceRoute::FireballHolder => {
                if self.is_rival_holder(source_slot) {
                    self.arena
                        .entities
                        .iter()
                        .find(|row| row.index == source_slot)
                        .map(|row| row.phase)
                } else {
                    self.spells.pickup(source_slot).map(|row| row.phase)
                }
            }
            SourceRoute::BadStone => self
                .bad_stones
                .iter()
                .find(|row| row.entity.index == source_slot)
                .map(|row| row.entity.phase),
            SourceRoute::House => self
                .ordinary
                .houses()
                .iter()
                .find(|row| row.entity_index == source_slot)
                .map(|row| row.phase),
            SourceRoute::Villager => self
                .ordinary
                .villagers()
                .iter()
                .find(|row| row.entity_index == source_slot)
                .map(|row| row.phase),
            SourceRoute::Goat => self
                .goats
                .goats()
                .iter()
                .find(|row| row.entity_index == source_slot)
                .map(|row| row.phase),
            SourceRoute::Player | SourceRoute::Nyphur | SourceRoute::ExitSwitch => self
                .arena
                .entities
                .iter()
                .find(|row| row.index == source_slot)
                .map(|row| row.phase),
            SourceRoute::Dolmen => self
                .ordinary
                .dolmens()
                .iter()
                .find(|row| row.entity.index == source_slot)
                .map(|row| row.entity.phase),
            SourceRoute::CastleRoot => self
                .arena
                .objects
                .castle_entry(source_slot)
                .map(|row| row.phase),
            SourceRoute::Dynamic(cursor) => dynamic_phase::read(
                &self.arena.objects,
                source_slot,
                cursor.kind,
                dynamic_phase::Rows::Retained,
            ),
            SourceRoute::Imported => self
                .arena
                .entities
                .get(usize::from(source_slot))
                .filter(|row| row.index == source_slot)
                .map(|row| row.phase),
        }
    }

    pub(super) fn morph_holder_is_raw(&self, slot: u16) -> bool {
        self.spells.morph_holder_is_raw(slot)
    }
}

pub(super) fn accepts_handler(route: SourceRoute, handler: ExistingHandler) -> bool {
    match route {
        SourceRoute::SpeedPickup
        | SourceRoute::ImportedSpellSource
        | SourceRoute::PossessionHolder
        | SourceRoute::CastleHolder
        | SourceRoute::FireballHolder => handler == ExistingHandler::SpellHolderAndPickup,
        SourceRoute::BadStone => handler == ExistingHandler::BadStone,
        SourceRoute::House => handler == ExistingHandler::Class10Effects,
        SourceRoute::Villager => matches!(
            handler,
            ExistingHandler::BuilderFamily
                | ExistingHandler::VillagerFamily
                | ExistingHandler::BuilderVillagerPostBuild
                | ExistingHandler::TraderFamily
        ),
        SourceRoute::Dolmen => handler == ExistingHandler::Dolmen,
        SourceRoute::ExitSwitch => handler == ExistingHandler::SwitchProducers,
        SourceRoute::CastleRoot => handler == ExistingHandler::CastleRoot,
        SourceRoute::Goat => handler == ExistingHandler::GoatFamily,
        SourceRoute::Player => handler == ExistingHandler::PlayerFlight,
        SourceRoute::Nyphur => matches!(
            handler,
            ExistingHandler::NyphurPlayer | ExistingHandler::PlayerFlight
        ),
        SourceRoute::Imported => matches!(
            handler,
            ExistingHandler::BallisticScenery
                | ExistingHandler::StaticScenery
                | ExistingHandler::BadStone
                | ExistingHandler::CountdownSwitch
                | ExistingHandler::TerrainStripController
                | ExistingHandler::SwitchProducers
                | ExistingHandler::ObjectiveSwitch
                | ExistingHandler::TreeLifecycle
                | ExistingHandler::Stone
                | ExistingHandler::Model9Family
                | ExistingHandler::MultipartFamily
                | ExistingHandler::Class10Effects
                | ExistingHandler::Class14Events
                | ExistingHandler::CaveFeatures
                | ExistingHandler::CaveSpell
                | ExistingHandler::TerrainDisasters
                | ExistingHandler::Fields
                | ExistingHandler::Mushrooms
                | ExistingHandler::Creature22
                | ExistingHandler::Creature24
                | ExistingHandler::Wyvern
                | ExistingHandler::Creature17
                | ExistingHandler::Creature18
                | ExistingHandler::Creature21
                | ExistingHandler::Creature27
                | ExistingHandler::FinalBoss
                | ExistingHandler::Creature23
                | ExistingHandler::Creature26
                | ExistingHandler::Creature28
                | ExistingHandler::Cymmerian
                | ExistingHandler::Creature17Projectile
                | ExistingHandler::SummonArmyProjectile
                | ExistingHandler::Spider
                | ExistingHandler::SpiderWeb
                | ExistingHandler::MeteorProjectile
                | ExistingHandler::DisasterSpellProjectile
                | ExistingHandler::FieldSpellProjectile
                | ExistingHandler::DirectionalSpellProjectile
                | ExistingHandler::MagicMineProjectile
                | ExistingHandler::AllianceProjectile
                | ExistingHandler::LightningProjectile
                | ExistingHandler::MorphBody
                | ExistingHandler::FireflyFamily
        ),
        SourceRoute::Dynamic(row) => match row.kind {
            ArenaObjectKind::CastleProjectile
            | ArenaObjectKind::FireballProjectile
            | ArenaObjectKind::PossessionProjectile
            | ArenaObjectKind::AuthoredClass5ArcherChild => {
                handler == ExistingHandler::ProjectileFamily
            }
            ArenaObjectKind::PossessionEffect
            | ArenaObjectKind::CastleChild
            | ArenaObjectKind::CastleController
            | ArenaObjectKind::ManaSphere
            | ArenaObjectKind::DeathBurst
            | ArenaObjectKind::PlayerDeathMarker
            | ArenaObjectKind::AuthoredModel1
            | ArenaObjectKind::AuthoredModel45
            | ArenaObjectKind::AuthoredModel13
            | ArenaObjectKind::Model13SpawnedChild
            | ArenaObjectKind::AuthoredModel6
            | ArenaObjectKind::AuthoredModel17
            | ArenaObjectKind::Model17SpawnedChild
            | ArenaObjectKind::AuthoredModel22
            | ArenaObjectKind::AuthoredModel76
            | ArenaObjectKind::Model76TailSpawn
            | ArenaObjectKind::AuthoredModel59
            | ArenaObjectKind::Model59SmokeChild
            | ArenaObjectKind::AuthoredModel53
            | ArenaObjectKind::AuthoredModel5WaterSplash
            | ArenaObjectKind::BeyondSightPulseEffect
            | ArenaObjectKind::ManaAttraction => handler == ExistingHandler::Class10Effects,
            ArenaObjectKind::SpeedTrail => handler == ExistingHandler::Class10Effects,
            ArenaObjectKind::TerrainStripCloseTrigger => {
                handler == ExistingHandler::TerrainStripController
            }
            ArenaObjectKind::CastleRoot => handler == ExistingHandler::CastleRoot,
            ArenaObjectKind::CastleAuxiliary => handler == ExistingHandler::CastleAuxiliary,
            ArenaObjectKind::CastleDefender | ArenaObjectKind::ManaCarrier => {
                handler == ExistingHandler::ManaCarrier
            }
            ArenaObjectKind::SpellReplacement | ArenaObjectKind::SpellPickup => {
                handler == ExistingHandler::SpellHolderAndPickup
            }
            ArenaObjectKind::BeeCreature => handler == ExistingHandler::BeeFamily,
            ArenaObjectKind::Model6SpawnedChild => {
                handler == ExistingHandler::Model6ProjectileChild
            }
            ArenaObjectKind::AuthoredClass14 => handler == ExistingHandler::Class14Events,
            ArenaObjectKind::AuthoredDragonPart => {
                matches!(
                    handler,
                    ExistingHandler::DragonFamily | ExistingHandler::MultipartFamily
                )
            }
            ArenaObjectKind::AuthoredClass5
            | ArenaObjectKind::AuthoredClass5Model3Child
            | ArenaObjectKind::HouseResident => matches!(
                handler,
                ExistingHandler::DragonFamily
                    | ExistingHandler::MultipartFamily
                    | ExistingHandler::ArcherFamily
                    | ExistingHandler::Model9Family
                    | ExistingHandler::BuilderFamily
                    | ExistingHandler::VillagerFamily
                    | ExistingHandler::BuilderVillagerPostBuild
                    | ExistingHandler::TraderFamily
                    | ExistingHandler::FireflyFamily
            ),
            ArenaObjectKind::AuthoredSwitchProducer => {
                matches!(
                    handler,
                    ExistingHandler::SwitchProducers | ExistingHandler::CountdownSwitch
                )
            }
            ArenaObjectKind::AuthoredTree => handler == ExistingHandler::TreeLifecycle,
            ArenaObjectKind::AuthoredModel32 => handler == ExistingHandler::ObjectiveSwitch,
            ArenaObjectKind::Model22SpawnedChild | ArenaObjectKind::Model76Child => {
                false
            }
        },
    }
}
