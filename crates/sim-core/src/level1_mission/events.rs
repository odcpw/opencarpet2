//! Events published by the opening mission.

use super::actors::Level1ActorKind;
use crate::Position;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Level1MissionEvent {
    ObjectiveAdvanced {
        completed_stage: u8,
        text_selector: u8,
    },
    SpellCollected {
        family: u8,
        authored_index: u16,
    },
    AbilityImproved {
        source_family: u8,
        notification_template_selector: u16,
        ability_name_selector: u16,
        notification_state: u8,
        notification_timer: i16,
    },
    FireballSpawned {
        projectile_id: u32,
    },
    PossessionSpawned {
        projectile_id: u32,
    },
    ManaSphereSpawned {
        sphere_id: u32,
        source_entity_index: u16,
        mana: i32,
    },
    ManaSphereClaimed {
        #[cfg(test)]
        audio_site: crate::MissionAudioSite,
        sphere_id: u32,
        owner_entity_index: u16,
        sound_id: u16,
    },
    ManaSphereCollected {
        sphere_id: u32,
        carrier_id: u32,
        mana: i32,
    },
    ArcherArrowSpawned {
        projectile_id: u32,
        archer_authored_index: u16,
    },
    ArcherArrowSound {
        #[cfg(test)]
        audio_site: crate::MissionAudioSite,
        projectile_id: u32,
        sound_id: u16,
        source_entity_index: u16,
        position: Position,
        random_state: u32,
    },
    FireflyFireballSpawned {
        projectile_id: u32,
        firefly_authored_index: u16,
    },
    FireflyChargeSound {
        #[cfg(test)]
        audio_site: crate::MissionAudioSite,
        firefly_authored_index: u16,
        sound_id: u16,
        random_state: u32,
    },
    FireballImpacted {
        #[cfg(test)]
        audio_site: crate::MissionAudioSite,
        projectile_id: u32,
        impact_id: u32,
        position: Position,
        sound_id: u16,
    },
    WaterSplashed {
        #[cfg(test)]
        audio_site: crate::MissionAudioSite,
        projectile_id: u32,
        splash_id: u32,
        position: Position,
        sound_id: u16,
    },
    ActorDamaged {
        authored_index: u16,
        attacker_entity_index: u16,
        damage: i32,
        life: i32,
    },
    ActorKilled {
        authored_index: u16,
        kind: Level1ActorKind,
    },
    CastleBuilt {
        level: u8,
    },
    CastleProjectileSpawned {
        #[cfg(test)]
        audio_site: crate::MissionAudioSite,
        projectile_id: u32,
        sound_id: u16,
        source_entity_index: u16,
        position: Position,
        random_state: u32,
    },
    CastlePlacementRejected {
        projectile_id: u32,
    },
    CastleConstructionSound {
        #[cfg(test)]
        audio_site: crate::MissionAudioSite,
        sound_id: u16,
        source_entity_index: u16,
        position: Position,
    },
    CastleDefenseShot {
        controller_entity_index: u16,
        target_entity_index: u16,
        projectile_entity_index: u16,
        spell_family: u8,
        subspell: u8,
        yaw: i16,
        pitch: i16,
        first_shot: bool,
    },
    CastleManaChanged {
        mana: i32,
    },
    PlayerDamaged {
        damage: i32,
        life: i32,
    },
    PlayerDied,
    MissionSound {
        #[cfg(test)]
        audio_site: crate::MissionAudioSite,
        sound_id: u16,
        source_entity_index: u16,
        position: Position,
        random_state: u32,
    },
    ExitSequenceStarted,
    ExitSequenceCompleted {
        result_code: u8,
    },
    LevelCompleted,
}

use crate::{SourceAudioCallTag, mark_source_audio_call};

#[inline(always)]
pub(super) fn mark_class10_action00_first_eligible_sound() {
    mark_source_audio_call(SourceAudioCallTag::Class10Action00FirstEligibleSound);
}

#[inline(always)]
pub(super) fn mark_water_splash_action05_first_update() {
    mark_source_audio_call(SourceAudioCallTag::WaterSplashAction05FirstUpdate);
}

#[inline(always)]
pub(super) fn mark_exit_acceleration_source_call() {
    mark_source_audio_call(SourceAudioCallTag::ExitAcceleration);
}

#[inline(always)]
pub(super) fn mark_projectile_delivery_source_call() {
    mark_source_audio_call(SourceAudioCallTag::ProjectileDeliveryLaunch);
}
