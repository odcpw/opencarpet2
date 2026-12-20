//! Fixed-step authored input adapter. One accepted command advances one turn.
//! Existing quantized axes are retained exactly, as in the MC2 adapter. The
//! optional pre-quantization sample is an assistance observation rather than a
//! second movement input. elapsed_centiseconds is not authored gameplay time.
use crate::PlayerCommand;
use sim_session::{GameCommand, LateralControl, LongitudinalControl};

pub(super) const RECOVER_OPCODE: i8 = 41;

impl super::AuthoredMission {
    pub fn player_command(&self, command: &GameCommand) -> Result<PlayerCommand, String> {
        let mut packet = movement_command(command)?;
        self.loadout.encode(command, &mut packet)?;
        Ok(packet)
    }
}

/// Translate movement-only commands for callers without a bound mission.
pub fn semantic_player_command(command: &GameCommand) -> Result<PlayerCommand, String> {
    if command.select_spell.is_some()
        || command.assign_spell.is_some()
        || command.mark_spell.is_some()
        || command.cycle_marked_spell.is_some()
    {
        return Err("spell-menu commands require a bound mission".into());
    }
    movement_command(command)
}

fn movement_command(command: &GameCommand) -> Result<PlayerCommand, String> {
    if command.abandon_action.is_some()
        || command.surrender_player
        || command.remove_castle_stage
    {
        return Err("authored semantic action is not yet supported".into());
    }
    let mut flags = match command.longitudinal {
        LongitudinalControl::Coast => 0,
        LongitudinalControl::Accelerate => 1,
        LongitudinalControl::Decelerate => 2,
    };
    flags |= match command.lateral {
        LateralControl::Neutral => 0,
        LateralControl::Negative => 4,
        LateralControl::Positive => 8,
    };
    flags |= u8::from(command.cast_left) * 0x10
        | u8::from(command.cast_right) * 0x20
        | u8::from(command.cast_selected) * 0x40;
    Ok(PlayerCommand {
        opcode: if command.recover_player {
            RECOVER_OPCODE
        } else if command.recenter || command.full_stop {
            0x27
        } else {
            0
        },
        argument_1: i8::from(command.full_stop),
        roll: command.roll_axis,
        pitch: command.pitch_axis,
        flags: flags.cast_signed(),
        argument_6: command.look_yaw.cast_unsigned(),
        argument_8: command.look_pitch.cast_unsigned(),
        ..PlayerCommand::default()
    })
}
