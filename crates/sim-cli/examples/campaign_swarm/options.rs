use crate::{Case, MAX_TICKS, Mode, Policy, Result, SemanticLevelId};
use std::path::PathBuf;

const HELP: &str = "campaign_swarm [--game MANIFEST] [--arenas] [--levels all|1,2,...] [--policy explore|mission|wingman] [--ticks N]
               [--modes solo,coop2,coop3,coop4,pvp2,pvp3,pvp4] [--seeds 0,1,...] [--workers N] [--out NEW_DIR] [--samples] [--require-wins]
campaign_swarm [--game MANIFEST] --continuous --policy mission --levels 1,2,3,4,5 --ticks 18000 [--out NEW_DIR]
campaign_swarm [--game MANIFEST] --replay FLIGHT.json
campaign_swarm [--game MANIFEST] --retry-failure INCOMPLETE.json

Defaults to the installed MC2 campaign, all levels in flow order (secrets last),
200 frames of solo exploration, pilot seed 0, at most four workers. Each flight is replayed.
--policy mission attempts campaign goals in solo or co-op. Try --levels 1 --ticks 4600.
--policy wingman uses Neural Wizards for partner movement in co-op (e.g. --modes coop2).
--require-wins requires at least one replay-verified win per selected campaign level.
--retry-failure checks all attempted commands from an incomplete recording, without scoring a win.
--samples writes player and actor observations beside each recording every 12 frames.
--arenas selects installed multiplayer maps in original order and defaults to pvp4.
Results go into a new directory under target/campaign-swarm by default.";

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Solo => "solo",
            Self::Coop2 => "coop2",
            Self::Coop3 => "coop3",
            Self::Coop4 => "coop4",
            Self::Pvp2 => "pvp2",
            Self::Pvp3 => "pvp3",
            Self::Pvp4 => "pvp4",
        }
    }

    fn parse(name: &str) -> Result<Self> {
        [
            Self::Solo,
            Self::Coop2,
            Self::Coop3,
            Self::Coop4,
            Self::Pvp2,
            Self::Pvp3,
            Self::Pvp4,
        ]
        .into_iter()
        .find(|m| m.name() == name)
        .ok_or_else(|| format!("unknown mode {name}"))
    }
}

pub struct Options {
    pub game: PathBuf,
    pub arenas: bool,
    pub samples: bool,
    pub require_wins: bool,
    pub continuous: bool,
    pub replay: Option<PathBuf>,
    pub retry_failure: bool,
    pub out: PathBuf,
    pub workers: usize,
    levels: Option<Vec<usize>>,
    seeds: Vec<u32>,
    modes: Vec<Mode>,
    ticks: u32,
    pub policy: Policy,
}

fn number<T: std::str::FromStr>(text: &str) -> Result<T> {
    text.parse()
        .map_err(|_| format!("invalid integer {text:?}"))
}

fn list<T: PartialEq>(value: &str, parse: fn(&str) -> Result<T>) -> Result<Vec<T>> {
    let mut values = vec![];
    for item in value.split(',') {
        let entry = parse(item)?;
        if values.contains(&entry) {
            return Err(format!("duplicate value {item}"));
        }
        values.push(entry);
    }
    Ok(values)
}

impl Options {
    pub fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Self>> {
        let mut options = Self {
            arenas: false,
            samples: false,
            require_wins: false,
            continuous: false,
            game: "games/mc2/game-manifest.json".into(),
            out: format!("target/campaign-swarm/run-{}", std::process::id()).into(),
            workers: std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(4),
            levels: None,
            modes: vec![],
            seeds: vec![0],
            ticks: 200,
            policy: Policy::Explore,
            replay: None,
            retry_failure: false,
        };
        let mut sweep = false;
        while let Some(flag) = args.next() {
            if matches!(flag.as_str(), "-h" | "--help") {
                println!("{HELP}");
                return Ok(None);
            }
            if flag == "--continuous" {
                options.continuous = true;
                sweep = true;
                continue;
            }
            if flag == "--require-wins" {
                options.require_wins = true;
                sweep = true;
                continue;
            }
            if flag == "--samples" {
                options.samples = true;
                sweep = true;
                continue;
            }
            if flag == "--arenas" {
                options.arenas = true;
                sweep = true;
                continue;
            }
            let value = args
                .next()
                .ok_or_else(|| format!("missing value after {flag}"))?;
            sweep |= !matches!(flag.as_str(), "--game" | "--replay" | "--retry-failure");
            match flag.as_str() {
                "--policy" => {
                    options.policy = match value.as_str() {
                        "explore" => Policy::Explore,
                        "mission" => Policy::Mission,
                        "wingman" => Policy::Wingman,
                        _ => return Err(format!("unknown policy {value}")),
                    }
                }
                "--game" => options.game = value.into(),
                "--out" => options.out = value.into(),
                "--replay" | "--retry-failure" => {
                    if options.replay.is_some() {
                        return Err("select one flight and one verification mode".into());
                    }
                    options.retry_failure = flag == "--retry-failure";
                    options.replay = Some(value.into());
                }
                "--workers" => options.workers = number(&value)?,
                "--ticks" => options.ticks = number(&value)?,
                "--levels" => {
                    options.levels = if value == "all" {
                        None
                    } else {
                        Some(list(&value, number)?)
                    }
                }
                "--seeds" => options.seeds = list(&value, number)?,
                "--modes" => options.modes = list(&value, Mode::parse)?,
                _ => return Err(format!("unknown option {flag}\n{HELP}")),
            }
        }
        if options.replay.is_some() && sweep {
            return Err("only --game can be combined with --replay or --retry-failure".into());
        }
        if !(1..=MAX_TICKS).contains(&options.ticks) || !(1..=32).contains(&options.workers) {
            return Err(format!("expected 1..={MAX_TICKS} turns and 1..=32 workers"));
        }
        if options.modes.is_empty() {
            options.modes.push(if options.arenas {
                Mode::Pvp4
            } else {
                Mode::Solo
            });
        }
        if options.require_wins && (options.arenas || options.modes.iter().any(|m| m.competitive()))
        {
            return Err("--require-wins needs solo or co-op campaign levels".into());
        }
        if options.arenas && options.modes.contains(&Mode::Solo) {
            return Err("multiplayer maps require a 2–4 player roster".into());
        }
        if options.policy != Policy::Explore
            && (options.arenas || options.modes.iter().any(|m| m.competitive()))
        {
            return Err("mission pilots require a solo or cooperative campaign".into());
        }
        if options.policy == Policy::Wingman && options.modes.contains(&Mode::Solo) {
            return Err("wingman requires at least one co-op partner".into());
        }
        if options.continuous
            && (options.policy != Policy::Mission
                || options.modes != [Mode::Solo]
                || options.seeds.len() != 1
                || options.samples
                || !options.levels.as_ref().is_some_and(|levels| {
                    !levels.is_empty()
                        && levels.len() <= 25
                        && levels.iter().copied().eq(1..=levels.len())
                }))
        {
            return Err("--continuous requires --policy mission, consecutive ordinary --levels starting at 1, one solo seed and no --samples".into());
        }
        Ok(Some(options))
    }

