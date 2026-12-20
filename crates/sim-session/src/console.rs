//! Shared playtest command vocabulary for interactive clients.

use serde::{Deserialize, Serialize};
use sim_definition::level_definition::CreatureKind;

pub const VISUAL_PRESETS: &[&str] = &[
    "classic",
    "indexed",
    "upscaled",
    "repainted",
    "voxel",
    "tribute",
    "modern",
];
pub const COMMANDS: &[&str] = &[
    "boot",
    "clear",
    "fps",
    "give all",
    "give mana",
    "give spells",
    "god",
    "god off",
    "god on",
    "help",
    "map",
    "spawn",
    "timescale",
    "tp",
    "unlock_all",
    "visual",
    "win",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum DebugCommand {
    God { enabled: Option<bool> },
    GiveAll,
    GiveSpells,
    GiveMana { amount: Option<i32> },
    Win,
    Spawn { kind: CreatureKind, count: u8 },
    SpawnMana { count: u8 },
    SpawnCastle,
    Teleport { x: u16, y: u16, z: Option<i16> },
    UnlockAll,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConsoleCommand {
    Debug(DebugCommand),
    Map(String),
    Visual(&'static str),
    Timescale(f64),
    Boot,
    Clear,
    Fps,
    Help,
}

pub fn parse_command(input: &str) -> Result<ConsoleCommand, &'static str> {
    use ConsoleCommand::*;
    let input = input.to_ascii_lowercase();
    let words: Vec<_> = input.split_whitespace().collect();
    let cheat = match words.as_slice() {
        ["god"] => DebugCommand::God { enabled: None },
        ["god", mode @ ("on" | "off")] => DebugCommand::God {
            enabled: Some(*mode == "on"),
        },
        ["give", "all"] => DebugCommand::GiveAll,
        ["give", "spells"] => DebugCommand::GiveSpells,
        ["give", "mana"] => DebugCommand::GiveMana { amount: None },
        ["give", "mana", amount] => DebugCommand::GiveMana {
            amount: Some(
                amount
                    .parse::<i32>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("Mana must be a positive integer")?,
            ),
        },
        ["win" | "complete"] => DebugCommand::Win,
        ["unlock_all"] => DebugCommand::UnlockAll,
        ["spawn", kind] | ["spawn", kind, _] => {
            let count = words
                .get(2)
                .unwrap_or(&"1")
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=32).contains(n))
                .ok_or("Spawn count must be 1 through 32")?;
            if matches!(*kind, "mana" | "mana_sphere") {
                return Ok(Debug(DebugCommand::SpawnMana { count }));
            }
            if *kind == "castle" {
                return if count == 1 {
                    Ok(Debug(DebugCommand::SpawnCastle))
                } else {
                    Err("A wizard can own one castle")
                };
            }
            use CreatureKind::*;
            let kind = match *kind {
                "dragon" | "0" => Dragon,
                "goat" | "1" => Goat,
                "bee" | "2" => Bee,
                "worm" | "3" => Worm,
                "archer" | "4" => Archer,
                "skeleton" | "9" => Skeleton,
                "boss" | "final_boss" | "10" => FinalBoss,
                "builder" | "12" => Builder,
                "villager" | "13" => Villager,
                "trader" | "14" => Trader,
                "defender" | "castle_defender" | "15" => CastleDefender,
                "wyvern" | "16" => Wyvern,
                "creature_17" | "17" => Creature17,
                "creature_18" | "18" => Creature18,
                "firefly" | "19" => Firefly,
                "spider" | "20" => Spider,
                "creature_21" | "21" => Creature21,
                "creature_22" | "22" => Creature22,
                "creature_23" | "23" => Creature23,
                "creature_24" | "24" => Creature24,
                "cymmerian" | "25" => Cymmerian,
                "creature_26" | "26" => Creature26,
                "creature_27" | "27" => Creature27,
                "creature_28" | "28" => Creature28,
                _ => return Err("Unknown creature family"),
            };
            DebugCommand::Spawn { kind, count }
        }
        ["tp", x, y] | ["tp", x, y, _] => DebugCommand::Teleport {
            x: x.parse().map_err(|_| "X must be 0 through 65535")?,
            y: y.parse().map_err(|_| "Y must be 0 through 65535")?,
            z: words
                .get(3)
                .map(|value| value.parse())
                .transpose()
                .map_err(|_| "Invalid altitude")?,
        },
        ["map" | "level", name @ ..] if !name.is_empty() => return Ok(Map(name.join(" "))),
        [number] if number.parse::<usize>().is_ok() => return Ok(Map((*number).into())),
        ["visual", preset] => {
            let preset = match *preset {
                "og" => "classic",
                "original" => "indexed",
                "3d" | "reboot" => "tribute",
                value => value,
            };
            return VISUAL_PRESETS
                .iter()
                .copied()
                .chain(["hd2x", "1080p", "vga"])
                .find(|value| *value == preset)
                .map(Visual)
                .ok_or("Unknown visual preset");
        }
        ["timescale", scale] => {
            return scale
                .parse::<f64>()
                .ok()
                .filter(|n| (0.1..=8.0).contains(n))
                .map(Timescale)
                .ok_or("Timescale must be 0.1 through 8");
        }
        ["boot"] => return Ok(Boot),
        ["clear"] => return Ok(Clear),
        ["fps"] => return Ok(Fps),
        ["help"] => return Ok(Help),
        _ => return Err("Unknown command or invalid arguments. Type help."),
    };
    Ok(Debug(cheat))
}

pub fn complete(prefix: &str) -> Vec<String> {
    let prefix = prefix.trim_start().to_ascii_lowercase();
    COMMANDS
        .iter()
        .copied()
        .map(str::to_owned)
        .chain(
            VISUAL_PRESETS
                .iter()
                .chain(&["hd2x", "1080p", "vga"])
                .map(|value| format!("visual {value}")),
        )
        .filter(|candidate| candidate.starts_with(&prefix))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_commands_and_completes_visual_presets() {
        assert_eq!(
            parse_command("  GOD off "),
            Ok(ConsoleCommand::Debug(DebugCommand::God {
                enabled: Some(false)
            }))
        );
        assert_eq!(
            parse_command("spawn firefly 3"),
            Ok(ConsoleCommand::Debug(DebugCommand::Spawn {
                kind: CreatureKind::Firefly,
                count: 3
            }))
        );
        assert_eq!(
            parse_command("map Payahandra Ruins"),
            Ok(ConsoleCommand::Map("payahandra ruins".into()))
        );
        assert_eq!(complete("Visual re"), vec!["visual repainted"]);
        assert_eq!(complete("visual ").len(), 10);
        for bad in [
            "god maybe",
            "spawn bee 0",
            "tp -1 2",
            "tp 65536 3",
            "give mana -2",
            "timescale NaN",
            "timescale 9",
        ] {
            assert!(parse_command(bad).is_err(), "{bad}");
        }
    }
}
