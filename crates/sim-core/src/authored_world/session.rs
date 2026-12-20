use super::{Actor, AuthoredMission, AuthoredMissionSnapshot, WorldTerrain};
use crate::{FlightWorld, PlayerCommand, Position, slot_arena::SlotHandle};
use sim_definition::{
    GameDefinition, SemanticAudioEvent, SemanticId, SpellSpriteRole,
    authored_world::AuthoredWorldPackage, level_definition::SpellKind,
};
use sim_session::{
    ActorLifecycle, ActorObservation, AudioAction, EconomyAsset, EconomyObservation, EconomyPosition,
    EventPage, GameAdapter, GameAssetReference,
    GameAudioCommand, GameCompletion, GameCompletionStatus, GameEvent, GameSessionBackend,
    ObjectiveObservation, ObjectiveProgress, ObjectiveStageObservation, ObjectiveStageStatus,
    PlayerMotion, PlayerPose, PlayerVitals, PresentationEntity, PresentationPose, RuntimeActorId,
    RuntimeParticipantId, SessionGuard, TerrainSample, TerrainWindowRequest,
};
use std::sync::Arc;

fn lifetime_id(handle: SlotHandle) -> RuntimeActorId {
    RuntimeActorId((u64::from(handle.generation) << 16) | u64::from(handle.slot))
}

fn sphere_lifecycle(sphere: &crate::world::mana::ManaSphere) -> ActorLifecycle {
    if sphere.pending_delete || !sphere.active {
        ActorLifecycle::Hidden
    } else if sphere.life < 0 {
        ActorLifecycle::Dying
    } else {
        ActorLifecycle::Alive
    }
}

pub struct AuthoredWorldAdapter;
impl GameAdapter for AuthoredWorldAdapter {
    type Backend = AuthoredMission;
    type OpenInput = Arc<AuthoredWorldPackage>;
    type Error = String;
    fn open_backend(
        &self,
        definition: &GameDefinition,
        input: Self::OpenInput,
    ) -> Result<AuthoredMission, String> {
        AuthoredMission::open(definition, input)
    }
}

/// Reconstruct the exact v1 source rules when replaying an older save.
pub(super) struct ReplayAdapter {
    pub legacy_initial_pickup_phase: bool,
    pub legacy_deferred_reclaim: bool,
    pub legacy_missing_death_burst: bool,
    pub legacy_missing_fireball_impact: bool,
    pub legacy_grouped_flying_census: bool,
}
impl GameAdapter for ReplayAdapter {
    type Backend = AuthoredMission;
    type OpenInput = Arc<AuthoredWorldPackage>;
    type Error = String;
    fn open_backend(
        &self,
        definition: &GameDefinition,
        input: Self::OpenInput,
    ) -> Result<AuthoredMission, String> {
        AuthoredMission::open_with_replay_rules(
            definition,
            input,
            self.legacy_initial_pickup_phase,
            self.legacy_deferred_reclaim,
            self.legacy_missing_death_burst,
            self.legacy_missing_fireball_impact,
            self.legacy_grouped_flying_census,
        )
    }
}

fn semantic(id: &str) -> SemanticId {
    SemanticId::parse(id).expect("static semantic identifier")
}

impl AuthoredMission {
    fn pose(&self) -> PlayerPose {
        let p = self.flight;
        PlayerPose {
            x: p.position.x,
            y: p.position.y,
            z: p.position.z,
            yaw: p.yaw,
            display_pitch: p.display_pitch,
            effective_pitch: p.effective_pitch,
            roll: p.roll_accumulator,
        }
    }

