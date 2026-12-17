//! Projectile pressure on rival wizards before the numeric entity walk.

use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    CampaignSpellState, PlayerSnapshot,
    creatures::rival_wizards::{RivalWizardRoster, source_mana_pressure_score},
};
use crate::spells::possession::POSSESSION_PROJECTILE_MODEL;

/// Source `sub_159E0`, scheduled after class-list rebuild and before the
/// numeric `UpdateEntities` cursor. The qualified Level-2 package reaches
/// both class-9/model-0 Fireball pressure against class-3 targets and
/// class-9/model-1 Possession pressure against class-10/model-39 mana.
/// Each resolved projectile is marked before model/owner admission and
/// can contribute at most once.
pub(super) fn account(
    arena: &mut SourceArena,
    players: &mut [PlayerSnapshot],
    rivals: &mut RivalWizardRoster,
    spells: &mut CampaignSpellState,
) {
    #[derive(Clone, Copy)]
    struct ThreatWrite {
        target_owner: u16,
        attacker_color: u8,
        delta: i32,
        latch_threshold: Option<i32>,
    }

    #[derive(Clone, Copy)]
    enum ThreatProjectile {
        Possession(usize),
        Fireball(usize),
    }

    #[derive(Clone, Copy)]
    enum ThreatTarget {
        Class3 { model: u8, owner: u16 },
        ManaSphere { owner: u16, mana: i32 },
        Other,
    }

    let entities = &arena.entities;
    let spheres = arena.objects.spheres().to_vec();
    let castles = arena.objects.live_castles().copied().collect::<Vec<_>>();
    let mut projectile_indices = arena
        .objects
        .possession_projectiles
        .iter()
        .enumerate()
        .filter(|(_, projectile)| projectile.active && !projectile.threat_accounted)
        .map(|(index, projectile)| {
            (
                projectile.source_entity_index,
                ThreatProjectile::Possession(index),
            )
        })
        .collect::<Vec<_>>();
    projectile_indices.extend(
        arena
            .objects
            .fireball_projectiles
            .iter()
            .enumerate()
            .filter(|(_, projectile)| projectile.active && !projectile.threat_accounted)
            .map(|(index, projectile)| {
                (
                    projectile.source_entity_index,
                    ThreatProjectile::Fireball(index),
                )
            }),
    );
    projectile_indices.sort_unstable_by_key(|(source_slot, _)| *source_slot);

    let mut writes = Vec::new();
    for (_, projectile_source) in projectile_indices {
        let (projectile_model, projectile_owner, target_slot) = match projectile_source {
            ThreatProjectile::Possession(index) => {
                let projectile = arena.objects.possession_projectiles[index];
                (
                    projectile.source_model,
                    projectile.source_id_entity_index,
                    projectile.target_source_entity_index,
                )
            }
            ThreatProjectile::Fireball(index) => {
                let projectile = arena.objects.fireball_projectiles[index];
                (
                    projectile.source_model,
                    projectile.owner_entity_index,
                    projectile.target_source_entity_index,
                )
            }
        };
        let owner_is_live_player = entities
            .get(usize::from(projectile_owner))
            .is_some_and(|owner| owner.active && owner.class == 3);
        let target = entities
            .get(usize::from(target_slot))
            .filter(|target| target.index != 0 && target.active)
            .map(|target| match (target.class, target.model) {
                (3, model) => ThreatTarget::Class3 {
                    model,
                    owner: target.source_id,
                },
                (10, 39) => ThreatTarget::ManaSphere {
                    owner: target.source_player_entity_index(),
                    mana: target.mana,
                },
                _ => ThreatTarget::Other,
            })
            .or_else(|| {
                castles
                    .iter()
                    .find(|target| target.active && target.source_entity_index == target_slot)
                    .map(|target| ThreatTarget::Class3 {
                        model: 2,
                        owner: target.source_id_entity_index,
                    })
            })
            .or_else(|| {
                spheres
                    .iter()
                    .find(|sphere| {
                        sphere.active
                            && !sphere.pending_delete
                            && sphere.source_entity_index == target_slot
                    })
                    .map(|target| ThreatTarget::ManaSphere {
                        owner: target.player_entity_index,
                        mana: target.mana,
                    })
            });
        if !owner_is_live_player || target.is_none() {
            continue;
        }

        // The source sets byte-1 bit 0x20 immediately after resolving the
        // owner and target, before checking the projectile/target models.
        match projectile_source {
            ThreatProjectile::Possession(index) => {
                arena.objects.possession_projectiles[index].threat_accounted = true;
            }
            ThreatProjectile::Fireball(index) => {
                arena.objects.fireball_projectiles[index].threat_accounted = true;
            }
        }

        let Some(attacker) = players
            .iter()
            .find(|player| player.entity_index == projectile_owner)
        else {
            continue;
        };
        let attacker_color = attacker.player_color_index();
        let attacker_max_mana = entities
            .get(usize::from(projectile_owner))
            .map_or(0, |owner| owner.max_mana);
        match target.expect("resolved above") {
            ThreatTarget::Class3 { model, owner } => {
                let Some(target_owner) = players.iter().find(|player| player.entity_index == owner)
                else {
                    continue;
                };
                let heavy = matches!(projectile_model, 3 | 4 | 11);
                let delta = if model == 2 {
                    if heavy { 5_000 } else { 1_000 }
                } else if heavy {
                    3_000
                } else {
                    500
                };
                let latch_threshold = (model == 2).then(|| {
                    let pressure = target_owner
                        .type_str_164_auxiliary()
                        .map_or(0, |auxiliary| auxiliary.word_0x242_578);
                    source_mana_pressure_score(attacker_max_mana, pressure)
                });
                writes.push(ThreatWrite {
                    target_owner: owner,
                    attacker_color,
                    delta,
                    latch_threshold,
                });
            }
            ThreatTarget::ManaSphere { owner, mana } => {
                if projectile_model != POSSESSION_PROJECTILE_MODEL
                    || !entities
                        .get(usize::from(owner))
                        .is_some_and(|owner| owner.active && owner.class == 3)
                {
                    continue;
                }
                writes.push(ThreatWrite {
                    target_owner: owner,
                    attacker_color,
                    // Signed division truncates toward zero, matching the
                    // source's sign-corrected quarter-mana expression.
                    delta: mana / 4,
                    latch_threshold: None,
                });
            }
            ThreatTarget::Other => {}
        }
    }

    for write in writes {
        if let Some(dispatcher) = rivals.get_mut_in_arena(arena, write.target_owner) {
            dispatcher.apply_projectile_threat(write.attacker_color, write.delta);
            continue;
        }

        let index = 4 * usize::from(write.attacker_color) + 4;
        let Some(target_player) = players
            .iter_mut()
            .find(|player| player.entity_index == write.target_owner)
        else {
            continue;
        };
        let Some(current) = target_player.type_str_164_array_word(index) else {
            continue;
        };
        let next = i32::from(current)
            .saturating_add(write.delta)
            .clamp(0, i32::from(u16::MAX)) as u16;
        let _ = target_player.set_type_str_164_array_word(index, next);
        let set_latch = write
            .latch_threshold
            .is_some_and(|threshold| i32::from(next) > threshold);
        if set_latch {
            let _ = target_player.set_type_str_164_array_word(index + 1, 1);
        }
        for player in &mut spells.players {
            if player.entity_index == write.target_owner {
                let _ = player.set_type_str_164_array_word(index, next);
                if set_latch {
                    let _ = player.set_type_str_164_array_word(index + 1, 1);
                }
            }
        }
        if spells.local_player.entity_index == write.target_owner {
            let _ = spells.local_player.set_type_str_164_array_word(index, next);
            if set_latch {
                let _ = spells
                    .local_player
                    .set_type_str_164_array_word(index + 1, 1);
            }
        }
    }
}
