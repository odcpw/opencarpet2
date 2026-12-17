//! Shared creature fireball flight and source action-5 water splashes.
use crate::{
    FlightWorld, Position,
    campaign::mc2_rules::firefly::{
        FIREFLY_FIREBALL_LIFETIME_TICKS, FIREFLY_FIREBALL_PITCH_TURN_LIMIT,
        FIREFLY_FIREBALL_SPEED, FireflyFireballProjectile,
    },
    combat::projectile::projectile_guidance_angles,
    native_world::{
        AuthoredModel5WaterSplashSource, creatures::archer::ArrowCollisionTarget,
        guided_projectile_centre as centre, creatures::firefly::FireflyFireballLaunch,
    },
    renderable_map_chain::RenderableMapChains,
    renderable_map_chain::search::{source_map_search_slots, source_search_offsets},
    spells::fireball::{
        FIREBALL_COLLISION_HALF_HEIGHT, FIREBALL_COLLISION_HALF_WIDTH,
        FIREBALL_COLLISION_VERTICAL_OFFSET,
    },
};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) enum Shooter {
    Firefly,
    Dragon,
}

impl Shooter {
    pub fn kind(self) -> &'static str {
        match self {
            Self::Firefly => "projectile.firefly_fireball",
            Self::Dragon => "projectile.dragon_fireball",
        }
    }

    pub fn sprite(self) -> &'static str {
        match self {
            Self::Firefly => "presentation.projectile.firefly_fireball.sprite",
            Self::Dragon => "presentation.projectile.dragon_fireball.sprite",
        }
    }

    pub fn impact_audio(self) -> sim_definition::SemanticAudioEvent {
        match self {
            Self::Firefly => sim_definition::SemanticAudioEvent::FireflyFireballImpact,
            Self::Dragon => sim_definition::SemanticAudioEvent::DragonFireballImpact,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct CreatureShot {
    pub shooter: Shooter,
    pub projectile: FireflyFireballProjectile,
    pub phase: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ShotStep {
    Flying,
    Blast {
        position: Position,
        owner: u16,
        damage: u16,
        yaw: i16,
        pitch: i16,
    },
    Splash {
        position: Position,
        owner: u16,
    },
}

impl CreatureShot {
    pub fn new(slot: u16, launch: FireflyFireballLaunch) -> Self {
        Self::from_launch(
            slot,
            Shooter::Firefly,
            launch.owner_entity_index,
            launch.target_entity_index,
            launch.position,
            launch.yaw,
            launch.pitch,
            launch.payload,
        )
    }

    pub fn dragon(
        slot: u16,
        launch: crate::native_world::creatures::dragon::DragonFireballLaunch,
    ) -> Self {
        Self::from_launch(
            slot,
            Shooter::Dragon,
            launch.owner_entity_index,
            launch.target_entity_index,
            launch.position,
            launch.yaw,
            launch.pitch,
            launch.payload,
        )
    }

    fn from_launch(
        slot: u16,
        shooter: Shooter,
        owner_entity_index: u16,
        target_entity_index: u16,
        position: Position,
        yaw: i16,
        pitch: i16,
        payload: u16,
    ) -> Self {
        Self {
            shooter,
            projectile: FireflyFireballProjectile {
                id: u32::from(slot),
                source_entity_index: slot,
                owner_entity_index,
                target_entity_index,
                position,
                yaw,
                pitch,
                speed: FIREFLY_FIREBALL_SPEED,
                life_ticks: FIREFLY_FIREBALL_LIFETIME_TICKS,
                payload: i32::from(payload),
                active: true,
            },
            phase: slot as u8,
        }
    }

    /// One source cursor visit; candidate order comes from the shared map.
    /// Blast allocation can fail, in which case the caller leaves the
    /// projectile alive and retries on its following visit.
    pub fn step(
        &mut self,
        terrain: &dyn FlightWorld,
        map: &RenderableMapChains,
        targets: &[ArrowCollisionTarget],
    ) -> ShotStep {
        let shot = &mut self.projectile;
        if !shot.active {
            return ShotStep::Flying;
        }
        if let Some(target) = targets
            .iter()
            .find(|entry| entry.target.source_slot == shot.target_entity_index)
        {
            let desired = projectile_guidance_angles(
                shot.position,
                centre(
                    target.target.position,
                    target.target.model,
                    target.target.vertical_offset,
                ),
            )
            .1;
            shot.pitch = shot.pitch.wrapping_add(crate::turn_toward(
                shot.pitch,
                desired,
                FIREFLY_FIREBALL_PITCH_TURN_LIMIT,
            )) & 0x7ff;
        }
        let previous = shot.position;
        crate::move_entity(&mut shot.position, shot.yaw, shot.pitch, shot.speed);
        terrain.set_source_predicted_position(shot.position);
        let mut offsets = source_search_offsets(1);
        // sub_10780 stops before the final SEARCH.DAT cell.
        offsets.pop();
        let hit = source_map_search_slots(map, shot.position, &offsets)
            .into_iter()
            .find_map(|slot| {
                let row = targets
                    .iter()
                    .find(|entry| entry.target.source_slot == slot)?;
                let target = row.target;
                if row.control_flags & 8 == 0 || target.source_id == shot.owner_entity_index {
                    return None;
                }
                let dx = i32::from(target.position.x.wrapping_sub(shot.position.x) as i16).abs();
                let dy = i32::from(target.position.y.wrapping_sub(shot.position.y) as i16).abs();
                let dz = (i32::from(target.position.z) + i32::from(target.vertical_offset)
                    - i32::from(shot.position.z)
                    - i32::from(FIREBALL_COLLISION_VERTICAL_OFFSET))
                .abs();
                (dx < i32::from(FIREBALL_COLLISION_HALF_WIDTH) + i32::from(target.half_width)
                    && dy < i32::from(FIREBALL_COLLISION_HALF_WIDTH) + i32::from(row.half_depth)
                    && dz
                        < i32::from(FIREBALL_COLLISION_HALF_HEIGHT) + i32::from(target.half_height))
                .then_some(centre(
                    target.position,
                    target.model,
                    target.vertical_offset,
                ))
            });
        let result = if let Some(position) = hit {
            shot.position = position;
            ShotStep::Blast {
                position,
                owner: shot.owner_entity_index,
                damage: shot.payload as u16,
                yaw: shot.yaw,
                pitch: shot.pitch,
            }
        } else {
            let ground = terrain.ground_height(shot.position);
            let ceiling = if ground > shot.position.z {
                None
            } else {
                terrain
                    .ceiling_height(shot.position)
                    .map(|height| height.wrapping_sub(FIREBALL_COLLISION_HALF_HEIGHT))
            };
            terrain.set_source_predicted_position(Position {
                z: ceiling.unwrap_or(ground),
                ..shot.position
            });
            let contact = if ground > shot.position.z {
                Some(ground)
            } else {
                ceiling.filter(|height| shot.position.z > *height)
            };
            if let Some(height) = contact {
                shot.position = Position {
                    z: height,
                    ..previous
                };
                if terrain.material_mask(shot.position) == 1 {
                    shot.active = false;
                    ShotStep::Splash {
                        position: shot.position,
                        owner: shot.owner_entity_index,
                    }
                } else {
                    ShotStep::Blast {
                        position: shot.position,
                        owner: shot.owner_entity_index,
                        damage: shot.payload as u16,
                        yaw: shot.yaw,
                        pitch: shot.pitch,
                    }
                }
            } else {
                shot.life_ticks = shot.life_ticks.wrapping_sub(1);
                if shot.life_ticks < 0 {
                    ShotStep::Blast {
                        position: shot.position,
                        owner: shot.owner_entity_index,
                        damage: shot.payload as u16,
                        yaw: shot.yaw,
                        pitch: shot.pitch,
                    }
                } else {
                    ShotStep::Flying
                }
            }
        };
        self.phase = self.phase.wrapping_add(1);
        result
    }

    pub fn finish_blast(&mut self, allocated: bool) {
        if allocated {
            self.projectile.active = false;
        }
    }

    pub fn hash(&self, digest: &mut Sha256) {
        let p = &self.projectile;
        match self.shooter {
            Shooter::Firefly => digest.update(b"authored-firefly-shot/v1"),
            Shooter::Dragon => digest.update(b"authored-dragon-shot/v1"),
        }
        for word in [
            p.source_entity_index,
            p.owner_entity_index,
            p.target_entity_index,
            p.position.x,
            p.position.y,
        ] {
            digest.update(word.to_le_bytes());
        }
        for word in [p.position.z, p.yaw, p.pitch, p.speed, p.life_ticks] {
            digest.update(word.to_le_bytes());
        }
        digest.update(p.payload.to_le_bytes());
        digest.update([self.phase, u8::from(p.active)]);
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct FireflySplash {
    pub source: AuthoredModel5WaterSplashSource,
}
impl FireflySplash {
    pub fn new(slot: u16, rng: u16, owner: u16, position: Position, animation_limit: u8) -> Self {
        Self {
            source: crate::world::effects::splash::new_splash_source(
                slot,
                rng,
                owner,
                position,
                Some(animation_limit),
            ),
        }
    }
    pub fn step(&mut self) -> Option<u16> {
        let s = &mut self.source;
        if !s.active {
            return None;
        }
        let visit = crate::world::effects::splash::step_splash_source(
            i32::from(s.life),
            s.animation_frame,
            s.animation_limit.unwrap_or(0),
            s.control_flags,
        );
        s.life = visit.life as i16;
        s.animation_frame = visit.frame;
        s.control_flags = visit.flags;
        if visit.sound {
            s.last_sound_id = 27;
        }
        if visit.hidden {
            s.drawing_enabled = false;
            s.active = false;
        }
        s.phase = s.phase.wrapping_add(1);
        visit.sound.then_some(27)
    }
    pub fn position(&self) -> Position {
        self.source.position
    }
    pub fn hidden(&self) -> bool {
        !self.source.drawing_enabled
    }
    pub fn frame(&self) -> u8 {
        self.source.animation_frame
    }
    pub fn hash(&self, digest: &mut Sha256) {
        let s = &self.source;
        digest.update(b"authored-firefly-splash/v1");
        for word in [
            s.source_entity_index,
            s.entity_id,
            s.entity_rng,
            s.position.x,
            s.position.y,
        ] {
            digest.update(word.to_le_bytes());
        }
        digest.update(s.position.z.to_le_bytes());
        digest.update(s.life.to_le_bytes());
        digest.update(s.control_flags.to_le_bytes());
        digest.update([
            s.animation_frame,
            s.animation_limit.unwrap_or(0),
            s.phase,
            u8::from(s.drawing_enabled),
            u8::from(s.active),
        ]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestTerrain {
        ground: i16,
        water: bool,
    }
    impl FlightWorld for TestTerrain {
        fn ground_height(&self, _: Position) -> i16 {
            self.ground
        }
        fn ceiling_height(&self, _: Position) -> Option<i16> {
            None
        }
        fn material_mask(&self, _: Position) -> u32 {
            if self.water { 1 } else { 2 }
        }
        fn angle_flags(&self, _: crate::Tile) -> u8 {
            0
        }
    }

    fn launch(position: Position) -> FireflyFireballLaunch {
        FireflyFireballLaunch {
            owner_entity_index: 5,
            target_entity_index: 0,
            target_class: 3,
            target_model: 0,
            constructor_position: position,
            position,
            target_position: position,
            yaw: 0,
            pitch: 0,
            payload: 240,
        }
    }

    #[test]
    fn firefly_shot_uses_source_order_and_retries_failed_impact_birth() {
        use crate::native_world::FireballCollisionTarget as Target;
        use crate::renderable_map_chain::RenderableMapSeed;
        let start = Position {
            x: 10_000,
            y: 10_000,
            z: 1000,
        };
        let mut packet = launch(start);
        packet.yaw = 123;
        packet.pitch = 55;
        let mut impact = start;
        crate::move_entity(
            &mut impact,
            packet.yaw,
            packet.pitch,
            FIREFLY_FIREBALL_SPEED,
        );
        let mut map = RenderableMapChains::with_max_slot(32);
        let mut targets = Vec::new();
        for (slot, source_id) in [(1, 1), (5, 5)] {
            map.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: true,
                x: impact.x,
                y: impact.y,
            })
            .unwrap();
            targets.push(ArrowCollisionTarget {
                target: Target {
                    source_slot: slot,
                    source_id,
                    class: 3,
                    model: 0,
                    position: impact,
                    half_width: 128,
                    vertical_offset: 0,
                    half_height: 128,
                },
                half_depth: 128,
                control_flags: 12,
                mana: 0,
            });
        }
        let mut shot = CreatureShot::new(7, packet);
        let result = shot.step(
            &TestTerrain {
                ground: 0,
                water: false,
            },
            &map,
            &targets,
        );
        assert_eq!(
            result,
            ShotStep::Blast {
                position: impact,
                owner: 5,
                damage: 240,
                yaw: 123,
                pitch: 55,
            }
        );
        shot.finish_blast(false);
        assert!(
            shot.projectile.active,
            "failed source allocation retains the flyer"
        );
        shot.finish_blast(true);
        assert!(!shot.projectile.active);
    }

    #[test]
    fn firefly_water_contact_restores_xy_and_hides_without_impact() {
        let start = Position {
            x: 10_000,
            y: 10_000,
            z: 1000,
        };
        let map = RenderableMapChains::with_max_slot(32);
        let mut shot = CreatureShot::new(7, launch(start));
        let result = shot.step(
            &TestTerrain {
                ground: 1100,
                water: true,
            },
            &map,
            &[],
        );
        assert_eq!(
            result,
            ShotStep::Splash {
                position: Position { z: 1100, ..start },
                owner: 5,
            }
        );
        assert!(!shot.projectile.active);
    }

    #[test]
    fn splash_uses_source_life_animation_sound_and_hide_order() {
        let position = Position {
            x: 10,
            y: 20,
            z: 30,
        };
        let mut splash = FireflySplash::new(7, 99, 3, position, 3);
        let mut sounds = Vec::new();
        for expected_life in (-1..=7).rev() {
            if let Some(sound) = splash.step() {
                sounds.push(sound);
            }
            assert_eq!(splash.source.life, expected_life);
            assert!(
                !splash.hidden(),
                "life reaches -1 before the next visit hides"
            );
        }
        assert_eq!(splash.frame(), 3);
        assert_eq!(sounds, [27]);
        assert_eq!(splash.step(), None);
        assert_eq!(splash.source.life, -2);
        assert!(splash.hidden());
        assert_eq!(splash.position(), position);
    }
}
