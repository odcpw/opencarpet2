//! Multi-discrete policy heads and their `PlayerCommand` representation.

use sim_input::PlayerCommand;

pub const ACTION_HEADS: [usize; 7] = [3, 3, 9, 9, 2, 2, 28];
pub const ACTION_LOGITS: usize = {
    let mut total = 0;
    let mut index = 0;
    while index < ACTION_HEADS.len() {
        total += ACTION_HEADS[index];
        index += 1;
    }
    total
};
pub const AXIS_BINS: [i8; 9] = [-128, -96, -64, -32, 0, 32, 64, 96, 127];
pub const SPELL_COUNT: usize = 26;
const _: () = assert!(ACTION_LOGITS == 56);

pub(crate) const LEFT_ON: usize = 25;
pub(crate) const RIGHT_ON: usize = 27;
pub(crate) const SPELL_OFFSET: usize = 28;
const EQUIP_LEFT: i8 = 40;
pub(crate) const STOP_OP: u8 = 27;

/// Seven bytes in policy-head order. Translational controls coast/accelerate/
/// decelerate and neutral/left/right. Spell op 0 keeps the current loadout,
/// 1–26 equips the corresponding spell row on the left, and 27 casts the selected spell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FactoredAction {
    pub longitudinal: u8,
    pub lateral: u8,
    pub roll_bin: u8,
    pub pitch_bin: u8,
    pub cast_left: u8,
    pub cast_right: u8,
    pub spell_op: u8,
}

impl Default for FactoredAction {
    fn default() -> Self {
        Self {
            longitudinal: 0,
            lateral: 0,
            roll_bin: 4,
            pitch_bin: 4,
            cast_left: 0,
            cast_right: 0,
            spell_op: 0,
        }
    }
}

impl FactoredAction {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 7]) -> Self {
        let [
            longitudinal,
            lateral,
            roll_bin,
            pitch_bin,
            cast_left,
            cast_right,
            spell_op,
        ] = bytes;
        Self {
            longitudinal,
            lateral,
            roll_bin,
            pitch_bin,
            cast_left,
            cast_right,
            spell_op,
        }
    }

    #[must_use]
    pub const fn to_bytes(self) -> [u8; 7] {
        [
            self.longitudinal,
            self.lateral,
            self.roll_bin,
            self.pitch_bin,
            self.cast_left,
            self.cast_right,
            self.spell_op,
        ]
    }

    #[must_use]
    pub fn is_valid(self) -> bool {
        self.to_bytes()
            .into_iter()
            .zip(ACTION_HEADS)
            .all(|(index, size)| usize::from(index) < size)
    }

    /// Encode the same movement, cast and equip flags used by authored flight.
    /// Out-of-range values fall back to neutral controls. Arena entry points
    /// validate actions and apply the current wizard's mask before encoding.
    #[must_use]
    pub fn to_player_command(&self) -> PlayerCommand {
        let (opcode, argument_1) = match self.spell_op {
            1..=26 => (EQUIP_LEFT, (self.spell_op - 1).cast_signed()),
            _ => (0, 0),
        };
        let longitudinal = [0_u8, 1, 2]
            .get(usize::from(self.longitudinal))
            .copied()
            .unwrap_or(0);
        let lateral = [0_u8, 4, 8]
            .get(usize::from(self.lateral))
            .copied()
            .unwrap_or(0);
        PlayerCommand {
            opcode,
            argument_1,
            roll: AXIS_BINS
                .get(usize::from(self.roll_bin))
                .copied()
                .unwrap_or(0),
            pitch: AXIS_BINS
                .get(usize::from(self.pitch_bin))
                .copied()
                .unwrap_or(0),
            flags: (longitudinal
                | lateral
                | (u8::from(self.cast_left == 1) << 4)
                | (u8::from(self.cast_right == 1) << 5)
                | (u8::from(self.spell_op == STOP_OP) << 6))
                .cast_signed(),
            ..PlayerCommand::default()
        }
    }

    pub(crate) fn masked_command(mut self, mask: &[u8; ACTION_LOGITS]) -> PlayerCommand {
        self.cast_left &= mask[LEFT_ON];
        self.cast_right &= mask[RIGHT_ON];
        if mask[SPELL_OFFSET + usize::from(self.spell_op)] == 0 {
            self.spell_op = 0;
        }
        self.to_player_command()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_commands_match_every_head_combination() {
        for a in 0..3 {
            for b in 0..3 {
                for c in 0..9 {
                    for d in 0..9 {
                        for e in 0..2 {
                            for f in 0..2 {
                                for g in 0..28 {
                                    let bytes = [a, b, c, d, e, f, g];
                                    let gym = FactoredAction::from_bytes(bytes).to_player_command();
                                    let policy =
                                        sim_ai_policy::action_to_command(bytes.map(usize::from))
                                            .unwrap();
                                    assert_eq!(gym.to_bytes(), policy.to_bytes());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn axes_heads_and_command_bytes_are_stable() {
        assert_eq!(ACTION_HEADS.iter().sum::<usize>(), ACTION_LOGITS);
        for (bin, axis) in (0_u8..9).zip(AXIS_BINS) {
            let action = FactoredAction::from_bytes([1, 2, bin, 8 - bin, 1, 1, 26]);
            assert!(action.is_valid());
            assert_eq!(
                action.to_player_command().to_bytes(),
                [
                    40,
                    25,
                    0,
                    axis.cast_unsigned(),
                    AXIS_BINS[usize::from(8 - bin)].cast_unsigned(),
                    0x39,
                    0,
                    0,
                    0,
                    0
                ]
            );
        }
        assert_eq!(
            FactoredAction::default().to_player_command(),
            PlayerCommand::default()
        );
        assert!(!FactoredAction::from_bytes([0, 0, 9, 0, 0, 0, 0]).is_valid());
    }
}
