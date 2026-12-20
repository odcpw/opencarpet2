//! Consumers for the complete Magic Mine field visit.
//!
//! The source action calls `sub_6DCA0` for each captured-spell request, feeds
//! the guidance yaw back into the mine before any fanout turn, awards family-23
//! experience before allocation, and creates an Impact/Ash row on expiry.
//! Shared scheduling and the mine's hide/reclaim tail remain with the caller.

use super::economy::fireball::FireballProjectileLaunchPayload;
use super::{
    EntitySnapshot, FireballProjectileOrigin, CampaignSpellState, ParticleParameter,
    SessionTerrain,
};
use crate::campaign::source_arena::SourceArena;
use crate::level_definition::EffectKind;
use crate::world::fields::magic_mine::{self as field, CapturedSpell, ProjectileRequest, Visit};
use crate::{Position, world::effects};

const MAGIC_MINE_EXPERIENCE_FAMILY: u8 = 23;
const UNCARGED_FAMILY: u16 = u16::MAX;

/// Resolve the source `life_0x1A` byte, including source-only modes for
/// spells whose Mine branch cannot discharge a product.
fn spell_life(family: u8, source_tier: u8) -> Option<u8> {
    use crate::spells::support::{ReboundMode, SupportSpellRule, TeleportMode};

    if source_tier >= 3 {
        return None;
    }
    let tier = usize::from(source_tier);
    match family {
        0 => Some(crate::level_definition::FIREBALL_PROPERTIES.tiers[tier].source_life),
        1 => Some(crate::level_definition::POSSESSION_PROPERTIES.tiers[tier].source_life),
        2 => Some([0, 1, 2][tier]),
        3 => Some(0),
        // The Mine reads the retail rows before the Day-only substitution.
        4 => super::creatures::morph::product(super::MapType::Night, source_tier),
        5 => Some(0),
        6 => crate::spell_activation::shield_tier_profile(source_tier).map(|row| row.life_mode),
        7 => Some(crate::level_definition::LIGHTNING_PROPERTIES.tiers[tier].product),
        8 => match crate::spell_activation::support_spell_rule(8, source_tier, 0)? {
            SupportSpellRule::Rebound(ReboundMode::Reflect) => Some(0),
            SupportSpellRule::Rebound(ReboundMode::DoubleDamage) => Some(1),
            _ => None,
        },
        9 => Some(crate::level_definition::METEOR_PROPERTIES.tiers[tier].impact_duration),
        10 => match crate::spell_activation::support_spell_rule(10, source_tier, 0)? {
            SupportSpellRule::Teleport(TeleportMode::Castle) => Some(0),
            SupportSpellRule::Teleport(TeleportMode::Return) => Some(1),
            SupportSpellRule::Teleport(TeleportMode::CycleCastles) => Some(2),
            _ => None,
        },
        11 => crate::spell_activation::invisible_tier_profile(source_tier)
            .map(|row| row.owner_visibility_mode),
        12 => Some(0),
        13 => Some(crate::level_definition::STEAL_MANA_TIERS[tier].product),
        14 => Some(crate::level_definition::DUEL_TIERS[tier].product),
        15..=18 => {
            let properties = match family {
                15 => crate::level_definition::TREMOR_PROPERTIES,
                16 => crate::level_definition::CRATER_PROPERTIES,
                17 => crate::level_definition::EARTHQUAKE_PROPERTIES,
                _ => crate::level_definition::VOLCANO_PROPERTIES,
            };
            Some(properties.tiers[tier].impact_parameter)
        }
        19 => super::summon_army::family_selector(
            source_tier as i8,
            super::MapType::Night,
            crate::level_definition::MC2_SOURCE_SUMMON_ARMY_PROPERTIES,
        ).ok(),
        20 => Some(crate::level_definition::GRAVITY_WELL_TIERS[tier].effect_parameter),
        21 => Some(crate::level_definition::WHIRLWIND_TIERS[tier].effect_parameter),
        22..=24 => {
            use crate::level_definition::late_spells::{
                ALLIANCE_PROPERTIES, FOOLS_MANA_PROPERTIES, MAGIC_MINE_PROPERTIES,
            };
            let properties = match family {
                22 => FOOLS_MANA_PROPERTIES,
                23 => MAGIC_MINE_PROPERTIES,
                _ => ALLIANCE_PROPERTIES,
            };
            Some(properties.tiers[tier].life)
        }
        25 => Some([0, 1, 2][tier]),
        _ => None,
    }
}

