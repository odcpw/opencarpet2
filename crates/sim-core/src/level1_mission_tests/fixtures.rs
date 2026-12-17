#[derive(Clone, Copy)]
struct FlatWorld;

impl FlightWorld for FlatWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        0
    }

    fn angle_flags(&self, _tile: crate::Tile) -> u8 {
        0
    }
}

#[derive(Clone, Copy)]
struct CastleHandProbeWorld;

impl FlightWorld for CastleHandProbeWorld {
    fn ground_height(&self, position: Position) -> i16 {
        if position.x == 19_744 && position.y == 20_000 {
            2_001
        } else {
            0
        }
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        0
    }

    fn angle_flags(&self, _tile: crate::Tile) -> u8 {
        0
    }
}

#[derive(Clone, Copy)]
struct CastleProjectileTerrainWorld;

impl FlightWorld for CastleProjectileTerrainWorld {
    fn ground_height(&self, position: Position) -> i16 {
        if position.y < 20_000 && position.y > 19_000 {
            2_500
        } else {
            0
        }
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        0
    }

    fn angle_flags(&self, _tile: crate::Tile) -> u8 {
        0
    }
}

#[derive(Clone, Copy)]
struct UniformMaterialWorld {
    material_mask: u32,
}

impl FlightWorld for UniformMaterialWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        self.material_mask
    }

    fn angle_flags(&self, _tile: crate::Tile) -> u8 {
        0
    }
}

struct OneBlockedTileWorld {
    blocked_x: u8,
    blocked_y: u8,
}

struct InvalidCastleTileWorld;

struct CastleAngleWorld {
    first: Tile,
    second: Tile,
}

#[derive(Clone, Copy)]
struct RaisedMaterialWorld {
    ground_height: i16,
    material_mask: u32,
}

impl FlightWorld for RaisedMaterialWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        self.ground_height
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        self.material_mask
    }

    fn angle_flags(&self, _tile: crate::Tile) -> u8 {
        0
    }
}

impl FlightWorld for InvalidCastleTileWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        0
    }

    fn angle_flags(&self, _tile: crate::Tile) -> u8 {
        0x80
    }
}

impl FlightWorld for CastleAngleWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        u32::MAX
    }

    fn angle_flags(&self, tile: crate::Tile) -> u8 {
        u8::from(tile == self.first || tile == self.second) << 7
    }
}

impl FlightWorld for OneBlockedTileWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, position: Position) -> u32 {
        if (position.x >> 8) as u8 == self.blocked_x && (position.y >> 8) as u8 == self.blocked_y {
            1
        } else {
            0
        }
    }

    fn angle_flags(&self, _tile: crate::Tile) -> u8 {
        0
    }
}

#[derive(Clone, Copy)]
struct OneCornerSlopeWorld {
    tile_x: u8,
    tile_y: u8,
    raw_height: i16,
}

impl FlightWorld for OneCornerSlopeWorld {
    fn ground_height(&self, position: Position) -> i16 {
        if position.x >> 8 == u16::from(self.tile_x)
            && position.y >> 8 == u16::from(self.tile_y)
            && position.x & 0x00ff == 0
            && position.y & 0x00ff == 0
        {
            self.raw_height * 32
        } else {
            0
        }
    }

    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }

    fn material_mask(&self, _position: Position) -> u32 {
        0
    }

    fn angle_flags(&self, _tile: crate::Tile) -> u8 {
        0
    }
}

const EXPECTED_SOURCE_EXPERIENCE: [i32; 26] = [
    23, 9, 0, 2, 2, 2, 2, 3, 2, 19, 3, 1, 2, 2, 2, 3, 4, 7, 15, 2, 5, 2, 1, 2, 3, 3,
];

const EXPECTED_SPHERES: [(u16, i16, i16, i16, i16, i32); 3] = [
    (701, -119, -87, 210, 1_743, 1_009),
    (702, 10, 64, 173, 970, 12),
    (703, -183, 146, 232, 1_317, 135),
];

const EXPECTED_PARENT_RNG: [u16; 4] = [0x1234, 0xfecf, 0xc3ca, 0x0d25];

