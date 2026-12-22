use crate::Position;
use crate::campaign::source_arena::SourceArena;
use crate::level_definition::SwitchKind;
use crate::native_world::{
    CampaignEntityPresentation, ENTITY_DRAW_DISABLED_BIT, EntitySnapshot, EntitySpecialRelation,
    HouseState, Mc2Simulation, NativeWorldError, ParticleParameter, PlayerSnapshot, Result,
    creatures, source_target,
};
use std::collections::BTreeSet;

impl Mc2Simulation {
    /// Resolve the live world object selected for drawing, respecting slot reuse.
    pub(crate) fn world_sprite_kind(&self, slot: u16) -> Option<crate::level_definition::LevelEntityKind> {
        use crate::campaign::mc2_level_definition::Mc2LevelDefinition;
        use crate::level_definition::{BuildingKind, ItemKind, LevelEntityKind};
        use crate::native_world::ArenaObjectKind;
        let live = &self.session.state.live;
        if let Some(kind) = crate::campaign::world_placements::kind_for_slot(
            self.semantic_level_definition(), &live.arena, slot,
        ) {
            return Some(kind);
        }
        match live.arena.objects.live_arena_kind(slot) {
            Some(ArenaObjectKind::ManaSphere) => return Some(LevelEntityKind::Item(ItemKind::ManaSphere)),
            Some(ArenaObjectKind::AuthoredModel45) => return Some(LevelEntityKind::Building(BuildingKind::House)),
            Some(ArenaObjectKind::AuthoredTree | ArenaObjectKind::AuthoredClass14) =>
                return self.scenery_kind_for_source_slot(slot).map(LevelEntityKind::Scenery)
                    .or_else(|| self.item_kind_for_source_slot(slot).map(LevelEntityKind::Item)),
            Some(_) => return None,
            None => {}
        }
        if live.ordinary.houses().iter().any(|house| house.active && house.entity_index == slot) {
            return Some(LevelEntityKind::Building(BuildingKind::House));
        }
        let row = live.arena.entities.get(usize::from(slot)).filter(|row| row.active)?;
        if (row.class, row.model) == (crate::world::mana::MANA_SPHERE_CLASS, crate::world::mana::MANA_SPHERE_MODEL) {
            return Some(LevelEntityKind::Item(ItemKind::ManaSphere));
        }
        match Mc2LevelDefinition::authored_kind(row.class, row.model) {
            kind @ Some(LevelEntityKind::Item(_) | LevelEntityKind::Scenery(_) | LevelEntityKind::Building(_)) => kind,
            _ => None,
        }
    }

    /// Project live renderable entities through the package's particle table.
    /// The camera-relative selector rules are the same source rules used by
    /// the indexed Rust renderer; unknown modes and missing parameter rows
    /// fail closed instead of becoming a neighboring or client-guessed TMAP.
    /// World draw candidates use the same source near plane and range as the
    /// indexed sprite renderer. The selector census remains separately usable
    /// for lifecycle inspection, regardless of the player's current location.
    pub fn campaign_visible_entity_presentations(
        &self,
        camera_yaw: i16,
    ) -> Result<Vec<CampaignEntityPresentation>> {
        let camera = self.source_camera_pose();
        Ok(self
            .campaign_entity_presentations(camera_yaw)?
            .into_iter()
            .filter(|row| {
                crate::goat_sprite_raster::source_sprite_view(
                    camera.x,
                    camera.y,
                    camera_yaw,
                    row.position.x,
                    row.position.y,
                    crate::goat_sprite_raster::Mode20SpriteProjectionLimits::exact()
                        .render_cutoff_squared,
                )
                .is_ok()
            })
            .collect())
    }

    /// DrawSorcererName reads the current class3 A4 color, not the sprite's
    /// selected asset, a cached ownership list or its source ID.
    pub fn campaign_player_label(
        &self,
        entity_index: u16,
    ) -> Result<Option<crate::native_world::CampaignPlayerLabel>> {
        self.player_label_sources().project(entity_index)
    }

