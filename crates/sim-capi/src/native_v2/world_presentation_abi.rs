//! Source selector eligibility without the indexed renderer's player-view clip.
//! Independent 3D cameras apply their own spatial culling after this query.
use super::*;

#[unsafe(no_mangle)]
pub extern "C" fn mc_native_campaign_world_entity_presentations_copy(
    handle: u64,
    generation: u64,
    tick: u64,
    camera_yaw: i16,
    buffer: *mut McCampaignEntityPresentationV2,
    capacity: u32,
    element_size: u32,
    out_written: *mut u32,
) -> i32 {
    boundary(|| {
        require_output(out_written, "out_written")?;
        require_element_size::<McCampaignEntityPresentationV2>(
            element_size,
            "world entity presentation element",
        )?;
        with_campaign_session(handle, |session| {
            let CampaignSessionKind::Campaign { reset, .. } = &session.kind else {
                return Err(AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "world entity presentation requires a descriptor campaign session",
                ));
            };
            if generation != session.generation || tick != reset.campaign_tick() {
                return Err(AbiError::new(
                    MC_STATUS_GENERATION_MISMATCH,
                    "stale world entity presentation query",
                ));
            }
            // Preserve native family lifecycle, hide flags and particle-table
            // selection. Only the legacy source-camera near/range clip is absent.
            let rows = reset
                .campaign_entity_presentations(camera_yaw)
                .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?;
            if rows.len() > capacity as usize {
                return Err(AbiError::new(
                    MC_STATUS_BOUNDS,
                    format!(
                        "world entity presentation needs {} rows, capacity is {capacity}",
                        rows.len()
                    ),
                ));
            }
            if !rows.is_empty() && buffer.is_null() {
                return Err(AbiError::new(
                    MC_STATUS_NULL_POINTER,
                    "world entity presentation buffer is null",
                ));
            }
            for (ordinal, row) in rows.iter().enumerate() {
                let value = McCampaignEntityPresentationV2 {
                    abi_version: MC_NATIVE_ABI_VERSION,
                    struct_size: struct_size::<McCampaignEntityPresentationV2>(),
                    generation,
                    tick,
                    entity_index: row.entity_index,
                    source_id: row.source_id,
                    render_parameter_index: row.render_parameter_index,
                    base_tmap: row.base_tmap,
                    selected_tmap: row.selected_tmap,
                    logical_height: row.logical_height,
                    render_mode: row.render_mode,
                    orientation_sector: row.orientation_sector,
                    mirrored: u8::from(row.mirrored),
                    reserved_0: 0,
                    x: row.position.x,
                    y: row.position.y,
                    z: row.position.z,
                    yaw: row.yaw,
                    pixel_mode: row.pixel_mode,
                    owner_color: row.owner_color,
                    brightness: row.brightness,
                    draw_order: row.draw_order,
                    control_flags: row.control_flags,
                    primary_depth_adjustment: row.primary_depth_adjustment,
                    reserved: 0,
                };
                unsafe { buffer.add(ordinal).write_unaligned(value) };
            }
            write_output(
                out_written,
                u32::try_from(rows.len()).expect("entity arena fits u32"),
            );
            Ok(())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mc_native_campaign_world_sorcerer_labels_copy(
    handle: u64,
    generation: u64,
    tick: u64,
    buffer: *mut McCampaignSorcererLabelV2,
    capacity: u32,
    element_size: u32,
    out_written: *mut u32,
) -> i32 {
    boundary(|| {
        require_output(out_written, "out_written")?;
        require_element_size::<McCampaignSorcererLabelV2>(
            element_size,
            "world sorcerer label element",
        )?;
        with_campaign_session(handle, |session| {
            let CampaignSessionKind::Campaign { reset, .. } = &session.kind else {
                return Err(AbiError::new(
                    MC_STATUS_INVALID_ARGUMENT,
                    "world sorcerer labels require a descriptor campaign session",
                ));
            };
            if generation != session.generation || tick != reset.campaign_tick() {
                return Err(AbiError::new(
                    MC_STATUS_GENERATION_MISMATCH,
                    "stale world sorcerer label query",
                ));
            }
            let mut seen = std::collections::BTreeSet::new();
            let mut labels: Vec<(u16, sim_core::native_world::CampaignPlayerLabel)> = Vec::new();
            for player in reset.players() {
                if player.entity_index != 0 && seen.insert(player.entity_index) {
                    if let Some(label) = reset
                        .campaign_player_label(player.entity_index)
                        .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?
                    {
                        labels.push((player.entity_index, label));
                    }
                }
            }
            for row in reset
                .campaign_entity_presentations(0)
                .map_err(|error| AbiError::new(MC_STATUS_VALIDATION_FAILED, error.to_string()))?
            {
                if let Some(label) = row.player_label
                    && seen.insert(row.entity_index)
                {
                    labels.push((row.entity_index, label));
                }
            }
            if labels.len() > capacity as usize {
                return Err(AbiError::new(
                    MC_STATUS_BOUNDS,
                    format!(
                        "world sorcerer labels need {} rows, capacity is {capacity}",
                        labels.len()
                    ),
                ));
            }
            if !labels.is_empty() && buffer.is_null() {
                return Err(AbiError::new(
                    MC_STATUS_NULL_POINTER,
                    "world sorcerer label buffer is null",
                ));
            }
            for (ordinal, (entity_index, label)) in labels.iter().enumerate() {
                let value = McCampaignSorcererLabelV2 {
                    abi_version: MC_NATIVE_ABI_VERSION,
                    struct_size: struct_size::<McCampaignSorcererLabelV2>(),
                    generation,
                    tick,
                    entity_index: *entity_index,
                    player_color_index: label.player_color_index,
                    name_len: label.name_len,
                    reserved_0: 0,
                    life: label.life,
                    max_life: label.max_life,
                    name_bytes: label.name_bytes,
                    reserved: [0; 2],
                };
                unsafe { buffer.add(ordinal).write_unaligned(value) };
            }
            write_output(
                out_written,
                u32::try_from(labels.len()).expect("sorcerer label count fits u32"),
            );
            Ok(())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorcerer_label_layout_and_boundary_guards_hold() {
        assert_eq!(std::mem::size_of::<McCampaignSorcererLabelV2>(), 80);
        assert_eq!(std::mem::offset_of!(McCampaignSorcererLabelV2, life), 32);
        assert_eq!(std::mem::offset_of!(McCampaignSorcererLabelV2, max_life), 36);
        assert_eq!(std::mem::offset_of!(McCampaignSorcererLabelV2, name_bytes), 40);
        let mut written = u32::MAX;
        assert_eq!(
            mc_native_campaign_world_sorcerer_labels_copy(
                u64::MAX,
                1,
                0,
                std::ptr::null_mut(),
                0,
                80,
                std::ptr::null_mut()
            ),
            MC_STATUS_NULL_POINTER
        );
        assert_eq!(
            mc_native_campaign_world_sorcerer_labels_copy(
                u64::MAX,
                1,
                0,
                std::ptr::null_mut(),
                0,
                79,
                &mut written
            ),
            MC_STATUS_STRUCT_TOO_SMALL
        );
        assert_eq!(written, u32::MAX);
        assert_eq!(
            mc_native_campaign_world_sorcerer_labels_copy(
                u64::MAX,
                1,
                0,
                std::ptr::null_mut(),
                0,
                80,
                &mut written
            ),
            MC_STATUS_UNKNOWN_HANDLE
        );
        assert_eq!(written, u32::MAX);
    }

    #[test]
    fn world_presentation_rejects_invalid_boundary_without_writing_count() {
        let mut written = u32::MAX;
        assert_eq!(
            mc_native_campaign_world_entity_presentations_copy(
                u64::MAX,
                1,
                0,
                0,
                std::ptr::null_mut(),
                0,
                64,
                std::ptr::null_mut()
            ),
            MC_STATUS_NULL_POINTER
        );
        assert_eq!(
            mc_native_campaign_world_entity_presentations_copy(
                u64::MAX,
                1,
                0,
                0,
                std::ptr::null_mut(),
                0,
                63,
                &mut written
            ),
            MC_STATUS_STRUCT_TOO_SMALL
        );
        assert_eq!(written, u32::MAX);
        assert_eq!(
            mc_native_campaign_world_entity_presentations_copy(
                u64::MAX,
                1,
                0,
                0,
                std::ptr::null_mut(),
                0,
                64,
                &mut written
            ),
            MC_STATUS_UNKNOWN_HANDLE
        );
        assert_eq!(written, u32::MAX);
    }
}
