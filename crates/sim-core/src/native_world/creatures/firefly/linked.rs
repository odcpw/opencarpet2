//! Source model-19 peer-follow scan, shared by arena and package sessions.
use super::*;

#[derive(Clone, Copy)]
pub(crate) struct FireflyPeer {
    pub source_id: u16,
    pub position: Position,
    pub yaw: i16,
    pub life: i32,
    pub drawing_enabled: bool,
    pub class: u8,
    pub model: u8,
    pub action: u8,
    pub target: u16,
    pub linked: u16,
    pub actual_speed: i16,
    pub maximum_speed: i16,
}

pub(crate) fn valid_parent(parent: Option<FireflyPeer>) -> bool {
    parent.is_some_and(|parent| {
        parent.life >= 0
            && parent.drawing_enabled
            && (parent.class, parent.model) == (5, FIREFLY_MODEL)
    })
}

/// Run the linked callback after movement and its source map update.
pub(crate) fn after_motion(
    source: &mut ImportedCreature,
    state: &mut AuthoredFireflyRuntime,
    parent_valid: bool,
    frozen_model19_slots: &[u16],
    sentinel: Position,
    mut read: impl FnMut(u16) -> Result<Option<FireflyPeer>, String>,
) -> Result<(), String> {
    if !parent_valid {
        leave_firefly_link(source, state);
    } else if source.source_byte_3e % FIREFLY_CLASS_PROPERTIES.scan_period == 0 {
        let parent_slot = state.linked_entity_index;
        let parent = if parent_slot == source.source_entity_index {
            FireflyPeer {
                source_id: state.entity_id,
                position: source.position,
                yaw: source.yaw,
                life: source.life,
                drawing_enabled: source.drawing_enabled,
                class: 5,
                model: FIREFLY_MODEL,
                action: source.action,
                target: source.word_0x96_150,
                linked: state.linked_entity_index,
                actual_speed: source.actual_speed,
                maximum_speed: source.maximum_speed,
            }
        } else {
            read(parent_slot)?
                .ok_or_else(|| format!("linked Firefly parent address {parent_slot} is invalid"))?
        };
        match parent.action {
            FIREFLY_IDLE_ACTION | FIREFLY_ROAM_ACTION => {}
            FIREFLY_ATTACK_ACTION | 158 => {
                source.word_0x96_150 = parent.target;
                state.linked_entity_index = 0;
                source.action = parent.action;
            }
            FIREFLY_LINKED_ACTION => state.linked_entity_index = parent.linked,
            _ => leave_firefly_link(source, state),
        }
        if source.action == FIREFLY_LINKED_ACTION {
            let linked = state.linked_entity_index;
            let target_position = if linked == 0 {
                sentinel
            } else if linked == source.source_entity_index {
                source.position
            } else {
                read(linked)?
                    .ok_or_else(|| format!("linked Firefly target address {linked} is invalid"))?
                    .position
            };
            source.roll = crate::heading_for_positions(source.position, target_position) as i16;
            for &slot in frozen_model19_slots {
                let Some(peer) = read(slot)? else {
                    continue;
                };
                if peer.source_id != state.entity_id
                    && (i32::from(peer.position.x as i16) - i32::from(source.position.x as i16))
                        .abs()
                        < FIREFLY_LINKED_SEPARATION
                    && (i32::from(peer.position.y as i16) - i32::from(source.position.y as i16))
                        .abs()
                        < FIREFLY_LINKED_SEPARATION
                {
                    source.roll =
                        crate::heading_for_positions(peer.position, source.position) as i16;
                    break;
                }
            }
            source.actual_speed = parent.actual_speed.wrapping_add(parent.maximum_speed);
        }
    }
    if source.action == FIREFLY_ATTACK_ACTION {
        source.byte_0x46_70 = 0;
    }
    Ok(())
}