    fn player_label_sources(&self) -> PlayerLabelSources<'_> {
        let live = &self.session.state.live;
        let mut targets = source_target::Context::from_ordinary(&live.goats, &live.ordinary);
        targets.spells = Some(&live.shared_spells);
        targets.collision_shapes = self.session.definition.collision_shapes();
        targets.player = Some((
            live.core.state.entity_index,
            live.core.state.position,
            live.player_life,
        ));
        PlayerLabelSources {
            arena: &live.arena,
            targets,
            spell_players: live.shared_spells.players(),
            players: &live.core.players,
        }
    }

    pub fn campaign_entity_presentations(
        &self,
        camera_yaw: i16,
    ) -> Result<Vec<CampaignEntityPresentation>> {
        let live = &self.session.state.live;
        let observer_entity = live.lockstep_tick.map(|_| live.core.state.entity_index);
        let candidates = SpriteCandidateSources {
            arena: &live.arena,
            houses: live.ordinary.houses(),
            pickups: live.shared_spells.dynamic_pickups(),
            players: &live.core.players,
            observer_entity,
        }
        .collect()?;
        SpriteSelectorSources {
            arena: &live.arena,
            particles: &self.session.definition.presentation.particles,
            camera: self.source_camera_pose(),
            camera_yaw,
            labels: self.player_label_sources(),
        }
        .project(candidates)
    }

    /// Normal completed-objective arrow from GameUI::DrawMinimapMarks_64A10.
    /// The source chooses the first exit-sequence trigger in its source-slot
    /// ordered collision list, not the nearest portal or an authored position.
    pub fn campaign_exit_objective_target(&self) -> Option<(u16, crate::Position)> {
        let local = usize::from(self.runtime().local_player_slot);
        if self.runtime().objectives.get(local)?.is_level_end == 0 {
            return None;
        }
        let dynamic_slots = self
            .world_objects()
            .live_arena_slots()
            .into_iter()
            .map(|(slot, _)| slot)
            .collect::<BTreeSet<_>>();
        self.entities()
            .iter()
            .filter(|entity| {
                entity.active
                    && !dynamic_slots.contains(&entity.index)
                    && self.switch_kind_for_source_slot(entity.index)
                        == Some(SwitchKind::ExitSequenceTrigger)
            })
            .map(|entity| (entity.index, entity.position))
            .chain(
                self.world_objects()
                    .authored_switch_producers()
                    .iter()
                    .filter(|source| {
                        source.active
                            && self.switch_kind_for_source_slot(source.source_entity_index)
                                == Some(SwitchKind::ExitSequenceTrigger)
                    })
                    .map(|source| (source.source_entity_index, source.position)),
            )
            .min_by_key(|(slot, _)| *slot)
    }

    /// Return the source `str_D93C0` byte-2 flags for one entity-parameter
    /// selector. Level 2 presentation carries the selector from the raw
    /// entity record's byte 74; consumers need this single source-owned byte
    /// for model-45 help admission and must not inspect the table or
    /// substitute an entity-pool slot.
    #[must_use]
    pub fn entity_parameter_flags(&self, selector: u8) -> Option<u8> {
        self.session
            .definition
            .presentation
            .entity_parameters
            .get(usize::from(selector))
            .map(|record| record[2])
    }

    /// Project live buildings selected by the semantic objective's validated
    /// BLDGPRM chain. Presentation shares the objective evaluator's definition;
    /// it must not infer this chain from scene objects or a neighboring level.
    #[must_use]
    pub fn campaign_building_objective_targets(&self, stage_index: usize) -> Vec<(u16, Position)> {
        let Some(objective) = self
            .session
            .definition
            .semantic_level()
            .and_then(|level| level.objectives().get(stage_index))
        else {
            return Vec::new();
        };
        let Some(chain) = self
            .session
            .definition
            .standing_building_chain(objective.id())
        else {
            return Vec::new();
        };
        self.session
            .state
            .live
            .ordinary
            .current_building_rows(&self.session.state.live.arena)
            .into_iter()
            .filter(|(_, selector, _)| chain.contains(selector))
            .map(|(slot, _, position)| (slot, position))
            .collect()
    }
}