    pub(super) fn actor_rows(
        &self,
    ) -> impl Iterator<Item = (ActorObservation, &str, u16, Option<u8>)> + '_ {
        let actors = self.live.iter().filter_map(|(&slot, &handle)| {
            let actor_id = lifetime_id(handle);
            let (
                kind,
                entity_id,
                position,
                yaw,
                pitch,
                life,
                max_life,
                lifecycle,
                sprite_slot,
                height,
            ) = match self.slots.get(handle)? {
                Actor::Goat(id) => {
                    let g = self
                        .goats
                        .goats()
                        .iter()
                        .find(|g| g.entity_index == slot && g.active)?;
                    (
                        "creature.goat",
                        Some(id.clone()),
                        g.position,
                        g.yaw,
                        g.pitch,
                        Some(g.life),
                        Some(g.max_life),
                        g.observation_lifecycle()?,
                        "presentation.creature.goat.sprite",
                        u16::try_from(g.collision_half_height)
                            .ok()?
                            .saturating_mul(2),
                    )
                }
                Actor::Bee(id) => {
                    let bee = self.bees.0.get(&slot)?;
                    let lifecycle = if !bee.drawing_enabled {
                        ActorLifecycle::Hidden
                    } else if bee.life < 0 {
                        ActorLifecycle::Dying
                    } else {
                        ActorLifecycle::Alive
                    };
                    (
                        "creature.bee",
                        Some(id.clone()),
                        bee.position,
                        bee.yaw,
                        bee.pitch,
                        Some(bee.life),
                        Some(bee.max_life),
                        lifecycle,
                        "presentation.creature.bee.sprite",
                        bee.shift_rot_y.saturating_mul(2),
                    )
                }
                Actor::Dragon(id) => {
                    let row = &self.dragons.roots.get(&slot)?.source;
                    let lifecycle = if !row.drawing_enabled {
                        ActorLifecycle::Hidden
                    } else if row.life < 0 {
                        ActorLifecycle::Dying
                    } else {
                        ActorLifecycle::Alive
                    };
                    (
                        "creature.dragon",
                        Some(id.clone()),
                        row.position,
                        row.yaw,
                        row.pitch,
                        Some(row.life),
                        Some(row.max_life),
                        lifecycle,
                        "presentation.creature.dragon.sprite",
                        u16::try_from(row.shift_rot_y).ok()?.saturating_mul(2),
                    )
                }
                Actor::DragonPart(id) => {
                    let row = self.dragons.parts.get(&slot)?;
                    let lifecycle = if !row.drawing_enabled {
                        ActorLifecycle::Hidden
                    } else if row.life < 0 || row.action == 5 {
                        ActorLifecycle::Dying
                    } else {
                        ActorLifecycle::Alive
                    };
                    (
                        "creature.dragon.part",
                        Some(id.clone()),
                        row.position,
                        row.yaw,
                        row.pitch,
                        Some(row.life),
                        Some(row.max_life),
                        lifecycle,
                        "presentation.creature.dragon.part.sprite",
                        u16::try_from(row.render_fov).ok()?.saturating_mul(2),
                    )
                }
                Actor::Firefly(id) => {
                    let source = &self.fireflies.rows.get(&slot)?.source;
                    let lifecycle = if !source.drawing_enabled {
                        ActorLifecycle::Hidden
                    } else if source.life < 0 {
                        ActorLifecycle::Dying
                    } else {
                        ActorLifecycle::Alive
                    };
                    let sprite = if source.action
                        == crate::native_world::creatures::firefly::FIREFLY_ATTACK_ACTION
                        && self
                            .bound_presentation
                            .sprites
                            .contains_key(&semantic("presentation.creature.firefly.attack"))
                    {
                        "presentation.creature.firefly.attack"
                    } else {
                        "presentation.creature.firefly.sprite"
                    };
                    (
                        "creature.firefly",
                        Some(id.clone()),
                        source.position,
                        source.yaw,
                        source.pitch,
                        Some(source.life),
                        Some(source.max_life),
                        lifecycle,
                        sprite,
                        u16::try_from(source.shift_rot_y).ok()?.saturating_mul(2),
                    )
                }
                Actor::Archer(id) => {
                    let archer = self.archers.0.get(&slot)?;
                    let source = &archer.source;
                    let lifecycle = if !source.drawing_enabled {
                        ActorLifecycle::Hidden
                    } else if source.life < 0 {
                        ActorLifecycle::Dying
                    } else {
                        ActorLifecycle::Alive
                    };
                    let attack = SemanticId::parse("presentation.creature.archer.attack")
                        .expect("static semantic id");
                    let sprite = if source.particle_index != 0
                        && self.bound_presentation.sprites.contains_key(&attack)
                    {
                        "presentation.creature.archer.attack"
                    } else {
                        "presentation.creature.archer.sprite"
                    };
                    (
                        "creature.archer",
                        Some(id.clone()),
                        source.position,
                        source.yaw,
                        source.pitch,
                        Some(source.life),
                        Some(source.max_life),
                        lifecycle,
                        sprite,
                        u16::try_from(source.shift_rot_y).ok()?.saturating_mul(2),
                    )
                }
                Actor::Skeleton(id) => {
                    let row = self.skeletons.0.get(&slot)?;
                    (
                        "creature.skeleton",
                        id.clone(),
                        row.position,
                        row.yaw,
                        row.pitch,
                        Some(row.life),
                        Some(row.max_life),
                        if row.drawing_disabled() {
                            ActorLifecycle::Hidden
                        } else if row.life < 0 {
                            ActorLifecycle::Dying
                        } else {
                            ActorLifecycle::Alive
                        },
                        if row.action == 74
                            && self
                                .bound_presentation
                                .sprites
                                .contains_key(&semantic("presentation.creature.skeleton.attack"))
                        {
                            "presentation.creature.skeleton.attack"
                        } else {
                            "presentation.creature.skeleton.sprite"
                        },
                        u16::try_from(row.array_fov()).ok()?.saturating_mul(2),
                    )
                }
                Actor::CaveCreature(id) => {
                    let row = self.cave_creatures.rows.get(&slot)?;
                    (
                        "creature.creature_24", Some(id.clone()), row.position, row.yaw, row.pitch,
                        Some(row.life), Some(row.max_life),
                        if self.cave_creatures.hidden(slot) { ActorLifecycle::Hidden }
                        else if row.life < 0 { ActorLifecycle::Dying } else { ActorLifecycle::Alive },
                        "presentation.creature.creature_24.sprite", row.half_height.unsigned_abs() * 2,
                    )
                }
                Actor::FireflySplash(splash) => (
                    "effect.water_splash",
                    None,
                    splash.position(),
                    0,
                    0,
                    None,
                    None,
                    if splash.hidden() {
                        ActorLifecycle::Hidden
                    } else {
                        ActorLifecycle::Alive
                    },
                    "presentation.effect.water_splash.sprite",
                    256,
                ),
                Actor::CreatureShot(shot) => {
                    let projectile = &shot.projectile;
                    let slot = shot.shooter.sprite();
                    let sprite = if self
                        .bound_presentation
                        .sprites
                        .contains_key(&semantic(slot))
                    {
                        slot
                    } else {
                        "presentation.spell.fireball.projectile_asset"
                    };
                    (
                        shot.shooter.kind(),
                        None,
                        projectile.position,
                        projectile.yaw,
                        projectile.pitch,
                        None,
                        None,
                        if projectile.active {
                            ActorLifecycle::Alive
                        } else {
                            ActorLifecycle::Hidden
                        },
                        sprite,
                        64,
                    )
                }
                Actor::SkeletonArrow(arrow) => (
                    "projectile.skeleton_arrow",
                    None,
                    arrow.position,
                    arrow.yaw,
                    arrow.pitch,
                    None,
                    None,
                    if arrow.drawing_enabled {
                        ActorLifecycle::Alive
                    } else {
                        ActorLifecycle::Hidden
                    },
                    "presentation.projectile.skeleton_arrow.sprite",
                    arrow.collision_half_height.max(0) as u16 * 2,
                ),
                Actor::ArcherArrow(arrow) => (
                    "projectile.archer_arrow",
                    None,
                    arrow.position,
                    arrow.yaw,
                    arrow.pitch,
                    None,
                    None,
                    if arrow.drawing_enabled {
                        ActorLifecycle::Alive
                    } else {
                        ActorLifecycle::Hidden
                    },
                    "presentation.projectile.archer_arrow.sprite",
                    arrow.collision_half_height.max(0) as u16 * 2,
                ),
                Actor::Effect(kind, row, _) => {
                    use crate::level_definition::EffectKind;
                    let (name, sprite) = match kind {
                        EffectKind::RadialExplosion => (
                            "effect.death_burst",
                            "presentation.effect.death_burst.sprite",
                        ),
                        EffectKind::Impact => {
                            ("effect.impact", "presentation.effect.impact.sprite")
                        }
                        _ => return None,
                    };
                    (
                        name,
                        None,
                        row.position,
                        row.yaw,
                        row.pitch,
                        None,
                        None,
                        if row.drawing_disabled() {
                            ActorLifecycle::Hidden
                        } else {
                            ActorLifecycle::Alive
                        },
                        sprite,
                        u16::try_from(row.array_fov()).ok()?.saturating_mul(2),
                    )
                }
                Actor::SummonExpiryVisual(row) => (
                    "effect.summon_expiry", None, row.position, row.yaw, row.pitch, None, None,
                    if row.drawing_disabled() { ActorLifecycle::Hidden } else { ActorLifecycle::Alive },
                    "presentation.effect.summon_expiry.sprite", 256,
                ),
                Actor::AreaEntry(switch) => (
                    "switch.area_entry",
                    Some(switch.id.clone()),
                    switch.position,
                    0,
                    0,
                    None,
                    None,
                    if switch.fired {
                        ActorLifecycle::Hidden
                    } else {
                        ActorLifecycle::Alive
                    },
                    "presentation.switch.area_entry.sprite",
                    64,
                ),
                Actor::Stone(stone) => (
                    "scenery.stone",
                    Some(stone.id.clone()),
                    stone.position,
                    0,
                    0,
                    None,
                    None,
                    if stone.hidden { ActorLifecycle::Hidden } else { ActorLifecycle::Alive },
                    "presentation.scenery.stone.sprite",
                    250,
                ),
                Actor::SecretPortal(portal) => (
                    "scenery.secret_portal", Some(portal.id.clone()), portal.position,
                    0, 0, None, None, ActorLifecycle::Alive,
                    "presentation.scenery.secret_portal.sprite", 512,
                ),
                Actor::House(id) => {
                    let house = &self.houses.rows.get(&slot)?.source;
                    (
                        "building.house",
                        Some(id.clone()),
                        house.position,
                        0,
                        0,
                        Some(house.life),
                        Some(house.max_life),
                        if !house.active {
                            ActorLifecycle::Hidden
                        } else if house.life < 0 {
                            ActorLifecycle::Dying
                        } else {
                            ActorLifecycle::Alive
                        },
                        "presentation.building.house.sprite",
                        u16::try_from(house.collision_half_height).ok()?.saturating_mul(2),
                    )
                }
                Actor::FireballPickup(pickup) => (
                    "item.spell.fireball",
                    Some(pickup.id.clone()),
                    pickup.position,
                    0,
                    0,
                    None,
                    None,
                    if pickup.hidden {
                        ActorLifecycle::Hidden
                    } else {
                        ActorLifecycle::Alive
                    },
                    SpellSpriteRole::FireballPickup.as_str(),
                    150,
                ),
                Actor::ManaSphere(id, sphere) => (
                    "item.mana_sphere",
                    id.clone(),
                    sphere.position,
                    sphere.yaw,
                    0,
                    None,
                    None,
                    sphere_lifecycle(sphere),
                    "presentation.item.mana_sphere.sprite",
                    64 + 16
                        * u16::from(crate::world::mana::mana_sphere_size_ordinal(sphere.mana)),
                ),
                Actor::Fireball(p) => (
                    SpellKind::Fireball.semantic_name(),
                    None,
                    p.flight.position,
                    p.flight.yaw,
                    p.flight.pitch,
                    None,
                    None,
                    ActorLifecycle::Alive,
                    SpellSpriteRole::FireballProjectile.as_str(),
                    64,
                ),
            };
            // A bound charge image is the source action's presentation;
            // ordinary images may still be replaced by the entity's class.
            let sprite_slot = if matches!(kind, "creature.goat" | "creature.bee" | "creature.archer" | "creature.skeleton" | "creature.firefly" | "creature.dragon" | "creature.creature_24")
                && !matches!(sprite_slot, "presentation.creature.firefly.attack" | "presentation.creature.archer.attack" | "presentation.creature.skeleton.attack") {
                entity_id
                    .as_ref()
                    .and_then(|id| self.world.classes.assigned(id))
                    .and_then(|class| class.sprite())
                    .map_or(sprite_slot, SemanticId::as_str)
            } else {
                sprite_slot
            };
            let source_frame = match self.slots.get(handle)? {
                Actor::FireflySplash(splash) => Some(splash.frame()),
                _ => None,
            };
            let (roll, target) = match self.slots.get(handle)? {
                Actor::CaveCreature(_) => {
                    let row = self.cave_creatures.rows.get(&slot)?;
                    let target = if row.target == super::PLAYER {
                        Some(RuntimeActorId(u64::from(super::PLAYER)))
                    } else {
                        self.live.get(&row.target).copied().map(lifetime_id)
                    };
                    (row.roll, target)
                }
                _ => (0, None),
            };
            Some((
                ActorObservation {
                    actor: actor_id,
                    kind: semantic(kind),
                    entity_id,
                    pose: PresentationPose {
                        x: position.x,
                        y: position.y,
                        z: position.z,
                        yaw,
                        pitch,
                    },
                    roll,
                    life,
                    max_life,
                    target,
                    parent: None,
                    lifecycle,
                },
                sprite_slot,
                height,
                source_frame,
            ))
        });
        actors.chain(self.fireball_impacts.iter().map(|impact| {
            (
                ActorObservation {
                    actor: lifetime_id(impact.actor),
                    kind: semantic("effect.fireball_impact"),
                    entity_id: None,
                    pose: PresentationPose {
                        x: impact.position.x,
                        y: impact.position.y,
                        z: impact.position.z,
                        yaw: impact.yaw,
                        pitch: impact.pitch,
                    },
                    roll: 0,
                    life: None,
                    max_life: None,
                    target: None,
                    parent: None,
                    lifecycle: ActorLifecycle::Alive,
                },
                SpellSpriteRole::FireballImpact.as_str(),
                128,
                None,
            )
        }))
    }

    pub(super) fn publish_activation(&mut self, handle: crate::slot_arena::SlotHandle) {
        let actor = lifetime_id(handle);
        self.events.push(GameEvent {
            sequence: self.events.len() as u64 + 1,
            state_hash: self.state_hash(),
            event_id: semantic("world.activation_group.activated"),
            actor: Some(actor),
            participant: None,
            asset: None,
            economy: None,
        });
    }

    pub(super) fn publish_sound(
        &mut self,
        event: SemanticAudioEvent,
        actor: Option<crate::slot_arena::SlotHandle>,
        position: Position,
    ) {
        let actor = actor.map(lifetime_id);
        let sequence = self.events.len() as u64 + 1;
        let slot = semantic(event.as_str());
        let bound = self.bound_presentation.sounds.get(&slot);
        let asset = bound.map(|bound| GameAssetReference {
            id: bound.artifact_id.as_str().into(),
            content_address: bound.content_address.clone(),
        });
        self.events.push(GameEvent {
            sequence,
            state_hash: self.state_hash(),
            event_id: semantic(event.event_name()),
            actor,
            participant: None,
            asset: asset.clone(),
            economy: None,
        });
        if let (Some(asset), Some(bound)) = (asset, bound) {
            self.audio.insert(
                sequence,
                GameAudioCommand {
                    event_sequence: sequence,
                    state_hash: self.state_hash(),
                    asset,
                    relative_position: [
                        i32::from(
                            position
                                .x
                                .wrapping_sub(self.flight.position.x)
                                .cast_signed(),
                        ),
                        i32::from(
                            position
                                .y
                                .wrapping_sub(self.flight.position.y)
                                .cast_signed(),
                        ),
                        i32::from(position.z) - i32::from(self.flight.position.z),
                    ],
                    playback_rate_hz: bound.metadata.sample_rate,
                    actor,
                    participant: None,
                    sound_flags: 0,
                    volume_q15: 32767,
                    pan_q16: 32767,
                    rate_delta_percent: 0,
                    voice_index: 0,
                    play_type: 1,
                    loop_count: 0,
                    action: AudioAction::Start,
                    pooled_flush_rank: 0,
                },
            );
        }
    }

    pub fn render_observation(&self) -> sim_session::GameRenderObservation {
        let pose = self.pose();
        let presentation_entities = self
            .actor_rows()
            .filter_map(|(actor, slot, height, _)| {
                if actor.lifecycle == ActorLifecycle::Hidden {
                    return None;
                }
                let bound = self.bound_presentation.sprites.get(&semantic(slot))?;
                Some(PresentationEntity {
                    actor: actor.actor,
                    kind: actor.kind,
                    pose: actor.pose,
                    logical_height: height,
                    asset: GameAssetReference {
                        id: bound.artifact_id.as_str().into(),
                        content_address: bound.content_address.clone(),
                    },
                })
            })
            .collect();
        sim_session::GameRenderObservation {
            tick: self.flight.tick,
            effect_head: self.events.len() as u64,
            player_pose: pose,
            player_motion: PlayerMotion {
                target_speed: self.flight.target_speed,
                actual_speed: self.flight.actual_speed,
                strafe_speed: self.flight.strafe_speed,
            },
            player_vitals: PlayerVitals {
                life: self.player_life,
                max_life: self.world.player_max_life,
                mana: self.mana,
                max_mana: self.world.player_mana_capacity,
            },
            source_menu_admission: None,
            return_to_title_requested: false,
            source_scoreboard: Default::default(),
            participant_notifications: vec![],
            player_wall_contact_counter: 0,
            player_hand_selection_flash_ticks: [0; 2],
            source_top_status: Default::default(),
            player_immobilized_ticks: 0,
            source_camera_pose: sim_session::CameraPose {
                x: pose.x,
                y: pose.y,
                z: pose.z,
                yaw: pose.yaw,
                pitch: pose.effective_pitch,
                roll: pose.roll,
            },
            source_camera_fov: self.live.values().find_map(|handle| match self.slots.get(*handle) {
                Some(Actor::SecretPortal(portal)) if portal.sequence.active || portal.sequence.complete => Some(portal.sequence.camera_fov),
                _ => None,
            }).unwrap_or(self.flight.entity_fov),
            player_spells: self.loadout.observations(self.mana, self.player_life >= 0),
            spell_menu_has_any_spell: self.loadout.has_any(),
            spell_menu_wizard_colors: [0; 2],
            spell_menu_panels_opaque: false,
            objective_progress: self.observe_objectives().progress,
            objective_textbox_ticks: 0,
            objective_secret_announcement_record: None,
            exit_sequence_active: self.completed() || self.secret_exit_active() || self.secret_entry_ready(),
            presentation_entities,
        }
    }
}

