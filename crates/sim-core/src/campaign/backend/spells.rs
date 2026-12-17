//! MC2 holder relations and source activation gates projected as semantic
//! actions. Clients consume this single binding rather than source selectors.

use crate::{
    SOURCE_SPELL_INDEX_MAP,
    level_definition::SpellKind,
    native_world::{EntitySnapshot, CampaignSpellState},
    spell_activation::{SpellActivationHolder, SpellCasterState, activate_spell},
};
use sim_definition::SemanticId;
use sim_session::{RuntimeActorId, SpellAvailability, SpellHand, SpellMarkHand, SpellObservation};

use crate::campaign::mc2_spell_catalog::MC2_SPELL_BINDINGS;
pub(in crate::campaign::backend) use crate::campaign::mc2_spell_catalog::{
    mc2_spell_family, mc2_spell_kind_for_family,
};

pub(super) fn semantic_spell_kind(id: &SemanticId) -> Option<SpellKind> {
    SpellKind::from_semantic_id(id)
}

pub(super) fn acquired_holder(
    shared: &CampaignSpellState,
    family: u8,
) -> Option<&EntitySnapshot> {
    let player = shared.local_player();
    let index = *player.enabled_spell_holders.get(usize::from(family))?;
    if index == 0 {
        return None;
    }
    shared
        .pickups()
        .iter()
        .chain(shared.holders())
        .chain(shared.dynamic_pickups())
        .find(|holder| holder.index == index)
        .filter(|holder| {
            holder.active
                && holder.class == 15
                && holder.model == family
                && holder.source_spell_parent_entity_index() == player.entity_index
        })
}

/// A source-owned holder is usable as an observed semantic binding only while
/// its current arena incarnation also passes the backend's physical checks.
/// This does not test mana, activation state, or later emission prerequisites.
pub(super) fn current_holder<'a>(
    shared: &'a CampaignSpellState,
    family: u8,
    holder_actor: impl Fn(&EntitySnapshot) -> Option<RuntimeActorId>,
) -> Option<(&'a EntitySnapshot, RuntimeActorId)> {
    let holder = acquired_holder(shared, family)?;
    Some((holder, holder_actor(holder)?))
}

/// Source HandleMouseButtons_18F80's held-button continuation predicate.
pub(super) fn held_input_continues(holder: &EntitySnapshot) -> bool {
    holder.byte_3b != 1 && holder.active_value > 0
}

pub(super) fn observe(
    shared: &CampaignSpellState,
    holder_actor: impl Fn(&EntitySnapshot) -> Option<RuntimeActorId>,
    emission_availability: impl Fn(&EntitySnapshot) -> SpellAvailability,
    menu_help: impl Fn(u8) -> Option<sim_session::SpellMenuHelp>,
) -> Vec<SpellObservation> {
    let player = shared.local_player();
    let entity = shared.player_entity();
    let selected = SOURCE_SPELL_INDEX_MAP
        .get(usize::from(player.selected_spell_ui_index))
        .copied();
    MC2_SPELL_BINDINGS
        .iter()
        .map(|&(family, kind, _)| {
            let current = current_holder(shared, family, &holder_actor);
            let actor = current.map(|(_, actor)| actor);
            let holder = current.map(|(holder, _)| holder);
            let acquired = holder.is_some();
            let hand = match (
                acquired && player.left_spell_slot_raw == i16::from(family),
                acquired && player.right_spell_slot_raw == i16::from(family),
            ) {
                (true, true) => SpellHand::Both,
                (true, false) => SpellHand::Left,
                (false, true) => SpellHand::Right,
                (false, false) => SpellHand::None,
            };
            let availability = holder.map_or_else(
                || {
                    if player.enabled_spell_holders[usize::from(family)] == 0 {
                        SpellAvailability::NotAcquired
                    } else {
                        SpellAvailability::InvalidHolder
                    }
                },
                |holder| {
                    let mut caster = SpellCasterState {
                        entity_index: player.entity_index,
                        model: entity.model,
                        mana: shared.player_mana(),
                        control_flags: entity.control_flags,
                        ..SpellCasterState::default()
                    };
                    let mut activation = SpellActivationHolder {
                        entity_index: holder.index,
                        model: holder.model,
                        level_gate: holder.level_gate,
                        active_value: holder.active_value,
                        activation_value: holder.activation_value,
                        mana_cost: holder.mana_cost,
                        action_marker: holder.action_marker,
                    };
                    // The exact primitive is side-effectful (including active-spell
                    // cancellation and hints). Only disposable scalar copies and a
                    // private event sink are supplied: reads never tick or consume RNG.
                    if activate_spell(
                        &mut caster,
                        Some(&mut activation),
                        256,
                        false,
                        &mut Vec::new(),
                    ) {
                        emission_availability(holder)
                    } else {
                        // A second scalar probe separates a mana refusal from a
                        // source active/timer gate, preserving that gate's precedence.
                        caster.mana = i32::MAX;
                        activation.active_value = holder.active_value;
                        if activate_spell(
                            &mut caster,
                            Some(&mut activation),
                            256,
                            false,
                            &mut Vec::new(),
                        ) {
                            SpellAvailability::InsufficientMana
                        } else {
                            SpellAvailability::Active
                        }
                    }
                },
            );
            SpellObservation {
                id: kind.semantic_id(),
                display_name: kind.display_name().to_owned(),
                acquired,
                holder_actor: actor,
                marked_hand: match player.spell_hand_eligibility[usize::from(family)] {
                    1 => SpellMarkHand::Left,
                    2 => SpellMarkHand::Right,
                    _ => SpellMarkHand::None,
                },
                selected: acquired && selected == Some(family),
                tier: holder.map_or(0, |holder| holder.level_gate),
                unlocked_tier: player.spell_unlocked_levels[usize::from(family)].clamp(0, 2)
                    as u8,
                menu_slot: SOURCE_SPELL_INDEX_MAP
                    .iter()
                    .position(|&mapped_family| mapped_family == family)
                    .expect("bound spell has a menu slot") as u8,
                menu_artwork: Some(sim_session::SpellMenuArtwork {
                    grid_icon: 97 + u16::from(family),
                    tier_icons: std::array::from_fn(|tier| {
                        179 + 3 * u16::from(family) + tier as u16
                    }),
                }),
                menu_help: menu_help(family),
                mana_cost: holder.map_or(0, |holder| holder.mana_cost),
                published_tier_powers: shared.published_spell_powers().tiers(kind),
                hand,
                availability,
            }
        })
        .collect()
}

