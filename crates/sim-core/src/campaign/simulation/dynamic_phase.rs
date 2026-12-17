//! Location of the common source phase byte for each MC2 dynamic carrier.

use crate::native_world::{ArenaObjectKind as Kind, WorldObjectState};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Rows {
    Active,
    Retained,
}

// Each carrier selects its storage once. The caller supplies the row lookup
// so reads can filter by liveness while the epilogue can mutate a tombstone.
macro_rules! locate_phase {
    ($kind:expr, $row:ident, $castle:expr, $sidecar:expr) => {
        match $kind {
            Kind::CastleProjectile
            | Kind::ManaCarrier
            | Kind::Model6SpawnedChild
            | Kind::BeyondSightPulseEffect
            | Kind::ManaAttraction => $sidecar,
            Kind::FireballProjectile => $row!(fireball_projectiles, phase),
            Kind::PossessionProjectile => $row!(possession_projectiles, phase),
            Kind::PossessionEffect => $row!(possession_effects, phase),
            Kind::CastleRoot => $castle,
            Kind::CastleChild | Kind::CastleDefender | Kind::CastleController => {
                $row!(castle_children, source_byte_3e)
            }
            Kind::CastleAuxiliary => $row!(castle_defenders, source_byte_3e),
            Kind::ManaSphere => $row!(spheres, phase),
            Kind::DeathBurst => $row!(death_bursts, source_byte_3e),
            Kind::PlayerDeathMarker => $row!(player_death_markers, dispatch_phase),
            Kind::SpellReplacement => $row!(spell_replacements, phase),
            Kind::SpellPickup => $row!(spell_pickups, phase),
            Kind::SpeedTrail => $row!(speed_trails, phase),
            Kind::TerrainStripCloseTrigger => $row!(terrain_strip_close_triggers, source_byte_3e),
            Kind::AuthoredModel1 => $row!(authored_model1, phase),
            Kind::AuthoredModel45 => $row!(authored_model45, source_byte_3e),
            Kind::AuthoredModel13 => $row!(authored_model13, phase),
            Kind::BeeCreature => $row!(bee_creatures, phase),
            Kind::Model13SpawnedChild => $row!(model13_spawned_children, phase),
            Kind::AuthoredModel6 => $row!(authored_model6, phase),
            Kind::AuthoredModel17 => $row!(authored_model17, phase),
            Kind::Model17SpawnedChild => $row!(model17_spawned_children, phase),
            Kind::AuthoredModel22 => $row!(fields.authored_model22, phase),
            Kind::Model22SpawnedChild => $row!(fields.model22_spawned_children, phase),
            Kind::AuthoredModel76 => $row!(authored_model76, phase),
            Kind::Model76Child => $row!(model76_children, phase),
            Kind::Model76TailSpawn => $row!(model76_tail_spawns, phase),
            Kind::AuthoredClass14 => $row!(authored_class14, phase),
            Kind::AuthoredClass5 => $row!(authored_class5, source_byte_3e),
            Kind::AuthoredDragonPart => $row!(authored_dragon_parts, source_byte_3e),
            Kind::AuthoredClass5ArcherChild => {
                $row!(authored_class5_archer_children, source_byte_3e)
            }
            Kind::AuthoredClass5Model3Child => {
                $row!(authored_class5_model3_children, source_byte_3e)
            }
            Kind::HouseResident => $row!(house_residents, phase),
            Kind::AuthoredSwitchProducer => $row!(authored_switch_producers, phase),
            Kind::AuthoredTree => $row!(authored_trees, phase),
            Kind::AuthoredModel32 => $row!(authored_model32, source_byte_3e),
            Kind::AuthoredModel59 => $row!(authored_model59, phase),
            Kind::Model59SmokeChild => $row!(model59_smoke_children, phase),
            Kind::AuthoredModel53 => $row!(authored_model53, phase),
            Kind::AuthoredModel5WaterSplash => $row!(authored_model5_water_splashes, phase),
        }
    };
}

pub(super) fn read(economy: &WorldObjectState, slot: u16, kind: Kind, rows: Rows) -> Option<u8> {
    macro_rules! row {
        ($($table:ident).+, $field:ident) => {
            economy.$($table).+.iter()
                .find(|row| (rows == Rows::Retained || row.active) && row.source_entity_index == slot)
                .map(|row| row.$field)
        };
    }
    locate_phase!(
        kind,
        row,
        economy
            .castle_entry(slot)
            .filter(|castle| rows == Rows::Retained || castle.active)
            .map(|castle| castle.phase),
        economy.source_phase_sidecar(slot)
    )
}

pub(super) enum PhaseMut<'a> {
    Row(Option<&'a mut u8>),
    Sidecar,
}

pub(super) fn retained_mut(
    economy: &mut WorldObjectState,
    slot: u16,
    kind: Kind,
) -> PhaseMut<'_> {
    macro_rules! row {
        ($($table:ident).+, $field:ident) => {
            PhaseMut::Row(economy.$($table).+.iter_mut()
                .find(|row| row.source_entity_index == slot)
                .map(|row| &mut row.$field))
        };
    }
    locate_phase!(
        kind,
        row,
        PhaseMut::Row(
            economy
                .castle_entry_mut(slot)
                .map(|castle| &mut castle.phase)
        ),
        PhaseMut::Sidecar
    )
}
