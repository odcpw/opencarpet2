use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(crate) const LETHAL_DAMAGE: i32 = 1_000_000;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub(crate) struct DebugCheats {
    pub(crate) god_mode: bool,
    pub(crate) sticky_cheated: bool,
    pub(crate) forced_win: bool,
}

impl DebugCheats {
    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn hash(&self, hash: &mut Sha256) {
        if self.sticky_cheated {
            hash.update(b"debug-cheats-used-v1");
            hash.update([u8::from(self.god_mode), u8::from(self.forced_win)]);
        }
    }
}
