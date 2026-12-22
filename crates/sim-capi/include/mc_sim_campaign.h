#ifndef MC_SIM_CAMPAIGN_H
#define MC_SIM_CAMPAIGN_H

/*
 * Shared campaign simulation, economy and presentation declarations.
 * Includes the common native types from mc_sim.h.
 */

#include "mc_sim.h"

#ifdef __cplusplus
extern "C" {
#endif

/* Generic live row supplied by the descriptor-backed campaign arena. */
#define MC_AUTHORITY_CAMPAIGN_LIVE 9u

/* Additive generic campaign selection; legacy v2 layouts are unchanged. */
typedef struct McCampaignSelectionV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint16_t external_level;
    uint16_t internal_level;
    uint8_t map_type;
    uint8_t reserved_0;
    uint32_t reserved[4];
} McCampaignSelectionV2;

/* Additive Level 2 outer-turn input. The embedded McCommandV2 preserves the
 * legacy command projection; player_slot/position identify the active flight
 * row for the campaign handle. */
typedef struct McCampaignStepInputV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    McCommandV2 command;
    uint8_t player_slot;
    uint8_t speed_index;
    uint16_t reserved_0;
    uint16_t player_x;
    uint16_t player_y;
    int16_t player_z;
    uint32_t reserved[4];
} McCampaignStepInputV2;

enum {
    MC_CAMPAIGN_EVENT_SHARED_PICKUP = 1,
    MC_CAMPAIGN_EVENT_SPELL_ACQUISITION = 2,
    MC_CAMPAIGN_EVENT_BAD_STONE = 3,
    MC_CAMPAIGN_EVENT_HOUSE = 4,
    MC_CAMPAIGN_EVENT_VILLAGER = 5,
    MC_CAMPAIGN_EVENT_DOLMEN = 6,
    MC_CAMPAIGN_EVENT_CASTLE = 7,
    MC_CAMPAIGN_EVENT_DYNAMIC_ARENA = 8,
    MC_CAMPAIGN_EVENT_GOAT = 9,
    MC_CAMPAIGN_EVENT_AUTHORED_GROUP = 11,
    MC_CAMPAIGN_EVENT_ERROR = 255
};

/* Broad domains used by the generic descriptor-backed EffectJournal bridge.
 * The frozen McEventV2 code/value fields carry the domain-specific variant;
 * sequence is one-based while query/batch cursors count consumed records. */
enum {
    MC_CAMPAIGN_EFFECT_DISPATCH = 0x100,
    MC_CAMPAIGN_EFFECT_SHARED_SPELL = 0x101,
    MC_CAMPAIGN_EFFECT_FLIGHT = 0x102,
    MC_CAMPAIGN_EFFECT_SCENE_CHANGE = 0x103
};

/* One bounded, explicitly typed Level 2 source-pass event. */
typedef struct McCampaignEventV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint32_t ordinal;
    uint8_t pass;
    uint8_t kind;
    uint8_t family;
    uint8_t flags;
    uint16_t source_slot;
    uint16_t reserved_0;
    uint32_t reserved[4];
} McCampaignEventV2;

/* Detailed payload for a kind-11 McCampaignEventV2 row. One sidecar row is
 * emitted for each authored index, preserving source order without a
 * variable-length C payload. `ordinal` joins the row to the generic event;
 * `event_index` identifies the authored-index position within that event. */
typedef struct McCampaignAuthoredGroupEventV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint32_t ordinal;
    uint8_t pass;
    uint8_t flags;
    uint16_t group;
    uint16_t source_slot;
    uint16_t event_index;
    uint16_t authored_index;
    uint16_t reserved_0;
    uint32_t reserved[4];
} McCampaignAuthoredGroupEventV2;

/* Revisioned Level 2 outer-turn snapshot. state_hash is the composite
 * Level 2 campaign fingerprint (flight plus mutable mission subsystems), and
 * dispatch_hash is the SHA-256 digest of the canonical scalar event
 * projection returned by the same call. */
typedef struct McCampaignStepSnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint64_t revision;
    uint64_t state_hash;
    uint64_t terrain_hash;
    uint8_t dispatch_hash[32];
    uint32_t event_count;
    uint32_t event_kind_mask;
    uint8_t player_slot;
    uint8_t reserved_0[3];
    uint16_t player_entity_index;
    uint16_t reserved_1;
    uint16_t x;
    uint16_t y;
    int16_t z;
    uint32_t reserved[4];
} McCampaignStepSnapshotV2;

typedef struct McCampaignWorldInfoV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint16_t external_level;
    uint16_t internal_level;
    uint8_t map_type;
    uint8_t profile;
    uint16_t reserved_0;
    uint32_t entity_count;
    uint32_t active_entity_count;
    uint32_t player_count;
    uint32_t objective_count;
    uint16_t terrain_width;
    uint16_t terrain_height;
    uint64_t reset_state_hash;
    uint32_t reserved[4];
} McCampaignWorldInfoV2;

