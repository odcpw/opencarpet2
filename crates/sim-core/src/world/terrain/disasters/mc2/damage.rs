//! Synchronous source116A0 -> actor mailboxes -> source6D8B0 experience.
//! Borrow only the authoritative arena, actor and progression domains.

use super::AreaDamage;
use crate::{
    Position,
    campaign::source_arena::SourceArena,
    collision_mask::CollisionMaskBank,
    combat::area::{self, Shape},
    native_world::{CampaignSpellState, area_damage},
};

/// Borrow the same pass-start lists and retained collision content as effects.
/// Each call resolves its recipients and writes the canonical live carriers.
pub(crate) struct Context<'a> {
    pub(crate) actors: Option<area_damage::ActorDomains<'a>>,
    pub(crate) player: Option<(u16, Position)>,
    pub(crate) progression: Option<&'a mut CampaignSpellState>,
    pub(crate) experience_enabled: bool,
    pub(crate) masks: Option<&'a CollisionMaskBank>,
    pub(crate) lists: &'a area_damage::EffectLists,
}

/// The damage visit writes progression synchronously; the scheduler uses the
/// returned owner and family to publish the same values to player consumers.
pub(crate) struct DamageResult {
    pub(crate) hits: u16,
    pub(crate) experience: Option<(u16, u8)>,
}

pub(crate) fn apply_request(
    arena: &mut SourceArena,
    context: Context<'_>,
    request: super::runtime::DamageRequest,
) -> Result<DamageResult, String> {
    let damage = match request {
        super::runtime::DamageRequest::Rectangle(damage) => {
            return apply(
                arena,
                context.actors,
                context.player,
                context.progression,
                context.experience_enabled,
                damage,
            );
        }
        super::runtime::DamageRequest::Projectile(damage) => damage,
    };
    let source = arena
        .entities
        .get(usize::from(damage.source_slot))
        .ok_or("terrain projectile damage source is absent")?;
    let pulse = crate::world::effects::DamagePulse {
        position: damage.position,
        owner: damage.owner,
        payload: damage.payload,
        half_width: damage.half_width,
        vertical_offset: damage.vertical_offset,
        half_height: damage.half_height,
        continuous: false,
        selector: (source.record[69], source.record[70]),
    };
    let count = area_damage::apply_effect(
        arena,
        context.actors,
        context.player,
        context.masks,
        context.lists,
        pulse,
    )?;
    award_experience(
        arena,
        context.progression,
        context.experience_enabled,
        damage,
        count,
    )
}

pub(crate) fn apply(
    arena: &mut SourceArena,
    actors: Option<area_damage::ActorDomains<'_>>,
    player: Option<(u16, Position)>,
    progression: Option<&mut CampaignSpellState>,
    experience_enabled: bool,
    damage: AreaDamage,
) -> Result<DamageResult, String> {
    let source = arena
        .entities
        .get(usize::from(damage.source_slot))
        .ok_or("terrain damage source is absent")?;
    let request = area::AreaDamage {
        position: damage.position,
        shape: Shape {
            half_width: damage.half_width,
            half_depth: damage.half_depth,
            vertical_offset: damage.vertical_offset,
            half_height: damage.half_height,
        },
        owner: damage.owner,
        payload: damage.payload,
        selector: (source.record[69], source.record[70]),
        mode: 0,
    };
    let count = area_damage::apply(arena, actors, player, request)?;
    award_experience(arena, progression, experience_enabled, damage, count)
}

fn award_experience(
    arena: &SourceArena,
    progression: Option<&mut CampaignSpellState>,
    experience_enabled: bool,
    damage: AreaDamage,
    count: u16,
) -> Result<DamageResult, String> {
    if count == 0 || !experience_enabled || damage.owner == 0 {
        return Ok(DamageResult {
            hits: count,
            experience: None,
        });
    }
    let Some(family) = damage.experience_spell else {
        return Ok(DamageResult {
            hits: count,
            experience: None,
        });
    };
    let Some(owner) = arena.entities.get(usize::from(damage.owner)) else {
        return Err("terrain experience owner is outside the source arena".into());
    };
    if arena.objects.has_live_typed_slot(damage.owner) || owner.class != 3 || owner.model != 0 {
        return Ok(DamageResult {
            hits: count,
            experience: None,
        });
    }
    let progression = progression.ok_or("terrain experience has no retained progression owner")?;
    if !progression
        .players()
        .iter()
        .any(|player| player.entity_index == damage.owner)
    {
        return Err("terrain experience owner has no retained player record".into());
    }
    progression.award_spell_experience(damage.owner, family, i32::from(count as i16));
    Ok(DamageResult {
        hits: count,
        experience: Some((damage.owner, family)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_experience_uses_current_owner_slot_and_reward_policy() {
        let package = std::env::var_os("MC_CAMPAIGN_PACKAGE").map_or_else(
            || {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/mc-cf02-campaign-package-v2-b/qualified-level2")
            },
            std::path::PathBuf::from,
        );
        let mut simulation = crate::campaign::CampaignSession::open(
            package,
            crate::campaign::spec::CampaignSelection::LEVEL2,
        )
        .expect("retained Level 2 campaign")
        .simulation()
        .clone();
        let live = &mut simulation.session.state.live;
        let owner = live.core.state.entity_index;
        let position = live.core.state.position;
        let damage = AreaDamage {
            source_slot: owner,
            position,
            owner,
            payload: 1,
            half_width: 1,
            half_depth: 1,
            vertical_offset: 0,
            half_height: 1,
            experience_spell: Some(18),
        };
        let before = live.shared_spells.spell_experience()[18];
        let result = award_experience(
            &live.arena,
            Some(&mut live.shared_spells),
            true,
            damage,
            2,
        )
        .unwrap();
        assert_eq!((result.hits, result.experience), (2, Some((owner, 18))));
        assert_eq!(live.shared_spells.spell_experience()[18], before + 2);

        live.shared_spells
            .set_mission_rewards(crate::campaign::rewards::MissionRewards::Suppressed);
        let enabled = live.shared_spells.mission_rewards().allows_experience();
        let result = award_experience(
            &live.arena,
            Some(&mut live.shared_spells),
            enabled,
            damage,
            2,
        )
        .unwrap();
        assert_eq!((result.hits, result.experience), (2, None));
        assert_eq!(live.shared_spells.spell_experience()[18], before + 2);

        live.shared_spells
            .set_mission_rewards(crate::campaign::rewards::MissionRewards::Enabled);
        // Controlled stale-projection state: the actual typed Smoke13 carrier
        // takes this numeric slot while the old player source row remains.
        // This checks owner resolution, not an authored gameplay encounter.
        assert_eq!(
            live.arena
                .objects
                .initialize_model13_smoke_child(owner, position, 25),
            Some(owner)
        );
        assert_eq!(
            (
                live.arena.entities[usize::from(owner)].class,
                live.arena.entities[usize::from(owner)].model
            ),
            (3, 0)
        );
        let result = award_experience(
            &live.arena,
            Some(&mut live.shared_spells),
            true,
            damage,
            2,
        )
        .unwrap();
        assert_eq!((result.hits, result.experience), (2, None));
        assert_eq!(live.shared_spells.spell_experience()[18], before + 2);
    }
}
