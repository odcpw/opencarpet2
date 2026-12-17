//! Bounded, deterministic voxel edits for an explicitly enabled session.
//!
//! Coordinates are native units (64 per presentation unit), with X/Y on the
//! map and Z vertical. Base geometry is supplied by the level adapter; this
//! module owns the sparse differences, not an independent simulation.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

const MAX_COLUMNS: usize = 262_144;
const MAX_CELLS: usize = 1_048_576;
const MAX_REMOVED: usize = 1_048_576;
const MAX_RADIUS: i32 = 256;
const MAX_SEGMENT_STEPS: usize = 65_536;
const MAP_SIZE: i64 = 65_536;
const CHUNK_SIZE: i64 = 16 * 256;
const CHUNKS_PER_AXIS: i64 = MAP_SIZE / CHUNK_SIZE;
const TERRAIN_CELL: u16 = 16;
const TERRAIN_BOTTOM: i32 = -1024;
const TERRAIN_TOP: i32 = 9216;
const PLANE_LEN: usize = 256 * 256;

/// Identity accepted by the original two-kind voxel observation ABI.
#[derive(
    Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub enum VolumeId {
    Terrain,
    Building(u16),
}

#[derive(
    Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub enum SpatialVolumeId {
    Terrain,
    Building(u16),
    TerrainChunk(u8, u8),
    CeilingChunk(u8, u8),
    Castle { slot: u16, stage: u8 },
    Prop(u16),
}

impl SpatialVolumeId {
    fn wire_id(self) -> VolumeId {
        // The v1 ABI has no extension fields. Encode new identities in a
        // reserved range outside the native campaign's entity-slot pool.
        let slot = match self {
            Self::Terrain => return VolumeId::Terrain,
            Self::Building(slot) => slot,
            Self::TerrainChunk(x, y) => 0xf000 | (u16::from(y) << 4) | u16::from(x),
            Self::CeilingChunk(x, y) => 0xf100 | (u16::from(y) << 4) | u16::from(x),
            Self::Castle { slot, stage } => {
                0xa000 + (u16::from(stage.saturating_sub(1)) << 11) + (slot & 0x7ff)
            }
            Self::Prop(slot) => 0xe000 | (slot & 0x7ff),
        };
        VolumeId::Building(slot)
    }

    fn is_floor(self) -> bool {
        matches!(self, Self::Terrain | Self::TerrainChunk(..))
    }

    fn is_structure(self) -> bool {
        matches!(
            self,
            Self::Building(_) | Self::Castle { .. } | Self::Prop(_)
        )
    }

    fn feed(self, feed: &mut impl FnMut(&[u8])) {
        match self {
            Self::Terrain => feed(&[0]),
            Self::Building(slot) => {
                feed(&[1]);
                feed(&slot.to_le_bytes());
            }
            Self::TerrainChunk(x, y) => feed(&[2, x, y]),
            Self::CeilingChunk(x, y) => feed(&[3, x, y]),
            Self::Castle { slot, stage } => {
                feed(&[4, stage]);
                feed(&slot.to_le_bytes());
            }
            Self::Prop(slot) => {
                feed(&[5]);
                feed(&slot.to_le_bytes());
            }
        }
    }
}

impl PartialEq<SpatialVolumeId> for VolumeId {
    fn eq(&self, other: &SpatialVolumeId) -> bool {
        *self == other.wire_id()
    }
}