/* Generation-bound mutable terrain metadata for a Level 2 campaign handle.
 * This is intentionally distinct from the sealed Level 1 terrain state. */
typedef struct McCampaignTerrainStateV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint64_t tick;
    uint64_t mutation_sequence;
    uint64_t terrain_hash;
    uint16_t width;
    uint16_t height;
    uint8_t plane_count;
    uint8_t hash_schema;
    uint8_t authority;
    uint8_t reserved_0;
    uint32_t reserved[4];
} McCampaignTerrainStateV2;

/* Generation/tick-bound metadata for one qualified Level 2 Day indexed
 * 320x200 frame.  The SHA-256 fields bind the bytes to the validated package
 * and material cache; the remaining hashes bind deterministic render inputs
 * and output. */
typedef struct McCampaignDayIndexedFrameInfoV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint64_t tick;
    uint16_t width;
    uint16_t height;
    uint16_t stride;
    uint16_t reserved_0;
    uint32_t index_bytes;
    uint32_t palette_bytes;
    uint64_t index_hash;
    uint64_t palette_hash;
    uint64_t terrain_input_hash;
    uint64_t terrain_command_hash;
    uint8_t package_sha256[32];
    uint8_t cache_content_sha256[32];
    uint32_t reserved[4];
} McCampaignDayIndexedFrameInfoV2;

/* Generation-bound mutable objective stage state.  This is additive to the
 * frozen-observed McObjectiveSnapshotV2 contract and carries the authored
 * stage axes consumed by the Level 2 source route. */
typedef struct McCampaignObjectiveStageSnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint8_t objective_slot;
    uint8_t stage_slot;
    uint8_t is_level_end;
    uint8_t done;
    uint8_t text_selector;
    uint8_t stage_state;
    int8_t stage_kind;
    int8_t stage_flags;
    int16_t axis_x;
    int16_t axis_y;
    uint8_t relation_domain;
    uint8_t reserved_0;
    uint16_t relation_value;
    uint32_t reserved[4];
} McCampaignObjectiveStageSnapshotV2;

typedef struct McCampaignPlayerSnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint8_t slot;
    uint8_t is_ai;
    uint8_t active;
    uint8_t reserved_0;
    uint16_t entity_index;
    int16_t active_player_index;
    int32_t turn;
    int16_t left_spell_slot_raw;
    int16_t right_spell_slot_raw;
    int8_t left_subspell_index;
    int8_t right_subspell_index;
    uint8_t selected_spell_ui_index;
    int8_t selected_subspell_index;
    uint8_t reserved_1[2];
    uint32_t reserved[4];
} McCampaignPlayerSnapshotV2;

typedef struct McCampaignEntitySnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint16_t entity_index;
    uint16_t source_id;
    uint16_t next_relation;
    uint16_t parameter_relation;
    uint8_t authority;
    uint8_t active;
    uint8_t class_id;
    uint8_t model;
    uint8_t action;
    uint8_t phase;
    uint16_t x;
    uint16_t y;
    int16_t z;
    int16_t yaw;
    int16_t pitch;
    int16_t fov;
    int16_t actual_speed;
    uint32_t reserved[4];
} McCampaignEntitySnapshotV2;

/* Source-selected sprite and ordered indexed-pixel metadata. */
typedef struct McCampaignEntityPresentationV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint64_t tick;
    uint16_t entity_index;
    uint16_t source_id;
    uint16_t render_parameter_index;
    uint16_t base_tmap;
    uint16_t selected_tmap;
    uint16_t logical_height;
    uint8_t render_mode;
    uint8_t orientation_sector;
    uint8_t mirrored;
    uint8_t reserved_0;
    uint16_t x;
    uint16_t y;
    int16_t z;
    int16_t yaw;
    uint8_t pixel_mode;
    uint8_t owner_color;
    uint16_t brightness;
    uint32_t draw_order;
    uint32_t control_flags;
    int16_t primary_depth_adjustment;
    uint16_t reserved;
} McCampaignEntityPresentationV2;

int32_t mc_native_campaign_entity_presentations_copy(
    uint64_t handle, uint64_t generation, uint64_t tick, int16_t camera_yaw,
    McCampaignEntityPresentationV2 *buffer, uint32_t capacity,
    uint32_t element_size, uint32_t *out_written);

/* Same selector/lifecycle census and row layout, without the indexed renderer's
 * player-camera near/range admission. The caller supplies 3D spatial culling.
 * camera_yaw still selects directional sprite metadata; this is not an
 * arbitrary-position billboard projection API. */
int32_t mc_native_campaign_world_entity_presentations_copy(
    uint64_t handle, uint64_t generation, uint64_t tick, int16_t camera_yaw,
    McCampaignEntityPresentationV2 *buffer, uint32_t capacity,
    uint32_t element_size, uint32_t *out_written);

