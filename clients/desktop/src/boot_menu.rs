//! SDL launcher for installed games and compatible visual packs.
use crate::{
    cli::{AI_TIERS, AiChoice, opponent_label},
    gfx::{FrameBuf, pack_rgba, wrap_framed_text},
    joystick,
    sdl::{self, Event, SdlHost},
};
use sim_ai_policy::{AiModManifest, AiModRole, load_ai_mod_dir};
use sim_core::game_definition::game_discovery::{self, GameCatalog, GameEntry, LauncherChoice};
use std::path::{Path, PathBuf};

pub struct Selection {
    pub game: PathBuf,
    pub pack: String,
    pub entry: String,
    pub ai: AiChoice,
}

const ENTRIES: [&str; 3] = ["Full intro", "Title disc", "Quick flight"];
const WINGMEN: [&str; 4] = ["0 (Solo)", "1 Wingman", "2 Wingmen", "3 Wingmen"];

pub fn discover_ai_mods(repo: &Path, local: &Path) -> Vec<(PathBuf, AiModManifest)> {
    let mut mods = Vec::new();
    for base in [repo, local] {
        let Ok(entries) = std::fs::read_dir(base.join("mods")) else {
            continue;
        };
        let mut dirs: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
        dirs.sort();
        for dir in dirs {
            if dir.join("ai-mod.json").is_file()
                && let Ok(loaded) = load_ai_mod_dir(&dir)
                && !mods
                    .iter()
                    .any(|(_, manifest): &(_, AiModManifest)| manifest.id == loaded.manifest.id)
            {
                mods.push((dir, loaded.manifest));
            }
        }
    }
    mods
}

fn wingman_policy(manifest: &AiModManifest) -> bool {
    manifest
        .policies
        .iter()
        .any(|policy| policy.role != AiModRole::RivalWizard)
}

fn default_neural_mod(mods: &[(PathBuf, AiModManifest)]) -> Option<&(PathBuf, AiModManifest)> {
    mods.iter()
        .find(|(_, manifest)| manifest.id == "neural-wizards")
}

pub fn load_ai_choice(
    choice: &AiChoice,
    repo: &Path,
    local: &Path,
) -> Result<Option<AiModManifest>, String> {
    let manifest = match &choice.path {
        Some(path) => {
            load_ai_mod_dir(path)
                .map_err(|error| format!("AI mod {}: {error}", path.display()))?
                .manifest
        }
        None if choice.tier.is_some() || choice.wingmen > 0 => {
            let mods = discover_ai_mods(repo, local);
            default_neural_mod(&mods)
                .ok_or("Neural Wizards is unavailable")?
                .1
                .clone()
        }
        None => return Ok(None),
    };
    if choice.tier.is_some()
        && !manifest
            .policies
            .iter()
            .any(|policy| policy.role != AiModRole::CoopWingman)
    {
        return Err(format!("{} has no rival wizard policy", manifest.name));
    }
    if choice.wingmen > 0 && !wingman_policy(&manifest) {
        return Err(format!("{} has no co-op wingman policy", manifest.name));
    }
    Ok(Some(manifest))
}

fn wingmen_available(mods: &[(PathBuf, AiModManifest)], path: Option<&Path>) -> bool {
    let selected = match path {
        Some(path) => mods.iter().find(|(dir, _)| dir == path),
        None => default_neural_mod(mods),
    };
    selected.is_some_and(|(_, manifest)| wingman_policy(manifest))
}

fn opponent_choices(
    mods: &[(PathBuf, AiModManifest)],
) -> Vec<(Option<PathBuf>, String, Option<sim_ai_policy::AiSkillTier>)> {
    let mut choices = vec![(None, opponent_label(None, None), None)];
    for (path, manifest) in mods {
        if manifest
            .policies
            .iter()
            .any(|policy| policy.role != AiModRole::CoopWingman)
        {
            choices.extend(AI_TIERS.map(|tier| {
                (
                    Some(path.clone()),
                    opponent_label(Some(&manifest.name), Some(tier)),
                    Some(tier),
                )
            }));
        }
    }
    choices
}