#[derive(
    Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub struct CellId {
    pub volume: SpatialVolumeId,
    pub x: u16,
    pub y: u16,
    pub z: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PublishedCell {
    pub volume: VolumeId,
    pub x: u16,
    pub y: u16,
    pub z: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Grid {
    pub origin: Point,
    pub cell_size: u16,
    pub dimensions: [u16; 3],
}

impl Grid {
    fn validate(self) -> Result<usize, &'static str> {
        if self.cell_size < 8 || self.dimensions.contains(&0) {
            return Err("voxel grid dimensions must be nonzero and cells at least 8 units");
        }
        let count = self
            .dimensions
            .into_iter()
            .try_fold(1_usize, |a, b| a.checked_mul(usize::from(b)))
            .ok_or("voxel grid size overflow")?;
        for (origin, dim) in [self.origin.x, self.origin.y, self.origin.z]
            .into_iter()
            .zip(self.dimensions)
        {
            let end = i64::from(origin) + i64::from(self.cell_size) * i64::from(dim);
            i32::try_from(end).map_err(|_| "voxel grid coordinate overflow")?;
        }
        Ok(count)
    }

    fn index(self, p: Point) -> Option<[u16; 3]> {
        let size = i32::from(self.cell_size);
        let mut out = [0; 3];
        for (i, (value, origin)) in [p.x, p.y, p.z]
            .into_iter()
            .zip([self.origin.x, self.origin.y, self.origin.z])
            .enumerate()
        {
            let n = (i64::from(value) - i64::from(origin)).div_euclid(i64::from(size));
            if n < 0 || n >= i64::from(self.dimensions[i]) {
                return None;
            }
            out[i] = n as u16;
        }
        Some(out)
    }

    fn center(self, index: [u16; 3]) -> Point {
        let s = i64::from(self.cell_size);
        Point {
            x: (i64::from(self.origin.x) + i64::from(index[0]) * s + s / 2) as i32,
            y: (i64::from(self.origin.y) + i64::from(index[1]) * s + s / 2) as i32,
            z: (i64::from(self.origin.z) + i64::from(index[2]) * s + s / 2) as i32,
        }
    }

    fn linear(self, p: [u16; 3]) -> usize {
        (usize::from(p[2]) * usize::from(self.dimensions[1]) + usize::from(p[1]))
            * usize::from(self.dimensions[0])
            + usize::from(p[0])
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
enum Base {
    // Topmost solid cell count per X/Y column. Cells below the bounded patch
    // remain solid; the adapter uses this only for the surface layer.
    Terrain(Vec<u16>),
    Building(Vec<u64>),
    Ceiling(Vec<u16>),
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Volume {
    pub id: SpatialVolumeId,
    pub grid: Grid,
    base: Base,
}

impl Volume {
    /// Immutable column counts in row-major X/Y order for terrain projection.
    pub fn terrain_columns(&self) -> Option<&[u16]> {
        match &self.base {
            Base::Terrain(columns) | Base::Ceiling(columns) => Some(columns),
            Base::Building(_) => None,
        }
    }

    /// Immutable packed occupancy, indexed X-fastest, then Y, then Z.
    pub fn building_bits(&self) -> Option<&[u64]> {
        match &self.base {
            Base::Terrain(_) | Base::Ceiling(_) => None,
            Base::Building(bits) => Some(bits),
        }
    }

    pub fn terrain(grid: Grid, heights: Vec<u16>) -> Result<Self, &'static str> {
        grid.validate()?;
        let columns = usize::from(grid.dimensions[0]) * usize::from(grid.dimensions[1]);
        if columns > MAX_COLUMNS
            || heights.len() != columns
            || heights.iter().any(|h| *h > grid.dimensions[2])
        {
            return Err("invalid voxel terrain columns");
        }
        Ok(Self {
            id: SpatialVolumeId::Terrain,
            grid,
            base: Base::Terrain(heights),
        })
    }

    pub fn building(
        id: u16,
        grid: Grid,
        cells: impl IntoIterator<Item = [u16; 3]>,
    ) -> Result<Self, &'static str> {
        Self::structure(SpatialVolumeId::Building(id), grid, cells)
    }

    pub fn structure(
        id: SpatialVolumeId,
        grid: Grid,
        cells: impl IntoIterator<Item = [u16; 3]>,
    ) -> Result<Self, &'static str> {
        let count = grid.validate()?;
        if !id.is_structure()
            || matches!(id, SpatialVolumeId::Castle { stage, .. } if !(1..=8).contains(&stage))
        {
            return Err("invalid voxel structure identity");
        }
        if count > MAX_CELLS {
            return Err("voxel building exceeds cell limit");
        }
        let mut bits = vec![0_u64; count.div_ceil(64)];
        for p in cells {
            if p.into_iter()
                .zip(grid.dimensions)
                .any(|(value, limit)| value >= limit)
            {
                return Err("building cell outside voxel grid");
            }
            let index = grid.linear(p);
            bits[index / 64] |= 1_u64 << (index % 64);
        }
        Ok(Self {
            id,
            grid,
            base: Base::Building(bits),
        })
    }

    fn solid(&self, p: [u16; 3]) -> bool {
        match &self.base {
            Base::Terrain(heights) => {
                p[2] < heights
                    [usize::from(p[1]) * usize::from(self.grid.dimensions[0]) + usize::from(p[0])]
            }
            Base::Ceiling(bottoms) => {
                p[2] >= bottoms
                    [usize::from(p[1]) * usize::from(self.grid.dimensions[0]) + usize::from(p[0])]
            }
            Base::Building(bits) => {
                let index = self.grid.linear(p);
                bits[index / 64] & (1_u64 << (index % 64)) != 0
            }
        }
    }

    fn cell(&self, p: [u16; 3]) -> CellId {
        CellId {
            volume: self.id,
            x: p[0],
            y: p[1],
            z: p[2],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapse_events_are_deterministic_and_remove_debris() {
        for id in [
            SpatialVolumeId::Building(3),
            SpatialVolumeId::Castle { slot: 4, stage: 1 },
        ] {
            let grid = Grid {
                origin: Point { x: 0, y: 0, z: 0 },
                cell_size: 8,
                dimensions: [3, 1, 3],
            };
            let cells = (0..3).flat_map(|z| [[0, 0, z], [2, 0, z]]);
            let world =
                VoxelWorld::new(1, vec![Volume::structure(id, grid, cells).unwrap()]).unwrap();
            let mut a = world.clone();
            let mut b = world;
            let impact = grid.center([2, 0, 0]);
            assert_eq!(a.remove_sphere(impact, 1), b.remove_sphere(impact, 1));
            let delta = a.delta_since(0).unwrap();
            assert_eq!(delta, b.delta_since(0).unwrap());
            assert_eq!(delta.detached_clusters.len(), 1);
            let cluster = &delta.detached_clusters[0];
            assert_eq!(cluster.decision, CollapseDecision::ShedDetached);
            assert_eq!(
                (cluster.sequence, cluster.revision, cluster.cells.len()),
                (1, 1, 2)
            );
            assert!(cluster.mass_microkg > 0);
            for cell in &cluster.cells {
                assert_eq!(a.occupied(grid.center([cell.x, cell.y, cell.z])), None);
            }
            assert!(a.occupied(grid.center([0, 0, 2])).is_some());
        }
        let grid = Grid {
            origin: Point { x: 0, y: 0, z: 0 },
            cell_size: 8,
            dimensions: [3, 1, 2],
        };
        let volume =
            Volume::building(2, grid, [[0, 0, 0], [0, 0, 1], [1, 0, 1], [2, 0, 1]]).unwrap();
        let mut world = VoxelWorld::new(1, vec![volume]).unwrap();
        world.remove_sphere(grid.center([2, 0, 1]), 1).unwrap();
        assert_eq!(
            world.delta_since(0).unwrap().detached_clusters[0].decision,
            CollapseDecision::Topple
        );
        assert!(world.occupied(grid.center([0, 0, 0])).is_none());
    }

    #[test]
    fn sequential_sparse_deltas_match_full_snapshot() {
        let grid = Grid {
            origin: Point { x: 0, y: 0, z: 0 },
            cell_size: 8,
            dimensions: [3, 1, 3],
        };
        let cells = (0..3).flat_map(|z| [[0, 0, z], [2, 0, z]]);
        let mut source =
            VoxelWorld::new(1, vec![Volume::building(3, grid, cells).unwrap()]).unwrap();
        let mut replica = source.clone();
        for position in [[2, 0, 0], [0, 0, 0]] {
            let previous = source.revision();
            source.remove_sphere(grid.center(position), 1).unwrap();
            let delta = source.delta_since(previous).unwrap();
            for volume in delta.added_volumes {
                Arc::make_mut(&mut replica.volumes).insert(volume.id, Arc::new(volume));
            }
            Arc::make_mut(&mut replica.removed).extend(delta.removed_cells);
            replica.revision = delta.to_revision;
            if let Some(last) = delta.detached_clusters.last() {
                replica.cluster_sequence = last.sequence;
            }
            replica.refresh_geometry();
            assert_eq!(
                serde_json::to_vec(&replica).unwrap(),
                serde_json::to_vec(&source).unwrap()
            );
        }
        assert_eq!(
            source
                .delta_since(0)
                .unwrap()
                .detached_clusters
                .iter()
                .map(|c| c.sequence)
                .collect::<Vec<_>>(),
            [1, 2]
        );
    }

    #[test]
    fn delta_carries_lazy_chunks_and_expires_after_rebase() {
        let mut world =
            VoxelWorld::chunked(3, Vec::new(), &vec![100; PLANE_LEN], None, true).unwrap();
        let mut replica = world.clone();
        world
            .remove_sphere(
                Point {
                    x: 5000,
                    y: 9024,
                    z: 3160,
                },
                21,
            )
            .unwrap();
        let delta = world.delta_since(0).unwrap();
        assert!(!delta.added_volumes.is_empty());
        for volume in delta.added_volumes {
            Arc::make_mut(&mut replica.volumes).insert(volume.id, Arc::new(volume));
        }
        Arc::make_mut(&mut replica.removed).extend(delta.removed_cells);
        replica.revision = delta.to_revision;
        replica.refresh_geometry();
        assert_eq!(
            serde_json::to_vec(&replica).unwrap(),
            serde_json::to_vec(&world).unwrap()
        );
        assert!(world.sync_source_terrain(&vec![110; PLANE_LEN]).unwrap());
        assert!(world.delta_since(1).is_err());
        assert_eq!(
            world
                .delta_since(world.revision())
                .unwrap()
                .removed_cells
                .len(),
            0
        );
    }

    fn fixture(generation: u64) -> VoxelWorld {
        let terrain = Grid {
            origin: Point { x: 0, y: 0, z: -32 },
            cell_size: 8,
            dimensions: [8, 8, 8],
        };
        let building = Grid {
            origin: Point {
                x: 16,
                y: 16,
                z: 32,
            },
            cell_size: 16,
            dimensions: [3, 3, 3],
        };
        // A solid outer shell with a missing central cell.
        let shell = (0..3).flat_map(|z| {
            (0..3).flat_map(move |y| {
                (0..3).filter_map(move |x| (x != 1 || y != 1 || z != 1).then_some([x, y, z]))
            })
        });
        VoxelWorld::new(
            generation,
            vec![
                Volume::terrain(terrain, vec![8; 64]).unwrap(),
                Volume::building(38, building, shell).unwrap(),
            ],
        )
        .unwrap()
    }

    fn removed_poses(world: &VoxelWorld) -> Vec<(SpatialVolumeId, Point)> {
        world
            .carved_cells()
            .map(|cell| {
                let volume = world.volume(cell.volume).unwrap();
                (cell.volume, volume.grid.center([cell.x, cell.y, cell.z]))
            })
            .collect()
    }

    #[test]
    fn crater_changes_surface_and_geometry_and_replay_is_stable() {
        let mut world = fixture(7);
        let mut replay = fixture(7);
        let before = world.clone();
        assert!(Arc::ptr_eq(&world.volumes, &before.volumes));
        assert!(Arc::ptr_eq(&world.removed, &before.removed));
        let point = Point {
            x: 28,
            y: 28,
            z: 28,
        };
        assert_eq!(world.terrain_height(point.x, point.y), Some(32));
        let edit = world.remove_sphere(point, 12).unwrap();
        assert!(Arc::ptr_eq(&world.volumes, &before.volumes));
        assert!(!Arc::ptr_eq(&world.removed, &before.removed));
        assert_eq!(before.terrain_height(point.x, point.y), Some(32));
        assert!(!edit.removed.is_empty());
        assert!(world.terrain_height(point.x, point.y).unwrap() < 32);
        assert_eq!(world.occupied(point), None);
        assert_eq!(world.terrain_height(-1, point.y), None);
        assert_eq!(edit, replay.remove_sphere(point, 12).unwrap());
        assert_eq!(world, replay);
        assert_eq!(world.deterministic_hash(), replay.deterministic_hash());
        assert_eq!(world.carved_cells().collect::<Vec<_>>(), edit.removed);
        let duplicate = world.remove_sphere(point, 12).unwrap();
        assert!(duplicate.removed.is_empty());
        assert_eq!(duplicate.revision, 1);
    }

    #[test]
    fn source_deformation_rebases_terrain_without_moving_holes_or_buildings() {
        let mut world = fixture(7);
        let initial_plane = vec![100; 256 * 256];
        world.bind_source_terrain(&initial_plane).unwrap();
        world
            .remove_sphere(
                Point {
                    x: 28,
                    y: 28,
                    z: 28,
                },
                12,
            )
            .unwrap();
        world
            .remove_sphere(
                Point {
                    x: 24,
                    y: 40,
                    z: 56,
                },
                9,
            )
            .unwrap();
        let poses = removed_poses(&world);
        let building = world
            .spatial_volumes()
            .find(|v| v.id == SpatialVolumeId::Building(38))
            .unwrap()
            .clone();
        let initial_top = world.terrain_height(4, 4).unwrap();
        let initial_base = world.base_hash();
        let initial_revision = world.revision();
        let mut replay = world.clone();
        for level in [90_u8, 110, 100, 90] {
            let plane = vec![level; 256 * 256];
            assert!(world.sync_source_terrain(&plane).unwrap());
            assert!(replay.sync_source_terrain(&plane).unwrap());
            assert_eq!(
                world.terrain_height(4, 4),
                Some(initial_top + (i32::from(level) - 100) * 32)
            );
            assert_eq!(
                removed_poses(&world),
                poses,
                "source height changes retain each hole's world pose"
            );
            assert_eq!(
                world
                    .spatial_volumes()
                    .find(|v| v.id == SpatialVolumeId::Building(38)),
                Some(&building)
            );
            assert_eq!(world, replay);
            assert_eq!(world.deterministic_hash(), replay.deterministic_hash());
            let unchanged = world.clone();
            assert!(!world.sync_source_terrain(&plane).unwrap());
            assert_eq!(world, unchanged, "duplicate source publication is inert");
        }
        assert_ne!(world.base_hash(), initial_base);
        assert_eq!(world.revision(), initial_revision + 4);
        let unchanged = world.clone();
        assert!(world.sync_source_terrain(&[]).is_err());
        assert_eq!(
            world, unchanged,
            "bad source extent cannot partially publish a grid"
        );
    }

    #[test]
    fn source_binding_hash_distinguishes_future_deformation_with_equal_geometry() {
        let mut one = fixture(7);
        let mut two = one.clone();
        let unbound_hash = one.deterministic_hash();
        let plane = vec![100; 256 * 256];
        let other_plane = vec![101; 256 * 256];
        one.bind_source_terrain(&plane).unwrap();
        two.bind_source_terrain(&other_plane).unwrap();
        assert_eq!(one.volumes(), two.volumes());
        assert_eq!(one.base_hash(), two.base_hash());
        assert_eq!(one.revision(), two.revision());
        assert_ne!(one.deterministic_hash(), unbound_hash);
        assert_ne!(one.deterministic_hash(), two.deterministic_hash());
        let bound = one.clone();
        one.bind_source_terrain(&plane).unwrap();
        assert_eq!(one, bound, "repeated binding must remain inert");
        assert!(!one.sync_source_terrain(&plane).unwrap());
        assert!(two.sync_source_terrain(&plane).unwrap());
        assert_eq!(one.terrain_height(4, 4), Some(32));
        assert_eq!(two.terrain_height(4, 4), Some(0));
    }

    #[test]
    fn building_breach_changes_segment_collision_without_erasing_neighbor() {
        let mut world = fixture(11);
        let start = Point { x: 0, y: 40, z: 56 };
        let end = Point {
            x: 64,
            y: 40,
            z: 56,
        };
        let (_, first) = world.segment_contact(start, end).unwrap().unwrap();
        assert_eq!(first.volume, SpatialVolumeId::Building(38));
        let center = Point {
            x: 24,
            y: 40,
            z: 56,
        };
        let edit = world.remove_sphere(center, 9).unwrap();
        assert!(edit.removed.contains(&first));
        assert_eq!(world.occupied(center), None);
        assert!(
            world
                .occupied(Point {
                    x: 24,
                    y: 24,
                    z: 56
                })
                .is_some()
        );
        let (_, second) = world.segment_contact(start, end).unwrap().unwrap();
        assert_ne!(first, second);
    }

    #[test]
    fn segment_finds_thin_corner_crossing_in_both_directions() {
        let grid = Grid {
            origin: Point { x: 0, y: 0, z: 0 },
            cell_size: 8,
            dimensions: [3, 3, 1],
        };
        let world =
            VoxelWorld::new(1, vec![Volume::building(2, grid, [[1, 0, 0]]).unwrap()]).unwrap();
        // The segment clips cell (1,0,0) for less than one native unit.
        let a = Point { x: 0, y: 0, z: 4 };
        let b = Point { x: 16, y: 15, z: 4 };
        let forward = world.segment_contact(a, b).unwrap().unwrap().1;
        let reverse = world.segment_contact(b, a).unwrap().unwrap().1;
        assert_eq!(
            forward,
            CellId {
                volume: SpatialVolumeId::Building(2),
                x: 1,
                y: 0,
                z: 0
            }
        );
        assert_eq!(forward, reverse);
        let miss_a = Point { x: 0, y: 9, z: 4 };
        let miss_b = Point { x: 24, y: 9, z: 4 };
        assert_eq!(world.segment_contact(miss_a, miss_b).unwrap(), None);
        assert_eq!(
            world
                .building_sweep_contact(miss_a, miss_b, 2, 0)
                .unwrap()
                .unwrap()
                .1,
            forward
        );
        assert_eq!(
            world
                .building_sweep_contact(miss_b, miss_a, 2, 0)
                .unwrap()
                .unwrap()
                .1,
            forward
        );
    }

    #[test]
    fn content_hash_ignores_revision_and_crater_has_no_overhang() {
        let grid = Grid {
            origin: Point { x: 0, y: 0, z: 0 },
            cell_size: 8,
            dimensions: [2, 1, 4],
        };
        let make = || VoxelWorld::new(2, vec![Volume::terrain(grid, vec![4, 4]).unwrap()]).unwrap();
        let mut one = make();
        let mut two = make();
        one.remove_sphere(Point { x: 8, y: 4, z: 4 }, 5).unwrap();
        two.remove_sphere(Point { x: 4, y: 4, z: 4 }, 1).unwrap();
        two.remove_sphere(Point { x: 12, y: 4, z: 4 }, 1).unwrap();
        assert_ne!(one.revision(), two.revision());
        assert_eq!(
            one.carved_cells().collect::<Vec<_>>(),
            two.carved_cells().collect::<Vec<_>>()
        );
        assert_eq!(one.deterministic_hash(), two.deterministic_hash());
        assert_eq!(one.terrain_height(4, 4), Some(0));
        assert_eq!(one.occupied(Point { x: 4, y: 4, z: 28 }), None);
    }

    #[test]
    fn grid_checks_wide_extent_before_casting() {
        let valid = Grid {
            origin: Point {
                x: i32::MIN,
                y: 0,
                z: 0,
            },
            cell_size: u16::MAX,
            dimensions: [u16::MAX, 1, 1],
        };
        assert!(valid.validate().is_ok());
        assert!(valid.center([u16::MAX - 1, 0, 0]).x > 0);
        let invalid = Grid {
            origin: Point { x: 0, y: 0, z: 0 },
            ..valid
        };
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn invalid_inputs_leave_world_intact_and_generation_distinguishes_reset() {
        let mut world = fixture(12);
        let before = world.clone();
        assert!(world.remove_sphere(Point { x: 0, y: 0, z: 0 }, 0).is_err());
        assert!(
            world
                .remove_sphere(Point { x: 0, y: 0, z: 0 }, MAX_RADIUS + 1)
                .is_err()
        );
        assert_eq!(world, before);
        let reset = fixture(13);
        assert_eq!(reset.deterministic_hash(), before.deterministic_hash());
        assert_ne!(reset.generation(), before.generation());
        assert_eq!(
            reset.occupied(Point {
                x: 24,
                y: 24,
                z: 56
            }),
            before.occupied(Point {
                x: 24,
                y: 24,
                z: 56
            })
        );
        let bad = Grid {
            origin: Point { x: 0, y: 0, z: 0 },
            cell_size: 8,
            dimensions: [2, 2, 2],
        };
        assert!(Volume::terrain(bad, vec![3; 4]).is_err());
        assert!(Volume::building(38, bad, [[2, 0, 0]]).is_err());
    }

    #[test]
    fn more_than_sixteen_structures_take_independent_damage() {
        let mut volumes = Vec::new();
        for slot in 0..40 {
            let grid = Grid {
                origin: Point {
                    x: i32::from(slot) * 4096,
                    y: 0,
                    z: 0,
                },
                cell_size: 16,
                dimensions: [1, 1, 1],
            };
            let id = if slot % 2 == 0 {
                SpatialVolumeId::Building(slot)
            } else {
                SpatialVolumeId::Castle { slot, stage: 1 }
            };
            volumes.push(Volume::structure(id, grid, [[0, 0, 0]]).unwrap());
        }
        let mut world = VoxelWorld::new(1, volumes).unwrap();
        assert_eq!(world.volumes().len(), 40);
        for slot in 0..40 {
            let point = Point {
                x: slot * 4096 + 8,
                y: 8,
                z: 8,
            };
            let occupied = world.occupied(point).unwrap();
            let from = Point {
                x: point.x - 32,
                ..point
            };
            assert_eq!(
                world.segment_contact(from, point).unwrap().unwrap().1,
                occupied
            );
            assert_eq!(world.remove_sphere(point, 1).unwrap().removed, [occupied]);
            assert_eq!(world.segment_contact(from, point).unwrap(), None);
        }
        assert_eq!(world.removed_count(), 40);
    }

    #[test]
    fn castle_stage_upgrade_replaces_geometry_and_keeps_coincident_edits() {
        let grid = Grid {
            origin: Point { x: 0, y: 0, z: 0 },
            cell_size: 16,
            dimensions: [1, 1, 8],
        };
        let stage = |stage| {
            Volume::structure(
                SpatialVolumeId::Castle { slot: 17, stage },
                grid,
                (0..u16::from(stage)).map(|z| [0, 0, z]),
            )
            .unwrap()
        };
        let mut world = VoxelWorld::new(3, Vec::new()).unwrap();
        assert!(world.upsert_castle(stage(1)).unwrap());
        let foundation = grid.center([0, 0, 0]);
        assert_eq!(world.remove_sphere(foundation, 1).unwrap().removed.len(), 1);
        for level in 2..=8 {
            let next = stage(level);
            assert!(world.upsert_castle(next.clone()).unwrap());
            assert!(!world.upsert_castle(next).unwrap());
            assert_eq!(world.volumes().len(), 1);
            assert_eq!(world.occupied(foundation), None);
            let high = grid.center([0, 0, u16::from(level) - 1]);
            assert_eq!(
                world.occupied(high).unwrap().volume,
                SpatialVolumeId::Castle {
                    slot: 17,
                    stage: level
                }
            );
        }
        let replayed =
            serde_json::from_slice::<VoxelWorld>(&serde_json::to_vec(&world).unwrap()).unwrap();
        assert_eq!(replayed, world);
    }

    #[test]
    fn cave_chunks_allocate_on_impact_and_carve_across_the_toroidal_edge() {
        let floor = vec![100; PLANE_LEN];
        let ceiling = vec![200; PLANE_LEN];
        let mut world = VoxelWorld::chunked(3, Vec::new(), &floor, Some(&ceiling), true).unwrap();
        assert!(world.volumes().is_empty());
        let in_air = Point {
            x: 0,
            y: 8,
            z: 4800,
        };
        assert!(world.remove_sphere(in_air, 12).unwrap().removed.is_empty());
        assert!(world.volumes().is_empty());
        let cut = Point { z: 3144, ..in_air };
        let edit = world.remove_sphere(cut, 12).unwrap();
        assert_eq!(
            edit.removed
                .iter()
                .map(|cell| cell.volume)
                .collect::<Vec<_>>(),
            [
                SpatialVolumeId::TerrainChunk(0, 0),
                SpatialVolumeId::TerrainChunk(15, 0)
            ]
        );
        let roof = world
            .volume(SpatialVolumeId::TerrainChunk(15, 0))
            .unwrap()
            .grid;
        assert_eq!(
            i32::from(roof.dimensions[0]) * i32::from(roof.cell_size),
            16 * 256
        );
        for x in [-8, 8, 65528, 65544] {
            assert_eq!(world.occupied(Point { x, ..cut }), None);
            assert!(world.occupied(Point { x, z: 3192, ..cut }).is_some());
            assert_eq!(world.terrain_height(x, cut.y), Some(3200));
        }
        let ceiling_cut = Point { z: 6456, ..in_air };
        let edit = world.remove_sphere(ceiling_cut, 12).unwrap();
        assert_eq!(
            edit.removed
                .iter()
                .map(|cell| cell.volume)
                .collect::<Vec<_>>(),
            [
                SpatialVolumeId::CeilingChunk(0, 0),
                SpatialVolumeId::CeilingChunk(15, 0)
            ]
        );
        assert_eq!(
            world.occupied(Point {
                x: -8,
                ..ceiling_cut
            }),
            None
        );
        assert!(
            world
                .occupied(Point {
                    x: -8,
                    z: 6408,
                    ..ceiling_cut
                })
                .is_some()
        );
        assert_eq!(world.ceiling_height(-8, 8), Some(6400));
        assert!(world.sync_source_ceiling(&vec![199; PLANE_LEN]).unwrap());
        assert_eq!(
            world.occupied(Point {
                x: -8,
                ..ceiling_cut
            }),
            None
        );
        assert_eq!(world.ceiling_height(-8, 8), Some(6368));
        assert_eq!(
            world
                .removed_cells()
                .filter(|cell| cell.volume == VolumeId::Building(0xf10f))
                .count(),
            1
        );
        let a = Point {
            x: 65520,
            z: 6408,
            ..ceiling_cut
        };
        let b = Point { x: 65552, ..a };
        assert_eq!(
            world.segment_contact(a, b).unwrap().unwrap().1.volume,
            SpatialVolumeId::CeilingChunk(15, 0)
        );
    }

    #[test]
    fn chunk_source_deformation_preserves_carved_world_positions() {
        let floor = vec![100; PLANE_LEN];
        let mut world = VoxelWorld::chunked(3, Vec::new(), &floor, None, true).unwrap();
        let cut = Point {
            x: 5000,
            y: 9024,
            z: 3160,
        };
        let edit = world.remove_sphere(cut, 21).unwrap();
        assert!(!edit.removed.is_empty());
        let poses = removed_poses(&world);
        let chunk = world
            .volume(SpatialVolumeId::TerrainChunk(1, 2))
            .unwrap()
            .grid;
        for height in [90, 110, 100] {
            assert!(world.sync_source_terrain(&vec![height; PLANE_LEN]).unwrap());
            assert_eq!(removed_poses(&world), poses);
            assert_eq!(world.occupied(cut), None);
            assert_eq!(
                world
                    .volume(SpatialVolumeId::TerrainChunk(1, 2))
                    .unwrap()
                    .grid,
                chunk
            );
            assert_eq!(world.volumes().len(), 1);
        }
        assert_eq!(world.terrain_height(cut.x, cut.y), Some(3200));
    }

    #[test]
    fn live_build_footprints_keep_neighboring_structures_and_material_openings() {
        let seed_for = |slot, x, footprint_size, cells: &[u8]| StructureSeed {
            id: SpatialVolumeId::Building(slot),
            anchor: Point {
                x,
                y: 2048,
                z: 3200,
            },
            footprint: crate::spells::castle::source::CastleBuildFootprint::from_owner_cells(
                57,
                footprint_size,
                1,
                cells,
            )
            .unwrap(),
        };
        let world = VoxelWorldSeed {
            height_plane: vec![100; PLANE_LEN],
            houses: Vec::new(),
            selected_slot: 0,
            modern_heights: Vec::new(),
            chunked: Some(ChunkSeed {
                structures: vec![
                    seed_for(7, 0, 3, &[16, 40, 8, 40, 19, 40]),
                    seed_for(8, 512, 1, &[20, 40]),
                ],
                ceiling_plane: None,
                allow_overhangs: false,
            }),
        }
        .build_world(1)
        .unwrap();
        assert_eq!(world.volumes().len(), 2);
        let point = Point {
            x: -248,
            y: 2056,
            z: 3240,
        };
        assert_eq!(
            world.occupied(point).unwrap().volume,
            SpatialVolumeId::Building(7)
        );
        assert_eq!(
            world.occupied(Point { x: 65288, ..point }),
            world.occupied(point)
        );
        assert_eq!(world.occupied(Point { x: 8, ..point }), None);
        assert_eq!(
            world.occupied(Point { x: 520, ..point }).unwrap().volume,
            SpatialVolumeId::Building(8)
        );
    }

    #[test]
    fn seed_strips_source_stamp_and_replays_geometry_from_serialized_inputs() {
        let mut plane = vec![100; 65_536];
        let x = 32_000_u16;
        let y = 40_000_u16;
        let sx = ((i32::from(x) + 128) >> 8) - 1;
        let sy = ((i32::from(y) + 128) >> 8) - 1;
        let mut cells = vec![[16, 0]; 9];
        cells[4][1] = 7;
        plane[(((sy + 1) & 255) * 256 + ((sx + 1) & 255)) as usize] = 107;
        let seed = VoxelWorldSeed {
            height_plane: plane,
            houses: vec![HouseSeed {
                slot: 38,
                build_index: 26,
                x,
                y,
                width: 3,
                height: 3,
                cells,
            }],
            selected_slot: 38,
            modern_heights: vec![50.0_f32.to_bits(); 17 * 21 + 256 * 320],
            chunked: None,
        };
        let mut world = seed.build_world(4).unwrap();
        let encoded = serde_json::to_vec(&seed).unwrap();
        let restored: VoxelWorldSeed = serde_json::from_slice(&encoded).unwrap();
        let replay = restored.build_world(4).unwrap();
        assert_eq!(world, replay);
        let building = world
            .spatial_volumes()
            .find(|v| v.id == SpatialVolumeId::Building(38))
            .unwrap();
        let center = Point {
            x: building.grid.origin.x + 264,
            y: building.grid.origin.y + 264,
            z: building.grid.origin.z + 8,
        };
        assert_eq!(world.terrain_height(center.x, center.y), Some(3200));
        assert_eq!(
            world.occupied(center).unwrap().volume,
            SpatialVolumeId::Building(38)
        );
        let edit = world.remove_sphere(center, 106).unwrap();
        assert!(!edit.removed.is_empty());
        assert_eq!(world.occupied(center), None);
        assert_ne!(world.deterministic_hash(), replay.deterministic_hash());
        let mut bad = restored;
        bad.height_plane[(((sy + 1) & 255) * 256 + ((sx + 1) & 255)) as usize] = 3;
        assert!(bad.build_world(4).is_err());
        let mut overlap = seed.clone();
        let mut neighbor = seed.houses[0].clone();
        neighbor.slot = 39;
        neighbor.x += 1280;
        let nx = ((i32::from(neighbor.x) + 128) >> 8) - 1;
        overlap.height_plane[(((sy + 1) & 255) * 256 + ((nx + 1) & 255)) as usize] = 107;
        overlap.houses.push(neighbor);
        assert_eq!(
            overlap.build_world(4).unwrap_err(),
            "another BUILD stamp intersects the voxel patch"
        );
        let mut invalid = seed;
        invalid.modern_heights[0] = f32::NAN.to_bits();
        assert!(invalid.build_world(4).is_err());
    }
}

type Volumes = BTreeMap<SpatialVolumeId, Arc<Volume>>;
type Bucket = (i64, i64);

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct SpatialIndex {
    buckets: BTreeMap<Bucket, BTreeSet<(SpatialVolumeId, Bucket)>>,
    wide: BTreeSet<SpatialVolumeId>,
}

fn bucket_rect(min: [i64; 2], max: [i64; 2]) -> impl Iterator<Item = Bucket> {
    let [x0, y0] = min.map(|p| p.div_euclid(CHUNK_SIZE));
    let [x1, y1] = max.map(|p| p.div_euclid(CHUNK_SIZE));
    (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| (x, y)))
}

impl SpatialIndex {
    fn build(volumes: &Volumes, toroidal: bool) -> Self {
        let mut index = Self::default();
        for volume in volumes.values() {
            let grid = volume.grid;
            let min = [i64::from(grid.origin.x), i64::from(grid.origin.y)];
            let max = [0, 1].map(|axis| {
                min[axis] + i64::from(grid.dimensions[axis]) * i64::from(grid.cell_size) - 1
            });
            let mut buckets = bucket_rect(min, max);
            let first: Vec<_> = buckets.by_ref().take(1025).collect();
            if first.len() > 1024 {
                index.wide.insert(volume.id);
                continue;
            }
            for (x, y) in first {
                let (key, image) = if toroidal {
                    (
                        (x.rem_euclid(CHUNKS_PER_AXIS), y.rem_euclid(CHUNKS_PER_AXIS)),
                        (x.div_euclid(CHUNKS_PER_AXIS), y.div_euclid(CHUNKS_PER_AXIS)),
                    )
                } else {
                    ((x, y), (0, 0))
                };
                index
                    .buckets
                    .entry(key)
                    .or_default()
                    .insert((volume.id, image));
            }
        }
        index
    }
}

/// Projection of a volume through the original ABI's identity field.
pub struct PublishedVolume<'a> {
    pub id: VolumeId,
    pub grid: Grid,
    volume: &'a Volume,
}

impl<'a> PublishedVolume<'a> {
    pub fn terrain_columns(&self) -> Option<&'a [u16]> {
        self.volume.terrain_columns()
    }
    pub fn building_bits(&self) -> Option<&'a [u64]> {
        self.volume.building_bits()
    }
}

