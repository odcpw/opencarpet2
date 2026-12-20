//! Local console presentation shared by both SDL game players.
mod report;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod screenshot;
use crate::gfx::{FrameBuf, pack_rgba};
use crate::sdl::{self, Event};
use sim_ai_policy::{AiModManifest, SquadOrder};
use sim_core::game_session::console::{self, ConsoleCommand};
use std::collections::VecDeque;

pub struct QuakeConsole {
    pub open: bool,
    help_open: bool,
    inverted: bool,
    prompt: String,
    log: VecDeque<(String, bool)>,
    history: VecDeque<String>,
    history_index: usize,
    scroll: usize,
    panel: FrameBuf,
    pub timescale: f64,
    line: String,
    ai: Option<(crate::cli::AiChoice, Option<AiModManifest>)>,
    ping_session: Option<(u64, u64)>,
    ping_target: Option<(i32, i32)>,
    ping: Option<(SquadOrder, i32, i32)>,
    report: report::Report,
    #[cfg(not(target_arch = "wasm32"))]
    review: Option<report::Review>,
    #[cfg(not(target_arch = "wasm32"))]
    clipboard: screenshot::Clipboard,
    active_visual: String,
    active_pack_label: String,
}

const INVERT_X: i32 = 440;
const HELP_X: i32 = 570;
const VISUALS: [&str; 4] = ["classic", "hd2x", "1080p", "vga"];
const AI_COMMANDS: &[&str] = &[
    "bug",
    "feedback",
    "status",
    "ai_status",
    "ping escort",
    "ping gather",
    "ping attack",
    "ping defend",
];

impl QuakeConsole {
    pub fn new() -> Self {
        let mut console = Self {
            open: false,
            help_open: false,
            inverted: false,
            prompt: String::new(),
            log: VecDeque::new(),
            history: VecDeque::new(),
            history_index: 0,
            scroll: 0,
            panel: FrameBuf::new(640, 320),
            timescale: 1.0,
            line: String::new(),
            ai: None,
            ping_session: None,
            ping_target: None,
            ping: None,
            report: report::Report::default(),
            #[cfg(not(target_arch = "wasm32"))]
            review: None,
            #[cfg(not(target_arch = "wasm32"))]
            clipboard: screenshot::Clipboard::default(),
            active_visual: "classic".into(),
            active_pack_label: "vanilla".into(),
        };
        console.print(Ok(
            "Type help for commands. Type bug to review a screenshot before opening GitHub.".into(),
        ));
        console
    }

    pub fn for_sample() -> Self {
        let mut console = Self::new();
        console.report.engine_sample = true;
        console
    }

    pub fn set_visual_status(&mut self, preset: &str, pack_label: Option<&str>) {
        self.active_visual = preset.to_ascii_lowercase();
        self.active_pack_label = pack_label
            .filter(|label| !label.is_empty())
            .unwrap_or("vanilla")
            .to_owned();
    }

    pub fn configure_ai(&mut self, choice: crate::cli::AiChoice, manifest: Option<AiModManifest>) {
        self.ai = Some((choice, manifest));
    }

    fn update_context(&mut self, runtime: &mut crate::sim::Runtime, read_target: bool) {
        self.inverted = runtime.preferences_ref().invert_mouse;
        let session = runtime
            .session_counters()
            .map(|(generation, _)| (runtime.outer_generation(), generation));
        if session != self.ping_session {
            self.ping = None;
            self.ping_session = session;
        }
        if read_target {
            self.report.level = runtime.active_level_id();
            self.report.phase = runtime.mode().into();
            self.report.tick = runtime.session_counters().map(|(_, tick)| tick);
            self.ping_target = runtime
                .read_observation()
                .map(|view| (view.player_x, view.player_y));
        }
    }

