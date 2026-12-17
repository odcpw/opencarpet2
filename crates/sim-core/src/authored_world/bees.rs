//! Adapt semantic player and Bee actors to the shared movement and combat callbacks.
use super::{PLAYER, WorldTerrain};
use crate::Position;
use crate::combat::actors::{DamageMailboxMut, DamageWriter};
use crate::native_world::creatures::bee::{
    self, BeeActionContext, BeeActor, BeeCreatureRuntime, BeeEffects,
};
use std::collections::BTreeMap;

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Bees(pub BTreeMap<u16, BeeCreatureRuntime>);

impl Bees {
    pub fn begin_turn(&mut self, player: Position) {
        for row in self
            .0
            .values_mut()
            .filter(|row| row.active && row.drawing_enabled)
        {
            bee::proximity_prepass(row, player);
        }
    }

    pub fn visit(
        &mut self,
        slot: u16,
        terrain: &WorldTerrain<'_>,
        player: Position,
        life: i32,
    ) -> BeeEffects {
        let mut actors = Vec::with_capacity(1 + self.0.len());
        actors.push(BeeActor {
            slot: PLAYER,
            source_id: PLAYER,
            class: 3,
            model: 0,
            action: 0,
            position: player,
            life,
            control_flags: 0,
            target: 0,
            attacker: 0,
            killer: 0,
            peer: 0,
            child: 0,
            parent: 0,
            stage_index: 0,
            stage_mode: 0,
            stage_relation: 0,
            yaw: 0,
            roll: 0,
            actual_speed: 0,
            maximum_speed: 0,
            half_width: 128,
            height_offset: 0,
            frozen_class3_member: true,
            frozen_class5_member: false,
            frozen_family_member: false,
        });
        actors.extend(
            self.0
                .values()
                .filter(|bee| bee.active && bee.drawing_enabled)
                .map(|bee| bee.projection(true)),
        );
        let row = self.0.get_mut(&slot).expect("live Bee slot");
        let effects = bee::step(
            row,
            &BeeActionContext {
                terrain,
                actors: &actors,
                stage: None,
            },
        );
        if let Some(update) = effects.peer_update
            && let Some(peer) = self.0.get_mut(&update.slot)
        {
            peer.action = update.action;
            peer.target_entity_index = (update.target != 0).then_some(update.target);
            peer.linked_peer_entity_index = update.peer;
        }
        effects
    }

    pub fn submit_damage(&mut self, slot: u16, damage: impl Into<i32>, owner: u16) {
        if let Some(row) = self.0.get_mut(&slot) {
            DamageMailboxMut::new(
                &mut row.pending_damage,
                &mut row.pending_attacker_entity_index,
            )
            .submit(damage.into(), owner, DamageWriter::Ordinary);
        }
    }
}
