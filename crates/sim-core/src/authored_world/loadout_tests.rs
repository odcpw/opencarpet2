use super::*;

#[test]
fn old_loadout_json_roundtrips_and_menu_routes_by_kind() {
    // Captured wire shape, including a pending Heal charge and a selected Heal.
    let old = r#"{"fireball":{"slot":0,"tier":0,"unlocked":0,"hands":1,"mark":"none","holder":null},"cost_override":200,"cooldown":3,"heal":{"slot":5,"tier":0,"unlocked":0,"hands":2,"mark":"right","holder":null},"heal_state":{"active":0,"presentation_timer":0,"pending_mana":-100},"selected_heal":true}"#;
    let mut loadout: AuthoredLoadout = serde_json::from_str(old).unwrap();
    assert_eq!(serde_json::to_string(&loadout).unwrap(), old);
    let spells = loadout.observations(1000, true);
    assert_eq!(spells.len(), 2);
    assert_eq!(spells[0].id.as_str(), "spell.fireball");
    assert_eq!(spells[0].mana_cost, 200);
    assert!(spells[1].selected);
    assert_eq!(spells[1].hand, SpellHand::Right);

    loadout
        .apply_menu(PlayerCommand {
            opcode: ASSIGN_LEFT,
            argument_1: 5,
            argument_2: 0,
            ..Default::default()
        })
        .unwrap();
    let spells = loadout.observations(1000, true);
    assert_eq!(spells[0].hand, SpellHand::None);
    assert_eq!(spells[1].hand, SpellHand::Both);
    loadout
        .apply_menu(PlayerCommand {
            opcode: SELECT,
            argument_1: 0,
            ..Default::default()
        })
        .unwrap();
    assert!(loadout.observations(1000, true)[0].selected);
    let mut mana = 1000;
    loadout.settle_heal(&mut mana);
    assert_eq!(mana, 900);
}

#[test]
fn legacy_fireball_only_json_keeps_optional_fields_absent() {
    let old = r#"{"fireball":{"slot":0,"tier":0,"unlocked":0,"hands":3,"mark":"none","holder":null},"cost_override":null,"cooldown":0}"#;
    let loadout: AuthoredLoadout = serde_json::from_str(old).unwrap();
    assert_eq!(serde_json::to_string(&loadout).unwrap(), old);
}
