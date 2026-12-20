//! Frozen browser exports. Buffer pointers must belong to a live arena allocation.
#![allow(unsafe_code)] // The ABI requires unmangled symbols. Buffer access uses checked slices.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use sim_env::arena::TERRAIN_SNAPSHOT_SIDE;
use sim_input::PlayerCommand;

use crate::ArenaSession;
use crate::snapshot::biome_id;

const TERRAIN_CELLS: usize = TERRAIN_SNAPSHOT_SIDE * TERRAIN_SNAPSHOT_SIDE;
const TERRAIN_LEN: usize = 4 + 2 * TERRAIN_CELLS;
const TERRAIN_GRID_HEADER: [u8; 2] = {
    assert!(TERRAIN_SNAPSHOT_SIDE <= u16::MAX as usize);
    #[allow(clippy::cast_possible_truncation)]
    (TERRAIN_SNAPSHOT_SIDE as u16).to_le_bytes()
};

struct Registry {
    next: u32,
    sessions: BTreeMap<u32, ArenaSession>,
    buffers: BTreeMap<usize, Vec<u8>>,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    next: 1,
    sessions: BTreeMap::new(),
    buffers: BTreeMap::new(),
});

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().expect("arena registry")
}

/// Allocate zeroed linear memory for the host. Zero length returns null.
#[unsafe(no_mangle)]
pub extern "C" fn arena_alloc(len: usize) -> *mut u8 {
    let mut buffer = Vec::new();
    if len == 0 || buffer.try_reserve_exact(len).is_err() {
        return std::ptr::null_mut();
    }
    buffer.resize(len, 0);
    let ptr = buffer.as_mut_ptr();
    registry().buffers.insert(ptr.addr(), buffer);
    ptr
}

/// Release a live allocation given its original pointer and length.
#[unsafe(no_mangle)]
pub extern "C" fn arena_free(ptr: *mut u8, len: usize) {
    let mut registry = registry();
    if let Some(entry) = registry.buffers.get(&ptr.addr())
        && entry.len() == len
    {
        registry.buffers.remove(&ptr.addr());
    }
}

/// Create a new arena. Returns zero for an invalid configuration.
#[unsafe(no_mangle)]
pub extern "C" fn arena_create(
    seed_lo: u32,
    seed_hi: u32,
    mode_coop: u32,
    human_count: u32,
    wingman_count: u32,
    rival_count: u32,
    biome: u32,
    ai_tier: u32,
) -> u32 {
    let seed = (u64::from(seed_hi) << 32) | u64::from(seed_lo);
    let Some(session) = ArenaSession::new(
        seed,
        mode_coop,
        human_count,
        wingman_count,
        rival_count,
        biome,
        ai_tier,
    ) else {
        return 0;
    };
    let mut registry = registry();
    let handle = registry.next;
    if handle == 0 {
        return 0;
    }
    registry.next = handle.wrapping_add(1);
    registry.sessions.insert(handle, session);
    handle
}

/// Select an original island and publish its terrain to the viewing client.
#[unsafe(no_mangle)]
pub extern "C" fn arena_start_voyage(handle: u32, island: u32, ptr: *mut u8, len: usize) -> i32 {
    let mut registry = registry();
    let Registry {
        sessions, buffers, ..
    } = &mut *registry;
    let (Some(session), Some(planes), Ok(id)) = (
        sessions.get_mut(&handle),
        output(buffers, ptr, len),
        u8::try_from(island),
    ) else {
        return -1;
    };
    status(session.start_voyage(id, planes))
}

/// Install two contiguous, full-resolution byte planes from a live host allocation.
#[unsafe(no_mangle)]
pub extern "C" fn arena_load_terrain(handle: u32, ptr: *const u8, len: usize) -> i32 {
    let cells = sim_env::arena::TERRAIN_SIDE.pow(2);
    if len != cells * 2 {
        return -1;
    }
    let mut registry = registry();
    let Registry {
        sessions, buffers, ..
    } = &mut *registry;
    let (Some(session), Some(bytes)) = (sessions.get_mut(&handle), input(buffers, ptr, len)) else {
        return -1;
    };
    let (heights, hazards) = bytes.split_at(cells);
    status(session.set_custom_terrain(heights, hazards))
}

#[unsafe(no_mangle)]
pub extern "C" fn arena_height_samples_per_unit() -> u8 {
    sim_env::arena::HEIGHT_SAMPLES_PER_UNIT
}

#[unsafe(no_mangle)]
pub extern "C" fn arena_cave_clearance() -> u8 {
    sim_env::arena::CUSTOM_CAVE_CLEARANCE
}

/// Load a checkpoint from a live input buffer. Returns zero on success.
#[unsafe(no_mangle)]
pub extern "C" fn arena_load_policy(
    handle: u32,
    personality: u32,
    ptr: *const u8,
    len: usize,
) -> i32 {
    let mut registry = registry();
    let Registry {
        sessions, buffers, ..
    } = &mut *registry;
    let (Some(session), Some(bytes)) = (sessions.get_mut(&handle), input(buffers, ptr, len)) else {
        return -1;
    };
    status(session.load_policy(personality, bytes))
}