fn authored_bytes() -> Vec<u8> {
    let mut bytes =
        vec![0_u8; AUTHORED_FEATURE_OFFSET + AUTHORED_FEATURE_COUNT * AUTHORED_FEATURE_BYTES];
    for (index, kind, subtype, x, y, group, tag) in [
        (21, 14, 5, 216, 213, 4, 4),
        (31, 15, 2, 194, 213, 1, 1),
        (99, 11, 32, 0, 0, 1, 2),
        (104, 11, 0, 0, 0, 1, 7),
        (100, 15, 3, 202, 212, 11, 1),
        (101, 5, 4, 202, 209, 3, 3),
        (102, 5, 4, 202, 217, 3, 3),
        (103, 5, 4, 195, 217, 3, 3),
        (105, 11, 32, 0, 0, 2, 3),
        (106, 5, 4, 195, 209, 3, 3),
        (108, 5, 19, 217, 126, 6, 6),
        (109, 11, 17, 0, 0, 3, 11),
        (132, 14, 3, 97, 221, 4, 4),
        (134, 5, 19, 213, 125, 6, 6),
        (135, 5, 19, 211, 132, 6, 6),
        (137, 11, 12, 75, 218, 4, 10),
        (138, 10, 59, 97, 220, 4, 4),
        (139, 10, 59, 97, 222, 4, 4),
        (140, 14, 5, 214, 215, 4, 4),
        (141, 14, 5, 214, 211, 4, 4),
        (153, 11, 32, 0, 0, 3, 5),
        (154, 2, 1, 0, 0, 6, 0),
        (155, 2, 0, 0, 0, 1, 0),
        (156, 2, 0, 0, 0, 1, 0),
        (157, 2, 0, 0, 0, 1, 0),
        (158, 2, 0, 0, 0, 1, 0),
        (159, 2, 0, 0, 0, 1, 0),
        (160, 2, 0, 0, 0, 1, 0),
        (161, 2, 0, 0, 0, 1, 0),
        (162, 2, 0, 0, 0, 1, 0),
        (163, 2, 0, 0, 0, 1, 0),
        (164, 2, 0, 0, 0, 1, 0),
        (168, 2, 0, 0, 0, 1, 0),
        (169, 2, 0, 0, 0, 1, 0),
        (170, 2, 0, 0, 0, 1, 0),
        (171, 2, 0, 0, 0, 1, 0),
        (172, 2, 0, 0, 0, 1, 0),
        (173, 2, 0, 0, 0, 1, 0),
        (174, 2, 0, 0, 0, 1, 0),
        (175, 2, 0, 0, 0, 1, 0),
        (189, 5, 19, 209, 129, 6, 6),
        (190, 11, 32, 0, 0, 5, 6),
        (193, 5, 19, 215, 129, 6, 6),
        (231, 11, 1, 0, 0, 2, 8),
        (232, 11, 0, 0, 0, 8, 9),
        (233, 14, 5, 218, 211, 4, 4),
        (253, 10, 59, 114, 212, 12, 12),
        (304, 14, 5, 218, 215, 4, 4),
        (305, 11, 0, 217, 213, 4, 33),
        (306, 5, 19, 217, 210, 33, 33),
        (307, 5, 3, 110, 97, 4, 4),
        (308, 11, 16, 134, 98, 4, 34),
        (309, 5, 3, 90, 37, 34, 34),
        (310, 5, 3, 51, 32, 34, 34),
        (311, 5, 3, 53, 147, 34, 34),
    ] {
        let offset = AUTHORED_FEATURE_OFFSET + index * AUTHORED_FEATURE_BYTES;
        bytes[offset..offset + 2].copy_from_slice(&u16::to_le_bytes(kind));
        bytes[offset + 2..offset + 4].copy_from_slice(&i16::to_le_bytes(subtype));
        bytes[offset + 4..offset + 6].copy_from_slice(&u16::to_le_bytes(x));
        bytes[offset + 6..offset + 8].copy_from_slice(&u16::to_le_bytes(y));
        bytes[offset + 8..offset + 10].copy_from_slice(&i16::to_le_bytes(group));
        if index == usize::from(LEVEL1_EXIT_SWITCH_FEATURE) {
            bytes[offset + 10..offset + 12].copy_from_slice(&u16::to_le_bytes(2));
        } else if index == 305 {
            bytes[offset + 10..offset + 12].copy_from_slice(&u16::to_le_bytes(8));
        } else if index == 308 {
            bytes[offset + 10..offset + 12].copy_from_slice(&u16::to_le_bytes(7));
        }
        bytes[offset + 12..offset + 14].copy_from_slice(&i16::to_le_bytes(tag));
    }
    bytes
}

fn qualified_house_state() -> crate::house::HouseState {
    let private_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
    let world = crate::native_world::NativeWorld::load(
        private_root.join("generated/level1-export-m"),
        private_root.join("generated/level1-asset-closure.json"),
    )
    .expect("validated Level 1 owner package");
    crate::house::HouseState::from_snapshot(&world.entities()[1]).expect("house one")
}