    fn ai_status(&mut self) {
        let Some((choice, manifest)) = &self.ai else {
            self.print(Ok(
                "Campaign AI configuration is unavailable in this realm".into()
            ));
            return;
        };
        let opponent =
            crate::cli::opponent_label(manifest.as_ref().map(|m| m.name.as_str()), choice.tier);
        let badge = manifest.as_ref().map_or("Classic 1995 FSM".into(), |m| {
            format!("{} v{}", m.name, m.version)
        });
        let mut lines = vec![format!(
            "AI [{badge}]  {opponent}  |  {} configured wingmen",
            choice.wingmen
        )];
        if let Some(manifest) = manifest {
            lines.push(format!(
                "Policies  {}",
                manifest
                    .policies
                    .iter()
                    .map(|entry| format!("{} ({:?})", entry.path, entry.role))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if choice.tier.is_some() || choice.wingmen > 0 {
            lines.push("Campaign AI running  Classic 1995 FSM  |  0 wingmen".into());
        }
        if let Some((order, x, y)) = self.ping {
            lines.push(format!(
                "Last wingman order  {}  ({x}, {y})",
                order_label(order)
            ));
        }
        for line in lines {
            self.print(Ok(line));
        }
    }

    fn send_ping(&mut self, order: SquadOrder) {
        let Some((x, y)) = self.ping_target else {
            self.print(Err(
                "Enter a campaign mission to issue a wingman order".into()
            ));
            return;
        };
        self.ping = Some((order, x, y));
        self.print(Ok(format!(
            "Wingman order recorded  {}  ({x}, {y})",
            order_label(order)
        )));
    }

    pub fn print(&mut self, result: Result<String, String>) {
        let (line, error) = match result {
            Ok(line) => (line, false),
            Err(line) => (line, true),
        };
        if self.log.len() == 256 {
            self.log.pop_front();
        }
        self.log.push_back((line, error));
        self.scroll = 0;
    }

    pub fn is_toggle(event: &Event) -> bool {
        matches!(
            event,
            Event::KeyDown {
                scancode: sdl::SC_GRAVE | sdl::SC_F10,
                ..
            }
        ) || matches!(event, Event::TextInput(text) if text == "?")
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn handle_campaign(
        &mut self,
        event: &Event,
        missions: &[(&str, &str)],
        runtime: &mut crate::sim::Runtime,
    ) -> Option<ConsoleCommand> {
        self.update_context(runtime, matches!(event, Event::KeyDown {
            scancode: sdl::SC_RETURN | sdl::SC_F9, ..
        }));
        if self.open && !self.reporting() && !self.help_open
            && matches!(*event, Event::MouseDown { button: 1, x, y: 1..=16 }
                if (INVERT_X..HELP_X-4).contains(&x))
        {
            let result = runtime.preferences_cmd(&serde_json::json!({
                "operation": "set_mouse_inversion", "inverted": !self.inverted,
            }));
            self.inverted = runtime.preferences_ref().invert_mouse;
            if let Err(message) = result {
                self.print(Err(message));
            }
            return None;
        }
        self.handle(event, missions)
    }

    pub fn handle(&mut self, event: &Event, missions: &[(&str, &str)]) -> Option<ConsoleCommand> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(review) = &mut self.review {
            if let Some(result) = review.handle(event, &mut self.clipboard) {
                self.review = None;
                self.open = result.is_err();
                if let Err(message) = result {
                    self.print(Err(message));
                }
            }
            return None;
        }
        if Self::is_toggle(event) {
            if !matches!(event, Event::KeyDown { repeat: true, .. }) {
                self.open = !self.open;
                self.help_open = false;
            }
            return None;
        }
        if !self.report.engine_sample && self.open {
            if matches!(*event, Event::KeyDown { scancode: sdl::SC_F1, repeat: false, .. }
                | Event::MouseDown { button: 1, x: HELP_X..=631, y: 1..=16 })
            {
                self.help_open = !self.help_open;
                return None;
            }
            if self.help_open {
                if matches!(event, Event::KeyDown { scancode: sdl::SC_ESCAPE, .. }) {
                    self.help_open = false;
                    return None;
                }
                if !matches!(event, Event::KeyDown { scancode: sdl::SC_F9, .. }) {
                    return None;
                }
                self.help_open = false;
            }
        }
        match event {
            Event::TextInput(text) if text != "`" && text != "~" => {
                if self.prompt.len() + text.len() <= 256 {
                    self.prompt.push_str(text);
                }
            }
            Event::KeyDown { scancode, .. } => match *scancode {
                sdl::SC_F9 if !self.report.engine_sample => {
                    if matches!(event, Event::KeyDown { repeat: false, .. }) {
                        self.open = true;
                        return self.submit("bug");
                    }
                }
                sdl::SC_ESCAPE => self.open = false,
                sdl::SC_BACKSPACE => {
                    self.prompt.pop();
                }
                sdl::SC_TAB => {
                    let prefix = self.prompt.trim_start().to_ascii_lowercase();
                    let mut candidates = console::complete(&prefix);
                    candidates.extend(
                        AI_COMMANDS
                            .iter()
                            .filter(|command| command.starts_with(&prefix))
                            .map(|command| (*command).to_owned()),
                    );
                    if candidates.len() == 1 {
                        self.prompt = format!("{} ", candidates[0]);
                    } else if !candidates.is_empty() {
                        self.print(Ok(candidates.join("  ")));
                    }
                }
                sdl::SC_UP | sdl::SC_DOWN => {
                    self.history_index = if *scancode == sdl::SC_UP {
                        self.history_index.saturating_sub(1)
                    } else {
                        (self.history_index + 1).min(self.history.len())
                    };
                    self.prompt = self
                        .history
                        .get(self.history_index)
                        .cloned()
                        .unwrap_or_default();
                }
                sdl::SC_RETURN => {
                    let line = std::mem::take(&mut self.prompt);
                    return self.submit(line.trim());
                }
                _ => {}
            },
            Event::MouseWheel { dy } => {
                self.scroll = self
                    .scroll
                    .saturating_add_signed(*dy as isize)
                    .min(self.log.len().saturating_sub(1));
            }
            Event::MouseDown { button: 1, x, y } if *x >= 8 && *x < 632 => {
                if (18..37).contains(y) {
                    let actions = [
                        "visual classic",
                        "visual hd2x",
                        "visual 1080p",
                        "visual vga",
                        "god",
                        "give all",
                        "win",
                        "unlock_all",
                    ];
                    if let Some(action) = actions.get(((*x - 8) / 78) as usize) {
                        return self.submit(action);
                    }
                } else if (45..145).contains(y) {
                    let index = (((*y - 45) / 17) * 5 + (*x - 8) / 125) as usize;
                    if let Some((_, id)) = missions.get(index) {
                        return Some(ConsoleCommand::Map((*id).into()));
                    }
                }
            }
            _ => {}
        }
        None
    }

    fn submit(&mut self, line: &str) -> Option<ConsoleCommand> {
        if line.is_empty() {
            return None;
        }
        if self.history.back().is_none_or(|previous| previous != line) {
            if self.history.len() == 64 {
                self.history.pop_front();
            }
            self.history.push_back(line.into());
        }
        self.history_index = self.history.len();
        self.print(Ok(format!("> {line}")));
        self.line = line.to_owned();
        let normalized = line.to_ascii_lowercase();
        let words: Vec<_> = normalized.split_whitespace().collect();
        match words.as_slice() {
            ["bug" | "feedback", ..] => {
                let message = line
                    .split_once(char::is_whitespace)
                    .map_or("", |(_, message)| message.trim());
                let url = self.report.draft(&self.active_visual, message);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.review = Some(report::Review::new(url));
                }
                #[cfg(target_arch = "wasm32")]
                self.print(report::open(&url));
                return None;
            }
            ["status" | "ai_status"] => {
                self.ai_status();
                return None;
            }
            [
                "ping",
                directive @ ("escort" | "gather" | "attack" | "defend"),
            ] => {
                self.send_ping(match *directive {
                    "escort" => SquadOrder::Escort,
                    "gather" => SquadOrder::GatherMana,
                    "attack" => SquadOrder::AttackTarget,
                    _ => SquadOrder::DefendCastle,
                });
                return None;
            }
            ["ping", ..] => {
                self.print(Err("Usage: ping escort|gather|attack|defend".into()));
                return None;
            }
            _ => {}
        }
        match console::parse_command(line) {
            Ok(ConsoleCommand::Clear) => self.log.clear(),
            Ok(ConsoleCommand::Help) => {
                self.print(Ok([console::COMMANDS, AI_COMMANDS].concat().join("  ")))
            }
            Ok(ConsoleCommand::Timescale(scale)) => {
                self.timescale = scale;
                self.print(Ok(format!("Timescale {scale}")));
            }
            Ok(command) => return Some(command),
            Err(err) => self.print(Err(err.into())),
        }
        None
    }

    pub fn command_line(&self) -> &str {
        &self.line
    }

    /// Preserve the legibility of the console's logical font over VGA or authored frames.
    pub fn enlarge_scene(frame: &mut FrameBuf) {
        if frame.width != 320 {
            return;
        }
        let mut doubled = FrameBuf::new(frame.width * 2, frame.height * 2);
        for (y, row) in doubled.pixels.chunks_exact_mut(doubled.width).enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = frame.pixels[(y / 2) * frame.width + x / 2];
            }
        }
        *frame = doubled;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn reporting(&self) -> bool {
        self.review.is_some()
    }

    pub fn render(&mut self, missions: &[(&str, &str)], frame: &mut FrameBuf) {
        if !self.open {
            return;
        }
        let gold = pack_rgba(230, 207, 148, 255);
        let cream = pack_rgba(237, 227, 204, 255);
        self.panel.clear(pack_rgba(22, 18, 15, 255));
        self.panel.draw_rect_outline(0, 0, 640, 320, gold);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(review) = &mut self.review {
            review.draw(frame, &mut self.panel, gold, cream);
            self.blit_panel(frame);
            return;
        }
        let header = format!(
            "CONSOLE (F10/~/?)  {} [{:.13}]   ESC CLOSE   {}",
            self.active_visual.to_uppercase(),
            self.active_pack_label,
            if self.report.engine_sample { "BUG: GITHUB" } else { "F9: REPORT A BUG" }
        );
        if !self.report.engine_sample {
            self.panel.fill_rect(HELP_X, 2, 62, 14, 92, 65, 35, 255);
            self.panel.draw_tiny_text(if self.help_open { "Back" } else { "Help F1" }, HELP_X + 9, 5, gold);
            if self.help_open {
                self.draw_help(gold, cream);
                self.blit_panel(frame);
                return;
            }
            self.panel.fill_rect(INVERT_X, 2, HELP_X - INVERT_X - 4, 14, 63, 48, 34, 255);
            let status = if self.inverted { "Invert mouse: on" } else { "Invert mouse: off" };
            self.panel.draw_tiny_text(status, INVERT_X + 10, 5, cream);
        }
        self.panel.draw_tiny_text(&header, 8, 6, gold);
        for (index, label) in VISUALS
            .into_iter()
            .chain(["god", "give all", "win", "unlock all"])
            .enumerate()
        {
            let x = 8 + index as i32 * 78;
            let active = index < VISUALS.len() && label == self.active_visual;
            if active {
                self.panel.fill_rect(x, 18, 74, 17, 132, 92, 34, 255);
                self.panel.draw_rect_outline(x, 18, 74, 17, gold);
                self.panel.draw_tiny_text(label, x + 5, 22, gold);
            } else {
                self.panel.fill_rect(x, 18, 74, 17, 63, 48, 34, 255);
                self.panel.draw_tiny_text(label, x + 5, 22, cream);
            }
        }
        for (index, (label, _)) in missions.iter().take(30).enumerate() {
            let x = 8 + (index % 5) as i32 * 125;
            let y = 45 + (index / 5) as i32 * 17;
            let text: String = label.chars().take(17).collect();
            self.panel.fill_rect(x, y, 120, 15, 50, 42, 33, 255);
            self.panel
                .draw_tiny_text(&format!("{} {text}", index + 1), x + 3, y + 4, gold);
        }
        let top = if missions.is_empty() { 48 } else { 150 };
        let lines = self
            .log
            .iter()
            .rev()
            .skip(self.scroll)
            .flat_map(|(line, error)| {
                let wrapped = crate::gfx::wrap_framed_text(line, 6, 620, true);
                wrapped.into_iter().rev().map(move |line| (line, *error))
            });
        for (index, (line, error)) in lines.take((290 - top) / 10).enumerate() {
            let color = if error {
                pack_rgba(255, 151, 118, 255)
            } else {
                cream
            };
            self.panel
                .draw_tiny_text(&line, 8, 286 - index as i32 * 10, color);
        }
        self.panel.fill_rect(6, 300, 628, 16, 46, 34, 23, 255);
        let tail: String = self
            .prompt
            .chars()
            .rev()
            .take(100)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        self.panel
            .draw_tiny_text(&format!("> {tail}_"), 10, 305, gold);
        self.blit_panel(frame);
    }

    fn draw_help(&mut self, gold: u32, cream: u32) {
        self.panel.draw_tiny_text("Flight guide    Default controls    Tab opens the map", 12, 6, gold);
        let mut y = 35;
        let mut guide = include_str!("console/flight-guide.txt").lines().filter(|line| !line.is_empty());
        while let (Some(title), Some(body)) = (guide.next(), guide.next()) {
            self.panel.draw_tiny_text(title, 12, y, gold);
            for line in crate::gfx::wrap_framed_text(body, 6, 526, false) {
                self.panel.draw_tiny_text(&line, 97, y, cream);
                y += 12;
            }
            y += 14;
        }
        self.panel.draw_tiny_text("Esc returns to controls", 12, 299, gold);
    }

    fn blit_panel(&self, frame: &mut FrameBuf) {
        let width = frame.width;
        let logical_height = if frame.height * 4 < frame.width * 3 {
            400
        } else {
            480
        };
        let rows = frame.height * 320 / logical_height;
        for (y, row) in frame.pixels.chunks_exact_mut(width).take(rows).enumerate() {
            let source = y * logical_height / frame.height * 640;
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = self.panel.pixels[source + x * 640 / width];
            }
        }
    }
}

