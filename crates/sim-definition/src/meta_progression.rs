//! Deterministic persistent state independent of individual missions.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct MetaProgressionState {
    pub citadel_upgrades: BTreeMap<String, u32>,
    pub unlocked_spells: BTreeSet<String>,
    pub unlocked_combinators: BTreeSet<String>,
    pub drafted_relics: BTreeSet<String>,
    pub completed_runs: u64,
    pub essence: u64,
    pub essence_earned: u64,
    pub essence_spent: u64,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct RunOutcome {
    pub completed: bool,
    pub essence_earned: u64,
    pub unlocked_spells: BTreeSet<String>,
    pub unlocked_combinators: BTreeSet<String>,
    pub drafted_relics: BTreeSet<String>,
}
impl MetaProgressionState {
    /// Reject overflow before changing any field.
    pub fn apply_run_outcome(&mut self, outcome: &RunOutcome) -> Result<(), &'static str> {
        let balance = self
            .essence
            .checked_add(outcome.essence_earned)
            .ok_or("essence overflow")?;
        let earned = self
            .essence_earned
            .checked_add(outcome.essence_earned)
            .ok_or("ledger overflow")?;
        let completed = self
            .completed_runs
            .checked_add(u64::from(outcome.completed))
            .ok_or("run count overflow")?;
        self.essence = balance;
        self.essence_earned = earned;
        self.completed_runs = completed;
        self.unlocked_spells
            .extend(outcome.unlocked_spells.iter().cloned());
        self.unlocked_combinators
            .extend(outcome.unlocked_combinators.iter().cloned());
        self.drafted_relics
            .extend(outcome.drafted_relics.iter().cloned());
        Ok(())
    }
    pub fn upgrade_citadel(&mut self, id: &str, cost: u64) -> Result<u32, &'static str> {
        if id.is_empty() {
            return Err("empty upgrade id");
        }
        let balance = self
            .essence
            .checked_sub(cost)
            .ok_or("insufficient essence")?;
        let spent = self
            .essence_spent
            .checked_add(cost)
            .ok_or("ledger overflow")?;
        let tier = self
            .citadel_upgrades
            .get(id)
            .copied()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("tier overflow")?;
        self.essence = balance;
        self.essence_spent = spent;
        self.citadel_upgrades.insert(id.into(), tier);
        Ok(tier)
    }
    pub fn digest(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(b"carpet-meta-progression-v1\0");
        hash.update(serde_json::to_vec(self).expect("state serializes"));
        format!("sha256:{:x}", hash.finalize())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outcomes_and_upgrades_are_atomic_and_deterministic() {
        let mut s = MetaProgressionState::default();
        s.apply_run_outcome(&RunOutcome {
            completed: true,
            essence_earned: 12,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(s.upgrade_citadel("hull", 5), Ok(1));
        let before = s.clone();
        assert!(s.upgrade_citadel("hull", 8).is_err());
        assert_eq!(s, before);
        assert_eq!(
            (
                s.essence,
                s.essence_earned,
                s.essence_spent,
                s.completed_runs
            ),
            (7, 12, 5, 1)
        );
        assert_eq!(
            s.digest(),
            serde_json::from_str::<MetaProgressionState>(&serde_json::to_string(&s).unwrap())
                .unwrap()
                .digest()
        );
    }
}