/* Matched to generation and tick. Phase 1 = projectile, 2 = field,
 * 3 = active holder (owner only, coordinates omitted, strength is timer). */
typedef struct McSpellVisualV1 {
    uint16_t entity, owner, family, phase, x, y;
    int16_t z;
    uint16_t strength;
} McSpellVisualV1;
int32_t mc_native_campaign_spell_visuals_copy_v1(
    uint64_t handle, uint64_t generation, uint64_t tick, McSpellVisualV1 *buffer,
    uint32_t capacity, uint32_t element_size, uint32_t *out_written);

/* Authoritative in-world sorcerer label and vitals for all active wizard
 * slots (human player and all rival wizards), mirroring DrawSorcererNameAndHealthBar. */
typedef struct McCampaignSorcererLabelV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint64_t tick;
    uint16_t entity_index;
    uint8_t player_color_index;
    uint8_t name_len;
    uint32_t reserved_0;
    int32_t life;
    int32_t max_life;
    uint8_t name_bytes[32];
    uint32_t reserved[2];
} McCampaignSorcererLabelV2;

int32_t mc_native_campaign_world_sorcerer_labels_copy(
    uint64_t handle, uint64_t generation, uint64_t tick,
    McCampaignSorcererLabelV2 *buffer, uint32_t capacity,
    uint32_t element_size, uint32_t *out_written);

/* Additive Level 2 Goat row.  The sealed McGoatSnapshotV2 remains the
 * Level-1 contract; this same-size campaign row exposes the authored
 * action-11 partner relation in the first reserved slot. */
typedef struct McCampaignGoatSnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint16_t entity_index;
    uint16_t target_entity_index;
    uint16_t render_parameter_index;
    uint16_t base_tmap;
    uint8_t authority;
    uint8_t active;
    uint8_t class_id;
    uint8_t model;
    uint8_t action;
    uint8_t phase;
    int8_t stage_var_1;
    int8_t stage_var_2;
    int8_t proximity_countdown;
    int8_t proximity_subcounter;
    int8_t animation_frame;
    uint8_t reserved_0;
    uint16_t x;
    uint16_t y;
    int16_t z;
    int16_t yaw;
    int16_t pitch;
    int16_t roll;
    int16_t actual_speed;
    int16_t minimum_speed;
    int16_t maximum_speed;
    uint16_t rng;
    int32_t life;
    int32_t max_life;
    int32_t mana;
    int32_t pending_damage;
    uint32_t control_flags;
    uint16_t partner_entity_index;
    uint16_t reserved_1;
    uint32_t reserved_2[3];
} McCampaignGoatSnapshotV2;

/* Additive Level 2 authored spell-pickup row. The accompanying batch header
 * binds these native source positions to one campaign generation. */
typedef struct McCampaignSpellPickupSnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint16_t source_entity_index;
    uint16_t authored_index;
    uint8_t family;
    uint8_t action;
    uint8_t phase;
    uint8_t active;
    uint16_t x;
    uint16_t y;
    int16_t z;
    uint16_t entity_rng;
    uint16_t reserved_0;
    uint32_t reserved[9];
} McCampaignSpellPickupSnapshotV2;

/* Additive family-6 Shield state projection.  `active == 0` is the reset
 * state; the row remains generation-bound even when no holder exists. */
typedef struct McCampaignShieldSnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint8_t active;
    uint8_t tier;
    uint8_t action;
    uint8_t reserved_0;
    uint16_t holder_entity_index;
    uint16_t parent_entity_index;
    int16_t active_value;
    int16_t activation_value;
    int16_t countdown;
    int16_t reserved_1;
    int32_t mana_cost;
    int32_t parent_mana;
    int32_t parent_life;
    int32_t parent_mana_regen;
    uint32_t parent_status_flags;
    int32_t experience_awarded;
    uint32_t reserved[4];
} McCampaignShieldSnapshotV2;

/* Additive family-11 Invisible state projection. `active == 0` is the
 * no-holder reset state; visibility and status fields remain Rust-owned. */
typedef struct McCampaignInvisibleSnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint8_t active;
    uint8_t tier;
    uint8_t action;
    uint8_t parent_visibility_mode;
    uint16_t holder_entity_index;
    uint16_t parent_entity_index;
    int16_t active_value;
    int16_t activation_value;
    int16_t countdown;
    int16_t reserved_0;
    int32_t mana_cost;
    int32_t mana_regen_requirement;
    int32_t parent_mana;
    int32_t parent_life;
    int32_t parent_mana_regen;
    uint32_t parent_status_flags;
    uint32_t spell_status_flags;
    int32_t experience_awarded;
    uint8_t cleanup_requested;
    uint8_t reserved_1[3];
    uint32_t reserved[3];
} McCampaignInvisibleSnapshotV2;

/* Additive family-12 Beyond Sight state projection. `active == 0` is the
 * no-holder reset state; pulse/effect arena state remains Rust-owned. */
typedef struct McCampaignBeyondSightSnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint8_t active;
    uint8_t tier;
    uint8_t action;
    uint8_t reserved_0;
    uint16_t holder_entity_index;
    uint16_t parent_entity_index;
    int16_t active_value;
    int16_t activation_value;
    int16_t countdown;
    int16_t reserved_1;
    int32_t mana_cost;
    int32_t mana_regen_requirement;
    int32_t parent_mana;
    int32_t parent_life;
    int32_t parent_mana_regen;
    int32_t experience_awarded;
    uint8_t cleanup_requested;
    uint8_t reserved_2[3];
    uint32_t reserved[5];
} McCampaignBeyondSightSnapshotV2;

/* Additive Level 2 Nyphur participant/holder-chain projection. The snapshot
 * is generation-bound and reset-owned; live opponent AI decisions remain a
 * separate dispatcher surface. */
typedef struct McCampaignOpponentSnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint8_t active;
    uint8_t player_slot;
    uint8_t is_ai;
    uint8_t color_index;
    uint16_t entity_index;
    uint8_t entity_class;
    uint8_t entity_model;
    uint8_t entity_action;
    uint8_t reserved_0;
    uint16_t entity_source_id;
    uint16_t entity_next_relation;
    uint16_t entity_next_entity;
    uint16_t reserved_1;
    uint32_t entity_control_flags;
    int32_t entity_life;
    int32_t entity_max_life;
    int32_t entity_mana;
    int32_t entity_max_mana;
    uint16_t fireball_holder_index;
    uint8_t fireball_action;
    uint8_t reserved_2;
    uint16_t fireball_parent_entity_index;
    uint16_t fireball_next_entity;
    uint16_t possession_holder_index;
    uint8_t possession_action;
    uint8_t reserved_3;
    uint16_t possession_parent_entity_index;
    uint16_t possession_next_entity;
    uint8_t objective_relation_domain;
    uint8_t reserved_4[3];
    uint16_t objective_relation_value;
    uint16_t reserved_5;
    /* Bit 0 visible, bit 1 owner Invisible mode, bit 2 local Beyond Sight
     * holder present, bit 3 local Beyond Sight holder active, bit 4 target
     * family-4 gate active. */
    uint32_t visibility_flags;
    uint32_t reserved[4];
} McCampaignOpponentSnapshotV2;

/* Additive generation/tick-bound Level 2 Day HUD spell-hand row. */
typedef struct McCampaignDayHudSpellSlotV2 {
    uint16_t holder_entity_index;
    uint16_t parent_entity_index;
    int16_t raw_spell_selector;
    uint8_t color_index;
    uint8_t model;
    int8_t tier;
    uint8_t action;
    int8_t action_marker;
    int16_t active_value;
    uint16_t activation_value;
    uint32_t control_flags;
    int32_t max_mana;
    int32_t mana_regen;
    int32_t caster_mana;
    uint16_t frame_selector;
    uint16_t icon_selector;
    uint8_t level_text_selector;
    uint8_t draw_admitted;
    uint8_t help_unavailable;
    uint8_t reserved_padding;
    uint32_t reserved[2];
} McCampaignDayHudSpellSlotV2;

/* Additive generation/tick-bound Level 2 Day status/hand/Nyphur projection. */
typedef struct McCampaignDayHudSnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint64_t tick;
    uint8_t local_player_slot;
    uint8_t local_player_active;
    uint8_t local_player_color_index;
    uint8_t hit_frame_time_pre_draw;
    uint16_t local_player_entity_index;
    uint8_t color_phase_1;
    uint8_t color_phase_2;
    uint32_t local_player_control_flags;
    int32_t local_player_life;
    int32_t local_player_max_life;
    int32_t local_player_mana;
    int32_t local_player_max_mana;
    int32_t global_mana_denominator;
    uint16_t minimap_panel_selector;
    uint16_t castle_panel_selector;
    uint16_t balloon_panel_selector;
    uint16_t player_panel_selector;
    uint16_t player_icon_selector;
    uint16_t life_mana_icon_selector;
    uint8_t life_palette_index;
    uint8_t mana_palette_index;
    uint8_t mana_max_palette_index;
    uint8_t reserved_0;
    McCampaignOpponentSnapshotV2 nyphur;
    McCampaignDayHudSpellSlotV2 left;
    McCampaignDayHudSpellSlotV2 right;
} McCampaignDayHudSnapshotV2;

/* Rust-owned logical Day music lifecycle; the owner asset is exact XMI. */
typedef struct McCampaignDayMusicSnapshotV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint64_t tick;
    uint32_t asset_slot;
    uint32_t start_count;
    uint32_t update_count;
    uint32_t fade_callback_count;
    uint32_t stop_count;
    uint32_t end_count;
    uint8_t initialized;
    uint8_t loaded;
    uint8_t active;
    uint8_t playing;
    uint8_t track;
    uint8_t volume;
    uint8_t updates_enabled;
    uint8_t timer_active;
    uint8_t target_mode;
    int8_t direction;
    uint8_t current_units;
    uint8_t timer_multiplier;
    uint16_t timer_hz;
    uint16_t reserved_0;
    uint64_t state_hash;
    uint32_t reserved[2];
} McCampaignDayMusicSnapshotV2;

