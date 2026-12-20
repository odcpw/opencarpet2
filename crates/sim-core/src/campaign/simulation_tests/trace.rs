//! Test-only source callback traces and receipts.

use super::ResolvedSourcePlan;
use crate::Position;
use crate::campaign::schedule::ScheduleReceipt;
use crate::campaign::source_arena::{SourceArena, SourceEntityHandle};
use crate::native_world::{
    EntitySnapshot, FireballProjectileOrigin, area_damage, creatures, guided_projectile, meteor,
    source_target,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Model9ConversionOutcome {
    AllocationFailed,
    MapInsertionFailed,
    PlacementBlocked,
    Published { child: SourceEntityHandle },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Model9ConversionReceipt {
    pub(crate) producer: SourceEntityHandle,
    pub(crate) prey: SourceEntityHandle,
    pub(crate) outcome: Model9ConversionOutcome,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Model9CallbackState {
    pub(crate) action: u8,
    pub(crate) life: i32,
    pub(crate) mailbox: (i32, u16),
    pub(crate) killer: u16,
}

impl Model9CallbackState {
    pub(super) fn capture(row: &EntitySnapshot) -> Self {
        Self {
            action: row.action,
            life: row.life,
            mailbox: (row.source_upkeep_payload(), row.source_upkeep_word_62()),
            killer: row.word_24(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Model9CallbackReceipt {
    pub(crate) source: SourceEntityHandle,
    pub(crate) entry: Model9CallbackState,
    pub(crate) exit: Model9CallbackState,
    pub(crate) exit_handle: Option<SourceEntityHandle>,
    pub(crate) entry_damage_trace_cursor: usize,
    pub(crate) exit_damage_trace_cursor: usize,
    pub(crate) new_effects:
        std::result::Result<Vec<(SourceEntityHandle, source_target::View)>, String>,
}

pub(super) fn model9_callback_new_effects(
    arena: &SourceArena,
    context: source_target::Context<'_>,
    generations_before: &[u32],
) -> std::result::Result<Vec<(SourceEntityHandle, source_target::View)>, String> {
    let mut effects = Vec::new();
    for (slot, before) in generations_before.iter().enumerate().skip(1) {
        let slot = u16::try_from(slot).expect("source arena slot fits u16");
        let generation = arena.slot_generation(slot);
        if generation == *before || arena.free_source_slots().contains(&slot) {
            continue;
        }
        // Hidden replacements remain current until the owning reclaim; do
        // not filter active/drawing state or assume the producer survived.
        if let Some(current) = source_target::read(arena, context, slot)?
            && current.class == 10
            && matches!(current.model, 0 | 73)
        {
            effects.push((
                SourceEntityHandle {
                    source_slot: slot,
                    generation,
                },
                current,
            ));
        }
    }
    Ok(effects)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ArcherChildDamageReceipt {
    pub(crate) child: SourceEntityHandle,
    pub(crate) parent: Option<SourceEntityHandle>,
    pub(crate) target: SourceEntityHandle,
    pub(crate) payload: u16,
    pub(crate) attacker: u16,
    pub(crate) mailbox_before: (i32, u16),
    pub(crate) mailbox_after: (i32, u16),
    pub(crate) player_life_before: i32,
    pub(crate) player_life_after: i32,
    pub(crate) event_cursor: usize,
}

#[derive(Clone, Copy)]
pub(super) struct ArcherChildDamageSource {
    pub(super) child: SourceEntityHandle,
    pub(super) parent: Option<SourceEntityHandle>,
}

pub(super) struct ArcherChildDamageTrace(pub(super) Option<ArcherChildDamageSource>);

impl Drop for ArcherChildDamageTrace {
    fn drop(&mut self) {
        CURRENT_ARCHER_CHILD_DAMAGE_SOURCE.with(|source| source.set(self.0));
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ActorContactDamageReceipt {
    pub(crate) producer: SourceEntityHandle,
    pub(crate) current_producer: Option<SourceEntityHandle>,
    pub(crate) target: SourceEntityHandle,
    pub(crate) payload: i32,
    pub(crate) attacker: u16,
    pub(crate) mailbox_before: (i32, u16),
    pub(crate) mailbox_after: (i32, u16),
    pub(crate) player_life_before: i32,
    pub(crate) player_life_after: i32,
    pub(crate) event_cursor: usize,
    pub(crate) writer_sequence: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireflyFireballLaunchReceipt {
    pub(crate) producer: SourceEntityHandle,
    pub(crate) target: Option<SourceEntityHandle>,
    pub(crate) projectile: SourceEntityHandle,
    pub(crate) owner: u16,
    pub(crate) payload: i32,
    pub(crate) selector: (u8, u8),
    pub(crate) bound_target: u16,
    pub(crate) origin: FireballProjectileOrigin,
}

#[derive(Default, Debug)]
pub(crate) struct FireflyAttackTrace {
    pub(crate) contacts: Vec<ActorContactDamageReceipt>,
    pub(crate) launches: Vec<FireflyFireballLaunchReceipt>,
}

#[derive(Clone, Debug)]
pub(crate) struct Creature17CallbackReceipt {
    pub(crate) source: SourceEntityHandle,
    pub(crate) before: creatures::creature_17::Creature17State,
    pub(crate) entry_writer: Option<area_damage::PlayerMailboxWrite>,
    pub(crate) after: Option<creatures::creature_17::Creature17State>,
    pub(crate) melee: Option<(SourceEntityHandle, i32, u16)>,
    pub(crate) projectile: Option<(SourceEntityHandle, EntitySnapshot)>,
}

#[derive(Clone, Debug)]
pub(crate) struct Creature17ImpactReceipt {
    pub(crate) projectile: SourceEntityHandle,
    pub(crate) impact: SourceEntityHandle,
    pub(crate) packet: EntitySnapshot,
}

#[derive(Clone, Debug)]
pub(crate) struct MeteorLaunchReceipt {
    pub(crate) holder: SourceEntityHandle,
    pub(crate) caster: SourceEntityHandle,
    pub(crate) projectile: SourceEntityHandle,
    pub(crate) packet: EntitySnapshot,
}

#[derive(Clone, Debug)]
pub(crate) struct SourceSpellLaunchReceipt {
    pub(crate) holder: SourceEntityHandle,
    pub(crate) caster: SourceEntityHandle,
    pub(crate) projectile: SourceEntityHandle,
    pub(crate) holder_before: EntitySnapshot,
    pub(crate) caster_before: EntitySnapshot,
    pub(crate) caster_after: EntitySnapshot,
    pub(crate) input: meteor::CastInput,
    pub(crate) packet: EntitySnapshot,
}

#[derive(Clone, Debug)]
pub(crate) struct SourceSpellImpactReceipt {
    pub(crate) projectile: SourceEntityHandle,
    pub(crate) impact: SourceEntityHandle,
    pub(crate) collision_target: Option<SourceEntityHandle>,
    pub(crate) packet: EntitySnapshot,
}

#[derive(Clone, Debug)]
pub(crate) struct MorphPaymentReceipt {
    pub(crate) holder: SourceEntityHandle,
    pub(crate) parent: SourceEntityHandle,
    pub(crate) body: Option<SourceEntityHandle>,
    pub(crate) cost: i32,
    pub(crate) before_mana: i32,
    pub(crate) before_regen: i32,
    pub(crate) after_regen: i32,
    pub(crate) committed: std::result::Result<Option<(i32, i32)>, String>,
}

#[derive(Clone, Debug)]
pub(crate) struct MorphFollowerReceipt {
    pub(crate) body: SourceEntityHandle,
    pub(crate) parent: Option<SourceEntityHandle>,
    pub(crate) parent_packet: Option<EntitySnapshot>,
    pub(crate) body_after: EntitySnapshot,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct MeteorImpactBirthReceipt {
    pub(crate) projectile: SourceEntityHandle,
    pub(crate) impact: SourceEntityHandle,
    pub(crate) collision_target: Option<SourceEntityHandle>,
    pub(crate) state: crate::native_world::AuthoredModel17Source,
}

#[derive(Clone, Debug)]
pub(crate) struct MeteorAcquisitionReceipt {
    pub(crate) projectile: SourceEntityHandle,
    pub(crate) packet: EntitySnapshot,
    pub(crate) valid_heads: bool,
    pub(crate) frozen28: Vec<u16>,
    pub(crate) passed28: Vec<u16>,
    pub(crate) current28: Vec<u16>,
    pub(crate) candidates: Vec<(
        u16,
        std::result::Result<guided_projectile::AcquisitionCandidateObservation, String>,
    )>,
    pub(crate) ordinary_free: usize,
    pub(crate) list_epoch: u32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Creature17SlowingReceipt {
    pub(crate) source: SourceEntityHandle,
    pub(crate) target: SourceEntityHandle,
    pub(crate) before: (u8, i8, i16),
    pub(crate) after: (u8, i8, i16),
    pub(crate) palette: Option<crate::world::fields::PaletteRequest>,
    pub(crate) source_hidden: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Creature17FlightReceipt {
    pub(crate) target: SourceEntityHandle,
    pub(crate) before: crate::FlightState,
    pub(crate) after: crate::FlightState,
    pub(crate) evidence: crate::StepEvidence,
    pub(crate) tether: crate::TetherContext,
    pub(crate) palette_submode: u8,
}

#[derive(Default, Debug)]
pub(crate) struct Creature17Trace {
    pub(crate) contacts: Vec<ActorContactDamageReceipt>,
    pub(crate) callbacks: Vec<Creature17CallbackReceipt>,
    pub(crate) impacts: Vec<Creature17ImpactReceipt>,
    pub(crate) meteor_launches: Vec<MeteorLaunchReceipt>,
    pub(crate) meteor_impacts: Vec<MeteorImpactBirthReceipt>,
    pub(crate) meteor_acquisitions: Vec<MeteorAcquisitionReceipt>,
    pub(crate) spell_launches: Vec<SourceSpellLaunchReceipt>,
    pub(crate) spell_impacts: Vec<SourceSpellImpactReceipt>,
    pub(crate) morph_payments: Vec<MorphPaymentReceipt>,
    pub(crate) morph_followers: Vec<MorphFollowerReceipt>,
    pub(crate) meteor_children: Vec<(SourceEntityHandle, SourceEntityHandle, EntitySnapshot)>,
    pub(crate) slowing: Vec<Creature17SlowingReceipt>,
    pub(crate) flight: Vec<Creature17FlightReceipt>,
    /// Actual web impact, player and prepared sound journal sequence.
    pub(crate) web_first_hit_sounds: Vec<(SourceEntityHandle, SourceEntityHandle, u64)>,
    pub(crate) boss_sound_calls: Vec<BossSoundBoundaryReceipt>,
    pub(crate) dolmen_terrain_watch: Option<SourceEntityHandle>,
    pub(crate) dolmen_terrain: Vec<DolmenTerrainBoundaryReceipt>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct DolmenTerrainBoundaryReceipt {
    pub(crate) ring: SourceEntityHandle,
    pub(crate) dolmen: SourceEntityHandle,
    pub(crate) position: Position,
    pub(crate) ground_before: i16,
    pub(crate) ground_after: i16,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BossSoundBoundaryReceipt {
    pub(crate) caller: Option<SourceEntityHandle>,
    pub(crate) site: creatures::creature_10::mc2::SoundSite,
    pub(crate) emitter: u16,
    pub(crate) sample: u16,
    pub(crate) source: Option<(SourceEntityHandle, Position, u16, u32)>,
    pub(crate) listener: Option<(SourceEntityHandle, Position, i16)>,
    pub(crate) rng_before: u32,
    pub(crate) rng_after: u32,
    pub(crate) journal_sequence: u64,
    /// Call-time local body, shared A4 and core A4 music countdowns.
    pub(crate) player_music: (i16, Option<i16>, Option<i16>),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TransportAudioBoundaryReceipt {
    pub(crate) source: SourceEntityHandle,
    pub(crate) target: Option<SourceEntityHandle>,
    pub(crate) sound_id: u16,
    pub(crate) source_position: Position,
    pub(crate) source_id: u16,
    pub(crate) source_flags: u32,
    pub(crate) source_action: u8,
    pub(crate) listener: SourceEntityHandle,
    pub(crate) listener_position: Position,
    pub(crate) listener_yaw: i16,
    pub(crate) journal_sequence: u64,
}

pub(super) struct ActorContactTrace(pub(super) Option<SourceEntityHandle>);

impl Drop for ActorContactTrace {
    fn drop(&mut self) {
        CURRENT_ACTOR_CONTACT_SOURCE.with(|source| source.set(self.0));
    }
}

std::thread_local! {
    pub(super) static CF10_PRODUCTION_SCHEDULE_RECEIPTS:
        std::cell::RefCell<Vec<ScheduleReceipt<ResolvedSourcePlan>>> =
        const { std::cell::RefCell::new(Vec::new()) };
    pub(super) static MODEL9_CONVERSION_RECEIPTS:
        std::cell::RefCell<Vec<Model9ConversionReceipt>> =
        const { std::cell::RefCell::new(Vec::new()) };
    pub(super) static MODEL9_CALLBACK_TRACE:
        std::cell::RefCell<Option<(SourceEntityHandle, Vec<Model9CallbackReceipt>)>> =
        const { std::cell::RefCell::new(None) };
    pub(super) static ARCHER_CHILD_DAMAGE_RECEIPTS:
        std::cell::RefCell<Vec<ArcherChildDamageReceipt>> =
        const { std::cell::RefCell::new(Vec::new()) };
    pub(super) static CURRENT_ARCHER_CHILD_DAMAGE_SOURCE:
        std::cell::Cell<Option<ArcherChildDamageSource>> =
        const { std::cell::Cell::new(None) };
    pub(super) static FIREFLY_ATTACK_TRACE:
        std::cell::RefCell<Option<FireflyAttackTrace>> =
        const { std::cell::RefCell::new(None) };
    pub(super) static CURRENT_ACTOR_CONTACT_SOURCE:
        std::cell::Cell<Option<SourceEntityHandle>> =
        const { std::cell::Cell::new(None) };
    pub(super) static CREATURE17_TRACE: std::cell::RefCell<Option<Creature17Trace>> =
        const { std::cell::RefCell::new(None) };
    pub(super) static TRANSPORT_AUDIO_TRACE:
        std::cell::RefCell<Option<Vec<TransportAudioBoundaryReceipt>>> =
        const { std::cell::RefCell::new(None) };
}