    pub fn cases(&self, catalog: &[SemanticLevelId]) -> Result<Vec<Case>> {
        let mut cases = vec![];
        let levels = self
            .levels
            .clone()
            .unwrap_or_else(|| (1..=catalog.len()).collect());
        for level in levels {
            if !(1..=catalog.len()).contains(&level) {
                return Err(format!("expected level 1..={}, got {level}", catalog.len()));
            }
            for &mode in &self.modes {
                for &seed in &self.seeds {
                    cases.push(Case {
                        policy: self.policy,
                        arena: self.arenas,
                        level,
                        id: catalog[level - 1].clone(),
                        mode,
                        seed,
                        ticks: self.ticks,
                    });
                }
            }
        }
        Ok(cases)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(flags: &str) -> Result<Options> {
        Options::parse(flags.split_whitespace().map(str::to_owned))?.ok_or("help requested".into())
    }

    #[test]
    fn cases_cover_each_requested_combination_once() {
        let levels = [
            SemanticLevelId::parse("level.sample.first").unwrap(),
            SemanticLevelId::parse("level.sample.last").unwrap(),
        ];
        let opts = parse("--levels 2,1 --modes solo,coop2,pvp4 --seeds 0,17 --samples").unwrap();
        assert!(opts.samples);
        assert!(!opts.require_wins);
        assert!(
            parse("--policy mission --require-wins")
                .unwrap()
                .require_wins
        );
        assert!(!parse("").unwrap().samples);
        assert!(parse("--retry-failure broken.json").unwrap().retry_failure);
        assert!(!parse("--replay complete.json").unwrap().retry_failure);
        let cases = opts.cases(&levels).unwrap();
        assert_eq!(cases.len(), 12);
        assert_eq!(cases[0].id, levels[1]);
        assert_eq!(cases[11].mode, Mode::Pvp4);
        assert_eq!(cases[11].seed, 17);
        for bad in ["--levels 0", "--levels 3"] {
            assert!(parse(bad).unwrap().cases(&levels).is_err());
        }
    }

    #[test]
    fn rejects_ambiguous_or_unbounded_runs() {
        assert_eq!(parse("--ticks 200000").unwrap().ticks, MAX_TICKS);
        for bad in [
            "--seeds 0,0",
            "--modes solo,solo",
            "--arenas --modes solo",
            "--arenas --require-wins",
            "--require-wins --modes pvp2",
            "--require-wins --replay file",
            "--modes unknown",
            "--policy unknown",
            "--policy mission --modes pvp2",
            "--policy mission --arenas",
            "--policy wingman --modes solo,coop2",
            "--policy wingman --replay file",
            "--workers 0",
            "--ticks 0",
            "--ticks 200001",
            "--replay file --seeds 42",
            "--replay file --out here",
            "--replay file --samples",
            "--retry-failure file --replay file",
            "--retry-failure file --require-wins",
            "--retry-failure file --levels all",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn continuous_campaign_must_start_at_the_first_portal() {
        assert!(
            parse("--continuous --policy mission --levels 1,2,3")
                .unwrap()
                .continuous
        );
        for flags in [
            "--levels 2",
            "--levels 1,3",
            "--levels all",
            "--levels 1 --samples",
            "--levels 1 --modes coop2",
            "--levels 1 --seeds 0,1",
            "--replay foo",
        ] {
            assert!(parse(&format!("--continuous --policy mission {flags}")).is_err());
        }
    }

    #[test]
    fn selects_a_multiplayer_roster_for_arenas() {
        assert_eq!(parse("--arenas").unwrap().modes, [Mode::Pvp4]);
        assert_eq!(parse("").unwrap().modes, [Mode::Solo]);
    }
}
