use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    AuthoredModel6Source, AuthoredModel13Source, AuthoredModel17Source,
    AuthoredModel22Source, AuthoredModel32Source, AuthoredModel53Source,
    AuthoredModel59Source, AuthoredModel76Source, CampaignSpellState,
    SpellReplacement, MANA_ATTRACTION_CLASS, MANA_ATTRACTION_MODEL, Mc2Simulation,
    MissionContentSession, SessionTerrain,
};
use crate::{FlightWorld, Position};

impl Mc2Simulation {
    /// Production seam for a rooted `sub_69250` replacement constructor. The
    /// allocator is intentionally owned by the Level 2 economy so callers
    /// cannot create a second free-slot pool beside the source arena.
    pub fn allocate_spell_replacement(
        &mut self,
        family: u8,
        parent_entity_index: u16,
        position: Position,
    ) -> Option<SpellReplacement> {
        let live = &mut self.session.state.live;
        spell_replacement(
            &mut live.arena,
            &mut live.shared_spells,
            family,
            parent_entity_index,
            position,
        )
    }

    /// Production entry for the authored class-10/model-54 temporary field.
    /// The caller is the rooted Level 2 activation/objective path; the
    /// feature's stage tag supplies the exact source radius/lifetime and the
    /// economy owns allocation, map linkage, reset, and reclaim.
    pub fn allocate_mana_attraction_field(
        &mut self,
        authored_index: u16,
        action: u8,
    ) -> Option<u16> {
        let feature = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| {
                feature.index == authored_index
                    && feature.kind == u16::from(MANA_ATTRACTION_CLASS)
                    && feature.subtype == i16::from(MANA_ATTRACTION_MODEL)
            })?;
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        self.session
            .state
            .live
            .arena
            .allocate_mana_attraction_field(authored_index, position, feature.stage_tag, action)
    }

    /// Materialize one authored class-10/model-6 row through the pinned
    /// `NewAdd0A06_4E5F0` constructor. The Level 2 census contains four such
    /// rows (indices 361..=364); their mission trigger belongs to the
    /// authored-switch runtime, while this seam performs the real
    /// source-arena allocation and callback setup.
    pub fn allocate_authored_model6(
        &mut self,
        authored_index: u16,
    ) -> Option<AuthoredModel6Source> {
        let live = &mut self.session.state.live;
        authored_model6(
            &mut live.arena,
            &mut live.terrain,
            &mut live.mission,
            authored_index,
        )
    }

    /// Materialize one authored class-10/model-59 checkpoint row through the
    /// pinned `ArriveCheckpoint_4EB50` constructor.
    pub fn allocate_authored_model59(
        &mut self,
        authored_index: u16,
    ) -> Option<AuthoredModel59Source> {
        let feature = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| {
                feature.index == authored_index && feature.kind == 10 && feature.subtype == 59
            })?;
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        self.session
            .state
            .live
            .arena
            .allocate_authored_model59(authored_index, position)
    }

    /// Materialize the activation-presence subset of the rooted
    /// class-10/subtype-58 row through remc2 `sub_504B0` (class 10/model
    /// 53/action 58).
    pub fn allocate_authored_model53(
        &mut self,
        authored_index: u16,
    ) -> Option<AuthoredModel53Source> {
        let feature = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| {
                feature.index == authored_index && feature.kind == 10 && feature.subtype == 58
            })?;
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        let source = self
            .session
            .state
            .live
            .arena
            .allocate_authored_model53(authored_index, position)?;
        self.session
            .state
            .live
            .core
            .runtime
            .bind_authored_stage_entity(authored_index, source.source_entity_index);
        Some(source)
    }

    /// Materialize one authored class-11/model-32 objective switch through
    /// the pinned `AddSwitch32_50B80` constructor and the authored row's
    /// stage-tag/objective-selector fields.
    pub fn allocate_authored_model32(
        &mut self,
        authored_index: u16,
    ) -> Option<AuthoredModel32Source> {
        let feature = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| {
                feature.index == authored_index && feature.kind == 11 && feature.subtype == 32
            })?;
        let stage_tag = u16::try_from(feature.stage_tag).ok()?;
        let objective_stage_index = u8::try_from(feature.parameter_1).ok()?;
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        self.session.state.live.arena.allocate_authored_model32(
            authored_index,
            stage_tag,
            objective_stage_index,
            position,
            &self.session.state.live.terrain,
        )
    }

    /// Materialize one authored class-10/model-17 Meteor row through the
    /// pinned `AddMeteor_4ED70` constructor. The callback's source-search
    /// child terrain behavior remains a separate follow-up; this seam owns
    /// the authored parent allocation and its explicit spawn branch.
    pub fn allocate_authored_model17(
        &mut self,
        authored_index: u16,
    ) -> Option<AuthoredModel17Source> {
        let feature = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| {
                feature.index == authored_index && feature.kind == 10 && feature.subtype == 17
            })?;
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        self.session.state.live.arena.allocate_authored_model17(
            authored_index,
            position,
            &self.session.state.live.terrain,
        )
    }

    /// sub_4A310 applies the authored Meteor tier after AddMeteor returns.
    /// Projectile and direct constructor paths retain AddMeteor's defaults.
    pub(super) fn allocate_grouped_meteor(
        &mut self,
        feature: crate::mission_content::authored_feature::AuthoredFeature,
    ) -> Option<AuthoredModel17Source> {
        let tier = if self.session.replay_policy.legacy_authored_effect_tiers {
            None
        } else {
            Some(
                *crate::level_definition::METEOR_PROPERTIES
                    .tiers
                    .get(usize::from(feature.parameter_1))?,
            )
        };
        let mut meteor = self.allocate_authored_model17(feature.index)?;
        if let Some(tier) = tier {
            meteor.subspell_index = tier.damage;
            meteor.max_life = i16::from(tier.impact_duration);
            meteor.life = meteor.max_life;
            let source = self
                .session
                .state
                .live
                .arena
                .objects
                .authored_model17
                .iter_mut()
                .find(|row| row.source_entity_index == meteor.source_entity_index)
                .expect("newly allocated authored Meteor carrier");
            *source = meteor;
        }
        Some(meteor)
    }

    /// Materialize one authored class-10/model-22 Wind row through the
    /// pinned `AddWind_4F040` constructor. This direct constructor preserves
    /// its existing defaults; the grouped source path applies its tier later.
    pub fn allocate_authored_model22(
        &mut self,
        authored_index: u16,
    ) -> Option<AuthoredModel22Source> {
        let feature = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| {
                feature.index == authored_index && feature.kind == 10 && feature.subtype == 22
            })?;
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        let axis_position = Position {
            x: feature.parameter_2.wrapping_shl(8).wrapping_add(128),
            y: feature.parameter_1.wrapping_shl(8).wrapping_add(128),
            z: position.z,
        };
        let semantic = self
            .session
            .definition
            .mechanic_entity_for_authored_record(authored_index)?;
        let properties = self
            .session
            .definition
            .semantic_level()?
            .entity(semantic)?
            .field()?;
        let definition = crate::world::fields::wind::Definition::from_particles(
            &self.session.definition.presentation.particles,
        )
        .ok()?
        .with_content(properties)
        .ok()?;
        let live = &mut self.session.state.live;
        let root = live.arena.allocate_authored_wind(
            authored_index,
            axis_position,
            position,
            &live.terrain,
            definition,
        )?;
        crate::world::fields::register_authored_wind(
            &mut live.arena,
            &mut live.terrain,
            root.source_entity_index,
        );
        Some(root)
    }

    /// `sub_4A310` modifies only the returned parent after AddWind has
    /// copied its eleven child rows. Historical replay keeps the previous
    /// grouped parent so stored receipts remain verifiable.
    pub(super) fn allocate_grouped_wind(
        &mut self,
        feature: crate::mission_content::authored_feature::AuthoredFeature,
    ) -> Option<AuthoredModel22Source> {
        let tier = if self.session.replay_policy.legacy_authored_effect_tiers {
            None
        } else {
            Some(*crate::level_definition::WHIRLWIND_TIERS.get(usize::from(feature.parameter_1))?)
        };
        let mut wind = self.allocate_authored_model22(feature.index)?;
        if let Some(tier) = tier {
            crate::world::fields::wind::apply_authored_tier(&mut wind, tier);
            let source = self
                .session
                .state
                .live
                .arena
                .objects
                .fields
                .authored_model22
                .iter_mut()
                .find(|row| row.source_entity_index == wind.source_entity_index)
                .expect("newly allocated authored Wind carrier");
            *source = wind;
        }
        Some(wind)
    }

    /// Materialize one authored class-10/model-76 Fire Spheres row through
    /// the pinned `AddFireSpheres_4F2A0` constructor.
    pub fn allocate_authored_model76(
        &mut self,
        authored_index: u16,
    ) -> Option<AuthoredModel76Source> {
        let feature = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| {
                feature.index == authored_index && feature.kind == 10 && feature.subtype == 76
            })?;
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        let source = self.session.state.live.arena.allocate_authored_model76(
            authored_index,
            position,
            &self.session.state.live.terrain,
        )?;
        // `AddFireSpheres_4F2A0` calls `SetEntityIndexAndRot_49CD0` with
        // particle 340 for every linked child. The presentation table is the
        // authoritative owner of that selector row, so bind its four axes
        // once after the atomic economy allocation.
        if let Some(particle) = self.session.definition.presentation.particles.get(340) {
            let collision_yaw =
                i16::try_from(particle.rotation_speed / 2).expect("model-76 particle yaw fits i16");
            let collision_pitch =
                i16::try_from(particle.speed / 2).expect("model-76 particle pitch fits i16");
            let collision_roll = collision_pitch;
            let collision_fov = collision_yaw;
            let axes_bound = self.arena.bind_model76_collision_axes(
                source.source_entity_index,
                collision_yaw,
                collision_pitch,
                collision_roll,
                collision_fov,
            );
            debug_assert!(axes_bound);
        }
        let live = &mut self.session.state.live;
        let sectors = live
            .arena
            .model76_children()
            .iter()
            .filter(|child| child.active && child.parent_entity_index == source.source_entity_index)
            .map(|child| (child.source_entity_index, child.position))
            .collect::<Vec<_>>();
        for (slot, position) in sectors {
            crate::world::effects::sync_position(
                &mut live.arena,
                &mut live.terrain,
                slot,
                position,
                true,
                false,
            )
            .expect("source Fire Sphere sectors retain valid map membership");
            crate::world::effects::lighting::admit_source(
                &mut live.arena,
                &live.terrain,
                slot,
                position,
                crate::world::effects::lighting::SourceLight::Fireball,
            );
        }
        crate::world::effects::sync_position(
            &mut live.arena,
            &mut live.terrain,
            source.source_entity_index,
            source.position,
            true,
            false,
        )
        .expect("source Fire Spheres root retains valid map membership");
        Some(source)
    }

    /// Materialize one authored class-10/model-13 row through the pinned
    /// `sub_4EF90` constructor. The group-26 mission trigger is deliberately
    /// kept at this production seam; no objective state is inferred here.
    pub fn allocate_authored_model13(
        &mut self,
        authored_index: u16,
    ) -> Option<AuthoredModel13Source> {
        let feature = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| {
                feature.index == authored_index && feature.kind == 10 && feature.subtype == 13
            })?;
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        self.session.state.live.arena.allocate_authored_model13(
            authored_index,
            position,
            &self.session.state.live.terrain,
        )
    }
}

fn spell_replacement(
    arena: &mut SourceArena,
    spells: &mut CampaignSpellState,
    family: u8,
    parent_entity_index: u16,
    position: Position,
) -> Option<SpellReplacement> {
    let economy_before = arena.clone();
    let replacement = arena.allocate_spell_replacement(family, parent_entity_index, position)?;
    if spells
        .materialize_spell_replacement_pickup(replacement)
        .is_err()
    {
        (*arena) = economy_before;
        return None;
    }
    Some(replacement)
}

fn authored_model6(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    mission: &mut MissionContentSession,
    authored_index: u16,
) -> Option<AuthoredModel6Source> {
    let feature = mission
        .authored_features()
        .iter()
        .copied()
        .find(|feature| {
            feature.index == authored_index && feature.kind == 10 && feature.subtype == 6
        })?;
    let position = feature.world_position(terrain.ground_height(feature.world_position(0)));
    arena.allocate_authored_model6(authored_index, position, &*terrain)
}
