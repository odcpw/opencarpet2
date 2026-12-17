//! Explicit desktop game selection; the default path remains MC2.
use sim_ai_policy::AiSkillTier;
use std::path::PathBuf;

pub(crate) fn native_1080() -> bool {
    std::env::args_os().any(|arg| arg == "--1080p")
}

pub(crate) fn classic_640() -> bool {
    std::env::args_os().any(|arg| arg == "--640x480")
}

pub(crate) fn hd_art_root() -> Option<PathBuf> {
    std::env::var_os("MC2_HD_ART_PACK").map(PathBuf::from).or_else(|| {
        std::env::args_os().any(|arg| arg == "--hd-art").then(|| {
            crate::find_repo_root().unwrap_or_default().join("private/experiments/hd-owner-pack")
        })
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GameSelection {
    DefaultMc2,
    Manifest(PathBuf),
    SmokeManifest(PathBuf),
}

/// Parse game-specific options without changing existing menu/smoke options.
pub fn game_selection(args: &[String]) -> Result<GameSelection, String> {
    let mut game: Option<PathBuf> = None;
    let mut smoke = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--game" => {
                if game.is_some() {
                    return Err("choose one game path".into());
                }
                let path = args
                    .get(i + 1)
                    .filter(|arg| !arg.starts_with("--"))
                    .ok_or("--game requires a game directory or manifest path")?;
                game = Some(path.into());
                i += 1;
            }
            "--smoke-game" => {
                if smoke {
                    return Err("use --smoke-game once".into());
                }
                smoke = true;
                if let Some(path) = args.get(i + 1).filter(|arg| !arg.starts_with("--")) {
                    if game.is_some() {
                        return Err("choose one game path".into());
                    }
                    game = Some(path.into());
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    if game.is_some()
        && args
            .iter()
            .any(|arg| arg == "--smoke" || arg == "--smoke-sdl")
    {
        return Err("use --smoke-game for a selected game".into());
    }
    match (game, smoke) {
        (None, false) => Ok(GameSelection::DefaultMc2),
        (Some(path), false) => Ok(GameSelection::Manifest(path)),
        (Some(path), true) => Ok(GameSelection::SmokeManifest(path)),
        (None, true) => Err("--smoke-game requires a game path or --game".into()),
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AiChoice {
    pub path: Option<PathBuf>,
    pub tier: Option<AiSkillTier>,
    pub wingmen: u8,
}

pub const AI_TIERS: [AiSkillTier; 3] = [
    AiSkillTier::Apprentice,
    AiSkillTier::Sorcerer,
    AiSkillTier::Archmage,
];

pub fn opponent_label(name: Option<&str>, tier: Option<AiSkillTier>) -> String {
    match tier {
        None => "Classic 1995 FSM".into(),
        Some(tier) => format!("{} ({tier:?})", name.unwrap_or("Neural Wizards")),
    }
}

pub fn ai_selection(args: &[String]) -> Result<Option<AiChoice>, String> {
    let mut choice = AiChoice::default();
    let mut tier_set = false;
    let mut wingmen_set = false;
    let mut args = args.iter().skip(1);
    while let Some(flag) = args.next() {
        let duplicate = match flag.as_str() {
            "--ai-mod" => choice.path.is_some(),
            "--ai-tier" => tier_set,
            "--wingmen" => wingmen_set,
            "--game" | "--pack" => {
                args.next();
                continue;
            }
            _ => continue,
        };
        if duplicate {
            return Err(format!("Use {flag} once"));
        }
        let value = args
            .next()
            .filter(|value| !value.starts_with("--"))
            .ok_or_else(|| format!("{flag} requires a value"))?;
        match flag.as_str() {
            "--ai-mod" => {
                let path = PathBuf::from(value);
                choice.path = Some(
                    if path.file_name().is_some_and(|name| name == "ai-mod.json") {
                        path.parent()
                            .filter(|dir| !dir.as_os_str().is_empty())
                            .unwrap_or(std::path::Path::new("."))
                            .to_owned()
                    } else {
                        path
                    },
                );
            }
            "--ai-tier" => {
                tier_set = true;
                choice.tier = match value.as_str() {
                    "classic" => None,
                    "apprentice" => Some(AiSkillTier::Apprentice),
                    "sorcerer" => Some(AiSkillTier::Sorcerer),
                    "archmage" => Some(AiSkillTier::Archmage),
                    _ => {
                        return Err(
                            "--ai-tier must be classic, apprentice, sorcerer, or archmage".into(),
                        );
                    }
                };
            }
            "--wingmen" => {
                wingmen_set = true;
                choice.wingmen = value
                    .parse::<u8>()
                    .ok()
                    .filter(|count| *count <= 3)
                    .ok_or("--wingmen must be 0 through 3")?;
            }
            _ => unreachable!(),
        }
    }
    if choice.path.is_some() && !tier_set {
        choice.tier = Some(AiSkillTier::Sorcerer);
    }
    Ok((choice.path.is_some() || tier_set || wingmen_set).then_some(choice))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }
    #[test]
    fn boot_menu_ai_flags_validate_tiers_and_counts() {
        let choice = ai_selection(&args(&[
            "app",
            "--ai-mod",
            "mods/neural-wizards/ai-mod.json",
            "--ai-tier",
            "archmage",
            "--wingmen",
            "3",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(choice.path, Some("mods/neural-wizards".into()));
        assert_eq!(choice.tier, Some(AiSkillTier::Archmage));
        assert_eq!(choice.wingmen, 3);
        assert_eq!(
            ai_selection(&args(&["app", "--ai-tier", "classic"])).unwrap(),
            Some(AiChoice::default())
        );
        for flags in [
            &["app", "--ai-tier", "master"][..],
            &["app", "--wingmen", "4"],
            &["app", "--ai-mod"],
            &["app", "--wingmen", "0", "--wingmen", "1"],
        ] {
            assert!(ai_selection(&args(flags)).is_err(), "{flags:?}");
        }
    }
    #[test]
    fn default_and_explicit_game_modes_are_distinct() {
        assert_eq!(
            game_selection(&args(&["app"])).unwrap(),
            GameSelection::DefaultMc2
        );
        assert_eq!(
            game_selection(&args(&["app", "--game", "game.json"])).unwrap(),
            GameSelection::Manifest("game.json".into())
        );
        assert_eq!(
            game_selection(&args(&["app", "--smoke-game", "game.json"])).unwrap(),
            GameSelection::SmokeManifest("game.json".into())
        );
        assert_eq!(
            game_selection(&args(&["app", "--game", "game.json", "--smoke-game"])).unwrap(),
            GameSelection::SmokeManifest("game.json".into())
        );
        assert_eq!(
            game_selection(&args(&["app", "--smoke-game", "--game", "game.json"])).unwrap(),
            GameSelection::SmokeManifest("game.json".into())
        );
        assert!(game_selection(&args(&["app", "--game"])).is_err());
        assert!(game_selection(&args(&["app", "--game", "a", "--game", "b"])).is_err());
        assert!(game_selection(&args(&["app", "--game", "a", "--smoke"])).is_err());
    }
}
