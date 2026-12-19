use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::str::FromStr;

fn read_table(name: &str) -> String {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(name);
    println!("cargo:rerun-if-changed={}", source.display());
    fs::read_to_string(&source).unwrap_or_else(|error| panic!("read {name}: {error}"))
}

fn data_rows(input: &str) -> impl Iterator<Item = &str> {
    input
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

fn parse_columns<T: FromStr, const N: usize>(row: &str) -> [T; N] {
    let mut fields = row.split('\t');
    let values = std::array::from_fn(|_| {
        fields
            .next()
            .and_then(|field| field.parse().ok())
            .unwrap_or_else(|| panic!("missing or invalid MC2 table column in {row:?}"))
    });
    assert!(
        fields.next().is_none(),
        "extra MC2 table columns in {row:?}"
    );
    values
}

fn generate_gameplay_constants() {
    // Keep the public constants available at their existing sim-core paths.
    let mut generated = String::from(
        r#"pub use sim_terrain_grid::SIN_16_16;
mod fixed_point_tables {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/fixed_point_tables.rs"));
}
pub use fixed_point_tables::{LEGACY_ATAN, LEGACY_SQRT_SEED};
"#,
    );

    let settings = read_table("flight/mc2_player_settings.tsv");
    let mut rows = data_rows(&settings);
    for environment in ["outdoor", "cave"] {
        let row = rows.next().expect("missing MC2 player settings row");
        let (name, fields) = row.split_once('\t').expect("player settings environment");
        assert_eq!(name, environment, "unexpected MC2 player settings row");
        let (index, words) = fields.split_once('\t').expect("player settings index");
        let index: usize = index.parse().expect("valid player settings index");
        let words = parse_columns::<i16, 10>(words);
        let name = name.to_ascii_uppercase();
        writeln!(
            generated,
            "pub const SOURCE_{name}_PLAYER_SETTINGS_INDEX: usize = {index};"
        )
        .unwrap();
        writeln!(
            generated,
            "pub const SOURCE_{name}_PLAYER_SETTINGS: [i16; 10] = {words:?};"
        )
        .unwrap();
    }
    assert!(rows.next().is_none(), "extra MC2 player settings rows");

    let spell_map = read_table("flight/mc2_spell_index_map.tsv");
    let mut rows = data_rows(&spell_map);
    let spell_families: [u8; 29] = std::array::from_fn(|index| {
        let [ui_index, family] = parse_columns(rows.next().expect("missing MC2 spell index row"));
        assert_eq!(usize::from(ui_index), index, "unexpected MC2 spell index");
        family
    });
    assert!(rows.next().is_none(), "extra MC2 spell index rows");
    writeln!(
        generated,
        "pub const SOURCE_SPELL_INDEX_MAP: [u8; 29] = {spell_families:?};"
    )
    .unwrap();

    let controls = read_table("flight/mc2_flight_controls.tsv");
    let mut rows = data_rows(&controls);
    for control in [
        "speed_step",
        "reverse_limit",
        "forward_limit",
        "recoil_step",
        "strafe_step",
        "strafe_minimum",
        "strafe_maximum",
        "strafe_decay_step",
    ] {
        let row = rows.next().expect("missing MC2 flight control row");
        let (name, value) = row
            .split_once('\t')
            .expect("MC2 flight control name and value");
        assert_eq!(name, control, "unexpected MC2 flight control");
        let value: i16 = value.parse().expect("valid MC2 flight control value");
        let name = name.to_ascii_uppercase();
        writeln!(generated, "pub const SOURCE_{name}: i16 = {value};").unwrap();
    }
    assert!(rows.next().is_none(), "extra MC2 flight control rows");

    let output = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("trig_table.rs");
    fs::write(output, generated).expect("write generated gameplay constants");
}

// Parse the shared MC2 table once at build time. Selection constants and the
// runtime flow catalog consume the same generated, indexed representation.
fn generate_mission_catalog() {
    let campaign = read_table("campaign/backend/runtime_catalog.tsv");
    let multiplayer = read_table("campaign/backend/multiplayer_catalog.tsv");
    let mut rows: [Option<(String, u8)>; 60] = std::array::from_fn(|_| None);
    let mut ids = std::collections::BTreeSet::new();
    for line in data_rows(&campaign).chain(data_rows(&multiplayer)) {
        let mut fields = line.split('\t');
        let index: usize = fields
            .next()
            .expect("mission index")
            .parse()
            .expect("valid mission index");
        let name = fields.next().expect("mission identity");
        let map_type: u8 = fields
            .next()
            .expect("mission map type")
            .parse()
            .expect("valid mission map type");
        assert!(
            fields.next().is_none() && matches!(index, 0..=24 | 30..=34 | 50..=59) && map_type <= 2,
            "invalid mission catalog row: {line}"
        );
        let mut segments = name.split('.');
        assert!(
            segments.next() == Some("level")
                && segments.next().is_some_and(valid_mission_segment)
                && segments.next().is_some_and(valid_mission_segment)
                && segments.next().is_none(),
            "invalid mission identity: {name}"
        );
        assert!(
            ids.insert(name.to_owned()),
            "duplicate mission identity: {name}"
        );
        assert!(
            rows[index].replace((name.to_owned(), map_type)).is_none(),
            "duplicate mission index: {index}"
        );
    }
    assert!(
        (0..60).all(|index| rows[index].is_some() == matches!(index, 0..=24 | 30..=34 | 50..=59)),
        "MC2 catalog must contain 25 ordinary, five secret and ten multiplayer missions"
    );
    let mut generated = String::from("pub(super) const ENTRIES: [Option<(&str, u8)>; 60] = [\n");
    for row in rows {
        match row {
            Some((name, map_type)) => {
                generated.push_str(&format!("    Some(({name:?}, {map_type})),\n"))
            }
            None => generated.push_str("    None,\n"),
        }
    }
    generated.push_str("];\n");

    let secret_source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/campaign/mc2_secret_portals.tsv");
    println!("cargo:rerun-if-changed={}", secret_source.display());
    let input = fs::read_to_string(&secret_source).expect("read MC2 secret portal associations");
    let mut origins = std::collections::BTreeSet::new();
    let mut destinations = std::collections::BTreeSet::new();
    let mut associations = Vec::new();
    for line in input
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let mut fields = line.split('\t');
        let origin: u16 = fields
            .next()
            .expect("secret origin")
            .parse()
            .expect("valid secret origin");
        let destination: u16 = fields
            .next()
            .expect("secret destination")
            .parse()
            .expect("valid secret destination");
        assert!(
            fields.next().is_none()
                && origin < 25
                && (30..=34).contains(&destination)
                && origins.insert(origin)
                && destinations.insert(destination),
            "invalid or duplicate MC2 secret association: {line}"
        );
        associations.push((origin, destination));
    }
    assert_eq!(
        associations.len(),
        5,
        "MC2 catalog requires five secret associations"
    );
    generated.push_str("pub(super) const SECRET_PORTALS: [(u16, u16); 5] = [\n");
    for (origin, destination) in associations {
        generated.push_str(&format!("    ({origin}, {destination}),\n"));
    }
    generated.push_str("];\n");
    let output =
        PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("mc2_mission_catalog.rs");
    fs::write(output, generated).expect("write generated MC2 mission catalog");
}

/// Read track IDs and their ten pairs of CD-frame offsets and lengths.
fn generate_speech_tracks() {
    let input = read_table("campaign/mc2_speech_tracks.tsv");
    let mut rows = data_rows(&input);
    let mut generated = String::from("[\n");
    for id in 1..=28 {
        let words = parse_columns::<u16, 21>(rows.next().expect("missing MC2 speech track"));
        assert_eq!(words[0], id, "unexpected MC2 speech track ID");
        let segments: [(u16, u16); 10] =
            std::array::from_fn(|index| (words[1 + 2 * index], words[2 + 2 * index]));
        writeln!(
            generated,
            "    SpeechTrack {{ id: {id}, segments: {segments:?} }},"
        )
        .unwrap();
    }
    assert!(rows.next().is_none(), "extra MC2 speech tracks");
    generated.push_str("]\n");
    let output =
        PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("mc2_speech_tracks.rs");
    fs::write(output, generated).expect("write MC2 speech tracks");
}

fn valid_mission_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn main() {
    if env::var_os("CARGO_FEATURE_MC2").is_some() {
        generate_mission_catalog();
        generate_speech_tracks();
    }
    generate_gameplay_constants();
}
