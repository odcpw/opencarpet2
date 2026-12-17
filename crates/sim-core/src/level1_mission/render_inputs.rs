//! Project opening-mission state onto the renderer's read-only inputs.
use super::{Level1Actor, Level1ActorKind, Level1AmbientEntity, Level1MultipartSegment,
    Level1PossessedBuilding, Level1Projectile};
use crate::terrain_frame::{FrameActor, FrameActorKind, FrameAmbient, FrameBuilding,
    FrameProjectile, FrameProjectileState, FrameSegment};

impl From<&Level1Actor> for FrameActor {
    fn from(value: &Level1Actor) -> Self {
        Self {
            source_entity_index: value.source_entity_index,
            position: value.position,
            life: value.life,
            yaw: value.yaw,
            render_parameter_index: value.render_parameter_index,
            base_tmap: value.base_tmap,
            render_mode: value.render_mode,
            logical_height: value.logical_height,
            active: value.active,
            visible: value.visible,
            kind: match value.kind {
                Level1ActorKind::Archer => FrameActorKind::Archer,
                Level1ActorKind::Firefly => FrameActorKind::Firefly,
                Level1ActorKind::CastleSpellJar => FrameActorKind::CastleSpellJar,
                Level1ActorKind::SpeedSpellJar => FrameActorKind::SpeedSpellJar,
                Level1ActorKind::ExitTarget => FrameActorKind::ExitTarget,
                Level1ActorKind::ExitSwitch => FrameActorKind::ExitSwitch,
                Level1ActorKind::MultipartHead => FrameActorKind::MultipartHead,
                Level1ActorKind::ExperienceScroll => FrameActorKind::ExperienceScroll,
                Level1ActorKind::Tree => FrameActorKind::Tree,
                Level1ActorKind::Stone => FrameActorKind::Stone,
                Level1ActorKind::CheckpointSmokeEmitter => FrameActorKind::CheckpointSmokeEmitter,
            },
        }
    }
}

impl From<&Level1AmbientEntity> for FrameAmbient {
    fn from(value: &Level1AmbientEntity) -> Self {
        Self {
            source_entity_index: value.source_entity_index,
            position: value.position,
            model: value.model,
            action: value.action,
            yaw: value.yaw,
            render_parameter_index: value.render_parameter_index,
            visible: value.visible(),
        }
    }
}

impl From<&Level1MultipartSegment> for FrameSegment {
    fn from(value: &Level1MultipartSegment) -> Self {
        Self {
            source_entity_index: value.source_entity_index,
            position: value.position,
            life: value.life,
            yaw: value.yaw,
            render_parameter_index: value.render_parameter_index,
            base_tmap: value.base_tmap,
            render_mode: value.render_mode,
            logical_height: value.logical_height,
            active: value.active,
            visible: value.visible,
        }
    }
}

impl From<&Level1PossessedBuilding> for FrameBuilding {
    fn from(value: &Level1PossessedBuilding) -> Self {
        Self {
            entity_index: value.entity_index,
            position: value.position,
            render_parameter_index: value.render_parameter_index,
            base_tmap: value.base_tmap,
            render_mode: value.render_mode,
            logical_height: value.logical_height,
            active: value.active,
        }
    }
}

impl From<&Level1Projectile> for FrameProjectile {
    fn from(value: &Level1Projectile) -> Self {
        match value {
            Level1Projectile::PlayerFireball(v) => Self::PlayerFireball(FrameProjectileState {
                source_entity_index: v.source_entity_index, position: v.position,
                yaw: v.yaw, active: v.active,
            }),
            Level1Projectile::ArcherArrow(v) => Self::ArcherArrow(FrameProjectileState {
                source_entity_index: v.source_entity_index, position: v.position,
                yaw: v.yaw, active: v.active,
            }),
            Level1Projectile::FireflyFireball(v) => Self::FireflyFireball(FrameProjectileState {
                source_entity_index: v.source_entity_index, position: v.position,
                yaw: v.yaw, active: v.active,
            }),
            Level1Projectile::CastleBuild(v) => Self::CastleBuild(FrameProjectileState {
                source_entity_index: v.source_entity_index, position: v.position,
                yaw: v.yaw, active: v.active,
            }),
            Level1Projectile::Possession(v) => Self::Possession(FrameProjectileState {
                source_entity_index: v.source_entity_index, position: v.position,
                yaw: v.yaw, active: v.active,
            }),
        }
    }
}
