use crate::native_world::{EntitySnapshot, Mc2Simulation};

impl Mc2Simulation {
    /// Borrow the canonical campaign carrier.
    pub fn field_palette(&self) -> &crate::world::fields::palette::Palette {
        &self.session.state.live.arena.fields.palette
    }

    pub(crate) fn bind_source_brightness(&mut self, brightness: u8) {
        self.session
            .state
            .live
            .arena
            .fields
            .palette
            .bind_source_brightness(brightness);
    }

    pub(crate) fn request_source_brightness(&mut self, brightness: u8) {
        self.session
            .state
            .live
            .arena
            .fields
            .palette
            .request_brightness(brightness);
    }

    pub(crate) fn source_speed_index(&self) -> u8 {
        self.session.state.live.core.context.source_speed_index
    }

    pub(crate) fn apply_process_speed_index(&mut self, value: u8) {
        self.session.state.live.core.context.source_speed_index = value;
    }

    pub(crate) fn source_speed_action(
        &mut self,
        secondary: bool,
    ) -> std::result::Result<bool, String> {
        use crate::native_world::creatures::player_lifecycle::notifications::PlayerLifeNoticeKind;
        let live = &mut self.session.state.live;
        let entity = live.core.state.entity_index;
        let slot = usize::from(live.core.runtime.local_player_slot);
        if entity == 0
            || live
                .arena
                .entities
                .get(usize::from(entity))
                .is_none_or(|actor| !actor.active || actor.life < 0)
            || live
                .core
                .players
                .get(slot)
                .is_none_or(|player| player.entity_index != entity)
        {
            return Ok(false);
        }
        let speed = if live.core.context.source_speed_index != 0 {
            0
        } else {
            1 + u8::from(secondary)
        };
        let player = &mut live.core.players[slot];
        live.player_lifecycle_notifications
            .publish(
                player.player_color_index(),
                entity,
                match speed {
                    0 => PlayerLifeNoticeKind::GameSpeedNormal,
                    1 => PlayerLifeNoticeKind::GameSpeedFast,
                    _ => PlayerLifeNoticeKind::GameSpeedSuperFast,
                },
                50,
            )
            .map_err(|error| error.to_string())?;
        live.core.context.source_speed_index = speed;
        if speed != 0 {
            player.set_roll_0x155(0);
            player.set_pitch_0x157(0);
            live.core.state.roll_accumulator = 0;
            live.core.state.pitch_accumulator = 0;
        }
        Ok(true)
    }

    pub fn field_source_rows(&self) -> Vec<EntitySnapshot> {
        self.session.state.live.arena.fields.source_rows()
    }
}