impl GameSessionBackend for AuthoredMission {
    fn debug_command(&mut self, command: sim_session::console::DebugCommand) -> Result<String, String> {
        self.apply_debug(command)
    }

    fn cheats_used(&self) -> bool {
        self.debug_cheats.sticky_cheated
    }

    type Command = PlayerCommand;
    type Snapshot = AuthoredMissionSnapshot;
    type Error = String;
    fn tick(&self) -> u64 {
        self.flight.tick
    }
    fn presentation_asset(
        &self,
        definition: &GameDefinition,
        id: &SemanticId,
    ) -> Result<sim_definition::BoundPresentationAsset, sim_definition::DefinitionError> {
        let sprites = &self.bound_presentation.sprites;
        match sprites
            .get_key_value(id)
            .or_else(|| sprites.iter().find(|(_, sprite)| &sprite.artifact_id == id))
        {
            Some((slot, sprite)) => Ok(sim_definition::BoundPresentationAsset {
                slot_id: slot.as_str().to_owned(),
                content_address: sprite.content_address.clone(),
                asset: sprite.asset.clone(),
            }),
            None => definition.presentation_asset(id),
        }
    }

    fn completion_status(&self) -> GameCompletionStatus {
        if self.secret_entry_ready() || (self.completed() && !self.secret_exit_active()) {
            GameCompletionStatus::Completed {
                completion: GameCompletion {
                    state_hash: self.state_hash(),
                    statistics: None,
                },
            }
        } else {
            GameCompletionStatus::InProgress
        }
    }
    fn snapshot(&self) -> AuthoredMissionSnapshot {
        AuthoredMissionSnapshot {
            tick: self.tick(),
            pose: self.pose(),
            mana: self.mana,
            remaining_goats: self.remaining_goats(),
            credited_dragon_kills: (self.credited_dragon_kills != 0)
                .then_some(self.credited_dragon_kills),
            credited_firefly_kills: (self.credited_firefly_kills != 0)
                .then_some(self.credited_firefly_kills),
            objective_index: self.objective,
            completed: self.secret_entry_ready() || (self.completed() && !self.secret_exit_active()),
            state_hash: self.state_hash(),
        }
    }
    fn observe_objectives(&self) -> ObjectiveObservation {
        let stages = self
            .definition
            .level_definition()
            .expect("validated authored level")
            .objectives();
        let progress = ObjectiveProgress {
            current_objective: stages
                .get(self.objective)
                .and_then(|stage| SemanticId::parse(stage.id().as_str()).ok()),
            completed_count: self.objective as u32,
            total_count: stages.len() as u32,
            all_objectives_satisfied: self.completed(),
        };
        let stages = stages
            .iter()
            .enumerate()
            .map(|(i, s)| ObjectiveStageObservation {
                id: s.id().clone(),
                condition: s.condition(),
                status: if i < self.objective {
                    ObjectiveStageStatus::Completed
                } else if i == self.objective {
                    ObjectiveStageStatus::Active
                } else {
                    ObjectiveStageStatus::Inactive
                },
            })
            .collect();
        ObjectiveObservation { progress, stages }
    }
    fn observe_actors(
        &self,
        _guard: SessionGuard,
        offset: usize,
        count: usize,
    ) -> Vec<ActorObservation> {
        self.actor_rows()
            .filter(|(actor, _, _, _)| actor.kind.as_str() != "effect.fireball_impact")
            .skip(offset)
            .take(count)
            .map(|(actor, _, _, _)| actor)
            .collect()
    }
    fn observe_economy(
        &self,
        _guard: SessionGuard,
        offset: usize,
        count: usize,
    ) -> Vec<EconomyObservation> {
        self.live
            .values()
            .filter_map(|&handle| {
                let Actor::ManaSphere(_, sphere) = self.slots.get(handle)? else {
                    return None;
                };
                let Position { x, y, z } = sphere.position;
                Some(EconomyObservation {
                    actor: lifetime_id(handle),
                    owner: (sphere.owner_entity_index == super::PLAYER)
                        .then_some(RuntimeParticipantId(u64::from(super::PLAYER))),
                    position: EconomyPosition { x, y, z },
                    lifecycle: sphere_lifecycle(sphere),
                    asset: EconomyAsset::ManaSphere {
                        mana: sphere.mana,
                        assigned_collector: None,
                    },
                })
            })
            .skip(offset)
            .take(count)
            .collect()
    }