pub fn select(
    repo: &Path,
    local: &Path,
    launcher: &Path,
    mut catalog: GameCatalog,
    previous_ai: &AiChoice,
) -> Result<Option<Selection>, String> {
    let host = SdlHost::init("Flying Carpet · Realms", 960, 720)?;
    let mut frame = FrameBuf::new(640, 480);
    let mut selected = catalog
        .games
        .iter()
        .position(|row| row.slug == catalog.last.game)
        .or_else(|| catalog.games.iter().position(|row| row.ready))
        .unwrap_or(0);
    let mut pack = 0;
    let mut entry = ENTRIES
        .iter()
        .position(|name| *name == catalog.last.entry)
        .unwrap_or(0);
    let mut ai_mods = discover_ai_mods(repo, local);
    let mut opponents = opponent_choices(&ai_mods);
    let mut opponent = opponents
        .iter()
        .position(|(path, _, tier)| *path == previous_ai.path && *tier == previous_ai.tier)
        .unwrap_or(0);
    let mut wingmen = usize::from(previous_ai.wingmen);
    let mut offset = 0;
    let mut last_buttons = 0;
    let mut stick_direction = 0;
    let mut selected_slug = String::new();
    let mut notice = String::new();
    loop {
        let row = catalog.games.get(selected);
        let supports_ai = campaign_options(row);
        let supports_wingmen = wingmen_available(&ai_mods, opponents[opponent].0.as_deref());
        let packs = pack_names(row, &catalog);
        if row.is_some_and(|row| selected_slug != row.slug) {
            let row = row.expect("selected row");
            selected_slug.clone_from(&row.slug);
            let preferred = if row.slug == catalog.last.game && !catalog.last.pack.is_empty() {
                Some(catalog.last.pack.as_str())
            } else {
                row.manifest
                    .as_ref()
                    .and_then(|manifest| manifest.default_pack.as_deref())
            };
            pack = preferred
                .and_then(|value| packs.iter().position(|(_, id)| id == value))
                .unwrap_or(0);
        }
        offset = selected.saturating_sub(5).max(offset.min(selected));
        draw(
            &mut frame,
            &catalog,
            selected,
            offset,
            &packs[pack].0,
            ENTRIES[entry],
            supports_ai.then_some((
                &opponents[opponent].1,
                WINGMEN[if supports_wingmen { wingmen } else { 0 }],
            )),
            &notice,
        );
        host.present(&frame.pixels, 640, 480);

        let mut commands = Vec::new();
        while let Some(event) = host.poll_event() {
            match event {
                Event::Quit => return Ok(None),
                Event::KeyDown {
                    scancode,
                    repeat: false,
                    ..
                } => commands.push(scancode),
                Event::MouseWheel { dy } if dy != 0 => {
                    commands.push(if dy > 0 { sdl::SC_UP } else { sdl::SC_DOWN })
                }
                Event::MouseDown { button: 1, x, y } => match (x, y) {
                    (40..=360, 84..=359) => {
                        let index = offset + ((y - 84) / 46) as usize;
                        if index < catalog.games.len() {
                            selected = index;
                        }
                    }
                    (376..=600, 196..=224) => commands.push(sdl::SC_RIGHT),
                    (376..=600, 236..=264) => commands.push(sdl::SC_TAB),
                    (376..=600, 276..=304) => commands.push(sdl::SC_A),
                    (376..=600, 316..=344) => commands.push(sdl::SC_W),
                    (40..=220, 382..=442) => commands.push(sdl::SC_RETURN),
                    (231..=411, 382..=442) => commands.push(sdl::SC_R),
                    (422..=600, 382..=442) => commands.push(sdl::SC_ESCAPE),
                    _ => {}
                },
                _ => {}
            }
        }
        if let Some(state) = host.joystick_state().filter(|state| state.standard != 0) {
            let direction = if state.menu_y < -16000 {
                -1
            } else if state.menu_y > 16000 {
                1
            } else {
                0
            };
            if direction != 0 && stick_direction != direction {
                commands.push(if direction < 0 {
                    sdl::SC_UP
                } else {
                    sdl::SC_DOWN
                });
            }
            stick_direction = direction;
            let edges = state.buttons & !last_buttons;
            last_buttons = state.buttons;
            for (mask, key) in [
                (joystick::A, sdl::SC_RETURN),
                (joystick::B, sdl::SC_ESCAPE),
                (joystick::Y, sdl::SC_R),
                (joystick::X, sdl::SC_TAB),
                (joystick::VIEW, sdl::SC_A),
                (joystick::START, sdl::SC_W),
                (joystick::UP, sdl::SC_UP),
                (joystick::DOWN, sdl::SC_DOWN),
                (joystick::LEFT | joystick::LB, sdl::SC_LEFT),
                (joystick::RIGHT | joystick::RB, sdl::SC_RIGHT),
            ] {
                if edges & mask != 0 {
                    commands.push(key);
                }
            }
        } else {
            last_buttons = 0;
            stick_direction = 0;
        }
        for command in commands {
            match command {
                sdl::SC_ESCAPE => return Ok(None),
                sdl::SC_UP => selected = selected.saturating_sub(1),
                sdl::SC_DOWN => {
                    selected = (selected + 1).min(catalog.games.len().saturating_sub(1))
                }
                sdl::SC_LEFT => pack = (pack + packs.len() - 1) % packs.len(),
                sdl::SC_RIGHT => pack = (pack + 1) % packs.len(),
                sdl::SC_TAB => entry = (entry + 1) % ENTRIES.len(),
                sdl::SC_A if supports_ai => opponent = (opponent + 1) % opponents.len(),
                sdl::SC_W
                    if supports_ai
                        && wingmen_available(&ai_mods, opponents[opponent].0.as_deref()) =>
                {
                    wingmen = (wingmen + 1) % WINGMEN.len();
                }
                sdl::SC_R => {
                    catalog = game_discovery::discover(repo, local, launcher);
                    selected = catalog
                        .games
                        .iter()
                        .position(|row| row.slug == selected_slug)
                        .unwrap_or(0);
                    selected_slug.clear();
                    let previous = opponents[opponent].clone();
                    ai_mods = discover_ai_mods(repo, local);
                    opponents = opponent_choices(&ai_mods);
                    opponent = opponents
                        .iter()
                        .position(|choice| *choice == previous)
                        .unwrap_or(0);
                    notice = "Catalog rescanned".into();
                }
                sdl::SC_RETURN => {
                    let Some(row) = catalog.games.get(selected) else {
                        continue;
                    };
                    if !row.ready {
                        notice = "Install the realm data, then rescan".into();
                        continue;
                    }
                    let pack = if row.slug == selected_slug {
                        packs[pack].1.clone()
                    } else {
                        "classic".into()
                    };
                    let entry = ENTRIES[entry].to_owned();
                    game_discovery::save_choice(
                        launcher,
                        &LauncherChoice {
                            game: row.slug.clone(),
                            pack: pack.clone(),
                            entry: entry.clone(),
                        },
                    )?;
                    return Ok(Some(Selection {
                        game: row.path.clone(),
                        pack,
                        entry,
                        ai: if campaign_options(Some(row)) {
                            let (path, _, tier) = &opponents[opponent];
                            AiChoice {
                                path: path.clone(),
                                tier: *tier,
                                wingmen: if wingmen_available(&ai_mods, path.as_deref()) {
                                    wingmen as u8
                                } else {
                                    0
                                },
                            }
                        } else {
                            AiChoice::default()
                        },
                    }));
                }
                _ => {}
            }
        }
        host.delay(16);
    }
}

