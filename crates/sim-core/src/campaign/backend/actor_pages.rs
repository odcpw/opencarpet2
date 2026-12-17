//! Join current creature observations to session-scoped actor IDs.

use super::Mc2CampaignBackend;
use crate::campaign::source_arena::{CreatureRootOrigin, CreatureRuntimeRole};
use crate::campaign::spec::Mc2EntityRuntimeBinding;
use crate::campaign::world_placements;
use crate::game_definition::SemanticId;
use crate::game_session::{ActorObservation, SessionGuard};
use crate::level_definition::LevelEntityKind;
use sim_definition::authored_class::AuthoredCreatureClass;

impl Mc2CampaignBackend {
    /// Semantic kinds actually admitted by the guarded campaign read.
    pub fn actor_page_kinds() -> impl Iterator<Item = String> {
        AuthoredCreatureClass::FAMILIES
            .iter()
            .map(|kind| format!("creature.{}", kind.as_str()))
            .chain(LevelEntityKind::MC2_HOSTED_WORLD_KINDS.iter().copied().filter_map(world_placements::semantic_kind))
    }
}

pub(super) fn observe(
    backend: &Mc2CampaignBackend,
    guard: SessionGuard,
    offset: usize,
    count: usize,
) -> Vec<ActorObservation> {
    let definition = backend.campaign.definition();
    let authored_ids = definition.authored_creature_entity_bindings();
    let actor = |handle| backend.actor_lifetime_id(guard, handle);
    backend
        .campaign
        .simulation()
        .creature_page_sources()
        .map(|row| {
            let identity = row.identity;
            let entity_id = if identity.role != CreatureRuntimeRole::Root {
                None
            } else {
                match identity.origin {
                    CreatureRootOrigin::InitialPackage => definition
                        .level_definition()
                        .entities()
                        .iter()
                        .find(|entity| {
                            match definition.movable_entity_binding(entity.id()) {
                                Some(Mc2EntityRuntimeBinding::InitialSource { initial_source_slot, .. }) =>
                                    *initial_source_slot == identity.handle.source_slot,
                                Some(Mc2EntityRuntimeBinding::InitialMultipartFamily { root_source_slot, .. }) =>
                                    *root_source_slot == identity.handle.source_slot,
                                _ => false,
                            }
                        })
                        .map(|entity| entity.id().clone()),
                    CreatureRootOrigin::AuthoredRecord { authored_record } => {
                        authored_ids.get(&authored_record).cloned()
                    }
                    CreatureRootOrigin::HostedPlacement { ordinal } => definition
                        .level_definition()
                        .hosted_placements()
                        .nth(usize::from(ordinal))
                        .map(|row| row.id().clone()),
                    _ => None,
                }
            };
            ActorObservation {
                actor: actor(identity.handle),
                kind: SemanticId::parse(&format!("creature.{}", identity.kind.as_str()))
                    .expect("static creature kind is a semantic ID"),
                entity_id,
                pose: row.pose,
                roll: row.roll,
                life: row.health.map(|(life, _)| life),
                max_life: row.health.map(|(_, max_life)| max_life),
                target: row.target.map(actor),
                parent: row.parent.map(actor),
                lifecycle: row.lifecycle,
            }
        })
        .chain(world_placements::observations(backend.campaign.simulation(), actor))
        .skip(offset)
        .take(count)
        .collect()
}
