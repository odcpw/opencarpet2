//! Shared world generation for the authored package and the headless demo.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sim_ai_policy::{
    ACTION_HEADS, ACTION_LOGITS, AiBotController, AiPersonality, AiSkillTier, OBS_DIM,
    QuantizedMlpPolicy, SquadOrder,
};
use sim_core::authored_world::combinators::evaluate_spell_combinator;
use sim_core::authored_world::procedural::{
    GeneratedProceduralWorld, ProceduralHazard, ProceduralPoi, ProceduralPoiKind,
    generate_procedural_world,
};
use sim_core::voxel_world::{Grid, Point, SpatialVolumeId, Volume, VoxelWorld};
use sim_core::{FlightProfile, FlightState, FlightWorld, PlayerCommand, Position, Tile, step_turn};
use std::process::ExitCode;

const RUN_SPEC: &str = include_str!("../../../games/sky-citadel/run_spec.json");
const USAGE: &str = "usage: sim-cli sky-citadel-demo --seed <u64> --players <1..=4> --ticks <positive u64> --order <escort|gather_mana|attack_target|defend_castle>";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Squadron {
    wingman: BotSpec,
    rival: BotSpec,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BotSpec {
    personality: AiPersonality,
    skill: AiSkillTier,
    #[serde(default)]
    order: SquadOrder,
}

struct Options {
    seed: u64,
    players: u8,
    ticks: u64,
    order: SquadOrder,
}

#[derive(Debug, Serialize)]
struct Receipt {
    world_sha256: String,
    combo_triggered: Option<String>,
    ticks: u64,
    wingman_order: SquadOrder,
    wingman_digest: String,
    rival_digest: String,
}

pub(crate) fn run(args: impl Iterator<Item = String>) -> ExitCode {
    let args = args.collect::<Vec<_>>();
    if args == ["--help"] {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let result = if args == ["--world-data"] {
        world_data()
    } else {
        let options = match parse_options(&args) {
            Ok(options) => options,
            Err(error) => {
                eprintln!("{error}\n{USAGE}");
                return ExitCode::from(2);
            }
        };
        simulate(&options)
            .and_then(|receipt| serde_json::to_value(receipt).map_err(|error| error.to_string()))
    };
    match result {
        Ok(data) => {
            println!("{data}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Sky Citadel: {error}");
            ExitCode::FAILURE
        }
    }
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut values = std::collections::BTreeMap::new();
    for pair in args.chunks(2) {
        let [flag, value] = pair else {
            return Err("missing argument value".into());
        };
        if !matches!(
            flag.as_str(),
            "--seed" | "--players" | "--ticks" | "--order"
        ) {
            return Err(format!("unknown option {flag}"));
        }
        if values.insert(flag.as_str(), value).is_some() {
            return Err(format!("duplicate option {flag}"));
        }
    }
    let value = |flag| values.get(flag).ok_or_else(|| format!("missing {flag}"));
    let seed = value("--seed")?.parse().map_err(|_| "invalid --seed")?;
    let players = value("--players")?
        .parse()
        .map_err(|_| "invalid --players")?;
    let ticks = value("--ticks")?.parse().map_err(|_| "invalid --ticks")?;
    let order = serde_json::from_value(json!(value("--order")?)).map_err(|_| "invalid --order")?;
    if !(1..=4).contains(&players) || ticks == 0 || order == SquadOrder::None {
        return Err("expected 1–4 players, positive ticks, and a wingman order".into());
    }
    Ok(Options {
        seed,
        players,
        ticks,
        order,
    })
}

fn run_spec() -> Result<Value, String> {
    serde_json::from_str(RUN_SPEC).map_err(|error| error.to_string())
}

fn generate(spec: Value) -> Result<GeneratedProceduralWorld, String> {
    let spec = serde_json::from_value(spec).map_err(|error| error.to_string())?;
    Ok(generate_procedural_world(&spec)?)
}

fn world_data() -> Result<Value, String> {
    let spec = run_spec()?;
    let world = generate(spec["procedural_world"].clone())?;
    let spawn = world.pois[0];
    let start = start_at(&world, spawn);
    let water: Vec<_> = world
        .hazards
        .iter()
        .map(|hazard| u8::from(*hazard == ProceduralHazard::Water))
        .collect();
    Ok(json!({
        "run_spec": spec,
        "heightmap": world.heightmap,
        "water": water,
        "player_start": {"x": start.x, "y": start.y, "z": start.z, "yaw": 0, "pitch": 0},
        "relay": {"x": spawn.x, "y": (spawn.y + world.grid_size - 7) % world.grid_size},
    }))
}

fn simulate(options: &Options) -> Result<Receipt, String> {
    let mut spec = run_spec()?;
    spec["procedural_world"]["seed"] = json!(options.seed);
    let world = generate(spec["procedural_world"].clone())?;
    let squad: Squadron =
        serde_json::from_value(spec["ai"].clone()).map_err(|error| error.to_string())?;
    let catalog = serde_json::from_value(spec["spell_combinators"].clone())
        .map_err(|error| error.to_string())?;
    let fire_wall = serde_json::from_str(r#""fire_wall""#).map_err(|error| error.to_string())?;
    let whirlwind = serde_json::from_str(r#""whirlwind""#).map_err(|error| error.to_string())?;
    let poi = |kind| {
        world
            .pois
            .iter()
            .find(|poi| poi.kind == kind)
            .copied()
            .ok_or("missing sortie POI")
    };
    let spawn = start_at(&world, poi(ProceduralPoiKind::CitadelSpawn)?);
    let nest = start_at(&world, poi(ProceduralPoiKind::EnemyNest)?);
    let fort = start_at(&world, poi(ProceduralPoiKind::FortFootprint)?);
    let target = Point {
        x: i32::from(fort.x),
        y: i32::from(fort.y),
        z: i32::from(fort.z) - 672,
    };
    let grid = Grid {
        origin: Point {
            x: target.x - 64,
            y: target.y - 64,
            z: target.z - 96,
        },
        cell_size: 32,
        dimensions: [4, 4, 6],
    };
    let cells = (0..6).flat_map(|z| {
        (0..4).flat_map(move |y| {
            (0..4).filter_map(move |x| {
                (z == 0 || z == 5 || x == 0 || x == 3 || y == 0 || y == 3).then_some([x, y, z])
            })
        })
    });
    let fort_volume = Volume::building(1, grid, cells)?;
    let mut terrain = VoxelWorld::chunked(1, vec![fort_volume], &world.heightmap, None, false)?;

    let mut players = (0..options.players)
        .map(|slot| flight(u16::from(slot) + 1, spawn, u16::from(slot) * 96))
        .collect::<Vec<_>>();
    let mut wingman = Bot::new(squad.wingman, flight(5, spawn, 384), options.seed);
    wingman.controller.set_squad_order(options.order);
    let mut rival = Bot::new(squad.rival, flight(6, nest, 0), !options.seed);
    let mut combo_triggered = None;
    for tick in 1..=options.ticks {
        // The opening sortie script gives both elemental cast inputs to the squad lead.
        let player_flags = if tick == 1 { 0x31 } else { 1 };
        if player_flags & 0x30 == 0x30 {
            let recipe = evaluate_spell_combinator(&catalog, fire_wall, whirlwind, tick, None)
                .ok_or("opening elemental combo is missing")?;
            let radius = i32::try_from(64 * u64::from(recipe.radius_multiplier_milli) / 1000)
                .map_err(|_| "combo radius exceeds world bounds")?;
            let edit = terrain.remove_sphere(target, radius)?;
            if edit
                .removed
                .iter()
                .any(|cell| cell.volume == SpatialVolumeId::Building(1))
            {
                combo_triggered = Some(recipe.id.clone());
            }
        }
        let arena = Arena {
            world: &world,
            terrain: &terrain,
        };
        let lead = players[0].position;
        let wingman_position = wingman.flight.position;
        wingman.step(&arena, lead, options.players)?;
        rival.step(&arena, wingman_position, options.players)?;
        for player in &mut players {
            let command = PlayerCommand {
                flags: 1,
                ..Default::default()
            };
            step_turn(player, command, FlightProfile::OUTDOOR, &arena);
        }
    }
    Ok(Receipt {
        world_sha256: world.spec_hash,
        combo_triggered,
        ticks: wingman.flight.tick,
        wingman_order: wingman.controller.squad_order(),
        wingman_digest: digest(&wingman.controller),
        rival_digest: digest(&rival.controller),
    })
}

fn start_at(world: &GeneratedProceduralWorld, poi: ProceduralPoi) -> Position {
    let cell = usize::from(poi.y) * usize::from(world.grid_size) + usize::from(poi.x);
    Position {
        x: poi.x << 8,
        y: poi.y << 8,
        z: i16::from(world.heightmap[cell]) * 32 + 768,
    }
}

fn flight(entity_index: u16, mut position: Position, offset: u16) -> FlightState {
    position.x = position.x.wrapping_add(offset);
    FlightState {
        entity_index,
        position,
        ..Default::default()
    }
}

struct Arena<'a> {
    world: &'a GeneratedProceduralWorld,
    terrain: &'a VoxelWorld,
}

impl FlightWorld for Arena<'_> {
    fn ground_height(&self, position: Position) -> i16 {
        let height = self
            .terrain
            .terrain_height(i32::from(position.x), i32::from(position.y))
            .expect("the chunked archipelago covers the flight map");
        i16::try_from(height).expect("archipelago ground fits the flight altitude range")
    }

    fn ceiling_height(&self, _: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, position: Position) -> u32 {
        let cell = usize::from(position.y >> 8) * 256 + usize::from(position.x >> 8);
        u32::from(self.world.hazards[cell] == ProceduralHazard::Water)
    }

    fn angle_flags(&self, _: Tile) -> u8 {
        0
    }
}

struct Bot {
    flight: FlightState,
    controller: AiBotController,
    entropy: u64,
}

impl Bot {
    fn new(spec: BotSpec, flight: FlightState, seed: u64) -> Self {
        let policy = QuantizedMlpPolicy::builtin_seed_policy(spec.personality);
        let mut controller = AiBotController::new(policy, spec.skill);
        controller.set_squad_order(spec.order);
        Self {
            flight,
            controller,
            entropy: seed,
        }
    }

    fn step(&mut self, arena: &Arena<'_>, contact: Position, players: u8) -> Result<(), String> {
        let position = self.flight.position;
        let relative = |value: u16, origin| {
            i8::try_from(value.wrapping_sub(origin).cast_signed() / 256)
                .expect("wrapped displacement fits a signed tile offset")
        };
        let mut observation = [0_i8; OBS_DIM];
        observation[..5].copy_from_slice(&[
            relative(contact.x, position.x),
            relative(contact.y, position.y),
            i8::try_from(self.flight.actual_speed.clamp(-127, 127)).expect("clamped speed"),
            if arena.material_mask(position) == 0 {
                0
            } else {
                127
            },
            i8::try_from(players * 24).expect("one to four players"),
        ]);

        // This sortie gives bots movement and steering. The scripted squad lead
        // owns the opening spell loadout, so all other heads admit only neutral.
        let mut mask = [true; ACTION_LOGITS];
        let movement_logits = ACTION_HEADS[..4].iter().sum::<usize>();
        let mut offset = movement_logits;
        for size in &ACTION_HEADS[4..] {
            mask[offset + 1..offset + size].fill(false);
            offset += size;
        }
        let rng = std::array::from_fn(|_| {
            self.entropy = self
                .entropy
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (self.entropy >> 32) as u32
        });
        let command = self.controller.step(&observation, &mask, rng)?;
        step_turn(&mut self.flight, command, FlightProfile::OUTDOOR, arena);
        Ok(())
    }
}

fn digest(controller: &AiBotController) -> String {
    use std::fmt::Write as _;
    let mut digest = String::from("sha256:");
    for byte in controller.digest() {
        write!(digest, "{byte:02x}").expect("writing to a String is infallible");
    }
    digest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipts_replay_and_change_with_squad_orders() {
        let mut options = Options {
            seed: 42,
            players: 2,
            ticks: 24,
            order: SquadOrder::Escort,
        };
        let receipt = simulate(&options).unwrap();
        let bytes = serde_json::to_vec(&receipt).unwrap();
        assert_eq!(
            bytes,
            serde_json::to_vec(&simulate(&options).unwrap()).unwrap()
        );
        assert_eq!(receipt.combo_triggered.as_deref(), Some("fire_tornado"));
        assert_eq!(receipt.ticks, options.ticks);
        for order in [
            SquadOrder::GatherMana,
            SquadOrder::AttackTarget,
            SquadOrder::DefendCastle,
        ] {
            options.order = order;
            let changed = simulate(&options).unwrap();
            assert_eq!(changed.world_sha256, receipt.world_sha256);
            assert_ne!(changed.wingman_digest, receipt.wingman_digest);
            assert_ne!(serde_json::to_vec(&changed).unwrap(), bytes);
        }
    }
}