/* Generation/tick-bound Rust-owned Level 2 minimap projection summary. */
typedef struct McCampaignMinimapStateV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint64_t tick;
    uint16_t local_player_entity_index;
    uint16_t reserved_0;
    uint32_t entity_count;
    uint32_t mark_count;
    uint64_t entity_hash;
    uint64_t mark_hash;
    uint32_t visibility_flags;
    uint32_t reserved[3];
} McCampaignMinimapStateV2;

/* One source-ordered admitted Level 2 minimap entity. */
typedef struct McCampaignMinimapEntityV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint64_t tick;
    uint16_t source_order;
    uint16_t subject_entity_index;
    int16_t x;
    int16_t y;
    uint16_t selector;
    uint8_t palette_index;
    uint8_t kind;
    uint8_t size;
    uint8_t anchor;
    uint8_t help_selector;
    uint8_t visible;
    uint32_t reserved[3];
} McCampaignMinimapEntityV2;

/* One admitted campaign minimap command in 128-unit map coordinates.
 * kind 2: objective rectangle. kind 3: arrow-outline vertex, exactly seven
 * consecutive rows; join in row order and close. source_order remains strictly
 * increasing across all commands, including rectangle-to-arrow boundaries.
 * Rust supplies pulse visibility and palette; clients must not infer targets.
 */
typedef struct McCampaignMinimapMarkV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint64_t tick;
    uint16_t source_order;
    uint16_t subject_entity_index;
    int16_t x;
    int16_t y;
    uint8_t palette_index;
    uint8_t kind;
    uint8_t help_selector;
    uint8_t visible;
    uint32_t reserved[3];
} McCampaignMinimapMarkV2;

/* Kind 10 is additive; existing McCampaignEventV2 rows are unchanged. */
enum {
    MC_CAMPAIGN_EVENT_ECONOMY = 10
};

/* Stable per-variant codes for the additive Level 2 Goat sidecar. The
 * generic kind-9 McCampaignEventV2 row remains unchanged; clients join these
 * rows by generation + ordinal and, when needed, event_index. */
enum {
    MC_CAMPAIGN_GOAT_BLEAT = 1,
    MC_CAMPAIGN_GOAT_MANA_CONVERTED = 2,
    MC_CAMPAIGN_GOAT_EXTRA_MANA_SPHERE_REQUEST = 3,
    MC_CAMPAIGN_GOAT_REMOVAL_QUEUED = 4,
    MC_CAMPAIGN_GOAT_RECLAIMED = 5,
    MC_CAMPAIGN_GOAT_ENGAGEMENT_BOUNDARY = 6
};

/* Detailed payload for a kind-9 McCampaignEventV2 row. `ordinal` joins the
 * sidecar to the generic event returned by mc_native_campaign_session_step;
 * `event_index` disambiguates multiple GoatStepEvents emitted by one Goat
 * dispatch row. */
typedef struct McCampaignGoatEventV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint32_t ordinal;
    uint8_t pass;
    uint8_t family;
    uint8_t code;
    uint8_t flags;
    uint16_t source_slot;
    uint16_t event_index;
    uint16_t entity_0;
    uint16_t entity_1;
    int32_t value_0;
    int32_t value_1;
    uint16_t sound_id;
    uint8_t action;
    uint8_t reserved_0;
    uint16_t x;
    uint16_t y;
    int16_t z;
    uint32_t asset_ref_index;
    uint32_t reserved[2];
} McCampaignGoatEventV2;

/* Stable per-variant codes for the additive Level 2 economy sidecar.  The
 * generic McCampaignEventV2 row remains unchanged and clients join these
 * rows by generation + ordinal. */
enum {
    MC_CAMPAIGN_ECONOMY_MANA_SPHERE_SPAWNED = 1,
    MC_CAMPAIGN_ECONOMY_MANA_SPHERE_CLAIMED = 2,
    MC_CAMPAIGN_ECONOMY_MANA_SPHERE_COLLECTED = 3,
    MC_CAMPAIGN_ECONOMY_MANA_SPHERES_MERGED = 4,
    MC_CAMPAIGN_ECONOMY_MANA_CARRIER_SPAWNED = 5,
    MC_CAMPAIGN_ECONOMY_MANA_CARRIER_ARRIVED = 6,
    MC_CAMPAIGN_ECONOMY_CASTLE_DEFENDER_ARRIVED = 7,
    MC_CAMPAIGN_ECONOMY_CASTLE_DEFENDER_COLLECTED_SPHERE = 16,
    MC_CAMPAIGN_ECONOMY_DEATH_BURST_SPAWNED = 8,
    MC_CAMPAIGN_ECONOMY_DEATH_BURST_EXPIRED = 9,
    MC_CAMPAIGN_ECONOMY_CASTLE_BUILT = 10,
    MC_CAMPAIGN_ECONOMY_CASTLE_DESTROYED = 11,
    MC_CAMPAIGN_ECONOMY_CASTLE_CONSTRUCTION_SOUND = 12,
    MC_CAMPAIGN_ECONOMY_CASTLE_DESTRUCTION_SOUND = 13,
    MC_CAMPAIGN_ECONOMY_CASTLE_STAGE_DESTROYED = 14,
    MC_CAMPAIGN_ECONOMY_DAMAGE_APPLIED = 15,
    MC_CAMPAIGN_ECONOMY_CASTLE_DEFENDER_CAVE_SOUND = 17
};

