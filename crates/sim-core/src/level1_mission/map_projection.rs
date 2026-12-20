//! Project opening mission objectives and actors onto the map.

use super::{
    LEVEL1_FIRST_WAYPOINT, LEVEL1_SECOND_WAYPOINT, Level1MissionState, MISSION_ACTOR_CLASS,
};
use crate::campaign::mc2_rules::archer::ARCHER_MODEL;
use crate::campaign::mc2_rules::firefly::FIREFLY_MODEL;
use crate::presentation::minimap::{
    MINIMAP_MAX_MARKS, MinimapMarks, minimap_objective_arrow, minimap_objective_distance,
    minimap_project_rect,
};
use crate::{FlightState, Position};

impl Level1MissionState {
    /// Reproduce the Level 1 branch of `DrawMinimapMarks_64A10` at the
    /// source 128x128 minimap resolution.
    ///
    /// Aperture rejection remains a presentation responsibility because the
    /// scanline mask is owned by HSPRN/TABLESN cache data. Target selection,
    /// source ordering, wrapped distance, blink gates, arrow placement and
    /// arrow vertices stay in the deterministic simulation.
    #[must_use]
    pub fn minimap_marks(&self, player: &FlightState) -> MinimapMarks {
        self.minimap_marks_for_view(player, 128, 128, 256)
    }

    /// Source `DrawMinimapMarks_644F0` projection for the fixed full-map
    /// 191x200 terrain pane after VGA1 doubles scaling 204 to 408.
    #[must_use]
    pub fn map_marks(&self, player: &FlightState) -> MinimapMarks {
        self.minimap_marks_for_view(player, 191, 200, 408)
    }

    pub(super) fn minimap_marks_for_view(
        &self,
        player: &FlightState,
        width: i32,
        height: i32,
        scaling: i32,
    ) -> MinimapMarks {
        const RED: u8 = 119;
        const GOLD: u8 = 184;
        const FIXED_HELP: u8 = 0x51;
        const ENTITY_HELP: u8 = 0x52;

        let mut result = MinimapMarks {
            mark_pulse: player.tick & 3 == 0,
            ..MinimapMarks::default()
        };
        let mut targets = Vec::<(Position, u8, u8)>::new();
        let mut arrow_target = None;
        let mut nearest_distance = u32::MAX;

        match self.current_stage {
            0 => {
                targets.push((LEVEL1_FIRST_WAYPOINT, GOLD, FIXED_HELP));
                arrow_target = Some(LEVEL1_FIRST_WAYPOINT);
            }
            1 => {
                targets.push((LEVEL1_SECOND_WAYPOINT, GOLD, FIXED_HELP));
                arrow_target = Some(LEVEL1_SECOND_WAYPOINT);
            }
            2 | 4 => {
                let wanted_model = if self.current_stage == 2 {
                    ARCHER_MODEL
                } else {
                    FIREFLY_MODEL
                };
                let mut actors = self
                    .actors
                    .iter()
                    .filter(|actor| {
                        actor.active
                            && actor.class == MISSION_ACTOR_CLASS
                            && actor.model == wanted_model
                            && actor.life >= 0
                            && !matches!(actor.action, 180 | 232 | 234)
                    })
                    .collect::<Vec<_>>();
                actors.sort_by_key(|actor| actor.source_entity_index);
                for actor in actors {
                    targets.push((actor.position, RED, ENTITY_HELP));
                    let distance = minimap_objective_distance(player.position, actor.position);
                    if distance < nearest_distance {
                        nearest_distance = distance;
                        arrow_target = Some(actor.position);
                    }
                }
            }
            3 => {}
            _ => {
                let mut switches = self
                    .actors
                    .iter()
                    .filter(|actor| {
                        actor.active && actor.class == 11 && actor.model == 12 && actor.life >= 0
                    })
                    .collect::<Vec<_>>();
                switches.sort_by_key(|actor| actor.source_entity_index);
                arrow_target = switches.first().map(|actor| actor.position);
            }
        }

        assert!(
            targets.len() <= MINIMAP_MAX_MARKS,
            "qualified Level 1 objective mark extent"
        );
        for (ordinal, (target, colour, help_selector)) in targets.iter().enumerate() {
            let (x, y) = minimap_project_rect(player, *target, width, height, scaling);
            result.mark_x[ordinal] = x;
            result.mark_y[ordinal] = y;
            result.mark_colour[ordinal] = *colour;
            result.mark_help_selector[ordinal] = *help_selector;
        }
        result.mark_count = u8::try_from(targets.len()).expect("Level 1 mark extent fits u8");

        if let Some(target) = arrow_target {
            result.arrow_xy = minimap_objective_arrow(player, target, width, height, scaling);
            result.arrow_valid = true;
            result.arrow_visible = player.tick & 0x40 != 0 && ((player.tick / 6) & 1) != 0;
        }

        result
    }
}