fn dispatch_isolated_source_turn(mission: &mut Level1MissionState, player: &FlightState) {
    mission.begin_source_turn_at(player.position);
    for source_slot in 1..ENTITY_POOL_SIZE {
        mission.dispatch_source_slot(
            &FlatWorld,
            player,
            u16::try_from(source_slot).expect("source slot fits u16"),
            false,
            false,
            None,
        );
    }
}

fn resident_source_view(
    mission: &Level1MissionState,
    player: &FlightState,
    source_slot: u16,
) -> SourceEntityView {
    mission
        .source_entity_views(player, &[])
        .into_iter()
        .find(|view| view.source_entity_index == source_slot)
        .expect("resident source view")
}

fn generated_i64(row: &serde_json::Value, field: &str) -> i64 {
    row[field]
        .as_i64()
        .unwrap_or_else(|| panic!("generated field {field} is a signed integer"))
}

#[test]
fn exact_level1_actor_manifest_is_decoded() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    assert_eq!(template.actors().len(), 45);
    let first_archer = template
        .actors()
        .iter()
        .find(|actor| actor.authored_index == 101)
        .unwrap();
    assert_eq!(
        first_archer.position,
        Position {
            x: (202 << 8) + 128,
            y: (209 << 8) + 128,
            z: 0,
        }
    );
    assert_eq!(
        template
            .actors()
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::Archer)
            .count(),
        4
    );
    assert_eq!(
        template
            .actors()
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::Firefly)
            .count(),
        6
    );
    assert_eq!(
        template
            .actors()
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::MultipartHead)
            .count(),
        4
    );
    assert_eq!(
        template
            .actors()
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::ExperienceScroll)
            .count(),
        5
    );
    assert_eq!(
        template
            .actors()
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::Tree)
            .count(),
        18
    );
    assert_eq!(
        template
            .actors()
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::Stone)
            .count(),
        1
    );
    assert_eq!(
        template
            .actors()
            .iter()
            .filter(|actor| actor.kind == Level1ActorKind::CheckpointSmokeEmitter)
            .count(),
        3
    );
}

#[test]
fn fireflies_bind_to_level1_stage_row_and_source_constructor_values() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(6);
    let fireflies = mission
        .actors()
        .iter()
        .filter(|actor| actor.kind == Level1ActorKind::Firefly && actor.active)
        .collect::<Vec<_>>();
    assert_eq!(fireflies.len(), 5);
    for (phase, firefly) in fireflies.into_iter().enumerate() {
        assert!(firefly.active);
        assert_eq!(firefly.action, FIREFLY_STAGE_ACTION);
        assert_eq!(firefly.stage_var_1, 8);
        assert_eq!(firefly.stage_var_2, 1);
        assert_eq!(firefly.max_life, FIREFLY_CLASS_PROPERTIES.max_life);
        assert_eq!(firefly.life, FIREFLY_CLASS_PROPERTIES.max_life);
        assert_eq!(firefly.min_speed, FIREFLY_CLASS_PROPERTIES.minimum_speed);
        assert_eq!(firefly.actual_speed, FIREFLY_CLASS_PROPERTIES.minimum_speed);
        assert_eq!(firefly.max_speed, FIREFLY_CLASS_PROPERTIES.maximum_speed);
        assert_eq!(firefly.phase, phase as u8);
        assert_eq!(firefly.collision_half_width, 85);
        assert_eq!(firefly.collision_vertical_offset, 100);
        assert_eq!(firefly.collision_half_height, 51);
    }
}

#[test]
fn shared_actor_collision_precedes_water_and_creates_damaging_impact() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    let projectile_id = 77;
    let projectile_slot = mission
        .arena
        .pool
        .allocate(SourceOccupant::PlayerFireball(projectile_id))
        .expect("player projectile source slot");
    let target_position = Position {
        x: 20_000,
        y: 20_000,
        z: 0,
    };
    mission.set_external_collision_targets([CollisionTarget {
        entity_index: 50,
        position: target_position,
        collision_half_width: 128,
        collision_vertical_offset: 75,
        collision_half_height: 128,
        active: true,
    }]);
    mission
        .projectiles
        .push(Level1Projectile::PlayerFireball(FireballProjectile {
            id: projectile_id,
            source_entity_index: projectile_slot,
            owner_entity_index: 152,
            position: Position {
                z: 50,
                ..target_position
            },
            yaw: 0,
            pitch: 0,
            speed: 0,
            life_ticks: FIREBALL_LIFETIME_TICKS,
            payload: FIREBALL_PAYLOAD,
            target_entity_index: 0,
            acquisition_initialized: false,
            active: true,
        }));
    let player = FlightState {
        entity_index: 152,
        position: Position {
            x: 30_000,
            y: 30_000,
            z: 1_000,
        },
        ..FlightState::default()
    };

    mission.step_projectiles(
        &RaisedMaterialWorld {
            ground_height: 100,
            material_mask: 1,
        },
        &player,
    );

    assert!(!mission.projectiles[0].active());
    assert_eq!(mission.impacts.len(), 1);
    assert_eq!(mission.impacts[0].model, FIREBALL_IMPACT_MODEL);
    assert_eq!(mission.impacts[0].position, target_position);
    assert_eq!(mission.impacts[0].external_target_entity_index, 50);
    assert!(
        mission
            .events
            .iter()
            .all(|event| !matches!(event, Level1MissionEvent::WaterSplashed { .. }))
    );
}