/* Detailed payload for a kind-10 McCampaignEventV2 row.  `ordinal` joins the
 * sidecar to the generic event returned by mc_native_campaign_session_step;
 * non-economy rows have no sidecar.  The two ids, two entity indices, and two
 * values have code-specific meanings documented by the Rust projection and
 * are never overloaded through the generic event's reserved bytes. */
typedef struct McCampaignEconomyEventV2 {
    uint32_t abi_version;
    uint32_t struct_size;
    uint64_t generation;
    uint32_t ordinal;
    uint8_t pass;
    uint8_t family;
    uint8_t code;
    uint8_t flags;
    uint16_t source_slot;
    uint16_t reserved_0;
    uint32_t primary_id;
    uint32_t secondary_id;
    uint16_t entity_0;
    uint16_t entity_1;
    int32_t value_0;
    int32_t value_1;
    uint32_t reserved[4];
} McCampaignEconomyEventV2;

int32_t mc_native_campaign_session_open(
    const uint8_t *package_dir, uint32_t package_dir_len,
    const uint8_t *closure_path, uint32_t closure_path_len,
    const McCampaignSelectionV2 *selection, uint64_t *out_handle);
int32_t mc_native_campaign_session_open_with_asset_cache(
    const uint8_t *package_dir, uint32_t package_dir_len,
    const uint8_t *closure_path, uint32_t closure_path_len,
    const uint8_t *asset_cache_path, uint32_t asset_cache_path_len,
    const McCampaignSelectionV2 *selection, uint64_t *out_handle);
int32_t mc_native_campaign_session_destroy(uint64_t handle);
int32_t mc_native_campaign_session_reset(uint64_t handle);
int32_t mc_native_campaign_shield_state(
    uint64_t handle, uint64_t generation,
    McCampaignShieldSnapshotV2 *out_state, uint32_t out_state_size);
int32_t mc_native_campaign_shield_activate(
    uint64_t handle, uint64_t generation, uint16_t direction_mask,
    uint8_t help_enabled, McCampaignShieldSnapshotV2 *out_state,
    uint32_t out_state_size);
int32_t mc_native_campaign_shield_damage_submit(
    uint64_t handle, uint64_t generation, uint16_t target_entity_index,
    int32_t damage, uint16_t attacker_entity_index);
int32_t mc_native_campaign_invisible_state(
    uint64_t handle, uint64_t generation,
    McCampaignInvisibleSnapshotV2 *out_state, uint32_t out_state_size);
int32_t mc_native_campaign_invisible_activate(
    uint64_t handle, uint64_t generation, uint16_t direction_mask,
    uint8_t help_enabled, McCampaignInvisibleSnapshotV2 *out_state,
    uint32_t out_state_size);
int32_t mc_native_campaign_beyond_sight_state(
    uint64_t handle, uint64_t generation,
    McCampaignBeyondSightSnapshotV2 *out_state, uint32_t out_state_size);
int32_t mc_native_campaign_beyond_sight_activate(
    uint64_t handle, uint64_t generation, uint16_t direction_mask,
    uint8_t help_enabled, McCampaignBeyondSightSnapshotV2 *out_state,
    uint32_t out_state_size);
int32_t mc_native_campaign_opponent_state(
    uint64_t handle, uint64_t generation,
    McCampaignOpponentSnapshotV2 *out_state, uint32_t out_state_size);
int32_t mc_native_campaign_day_hud_state(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    McCampaignDayHudSnapshotV2 *out_state, uint32_t out_state_size);
/* Read the local Castle hit counter after HUD draw, or zero with no linked
 * Castle. The read does not consume a hit frame. */
int32_t mc_native_campaign_castle_hud_hit_frames(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint8_t *out_frames);

int32_t mc_native_campaign_day_music_state(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    McCampaignDayMusicSnapshotV2 *out_state, uint32_t out_state_size);
int32_t mc_native_campaign_day_music_advance(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint32_t callback_count, McCampaignDayMusicSnapshotV2 *out_state,
    uint32_t out_state_size);
