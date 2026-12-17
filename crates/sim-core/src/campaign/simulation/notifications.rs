use crate::native_world::Mc2Simulation;

impl Mc2Simulation {
    pub(crate) fn player_lifecycle_notifications(
        &self,
    ) -> &crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications{
        &self.session.state.live.player_lifecycle_notifications
    }

    pub(crate) fn present_player_lifecycle_notifications(&mut self, visible: bool) {
        self.session
            .state
            .live
            .player_lifecycle_notifications
            .presentation_frame(visible);
    }

    pub(crate) fn publish_display_notice(
        &mut self,
        minimap: bool,
    ) -> std::result::Result<(), String> {
        use crate::native_world::creatures::player_lifecycle::notifications::PlayerLifeNoticeKind;
        let live = &mut self.session.state.live;
        let color = live.shared_spells.local_player().player_color_index();
        live.player_lifecycle_notifications
            .publish(
                color,
                live.core.state.entity_index,
                if minimap {
                    PlayerLifeNoticeKind::IconsMapVisible
                } else {
                    PlayerLifeNoticeKind::IconsMapHidden
                },
                50,
            )
            .map_err(|error| error.to_string())
    }

    pub(crate) fn publish_panel_transparency_notice(
        &mut self,
        opaque: bool,
    ) -> std::result::Result<(), String> {
        use crate::native_world::creatures::player_lifecycle::notifications::PlayerLifeNoticeKind;
        let live = &mut self.session.state.live;
        let color = live.shared_spells.local_player().player_color_index();
        live.player_lifecycle_notifications
            .publish(
                color,
                live.core.state.entity_index,
                if opaque {
                    PlayerLifeNoticeKind::PanelTransparencyOff
                } else {
                    PlayerLifeNoticeKind::PanelTransparencyOn
                },
                50,
            )
            .map_err(|error| error.to_string())
    }

    pub(crate) fn publish_flat_shading_notice(
        &mut self,
        enabled: bool,
    ) -> std::result::Result<(), String> {
        use crate::native_world::creatures::player_lifecycle::notifications::PlayerLifeNoticeKind;
        let live = &mut self.session.state.live;
        let color = live.shared_spells.local_player().player_color_index();
        live.player_lifecycle_notifications
            .publish(
                color,
                live.core.state.entity_index,
                if enabled {
                    PlayerLifeNoticeKind::FlatShadingOn
                } else {
                    PlayerLifeNoticeKind::FlatShadingOff
                },
                50,
            )
            .map_err(|error| error.to_string())
    }

    pub(crate) fn publish_player_names_notice(
        &mut self,
        visible: bool,
    ) -> std::result::Result<(), String> {
        use crate::native_world::creatures::player_lifecycle::notifications::PlayerLifeNoticeKind;
        let live = &mut self.session.state.live;
        let color = live.shared_spells.local_player().player_color_index();
        live.player_lifecycle_notifications
            .publish(
                color,
                live.core.state.entity_index,
                if visible {
                    PlayerLifeNoticeKind::PlayerNamesOn
                } else {
                    PlayerLifeNoticeKind::PlayerNamesOff
                },
                50,
            )
            .map_err(|error| error.to_string())
    }

    pub(crate) fn prepare_graphics_notice(&self,action:crate::game_runtime::SourceGraphicsAction,enabled:bool)
        -> std::result::Result<crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,String>
    {
        use crate::game_runtime::SourceGraphicsAction;
        use crate::native_world::creatures::player_lifecycle::notifications::PlayerLifeNoticeKind;
        let live = &self.session.state.live;
        let kind = match (action, enabled) {
            (SourceGraphicsAction::Reflections, true) => PlayerLifeNoticeKind::ReflectionsOn,
            (SourceGraphicsAction::Reflections, false) => PlayerLifeNoticeKind::ReflectionsOff,
            (SourceGraphicsAction::Shadows, true) => PlayerLifeNoticeKind::ShadowsOn,
            (SourceGraphicsAction::Shadows, false) => PlayerLifeNoticeKind::ShadowsOff,
            (SourceGraphicsAction::Sky, true) => PlayerLifeNoticeKind::SkyOn,
            (SourceGraphicsAction::Sky, false) => PlayerLifeNoticeKind::SkyOff,
            (SourceGraphicsAction::DynamicLighting, true) => {
                PlayerLifeNoticeKind::DynamicLightingOn
            }
            (SourceGraphicsAction::DynamicLighting, false) => {
                PlayerLifeNoticeKind::DynamicLightingOff
            }
        };
        let mut notices = live.player_lifecycle_notifications.clone();
        notices
            .publish(
                live.shared_spells.local_player().player_color_index(),
                live.core.state.entity_index,
                kind,
                50,
            )
            .map_err(|error| error.to_string())?;
        Ok(notices)
    }