/// A borrowed view of the volumes in stable identity order.
#[derive(Debug, Eq, PartialEq)]
pub struct VolumeView<'a>(&'a Volumes);

impl<'a> VolumeView<'a> {
    pub fn iter(&self) -> impl Iterator<Item = PublishedVolume<'a>> + use<'a> {
        self.0.values().map(|volume| PublishedVolume {
            id: volume.id.wire_id(),
            grid: volume.grid,
            volume,
        })
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A deterministic debris handoff; coordinates are in native X/Y/Z order.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DetachedCluster {
    pub sequence: u64,
    pub revision: u64,
    pub volume: SpatialVolumeId,
    pub decision: CollapseDecision,
    pub cells: Vec<CellId>,
    pub mass_microkg: u128,
    pub com_um: [i64; 3],
    pub inertia_diag: [u128; 3],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum CollapseDecision {
    ShedDetached,
    Topple,
    Collapse,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VoxelDelta {
    pub from_revision: u64,
    pub to_revision: u64,
    pub added_volumes: Vec<Volume>,
    pub removed_cells: Vec<CellId>,
    pub detached_clusters: Vec<DetachedCluster>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DeltaEntry {
    revision: u64,
    added_volumes: Vec<Volume>,
    removed_cells: Vec<CellId>,
    detached_clusters: Vec<DetachedCluster>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct VoxelWorld {
    generation: u64,
    revision: u64,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    cluster_sequence: u64,
    #[serde(skip)]
    delta_history: Arc<VecDeque<DeltaEntry>>,
    // Keep the original ordered sequence on disk for legacy save readers.
    #[serde(serialize_with = "serialize_volumes")]
    volumes: Arc<Volumes>,
    removed: Arc<BTreeSet<CellId>>,
    base_hash: u64,
    content_hash: u64,
    source_terrain: Option<SourceTerrain>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chunks: Option<ChunkSource>,
    #[serde(skip)]
    index: Arc<SpatialIndex>,
}

// The bounded delivery journal is transient and is not part of saved state.
impl PartialEq for VoxelWorld {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation
            && self.revision == other.revision
            && self.cluster_sequence == other.cluster_sequence
            && self.volumes == other.volumes
            && self.removed == other.removed
            && self.base_hash == other.base_hash
            && self.content_hash == other.content_hash
            && self.source_terrain == other.source_terrain
            && self.chunks == other.chunks
            && self.index == other.index
    }
}
impl Eq for VoxelWorld {}

fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

fn serialize_volumes<S: serde::Serializer>(
    volumes: &Volumes,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(volumes.values())
}

impl<'de> serde::Deserialize<'de> for VoxelWorld {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Stored {
            generation: u64,
            revision: u64,
            #[serde(default)]
            cluster_sequence: u64,
            volumes: Vec<Arc<Volume>>,
            removed: Arc<BTreeSet<CellId>>,
            base_hash: u64,
            content_hash: u64,
            source_terrain: Option<SourceTerrain>,
            #[serde(default)]
            chunks: Option<ChunkSource>,
        }
        let value = <Stored as serde::Deserialize>::deserialize(deserializer)?;
        if value
            .volumes
            .windows(2)
            .any(|pair| pair[0].id >= pair[1].id)
        {
            return Err(serde::de::Error::custom(
                "voxel snapshot volume order is invalid",
            ));
        }
        let mut chunks = value.chunks;
        if let Some(source) = &mut chunks {
            source.validate().map_err(serde::de::Error::custom)?;
            source.refresh_ground();
        }
        let volumes = value
            .volumes
            .into_iter()
            .map(|volume| (volume.id, volume))
            .collect();
        let index = Arc::new(SpatialIndex::build(&volumes, chunks.is_some()));
        let world = Self {
            generation: value.generation,
            revision: value.revision,
            cluster_sequence: value.cluster_sequence,
            delta_history: Arc::new(VecDeque::new()),
            volumes: Arc::new(volumes),
            removed: value.removed,
            base_hash: value.base_hash,
            content_hash: value.content_hash,
            source_terrain: value.source_terrain,
            chunks,
            index,
        };
        world
            .validate_snapshot()
            .map_err(serde::de::Error::custom)?;
        Ok(world)
    }
}

/// The source planes are shared by all lazy chunks. Stamp deltas restore
/// terrain under the separately voxelized BUILD geometry.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
struct ChunkSource {
    ground: Arc<[u8]>,
    ceilings: Option<Arc<[u8]>>,
    allow_overhangs: bool,
    #[serde(default)]
    legacy_ceiling: bool,
    stamp_deltas: Arc<BTreeMap<usize, u8>>,
    #[serde(skip)]
    unstamped_ground: Option<Arc<[u8]>>,
}

impl ChunkSource {
    fn validate(&self) -> Result<(), &'static str> {
        if self.ground.len() != PLANE_LEN
            || self.ceilings.as_ref().is_some_and(|p| p.len() != PLANE_LEN)
            || self.stamp_deltas.keys().any(|&i| i >= PLANE_LEN)
        {
            return Err("invalid voxel chunk source planes");
        }
        Ok(())
    }

    fn refresh_ground(&mut self) {
        self.unstamped_ground = if self.stamp_deltas.is_empty() {
            None
        } else {
            let mut ground = self.ground.to_vec();
            for (&index, &delta) in self.stamp_deltas.iter() {
                ground[index] = ground[index].saturating_sub(delta);
            }
            Some(Arc::from(ground))
        };
    }

    fn ground_plane(&self) -> &[u8] {
        self.unstamped_ground.as_deref().unwrap_or(&self.ground)
    }

    fn volume(&self, id: SpatialVolumeId, ground: &[u8]) -> Option<Volume> {
        let (cx, cy, ceiling) = match id {
            SpatialVolumeId::TerrainChunk(cx, cy) => (cx, cy, false),
            SpatialVolumeId::CeilingChunk(cx, cy) => (cx, cy, true),
            _ => return None,
        };
        let plane = if ceiling {
            self.ceilings.as_deref()?
        } else {
            ground
        };
        let width = (CHUNK_SIZE / i64::from(TERRAIN_CELL)) as u16;
        let depth = ((TERRAIN_TOP - TERRAIN_BOTTOM) / i32::from(TERRAIN_CELL)) as u16;
        let grid = Grid {
            origin: Point {
                x: i32::from(cx) * CHUNK_SIZE as i32,
                y: i32::from(cy) * CHUNK_SIZE as i32,
                z: TERRAIN_BOTTOM,
            },
            cell_size: TERRAIN_CELL,
            dimensions: [width, width, depth],
        };
        let interpolate = if !ceiling {
            crate::mc2_terrain::interpolate_ground
        } else if self.legacy_ceiling {
            crate::mc2_terrain::interpolate_cave_legacy
        } else {
            crate::mc2_terrain::interpolate_cave
        };
        let mut columns = Vec::with_capacity(usize::from(width) * usize::from(width));
        for y in 0..width {
            for x in 0..width {
                let p = grid.center([x, y, 0]);
                let height = interpolate(plane, p.x as u16, p.y as u16);
                let size = i32::from(TERRAIN_CELL);
                let delta = height - grid.origin.z;
                let count = (delta + if ceiling { size - 1 } else { 0 }).div_euclid(size);
                columns.push(count.clamp(0, i32::from(depth)) as u16);
            }
        }
        let base = if ceiling {
            Base::Ceiling(columns)
        } else {
            Base::Terrain(columns)
        };
        Some(Volume { id, grid, base })
    }
}

/// Keep the authored voxel surface and the source plane at enablement. Source
/// deformation is measured from this immutable pair, never accumulated from
/// rounded previous projections. Carved cells retain their world coordinates.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
struct SourceTerrain {
    initial_plane: Arc<[u8]>,
    // Current source publication is a derived comparison cache. Only the
    // immutable binding determines future deformation from an incoming plane.
    last_plane: Arc<[u8]>,
    initial_volume: Arc<Volume>,
    binding_hash: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Edit {
    pub generation: u64,
    pub revision: u64,
    pub center: Point,
    pub removed: Vec<CellId>,
}

impl VoxelWorld {
    fn validate_snapshot(&self) -> Result<(), &'static str> {
        if Self::hash_base(self.spatial_volumes()) != self.base_hash
            || self.removed.len() > MAX_REMOVED
        {
            return Err("voxel snapshot base or removal count is invalid");
        }
        for volume in self.spatial_volumes() {
            Self::validate_volume(volume)?;
        }
        for cell in self.removed.iter() {
            let volume = self
                .volumes
                .get(&cell.volume)
                .ok_or("voxel snapshot removal has no volume")?;
            if [cell.x, cell.y, cell.z]
                .into_iter()
                .zip(volume.grid.dimensions)
                .any(|(index, limit)| index >= limit)
            {
                return Err("voxel snapshot removal is outside its volume");
            }
        }
        if let Some(source) = &self.source_terrain {
            if source.initial_plane.len() != PLANE_LEN
                || source.last_plane.len() != PLANE_LEN
                || source.initial_volume.id != SpatialVolumeId::Terrain
                || self.chunks.is_some()
            {
                return Err("voxel snapshot source terrain is invalid");
            }
            Self::validate_volume(&source.initial_volume)?;
            if Self::legacy_binding_hash(&source.initial_volume, &source.initial_plane)
                != source.binding_hash
            {
                return Err("voxel snapshot source binding does not match");
            }
        }
        if let Some(chunks) = &self.chunks {
            chunks.validate()?;
        }
        if self.hash_contents() != self.content_hash {
            return Err("voxel snapshot content does not match");
        }
        Ok(())
    }

    fn validate_volume(volume: &Volume) -> Result<(), &'static str> {
        let count = volume.grid.validate()?;
        let column_count =
            usize::from(volume.grid.dimensions[0]) * usize::from(volume.grid.dimensions[1]);
        let valid_columns = |heights: &[u16]| {
            heights.len() == column_count
                && heights.len() <= MAX_COLUMNS
                && heights.iter().all(|h| *h <= volume.grid.dimensions[2])
        };
        let valid_chunk = |x, y| i64::from(x) < CHUNKS_PER_AXIS && i64::from(y) < CHUNKS_PER_AXIS;
        match (&volume.id, &volume.base) {
            (SpatialVolumeId::Terrain, Base::Terrain(heights)) if valid_columns(heights) => Ok(()),
            (SpatialVolumeId::TerrainChunk(x, y), Base::Terrain(heights))
            | (SpatialVolumeId::CeilingChunk(x, y), Base::Ceiling(heights))
                if valid_chunk(*x, *y) && valid_columns(heights) =>
            {
                Ok(())
            }
            (id, Base::Building(bits))
                if id.is_structure()
                    && count <= MAX_CELLS
                    && bits.len() == count.div_ceil(64)
                    && !matches!(id, SpatialVolumeId::Castle { stage, .. } if !(1..=8).contains(stage)) =>
            {
                Ok(())
            }
            _ => Err("voxel volume grid no longer matches its seed"),
        }
    }

    pub fn new(generation: u64, volumes: Vec<Volume>) -> Result<Self, &'static str> {
        let mut by_id = BTreeMap::new();
        for volume in volumes {
            Self::validate_volume(&volume)?;
            if by_id.insert(volume.id, Arc::new(volume)).is_some() {
                return Err("voxel world needs unique volume identities");
            }
        }
        let mut world = Self {
            generation,
            revision: 0,
            cluster_sequence: 0,
            delta_history: Arc::new(VecDeque::new()),
            index: Arc::new(SpatialIndex::build(&by_id, false)),
            volumes: Arc::new(by_id),
            removed: Arc::new(BTreeSet::new()),
            base_hash: 0,
            content_hash: 0,
            source_terrain: None,
            chunks: None,
        };
        world.refresh_geometry();
        Ok(world)
    }

    pub fn chunked(
        generation: u64,
        volumes: Vec<Volume>,
        ground: &[u8],
        ceilings: Option<&[u8]>,
        allow_overhangs: bool,
    ) -> Result<Self, &'static str> {
        Self::with_chunk_source(
            generation,
            volumes,
            ChunkSource {
                ground: Arc::from(ground),
                ceilings: ceilings.map(Arc::from),
                allow_overhangs,
                legacy_ceiling: false,
                stamp_deltas: Arc::default(),
                unstamped_ground: None,
            },
        )
    }

