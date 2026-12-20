use serde_json::{Value, json};
use sim_env::arena::WorldPosition;
use sim_env::{Biome, Mode};

use crate::ArenaSession;

pub(crate) const fn biome_id(biome: Biome) -> u8 {
    match biome {
        Biome::Day => 0,
        Biome::Night => 1,
        Biome::FireNight => 2,
        Biome::Cave => 3,
    }
}

impl ArenaSession {
    /// Serialize the current read-only view for a configured wizard slot.
    #[must_use]
    pub fn snapshot_json(&self, viewer: u32) -> Option<String> {
        ((viewer as usize) < self.arena().wizard_slots()).then(|| snapshot_json(self, viewer))
    }
}

fn snapshot_json(session: &ArenaSession, viewer: u32) -> String {
    let arena = session.arena();
    let config = arena.config();
    let mode = match config.mode {
        Mode::Pvp => "pvp",
        Mode::Coop { .. } => "coop",
    };
    let wizards: Vec<Value> = arena.wizard_snapshots().map(|wizard| {
        let WorldPosition { x, y, z } = wizard.position;
        json!({
            "slot": wizard.slot, "team": wizard.team, "alive": wizard.alive,
            "x": x, "y": y, "z": z, "yaw": wizard.yaw, "pitch": wizard.pitch, "roll": wizard.roll,
            "life": wizard.life, "max_life": wizard.max_life, "mana": wizard.mana,
            "max_mana": wizard.max_mana, "shield": wizard.shield,
            "selected_spell": wizard.selected_spell, "score": wizard.score,
        })
    }).collect();
    let castles: Vec<Value> = arena
        .castle_snapshots()
        .map(|castle| {
            let WorldPosition { x, y, z } = castle.position;
            json!({ "slot": castle.slot, "team": castle.team, "x": x, "y": y, "z": z,
                "stage": castle.stage, "life": castle.life, "mana": castle.mana })
        })
        .collect();
    let spheres: Vec<Value> = arena
        .sphere_snapshots()
        .map(|sphere| {
            let WorldPosition { x, y, z } = sphere.position;
            json!({ "x": x, "y": y, "z": z, "mana": sphere.mana, "owner": sphere.owner })
        })
        .collect();
    let creatures: Vec<Value> = arena
        .creature_snapshots()
        .map(|creature| {
            let WorldPosition { x, y, z } = creature.position;
            json!({ "kind": creature.kind, "x": x, "y": y, "z": z,
                "life": creature.life, "max_life": creature.max_life })
        })
        .collect();
    let projectiles: Vec<Value> = arena
        .projectile_snapshots()
        .map(|projectile| {
            let WorldPosition { x, y, z } = projectile.position;
            json!({ "spell": projectile.spell, "owner": projectile.owner, "x": x, "y": y, "z": z })
        })
        .collect();
    let ping = arena.smart_ping_snapshot().map_or_else(
        || json!({ "order": 0, "x": 0, "y": 0 }),
        |ping| json!({ "order": ping.order, "x": ping.x, "y": ping.y }),
    );
    let voyage = arena.voyage_progress().map(|v| {
        json!({
            "x":v.position.x,"y":v.position.y,"z":v.position.z,
            "reached":v.reached, "gates":v.gates,"mana":v.gathered, "quota":v.quota,
            "tower":v.tower, "required":v.required_tower, "remaining":v.remaining_ticks,
            "guardians":v.guardians_left,"victor":v.victor
        })
    });
    json!({
        "voyage":voyage,
        "tick": arena.tick(), "digest": session.digest(), "biome": biome_id(config.biome),
        "mode": mode, "viewer_slot": viewer, "done": arena.is_done(), "ping": ping,
        "wizards": wizards, "castles": castles, "spheres": spheres,
        "creatures": creatures, "projectiles": projectiles,
    })
    .to_string()
}