fn campaign_options(row: Option<&GameEntry>) -> bool {
    row.and_then(|row| row.manifest.as_ref())
        .is_some_and(|manifest| manifest.frontend.hud_profile.as_deref() == Some("mc2-classic"))
}

fn pack_names(row: Option<&GameEntry>, catalog: &GameCatalog) -> Vec<(String, String)> {
    let mut packs = vec![("Classic".into(), "classic".into())];
    if campaign_options(row) {
        packs.push(("1080p".into(), "1080p".into()));
        for pack in &catalog.packs {
            if pack.schema == "mc2-owner-scale2x/v1" || pack.schema == "carpet-visual-pack/v2" {
                let label = if pack.schema == "carpet-visual-pack/v2" {
                    format!("{} [v2]", pack.name)
                } else {
                    pack.name.clone()
                };
                packs.push((label, pack.path.to_string_lossy().into_owned()));
            }
        }
    }
    packs
}

fn draw(
    frame: &mut FrameBuf,
    catalog: &GameCatalog,
    active: usize,
    offset: usize,
    pack: &str,
    entry: &str,
    ai: Option<(&str, &str)>,
    notice: &str,
) {
    let gold = pack_rgba(230, 207, 148, 255);
    let ink = pack_rgba(48, 32, 23, 255);
    for (y, row) in frame.pixels.chunks_exact_mut(640).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let grain = ((x * 23 ^ y * 31 ^ x * y * 13) % 12) as u8;
            *pixel = pack_rgba(37 + grain, 30 + grain, 26 + grain, 255);
        }
    }
    frame.draw_rect_outline(20, 20, 600, 440, gold);
    frame.draw_rect_outline(26, 26, 588, 428, pack_rgba(106, 83, 55, 255));
    frame.draw_tiny_text("FLYING CARPET", 40, 44, gold);
    frame.draw_tiny_text("INSTALLED REALMS", 40, 66, gold);
    for (index, row) in catalog.games.iter().enumerate().skip(offset).take(6) {
        let y = 84 + ((index - offset) * 46) as i32;
        let fill = if index == active {
            (95, 73, 44)
        } else {
            (55, 48, 41)
        };
        frame.fill_rect(40, y, 320, 41, fill.0, fill.1, fill.2, 255);
        frame.draw_rect_outline(
            40,
            y,
            320,
            41,
            if index == active {
                gold
            } else {
                pack_rgba(109, 90, 62, 255)
            },
        );
        let manifest = row.manifest.as_ref();
        frame.draw_tiny_text(
            manifest.map_or(&row.slug, |m| &m.window_title),
            50,
            y + 10,
            gold,
        );
        let badge = if row.ready {
            manifest.map_or_else(String::new, |m| {
                format!(
                    "{} WORLDS  {}",
                    m.packages.len(),
                    m.kind_badge.as_deref().unwrap_or("GAME")
                )
            })
        } else {
            "NEEDS DATA".into()
        };
        frame.draw_tiny_text(&badge, 50, y + 25, gold);
    }
    frame.fill_rect(376, 84, 224, 280, 192, 163, 108, 255);
    frame.draw_rect_outline(376, 84, 224, 280, gold);
    if let Some(row) = catalog.games.get(active) {
        let manifest = row.manifest.as_ref();
        frame.draw_tiny_text(
            manifest.map_or(&row.slug, |m| &m.window_title),
            388,
            97,
            ink,
        );
        let text = row
            .missing_reason
            .as_deref()
            .or_else(|| manifest.and_then(|m| m.description.as_deref()))
            .unwrap_or("Select a realm to fly.");
        for (index, line) in wrap_framed_text(text, 6, 198, true)
            .iter()
            .take(5)
            .enumerate()
        {
            frame.draw_tiny_text(line, 388, 116 + 11 * index as i32, ink);
        }
        if let Some(manifest) = manifest {
            frame.draw_tiny_text(&format!("SAVES {}", manifest.save_namespace), 388, 176, ink);
        }
    }
    for (y, label, value) in [(196, "VISUAL PACK", pack), (236, "ENTRY", entry)]
        .into_iter()
        .chain(ai.into_iter().flat_map(|(opponent, wingmen)| {
            [
                (276, "AI OPPONENTS [A / VIEW]", opponent),
                (316, "CO-OP AI WINGMEN [W / START]", wingmen),
            ]
        }))
    {
        frame.draw_rect_outline(386, y, 203, 29, ink);
        frame.draw_tiny_text(label, 394, y + 5, ink);
        frame.draw_tiny_text(value, 394, y + 17, ink);
    }
    for (x, label) in [(40, "ENTER REALM"), (231, "RESCAN"), (422, "QUIT")] {
        frame.fill_rect(x, 382, 178, 48, 70, 53, 37, 255);
        frame.draw_rect_outline(x, 382, 178, 48, gold);
        frame.draw_tiny_text(label, x + 16, 401, gold);
    }
    frame.draw_tiny_text(notice, 40, 441, gold);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_menu_lists_verified_neural_wizards() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mods = discover_ai_mods(&repo, &repo);
        let (_, neural) = mods
            .iter()
            .find(|(_, manifest)| manifest.id == "neural-wizards")
            .unwrap();
        assert_eq!(neural.schema, "carpet-ai-mod/v1");
        assert_eq!(neural.policies.len(), 3);
        let labels: Vec<_> = opponent_choices(&mods)
            .into_iter()
            .map(|(_, label, _)| label)
            .collect();
        assert_eq!(
            labels,
            [
                "Classic 1995 FSM",
                "Neural Wizards (Apprentice)",
                "Neural Wizards (Sorcerer)",
                "Neural Wizards (Archmage)"
            ]
        );
    }
}