/// Family-specific prerequisites after the shared scalar activation gate.
/// Read the current source actor and its own Castle without advancing either.
pub(super) fn emission_availability(
    holder: &EntitySnapshot,
    parent: Option<&EntitySnapshot>,
    castle_mana: Option<i32>,
) -> SpellAvailability {
    // A holder can accept a button press and still fail on its first
    // scheduled pulse. Use its live castle requirement, including after a
    // tier change. Castle construction itself only needs personal mana.
    if holder.model == 2 || (holder.mana_regen == 0 && !matches!(holder.model, 9 | 12)) {
        return SpellAvailability::Ready;
    }
    let Some(parent) = parent.filter(|parent| {
        parent.index == holder.source_spell_parent_entity_index()
            && parent.index != 0
            && parent.active
            && parent.class == 3
    }) else {
        return SpellAvailability::InvalidCaster;
    };
    if holder.model != 9 {
        use crate::spell_activation::{SpellPulseAdmission, spell_pulse_admission};
        return match spell_pulse_admission(
            parent.mana,
            parent.life,
            holder.max_mana,
            holder.mana_regen,
            true,
            castle_mana,
        ) {
            SpellPulseAdmission::Allowed => SpellAvailability::Ready,
            SpellPulseAdmission::ParentUnavailable => SpellAvailability::InvalidCaster,
            SpellPulseAdmission::InsufficientCasterMana
            | SpellPulseAdmission::InsufficientCastleMana => SpellAvailability::InsufficientMana,
        };
    }
    use crate::native_world::{MeteorAdmission, meteor_admission};
    match meteor_admission(
        holder,
        parent,
        castle_mana,
        holder.activation_value.cast_signed(),
    ) {
        MeteorAdmission::Allowed => SpellAvailability::Ready,
        MeteorAdmission::ParentUnavailable => SpellAvailability::InvalidCaster,
        MeteorAdmission::InsufficientCasterMana | MeteorAdmission::InsufficientCastleMana => {
            SpellAvailability::InsufficientMana
        }
    }
}

pub(super) fn assigned_player_command(
    shared: &CampaignSpellState,
    assignment: &sim_session::SpellAssignment,
    mut command: crate::PlayerCommand,
) -> Result<crate::PlayerCommand, String> {
    let kind = semantic_spell_kind(&assignment.spell_id)
        .ok_or_else(|| format!("unknown spell {}", assignment.spell_id.as_str()))?;
    let family = mc2_spell_family(kind).ok_or_else(|| "unbound spell family".to_owned())?;
    if acquired_holder(shared, family).is_none() {
        return Err(format!(
            "spell {} has not been acquired",
            assignment.spell_id.as_str()
        ));
    }
    let unlocked =
        shared.local_player().spell_unlocked_levels[usize::from(family)].clamp(0, 2) as u8;
    if assignment.tier > unlocked {
        return Err(format!(
            "spell tier {} is locked (maximum {})",
            assignment.tier, unlocked
        ));
    }
    command.opcode = match assignment.hand {
        sim_session::SpellAssignmentHand::Left => 31,
        sim_session::SpellAssignmentHand::Right => 32,
    };
    command.argument_1 = SOURCE_SPELL_INDEX_MAP
        .iter()
        .position(|&candidate| candidate == family)
        .ok_or_else(|| "spell has no source menu binding".to_owned())?
        as i8;
    command.argument_2 = assignment.tier as i8;
    Ok(command)
}

#[cfg(test)]
mod tests;
