//! Campaign settlement and dolmen session state.
use crate::native_world::*;

// Existing campaign receipts hash the original derived Debug form. Keep its
// source-era struct label stable even though the runtime type is now `Dolmen`.
struct ReceiptDolmen<'a>(&'a Dolmen);

impl std::fmt::Debug for ReceiptDolmen<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Level2Dolmen")
            .field("baseline", &self.0.baseline)
            .field("entity", &self.0.entity)
            .field("map_cell", &self.0.map_cell)
            .finish()
    }
}

struct ReceiptDolmens<'a>(&'a [Dolmen]);

impl std::fmt::Debug for ReceiptDolmens<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_list()
            .entries(self.0.iter().map(ReceiptDolmen))
            .finish()
    }
}

#[cfg(test)]
mod dolmen_definition_tests;

#[cfg(test)]
mod settlement_death_tests;

impl SettlementState {
    /// Materialize an authored dolmen into the shared arena and the existing
    /// action-6 carrier. Allocation and map links use the live source arena.
    pub(crate) fn allocate_authored_dolmen(
        &mut self,
        arena: &mut crate::campaign::source_arena::SourceArena,
        terrain: &mut SessionTerrain,
        particles: &[ParticleParameter],
        position: Position,
        definition: crate::level_definition::DolmenDefinition,
    ) -> std::result::Result<Option<u16>, String> {
        definition.validate()?;
        let particle = particles.get(39).ok_or("dolmen requires particle 39")?;
        let animation_limit = campaign_shared_families::particle_animation_limit(particle.render_mode)
            .ok_or("dolmen particle 39 has an invalid animation mode")?;
        let array_yaw = i16::try_from(particle.rotation_speed / 2)
            .map_err(|_| "dolmen particle 39 rotation exceeds source range")?;
        let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
            return Ok(None);
        };
        let rng = arena.new_event_rng(slot);
        let pose = campaign_shared_families::ParticlePose {
            animation_limit,
            array_yaw,
            array_pitch: definition.horizontal_half_extent,
            array_roll: definition.horizontal_half_extent,
            array_fov: definition.vertical_half_extent,
        };
        arena.entities[usize::from(slot)] =
            campaign_shared_families::construct_dolmen_source(slot, rng, position, pose);
        arena.objects.source_rng.insert(slot, rng);
        crate::world::effects::sync_position(arena, terrain, slot, position, true, false)?;
        let entity = arena.entities[usize::from(slot)].clone();
        let dolmen = Dolmen {
            baseline: entity.clone(),
            entity,
            map_cell: ((position.x >> 8) as u8, (position.y >> 8) as u8),
        };
        let mut dolmens = self.dolmens.to_vec();
        dolmens.retain(|old| old.entity.index != slot);
        dolmens.push(dolmen);
        self.dolmens = dolmens.into_boxed_slice();
        Ok(Some(slot))
    }

    pub(in crate::native_world) fn from_campaign_parts(
        entities: &[EntitySnapshot],
        players: &[PlayerSnapshot],
        runtime: &RuntimeSnapshot,
        presentation: &PresentationSelectors,
        terrain_planes: &TerrainPlanes,
        house_build_footprints: BTreeMap<u8, CastleBuildFootprint>,
        house_parameters: &BTreeMap<u8, HouseParameter>,
    ) -> Result<Self> {
        let houses = HouseFamily::from_campaign_entities(entities, house_parameters)
            .map_err(NativeWorldError::new)?;
        let villagers = if entities.iter().any(|entity| {
            entity.active && entity.class == VILLAGER_CLASS && entity.model == VILLAGER_MODEL
        }) {
            let config = VillagerBehaviorConfig::from_parameter_record(
                presentation.entity_parameters.get(100).ok_or_else(|| {
                    NativeWorldError::new("campaign Villager parameter row 100 is absent")
                })?,
            )
            .map_err(NativeWorldError::new)?;
            VillagerFamily::from_campaign_entities(entities, config)
                .map_err(NativeWorldError::new)?
        } else {
            VillagerFamily::empty(VillagerBehaviorConfig::LEVEL_ONE)
        };
        let dolmens = entities
            .iter()
            .filter(|entity| {
                entity.active && entity.class == 2 && entity.model == 2 && entity.action == 6
            })
            .map(|entity| Dolmen::from_campaign_entity(entity, terrain_planes))
            .collect::<Result<Vec<_>>>()?
            .into_boxed_slice();
        let player_entities = players
            .iter()
            .take(usize::from(runtime.player_count))
            .filter_map(|player| entities.get(usize::from(player.entity_index)))
            .filter(|entity| entity.active)
            .cloned()
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Ok(Self {
            house_build_footprints,
            house_parameters: house_parameters.clone(),
            houses,
            villagers,
            dolmens,
            players: player_entities,
            population_census: u32::try_from(
                entities
                    .iter()
                    .filter(|entity| {
                        entity.active
                            && entity.class == VILLAGER_CLASS
                            && entity.model == VILLAGER_MODEL
                    })
                    .count(),
            )
            .expect("campaign Villager count fits u32"),
        })
    }

    pub(in crate::native_world) fn from_parts(
        terrain: SessionTerrain,
        entities: Box<[EntitySnapshot]>,
        players: Box<[PlayerSnapshot]>,
        presentation: PresentationSelectors,
        house_build_footprints: BTreeMap<u8, CastleBuildFootprint>,
    ) -> Result<Self> {
        let houses =
            HouseFamily::from_level_two_entities(&entities).map_err(NativeWorldError::new)?;
        let villager_config = VillagerBehaviorConfig::from_parameter_record(
            presentation.entity_parameters.get(100).ok_or_else(|| {
                NativeWorldError::new("missing Level 2 villager parameter row 101")
            })?,
        )
        .map_err(NativeWorldError::new)?;
        if villager_config != VillagerBehaviorConfig::LEVEL_TWO {
            return Err(NativeWorldError::new(
                "Level 2 villager parameter row 101 does not match the shared movement config",
            ));
        }
        let villagers = VillagerFamily::from_level_two_entities(&entities, villager_config)
            .map_err(NativeWorldError::new)?;
        let dolmens = [108_u16, 109, 110]
            .iter()
            .map(|slot| {
                Dolmen::from_entity(
                    entities.get(usize::from(*slot)).ok_or_else(|| {
                        NativeWorldError::new(format!("missing Level 2 dolmen {slot}"))
                    })?,
                    terrain.planes(),
                )
            })
            .collect::<Result<Vec<_>>>()?
            .into_boxed_slice();
        validate_level2_ordinary_census(&entities, &presentation)?;
        let player_entities = players
            .iter()
            .filter_map(|player| entities.get(usize::from(player.entity_index)))
            .filter(|entity| entity.active)
            .cloned()
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let population_census = u32::try_from(
            villagers
                .villagers()
                .iter()
                .filter(|villager| villager.active)
                .count(),
        )
        .expect("Level 2 ordinary population census fits u32");
        Ok(Self {
            house_build_footprints,
            house_parameters: (0..=u8::MAX)
                .filter_map(|index| {
                    HouseParameter::level_two(index)
                        .or_else(|| HouseParameter::level_one(index))
                        .map(|parameter| (index, parameter))
                })
                .collect(),
            houses,

            villagers,

            dolmens,

            players: player_entities,

            population_census,
        })
    }

    #[must_use]
    pub fn houses(&self) -> &[HouseState] {
        self.houses.houses()
    }

    pub(crate) fn take_inactive_houses(&mut self) -> Vec<HouseState> {
        self.houses.reclaim_inactive()
    }

    pub(crate) fn reclaim_inactive_villagers(&mut self) {
        self.villagers.reclaim_inactive();
    }

    /// Skeleton conversion hides the imported arena row and its typed owner
    /// together. Allocation failure does not undo the source hide.
    pub(crate) fn disable_villager_source(&mut self, source_slot: u16) -> bool {
        self.villagers.disable_source_slot(source_slot)
    }

    pub(crate) fn step_villager_source(
        &mut self,
        arena: &mut crate::campaign::source_arena::SourceArena,
        terrain: &mut SessionTerrain,
        source_slot: u16,
        frozen_building_slots: &[u16],
        runtime: &mut RuntimeSnapshot,
        models: &[Vec<u16>; 29],
        players: &[u16],
        particles: &[ParticleParameter],
    ) -> std::result::Result<creatures::settlements::SettlementVillagerStep, String> {
        let source_handle = arena
            .handle(source_slot)
            .ok_or_else(|| format!("Villager {source_slot} has no current source handle"))?;
        use crate::villager::VillagerViews;
        let needs = self.villagers.views_for_visit(source_slot);
        let mut views = if needs == VillagerViews::None {
            Vec::new()
        } else {
            arena.settlement_source_views(
                &self.houses,
                self.villagers.villagers(),
                &self.house_parameters,
            )
        };
        for view in &mut views {
            // A current tracked target still resolves through the arena;
            // only the search traverses the pass-start building membership.
            if view.villager_entry_eligible {
                view.villager_entry_eligible =
                    frozen_building_slots.contains(&view.source_entity_index);
            }
        }
        let targets = if needs == VillagerViews::Stage {
            creatures::settlements::stage::targets(arena, &views, self.villagers.villagers())
        } else {
            Vec::new()
        };
        let mut stage = creatures::settlements::stage::StageContext {
            runtime: Some(runtime),
            targets: &targets,
            models,
            players,
            effects: Vec::new(),
        };
        let requested_effects = self.villagers.step_source_slot_with_entry(
            source_slot,
            terrain,
            &views,
            Some(&mut stage),
            |target| arena.try_enter_settlement_house(&mut self.houses, target),
        );
        let mut effects = Vec::with_capacity(requested_effects.len() + 1);
        for effect in requested_effects {
            let VillagerStepEffect::DeathRequested(request) = effect else {
                effects.push(effect);
                continue;
            };
            if request.mana > 0 {
                // 36BA0 writes the dying RNG before NewEvent, even if the
                // allocation fails or replaces that very source address.
                arena.entities[usize::from(source_slot)]
                    .set_entity_rng(request.source_rng_after_death);
                arena
                    .objects
                    .source_rng
                    .insert(source_slot, request.source_rng_after_death);
                crate::world::effects::spawn_death_mana_sphere(
                    arena,
                    terrain,
                    source_slot,
                    request.position,
                    request.yaw,
                    request.mana,
                    request.owner_entity_index,
                )?;
                if !crate::world::effects::clear_replacement_mana_owner(arena, source_slot)?
                    && arena.handle(source_slot) == Some(source_handle)
                {
                    arena.entities[usize::from(source_slot)].set_source_player_entity_index(0);
                }
                if let Some(villager) = self
                    .villagers
                    .villagers_mut()
                    .iter_mut()
                    .find(|row| row.entity_index == source_slot)
                {
                    villager.owner_entity_index = 0;
                }
                arena.objects.source_owner.insert(source_slot, 0);
            }
            // KillEntity reads the current address after its mana attempt.
            // A replacement sphere supplies its own id, flags and position.
            let current = source_target::read(
                arena,
                source_target::Context {
                    houses: Some(&self.houses),
                    villagers: Some(&self.villagers),
                    collision_shapes: crate::native_world::ParticleCollisionShapes::from_source(particles),
                    ..Default::default()
                },
                source_slot,
            )?
            .ok_or_else(|| format!("Villager death lost source address {source_slot}"))?;
            let burst = if current.control_flags & 0x0010_0000 == 0 {
                let birth = crate::world::effects::spawn_death_burst(
                    arena,
                    terrain,
                    particles,
                    source_slot,
                    current.position,
                    current.source_id,
                )?;
                effects.push(VillagerStepEffect::DeathBurst {
                    source_entity_index: source_slot,
                    position: current.position,
                });
                birth
            } else {
                None
            };
            crate::world::effects::hide_birth_replacement(arena, source_slot, burst)?;
            self.villagers.disable_source_slot(source_slot);
            effects.push(VillagerStepEffect::DisableSourceSlot {
                source_entity_index: source_slot,
            });
        }
        if arena.handle(source_slot) == Some(source_handle)
            && let Some(villager) = self
                .villagers
                .villagers()
                .iter()
                .find(|row| row.entity_index == source_slot)
        {
            let source = arena
                .entities
                .get_mut(usize::from(source_slot))
                .filter(|row| row.active && row.class == 5 && row.model == villager.model)
                .ok_or_else(|| format!("Villager {source_slot} lost its imported arena header"))?;
            villager.publish_source(source);
            arena
                .objects
                .map_chains
                .sync_entity(crate::renderable_map_chain::RenderableMapSeed {
                    entity_index: source_slot,
                    active: true,
                    x: villager.position.x,
                    y: villager.position.y,
                })
                .map_err(|error| format!("Villager {source_slot} map publication: {error}"))?;
            if let Some(target) = villager.target_entity_index
                && let Some(house) = self
                    .houses
                    .houses()
                    .iter()
                    .find(|house| house.entity_index == target)
            {
                house.publish_source(&mut arena.entities[usize::from(target)]);
            }
        }
        let spell_awards = creatures::settlements::runtime::apply_effects(
            arena,
            &mut self.villagers,
            terrain,
            particles,
            stage.effects,
        )?;
        Ok(creatures::settlements::SettlementVillagerStep {
            effects,
            spell_awards,
        })
    }

    pub(crate) fn step_settlement_source(
        &mut self,
        arena: &mut crate::campaign::source_arena::SourceArena,
        terrain: &mut SessionTerrain,
        source_slot: u16,
        frozen_building_slots: &[u16],
        runtime: &mut RuntimeSnapshot,
        models: &[Vec<u16>; 29],
        players: &[u16],
        particles: &[ParticleParameter],
    ) -> std::result::Result<Option<creatures::settlements::SettlementPopulationStep>, String> {
        arena.step_settlement_resident_slot(
            source_slot,
            terrain,
            &mut self.houses,
            &mut self.villagers,
            frozen_building_slots,
            &self.house_parameters,
            &self.house_build_footprints,
            runtime,
            models,
            players,
            particles,
        )
    }

    pub(crate) fn settlement_building_slots(
        &self,
        arena: &crate::campaign::source_arena::SourceArena,
    ) -> Vec<u16> {
        arena
            .settlement_source_views(
                &self.houses,
                self.villagers.villagers(),
                &self.house_parameters,
            )
            .into_iter()
            .filter(|row| row.active && row.class == 10 && row.model == 45)
            .map(|row| row.source_entity_index)
            .collect()
    }

    pub(crate) fn current_building_rows(
        &self,
        arena: &crate::campaign::source_arena::SourceArena,
    ) -> Vec<(u16, u8, Position)> {
        let mut rows = arena
            .live_model45_buildings()
            .into_iter()
            .map(|(slot, selector, position)| (slot, (selector, position)))
            .collect::<BTreeMap<_, _>>();
        let dynamic = arena
            .live_arena_slots()
            .into_iter()
            .map(|(slot, _)| slot)
            .collect::<BTreeSet<_>>();
        for house in self.houses.houses() {
            if house.active {
                rows.insert(house.entity_index, (house.building_index, house.position));
            } else if !dynamic.contains(&house.entity_index) {
                rows.remove(&house.entity_index);
            }
        }
        rows.into_iter()
            .map(|(slot, (selector, position))| (slot, selector, position))
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn house_mut(&mut self, source_slot: u16) -> Option<&mut HouseState> {
        self.houses.house_mut(source_slot)
    }

    pub(crate) fn advance_house_source_phase(&mut self, source_slot: u16) -> Option<u8> {
        self.houses.advance_source_phase(source_slot)
    }

    #[must_use]
    pub fn villagers(&self) -> &[VillagerState] {
        self.villagers.villagers()
    }

    pub(crate) fn bind_frame_zero_villager_variant(
        &mut self,
        entity_index: u16,
        package_position: Position,
        authored_position: Position,
        package_max_life: i32,
        authored_max_life: i32,
    ) -> Result<()> {
        self.villagers
            .bind_frame_zero_semantic_variant(
                entity_index,
                package_position,
                authored_position,
                package_max_life,
                authored_max_life,
            )
            .map_err(NativeWorldError::new)
    }

    #[must_use]
    pub fn dolmens(&self) -> &[Dolmen] {
        &self.dolmens
    }

    #[must_use]
    pub fn player_interaction_flags(&self) -> Vec<(u16, u32)> {
        self.players
            .iter()
            .map(|entity| (entity.index, entity.control_flags))
            .collect()
    }

    #[must_use]
    pub fn reset_hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(REMC2_SPEC_COMMIT.as_bytes());
        hasher.update(self.population_census.to_le_bytes());
        hasher.update(b"settlement-construction-bank-v1");
        for (selector, parameter) in &self.house_parameters {
            hasher.update([*selector, parameter.flags, parameter.destruction_successor]);
            hasher.update(parameter.life_mana_scalar.to_le_bytes());
        }
        hasher.update(
            format!(
                "{:?}{:?}{:?}",
                self.houses,
                self.villagers,
                ReceiptDolmens(&self.dolmens)
            )
            .as_bytes(),
        );
        for entity in &self.players {
            hasher.update(entity.record_bytes());
        }
        format!("{:x}", hasher.finalize())
    }

    /// Source `sub_1B8C0` decrements the class-5 population census when a
    /// movement attempt exhausts all headings and kills the resident. Keep
    /// this counter in the reset-scoped ordinary package; the Level 2 mission
    /// allocator is a separate, later sink and must not be inferred here.
    #[must_use]
    pub const fn population_census(&self) -> u32 {
        self.population_census
    }

    pub(in crate::native_world) fn apply_villager_effects(&mut self, effects: &[VillagerStepEffect]) {
        for effect in effects {
            if matches!(effect, VillagerStepEffect::PopulationCensusDecrement { .. }) {
                self.population_census = self.population_census.saturating_sub(1);
            }
        }
    }

    pub fn step_house_action_52(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> Vec<HouseStepEvent> {
        self.houses.step_source_slot(source_slot, terrain)
    }

    pub(crate) fn bind_frame_zero_house_position(
        &mut self,
        entity_index: u16,
        package_position: Position,
        authored_position: Position,
    ) -> Result<()> {
        self.houses
            .bind_frame_zero_semantic_position(entity_index, package_position, authored_position)
            .map_err(NativeWorldError::new)
    }

    pub(in crate::native_world) fn apply_house_terrain_events(
        &mut self,
        economy: &mut crate::campaign::source_arena::SourceArena,
        goats: &mut crate::goat::GoatFamily,
        events: &[HouseStepEvent],
        terrain: &mut SessionTerrain,
        historical_demolition: bool,
    ) -> Result<()> {
        for event in events {
            match *event {
                HouseStepEvent::ConstructionPass {
                    entity_index,
                    source_id,
                    position,
                    building_index,
                    remaining,
                    first_pass,
                } => {
                    if first_pass {
                        let footprint = self
                            .house_build_footprints
                            .get(&building_index)
                            .ok_or_else(|| {
                                NativeWorldError::new(format!(
                                    "Level 2 House BUILD footprint {building_index} is absent"
                                ))
                            })?;
                        let (width, height) = (footprint.width, footprint.height);
                        crate::world::terrain::disasters::mc2::burial::footprint(
                            economy,
                            Some(crate::native_world::area_damage::ActorDomains::new(goats, self)),
                            position,
                            width,
                            height,
                            source_id,
                        )
                        .map_err(NativeWorldError::new)?;
                    }
                    let footprint = self
                        .house_build_footprints
                        .get(&building_index)
                        .ok_or_else(|| {
                            NativeWorldError::new(format!(
                                "Level 2 House BUILD footprint {building_index} is absent"
                            ))
                        })?;
                    terrain
                        .apply_house_construction_with_clearance(
                            position,
                            Some(remaining),
                            footprint,
                            self.houses
                                .houses()
                                .iter()
                                .find(|house| house.entity_index == entity_index)
                                .ok_or_else(|| {
                                    NativeWorldError::new("construction lost its House carrier")
                                })?
                                .parameter
                                .flags
                                & 4
                                == 0,
                        )
                        .map_err(NativeWorldError::new)?;
                }
                HouseStepEvent::ConstructionCompleted {
                    entity_index,
                    position,
                    building_index,
                    ..
                } => {
                    let footprint = self
                        .house_build_footprints
                        .get(&building_index)
                        .ok_or_else(|| {
                            NativeWorldError::new(format!(
                                "Level 2 House BUILD footprint {building_index} is absent"
                            ))
                        })?;
                    terrain
                        .apply_house_construction_with_clearance(
                            position,
                            None,
                            footprint,
                            self.houses
                                .houses()
                                .iter()
                                .find(|house| house.entity_index == entity_index)
                                .ok_or_else(|| {
                                    NativeWorldError::new(
                                        "construction completion lost its House carrier",
                                    )
                                })?
                                .parameter
                                .flags
                                & 4
                                == 0,
                        )
                        .map_err(NativeWorldError::new)?;
                }
                HouseStepEvent::RemoveFootprint {
                    entity_index,
                    attacker_entity_index,
                    position,
                    building_index,
                    occupants,
                    rng,
                    ..
                } => {
                    let produces_residents = self
                        .houses
                        .houses()
                        .iter()
                        .find(|house| house.entity_index == entity_index)
                        .is_some_and(|house| house.parameter.produces_villagers());
                    let footprint = self
                        .house_build_footprints
                        .get(&building_index)
                        .ok_or_else(|| {
                            NativeWorldError::new(format!(
                                "Level 2 House BUILD footprint {building_index} is absent"
                            ))
                        })?;
                    // `RemoveCastleStage_385C0` attempts each NewEvent in
                    // row-major order before lowering that cell. A null
                    // allocation skips only the birth.
                    let mut spawn = |terrain: &mut SessionTerrain, resident: HouseRemovalResident| {
                        let request = HouseResidentRequest {
                            position: resident.position,
                            model: resident.model,
                            action: resident.action,
                            attacker_entity_index,
                        };
                        if let Some(slot) = economy.allocate_house_resident_at(
                            entity_index,
                            request,
                            terrain,
                            !historical_demolition,
                        ) {
                            economy.initialize_demolition_resident_mailbox(
                                slot,
                                attacker_entity_index,
                            );
                        }
                    };
                    let outcome = if historical_demolition {
                        let outcome = terrain.apply_house_removal(
                            position, rng, occupants, produces_residents, footprint,
                        ).map_err(NativeWorldError::new)?;
                        for resident in outcome.residents.iter().copied() {
                            spawn(terrain, resident);
                        }
                        outcome
                    } else {
                        terrain.apply_house_removal_with_births(
                            position, rng, occupants, produces_residents, footprint, spawn,
                        ).map_err(NativeWorldError::new)?
                    };
                    self.houses
                        .commit_removal_state(
                            entity_index,
                            outcome.final_rng,
                            outcome.final_occupants,
                        )
                        .map_err(NativeWorldError::new)?;
                }
                HouseStepEvent::ResidentRequested {
                    entity_index,
                    attacker_entity_index,
                    position,
                    model,
                    action,
                } => {
                    let owner_entity_index = self
                        .houses
                        .houses()
                        .iter()
                        .find(|house| house.entity_index == entity_index)
                        .map_or(0, |house| house.owner_entity_index);
                    let request = HouseResidentRequest {
                        position,
                        model,
                        action,
                        attacker_entity_index,
                    };
                    // `AddHouse0A_2D_38330` mutates the House before
                    // NewEvent. A null result simply produces no resident.
                    let _ = economy.allocate_house_resident(
                        entity_index,
                        owner_entity_index,
                        request,
                        terrain,
                    );
                }
                HouseStepEvent::Possessed {
                    entity_index,
                    owner_entity_index,
                    payload: _,
                } => {
                    economy.prepare_sound(entity_index, owner_entity_index, -1, 4);
                    economy.set_house_owner_relation(entity_index, owner_entity_index);
                }
                HouseStepEvent::Damaged { .. } | HouseStepEvent::DestructionStarted { .. } => {}
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn step_villager_action_105(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> Vec<VillagerStepEffect> {
        let mut source_views = self
            .houses
            .houses()
            .iter()
            .map(house_source_entity_view)
            .chain(
                self.villagers
                    .villagers()
                    .iter()
                    .map(villager_source_entity_view),
            )
            .collect::<Vec<_>>();
        source_views.sort_unstable_by_key(|view| view.source_entity_index);
        self.villagers
            .step_source_slot(source_slot, terrain, &source_views, &mut self.houses)
    }

    pub fn inject_house_damage(
        &mut self,
        source_slot: u16,
        damage: i32,
        attacker: i16,
    ) -> Result<()> {
        self.houses
            .inject_damage(source_slot, damage, attacker)
            .map_err(NativeWorldError::new)
    }

    pub fn submit_house_possession(
        &mut self,
        source_slot: u16,
        owner_entity_index: u16,
        payload: u32,
    ) -> Result<()> {
        self.houses
            .submit_possession(source_slot, owner_entity_index, payload)
            .map_err(NativeWorldError::new)
    }

    pub fn inject_villager_damage(
        &mut self,
        source_slot: u16,
        damage: i32,
        attacker: i16,
    ) -> Result<()> {
        self.villagers
            .inject_damage(source_slot, damage, attacker)
            .map_err(NativeWorldError::new)
    }

    /// Resolve each configured player address at the callback's current
    /// source boundary. These are fixed addresses, so an intervening NewEvent
    /// occupant wins over any cached player identity.
    pub(crate) fn dolmen_source_contacts(
        &self,
        arena: &crate::campaign::source_arena::SourceArena,
        context: source_target::Context<'_>,
        source_slot: u16,
        player_slots: &[u16],
    ) -> std::result::Result<Vec<EntitySnapshot>, String> {
        let dolmen = self.dolmens.iter().find(|row| row.entity.index == source_slot)
            .ok_or_else(|| format!("unknown dolmen source slot {source_slot}"))?;
        let mut contacts = Vec::new();
        for &slot in player_slots {
            let Some(player) = source_target::read(arena, context, slot)? else {
                continue;
            };
            if player.life < 0 {
                continue;
            }
            let shape = player.collision.ok_or_else(|| {
                format!("dolmen contact target {slot} has no current collision axes")
            })?;
            let stone = &dolmen.entity;
            let dx = i32::from(player.position.x.wrapping_sub(stone.position.x).cast_signed()).abs();
            let dy = i32::from(player.position.y.wrapping_sub(stone.position.y).cast_signed()).abs();
            let dz = (i32::from(player.position.z) + i32::from(shape.vertical_offset)
                - i32::from(stone.position.z) - i32::from(stone.array_yaw())).abs();
            if dx < i32::from(shape.half_width) + i32::from(stone.array_pitch())
                && dy < i32::from(shape.half_depth) + i32::from(stone.array_roll())
                && dz < i32::from(shape.half_height) + i32::from(stone.array_fov())
                && let Some(parent) = source_target::status_parent(arena, context, slot)?
            {
                contacts.push(parent);
            }
        }
        Ok(contacts)
    }

    /// The action-6 pose update follows contact publication.
    pub(crate) fn step_dolmen_source_pose(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> std::result::Result<DolmenStep, String> {
        self.dolmens.iter_mut().find(|row| row.entity.index == source_slot)
            .map(|row| row.step_action_6(terrain))
            .ok_or_else(|| format!("unknown dolmen source slot {source_slot}"))
    }

    #[cfg(test)]
    pub(crate) fn step_dolmen_action_6(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> Result<DolmenStep> {
        let index = self
            .dolmens
            .iter()
            .position(|dolmen| dolmen.entity.index == source_slot)
            .ok_or_else(|| {
                NativeWorldError::new(format!("unknown Level 2 dolmen {source_slot}"))
            })?;
        let dolmen_entity = self.dolmens[index].entity.clone();
        for player in &mut self.players {
            if player.active && player.life >= 0 && source_intersects(&dolmen_entity, player)
            {
                player.record[17] |= 0x10;
                player.control_flags = u32::from_le_bytes([
                    player.record[16],
                    player.record[17],
                    player.record[18],
                    player.record[19],
                ]);
            }
        }
        Ok(self.dolmens[index].step_action_6(terrain))
    }
}


#[cfg(test)]
mod source30_house_action_51_tests;