fn order_label(order: SquadOrder) -> &'static str {
    match order {
        SquadOrder::None => "None",
        SquadOrder::Escort => "Escort",
        SquadOrder::GatherMana => "Gather Mana",
        SquadOrder::AttackTarget => "Attack Target",
        SquadOrder::DefendCastle => "Defend Castle",
    }
}

pub fn mission_id<'a>(missions: &'a [(&str, &str)], query: &str) -> Option<&'a str> {
    query
        .parse::<usize>()
        .ok()
        .and_then(|index| missions.get(index.checked_sub(1)?).map(|row| row.1))
        .or_else(|| {
            missions
                .iter()
                .find(|(_, id)| id.eq_ignore_ascii_case(query))
                .map(|row| row.1)
        })
        .or_else(|| {
            missions
                .iter()
                .find(|(name, id)| name.to_ascii_lowercase().contains(query) || id.contains(query))
                .map(|row| row.1)
        })
}

pub fn runtime_command(handle: u64, generation: u64, line: &str) -> Result<String, String> {
    let bytes = serde_json::to_vec(&serde_json::json!({"operation":"execute", "line":line}))
        .map_err(|e| e.to_string())?;
    let mut output = [0_u8; 4096];
    let mut length = 0;
    let code = sim_capi::mc_game_session_debug_command_json_v1(
        handle,
        generation,
        bytes.as_ptr(),
        bytes.len() as u32,
        output.as_mut_ptr(),
        output.len() as u32,
        &mut length,
    );
    crate::sim::check(code, "playtest command")?;
    let result: serde_json::Value =
        serde_json::from_slice(&output[..length as usize]).map_err(|e| e.to_string())?;
    result["message"]
        .as_str()
        .map(str::to_owned)
        .ok_or("Missing console response".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flight_guide_consumes_clicks_and_keys_until_back() {
        let mut menu = QuakeConsole::new();
        let key = |scancode| Event::KeyDown { scancode, keycode: 0, repeat: false };
        let click = |x, y| Event::MouseDown { button: 1, x, y };
        menu.handle(&Event::TextInput("?".into()), &[]);
        menu.handle(&click(600, 8), &[]);
        assert!(menu.help_open);
        assert!(menu.handle(&click(520, 26), &[]).is_none());
        menu.handle(&Event::TextInput("win".into()), &[]);
        assert!(menu.prompt.is_empty());
        menu.handle(&key(sdl::SC_ESCAPE), &[]);
        assert!(menu.open && !menu.help_open);
        menu.handle(&key(sdl::SC_F1), &[]);
        assert!(menu.help_open);
        menu.handle(&key(sdl::SC_F10), &[]);
        assert!(!menu.open && !menu.help_open);
    }
}