    pub(crate) fn commit_graphics_notice(
        &mut self,
        notices:crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,
    ) {
        self.session.state.live.player_lifecycle_notifications = notices;
    }

    pub(crate) fn prepare_help_mode_notice(&self, enabled: bool)
        -> std::result::Result<crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications, String>
    {
        use crate::native_world::creatures::player_lifecycle::notifications::PlayerLifeNoticeKind;
        let live = &self.session.state.live;
        let mut notices = live.player_lifecycle_notifications.clone();
        notices
            .publish(
                live.shared_spells.local_player().player_color_index(),
                live.core.state.entity_index,
                if enabled {
                    PlayerLifeNoticeKind::HelpModeOn
                } else {
                    PlayerLifeNoticeKind::HelpModeOff
                },
                50,
            )
            .map_err(|error| error.to_string())?;
        Ok(notices)
    }

    pub(crate) fn commit_help_mode_notice(
        &mut self,
        notices: crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,
    ) {
        self.session.state.live.player_lifecycle_notifications = notices;
    }

    pub(crate) fn prepare_flight_assistance_notice(&self, enabled: bool)
        -> std::result::Result<crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications, String>
    {
        use crate::native_world::creatures::player_lifecycle::notifications::PlayerLifeNoticeKind;
        let live = &self.session.state.live;
        let mut notices = live.player_lifecycle_notifications.clone();
        notices
            .publish(
                live.shared_spells.local_player().player_color_index(),
                live.core.state.entity_index,
                if enabled {
                    PlayerLifeNoticeKind::FlightAssistanceOn
                } else {
                    PlayerLifeNoticeKind::FlightAssistanceOff
                },
                50,
            )
            .map_err(|error| error.to_string())?;
        Ok(notices)
    }

    pub(crate) fn commit_flight_assistance_notice(
        &mut self,
        notices: crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,
    ) {
        self.session.state.live.player_lifecycle_notifications = notices;
    }

    /// Validate the complete local source notice before CONFIG publication.
    pub(crate) fn prepare_source_audio_notice(
        &self, action: crate::game_runtime::preferences::SourceAudioAction, enabled: bool,
    ) -> std::result::Result<crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications, String>{
        use crate::game_runtime::preferences::SourceAudioAction;
        use crate::native_world::creatures::player_lifecycle::notifications::PlayerLifeNoticeKind;
        let live = &self.session.state.live;
        let mut notices = live.player_lifecycle_notifications.clone();
        let kind = match (action, enabled) {
            (SourceAudioAction::Sound, true) => PlayerLifeNoticeKind::SoundOn,
            (SourceAudioAction::Sound, false) => PlayerLifeNoticeKind::SoundOff,
            (SourceAudioAction::Music, true) => PlayerLifeNoticeKind::MusicOn,
            (SourceAudioAction::Music, false) => PlayerLifeNoticeKind::MusicOff,
            (SourceAudioAction::Speech, true) => PlayerLifeNoticeKind::SpeechOn,
            (SourceAudioAction::Speech, false) => PlayerLifeNoticeKind::SpeechOff,
        };
        notices
            .publish(
                live.shared_spells.local_player().player_color_index(),
                live.core.state.entity_index,
                kind,
                50,
            )
            .map_err(|error| error.to_string())?;
        Ok(notices)
    }

    pub(crate) fn commit_source_audio_notice(
        &mut self,
        notices: crate::native_world::creatures::player_lifecycle::notifications::PlayerLifecycleNotifications,
    ) {
        self.session.state.live.player_lifecycle_notifications = notices;
    }
}
