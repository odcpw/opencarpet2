//! Semantic menu actions shared by all desktop game frontends.
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MenuAction {
    PlayGame,
    LoadGame,
    SaveGame,
    Settings,
    Joystick,
    Keyboard,
    Language,
    PlayerName,
    Quit,
    Multiplayer,
    BackToTitle,
    ToggleBriefing,
    ResetCampaign,
    LaunchMission,
}