int32_t mc_native_campaign_day_music_stop(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    McCampaignDayMusicSnapshotV2 *out_state, uint32_t out_state_size);
int32_t mc_native_campaign_day_music_end(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    McCampaignDayMusicSnapshotV2 *out_state, uint32_t out_state_size);
int32_t mc_native_campaign_day_indexed_frame_render(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    McCampaignDayIndexedFrameInfoV2 *out_info, uint32_t out_info_size);
/* Current qualified owner palette after native source effects. Does not render
 * or advance presentation; requires 768 bytes. out_written is zero on error. */
int32_t mc_native_campaign_palette_copy(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint8_t *rgb8_buffer, uint32_t rgb8_capacity, uint32_t *out_written);
int32_t mc_native_campaign_day_indexed_frame_copy(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint8_t *index_buffer, uint32_t index_capacity,
    uint8_t *palette_buffer, uint32_t palette_capacity,
    uint32_t *out_index_written, uint32_t *out_palette_written);
/* Source painter-order ranks for the committed terrain frame: 320*200 pixels
 * and 256*256 world tiles, indexed y*256+x. Capacities/counts are u16 elements.
 * Zero means no terrain/no submitted cell; equal ranks keep the sprite. */
/* Retained source scene before temporal blend and HUD. Copy never renders.
 * source_sprites_composited is 1 when all source sprite passes are included.
 * Output metadata/counts are zero on failure; buffers must not overlap. */
int32_t mc_native_campaign_scene_frame_copy(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint8_t *indices, uint32_t capacity, uint32_t *out_written,
    uint64_t *out_revision, uint8_t *out_blur_mode, uint8_t *out_use_exit_tables,
    uint8_t *out_source_sprites_composited);
int32_t mc_native_campaign_cave_occlusion_copy(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint16_t *terrain_orders, uint32_t terrain_capacity,
    uint16_t *cell_orders, uint32_t cell_capacity,
    uint32_t *out_terrain_written, uint32_t *out_cell_written);
int32_t mc_native_campaign_minimap_state(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    McCampaignMinimapStateV2 *out_state, uint32_t out_state_size);
/* 64x64 source transparent-terrain admission bytes, each zero or one.
 * A short buffer receives no bytes; out_length receives the required size. */
int32_t mc_native_campaign_minimap_terrain_coverage_copy(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint8_t *buffer, uint32_t capacity, uint32_t *out_length);
/* Original split map: opaque 320*200 scene, 191*200 map coordinates and a
 * real 128*200 world viewport. Capacities are element counts. */
int32_t mc_native_campaign_world_map_copy(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint8_t *indices, uint32_t index_capacity,
    uint8_t *palette, uint32_t palette_capacity,
    McCampaignMinimapEntityV2 *entities, uint32_t entity_capacity,
    McCampaignMinimapMarkV2 *marks, uint32_t mark_capacity,
    McCampaignMinimapStateV2 *out_state, uint32_t out_state_size);
int32_t mc_native_campaign_world_map_labels_json(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint8_t *buffer, uint32_t capacity, uint32_t *out_length);
/* UTF-8 mc2-campaign-minimap-labels/v1, from the same committed view. */
int32_t mc_native_campaign_minimap_labels_json(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint8_t *buffer, uint32_t capacity, uint32_t *out_length);

int32_t mc_native_campaign_minimap_entities_copy(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint32_t start_ordinal, McCampaignMinimapEntityV2 *buffer,
    uint32_t capacity, uint32_t element_size, uint32_t *out_written);
int32_t mc_native_campaign_minimap_marks_copy(
    uint64_t handle, uint64_t generation, uint64_t expected_tick,
    uint32_t start_ordinal, McCampaignMinimapMarkV2 *buffer,
    uint32_t capacity, uint32_t element_size, uint32_t *out_written);
int32_t mc_native_campaign_session_step(
    uint64_t handle, const McCampaignStepInputV2 *input,
    McCampaignStepSnapshotV2 *out_snapshot, uint32_t out_snapshot_size,
    McCampaignEventV2 *events, uint32_t event_capacity,
    uint32_t event_element_size, uint32_t *out_event_count);
/* Generic descriptor-backed observation bridges. Existing named Level 2
 * event and Day-frame functions remain compatibility adapters. The current
 * Day producer reports zero provenance bytes and incomplete compositor flags. */
int32_t mc_native_campaign_events_copy_since(
    uint64_t handle, const McEventQueryV2 *query,
    McEventV2 *buffer, uint32_t capacity, uint32_t element_size,
    McEventBatchV2 *out_batch, uint32_t out_batch_size);
/* Same journal rows and cursor for display consumers. state_hash is zero. */
int32_t mc_native_campaign_presentation_events_copy_since_v1(
    uint64_t handle, const McEventQueryV2 *query,
    McEventV2 *buffer, uint32_t capacity, uint32_t element_size,
    McEventBatchV2 *out_batch, uint32_t out_batch_size);