/// Read a ten-byte command from a live input buffer. Returns zero on success.
#[unsafe(no_mangle)]
pub extern "C" fn arena_set_human_cmd(handle: u32, slot: u32, cmd_ptr: *const u8) -> i32 {
    let mut registry = registry();
    let Registry {
        sessions, buffers, ..
    } = &mut *registry;
    let command = input(buffers, cmd_ptr, size_of::<PlayerCommand>())
        .and_then(|bytes| bytes.try_into().ok())
        .map(PlayerCommand::from_bytes);
    let (Some(session), Some(command)) = (sessions.get_mut(&handle), command) else {
        return -1;
    };
    status(session.set_human_cmd(slot, command))
}

/// Issue a squad order and map location. Returns zero on success.
#[unsafe(no_mangle)]
pub extern "C" fn arena_set_smart_ping(handle: u32, order: u32, world_x: f32, world_y: f32) -> i32 {
    let mut registry = registry();
    status(
        registry
            .sessions
            .get_mut(&handle)
            .is_some_and(|session| session.set_smart_ping(order, world_x, world_y)),
    )
}

/// Advance one tick and return its digest, or zero for an invalid handle.
#[unsafe(no_mangle)]
pub extern "C" fn arena_step(handle: u32) -> u32 {
    registry()
        .sessions
        .get_mut(&handle)
        .map_or(0, ArenaSession::step)
}

/// Return the terrain packet size, or zero for an invalid handle.
#[unsafe(no_mangle)]
pub extern "C" fn arena_terrain_len(handle: u32) -> usize {
    if registry().sessions.contains_key(&handle) {
        TERRAIN_LEN
    } else {
        0
    }
}

/// Write a little-endian grid size, biome ID, zero padding, heights and hazards.
/// Returns the bytes written, or zero for an invalid handle or output buffer.
#[unsafe(no_mangle)]
pub extern "C" fn arena_terrain_copy(handle: u32, ptr: *mut u8, cap: usize) -> usize {
    let mut registry = registry();
    let Registry {
        sessions, buffers, ..
    } = &mut *registry;
    let (Some(session), Some(bytes)) = (sessions.get(&handle), output(buffers, ptr, cap)) else {
        return 0;
    };
    let Some(bytes) = bytes.get_mut(..TERRAIN_LEN) else {
        return 0;
    };
    let arena = session.arena();
    let terrain = arena.terrain_snapshot();
    let [lo, hi] = TERRAIN_GRID_HEADER;
    bytes[..4].copy_from_slice(&[lo, hi, biome_id(arena.config().biome), 0]);
    bytes[4..4 + TERRAIN_CELLS].copy_from_slice(&terrain.heights);
    bytes[4 + TERRAIN_CELLS..].copy_from_slice(&terrain.hazards);
    TERRAIN_LEN
}

/// Write a UTF-8 snapshot without a terminator. Returns the required byte count
/// without writing if capacity is too small. Null with zero capacity queries the size.
/// An invalid handle, viewer or output range returns zero.
#[unsafe(no_mangle)]
pub extern "C" fn arena_snapshot_json(handle: u32, viewer: u32, ptr: *mut u8, cap: usize) -> usize {
    let mut registry = registry();
    let Registry {
        sessions, buffers, ..
    } = &mut *registry;
    let Some(json) = sessions
        .get(&handle)
        .and_then(|session| session.snapshot_json(viewer))
    else {
        return 0;
    };
    if cap == 0 && ptr.is_null() {
        return json.len();
    }
    let Some(bytes) = output(buffers, ptr, cap) else {
        return 0;
    };
    if let Some(dest) = bytes.get_mut(..json.len()) {
        dest.copy_from_slice(json.as_bytes());
    }
    json.len()
}

/// Free the session and its controllers.
#[unsafe(no_mangle)]
pub extern "C" fn arena_destroy(handle: u32) {
    registry().sessions.remove(&handle);
}

fn input(buffers: &BTreeMap<usize, Vec<u8>>, ptr: *const u8, len: usize) -> Option<&[u8]> {
    let addr = ptr.addr();
    let (&base, buffer) = buffers.range(..=addr).next_back()?;
    let offset = addr - base;
    buffer.get(offset..offset.checked_add(len)?)
}

fn output(buffers: &mut BTreeMap<usize, Vec<u8>>, ptr: *mut u8, len: usize) -> Option<&mut [u8]> {
    let addr = ptr.addr();
    let (&base, buffer) = buffers.range_mut(..=addr).next_back()?;
    let offset = addr - base;
    buffer.get_mut(offset..offset.checked_add(len)?)
}

fn status(success: bool) -> i32 {
    i32::from(success) - 1
}