/// Resolve the captured source words through the installed spell rules.
/// `None` means only that the mine still has its 0xffff uncaptured sentinel;
/// a recorded but unsupported or malformed profile is an error.
pub(crate) fn captured_profile(
    mine: &EntitySnapshot,
    powers: &crate::level_definition::SpellPowers,
) -> Result<Option<CapturedSpell>, String> {
    if mine.class != 10 || mine.model != 78 {
        return Err("captured spell profile needs a class10/model78 Mine row".to_owned());
    }
    let family_word = mine
        .record
        .get(58..60)
        .ok_or("Magic Mine family source word is missing")?;
    let family_word = u16::from_le_bytes([family_word[0], family_word[1]]);
    if family_word == UNCARGED_FAMILY {
        return Ok(None);
    }
    let family = u8::try_from(family_word)
        .ok()
        .filter(|family| *family < 26)
        .ok_or("Magic Mine captured family is outside SPELLS.DAT")?;
    let tier_word = mine
        .record
        .get(56..58)
        .ok_or("Magic Mine tier source word is missing")?;
    let tier_word = u16::from_le_bytes([tier_word[0], tier_word[1]]);
    let tier = u8::try_from(tier_word)
        .ok()
        .filter(|tier| *tier < 3)
        .ok_or("Magic Mine captured tier is outside SPELLS.DAT")?;

    let set_spell = crate::spell_activation::spell_tier_profile(family, tier)
        .ok_or_else(|| format!("no typed SetSpell profile for family {family}, tier {tier}"))?;
    let life = spell_life(family, tier)
        .ok_or_else(|| format!("no source life for family {family}, tier {tier}"))?;

    let damage = crate::campaign::mc2_spell_catalog::mc2_spell_kind_for_family(family)
        .and_then(|kind| powers.get(kind, tier))
        .unwrap_or(set_spell.subspell_index);
    Ok(Some(CapturedSpell {
        family,
        tier,
        damage,
        // SetSpell retains exactly the bit tested by sub_3A8B0 when it maps
        // fontType to the Mine's 1-or-6 charge state.
        font_type: u8::from(set_spell.byte_0x3b == 0),
        life,
    }))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SourceProduct {
    Fireball { terminal_model: u8 },
    LightningRay,
    LightningStormShot,
    Guided { family: u8 },
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ConsumeOutcome {
    /// True when a real projectile guidance yaw exhausted the mine's charge.
    pub charge_finished: bool,
    /// Live class-9 products in source allocation order. The scheduler can
    /// admit each into the remainder of the current ascending pass.
    pub projectiles: Vec<u16>,
    /// A real model-0/model-5 expiry effect, if the source allocator succeeded.
    pub expiry_effect: Option<u16>,
    /// The field visit already disabled drawing; the common scheduler owns
    /// following-boundary reclaim.
    pub hidden: bool,
}

fn source_product(
    request: ProjectileRequest,
    captured: Option<CapturedSpell>,
) -> Result<Option<SourceProduct>, String> {
    let Some(captured) =
        captured.filter(|spell| spell.family == request.family && spell.tier == request.tier)
    else {
        return Err("Magic Mine projectile request has no matching captured spell".to_owned());
    };
    if captured.damage != request.damage {
        return Err("Magic Mine projectile request changed captured spell damage".to_owned());
    }

    let product = match request.family {
        0 => SourceProduct::Fireball {
            terminal_model: if captured.life < 2 { 0 } else { 76 },
        },
        7 if captured.life == 0 => SourceProduct::LightningRay,
        7 if captured.life <= 2 => SourceProduct::LightningStormShot,
        7 => return Ok(None),
        // These branches of sub_6DCA0 unconditionally reach LABEL_60 without
        // invoking a type-9 source constructor. Preserve their real null.
        1..=6 | 8 | 10..=12 | 14 | 19 | 22..=24 => return Ok(None),
        9 | 13 | 15..=18 | 20 | 21 | 25 => SourceProduct::Guided {
            family: request.family,
        },
        family => return Err(format!("Magic Mine family {family} is outside SPELLS.DAT")),
    };
    Ok(Some(product))
}

fn source_selector(product: SourceProduct) -> (u8, u8) {
    match product {
        SourceProduct::Fireball { terminal_model } => (10, terminal_model),
        SourceProduct::LightningRay => (10, 23),
        SourceProduct::LightningStormShot => (9, 9),
        SourceProduct::Guided { family } => (
            10,
            match family {
                9 => 17,
                13 => 25,
                15 => 71,
                16 => 11,
                17 => 15,
                18 => 9,
                20 => 67,
                21 => 22,
                25 => 89,
                _ => unreachable!("source_product validates the finite guided families"),
            },
        ),
    }
}

fn source_sound(product: SourceProduct) -> u16 {
    match product {
        SourceProduct::Fireball { .. } | SourceProduct::LightningStormShot => 9,
        SourceProduct::LightningRay => 23,
        SourceProduct::Guided { .. } => 15,
    }
}

fn launch_position(mine: &EntitySnapshot, altitude_offset: i16) -> Position {
    Position {
        z: mine.position.z.wrapping_add(altitude_offset),
        ..mine.position
    }
}

fn source_angles(arena: &SourceArena, origin: Position, target: u16) -> Result<(i16, i16), String> {
    let target = arena
        .entities
        .get(usize::from(target))
        .ok_or("Mine guidance target address is outside the source arena")?;
    // sub655C0 temporarily raises the current target by array_yaw, after
    // NewEvent. The projectile's own launch height is added only afterwards.
    let position =
        super::guided_projectile::centre(target.position, target.model, target.array_yaw());
    Ok(crate::combat::projectile::projectile_guidance_angles(
        origin, position,
    ))
}

fn construct_request(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    mine_slot: u16,
    request: ProjectileRequest,
    captured: Option<CapturedSpell>,
) -> Result<Option<(u16, i16)>, String> {
    let Some(product) = source_product(request, captured)? else {
        return Ok(None);
    };
    let mine = arena
        .entities
        .get(usize::from(mine_slot))
        .filter(|mine| {
            mine.index == mine_slot
                && mine.class == 10
                && mine.model == 78
                && mine.record.get(74).is_some_and(|phase| *phase == 5)
        })
        .cloned()
        .ok_or("Magic Mine projectile request is outside phase five")?;
    if mine.word_32() != request.owner_slot || mine.source_word_96() != request.target_slot {
        return Err("Magic Mine projectile request no longer matches its source links".to_owned());
    }
    let target = arena
        .entities
        .get(usize::from(request.target_slot))
        .filter(|target| target.index == request.target_slot)
        .ok_or("Magic Mine target address is outside the source arena")?;
    if target.class != 3 || target.model > 1 {
        return Err("Magic Mine target no longer matches its class-3 selector".to_owned());
    }
    let (terminal_class, terminal_model) = source_selector(product);

    match product {
        SourceProduct::Fireball { .. } => {
            // The ordinary family-0 initializer is the same typed Fireball
            // carrier used by the player spell; the direct target link keeps
            // this mine shot on the source's already-selected target.
            let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
                return Ok(None);
            };
            let payload = FireballProjectileLaunchPayload {
                origin: FireballProjectileOrigin::PlayerSpell,
                position: mine.position,
                yaw: 0,
                pitch: 0,
                axis_position: request.target_position,
                source_id_entity_index: request.owner_slot,
                holder_entity_index: 0,
                // 6DCA0 does not copy the captured Fireball's damage word;
                // SummonFireball leaves NewEvent's default100 intact.
                source_subspell_index: 100,
                source_mana: 50,
                source_dword_0x10: 0,
                target_source_entity_index: request.target_slot,
                target_class: u8::MAX,
                target_model: u8::MAX,
            };
            let Some(projectile_slot) = arena
                .objects
                .initialize_fireball_projectile(slot, payload, 0)
            else {
                return Ok(None);
            };
            if terminal_model == 76 {
                arena
                    .objects
                    .apply_fireball_tier_constructor(projectile_slot, 2);
            }
            crate::world::effects::sync_position(
                arena,
                terrain,
                projectile_slot,
                mine.position,
                true,
                false,
            )?;
            crate::world::effects::lighting::admit_source(
                arena,
                terrain,
                projectile_slot,
                mine.position,
                crate::world::effects::lighting::SourceLight::Fireball,
            );
            arena.objects.prepare_sound(
                request.owner_slot,
                request.owner_slot,
                -1,
                source_sound(product),
            );
            let (source_yaw, pitch) = source_angles(arena, mine.position, request.target_slot)?;
            let yaw = source_yaw.wrapping_add(request.yaw_offset) & 2047;
            let position = launch_position(&mine, request.altitude_offset);
            let projectile = arena
                .objects
                .fireball_projectiles
                .iter_mut()
                .find(|projectile| {
                    projectile.active && projectile.source_entity_index == projectile_slot
                })
                .ok_or("family-0 constructor returned without a live Fireball carrier")?;
            projectile.owner_entity_index = request.owner_slot;
            projectile.source_subspell_index = 100;
            projectile.target_source_entity_index = request.target_slot;
            projectile.target_class = u8::MAX;
            projectile.target_model = u8::MAX;
            projectile.position = position;
            projectile.yaw = yaw;
            projectile.roll = source_yaw;
            projectile.pitch = pitch;
            projectile.fov = pitch;
            Ok(Some((projectile_slot, source_yaw)))
        }
        SourceProduct::LightningRay | SourceProduct::LightningStormShot => {
            use super::lightning::{self, Product};
            let lightning_product = match product {
                SourceProduct::LightningRay => Product::Ray,
                SourceProduct::LightningStormShot => Product::StormShot,
                SourceProduct::Fireball { .. } | SourceProduct::Guided { .. } => {
                    return Err("Fireball reached the Lightning constructor".to_owned());
                }
            };
            let Some(projectile_slot) =
                lightning::construct(arena, terrain, particles, lightning_product, mine.position)?
            else {
                return Ok(None);
            };
            arena.objects.prepare_sound(
                request.owner_slot,
                request.owner_slot,
                -1,
                source_sound(product),
            );
            let origin = arena.entities[usize::from(projectile_slot)].position;
            let (source_yaw, pitch) = source_angles(arena, origin, request.target_slot)?;
            let yaw = source_yaw.wrapping_add(request.yaw_offset) & 2047;
            let position = launch_position(&mine, request.altitude_offset);
            let projectile = arena
                .entities
                .get_mut(usize::from(projectile_slot))
                .filter(|projectile| projectile.index == projectile_slot && projectile.active)
                .ok_or("Lightning constructor returned without a live source row")?;
            let expected_model = match product {
                SourceProduct::LightningRay => 9,
                SourceProduct::LightningStormShot => 12,
                SourceProduct::Fireball { .. } | SourceProduct::Guided { .. } => {
                    return Err("Fireball reached the Lightning constructor".to_owned());
                }
            };
            if (projectile.class, projectile.model) != (9, expected_model) {
                return Err("Lightning constructor returned the wrong family product".to_owned());
            }
            projectile
                .record
                .get_mut(71..73)
                .ok_or("Lightning product source selector fields are missing")?
                .copy_from_slice(&[terminal_class, terminal_model]);
            projectile.set_subspell_index(request.damage);
            projectile.source_id = request.owner_slot;
            projectile
                .record
                .get_mut(30..32)
                .ok_or("Lightning product owner link fields are missing")?
                .copy_from_slice(&request.owner_slot.to_le_bytes());
            projectile.set_source_word_96(request.target_slot);
            projectile.set_position(position);
            projectile.set_source_roll(source_yaw);
            projectile.set_fov(pitch);
            projectile.set_yaw(yaw);
            projectile.set_pitch(pitch);
            let completion_yaw = projectile.source_roll();
            let entity_rng = projectile.entity_rng;
            arena.objects.source_rng.insert(projectile_slot, entity_rng);
            crate::world::effects::sync_position(
                arena,
                terrain,
                projectile_slot,
                position,
                true,
                false,
            )?;
            Ok(Some((projectile_slot, completion_yaw)))
        }
        SourceProduct::Guided { family } => {
            let captured = captured.ok_or("guided Mine request lost its captured profile")?;
            let slot = if family == 9 {
                super::meteor::construct(
                    arena,
                    terrain,
                    particles,
                    mine.position,
                    Some(mine_slot),
                    0,
                    captured.tier,
                )?
            } else {
                let definition = match family {
                    13 => super::directional_spells::STEAL_MANA_SOURCE_CONSTRUCTOR,
                    15 => super::disaster_spells::tremor::SOURCE_CONSTRUCTOR,
                    16 => super::disaster_spells::crater::SOURCE_CONSTRUCTOR,
                    17 => super::disaster_spells::earthquake::SOURCE_CONSTRUCTOR,
                    18 => super::disaster_spells::volcano::SOURCE_CONSTRUCTOR,
                    20 | 21 => super::field_spells::source_constructor(family)?,
                    25 => super::cave_spells::SOURCE_CONSTRUCTOR,
                    _ => return Err("invalid guided Mine constructor family".into()),
                };
                super::guided_projectile::construct(
                    arena,
                    terrain,
                    particles,
                    mine.position,
                    Some(mine_slot),
                    0,
                    definition,
                )?
            };
            let Some(slot) = slot else {
                return Ok(None);
            };
            // sub_6DCA0 deliberately leaves Steal Mana's NewEvent payload and
            // life byte alone. Whirlwind/Cave In divide only when life != 0.
            let row = &mut arena.entities[usize::from(slot)];
            row.record[71..73].copy_from_slice(&[terminal_class, terminal_model]);
            if family != 13 {
                let damage = if matches!(family, 21 | 25) && captured.life != 0 {
                    request.damage / u16::from(captured.life)
                } else {
                    request.damage
                };
                row.set_subspell_index(damage);
                row.set_source_byte_46(captured.life);
            }
            // Source sound is attached to the owner argument, before the
            // model78 caller supplies ownership, aim and height.
            arena.objects.prepare_sound(
                request.owner_slot,
                request.owner_slot,
                -1,
                source_sound(product),
            );
            let origin = arena.entities[usize::from(slot)].position;
            let (source_yaw, pitch) = source_angles(arena, origin, request.target_slot)?;
            let yaw = source_yaw.wrapping_add(request.yaw_offset) & 2047;
            let position = launch_position(&mine, request.altitude_offset);
            let row = &mut arena.entities[usize::from(slot)];
            row.source_id = request.owner_slot;
            row.record[30..32].copy_from_slice(&request.owner_slot.to_le_bytes());
            row.set_source_word_96(request.target_slot);
            row.set_source_roll(source_yaw);
            row.set_fov(pitch);
            row.set_yaw(yaw);
            row.set_pitch(pitch);
            row.set_position(position);
            crate::world::effects::sync_position(arena, terrain, slot, position, true, false)?;
            Ok(Some((slot, source_yaw)))
        }
    }
}

fn award_source_experience(
    shared: &mut CampaignSpellState,
    players: &mut [super::PlayerSnapshot],
    fire: Option<&mut crate::SpellFireContext>,
    arena: &SourceArena,
    experience: Option<(u16, u8, u8)>,
) -> Result<(), String> {
    let Some((owner_slot, family, amount)) = experience else {
        return Ok(());
    };
    if family != MAGIC_MINE_EXPERIENCE_FAMILY {
        return Err("Magic Mine Visit requested experience for a non-source family".to_owned());
    }
    let is_player = arena
        .entities
        .get(usize::from(owner_slot))
        .is_some_and(|owner| owner.index == owner_slot && owner.class == 3 && owner.model == 0)
        && shared
            .players()
            .iter()
            .any(|player| player.entity_index == owner_slot);
    if is_player {
        shared.award_spell_experience(owner_slot, family, i32::from(amount));
        super::simulation::publish_family_spell_progression(shared, players, fire, owner_slot, family);
    }
    Ok(())
}

fn allocate_expiry_effect(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    mana_drop: Option<field::ManaDrop>,
) -> Result<Option<u16>, String> {
    let Some(drop) = mana_drop else {
        return Ok(None);
    };
    let kind = match drop.model {
        0 => EffectKind::Impact,
        5 => EffectKind::Ash,
        model => return Err(format!("Magic Mine expiry requested source model {model}")),
    };
    effects::allocate(
        arena,
        terrain,
        sim_definition::adapter::mc2_effect_definition(kind),
        drop.position,
        particles,
    )
}

/// Consume one complete model78 visit after `magic_mine_spell::step_field`.
/// Requests stay in source order; each successful constructor contributes its
/// live guidance roll, while a real null leaves the mine's charge untouched.
pub(crate) fn consume_visit(
    shared: &mut CampaignSpellState,
    players: &mut [super::PlayerSnapshot],
    fire: Option<&mut crate::SpellFireContext>,
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    mine_slot: u16,
    captured: Option<CapturedSpell>,
    visit: &Visit,
) -> Result<ConsumeOutcome, String> {
    award_source_experience(shared, players, fire, arena, visit.spell_experience)?;

    let mut charge_finished = visit.charge_finished;
    let mut projectiles = Vec::with_capacity(visit.projectiles.len());
    if !visit.projectiles.is_empty() {
        let mut exhausted = false;
        for request in visit.projectiles.iter().copied() {
            let spawned =
                construct_request(arena, terrain, particles, mine_slot, request, captured)?;
            if let Some((slot, yaw)) = spawned {
                projectiles.push(slot);
                // Source sub_3A8B0 writes the mine's yaw from the base
                // guidance result before applying a fanout-only shot offset.
                exhausted |=
                    super::magic_mine_spell::complete_field_projectile(arena, mine_slot, yaw)?;
            }
        }
        charge_finished |=
            super::magic_mine_spell::finish_field_projectile_burst(arena, mine_slot, exhausted)?;
    } else if visit.spell_experience.is_some() {
        return Err(
            "Magic Mine firing visit awarded experience without a target request".to_owned(),
        );
    }

    let expiry_effect = allocate_expiry_effect(arena, terrain, particles, visit.mana_drop)?;
    Ok(ConsumeOutcome {
        charge_finished,
        projectiles,
        expiry_effect,
        hidden: visit.hide,
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "magic_mine_discharge/retail_tests.rs"]
mod retail_tests;
