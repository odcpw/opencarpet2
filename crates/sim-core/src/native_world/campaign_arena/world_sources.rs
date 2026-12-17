//! World and house source construction.
use crate::native_world::*;

impl WorldObjectState {
    /// Allocate the authored class-10/model-1/action-1 effect from the
    /// pinned `NewAdd0A01_4E3B0` constructor. The immediate `AddEvent2`
    /// presentation child is intentionally deferred; the root's source
    /// arena identity and Quickfair callback are source-backed here.
    pub fn allocate_authored_model1(
        &mut self,
        authored_index: u16,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<AuthoredModel1Source> {
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_entity_index);
        let mut position = position;
        position.z = terrain.ground_height(position);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, None);
            return None;
        }
        let source = AuthoredModel1Source {
            source_entity_index,
            entity_rng,
            authored_index,
            model: 1,
            action: 1,
            subspell_index: 400,
            max_life: 1,
            life: 1,
            // NewAdd0A01 clears bits 3/17, sets byte 2 bit 1, then
            // AddEventToMap installs the low-byte map-linked bit.
            control_flags: 0x0002_0004,
            particle_index: 41,
            last_sound_id: 0,
            position,
            // NewEvent seeds byte 0x3E from the allocated source slot; the
            // Quickfair constructor does not overwrite that cursor.
            phase: source_entity_index as u8,
            drawing_enabled: true,
            active: true,
        };
        self.source_rng.insert(source_entity_index, entity_rng);
        self.authored_model1.push(source);
        Some(source)
    }

    /// Allocate the class-10/model-45/action-51 producer row from authored
    /// group 8.  The qualified rows use BLDGPRM/BUILD entry 21; keeping that
    /// source-data binding explicit prevents a generic model-45 shim from
    /// silently accepting a different authored parameter.
    pub fn allocate_authored_model45(
        &mut self,
        authored_index: u16,
        target_group: u16,
        parameter_1: u16,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<AuthoredModel45Source> {
        if parameter_1 != 21 {
            return None;
        }
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_entity_index);
        // BUILD0-0.TAB[21] is raw 15x15 in the qualified owner package.
        // CreateIndexes_6EB90 doubles it to runtime 30x30 under VGA selector
        // 1, then sub_49A30 halves the runtime dimensions back to an
        // effective 15x15 view/terrain footprint.
        let raw_width = 15_u16;
        let raw_height = 15_u16;
        let runtime_width = raw_width * 2;
        let runtime_height = raw_height * 2;
        let width = runtime_width >> 1;
        let height = runtime_height >> 1;
        let mut source_position = position;
        // sub_49A30 first copies the position snapped to 256-unit tile
        // boundaries, then applies its parity adjustment below.
        source_position.x &= 0xff00;
        source_position.y &= 0xff00;
        let tile_x = source_position.x >> 8;
        let tile_y = source_position.y >> 8;
        let mut corner_x = tile_x.wrapping_sub(width / 2);
        let corner_y = tile_y.wrapping_sub(height / 2);
        if (u16::from(corner_x) + u16::from(corner_y)) % 2 != 0 {
            source_position.x = source_position.x.wrapping_add(256);
            corner_x = corner_x.wrapping_add(1);
        }
        let corner_height = |x: u16, y: u16| {
            i16::from(
                terrain.planes.ground_heights
                    [terrain_index(x.to_le_bytes()[0], y.to_le_bytes()[0])],
            )
        };
        let average_height = (corner_height(corner_x, corner_y)
            + corner_height(corner_x.wrapping_add(width), corner_y)
            + corner_height(corner_x.wrapping_add(width), corner_y.wrapping_add(height))
            + corner_height(corner_x, corner_y.wrapping_add(height)))
            >> 2;
        source_position.z = average_height.saturating_mul(32);
        let minimum_speed = i16::try_from((runtime_width * runtime_height) >> 4)
            .expect("qualified BUILD dimensions fit minimum speed");
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: source_position.x,
                y: source_position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, None);
            return None;
        }
        let subspell_index = 6_u16;
        // NewEvent zeroes mana.  BLDGPRM[21].byte_2 has bit 3 set, so
        // sub_49A30 skips the branch that derives mana from subSpellIndex.
        let mana = 0;
        let source = AuthoredModel45Source {
            source_entity_index,
            entity_rng,
            authored_index,
            target_group,
            parameter_1,
            source_class: 10,
            model: 45,
            action: 51,
            max_life: 30,
            life: 30,
            actual_speed: 16,
            minimum_speed,
            subspell_index,
            dword_0x10: 2,
            yaw: 0,
            font_type_index: 54,
            // AddTerrainModification starts byte 0x38 at 33.  BLDGPRM[21]
            // has bit 3 set, so sub_49A30 skips the branch that would OR 2.
            source_byte_38: 33,
            // The control byte initialized to 9 is not modified by
            // sub_49A30; it is distinct from source byte 0x38.
            control_flags: 9,
            mana,
            max_mana: 0,
            particle_index: 177,
            particle_byte_0x5d: 1,
            view_pitch: 2560,
            view_yaw: 0,
            view_fov: 256,
            view_roll: 2560,
            axis_x: 0,
            axis_z: 0,
            byte_0x46: 21,
            parent_entity_index: 0,
            source_byte_3e: source_entity_index as u8,
            position: source_position,
            drawing_enabled: true,
            active: true,
        };
        self.source_rng.insert(source_entity_index, entity_rng);
        self.authored_model45.push(source);
        Some(source)
    }
}
