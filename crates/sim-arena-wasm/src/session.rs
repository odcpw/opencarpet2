//! Drives the public simulation and policy APIs one tick at a time.

use sim_ai_policy::{
    AiBotController, AiPersonality, AiSkillTier, SquadOrder, from_carpetai_bytes,
    quantize_obs_f32_to_i8,
};
use sim_env::action::AXIS_BINS;
use sim_env::arena::MAX_WIZARDS;
use sim_env::{
    ACTION_HEADS, ACTION_LOGITS, ArenaConfig, Biome, FactoredAction, Mode, OBS_DIM,
    ScriptedTeacher, SkirmishArena,
};
use sim_input::PlayerCommand;

/// Solo console command. Argument 1 is the desired on/off state.
pub const SET_GOD_MODE: i8 = 41;

/// One simulation and its submitted human controls and AI controllers.
pub struct ArenaSession {
    arena: SkirmishArena,
    humans: u8,
    wingmen: u8,
    tier: Option<AiSkillTier>,
    human_actions: [FactoredAction; MAX_WIZARDS],
    bots: [Option<(AiPersonality, AiBotController)>; MAX_WIZARDS],
    order: SquadOrder,
    rng: u64,
}

impl ArenaSession {
    /// Build a match from the browser's slot counts and difficulty IDs.
    /// Returns `None` for an unknown ID or a configuration the simulation rejects.
    #[must_use]
    pub fn new(
        seed: u64,
        mode_coop: u32,
        human_count: u32,
        wingman_count: u32,
        rival_count: u32,
        biome: u32,
        ai_tier: u32,
    ) -> Option<Self> {
        if !(1..=4).contains(&human_count) || rival_count > 4 {
            return None;
        }
        let humans = u8::try_from(human_count).ok()?;
        let (mode, wingmen) = match mode_coop {
            0 => (Mode::Pvp, 0),
            1 => {
                if wingman_count > 3 {
                    return None;
                }
                let wingmen = u8::try_from(wingman_count).ok()?;
                (
                    Mode::Coop {
                        allies: humans + wingmen,
                    },
                    wingmen,
                )
            }
            _ => return None,
        };
        let allies = humans + wingmen;
        let rivals = u8::try_from(rival_count).ok()?;
        let biome = match biome {
            0 => Biome::Day,
            1 => Biome::Night,
            2 => Biome::FireNight,
            3 => Biome::Cave,
            _ => return None,
        };
        let tier = match ai_tier {
            0 => None,
            1 => Some(AiSkillTier::Apprentice),
            2 => Some(AiSkillTier::Sorcerer),
            3 => Some(AiSkillTier::Archmage),
            _ => return None,
        };
        let arena = SkirmishArena::new(
            ArenaConfig {
                wizard_slots: allies + rivals,
                biome,
                mode,
                frame_skip: 1,
                ..ArenaConfig::default()
            },
            seed,
        )
        .ok()?;
        Some(Self {
            arena,
            humans,
            wingmen,
            tier,
            human_actions: [FactoredAction::default(); MAX_WIZARDS],
            bots: std::array::from_fn(|_| None),
            order: SquadOrder::None,
            rng: seed,
        })
    }

    #[must_use]
    pub fn arena(&self) -> &SkirmishArena {
        &self.arena
    }

    pub fn start_voyage(&mut self, island: u8, planes: &mut [u8]) -> bool {
        self.arena.start_voyage(island, planes)
    }

    pub fn set_custom_terrain(&mut self, heights: &[u8], hazards: &[u8]) -> bool {
        self.arena.set_custom_terrain(heights, hazards).is_ok()
    }

    /// Install a validated checkpoint on every AI slot of the requested role.
    /// Returns false for an invalid ID or checkpoint.
    pub fn load_policy(&mut self, personality: u32, bytes: &[u8]) -> bool {
        let personality = match personality {
            0 => AiPersonality::AggressiveDuelist,
            1 => AiPersonality::CastleRusher,
            2 => AiPersonality::CoopWingman,
            _ => return false,
        };
        let Ok((_, policy)) = from_carpetai_bytes(bytes) else {
            return false;
        };
        if let Some(tier) = self.tier {
            let humans = usize::from(self.humans);
            let allies = humans + usize::from(self.wingmen);
            let wingman = personality == AiPersonality::CoopWingman;
            let slots = if wingman {
                humans..allies
            } else {
                allies..self.arena.wizard_slots()
            };
            for slot in slots {
                if !wingman {
                    let preferred = if (slot - allies).is_multiple_of(2) {
                        AiPersonality::AggressiveDuelist
                    } else {
                        AiPersonality::CastleRusher
                    };
                    if personality != preferred
                        && self.bots[slot]
                            .as_ref()
                            .is_some_and(|(loaded, _)| *loaded == preferred)
                    {
                        continue;
                    }
                }
                let mut bot = AiBotController::new(policy.clone(), tier);
                if wingman {
                    bot.set_squad_order(self.order);
                }
                self.bots[slot] = Some((personality, bot));
            }
        }
        true
    }