/// Canonical MC2 mode-17 flying-carpet wizard sprite particle index for a
/// player color index (0..8). Colors 1..=7 map directly via MC2's offline
/// `TransformPlayerColorIndex` table (`272 + [0, 1, 4, 3, 2, 5, 7, 6][color]`);
/// color 0 (whose single-player particle 44 has `base_tmap = 0`) uses 278 when
/// viewed by another human participant in co-op.
pub(super) const fn wizard_particle_for_color(color: u8) -> u16 {
    const TABLE: [u16; 8] = [278, 273, 276, 275, 274, 277, 279, 278];
    TABLE[(color as usize) & 7]
}

// Immutable projection views retain only the actual owners of sprite and label
// inputs. They cannot access session mutation, replay policy or mission selection.
// Fixed source slots still resolve their current occupants on every projection.
type SpriteCandidate = (u16, u16, u16, i16, Position, u32);

struct SpriteCandidateSources<'a> {
    arena: &'a SourceArena,
    houses: &'a [HouseState],
    pickups: &'a [EntitySnapshot],
    players: &'a [PlayerSnapshot],
    observer_entity: Option<u16>,
}

impl SpriteCandidateSources<'_> {
    fn collect(&self) -> Result<Vec<SpriteCandidate>> {
        let dynamic_slots = self
            .arena
            .objects
            .live_arena_slots()
            .into_iter()
            .map(|(slot, _)| slot)
            .collect::<BTreeSet<_>>();
        let house_slots = self
            .houses
            .iter()
            .filter(|house| house.active)
            .map(|house| house.entity_index)
            .collect::<BTreeSet<_>>();
        let mut candidates = self
            .arena
            .entities()
            .iter()
            .filter(|entity| {
                entity.active
                    && !entity.drawing_disabled()
                    && !dynamic_slots.contains(&entity.index)
                    && !house_slots.contains(&entity.index)
                    && crate::native_world::effects::renderable_source(entity)
            })
            // Both DrawSprites_3E360 and the reflected sub_3FD60 reject
            // control-byte bits 0 and 5 before selecting a particle. These
            // lifecycle hide flags are distinct from DisableEntityDrawing04.
            // In multi-human sessions, hide the current observer's own body
            // in first-person and project other live human wizards even when
            // slot zero retains its single-player bit 0.
            .filter(|entity| {
                if let Some(observer) = self.observer_entity {
                    if entity.index == observer {
                        return false;
                    }
                    if entity.class == 3 && entity.model == 0 {
                        return entity.control_flags & 0x20 == 0;
                    }
                }
                entity.control_flags & 0x21 == 0
            })
            .filter_map(|entity| {
                let mut particle = entity.particle_parameter_index?;
                let mut control_flags = entity.control_flags;
                if self.observer_entity.is_some() && entity.class == 3 && entity.model == 0 {
                    control_flags &= !1;
                    if particle == 44 {
                        let color = match entity.special_relation {
                            EntitySpecialRelation::PlayerState(slot) => self
                                .players
                                .iter()
                                .find(|p| p.slot == slot && p.entity_index == entity.index)
                                .map_or(slot, PlayerSnapshot::player_color_index),
                            _ => 0,
                        };
                        particle = wizard_particle_for_color(color);
                    }
                }
                Some((
                    entity.index,
                    entity.source_id,
                    particle,
                    entity.yaw,
                    entity.position,
                    control_flags,
                ))
            })
            .collect::<Vec<_>>();
        // Authored spell pickups own live shared-spell records in arena
        // slots; the imported table is shadowed above. Use their constructor
        // particle and current source hide flags through acquisition/reclaim.
        candidates.extend(
            self.houses
                .iter()
                .filter(|house| house.active && house.control_flags & 0x421 == 0)
                .map(|house| {
                    // AddHouse0A_2D_38330 selects particle177 plus the raw
                    // owning player's color after consuming Possession.
                    let color = self
                        .players
                        .iter()
                        .find(|player| {
                            house.owner_entity_index != 0
                                && player.entity_index == house.owner_entity_index
                        })
                        .map_or(0, |player| u16::from(player.player_color_index()));
                    (
                        house.entity_index,
                        house.source_id,
                        177 + color,
                        0,
                        house.position,
                        house.control_flags,
                    )
                }),
        );
        candidates.extend(
            self.pickups
                .iter()
                .filter(|entity| {
                    entity.active
                        && entity.class == 15
                        && !entity.drawing_disabled()
                        && entity.control_flags & 0x21 == 0
                        && dynamic_slots.contains(&entity.index)
                })
                .filter_map(|entity| {
                    entity.particle_parameter_index.map(|particle| {
                        (
                            entity.index,
                            entity.source_id,
                            particle,
                            entity.yaw,
                            entity.position,
                            entity.control_flags,
                        )
                    })
                }),
        );
        candidates.extend(
            self.arena
                .objects
                .authored_class5()
                .iter()
                .filter(|source| source.active && source.drawing_enabled)
                .filter(|source| source.model != 3)
                .filter(|source| {
                    self.arena
                        .objects
                        .authored_fireflies()
                        .iter()
                        .find(|runtime| runtime.source_entity_index == source.source_entity_index)
                        .is_none_or(|runtime| runtime.control_flags & 0x21 == 0)
                })
                .filter(|source| {
                    self.arena
                        .objects
                        .authored_dragons()
                        .iter()
                        .find(|runtime| runtime.source_entity_index == source.source_entity_index)
                        .is_none_or(|runtime| runtime.control_flags & 0x21 == 0)
                })
                .map(|source| {
                    // Typed class-5 owners retain the live source identity,
                    // including summoned creatures whose ID is their caster.
                    // The imported slot is only the fallback for other models.
                    let source_id = self
                        .arena
                        .objects
                        .authored_class5_archer()
                        .iter()
                        .find(|row| row.source_entity_index == source.source_entity_index)
                        .map(|row| row.entity_id)
                        .or_else(|| {
                            self.arena
                                .objects
                                .authored_fireflies()
                                .iter()
                                .find(|row| row.source_entity_index == source.source_entity_index)
                                .map(|row| row.entity_id)
                        })
                        .or_else(|| {
                            self.arena
                                .objects
                                .authored_dragons()
                                .iter()
                                .find(|row| row.source_entity_index == source.source_entity_index)
                                .map(|row| row.entity_id)
                        })
                        .unwrap_or(source.source_entity_index);
                    (
                        source.source_entity_index,
                        source_id,
                        source.particle_index,
                        source.yaw,
                        source.position,
                        self.arena
                            .objects
                            .authored_fireflies()
                            .iter()
                            .find(|row| row.source_entity_index == source.source_entity_index)
                            .map(|row| row.control_flags)
                            .or_else(|| {
                                self.arena
                                    .objects
                                    .authored_dragons()
                                    .iter()
                                    .find(|row| {
                                        row.source_entity_index == source.source_entity_index
                                    })
                                    .map(|row| row.control_flags)
                            })
                            .unwrap_or_else(|| {
                                self.arena.entities()[usize::from(source.source_entity_index)]
                                    .control_flags
                            }),
                    )
                }),
        );
        candidates.extend(
            self.arena
                .objects
                .house_residents()
                .iter()
                .filter(|row| row.active && row.drawing_enabled && row.control_flags & 0x21 == 0)
                .map(|row| {
                    (
                        row.source_entity_index,
                        row.source_id,
                        row.render_parameter_index,
                        row.yaw,
                        row.position,
                        row.control_flags,
                    )
                }),
        );
        candidates.extend(
            self.arena
                .objects
                .bee_creatures()
                .iter()
                .filter(|source| {
                    source.active && source.drawing_enabled && source.control_flags & 0x21 == 0
                })
                .map(|source| {
                    (
                        source.source_entity_index,
                        source.entity_id,
                        source.particle_index,
                        source.yaw,
                        source.position,
                        source.control_flags,
                    )
                }),
        );
        // These are live arena occupants, not imported entity rows. Keep
        // constructor particle identities in the MC2 adapter and read poses
        // from the same carriers stepped by the ordinary source scheduler.
        for arrow in self.arena.objects.authored_class5_archer_children().iter().filter(|arrow| {
            arrow.active && arrow.drawing_enabled && arrow.control_flags & (ENTITY_DRAW_DISABLED_BIT | 0x21) == 0
        }) {
            candidates.push((
                arrow.source_entity_index,
                arrow.entity_id,
                arrow.particle_index,
                arrow.yaw,
                arrow.position,
                arrow.control_flags,
            ));
        }
        candidates.extend(
            self.arena
                .objects
                .fireball_projectiles()
                .iter()
                .filter(|source| {
                    source.active && !source.drawing_disabled && source.control_flags & 0x21 == 0
                })
                .map(|source| {
                    (
                        source.source_entity_index,
                        source.owner_entity_index,
                        source.visual_index,
                        source.yaw,
                        source.position,
                        source.control_flags,
                    )
                }),
        );
        for flyer in self.arena.objects.castle_projectiles().iter().filter(|flyer| {
            flyer.active && !flyer.drawing_disabled && flyer.control_flags & (ENTITY_DRAW_DISABLED_BIT | 0x21) == 0
        }) {
            candidates.push((
                flyer.source_entity_index,
                flyer.owner_entity_index,
                crate::spells::castle::source::CASTLE_PROJECTILE_RENDER_INDEX,
                flyer.yaw,
                flyer.position,
                flyer.control_flags,
            ));
        }
        candidates.extend(
            self.arena
                .objects
                .possession_projectiles()
                .iter()
                .filter(|source| source.active)
                .map(|source| {
                    (
                        source.source_entity_index,
                        source.source_id_entity_index,
                        crate::spells::possession::POSSESSION_PROJECTILE_RENDER_INDEX,
                        source.yaw,
                        source.position,
                        u32::from(source.acquisition_attempted) * 2
                            | u32::from(source.threat_accounted) * 0x2000,
                    )
                }),
        );
        candidates.extend(
            self.arena
                .objects
                .model17_spawned_children()
                .iter()
                .filter(|source| {
                    source.active
                        && source.control_flags & 0x421 == 0
                        && (source.source_class, source.model, source.action) == (10, 0, 0)
                })
                .map(|source| {
                    (
                        source.source_entity_index,
                        source.parent_entity_id,
                        crate::spells::fireball::FIREBALL_IMPACT_RENDER_INDEX,
                        source.yaw,
                        source.position,
                        source.control_flags,
                    )
                }),
        );
        // NewAdd0A0C's Possession mailbox effect deliberately has hide bit 1;
        // it is not a visible explosion, even while its ownership pulse lives.
        // Castle pennants and balloons share the owner's texture ordering.
        let source_owner_color = |relation: u16| -> Result<Option<u16>> {
            self.players
                .iter()
                .find(|player| relation != 0 && player.entity_index == relation)
                .map(|player| {
                    [0_u16, 1, 4, 3, 2, 5, 7, 6]
                        .get(usize::from(player.player_color_index()))
                        .copied()
                        .ok_or_else(|| {
                            NativeWorldError::new("campaign owner color is out of bounds")
                        })
                })
                .transpose()
        };
        for castle in self.arena.objects.live_castles().filter(|castle| {
            castle.active && castle.control_flags & (ENTITY_DRAW_DISABLED_BIT | 0x21) == 0
        }) {
            // Keep the simulation's root parameter intact. Only the standard
            // pennant has a team bank. Preserve any other live animation.
            let mut parameter = castle.source_particle_parameter;
            if parameter == crate::spells::castle::source::CASTLE_ROOT_RENDER_INDEX {
                parameter += source_owner_color(castle.source_id_entity_index)?.unwrap_or(0);
            }
            candidates.push((
                castle.source_entity_index,
                castle.source_id_entity_index,
                parameter,
                castle.shift_yaw,
                castle.position,
                castle.control_flags,
            ));
        }
        // Spheres retain their particle from the actual model-39 callback.
        for sphere in self.arena.objects.spheres().iter().filter(|sphere| {
            sphere.active
                && !sphere.pending_delete
                && sphere.control_flags & (ENTITY_DRAW_DISABLED_BIT | 0x21) == 0
        }) {
            candidates.push((
                sphere.source_entity_index,
                sphere.source_entity_index,
                sphere.particle_index,
                sphere.yaw,
                sphere.position,
                sphere.control_flags,
            ));
        }
        for balloon in self.arena.objects.castle_children().iter().filter(|child| {
            child.active
                && !child.drawing_disabled()
                && child.control_flags & 0x21 == 0
                && (child.source_class, child.model, child.action) == (3, 3, 9)
        }) {
            let owner_color = source_owner_color(balloon.id_entity_index)?.ok_or_else(|| {
                NativeWorldError::new("campaign Castle balloon has no qualified player color")
            })?;
            candidates.push((
                balloon.source_entity_index,
                balloon.id_entity_index,
                balloon.visual_index + owner_color,
                balloon.yaw.cast_signed(),
                balloon.position,
                balloon.control_flags,
            ));
        }
        candidates.extend(crate::native_world::effects::sprite_sources(self.arena));
        candidates.extend(creatures::player_lifecycle::presentation_candidates(
            self.arena.objects.player_death_markers(),
        ));
        candidates.extend(crate::world::scenery::trees::sprite_sources(
            self.arena.objects.authored_trees(),
        ));
        candidates.extend(crate::world::items::sprite_sources(
            self.arena.objects.authored_class14(),
        ));
        candidates.extend(self.arena.objects.fields.sprite_sources());
        candidates.extend(creatures::creature_15::mc2::presentation_candidates(
            self.arena.objects.castle_defenders(),
        ));
        candidates.extend(creatures::worm::dynamic::presentation_candidates(
            self.arena,
        ));
        candidates.extend(crate::native_world::creatures::dragon::presentation_candidates(self.arena));
        candidates.sort_unstable_by_key(|(slot, ..)| *slot);
        Ok(candidates)
    }
}

