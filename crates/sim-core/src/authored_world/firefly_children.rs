//! Publish creature fireballs and their effects into their parent’s actor schedule.
use super::{
    Actor, EffectOrigin, effects,
    firefly_shots::{CreatureShot, FireflySplash, ShotStep},
    spatial,
};
use crate::{
    Position,
    level_definition::EffectKind,
    native_world::creatures::firefly::FireflyFireballLaunch,
    renderable_map_chain::RenderableMapChains,
    slot_arena::{SlotArena, SlotHandle},
};
use sim_definition::{SemanticId, authored_world::AuthoredPresentation};
use std::collections::BTreeMap;

pub(super) struct Children<'a> {
    pub slots: &'a mut SlotArena<Actor>,
    pub live: &'a mut BTreeMap<u16, SlotHandle>,
    pub map: &'a mut RenderableMapChains,
    pub rng: u32,
}

impl Children<'_> {
    fn publish(&mut self, handle: SlotHandle, position: Position) {
        spatial::link(self.map, handle.slot, position);
        self.live.insert(handle.slot, handle);
    }

    pub fn launch(&mut self, launch: FireflyFireballLaunch) -> Option<SlotHandle> {
        self.allocate_shot(launch.position, |slot| CreatureShot::new(slot, launch))
    }

    pub fn launch_dragon(
        &mut self,
        launch: crate::native_world::creatures::dragon::DragonFireballLaunch,
    ) -> Option<SlotHandle> {
        self.allocate_shot(launch.position, |slot| CreatureShot::dragon(slot, launch))
    }

    fn allocate_shot(
        &mut self,
        position: Position,
        construct: impl FnOnce(u16) -> CreatureShot,
    ) -> Option<SlotHandle> {
        let handle = self
            .slots
            .allocate_with(|address| Actor::CreatureShot(construct(address.slot)))?;
        self.publish(handle, position);
        Some(handle)
    }

    pub fn finish_shot(
        &mut self,
        shot: SlotHandle,
        outcome: ShotStep,
        assets: &AuthoredPresentation,
    ) {
        match outcome {
            ShotStep::Flying => {}
            ShotStep::Blast {
                position,
                owner,
                damage,
                yaw,
                pitch,
            } => {
                let Some(Actor::CreatureShot(projectile)) = self.slots.get(shot) else {
                    return;
                };
                let shooter = projectile.shooter;
                let child = self.slots.allocate_with(|address| {
                    let seed = address.slot.wrapping_add(self.rng as u16);
                    let mut row = effects::construct(
                        address.slot,
                        seed,
                        position,
                        EffectKind::Impact,
                        owner,
                        yaw,
                    );
                    row.set_pitch(pitch);
                    row.set_subspell_index(damage);
                    Actor::Effect(
                        EffectKind::Impact,
                        Box::new(row),
                        EffectOrigin::CreatureShot(shooter),
                    )
                });
                if let Some(handle) = child {
                    self.publish(handle, position);
                }
                if let Some(Actor::CreatureShot(projectile)) = self.slots.get_mut(shot) {
                    projectile.finish_blast(child.is_some());
                }
            }
            ShotStep::Splash { position, owner } => {
                let slot = SemanticId::parse("presentation.effect.water_splash.sprite")
                    .expect("static splash slot");
                let limit = assets.sprites.get(&slot).map_or(0, |sprite| {
                    sprite
                        .asset
                        .frame_count
                        .saturating_sub(1)
                        .min(u16::from(u8::MAX)) as u8
                });
                if let Some(handle) = self.slots.allocate_with(|address| {
                    let seed = address.slot.wrapping_add(self.rng as u16);
                    Actor::FireflySplash(FireflySplash::new(
                        address.slot,
                        seed,
                        owner,
                        position,
                        limit,
                    ))
                }) {
                    self.publish(handle, position);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_firefly_impact_copies_angles_without_tiered_fireball_tail() {
        let position = Position {
            x: 1024,
            y: 2048,
            z: 640,
        };
        let launch = FireflyFireballLaunch {
            owner_entity_index: 2,
            target_entity_index: 1,
            target_class: 3,
            target_model: 0,
            constructor_position: position,
            position,
            target_position: position,
            yaw: 123,
            pitch: 55,
            payload: 500,
        };
        let mut slots = SlotArena::from_free_stack(vec![9, 8]).unwrap();
        let shot = slots
            .allocate_with(|address| Actor::CreatureShot(CreatureShot::new(address.slot, launch)))
            .unwrap();
        let mut live = BTreeMap::from([(shot.slot, shot)]);
        let mut map = RenderableMapChains::with_max_slot(32);
        let assets = AuthoredPresentation {
            sprites: BTreeMap::new(),
            sounds: BTreeMap::new(),
            hud: None,
        };
        Children {
            slots: &mut slots,
            live: &mut live,
            map: &mut map,
            rng: 0,
        }
        .finish_shot(
            shot,
            ShotStep::Blast {
                position,
                owner: 2,
                damage: 500,
                yaw: 123,
                pitch: 55,
            },
            &assets,
        );
        let handle = *live.get(&9).expect("actual source impact allocation");
        let Some(Actor::Effect(
            EffectKind::Impact,
            row,
            EffectOrigin::CreatureShot(super::super::firefly_shots::Shooter::Firefly),
        )) = slots.get(handle)
        else {
            panic!("expected Firefly source impact");
        };
        assert_eq!(
            (row.source_id, row.subspell_index, row.yaw, row.pitch),
            (2, 500, 123, 55)
        );
        assert_eq!(
            (row.max_life, row.source_word_96()),
            (8, 0),
            "action0 does not run the tiered action29 tail"
        );
        assert_eq!(i16::from_le_bytes([row.record[32], row.record[33]]), 123);
        assert_eq!(i16::from_le_bytes([row.record[34], row.record[35]]), 55);
        let Some(Actor::CreatureShot(shot)) = slots.get(shot) else {
            panic!("missing flyer");
        };
        assert!(!shot.projectile.active);
    }
}