#[test]
fn impact_area_mailbox_hits_every_overlapping_non_owner() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 1_000);
    mission.activate_group(6);
    let fireflies = mission
        .actors
        .iter()
        .enumerate()
        .filter(|(_, actor)| actor.kind == Level1ActorKind::Firefly)
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let owner_index = fireflies[0];
    let target_index = fireflies[1];
    let position = Position {
        x: 20_000,
        y: 20_000,
        z: 1_000,
    };
    mission.actors[owner_index].position = position;
    mission.actors[target_index].position = position;
    let owner_entity_index = mission.actors[owner_index].source_entity_index;
    let target_authored_index = mission.actors[target_index].authored_index;
    mission.actors[target_index].action = FIREFLY_ROAM_ACTION;
    let impact_id = 80;
    let impact_slot = mission
        .arena
        .pool
        .allocate(SourceOccupant::FireballImpact(impact_id))
        .expect("impact source slot");
    mission.impacts.push(FireballImpact {
        id: impact_id,
        source_entity_index: impact_slot,
        source_projectile_id: 79,
        owner_entity_index,
        external_target_entity_index: 0,
        model: FIREBALL_IMPACT_MODEL,
        position,
        payload: i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage),
        life_ticks: 8,
        entity_rng: 123,
        vertical_velocity: 0,
        phase: 0,
        animation_frame: 0,
        damage_submitted: false,
        active: true,
    });
    let player = FlightState {
        entity_index: 152,
        position,
        ..FlightState::default()
    };

    mission.step_impact_slot(&FlatWorld, &player, impact_slot);

    assert_eq!(mission.actors[owner_index].pending_damage, 0);
    assert_eq!(
        mission.actors[target_index].pending_damage,
        i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
    );
    assert_eq!(
        mission.actors[target_index].pending_attacker,
        owner_entity_index
    );
    assert_eq!(
        mission.player_pending_damage,
        i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
    );
    assert_eq!(mission.player_pending_attacker, owner_entity_index);

    mission.step(&FlatWorld, &player);
    assert_eq!(
        mission.actors[target_index].target_entity_index,
        owner_entity_index
    );
    assert_eq!(mission.actors[target_index].action, FIREFLY_ATTACK_ACTION);
    assert_eq!(mission.actors[target_index].attack_substate, 0);
    assert!(mission.events().iter().any(|event| matches!(
        event,
        Level1MissionEvent::ActorDamaged {
            authored_index,
            attacker_entity_index,
            damage,
            ..
        } if *authored_index == target_authored_index
            && *attacker_entity_index == owner_entity_index
            && *damage == i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage)
    )));
}

struct CastleDefenseFixture {
    defense: Level1MissionState,
    candidates: Vec<SourceEntityView>,
    controller_slot: u16,
    controller_position: Position,
    candidate_position: Position,
}

const CAST_ORIGIN_SLOP: i32 = 764;

fn authored_house_blocker(
    mission: &Level1MissionState,
    world: &crate::native_world::NativeWorld,
    group: i16,
    source_entity_index: u16,
) -> CastlePlacementBlocker {
    let allocation = mission
        .authored_allocations
        .iter()
        .find(|allocation| {
            allocation.activation_group == group
                && allocation.kind == 10
                && allocation.subtype == 45
        })
        .expect("authored sparse house");
    CastlePlacementBlocker {
        source_entity_index,
        position: crate::house::authored_level_one_house_position(allocation.position, Some(world)),
        half_x: AUTHORED_HOUSE_COLLISION_HALF_WIDTH,
        half_y: AUTHORED_HOUSE_COLLISION_HALF_WIDTH,
    }
}