struct PlayerLabelSources<'a> {
    arena: &'a SourceArena,
    targets: source_target::Context<'a>,
    spell_players: &'a [PlayerSnapshot],
    players: &'a [PlayerSnapshot],
}

impl PlayerLabelSources<'_> {
    fn project(
        &self,
        entity_index: u16,
    ) -> Result<Option<crate::native_world::CampaignPlayerLabel>> {
        let Some(header) = self.arena.entities.get(usize::from(entity_index)) else {
            return Ok(None);
        };
        // Ordinary constructors publish class/model in the actual source
        // header. Other families need no player-status/A4 interpretation.
        if !header.active || header.class != 3 || !matches!(header.model, 0 | 1) {
            return Ok(None);
        }
        let Some(body) = source_target::status_parent(self.arena, self.targets, entity_index)
            .map_err(NativeWorldError::new)?
        else {
            return Ok(None);
        };
        if !body.active || body.class != 3 || !matches!(body.model, 0 | 1) {
            return Ok(None);
        }
        let player_color_index = match body.special_relation {
            EntitySpecialRelation::PlayerState(slot) => self
                .spell_players
                .iter()
                .chain(self.players.iter())
                .find(|player| player.slot == slot)
                .map(PlayerSnapshot::player_color_index)
                .ok_or_else(|| NativeWorldError::new("sorcerer label has no current A4 player"))?,
            // NewEvent's shared unk_F42B0x byte38 is zero-initialized; only
            // the real player constructor writes a per-player color.
            EntitySpecialRelation::GlobalSpecialState => 0,
            EntitySpecialRelation::None => {
                return Err(NativeWorldError::new("sorcerer label has no A4 relation"));
            }
        };
        let source_name =
            crate::campaign::backend::source_scoreboard::source_name_bytes(player_color_index)
                .ok_or_else(|| {
                    NativeWorldError::new("sorcerer label color is outside the source roster")
                })?;
        let mut name_bytes = [0; 32];
        if source_name.len() >= name_bytes.len() {
            return Err(NativeWorldError::new(
                "source sorcerer name exceeds the label buffer",
            ));
        }
        name_bytes[..source_name.len()].copy_from_slice(source_name);
        Ok(Some(crate::native_world::CampaignPlayerLabel {
            player_color_index,
            name_bytes,
            name_len: source_name.len() as u8,
            life: body.life,
            max_life: body.max_life,
        }))
    }
}