int32_t mc_native_campaign_presentation_frame_copy(
    uint64_t handle, const McPresentationFrameQueryV2 *query,
    uint8_t *index_buffer, uint32_t index_capacity,
    uint8_t *provenance_buffer, uint32_t provenance_capacity,
    McPresentationFrameInfoV2 *out_info, uint32_t out_info_size);
int32_t mc_native_campaign_world_info(
    uint64_t handle, McCampaignWorldInfoV2 *out_info, uint32_t out_info_size);
int32_t mc_native_campaign_terrain_state(
    uint64_t handle, uint64_t generation,
    McCampaignTerrainStateV2 *out_state, uint32_t out_state_size);
int32_t mc_native_campaign_terrain_plane_length(
    uint64_t handle, uint64_t generation, uint32_t kind, uint32_t *out_count);
int32_t mc_native_campaign_terrain_plane_copy_u8(
    uint64_t handle, uint64_t generation, uint32_t kind,
    uint8_t *buffer, uint32_t capacity, uint32_t *out_written);
int32_t mc_native_campaign_terrain_entity_indices_copy(
    uint64_t handle, uint64_t generation, int16_t *buffer,
    uint32_t capacity, uint32_t *out_written);
int32_t mc_native_campaign_player_count(uint64_t handle, uint32_t *out_count);
int32_t mc_native_campaign_objective_count(uint64_t handle, uint32_t *out_count);
int32_t mc_native_campaign_entity_count(uint64_t handle, uint32_t *out_count);
int32_t mc_native_campaign_players_copy(
    uint64_t handle, uint32_t start_slot, McCampaignPlayerSnapshotV2 *buffer,
    uint32_t capacity, uint32_t element_size, uint32_t *out_written);
int32_t mc_native_campaign_objectives_copy(
    uint64_t handle, uint32_t start_slot, McObjectiveSnapshotV2 *buffer,
    uint32_t capacity, uint32_t element_size, uint32_t *out_written);
int32_t mc_native_campaign_objective_stage_state(
    uint64_t handle, uint64_t generation, uint8_t objective_slot,
    uint8_t stage_slot, McCampaignObjectiveStageSnapshotV2 *out_state,
    uint32_t out_state_size);
int32_t mc_native_campaign_entities_copy(
    uint64_t handle, uint32_t start_index, McCampaignEntitySnapshotV2 *buffer,
    uint32_t capacity, uint32_t element_size, uint32_t *out_written);
/* Additive typed Level 2 Goat rows.  This does not alter the legacy
 * mc_native_goats_copy Level 1 contract. */
int32_t mc_native_campaign_goats_copy(
    uint64_t handle, uint64_t generation, uint32_t start_ordinal,
    McCampaignGoatSnapshotV2 *buffer, uint32_t capacity, uint32_t element_size,
    McGoatBatchV2 *out_batch, uint32_t out_batch_size);
int32_t mc_native_campaign_goat_damage_submit(
    uint64_t handle, uint64_t generation, uint16_t target_entity_index,
    int32_t damage, uint16_t attacker_entity_index);
int32_t mc_native_campaign_spell_pickups_copy(
    uint64_t handle, uint64_t generation, uint32_t start_ordinal,
    McCampaignSpellPickupSnapshotV2 *buffer, uint32_t capacity,
    uint32_t element_size, McGoatBatchV2 *out_batch,
    uint32_t out_batch_size);

/* Additive typed Level 2 mana-sphere/carrier rows.  The existing snapshot
 * layouts remain sealed Level 1-compatible records; these batch headers bind
 * a paged copy to one Level 2 campaign generation/tick/hash. */
typedef McGoatBatchV2 McCampaignManaBatchV2;

int32_t mc_native_campaign_mana_spheres_copy(
    uint64_t handle, uint64_t generation, uint32_t start_ordinal,
    McManaSphereSnapshotV2 *buffer, uint32_t capacity, uint32_t element_size,
    McCampaignManaBatchV2 *out_batch, uint32_t out_batch_size);
int32_t mc_native_campaign_mana_carriers_copy(
    uint64_t handle, uint64_t generation, uint32_t start_ordinal,
    McManaCarrierSnapshotV2 *buffer, uint32_t capacity, uint32_t element_size,
    McCampaignManaBatchV2 *out_batch, uint32_t out_batch_size);

int32_t mc_native_campaign_economy_events(
    uint64_t handle, McCampaignEconomyEventV2 *events,
    uint32_t event_capacity, uint32_t event_element_size,
    uint32_t *out_event_count);
int32_t mc_native_campaign_authored_group_events(
    uint64_t handle, McCampaignAuthoredGroupEventV2 *events,
    uint32_t event_capacity, uint32_t event_element_size,
    uint32_t *out_event_count);
int32_t mc_native_campaign_goat_events(
    uint64_t handle, McCampaignGoatEventV2 *events,
    uint32_t event_capacity, uint32_t event_element_size,
    uint32_t *out_event_count);

#ifdef __cplusplus
}
#endif

#endif /* MC_SIM_CAMPAIGN_H */