    /// Store the latest command for a human slot. Returns false for other slots.
    pub fn set_human_cmd(&mut self, slot: u32, command: PlayerCommand) -> bool {
        if slot >= u32::from(self.humans) {
            return false;
        }
        if command.opcode == SET_GOD_MODE {
            if self.humans != 1 || !(0..=1).contains(&command.argument_1) {
                return false;
            }
            self.arena.set_god_mode(0, command.argument_1 == 1);
        }
        self.human_actions[slot as usize] = factored_action(command);
        true
    }

    /// Update the simulation and all loaded wingman controllers.
    /// Returns false for an unknown order or non-finite coordinates.
    pub fn set_smart_ping(&mut self, order: u32, x: f32, y: f32) -> bool {
        let order = match order {
            0 => SquadOrder::None,
            1 => SquadOrder::Escort,
            2 => SquadOrder::GatherMana,
            3 => SquadOrder::AttackTarget,
            4 => SquadOrder::DefendCastle,
            _ => return false,
        };
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let position = (order != SquadOrder::None).then(|| (ping_tile(x), ping_tile(y)));
        self.arena.set_smart_ping(order, position);
        self.order = order;
        let humans = usize::from(self.humans);
        let allies = humans + usize::from(self.wingmen);
        for (_, bot) in self.bots[humans..allies].iter_mut().flatten() {
            bot.set_squad_order(order);
        }
        true
    }

    /// Advance one simulation tick and return the low 32 bits of the arena digest.
    ///
    /// # Panics
    /// Panics if the simulation rejects a configured slot or an entire action head is masked.
    pub fn step(&mut self) -> u32 {
        if !self.arena.is_done() {
            let mut commands = [PlayerCommand::default(); MAX_WIZARDS];
            let mut obs = [0.0; OBS_DIM];
            let commands = &mut commands[..self.arena.wizard_slots()];
            for (slot, command) in commands.iter_mut().enumerate() {
                let mask = self.arena.action_mask_for(slot).expect("configured slot");
                *command = if slot < usize::from(self.humans) {
                    masked_command(self.human_actions[slot], mask)
                } else if let Some((_, bot)) = &mut self.bots[slot] {
                    self.arena
                        .write_observation_for(slot, &mut obs)
                        .expect("configured slot and observation size");
                    let words = std::array::from_fn(|_| {
                        self.rng = self
                            .rng
                            .wrapping_mul(6_364_136_223_846_793_005)
                            .wrapping_add(1);
                        (self.rng >> 32) as u32
                    });
                    // Keep the controller's smoothed axes between policy decisions.
                    bot.step(&quantize_obs_f32_to_i8(&obs), &mask.map(|v| v != 0), words)
                        .expect("each arena action head has a legal choice")
                } else {
                    let action = ScriptedTeacher
                        .action(&self.arena, slot)
                        .expect("configured slot");
                    masked_command(action, mask)
                };
            }
            self.arena
                .step_commands(commands)
                .expect("one command per configured slot");
        }
        self.digest()
    }

    pub(crate) fn digest(&self) -> u32 {
        let [a, b, c, d, ..] = self.arena.state_digest().to_le_bytes();
        u32::from_le_bytes([a, b, c, d])
    }
}

#[allow(clippy::cast_possible_truncation)] // The wrapped coordinate fits in one tile byte.
fn ping_tile(value: f32) -> i32 {
    value.rem_euclid(256.0).floor() as i32 % 256
}

fn factored_action(command: PlayerCommand) -> FactoredAction {
    let flags = command.flags.cast_unsigned();
    let spell_op = match command.opcode {
        40 if (0..26).contains(&command.argument_1) => command.argument_1.cast_unsigned() + 1,
        _ if flags & 0x40 != 0 => 27,
        _ => 0,
    };
    FactoredAction {
        longitudinal: match flags & 0x03 {
            1 => 1,
            2 => 2,
            _ => 0,
        },
        lateral: match flags & 0x0c {
            4 => 1,
            8 => 2,
            _ => 0,
        },
        roll_bin: axis_bin(command.roll),
        pitch_bin: axis_bin(command.pitch),
        cast_left: (flags >> 4) & 1,
        cast_right: (flags >> 5) & 1,
        spell_op,
    }
}

fn axis_bin(value: i8) -> u8 {
    let (index, _) = (0_u8..)
        .zip(AXIS_BINS)
        .min_by_key(|&(_, axis)| (axis.abs_diff(value), axis.unsigned_abs()))
        .expect("nonempty axis bins");
    index
}

fn masked_command(action: FactoredAction, mask: [u8; ACTION_LOGITS]) -> PlayerCommand {
    let mut heads = action.to_bytes();
    let mut offset = 0;
    for (head, size) in heads.iter_mut().zip(ACTION_HEADS) {
        if mask[offset + usize::from(*head)] == 0 {
            *head = 0;
        }
        offset += size;
    }
    FactoredAction::from_bytes(heads).to_player_command()
}