    fn observe_terrain_window(&self, request: TerrainWindowRequest) -> Vec<TerrainSample> {
        let world = WorldTerrain {
            planes: &self.world.terrain,
            predicted: &self.predicted,
        };
        request
            .tiles()
            .map(|(x, y)| {
                let p = Position {
                    x: u16::from(x) << 8,
                    y: u16::from(y) << 8,
                    z: 0,
                };
                TerrainSample {
                    ground_height: world.ground_height(p),
                    ceiling_height: world.ceiling_height(p),
                    material_mask: world.material_mask(p),
                    height_edit_protected: false,
                }
            })
            .collect()
    }
    fn events_after(
        &self,
        _guard: SessionGuard,
        cursor: u64,
        limit: usize,
    ) -> Result<EventPage, String> {
        let offset = usize::try_from(cursor).map_err(|_| "event cursor exceeds platform size")?;
        if offset > self.events.len() {
            return Err("event cursor exceeds journal".into());
        }
        let end = offset.saturating_add(limit).min(self.events.len());
        Ok(EventPage {
            requested_cursor: cursor,
            compatibility: None,
            next_cursor: end as u64,
            event_head: self.events.len() as u64,
            has_more: end < self.events.len(),
            events: self.events[offset..end].to_vec(),
        })
    }
    fn audio_for_event(&self, sequence: u64) -> Result<GameAudioCommand, String> {
        self.audio
            .get(&sequence)
            .cloned()
            .ok_or_else(|| "event has no audio binding".into())
    }
    fn step(&mut self, command: PlayerCommand) -> Result<(), String> {
        self.advance(command)
    }
    fn paused_frame(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn reset_for_definition(&mut self, definition: &GameDefinition) -> Result<(), String> {
        let candidate = Self::open(definition, Arc::clone(&self.package))?;
        *self = candidate;
        Ok(())
    }
}
