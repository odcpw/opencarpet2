#[test]
fn marker_stone_help_survives_both_source_blink_cadences() {
    use crate::presentation::minimap::{
        MinimapEntityInput, map_entity_command, minimap_entity_command,
        minimap_entity_command_with_visibility,
    };
    let marker = MinimapEntityInput {
        source_slot: 220,
        class: 2,
        model: 1,
        active: true,
        ..MinimapEntityInput::default()
    };
    let mut player = crate::FlightState::default();
    for tick in 0..12 {
        player.tick = tick;
        for full_map in [false, true] {
            let (command, visible) =
                minimap_entity_command_with_visibility(&player, marker, full_map).unwrap();
            let expected = if full_map {
                tick / 2 & 1 != 0
            } else {
                tick / 3 & 1 != 0
            };
            assert_eq!(
                (command.source_slot, command.help_selector, visible),
                (220, 27, expected)
            );
            let rendered = if full_map {
                map_entity_command(&player, marker)
            } else {
                minimap_entity_command(&player, marker)
            };
            assert_eq!(rendered.is_some(), expected);
        }
    }
}
