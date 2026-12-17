//! Rules for a shared campaign played by two to four human wizards.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CoopConfig {
    pub enabled: bool,
    pub player_count: u8,
    pub team_id: u8,
    pub friendly_fire: FriendlyFireMode,
    pub castle_sharing: CastleSharingMode,
    pub revive_policy: CoopRevivePolicy,
    pub difficulty_scaling: CoopDifficultyScaling,
}

impl Default for CoopConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            player_count: 2,
            team_id: 0,
            friendly_fire: FriendlyFireMode::Off,
            castle_sharing: CastleSharingMode::SharedTreasury,
            revive_policy: CoopRevivePolicy::default(),
            difficulty_scaling: CoopDifficultyScaling::default(),
        }
    }
}

impl CoopConfig {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(2..=4).contains(&self.player_count) {
            return Err("co-op requires two to four players");
        }
        if self.revive_policy.revive_mana_cost_pct > 100 {
            return Err("co-op revival mana cost must be at most 100 percent");
        }
        if self.revive_policy.downed_heal_radius < 0 {
            return Err("co-op Heal radius must be nonnegative");
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FriendlyFireMode {
    #[default]
    Off,
    Reduced25,
    Full,
}

impl FriendlyFireMode {
    pub const fn scale_damage(self, damage: i32) -> i32 {
        match self {
            Self::Off => 0,
            Self::Reduced25 => damage / 4,
            Self::Full => damage,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CastleSharingMode {
    #[default]
    SharedTreasury,
    PersonalWithAlliedShelter,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CoopRevivePolicy {
    pub allied_castle_revive: bool,
    /// Percentage of the selected castle's mana capacity spent on revival.
    pub revive_mana_cost_pct: u8,
    /// Maximum distance from the caster to a downed ally in world units.
    pub downed_heal_radius: i32,
}

impl Default for CoopRevivePolicy {
    fn default() -> Self {
        Self {
            allied_castle_revive: true,
            revive_mana_cost_pct: 0,
            downed_heal_radius: 1024,
        }
    }
}

/// Fixed, integer-only co-op scaling rules.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoopDifficultyScaling {}

impl CoopDifficultyScaling {
    pub fn scale_enemy_max_life(base: i32, player_count: u8) -> i32 {
        Self::scale(base, player_count, 45)
    }

    pub fn scale_mana_reward(base: i32, player_count: u8) -> i32 {
        Self::scale(base, player_count, 35)
    }

    fn scale(base: i32, player_count: u8, per_extra_player: i64) -> i32 {
        let percent = 100 + per_extra_player * i64::from(player_count.saturating_sub(1));
        let scaled = i64::from(base) * percent / 100;
        scaled.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coop_config_serde_round_trip_and_validation() {
        let config = CoopConfig {
            player_count: 4,
            team_id: 3,
            friendly_fire: FriendlyFireMode::Reduced25,
            castle_sharing: CastleSharingMode::PersonalWithAlliedShelter,
            revive_policy: CoopRevivePolicy {
                allied_castle_revive: false,
                revive_mana_cost_pct: 25,
                downed_heal_radius: 256,
            },
            ..CoopConfig::default()
        };
        let encoded = serde_json::to_value(config).unwrap();
        assert_eq!(encoded["friendly_fire"], "reduced25");
        assert_eq!(
            serde_json::from_value::<CoopConfig>(encoded).unwrap(),
            config
        );
        assert_eq!(
            serde_json::from_str::<CoopConfig>("{}").unwrap(),
            CoopConfig::default()
        );
        assert!(config.validate().is_ok());
        for player_count in [0, 1, 5, 255] {
            assert!(
                CoopConfig {
                    player_count,
                    ..config
                }
                .validate()
                .is_err()
            );
        }
    }

    #[test]
    fn coop_difficulty_uses_integer_percentages_and_saturates() {
        for (players, life, mana) in [(1, 101, 101), (2, 146, 136), (3, 191, 171), (4, 237, 207)] {
            assert_eq!(
                CoopDifficultyScaling::scale_enemy_max_life(101, players),
                life
            );
            assert_eq!(CoopDifficultyScaling::scale_mana_reward(101, players), mana);
        }
        assert_eq!(
            CoopDifficultyScaling::scale_enemy_max_life(i32::MAX, 4),
            i32::MAX
        );
        assert_eq!(
            CoopDifficultyScaling::scale_enemy_max_life(i32::MIN, 4),
            i32::MIN
        );
    }
}
