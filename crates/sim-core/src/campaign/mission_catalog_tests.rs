//! Compatibility of the original mission and source-effect bindings.

use super::{
    backend::mc2_runtime_flow, mc2_level_definition::required_package_objective_ids,
    mission_catalog::map_type, spec::CampaignSelection,
};
use crate::{
    level_definition::EffectKind,
    world::effects::{source_kind, source_model},
};

#[test]
fn source_map_types_preserve_all_selection_identities() {
    let ordinary = [
        1, 0, 0, 2, 0, 2, 1, 2, 0, 1, 1, 2, 0, 1, 2, 2, 0, 1, 1, 0, 2, 1, 0, 2, 1,
    ];
    for (index, expected) in ordinary.into_iter().enumerate() {
        assert_eq!(map_type(index as u16), Some(expected));
    }
    for (index, expected) in [(30, 2), (31, 1), (32, 2), (33, 2), (34, 0)] {
        assert_eq!(map_type(index), Some(expected));
    }
    assert_eq!(map_type(25), None);
    assert_eq!(map_type(35), None);
}

#[test]
fn package_witnesses_preserve_opening_and_cave_admission() {
    let ids = |level, cave| {
        required_package_objective_ids(level, cave)
            .unwrap()
            .into_iter()
            .map(|id| id.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(1, false),
        [
            "objective.reach.foot_of_spire",
            "objective.clear.spire_archers"
        ]
    );
    assert_eq!(
        ids(2, false),
        [
            "objective.defeat.nyphur",
            "objective.reach.payahandra_ruins"
        ]
    );
    assert_eq!(
        ids(3, false),
        [
            "objective.clear.guardian_dragons",
            "objective.charge.reveal_entrance"
        ]
    );
    assert_eq!(
        ids(4, true),
        ["objective.campaign.task_1", "objective.campaign.task_2"]
    );
    assert!(ids(4, false).is_empty());
    assert!(ids(5, true).is_empty());
    assert!(ids(31, true).is_empty());
}

#[test]
fn opening_and_cave_flow_reject_levels_missing_package_witnesses() {
    let empty = sim_definition::adapter::build_level_definition(vec![], vec![], vec![])
        .expect("empty semantic definition is valid");
    for selection in [
        CampaignSelection::LEVEL1,
        CampaignSelection::LEVEL2,
        CampaignSelection::LEVEL3,
    ] {
        assert!(mc2_runtime_flow(selection, &empty, false).is_err());
    }
    assert!(mc2_runtime_flow(CampaignSelection::ordinary(4).unwrap(), &empty, true).is_err());
}

#[test]
fn imported_effects_and_constructed_children_share_source_models() {
    let expected = [
        (0, EffectKind::Impact),
        (1, EffectKind::RadialExplosion),
        (2, EffectKind::Expiry),
        (3, EffectKind::ShortVisual),
        (4, EffectKind::DormantGroundMarker),
        (5, EffectKind::Ash),
        (6, EffectKind::GroundFire),
        (7, EffectKind::ImmediateVisual),
        (13, EffectKind::Smoke),
        (14, EffectKind::DarkSmoke),
        (16, EffectKind::BurningDebris),
        (18, EffectKind::Eruption),
        (19, EffectKind::EruptionSmoke),
        (23, EffectKind::LightningEndpoint),
        (38, EffectKind::LightningStorm),
        (60, EffectKind::AmbientSmoke),
        (70, EffectKind::PossessionContact),
        (76, EffectKind::FireSpheres),
        (87, EffectKind::FadingSmoke),
    ];
    for (model, kind) in expected {
        assert_eq!(source_kind(model), Some(kind));
        assert_eq!(source_model(kind), model);
    }
    for model in [8, 9, 10, 91, 255] {
        assert_eq!(source_kind(model), None);
    }
}

#[test]
fn world_kinds_share_import_and_reset_mapping_without_broadening_action_gates() {
    use super::mc2_level_definition::Mc2LevelDefinition as Mc2;
    use crate::level_definition::{
        FieldKind, ItemKind, LevelEntityKind, MechanicKind, SceneryKind,
    };

    let wind = MechanicKind::Field {
        kind: FieldKind::Wind,
    };
    assert_eq!(
        Mc2::authored_kind(10, 22),
        Some(LevelEntityKind::Mechanic(wind))
    );
    assert_eq!(Mc2::mechanic_for_reset_selector(10, 22, 22), Some(wind));
    assert_eq!(Mc2::mechanic_for_reset_selector(10, 22, 23), None);
    assert_eq!(Mc2::mechanic_for_reset_selector(10, 278, 22), None);
    assert_eq!(
        Mc2::authored_kind(2, 6),
        Some(LevelEntityKind::Scenery(SceneryKind::Mushroom))
    );
    assert_eq!(
        Mc2::scenery_for_reset_selector(2, 6, 18),
        Some(SceneryKind::Mushroom)
    );
    assert_eq!(
        Mc2::scenery_for_reset_selector(2, 6, 19),
        Some(SceneryKind::Mushroom)
    );
    assert_eq!(Mc2::scenery_for_reset_selector(2, 6, 20), None);
    assert_eq!(
        Mc2::authored_kind(10, 91),
        Some(LevelEntityKind::Item(ItemKind::RewardJar))
    );
    assert_eq!(
        Mc2::authored_kind(14, 0),
        Some(LevelEntityKind::Item(ItemKind::PassiveItem))
    );
}

#[test]
fn network_maps_have_independent_one_match_flows() {
    let empty = sim_definition::adapter::build_level_definition(vec![], vec![], vec![]).unwrap();
    for index in 50..60 {
        let selection = CampaignSelection::multiplayer(index).unwrap();
        let flow = mc2_runtime_flow(selection, &empty, false).unwrap();
        assert_eq!(flow.bound_level_id(), flow.entry_level_id());
        assert_eq!(flow.entries().len(), 1);
        assert!(flow.secret_entries().is_empty());
        assert!(CampaignSelection::ordinary(selection.external_level).is_none());
    }
    assert!(CampaignSelection::multiplayer(49).is_none());
    assert!(CampaignSelection::multiplayer(60).is_none());
}

#[test]
#[ignore = "requires the 10 private retail network records"]
fn installed_network_maps_bind_starts_mana_castles_creatures_and_spells() {
    use super::spec::MultiplayerLevel;
    use std::{collections::BTreeSet, path::PathBuf};
    let root = std::env::var_os("MC2_MULTIPLAYER_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/installed/mc2/multiplayer")
        });
    let spheres = [38, 0, 14, 70, 34, 114, 0, 66, 0, 21];
    for (i, expected) in spheres.into_iter().enumerate() {
        let index = 50 + i;
        let (name, _) = super::mission_catalog::ENTRIES[index].unwrap();
        let map = MultiplayerLevel::open(&root.join(name)).unwrap();
        assert_eq!(map.selection.internal_level as usize, index);
        assert_eq!(
            map.starts
                .map(|p| (p.x, p.y))
                .into_iter()
                .collect::<BTreeSet<_>>()
                .len(),
            8
        );
        assert_eq!(
            map.placements
                .iter()
                .filter(|p| (p.kind, p.subtype) == (10, 39))
                .count(),
            expected
        );
        assert!(map.placements.iter().any(|p| p.kind == 5));
        match index {
            55 => assert_eq!(map.initial_castle_stages, [0, 2, 0, 0, 0, 0, 0, 0]),
            57 => assert_eq!(map.initial_castle_stages, [0, 3, 0, 0, 0, 0, 0, 0]),
            _ => assert_eq!(map.initial_castle_stages, [0; 8]),
        }
        if index == 50 {
            assert_eq!((map.starts[0].x >> 8, map.starts[0].y >> 8), (82, 50));
            assert_eq!(map.starting_spell_families, [3]);
        }
    }
}