    fn with_chunk_source(
        generation: u64,
        volumes: Vec<Volume>,
        mut chunks: ChunkSource,
    ) -> Result<Self, &'static str> {
        chunks.validate()?;
        chunks.refresh_ground();
        for volume in &volumes {
            let grid = volume.grid;
            if grid.dimensions[..2]
                .iter()
                .any(|&dim| i64::from(dim) * i64::from(grid.cell_size) > MAP_SIZE)
            {
                return Err("toroidal voxel volume exceeds the map period");
            }
        }
        let mut world = Self::new(generation, volumes)?;
        world.chunks = Some(chunks);
        world.refresh_geometry();
        Ok(world)
    }

    fn refresh_geometry(&mut self) {
        self.index = Arc::new(SpatialIndex::build(&self.volumes, self.chunks.is_some()));
        self.base_hash = Self::hash_base(self.spatial_volumes());
        self.content_hash = self.hash_contents();
    }

    fn next_revision(&self) -> Result<u64, &'static str> {
        self.revision
            .checked_add(1)
            .ok_or("voxel revision exhausted")
    }

    // Each entry identifies the translated image of the volume touched by
    // the unwrapped query. Stable ordering also defines contact tie breaks.
    fn candidates(&self, min: [i64; 2], max: [i64; 2]) -> BTreeSet<(SpatialVolumeId, Bucket)> {
        let mut hits = BTreeSet::new();
        let toroidal = self.chunks.is_some();
        let span = [0, 1]
            .map(|axis| max[axis].div_euclid(CHUNK_SIZE) - min[axis].div_euclid(CHUNK_SIZE) + 1);
        if span[0] * span[1] > 4096 && !toroidal {
            hits.extend(self.volumes.keys().copied().map(|id| (id, (0, 0))));
            return hits;
        }
        hits.extend(self.index.wide.iter().copied().map(|id| (id, (0, 0))));
        for (x, y) in bucket_rect(min, max) {
            let key = if toroidal {
                (x.rem_euclid(CHUNKS_PER_AXIS), y.rem_euclid(CHUNKS_PER_AXIS))
            } else {
                (x, y)
            };
            if let Some(bucket) = self.index.buckets.get(&key) {
                hits.extend(bucket.iter().map(|&(id, (ix, iy))| {
                    let shift = if toroidal {
                        (
                            (x.div_euclid(CHUNKS_PER_AXIS) - ix) * MAP_SIZE,
                            (y.div_euclid(CHUNKS_PER_AXIS) - iy) * MAP_SIZE,
                        )
                    } else {
                        (0, 0)
                    };
                    (id, shift)
                }));
            }
        }
        hits
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }
    /// Rebind observation identity after session reset; geometry is unchanged.
    pub fn set_generation(&mut self, generation: u64) {
        self.generation = generation;
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Whether the last committed source plane matches this world's binding.
    /// Worlds with no terrain volume do not consume source-plane updates.
    pub fn source_terrain_matches(&self, plane: &[u8]) -> bool {
        if let Some(source) = &self.chunks {
            return source.ground.as_ref() == plane;
        }
        match &self.source_terrain {
            Some(source) => source.last_plane.as_ref() == plane,
            None => !self.volumes.contains_key(&SpatialVolumeId::Terrain),
        }
    }
    /// Changes when source deformation replaces terrain columns or grid bounds.
    /// Removal-only edits leave this unchanged, allowing the existing observer
    /// to distinguish a refreshed base projection from additional carved cells.
    pub fn base_hash(&self) -> u64 {
        self.base_hash
    }

    pub fn bind_source_terrain(&mut self, plane: &[u8]) -> Result<(), &'static str> {
        if plane.len() != 256 * 256 {
            return Err("voxel source terrain plane has invalid extent");
        }
        if let Some(source) = &self.source_terrain {
            return if source.last_plane.as_ref() == plane {
                Ok(())
            } else {
                Err("voxel source terrain is already bound")
            };
        }
        if let Some(source) = &self.chunks {
            return if source.ground.as_ref() == plane {
                Ok(())
            } else {
                Err("voxel source terrain is already bound")
            };
        }
        if let Some(volume) = self.volumes.get(&SpatialVolumeId::Terrain) {
            let binding_hash = Self::legacy_binding_hash(volume, plane);
            let plane: Arc<[u8]> = Arc::from(plane);
            self.source_terrain = Some(SourceTerrain {
                initial_plane: plane.clone(),
                last_plane: plane,
                initial_volume: Arc::clone(volume),
                binding_hash,
            });
            self.content_hash = self.hash_contents();
        }
        Ok(())
    }

    /// Commit source height changes before later collision/movement consumers.
    /// The source uses its own exact triangular interpolation; the composed
    /// surface retains the voxel grid's existing cell quantization. Expanding
    /// the terrain grid preserves removed cells at their original world poses
    /// and never changes Building volumes or their sparse edits.
    pub fn sync_source_terrain(&mut self, plane: &[u8]) -> Result<bool, &'static str> {
        if plane.len() != 256 * 256 {
            return Err("voxel source terrain plane has invalid extent");
        }
        if let Some(chunks) = &self.chunks {
            if chunks.ground.as_ref() == plane {
                return Ok(false);
            }
            return self.sync_chunks(ChunkSource {
                ground: Arc::from(plane),
                ..chunks.clone()
            });
        }
        let Some(current) = self.volumes.get(&SpatialVolumeId::Terrain) else {
            return Ok(false);
        };
        let source = self
            .source_terrain
            .as_ref()
            .ok_or("voxel source terrain is not bound")?;
        if source.last_plane.as_ref() == plane {
            return Ok(false);
        }
        let initial = &source.initial_volume;
        let original = initial
            .terrain_columns()
            .ok_or("voxel source volume is not terrain")?;
        let size = i64::from(initial.grid.cell_size);
        let width = usize::from(initial.grid.dimensions[0]);
        let mut tops = Vec::with_capacity(original.len());
        for (index, &count) in original.iter().enumerate() {
            let x = (i64::from(initial.grid.origin.x) + (index % width) as i64 * size + size / 2)
                as u16;
            let y = (i64::from(initial.grid.origin.y) + (index / width) as i64 * size + size / 2)
                as u16;
            let delta = crate::mc2_terrain::interpolate_ground(plane, x, y)
                - crate::mc2_terrain::interpolate_ground(&source.initial_plane, x, y);
            tops.push(
                i64::from(initial.grid.origin.z) + i64::from(count) * size + i64::from(delta),
            );
        }
        let minimum = *tops.iter().min().ok_or("voxel source terrain is empty")?;
        let maximum = *tops.iter().max().ok_or("voxel source terrain is empty")?;
        let old_grid = current.grid;
        let downward = (minimum - i64::from(old_grid.origin.z))
            .div_euclid(size)
            .min(0);
        let origin_z = i64::from(old_grid.origin.z) + downward * size;
        let end_z =
            (i64::from(old_grid.origin.z) + i64::from(old_grid.dimensions[2]) * size).max(maximum);
        let depth = u16::try_from((end_z - origin_z + size - 1) / size)
            .map_err(|_| "source deformation exceeds voxel vertical extent")?;
        let grid = Grid {
            origin: Point {
                z: i32::try_from(origin_z)
                    .map_err(|_| "source deformation exceeds voxel coordinate bounds")?,
                ..old_grid.origin
            },
            dimensions: [old_grid.dimensions[0], old_grid.dimensions[1], depth],
            ..old_grid
        };
        let columns = tops
            .into_iter()
            .map(|height| {
                u16::try_from((height - origin_z).div_euclid(size))
                    .map_err(|_| "source deformation exceeds voxel column extent")
            })
            .collect::<Result<Vec<_>, _>>()?;
        let replacement = Volume::terrain(grid, columns)?;
        if replacement == **current {
            self.source_terrain.as_mut().unwrap().last_plane = Arc::from(plane);
            return Ok(false);
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or("voxel revision exhausted")?;
        let mut removed = BTreeSet::new();
        for &cell in self.removed.iter() {
            let mapped = if cell.volume == SpatialVolumeId::Terrain {
                let z = i64::from(cell.z) - downward;
                CellId {
                    z: u16::try_from(z)
                        .map_err(|_| "source deformation exceeds removed-cell extent")?,
                    ..cell
                }
            } else {
                cell
            };
            removed.insert(mapped);
        }
        Arc::make_mut(&mut self.volumes).insert(SpatialVolumeId::Terrain, Arc::new(replacement));
        self.removed = Arc::new(removed);
        self.source_terrain.as_mut().unwrap().last_plane = Arc::from(plane);
        self.revision = revision;
        self.refresh_geometry();
        Ok(true)
    }
    fn sync_chunks(&mut self, chunks: ChunkSource) -> Result<bool, &'static str> {
        let mut chunks = chunks;
        let previous = self
            .chunks
            .as_ref()
            .expect("chunk synchronization requires a source binding");
        if !Arc::ptr_eq(&previous.ground, &chunks.ground) {
            chunks.refresh_ground();
        }
        let ground = chunks.ground_plane();
        let replacements: Vec<_> = self
            .spatial_volumes()
            .filter_map(|volume| {
                chunks
                    .volume(volume.id, &ground)
                    .filter(|updated| updated != volume)
            })
            .collect();
        let changed = !replacements.is_empty();
        if changed {
            let revision = self.next_revision()?;
            Arc::make_mut(&mut self.volumes)
                .extend(replacements.into_iter().map(|v| (v.id, Arc::new(v))));
            self.revision = revision;
            self.base_hash = Self::hash_base(self.spatial_volumes());
        }
        self.chunks = Some(chunks);
        self.content_hash = self.hash_contents();
        Ok(changed)
    }

    pub fn sync_source_ceiling(&mut self, plane: &[u8]) -> Result<bool, &'static str> {
        if plane.len() != PLANE_LEN {
            return Err("voxel source ceiling plane has invalid extent");
        }
        let Some(source) = &self.chunks else {
            return Ok(false);
        };
        let Some(previous) = &source.ceilings else {
            return Ok(false);
        };
        if previous.as_ref() == plane {
            return Ok(false);
        }
        self.sync_chunks(ChunkSource {
            ceilings: Some(Arc::from(plane)),
            ..source.clone()
        })
    }

    /// Publish one live castle stage, transferring edits to coincident cells
    /// when the live footprint changes. An identical publication is inert.
    pub fn upsert_castle(&mut self, volume: Volume) -> Result<bool, &'static str> {
        let SpatialVolumeId::Castle { slot, .. } = volume.id else {
            return Err("expected a Castle voxel volume");
        };
        Self::validate_volume(&volume)?;
        if self.volume(volume.id) == Some(&volume) {
            return Ok(false);
        }
        let revision = self.next_revision()?;
        let previous: BTreeSet<_> = self
            .volumes
            .keys()
            .copied()
            .filter(|id| matches!(id, SpatialVolumeId::Castle { slot: old, .. } if *old == slot))
            .collect();
        let mut removed = Arc::clone(&self.removed);
        if !previous.is_empty() {
            let edited = Arc::make_mut(&mut removed);
            edited.retain(|cell| !previous.contains(&cell.volume));
            for cell in self
                .removed
                .iter()
                .filter(|cell| previous.contains(&cell.volume))
            {
                let old_grid = self.volumes[&cell.volume].grid;
                let at = old_grid.center([cell.x, cell.y, cell.z]);
                if let Some(index) = volume.grid.index(at) {
                    if volume.grid.center(index) == at {
                        edited.insert(volume.cell(index));
                    }
                }
            }
        }
        let volumes = Arc::make_mut(&mut self.volumes);
        for id in previous {
            volumes.remove(&id);
        }
        volumes.insert(volume.id, Arc::new(volume));
        self.removed = removed;
        self.revision = revision;
        self.refresh_geometry();
        Ok(true)
    }

    /// Returns a contiguous retained change range. A caller with an expired
    /// cursor must request the full snapshot (also required after a rebase).
    pub fn delta_since(&self, revision: u64) -> Result<VoxelDelta, &'static str> {
        if revision > self.revision {
            return Err("voxel delta cursor is ahead of world");
        }
        let mut delta = VoxelDelta {
            from_revision: revision,
            to_revision: self.revision,
            added_volumes: Vec::new(),
            removed_cells: Vec::new(),
            detached_clusters: Vec::new(),
        };
        let mut expected = revision;
        for entry in self
            .delta_history
            .iter()
            .filter(|entry| entry.revision > revision)
        {
            if expected.checked_add(1) != Some(entry.revision) {
                return Err("voxel delta cursor expired");
            }
            expected = entry.revision;
            delta
                .added_volumes
                .extend(entry.added_volumes.iter().cloned());
            delta
                .removed_cells
                .extend(entry.removed_cells.iter().copied());
            delta
                .detached_clusters
                .extend(entry.detached_clusters.iter().cloned());
        }
        if expected != self.revision {
            return Err("voxel delta cursor expired");
        }
        Ok(delta)
    }

    fn record_delta(&mut self, entry: DeltaEntry) {
        let history = Arc::make_mut(&mut self.delta_history);
        if history
            .back()
            .is_some_and(|last| last.revision.checked_add(1) != Some(entry.revision))
        {
            history.clear();
        }
        history.push_back(entry);
        while history.len() > 64 {
            history.pop_front();
        }
    }

    /// Analyze occupied components after an impact. Foundation cells are the
    /// original solid cells in the bottom Z layer; support uses X/Y.
    fn collapse(
        &self,
        volume: &Volume,
        newly_removed: &mut BTreeSet<CellId>,
        revision: u64,
        sequence: &mut u64,
    ) -> Result<Vec<DetachedCluster>, &'static str> {
        let grid = volume.grid;
        let [width, depth, height] = grid.dimensions;
        let mut present = BTreeSet::new();
        for z in 0..height {
            for y in 0..depth {
                for x in 0..width {
                    let pos = [x, y, z];
                    let cell = volume.cell(pos);
                    if volume.solid(pos)
                        && !self.removed.contains(&cell)
                        && !newly_removed.contains(&cell)
                    {
                        present.insert(cell);
                    }
                }
            }
        }
        let mut components = Vec::new();
        while let Some(seed) = present.pop_first() {
            let mut queue = VecDeque::from([seed]);
            let mut cells = Vec::new();
            while let Some(cell) = queue.pop_front() {
                cells.push(cell);
                for (axis, step) in [(0, -1_i32), (0, 1), (1, -1), (1, 1), (2, -1), (2, 1)] {
                    let mut p = [i32::from(cell.x), i32::from(cell.y), i32::from(cell.z)];
                    p[axis] += step;
                    if (0..3).any(|i| p[i] < 0 || p[i] >= i32::from(grid.dimensions[i])) {
                        continue;
                    }
                    let neighbor = volume.cell([p[0] as u16, p[1] as u16, p[2] as u16]);
                    if present.remove(&neighbor) {
                        queue.push_back(neighbor);
                    }
                }
            }
            cells.sort_unstable();
            components.push(cells);
        }
        let any_grounded = components
            .iter()
            .any(|cells| cells.iter().any(|c| c.z == 0));
        let mut unstable = Vec::new();
        for cells in components {
            let foundations: Vec<_> = cells.iter().filter(|c| c.z == 0).collect();
            let decision = if foundations.is_empty() {
                if any_grounded {
                    Some(CollapseDecision::ShedDetached)
                } else {
                    Some(CollapseDecision::Collapse)
                }
            } else {
                let n = cells.len() as u128;
                let outside = [0, 1].into_iter().any(|axis| {
                    let coord = |c: &CellId| if axis == 0 { c.x } else { c.y };
                    let sum: u128 = cells.iter().map(|c| u128::from(coord(c))).sum();
                    let min = foundations.iter().map(|c| coord(c)).min().unwrap();
                    let max = foundations.iter().map(|c| coord(c)).max().unwrap();
                    sum < u128::from(min) * n || sum > u128::from(max) * n
                });
                outside.then_some(CollapseDecision::Topple)
            };
            if let Some(decision) = decision {
                unstable.push((decision, cells));
            }
        }
        // Coalesce excess fragments into the final debris handoff, retaining
        // every cell while bounding the number of emitted clusters.
        if unstable.len() > sim_voxel::voxel_collapse::MAX_MAJOR_CLUSTERS {
            let tail = unstable.split_off(sim_voxel::voxel_collapse::MAX_MAJOR_CLUSTERS - 1);
            let decision = tail[0].0;
            let mut cells: Vec<_> = tail.into_iter().flat_map(|(_, cells)| cells).collect();
            cells.sort_unstable();
            unstable.push((decision, cells));
        }
        let size_um = u128::from(grid.cell_size) * 15_625;
        // Uniform 1000 kg/m³ material, rounded to whole micro-kilograms.
        let mass = (size_um.pow(3) + 500_000_000) / 1_000_000_000;
        let mut events = Vec::new();
        for (decision, cells) in unstable {
            let positions: Vec<[i64; 3]> = cells
                .iter()
                .map(|c| {
                    let p = grid.center([c.x, c.y, c.z]);
                    [
                        i64::from(p.x) * 15_625,
                        i64::from(p.y) * 15_625,
                        i64::from(p.z) * 15_625,
                    ]
                })
                .collect();
            let n = positions.len() as i128;
            let com_um = [0, 1, 2].map(|axis| {
                let sum: i128 = positions.iter().map(|p| i128::from(p[axis])).sum();
                ((sum + if sum < 0 { -n / 2 } else { n / 2 }) / n) as i64
            });
            let mut inertia_diag = [0_u128; 3];
            for p in &positions {
                let d =
                    [0, 1, 2].map(|i| (i128::from(p[i]) - i128::from(com_um[i])).unsigned_abs());
                for i in 0..3 {
                    let square = d[(i + 1) % 3]
                        .checked_mul(d[(i + 1) % 3])
                        .and_then(|a| {
                            d[(i + 2) % 3]
                                .checked_mul(d[(i + 2) % 3])
                                .and_then(|b| a.checked_add(b))
                        })
                        .and_then(|a| a.checked_mul(mass))
                        .ok_or("voxel inertia overflow")?;
                    inertia_diag[i] = inertia_diag[i]
                        .checked_add(square)
                        .ok_or("voxel inertia overflow")?;
                }
            }
            *sequence = sequence
                .checked_add(1)
                .ok_or("voxel cluster sequence exhausted")?;
            newly_removed.extend(cells.iter().copied());
            events.push(DetachedCluster {
                sequence: *sequence,
                revision,
                volume: volume.id,
                decision,
                mass_microkg: mass
                    .checked_mul(cells.len() as u128)
                    .ok_or("voxel mass overflow")?,
                com_um,
                inertia_diag,
                cells,
            });
        }
        Ok(events)
    }

    pub fn removed_cells(&self) -> impl Iterator<Item = PublishedCell> + '_ {
        self.carved_cells().map(|cell| PublishedCell {
            volume: cell.volume.wire_id(),
            x: cell.x,
            y: cell.y,
            z: cell.z,
        })
    }

    pub fn carved_cells(&self) -> impl Iterator<Item = CellId> + '_ {
        self.removed.iter().copied()
    }
    pub fn removed_count(&self) -> usize {
        self.removed.len()
    }
    pub fn volumes(&self) -> VolumeView<'_> {
        VolumeView(&self.volumes)
    }

    pub fn spatial_volumes(&self) -> impl Iterator<Item = &Volume> + '_ {
        self.volumes.values().map(Arc::as_ref)
    }

    pub fn volume(&self, id: SpatialVolumeId) -> Option<&Volume> {
        self.volumes.get(&id).map(Arc::as_ref)
    }

    pub fn occupied(&self, point: Point) -> Option<CellId> {
        let xy = [i64::from(point.x), i64::from(point.y)];
        self.candidates(xy, xy)
            .into_iter()
            .find_map(|(id, (dx, dy))| {
                let volume = self.volume(id)?;
                let index = volume.grid.index(Point {
                    x: i32::try_from(xy[0] - dx).ok()?,
                    y: i32::try_from(xy[1] - dy).ok()?,
                    ..point
                })?;
                let cell = volume.cell(index);
                (volume.solid(index) && !self.removed.contains(&cell)).then_some(cell)
            })
    }

    /// Highest remaining terrain surface in a voxel column. An untouched
    /// chunk uses the exact source surface without allocating any voxels.
    pub fn terrain_height(&self, x: i32, y: i32) -> Option<i32> {
        let (volume, x, y) = if let Some(source) = &self.chunks {
            let x = x as u16;
            let y = y as u16;
            let id = SpatialVolumeId::TerrainChunk((x >> 12) as u8, (y >> 12) as u8);
            let Some(volume) = self.volume(id) else {
                let ground = source.ground_plane();
                return Some(crate::mc2_terrain::interpolate_ground(&ground, x, y));
            };
            (volume, i32::from(x), i32::from(y))
        } else {
            (self.volume(SpatialVolumeId::Terrain)?, x, y)
        };
        let grid = volume.grid;
        let probe = Point {
            x,
            y,
            z: grid.origin.z,
        };
        let [cx, cy, _] = grid.index(probe)?;
        let Base::Terrain(heights) = &volume.base else {
            return None;
        };
        let count = heights[usize::from(cy) * usize::from(grid.dimensions[0]) + usize::from(cx)];
        for cz in (0..count).rev() {
            if !self.removed.contains(&volume.cell([cx, cy, cz])) {
                return Some(
                    (i64::from(grid.origin.z) + (i64::from(cz) + 1) * i64::from(grid.cell_size))
                        as i32,
                );
            }
        }
        Some(grid.origin.z)
    }

    /// Lowest surviving ceiling cell in this column, or the untouched
    /// source ceiling where no voxel chunk has been allocated.
    pub fn ceiling_height(&self, x: i32, y: i32) -> Option<i32> {
        let source = self.chunks.as_ref()?;
        let plane = source.ceilings.as_deref()?;
        let x = x as u16;
        let y = y as u16;
        let id = SpatialVolumeId::CeilingChunk((x >> 12) as u8, (y >> 12) as u8);
        let Some(volume) = self.volume(id) else {
            let interpolate = if source.legacy_ceiling {
                crate::mc2_terrain::interpolate_cave_legacy
            } else {
                crate::mc2_terrain::interpolate_cave
            };
            return Some(interpolate(plane, x, y));
        };
        let grid = volume.grid;
        let [cx, cy, _] = grid.index(Point {
            x: i32::from(x),
            y: i32::from(y),
            z: grid.origin.z,
        })?;
        let bottom = volume.terrain_columns()?
            [usize::from(cy) * usize::from(grid.dimensions[0]) + usize::from(cx)];
        (bottom..grid.dimensions[2])
            .find(|&cz| !self.removed.contains(&volume.cell([cx, cy, cz])))
            .map(|cz| grid.origin.z + i32::from(cz) * i32::from(grid.cell_size))
    }

    /// Removes initially solid cell centers inside a sphere. The change is
    /// atomic if its bounded sparse representation would exceed the limit.
    pub fn remove_sphere(&mut self, center: Point, radius: i32) -> Result<Edit, &'static str> {
        if !(1..=MAX_RADIUS).contains(&radius) {
            return Err("voxel radius outside allowed range");
        }
        let mut removed = BTreeSet::new();
        let r = i64::from(radius);
        let min = [i64::from(center.x) - r, i64::from(center.y) - r];
        let max = [i64::from(center.x) + r, i64::from(center.y) + r];
        let mut candidates = self.candidates(min, max);
        if let Some(source) = &self.chunks {
            for (x, y) in bucket_rect(min, max) {
                let cx = x.rem_euclid(CHUNKS_PER_AXIS) as u8;
                let cy = y.rem_euclid(CHUNKS_PER_AXIS) as u8;
                let shift = (
                    x.div_euclid(CHUNKS_PER_AXIS) * MAP_SIZE,
                    y.div_euclid(CHUNKS_PER_AXIS) * MAP_SIZE,
                );
                candidates.insert((SpatialVolumeId::TerrainChunk(cx, cy), shift));
                if source.ceilings.is_some() {
                    candidates.insert((SpatialVolumeId::CeilingChunk(cx, cy), shift));
                }
            }
        }
        let mut allocated = Volumes::new();
        for (id, shift) in candidates {
            let new_volume;
            let volume = if let Some(existing) = self
                .volume(id)
                .or_else(|| allocated.get(&id).map(Arc::as_ref))
            {
                new_volume = None;
                existing
            } else {
                let Some(source) = &self.chunks else { continue };
                new_volume = source.volume(id, source.ground_plane());
                let Some(volume) = new_volume.as_ref() else {
                    continue;
                };
                volume
            };
            let prior = removed.len();
            self.collect_sphere(volume, shift, center, radius, &mut removed)?;
            if removed.len() != prior {
                if let Some(volume) = new_volume {
                    allocated.insert(id, Arc::new(volume));
                }
            }
        }
        if !removed.is_empty() {
            let revision = self.next_revision()?;
            let affected: BTreeSet<_> = removed
                .iter()
                .map(|c| c.volume)
                .filter(|id| {
                    matches!(
                        id,
                        SpatialVolumeId::Building(_) | SpatialVolumeId::Castle { .. }
                    )
                })
                .collect();
            let mut sequence = self.cluster_sequence;
            let mut detached_clusters = Vec::new();
            for id in affected {
                detached_clusters.extend(self.collapse(
                    self.volume(id).unwrap(),
                    &mut removed,
                    revision,
                    &mut sequence,
                )?);
            }
            if removed.len() > MAX_REMOVED - self.removed.len() {
                return Err("voxel removal limit exceeded");
            }
            let added_volumes = allocated.values().map(|v| v.as_ref().clone()).collect();
            let removed_cells = removed.iter().copied().collect();
            self.revision = revision;
            self.cluster_sequence = sequence;
            Arc::make_mut(&mut self.removed).extend(removed.iter().copied());
            if allocated.is_empty() {
                self.content_hash = self.hash_contents();
            } else {
                Arc::make_mut(&mut self.volumes).extend(allocated);
                self.refresh_geometry();
            }
            self.record_delta(DeltaEntry {
                revision,
                added_volumes,
                removed_cells,
                detached_clusters,
            });
        }
        Ok(Edit {
            generation: self.generation,
            revision: self.revision,
            center,
            removed: removed.into_iter().collect(),
        })
    }

    fn collect_sphere(
        &self,
        volume: &Volume,
        (dx, dy): Bucket,
        center: Point,
        radius: i32,
        removed: &mut BTreeSet<CellId>,
    ) -> Result<(), &'static str> {
        let grid = volume.grid;
        let size = i64::from(grid.cell_size);
        let radius = i64::from(radius);
        let center = [
            i64::from(center.x) - dx,
            i64::from(center.y) - dy,
            i64::from(center.z),
        ];
        let origin = [
            i64::from(grid.origin.x),
            i64::from(grid.origin.y),
            i64::from(grid.origin.z),
        ];
        let lo = [0, 1, 2].map(|i| (center[i] - radius - origin[i]).div_euclid(size).max(0));
        let hi = [0, 1, 2].map(|i| {
            (center[i] + radius - origin[i])
                .div_euclid(size)
                .min(i64::from(grid.dimensions[i]) - 1)
        });
        if (0..3).any(|i| lo[i] > hi[i]) {
            return Ok(());
        }
        let surface_only = volume.id.is_floor()
            && !self
                .chunks
                .as_ref()
                .is_some_and(|source| source.allow_overhangs);
        let insert = |removed: &mut BTreeSet<CellId>, cell| {
            if !self.removed.contains(&cell) {
                removed.insert(cell);
                if removed.len() > MAX_REMOVED - self.removed.len() {
                    return Err("voxel removal limit exceeded");
                }
            }
            Ok(())
        };
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                for z in lo[2]..=hi[2] {
                    let index = [x as u16, y as u16, z as u16];
                    if !volume.solid(index) {
                        continue;
                    }
                    let point = grid.center(index);
                    let dist = [point.x, point.y, point.z]
                        .into_iter()
                        .zip(center)
                        .map(|(p, c)| (i64::from(p) - c).pow(2))
                        .sum::<i64>();
                    if dist > radius * radius {
                        continue;
                    }
                    let cell = volume.cell(index);
                    if self.removed.contains(&cell) {
                        continue;
                    }
                    insert(removed, cell)?;
                    if surface_only {
                        let top = volume.terrain_columns().unwrap()
                            [y as usize * usize::from(grid.dimensions[0]) + x as usize];
                        for cut in index[2] + 1..top {
                            insert(removed, volume.cell([index[0], index[1], cut]))?;
                        }
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    fn segment_candidates(
        &self,
        start: [i64; 3],
        end: [i64; 3],
        padding: i64,
    ) -> Result<BTreeSet<(SpatialVolumeId, Bucket)>, &'static str> {
        let min = [0, 1].map(|i| start[i].min(end[i]) - padding);
        let max = [0, 1].map(|i| start[i].max(end[i]) + padding);
        if self.chunks.is_some() && (0..2).any(|i| max[i] - min[i] > MAP_SIZE) {
            return Err("voxel movement segment exceeds map period");
        }
        Ok(self.candidates(min, max))
    }

    /// First occupied grid cell on a movement segment. Boundary crossings are
    /// compared as integer fractions so thin corner crossings are not skipped.
    pub fn segment_contact(
        &self,
        from: Point,
        to: Point,
    ) -> Result<Option<(Point, CellId)>, &'static str> {
        let start = [i64::from(from.x), i64::from(from.y), i64::from(from.z)];
        let delta = [
            i64::from(to.x) - start[0],
            i64::from(to.y) - start[1],
            i64::from(to.z) - start[2],
        ];
        let mut first: Option<(i64, i64, CellId)> = None;
        let end = [i64::from(to.x), i64::from(to.y), i64::from(to.z)];
        for (id, (dx, dy)) in self.segment_candidates(start, end, 0)? {
            let volume = &self.volumes[&id];
            let grid = volume.grid;
            let size = i64::from(grid.cell_size);
            let origin = [
                i64::from(grid.origin.x) + dx,
                i64::from(grid.origin.y) + dy,
                i64::from(grid.origin.z),
            ];
            if start[2].min(end[2]) >= origin[2] + size * i64::from(grid.dimensions[2])
                || start[2].max(end[2]) < origin[2]
            {
                continue;
            }
            let mut index = [0_i64; 3];
            let mut distance = [0_i64; 3];
            for axis in 0..3 {
                index[axis] = (start[axis] - origin[axis]).div_euclid(size);
                let lower = origin[axis] + index[axis] * size;
                distance[axis] = if delta[axis] > 0 {
                    lower + size - start[axis]
                } else {
                    start[axis] - lower
                };
            }
            let mut at = (0_i64, 1_i64);
            let mut steps = 0;
            loop {
                if (0..3)
                    .all(|axis| index[axis] >= 0 && index[axis] < i64::from(grid.dimensions[axis]))
                {
                    let p = [index[0] as u16, index[1] as u16, index[2] as u16];
                    let cell = volume.cell(p);
                    if volume.solid(p) && !self.removed.contains(&cell) {
                        if first.is_none_or(|(n, d, _)| {
                            i128::from(at.0) * i128::from(d) < i128::from(n) * i128::from(at.1)
                        }) {
                            first = Some((at.0, at.1, cell));
                        }
                        break;
                    }
                }
                let mut next: Option<(i64, i64)> = None;
                for axis in 0..3 {
                    if delta[axis] == 0 {
                        continue;
                    }
                    let candidate = (distance[axis], delta[axis].abs());
                    if next.is_none_or(|(n, d)| {
                        i128::from(candidate.0) * i128::from(d)
                            < i128::from(n) * i128::from(candidate.1)
                    }) {
                        next = Some(candidate);
                    }
                }
                let Some(next) = next else {
                    break;
                };
                if next.0 > next.1 {
                    break;
                }
                steps += 1;
                if steps > MAX_SEGMENT_STEPS {
                    return Err("voxel movement segment exceeds limit");
                }
                for axis in 0..3 {
                    if delta[axis] != 0
                        && i128::from(distance[axis]) * i128::from(next.1)
                            == i128::from(next.0) * i128::from(delta[axis].abs())
                    {
                        index[axis] += delta[axis].signum();
                        distance[axis] += size;
                    }
                }
                at = next;
            }
        }
        Ok(first.map(|(n, d, cell)| {
            let at = |axis: usize| {
                (i128::from(start[axis]) + i128::from(delta[axis]) * i128::from(n) / i128::from(d))
                    as i32
            };
            (
                Point {
                    x: at(0),
                    y: at(1),
                    z: at(2),
                },
                cell,
            )
        }))
    }

    /// Sweep the source projectile's horizontal and vertical half extents
    /// against solid building cells. Terrain retains its source material path.
    pub fn building_sweep_contact(
        &self,
        from: Point,
        to: Point,
        half_width: i32,
        half_height: i32,
    ) -> Result<Option<(Point, CellId)>, &'static str> {
        if !(0..=1024).contains(&half_width) || !(0..=1024).contains(&half_height) {
            return Err("voxel projectile extents outside limit");
        }
        let start = [i64::from(from.x), i64::from(from.y), i64::from(from.z)];
        let end = [i64::from(to.x), i64::from(to.y), i64::from(to.z)];
        let delta = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
        let extent = [
            i64::from(half_width),
            i64::from(half_width),
            i64::from(half_height),
        ];
        let mut first: Option<(i64, i64, CellId)> = None;
        for (id, (dx, dy)) in self.segment_candidates(start, end, extent[0])? {
            if !id.is_structure() {
                continue;
            }
            let volume = &self.volumes[&id];
            let grid = volume.grid;
            let origin = [
                i64::from(grid.origin.x) + dx,
                i64::from(grid.origin.y) + dy,
                i64::from(grid.origin.z),
            ];
            let size = i64::from(grid.cell_size);
            let mut lo = [0_i64; 3];
            let mut hi = [0_i64; 3];
            for axis in 0..3 {
                let grid_end = origin[axis] + i64::from(grid.dimensions[axis]) * size;
                let segment_lo = start[axis].min(end[axis]) - extent[axis];
                let segment_hi = start[axis].max(end[axis]) + extent[axis];
                if segment_hi < origin[axis] || segment_lo > grid_end {
                    lo[axis] = 1;
                    hi[axis] = 0;
                    continue;
                }
                lo[axis] = (segment_lo - origin[axis])
                    .div_euclid(size)
                    .saturating_sub(1)
                    .max(0);
                hi[axis] = (segment_hi - origin[axis])
                    .div_euclid(size)
                    .min(i64::from(grid.dimensions[axis]) - 1);
            }
            if (0..3).any(|axis| lo[axis] > hi[axis]) {
                continue;
            }
            let candidates = (hi[0] - lo[0] + 1) * (hi[1] - lo[1] + 1) * (hi[2] - lo[2] + 1);
            if candidates > MAX_CELLS as i64 {
                return Err("voxel sweep exceeds candidate limit");
            }
            for z in lo[2]..=hi[2] {
                for y in lo[1]..=hi[1] {
                    for x in lo[0]..=hi[0] {
                        let index = [x as u16, y as u16, z as u16];
                        let cell = volume.cell(index);
                        if !volume.solid(index) || self.removed.contains(&cell) {
                            continue;
                        }
                        let mut entry = (0_i64, 1_i64);
                        let mut exit = (1_i64, 1_i64);
                        let mut hit = true;
                        for axis in 0..3 {
                            let c = [x, y, z][axis];
                            let low = origin[axis] + c * size - extent[axis];
                            let high = origin[axis] + (c + 1) * size + extent[axis];
                            if delta[axis] == 0 {
                                if start[axis] < low || start[axis] > high {
                                    hit = false;
                                    break;
                                }
                                continue;
                            }
                            let (enter, leave, den) = if delta[axis] > 0 {
                                (low - start[axis], high - start[axis], delta[axis])
                            } else {
                                (start[axis] - high, start[axis] - low, -delta[axis])
                            };
                            if i128::from(enter) * i128::from(entry.1)
                                > i128::from(entry.0) * i128::from(den)
                            {
                                entry = (enter, den);
                            }
                            if i128::from(leave) * i128::from(exit.1)
                                < i128::from(exit.0) * i128::from(den)
                            {
                                exit = (leave, den);
                            }
                            if i128::from(entry.0) * i128::from(exit.1)
                                > i128::from(exit.0) * i128::from(entry.1)
                            {
                                hit = false;
                                break;
                            }
                        }
                        if hit
                            && first.is_none_or(|(n, d, _)| {
                                i128::from(entry.0) * i128::from(d)
                                    < i128::from(n) * i128::from(entry.1)
                            })
                        {
                            first = Some((entry.0, entry.1, cell));
                        }
                    }
                }
            }
        }
        Ok(first.map(|(n, d, cell)| {
            let at = |axis: usize| {
                (i128::from(start[axis]) + i128::from(delta[axis]) * i128::from(n) / i128::from(d))
                    as i32
            };
            (
                Point {
                    x: at(0),
                    y: at(1),
                    z: at(2),
                },
                cell,
            )
        }))
    }

    /// Stable receipt for replay verification, independent of insertion order.
    pub fn deterministic_hash(&self) -> u64 {
        self.content_hash
    }

    fn hash_base<'a>(volumes: impl IntoIterator<Item = &'a Volume>) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut feed = |bytes: &[u8]| {
            for b in bytes {
                hash ^= u64::from(*b);
                hash = hash.wrapping_mul(0x100_0000_01b3);
            }
        };
        feed(b"magiccarpet-voxel-edits-v1\0");
        for volume in volumes {
            volume.id.feed(&mut feed);
            for coordinate in [
                volume.grid.origin.x,
                volume.grid.origin.y,
                volume.grid.origin.z,
            ] {
                feed(&coordinate.to_le_bytes());
            }
            feed(&volume.grid.cell_size.to_le_bytes());
            for dimension in volume.grid.dimensions {
                feed(&dimension.to_le_bytes());
            }
            match &volume.base {
                Base::Terrain(columns) | Base::Ceiling(columns) => {
                    for height in columns {
                        feed(&height.to_le_bytes());
                    }
                }
                Base::Building(bits) => {
                    for word in bits {
                        feed(&word.to_le_bytes());
                    }
                }
            }
        }
        hash
    }

    fn legacy_binding_hash(volume: &Volume, plane: &[u8]) -> u64 {
        let mut hash = Self::hash_base([volume]);
        for byte in b"magiccarpet-voxel-source-binding-v1\0".iter().chain(plane) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
        hash
    }

    fn hash_contents(&self) -> u64 {
        let mut hash = self.base_hash;
        let mut feed = |bytes: &[u8]| {
            for b in bytes {
                hash ^= u64::from(*b);
                hash = hash.wrapping_mul(0x100_0000_01b3);
            }
        };
        if let Some(source) = &self.source_terrain {
            feed(b"magiccarpet-voxel-source-binding-v1\0");
            feed(&source.binding_hash.to_le_bytes());
        }
        if let Some(source) = &self.chunks {
            feed(b"magiccarpet-voxel-chunk-source-v1\0");
            feed(&[
                u8::from(source.allow_overhangs),
                u8::from(source.legacy_ceiling),
                u8::from(source.ceilings.is_some()),
            ]);
            feed(&source.ground);
            if let Some(ceilings) = &source.ceilings {
                feed(ceilings);
            }
            for (&index, &delta) in source.stamp_deltas.iter() {
                feed(&(index as u32).to_le_bytes());
                feed(&[delta]);
            }
        }
        for cell in self.removed.iter() {
            cell.volume.feed(&mut feed);
            feed(&cell.x.to_le_bytes());
            feed(&cell.y.to_le_bytes());
            feed(&cell.z.to_le_bytes());
        }
        hash
    }
}