struct SpriteSelectorSources<'a> {
    arena: &'a SourceArena,
    particles: &'a [ParticleParameter],
    camera: sim_session::CameraPose,
    camera_yaw: i16,
    labels: PlayerLabelSources<'a>,
}

impl SpriteSelectorSources<'_> {
    fn project(&self, candidates: Vec<SpriteCandidate>) -> Result<Vec<CampaignEntityPresentation>> {
        let camera_yaw = self.camera_yaw;
        candidates
            .into_iter()
            .map(
                |(
                    entity_index,
                    source_id,
                    render_parameter_index,
                    yaw,
                    position,
                    control_flags,
                )| {
                    let parameter = self
                        .particles
                        .get(usize::from(render_parameter_index))
                        .ok_or_else(|| {
                            NativeWorldError::new(format!(
                                "campaign entity {} particle parameter {} is absent",
                                entity_index, render_parameter_index
                            ))
                        })?;
                    let (orientation_sector, selected_tmap, mirrored) = match parameter.render_mode
                    {
                        17 => crate::goat_sprite_raster::mode17_selector_for_base(
                            parameter.base_tmap,
                            yaw,
                            camera_yaw,
                        ),
                        19 => crate::goat_sprite_raster::mode19_selector_for_base(
                            parameter.base_tmap,
                            yaw,
                            camera_yaw,
                        ),
                        20 => crate::goat_sprite_raster::mode20_selector_for_base(
                            parameter.base_tmap,
                            yaw,
                            camera_yaw,
                        ),
                        // Direct source modes ignore the entity animation byte;
                        // mode21 still retains its special pivot downstream.
                        0 | 1 | 21 => (0, parameter.base_tmap, false),
                        11 | 36 => {
                            let frame = u16::from(crate::native_world::effects::animation_frame(
                                self.arena,
                                entity_index,
                                render_parameter_index,
                            ));
                            (0, parameter.base_tmap.wrapping_add(frame), false)
                        }
                        mode => {
                            return Err(NativeWorldError::new(format!(
                                "campaign entity {} uses unsupported render mode {mode}",
                                entity_index
                            )));
                        }
                    };
                    let camera = self.camera;
                    let distance_squared =
                        crate::campaign::sprite_render::source_sprite_distance_squared(
                            camera.x, camera.y, camera_yaw, position.x, position.y,
                        );
                    let pixels = crate::campaign::sprite_render::source_sprite_pixel_metadata(
                        parameter.byte_10,
                        distance_squared,
                    )
                    .map_err(NativeWorldError::new)?;
                    let tile = ((position.x >> 8) as u8, (position.y >> 8) as u8);
                    let draw_order = self
                        .arena
                        .objects
                        .map_chains
                        .entity_chain(tile.0, tile.1)
                        .iter()
                        .position(|slot| *slot == entity_index)
                        .map_or(u32::MAX, |ordinal| ordinal as u32);
                    let primary_depth_adjustment = if control_flags & 0x2000_0000 != 0 {
                        let body = self
                            .arena
                            .entities()
                            .get(usize::from(entity_index))
                            .ok_or_else(|| {
                                NativeWorldError::new("multipart sprite has no source entity")
                            })?;
                        let parent_slot = u16::from_le_bytes(
                            body.record_bytes()[54..56]
                                .try_into()
                                .expect("source word32"),
                        );
                        let parent = self
                            .arena
                            .entities()
                            .get(usize::from(parent_slot))
                            .ok_or_else(|| {
                                NativeWorldError::new(
                                    "multipart sprite parent is outside the source arena",
                                )
                            })?;
                        crate::campaign::sprite_render::source_multipart_primary_depth_adjustment(
                            body.record_bytes()[63],
                            parent.yaw as u16,
                            camera_yaw,
                        )
                        .map_err(NativeWorldError::new)?
                    } else {
                        0
                    };
                    Ok(CampaignEntityPresentation {
                        entity_index,
                        source_id,
                        render_parameter_index,
                        base_tmap: parameter.base_tmap,
                        selected_tmap,
                        logical_height: parameter.rotation_speed,
                        render_mode: parameter.render_mode,
                        orientation_sector,
                        mirrored,
                        position,
                        yaw,
                        pixel_mode: pixels.pixel_mode,
                        // sub_48120 initializes playersColors[*][2] to 0x7B
                        // for all eight players in Day, Night and Cave.
                        owner_color: 0x7b,
                        brightness: pixels.brightness,
                        draw_order,
                        control_flags,
                        primary_depth_adjustment,
                        player_label: self.labels.project(entity_index)?,
                    })
                },
            )
            .collect()
    }
}
