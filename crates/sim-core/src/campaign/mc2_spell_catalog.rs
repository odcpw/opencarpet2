//! Original class-15 spell selectors shared by import, pickup and player observation.

use crate::level_definition::SpellKind;

// Physical spell family, semantic identity and accepted active reset actions.
// The row order also preserves the original public observation order.
pub(super) const MC2_SPELL_BINDINGS: [(u8, SpellKind, &[u8]); 26] = [
    (0, SpellKind::Fireball, &[1, 2]),
    (1, SpellKind::Possession, &[4, 5]),
    (2, SpellKind::Castle, &[]),
    (3, SpellKind::Speed, &[10]),
    (4, SpellKind::Morph, &[13, 14]),
    (6, SpellKind::Shield, &[19]),
    (11, SpellKind::Invisibility, &[34]),
    (12, SpellKind::BeyondSight, &[37]),
    (13, SpellKind::StealMana, &[40, 41]),
    (14, SpellKind::Duel, &[43, 44]),
    (5, SpellKind::Heal, &[16]),
    (8, SpellKind::Rebound, &[25]),
    (7, SpellKind::Lightning, &[22, 23]),
    (9, SpellKind::Meteor, &[28, 29]),
    (10, SpellKind::Teleport, &[31]),
    (25, SpellKind::CaveIn, &[76, 77]),
    (15, SpellKind::Tremor, &[46, 47]),
    (16, SpellKind::Crater, &[49, 50]),
    (17, SpellKind::Earthquake, &[52, 53]),
    (18, SpellKind::Volcano, &[55, 56]),
    (19, SpellKind::SummonArmy, &[58, 59]),
    (20, SpellKind::GravityWell, &[61, 62]),
    (21, SpellKind::Whirlwind, &[64, 65]),
    (22, SpellKind::FoolsMana, &[67, 68]),
    (23, SpellKind::MagicMine, &[70, 71]),
    (24, SpellKind::Alliance, &[73, 74]),
];

pub(super) fn mc2_spell_family(kind: SpellKind) -> Option<u8> {
    MC2_SPELL_BINDINGS
        .iter()
        .find_map(|&(family, candidate, _)| (candidate == kind).then_some(family))
}

pub(crate) const fn mc2_spell_kind_for_family(family: u8) -> Option<SpellKind> {
    let mut index = 0;
    while index < MC2_SPELL_BINDINGS.len() {
        let (candidate, kind, _) = MC2_SPELL_BINDINGS[index];
        if candidate == family {
            return Some(kind);
        }
        index += 1;
    }
    None
}

pub(super) fn mc2_spell_reset_kind(model: u16, action: u8) -> Option<SpellKind> {
    MC2_SPELL_BINDINGS
        .iter()
        .find_map(|&(family, kind, actions)| {
            (u16::from(family) == model && actions.contains(&action)).then_some(kind)
        })
}