/// A source house and its validated BUILD footprint. Positions and footprint
/// coordinates use the native MC2 map convention, not presentation axes.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HouseSeed {
    pub slot: u16,
    pub build_index: u8,
    pub x: u16,
    pub y: u16,
    pub width: u8,
    pub height: u8,
    pub cells: Vec<[u8; 2]>,
}

/// A live BUILD stamp with its source anchor and footprint.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructureSeed {
    pub id: SpatialVolumeId,
    pub anchor: Point,
    pub footprint: crate::spells::castle::source::CastleBuildFootprint,
}

impl StructureSeed {
    fn tile_origin(&self) -> (i32, i32) {
        let x = ((self.anchor.x + 128) >> 8) - i32::from(self.footprint.width / 2);
        let y = ((self.anchor.y + 128) >> 8) - i32::from(self.footprint.height / 2);
        (x, y)
    }

    pub fn build_volume(&self) -> Result<Option<Volume>, &'static str> {
        if u16::try_from(self.anchor.x).is_err()
            || u16::try_from(self.anchor.y).is_err()
            || i16::try_from(self.anchor.z).is_err()
        {
            return Err("voxel BUILD anchor is outside native coordinate bounds");
        }
        let (sx, sy) = self.tile_origin();
        let width = i32::from(self.footprint.width);
        let depth = i32::from(self.footprint.height);
        let row = self.footprint.cells();
        let at = |x: i32, y: i32| -> [u8; 2] {
            if (0..width).contains(&x) && (0..depth).contains(&y) {
                row[(y * width + x) as usize]
            } else {
                [255, 255]
            }
        };
        let structural = |tile: [u8; 2]| (16..255).contains(&tile[0]);
        let rise = |tile: [u8; 2]| {
            if tile[1] == 255 {
                0
            } else {
                i32::from(tile[1]) * 32
            }
        };
        let tiles = (0..depth).flat_map(|y| (0..width).map(move |x| (x, y)));
        let mut lo = [width, depth];
        let mut hi = [0, 0];
        let mut height = 0;
        for (x, y) in tiles.filter(|&(x, y)| structural(at(x, y))) {
            let ceiling = [(0, 0), (1, 0), (0, 1), (1, 1)]
                .map(|(dx, dy)| rise(at(x + dx, y + dy)))
                .into_iter()
                .max()
                .unwrap_or(0);
            if ceiling > 0 {
                lo[0] = lo[0].min(x);
                lo[1] = lo[1].min(y);
                hi[0] = hi[0].max(x + 1);
                hi[1] = hi[1].max(y + 1);
                height = height.max(ceiling);
            }
        }
        if height == 0 {
            return Ok(None);
        }
        let origin = Point {
            x: (sx + lo[0]) * 256,
            y: (sy + lo[1]) * 256,
            z: self.anchor.z,
        };
        let mut cell_size = 16;
        let grid = loop {
            let grid = Grid {
                origin,
                cell_size,
                dimensions: [(hi[0] - lo[0]) * 256, (hi[1] - lo[1]) * 256, height]
                    .map(|span| ((span + i32::from(cell_size) - 1) / i32::from(cell_size)) as u16),
            };
            if grid.validate()? <= MAX_CELLS {
                break grid;
            }
            cell_size *= 2;
        };
        let roof = |x: i32, y: i32| {
            let tx = x.div_euclid(256) - sx;
            let ty = y.div_euclid(256) - sy;
            if !structural(at(tx, ty)) {
                return 0;
            }
            let u = x.rem_euclid(256);
            let v = y.rem_euclid(256);
            let [a, b, c, d] = [
                at(tx, ty),
                at(tx + 1, ty),
                at(tx, ty + 1),
                at(tx + 1, ty + 1),
            ]
            .map(rise);
            let altitude = if (tx + ty + sx + sy) & 1 == 0 {
                if u <= v {
                    a * (256 - v) + c * (v - u) + d * u
                } else {
                    a * (256 - u) + b * (u - v) + d * v
                }
            } else if u + v <= 256 {
                a * (256 - u - v) + b * u + c * v
            } else {
                d * (u + v - 256) + b * (256 - v) + c * (256 - u)
            };
            altitude / 256
        };
        let step = i32::from(grid.cell_size);
        let mut cells = Vec::new();
        for y in 0..grid.dimensions[1] {
            for x in 0..grid.dimensions[0] {
                let p = grid.center([x, y, 0]);
                let high = roof(p.x, p.y);
                // Open BUILD/control tiles leave a void. Vertical edges
                // between material tiles and voids form the walls below the roof.
                let wall = [(step, 0), (-step, 0), (0, step), (0, -step)]
                    .into_iter()
                    .any(|(dx, dy)| roof(p.x + dx, p.y + dy) == 0);
                for z in 0..grid.dimensions[2] {
                    let height = i32::from(z) * step + step / 2;
                    if height <= high && (wall || z == 0 || height + 2 * step >= high) {
                        cells.push([x, y, z]);
                    }
                }
            }
        }
        Volume::structure(self.id, grid, cells).map(Some)
    }

    fn stamp_deltas(&self, plane: &[u8], deltas: &mut BTreeMap<usize, u8>) {
        let (sx, sy) = self.tile_origin();
        let width = usize::from(self.footprint.width);
        let ground = (self.anchor.z >> 5).clamp(0, 255) as u8;
        for (i, &[_, delta]) in self.footprint.cells().iter().enumerate() {
            if delta == 0 || delta == 255 {
                continue;
            }
            let x = (sx + (i % width) as i32) as u8;
            let y = (sy + (i / width) as i32) as u8;
            let index = usize::from(y) * 256 + usize::from(x);
            let height = plane[index];
            let applied = height.saturating_sub(ground).min(delta);
            if applied > 0 {
                deltas
                    .entry(index)
                    .and_modify(|old| *old = (*old).max(applied))
                    .or_insert(applied);
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChunkSeed {
    pub structures: Vec<StructureSeed>,
    pub ceiling_plane: Option<Vec<u8>>,
    pub allow_overhangs: bool,
}

/// Reconstructible opt-in seed. `modern_heights` contains the unedited Modern
/// terrain sampler at the 17x21 two-unit extrema probes followed by the
/// 256x320 cell-center probes as IEEE-754 bits, in row-major order. These are needed only for
/// the three-unit patch seam: the patch interior uses the unstamped source
/// plane. Capturing the inputs in replay prevents presentation timing from
/// changing the authoritative initial surface.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoxelWorldSeed {
    pub height_plane: Vec<u8>,
    pub houses: Vec<HouseSeed>,
    pub selected_slot: u16,
    pub modern_heights: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunked: Option<ChunkSeed>,
}

impl VoxelWorldSeed {
    /// Derive the BUILD identities and footprint bytes from the validated
    /// owner package inspection. The presentation supplies only seam heights;
    /// current source terrain and house identities remain native authority.
    pub fn from_inspection(
        inspection: &crate::native_world::NativeWorldInspection,
        current_height_plane: &[u8],
        selected_slot: u16,
        modern_heights: Vec<u32>,
    ) -> Result<Self, &'static str> {
        if current_height_plane.len() != PLANE_LEN {
            return Err("invalid voxel source terrain plane");
        }
        let mut houses = Vec::new();
        for entity in inspection
            .entities()
            .iter()
            .filter(|row| row.active && (row.class, row.model, row.action) == (10, 45, 52))
        {
            let selector = entity.level_gate as u8;
            let Some(footprint) = inspection.house_build_footprint(selector) else {
                continue;
            };
            houses.push(HouseSeed {
                slot: entity.index,
                build_index: selector,
                x: entity.position.x,
                y: entity.position.y,
                width: footprint.width,
                height: footprint.height,
                cells: footprint.cells().to_vec(),
            });
        }
        // The installer validates the patch after the replay owner has
        // applied the original recording's BUILD census.
        Ok(Self {
            height_plane: current_height_plane.to_vec(),
            houses,
            selected_slot,
            modern_heights,
            chunked: None,
        })
    }

    pub fn build_world(&self, generation: u64) -> Result<VoxelWorld, &'static str> {
        if let Some(seed) = &self.chunked {
            if self.height_plane.len() != PLANE_LEN
                || !self.houses.is_empty()
                || !self.modern_heights.is_empty()
            {
                return Err("invalid chunked voxel seed");
            }
            let mut volumes = Vec::new();
            let mut stamp_deltas = BTreeMap::new();
            for structure in &seed.structures {
                if let Some(volume) = structure.build_volume()? {
                    structure.stamp_deltas(&self.height_plane, &mut stamp_deltas);
                    volumes.push(volume);
                }
            }
            return VoxelWorld::with_chunk_source(
                generation,
                volumes,
                ChunkSource {
                    ground: Arc::from(self.height_plane.as_slice()),
                    ceilings: seed.ceiling_plane.as_deref().map(Arc::from),
                    allow_overhangs: seed.allow_overhangs,
                    legacy_ceiling: false,
                    stamp_deltas: Arc::new(stamp_deltas),
                    unstamped_ground: None,
                },
            );
        }
        self.build_legacy_world(generation)
    }

    /// Reconstruct the original selected patch for recorded v1 sessions.
    fn build_legacy_world(&self, generation: u64) -> Result<VoxelWorld, &'static str> {
        use std::collections::{BTreeMap, BTreeSet};
        const PROBES: usize = 17 * 21;
        const COLUMNS: usize = 256 * 320;
        if self.height_plane.len() != 65_536
            || self.houses.is_empty()
            || self.houses.len() > 128
            || self.modern_heights.len() != PROBES + COLUMNS
            || self
                .modern_heights
                .iter()
                .map(|v| f32::from_bits(*v))
                .any(|v| !v.is_finite() || v < -512.0 || v > 511.0)
        {
            return Err("invalid voxel world seed extent or terrain sample");
        }
        let mut patches = BTreeMap::new();
        let mut preserved = BTreeSet::new();
        let mut slots = BTreeSet::new();
        let mut selected = None;
        for house in &self.houses {
            if !slots.insert(house.slot)
                || house.width == 0
                || house.height == 0
                || house.cells.len() != usize::from(house.width) * usize::from(house.height)
                || house.cells.len() > 4096
            {
                return Err("invalid voxel BUILD footprint");
            }
            let w = i32::from(house.width);
            let h = i32::from(house.height);
            let sx = ((i32::from(house.x) + 128) >> 8) - w / 2;
            let sy = ((i32::from(house.y) + 128) >> 8) - h / 2;
            let mut base = None;
            let mut visible = Vec::new();
            for j in 0..h {
                for i in 0..w {
                    let [material, height] = house.cells[(j * w + i) as usize];
                    let index = (((sy + j) & 255) * 256 + ((sx + i) & 255)) as usize;
                    if (16..255).contains(&material) {
                        visible.push((i, j));
                    }
                    if height == 0 || height == 255 {
                        preserved.insert(index);
                        continue;
                    }
                    let actual = self.height_plane[index];
                    let candidate = actual
                        .checked_sub(height)
                        .ok_or("BUILD stamp wraps its base")?;
                    if base.is_some_and(|value| value != candidate) {
                        return Err("inconsistent BUILD stamp base");
                    }
                    base = Some(candidate);
                    if patches.insert(index, (candidate, house.slot)).is_some() {
                        return Err("overlapping BUILD stamps");
                    }
                }
            }
            let base = base.ok_or("empty BUILD stamp")?;
            if visible.is_empty() {
                return Err("empty visible BUILD footprint");
            }
            if house.slot == self.selected_slot {
                let minx = visible.iter().map(|v| v.0).min().unwrap();
                let maxx = visible.iter().map(|v| v.0).max().unwrap();
                let miny = visible.iter().map(|v| v.1).min().unwrap();
                let maxy = visible.iter().map(|v| v.1).max().unwrap();
                selected = Some((house, sx, sy, base, minx, maxx, miny, maxy));
            }
        }
        if patches.keys().any(|index| preserved.contains(index)) {
            return Err("BUILD stamp overlaps preserved cells");
        }
        let (house, sx, sy, base, minx, maxx, miny, maxy) =
            selected.ok_or("selected BUILD house missing")?;
        if base == 0 {
            return Err("selected BUILD house is not on dry ground");
        }
        let columns = (maxx - minx + 2) as usize;
        let rows = (maxy - miny + 2) as usize;
        if !(3..=33).contains(&columns) || !(3..=33).contains(&rows) {
            return Err("voxel BUILD profile extent exceeds limit");
        }
        let mut profile = Vec::with_capacity(columns * rows);
        for j in miny..=maxy + 1 {
            for i in minx..=maxx + 1 {
                let value = if i < i32::from(house.width) && j < i32::from(house.height) {
                    house.cells[(j * i32::from(house.width) + i) as usize][1]
                } else {
                    0
                };
                profile.push(if value == 255 { 0 } else { value });
            }
        }
        let max_profile = *profile.iter().max().ok_or("empty BUILD profile")?;
        if max_profile == 0 {
            return Err("empty BUILD profile");
        }
        // Profile cells are 4 presentation units wide at accepted scale 2.
        let width = (columns - 1) as f32 * 4.0;
        let depth = (rows - 1) as f32 * 4.0;
        let home_x =
            (((sx as f32 + (minx + maxx + 1) as f32 / 2.0) * 4.0) % 1024.0 + 1024.0) % 1024.0;
        let home_y =
            (((sy as f32 + (miny + maxy + 1) as f32 / 2.0) * 4.0) % 1024.0 + 1024.0) % 1024.0;
        let min_x = home_x - 16.0;
        let min_y = home_y - 20.0;
        if min_x < 0.0 || min_y < 0.0 || min_x + 32.0 > 1024.0 || min_y + 40.0 > 1024.0 {
            return Err("voxel patch crosses map wrap");
        }
        // A second house cannot be stripped within the patch or its one-tile
        // interpolation halo until it also has a physical voxel volume.
        for (&index, &(_, slot)) in &patches {
            let x = (index % 256) as f32 * 4.0;
            let y = (index / 256) as f32 * 4.0;
            if slot != house.slot
                && x >= min_x - 4.0
                && x <= min_x + 36.0
                && y >= min_y - 4.0
                && y <= min_y + 44.0
            {
                return Err("another BUILD stamp intersects the voxel patch");
            }
        }
        let mut plane = self.height_plane.clone();
        for (index, (height, _)) in patches {
            plane[index] = height;
        }
        let source_height = |x: f32, y: f32| -> f32 {
            let mut u = x / 4.0;
            let mut v = y / 4.0;
            let ix = u.floor() as i32;
            let iy = v.floor() as i32;
            u -= ix as f32;
            v -= iy as f32;
            let sample =
                |x: i32, y: i32| f32::from(plane[(((y & 255) * 256) + (x & 255)) as usize]) * 0.5;
            let a = sample(ix, iy);
            let b = sample(ix + 1, iy);
            let c = sample(ix, iy + 1);
            let d = sample(ix + 1, iy + 1);
            if (ix + iy) & 1 == 0 {
                if u < v {
                    a + (d - c) * u + (c - a) * v
                } else {
                    a + (b - a) * u + (d - b) * v
                }
            } else if u + v < 1.0 {
                a + (b - a) * u + (c - a) * v
            } else {
                d + (c - d) * (1.0 - u) + (b - d) * (1.0 - v)
            }
        };
        let base_height = |x: f32, y: f32, modern: f32| -> f32 {
            let edge = (x - min_x)
                .min(min_x + 32.0 - x)
                .min(y - min_y)
                .min(min_y + 40.0 - y);
            let t = (edge / 3.0).clamp(0.0, 1.0);
            let smooth = t * t * (3.0 - 2.0 * t);
            modern + (source_height(x, y) - modern) * smooth
        };
        let mut low = f32::INFINITY;
        let mut high = f32::NEG_INFINITY;
        for j in 0..21 {
            for i in 0..17 {
                let height = base_height(
                    min_x + i as f32 * 2.0,
                    min_y + j as f32 * 2.0,
                    f32::from_bits(self.modern_heights[j * 17 + i]),
                );
                low = low.min(height);
                high = high.max(height);
            }
        }
        low = ((low - 3.0) / 0.125).floor() * 0.125;
        let nz = ((high - low) / 0.125).ceil() as i32 + 1;
        if !(1..=u16::MAX as i32).contains(&nz)
            || low * 64.0 < -32768.0
            || (low + nz as f32 * 0.125) * 64.0 > 32767.0
        {
            return Err("voxel terrain elevation exceeds native bounds");
        }
        let terrain_grid = Grid {
            origin: Point {
                x: (min_x * 64.0) as i32,
                y: (min_y * 64.0) as i32,
                z: (low * 64.0) as i32,
            },
            cell_size: 8,
            dimensions: [256, 320, nz as u16],
        };
        let mut heights = Vec::with_capacity(COLUMNS);
        for j in 0..320 {
            for i in 0..256 {
                let x = min_x + (i as f32 + 0.5) * 0.125;
                let y = min_y + (j as f32 + 0.5) * 0.125;
                let height = base_height(
                    x,
                    y,
                    f32::from_bits(self.modern_heights[PROBES + j * 256 + i]),
                );
                heights.push(((height - low) / 0.125).floor().clamp(0.0, nz as f32) as u16);
            }
        }
        let terrain = Volume::terrain(terrain_grid, heights)?;
        let house_grid = Grid {
            origin: Point {
                x: ((home_x - width / 2.0) * 64.0) as i32,
                y: ((home_y - depth / 2.0) * 64.0) as i32,
                z: i32::from(base) * 32,
            },
            cell_size: 16,
            dimensions: [
                (width / 0.25).round() as u16,
                (depth / 0.25).round() as u16,
                (f32::from(max_profile) * 0.5 / 0.25).ceil() as u16,
            ],
        };
        if house_grid.validate()? > MAX_CELLS {
            return Err("voxel building exceeds cell limit");
        }
        let parity = (sx + sy + minx + miny) & 1;
        let top = |x: f32, y: f32| -> f32 {
            let mut u = x / 4.0;
            let mut v = y / 4.0;
            let ix = (u as usize).min(columns - 2);
            let iy = (v as usize).min(rows - 2);
            u -= ix as f32;
            v -= iy as f32;
            let a = f32::from(profile[ix + iy * columns]) * 0.5;
            let b = f32::from(profile[ix + 1 + iy * columns]) * 0.5;
            let c = f32::from(profile[ix + (iy + 1) * columns]) * 0.5;
            let d = f32::from(profile[ix + 1 + (iy + 1) * columns]) * 0.5;
            if ((ix + iy + parity as usize) & 1) == 0 {
                if u < v {
                    a + (d - c) * u + (c - a) * v
                } else {
                    a + (b - a) * u + (d - b) * v
                }
            } else if u + v < 1.0 {
                a + (b - a) * u + (c - a) * v
            } else {
                d + (c - d) * (1.0 - u) + (b - d) * (1.0 - v)
            }
        };
        let mut solids = Vec::new();
        for y in 0..house_grid.dimensions[1] {
            for x in 0..house_grid.dimensions[0] {
                let xx = (f32::from(x) + 0.5) * 0.25;
                let yy = (f32::from(y) + 0.5) * 0.25;
                let roof = top(xx, yy);
                for z in 0..house_grid.dimensions[2] {
                    let zz = (f32::from(z) + 0.5) * 0.25;
                    if zz > roof || (zz < roof - 3.2 && zz > 0.25) {
                        continue;
                    }
                    let door = (xx - width * 0.5).abs() < 1.3 && yy < 4.4 && zz < 4.4;
                    let window = ((yy - depth * 0.5 - 4.0).abs() < 1.1
                        || (yy - depth * 0.5 + 4.0).abs() < 1.1)
                        && zz > 4.4
                        && zz < 6.2
                        && (xx < 4.0 || xx > width - 4.0);
                    if !door && !window {
                        solids.push([x, y, z]);
                    }
                }
            }
        }
        let building = Volume::building(house.slot, house_grid, solids)?;
        let mut world = VoxelWorld::new(generation, vec![terrain, building])?;
        world.bind_source_terrain(&self.height_plane)?;
        Ok(world)
    }
}
