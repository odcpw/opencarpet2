use serde::{Deserialize, Serialize};

/// A player's source-owned role, independent of numeric actor selectors.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum PlayerKind {
    #[serde(alias = "human")]
    Human,
    #[serde(alias = "rival")]
    Rival,
}

impl PlayerKind {
    pub(crate) const fn class_target(self) -> &'static str {
        match self {
            Self::Human => "world.wizard_class.human",
            Self::Rival => "world.wizard_class.rival",
        }
    }
}

/// Explicit class changes applied at mission entry and Castle revival. Missing
/// values leave the captured entry and the source constructor defaults intact.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct WizardClassProperties {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_life: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_mana_capacity: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initial_mana: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revival_wait_visits: Option<i32>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct WizardClasses {
    #[serde(skip_serializing_if = "WizardClassProperties::is_empty")]
    human: WizardClassProperties,
    #[serde(skip_serializing_if = "WizardClassProperties::is_empty")]
    rival: WizardClassProperties,
}

impl WizardClasses {
    pub fn is_empty(&self) -> bool {
        self.human.is_empty() && self.rival.is_empty()
    }

    pub const fn get(self, kind: PlayerKind) -> WizardClassProperties {
        match kind {
            PlayerKind::Human => self.human,
            PlayerKind::Rival => self.rival,
        }
    }

    pub(crate) fn set(
        &mut self,
        kind: PlayerKind,
        properties: WizardClassProperties,
    ) -> Result<(), String> {
        properties.verify()?;
        *match kind {
            PlayerKind::Human => &mut self.human,
            PlayerKind::Rival => &mut self.rival,
        } = properties;
        Ok(())
    }

    pub(crate) fn verify(self) -> Result<(), String> {
        self.human.verify()?;
        self.rival.verify()
    }
}

impl WizardClassProperties {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn verify(self) -> Result<(), String> {
        if self.max_life.is_some_and(|value| value <= 0)
            || self.base_mana_capacity.is_some_and(|value| value <= 0)
            || self.initial_mana.is_some_and(|value| value < 0)
            || self.revival_wait_visits.is_some_and(|value| value < 0)
        {
            return Err("wizard max life and base mana capacity must be positive, and starting mana and revival wait must be nonnegative".into());
        }
        Ok(())
    }

    pub fn lifecycle(self) -> PlayerLifecycleProperties {
        let mut rules = PLAYER_LIFECYCLE_PROPERTIES;
        rules.revival_max_life = self.max_life.unwrap_or(rules.revival_max_life);
        rules.revival_max_mana = self.base_mana_capacity.unwrap_or(rules.revival_max_mana);
        rules.revival_wait_visits = self
            .revival_wait_visits
            .unwrap_or(rules.revival_wait_visits);
        rules
    }
}

/// Rules for a player's source death fall and subsequent revival wait.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PlayerLifecycleProperties {
    pub fall_acceleration: i16,
    pub terminal_fall_velocity: i16,
    pub revival_wait_visits: i32,
    pub revival_max_life: i32,
    pub revival_max_mana: i32,
    pub death_notice_frames: i16,
    pub banishment_notice_frames: i16,
}

/// Source `sub_5E310` and `sub_5E7C0` defaults.
pub const PLAYER_LIFECYCLE_PROPERTIES: PlayerLifecycleProperties = PlayerLifecycleProperties {
    fall_acceleration: 2,
    terminal_fall_velocity: -256,
    revival_wait_visits: 1_200,
    revival_max_life: 10_000,
    revival_max_mana: 1_000,
    death_notice_frames: 100,
    banishment_notice_frames: 200,
};
