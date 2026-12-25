//! Bedrock packet ids (gophertunnel numbering, protocol 2259) and small encoders.
#![allow(dead_code)] // full id table kept for reference

use crate::net::buf::Put;
use uuid::Uuid;

pub const LOGIN: u32 = 1;
pub const PLAY_STATUS: u32 = 2;
pub const DISCONNECT: u32 = 5;
pub const SERVER_TO_CLIENT_HANDSHAKE: u32 = 3;
pub const CLIENT_TO_SERVER_HANDSHAKE: u32 = 4;
pub const RESOURCE_PACKS_INFO: u32 = 6;
pub const RESOURCE_PACK_STACK: u32 = 7;
pub const RESOURCE_PACK_CLIENT_RESPONSE: u32 = 8;
pub const TEXT: u32 = 9;
pub const SET_TIME: u32 = 10;
pub const START_GAME: u32 = 11;
pub const ADD_PLAYER: u32 = 12;
pub const ADD_ACTOR: u32 = 13;
pub const ADD_ITEM_ACTOR: u32 = 15;
pub const TAKE_ITEM_ACTOR: u32 = 17;
pub const TRANSFER: u32 = 85;
pub const PLAY_SOUND: u32 = 86;
pub const SUB_CLIENT_LOGIN: u32 = 94;
pub const CLIENT_START_ITEM_COOLDOWN: u32 = 176;
pub const REMOVE_ACTOR: u32 = 14;
pub const SET_ACTOR_LINK: u32 = 41;
pub const MOVE_ACTOR_ABSOLUTE: u32 = 18;
pub const MOVE_PLAYER: u32 = 19;
pub const UPDATE_BLOCK: u32 = 21;
pub const UPDATE_BLOCK_SYNCED: u32 = 110;
pub const UPDATE_SUB_CHUNK_BLOCKS: u32 = 172;
pub const ADD_PAINTING: u32 = 22;
pub const LEVEL_EVENT: u32 = 25;
pub const ACTOR_EVENT: u32 = 27;
/// A command block's (or command block minecart's) screen was confirmed.
pub const COMMAND_BLOCK_UPDATE: u32 = 78;
pub const STRUCTURE_BLOCK_UPDATE: u32 = 90;
pub const STRUCTURE_TEMPLATE_DATA_REQUEST: u32 = 132;
pub const STRUCTURE_TEMPLATE_DATA_RESPONSE: u32 = 133;
pub const MOB_EFFECT: u32 = 28;
pub const UPDATE_ATTRIBUTES: u32 = 29;
pub const INVENTORY_TRANSACTION: u32 = 30;
pub const MOB_EQUIPMENT: u32 = 31;
pub const MOB_ARMOUR_EQUIPMENT: u32 = 32;
pub const INTERACT: u32 = 33;
pub const BLOCK_PICK_REQUEST: u32 = 34;
pub const ACTOR_PICK_REQUEST: u32 = 35;
pub const PLAYER_ACTION: u32 = 36;
pub const SET_ACTOR_DATA: u32 = 39;
pub const SET_ACTOR_MOTION: u32 = 40;
pub const MOVE_ACTOR_DELTA: u32 = 111;
pub const RESPAWN: u32 = 45;
pub const CHANGE_DIMENSION: u32 = 61;
pub const DIMENSION_DATA: u32 = 180;
pub const STOP_SOUND: u32 = 87;
pub const UPDATE_SOUND: u32 = 348;
pub const RECORD_STARTED: u32 = 352;
pub const SHOW_CREDITS: u32 = 75;
pub const SERVERBOUND_LOADING_SCREEN: u32 = 312;
pub const CONTAINER_OPEN: u32 = 46;
pub const UPDATE_TRADE: u32 = 80;
pub const UPDATE_EQUIP: u32 = 81;
pub const CONTAINER_CLOSE: u32 = 47;
pub const CRAFTING_DATA: u32 = 52;
pub const GAME_RULES_CHANGED: u32 = 72;
pub const CLIENTBOUND_MAP_ITEM_DATA: u32 = 67;
pub const MAP_INFO_REQUEST: u32 = 68;
pub const POSITION_TRACKING_DB_SERVER_BROADCAST: u32 = 153;
pub const POSITION_TRACKING_DB_CLIENT_REQUEST: u32 = 154;
pub const BLOCK_EVENT: u32 = 26;
pub const BLOCK_ACTOR_DATA: u32 = 56;
pub const PLAYER_TOGGLE_CRAFTER_SLOT_REQUEST: u32 = 306;
pub const LEVEL_SOUND_EVENT: u32 = 123;
pub const LEVEL_EVENT_GENERIC: u32 = 124;
pub const PLAYER_HOT_BAR: u32 = 48;
pub const INVENTORY_CONTENT: u32 = 49;
pub const CONTAINER_SET_DATA: u32 = 51;
pub const INVENTORY_SLOT: u32 = 50;
pub const ANIMATE: u32 = 44;
/// Plays an animation of the client's on an actor (`held`, armour stands' heads).
pub const ANIMATE_ENTITY: u32 = 158;
pub const EMOTE: u32 = 138;
/// The emotes a player has at hand, by their UUIDs.
pub const EMOTE_LIST: u32 = 152;
/// `EMOTE`: the server says it, so others play it.
pub const EMOTE_SERVER_SIDE: u8 = 1;
/// `EMOTE`: no line in the chat about it.
pub const EMOTE_MUTE_CHAT: u8 = 2;
/// What `ANIMATE` says a swing is for (absent for nothing in particular).
const SWING_SOURCES: [&str; 9] = ["none", "build", "mine", "interact", "attack", "useitem", "throwitem", "dropitem", "event"];
/// The swing source a client named, if there is such a one.
pub fn swing_source(name: &str) -> &'static str {
    SWING_SOURCES.into_iter().find(|s| *s == name).unwrap_or("")
}
pub const LEVEL_CHUNK: u32 = 58;
pub const SET_DIFFICULTY: u32 = 60;
pub const SET_COMMANDS_ENABLED: u32 = 59;
pub const SYNC_WORLD_CLOCKS: u32 = 344;
pub const SET_PLAYER_GAME_TYPE: u32 = 62;
/// The settings screen of the pause menu: the game mode of newcomers, a game rule as a command,
/// what a player is allowed.
pub const SET_DEFAULT_GAME_TYPE: u32 = 105;
pub const SETTINGS_COMMAND: u32 = 140;
/// The player looks at the game's settings, where the server can have a page: a form.
pub const SERVER_SETTINGS_REQUEST: u32 = 102;
pub const SERVER_SETTINGS_RESPONSE: u32 = 103;
pub const REQUEST_PERMISSIONS: u32 = 185;
/// A client asks to use an ability; only flying is asked for.
pub const REQUEST_ABILITY: u32 = 184;
pub const ASKED_FLYING: i32 = 9;
pub const PLAYER_LIST: u32 = 63;
pub const PLAYER_SKIN: u32 = 93;
pub const REQUEST_CHUNK_RADIUS: u32 = 69;
pub const CHUNK_RADIUS_UPDATED: u32 = 70;
pub const COMMAND_REQUEST: u32 = 77;
pub const MODAL_FORM_REQUEST: u32 = 100;
pub const MODAL_FORM_RESPONSE: u32 = 101;
pub const CLIENTBOUND_CLOSE_FORM: u32 = 310;
pub const SET_LOCAL_PLAYER_AS_INITIALISED: u32 = 113;
pub const NETWORK_STACK_LATENCY: u32 = 115;
pub const SPAWN_PARTICLE_EFFECT: u32 = 118;
pub const NETWORK_CHUNK_PUBLISHER_UPDATE: u32 = 121;
pub const BIOME_DEFINITION_LIST: u32 = 122;
/// The land clients keep (`parts.rs`): that they do, what they lack of it, and that.
pub const CLIENT_CACHE_STATUS: u32 = 129;
pub const ON_SCREEN_TEXTURE_ANIMATION: u32 = 130;
pub const CLIENT_CACHE_BLOB_STATUS: u32 = 135;
pub const CLIENT_CACHE_MISS_RESPONSE: u32 = 136;
pub const COMPLETED_USING_ITEM: u32 = 142;
pub const UNLOCKED_RECIPES: u32 = 199;
pub const NETWORK_SETTINGS: u32 = 143;
pub const PLAYER_AUTH_INPUT: u32 = 144;
pub const CREATIVE_CONTENT: u32 = 145;
pub const ITEM_STACK_REQUEST: u32 = 147;
pub const PACKET_VIOLATION_WARNING: u32 = 156;
pub const ITEM_STACK_RESPONSE: u32 = 148;
/// Dynamic containers (bundles) the client may forget.
pub const CONTAINER_REGISTRY_CLEANUP: u32 = 317;
pub const MOVEMENT_EFFECT: u32 = 318;
pub const PLAYER_ENCHANT_OPTIONS: u32 = 146;
pub const DEATH_INFO: u32 = 189;
pub const TOAST_REQUEST: u32 = 186;
pub const UPDATE_ABILITIES: u32 = 187;
pub const UPDATE_ADVENTURE_SETTINGS: u32 = 188;
/// The fogs in force, by name (an empty list: only the biome's own).
pub const CAMERA_SHAKE: u32 = 159;
pub const PLAYER_FOG: u32 = 160;
pub const ITEM_REGISTRY: u32 = 162;
/// AvailableActorIdentifiers: the entity types the client knows (sent only when plugin
/// models add their own).
pub const AVAILABLE_ACTOR_IDENTIFIERS: u32 = 119;
pub const CAMERA_PRESETS: u32 = 198;
/// SyncActorProperty: one entity type's property definitions.
pub const SYNC_ACTOR_PROPERTY: u32 = 165;
pub const RESOURCE_PACK_DATA_INFO: u32 = 82;
pub const RESOURCE_PACK_CHUNK_DATA: u32 = 83;
pub const RESOURCE_PACK_CHUNK_REQUEST: u32 = 84;
pub const REQUEST_NETWORK_SETTINGS: u32 = 193;
// Bedrock has no packet ids 200-299: the numbering jumps from 199 to 300.
pub const JIGSAW_STRUCTURE_DATA: u32 = 313;
pub const VOXEL_SHAPES: u32 = 337;
pub const OPEN_SIGN: u32 = 303;
/// Which of the player's own controls the client leaves alone, as one bit each.
pub const UPDATE_CLIENT_INPUT_LOCKS: u32 = 196;
pub const CAMERA_INSTRUCTION: u32 = 300;
pub const TRIM_DATA: u32 = 302;
pub const SET_HUD: u32 = 308;
pub const CAMERA_AIM_ASSIST: u32 = 316;
pub const CAMERA_AIM_ASSIST_PRESETS: u32 = 320;
pub const CONTROL_SCHEME_SET: u32 = 327;
pub const CAMERA_SPLINE: u32 = 338;
pub const PLAYER_LOCATION: u32 = 326;
pub const LOCATOR_BAR: u32 = 341;
pub const BOOK_EDIT: u32 = 97;
pub const LECTERN_UPDATE: u32 = 125;

pub const PLAY_STATUS_LOGIN_SUCCESS: i32 = 0;
pub const PLAY_STATUS_FAILED_CLIENT: i32 = 1;
pub const PLAY_STATUS_FAILED_SERVER: i32 = 2;
pub const PLAY_STATUS_PLAYER_SPAWN: i32 = 3;

// `UPDATE_CLIENT_INPUT_LOCKS`:
/// The walking keys and the stick (`lateral_movement` of `/inputpermission`), by the numbers
/// Mojang's Bedrock server sends.
pub const LOCK_WALK: u32 = 1 << 4;
pub const LOCK_JUMP: u32 = 1 << 6;

/// PlayerAuthInput flag bits we care about.
pub const INPUT_SNEAKING: u32 = 8;
/// `SprintDown`: the key itself, held.
pub const INPUT_SPRINT_DOWN: u32 = 4;
pub const INPUT_START_SPRINTING: u32 = 25;
pub const INPUT_STOP_SPRINTING: u32 = 26;
pub const INPUT_MISSED_SWING: u32 = 39;
pub const INPUT_START_GLIDING: u32 = 32;
pub const INPUT_STOP_GLIDING: u32 = 33;
pub const INPUT_START_FLYING: u32 = 42;
pub const INPUT_STOP_FLYING: u32 = 43;
/// The jump key or button is held.
pub const INPUT_JUMP_DOWN: u32 = 3;
pub const INPUT_UP: u32 = 10;
pub const INPUT_CLIENT_PREDICTED_VEHICLE: u32 = 45;
pub const INPUT_JUMP_CURRENT_RAW: u32 = 61;
pub const INPUT_PADDLE_LEFT: u32 = 46;
pub const INPUT_PADDLE_RIGHT: u32 = 47;
pub const INPUT_VERTICAL_COLLISION: u32 = 50;
/// The first input after the client took a teleport (MovePlayer with mode reset).
pub const INPUT_HANDLED_TELEPORT: u32 = 37;
pub const INPUT_SWAP_OFFHAND: u32 = 65;
pub const INPUT_PERFORM_ITEM_INTERACTION: u32 = 34;
pub const INPUT_PERFORM_BLOCK_ACTIONS: u32 = 35;
pub const INPUT_PERFORM_ITEM_STACK_REQUEST: u32 = 36;
pub const INPUT_FLAG_COUNT: u32 = 66;

/// Container slot types (`ContainerSlotType`) named by item stack requests.
pub const SLOT_ANVIL_INPUT: u8 = 0;
pub const SLOT_ANVIL_MATERIAL: u8 = 1;
pub const SLOT_SMITHING_INPUT: u8 = 3;
pub const SLOT_SMITHING_MATERIAL: u8 = 4;
pub const SLOT_ARMOR: u8 = 6;
pub const SLOT_ENCHANTING_INPUT: u8 = 22;
pub const SLOT_ENCHANTING_MATERIAL: u8 = 23;
pub const SLOT_GRINDSTONE_INPUT: u8 = 50;
pub const SLOT_GRINDSTONE_ADDITIONAL: u8 = 51;
pub const SLOT_LOOM_INPUT: u8 = 41;
pub const SLOT_LOOM_DYE: u8 = 42;
pub const SLOT_LOOM_MATERIAL: u8 = 43;
pub const SLOT_CARTOGRAPHY_INPUT: u8 = 55;
pub const SLOT_CARTOGRAPHY_ADDITIONAL: u8 = 56;
pub const SLOT_STONECUTTER_INPUT: u8 = 53;
pub const SLOT_SMITHING_TEMPLATE: u8 = 61;
pub const SLOT_CRAFTER: u8 = 62;
pub const SLOT_BREWING_INPUT: u8 = 9;
pub const SLOT_BREWING_RESULT: u8 = 10;
pub const SLOT_BREWING_FUEL: u8 = 11;
pub const SLOT_FURNACE_FUEL: u8 = 24;
pub const SLOT_FURNACE_INGREDIENT: u8 = 25;
pub const SLOT_FURNACE_RESULT: u8 = 26;
pub const SLOT_BLAST_FURNACE_INGREDIENT: u8 = 45;
pub const SLOT_SMOKER_INGREDIENT: u8 = 46;
pub const SLOT_TRADE2_INGREDIENT_1: u8 = 47;
pub const SLOT_TRADE2_INGREDIENT_2: u8 = 48;
pub const SLOT_LEVEL_ENTITY: u8 = 7;
pub const SLOT_BEACON_PAYMENT: u8 = 8;
pub const SLOT_SHULKER_BOX: u8 = 30;
pub const SLOT_BARREL: u8 = 58;
pub const SLOT_COMBINED_INVENTORY: u8 = 12;
pub const SLOT_CRAFTING_INPUT: u8 = 13;
pub const SLOT_HORSE_EQUIP: u8 = 27;
pub const SLOT_HOTBAR: u8 = 28;
pub const SLOT_INVENTORY: u8 = 29;
pub const SLOT_OFFHAND: u8 = 34;
pub const SLOT_CURSOR: u8 = 59;
pub const SLOT_CREATED_OUTPUT: u8 = 60;

/// Window ids for InventoryContent / InventorySlot.
pub const WINDOW_INVENTORY: u32 = 0;
pub const WINDOW_OFFHAND: u32 = 119;
pub const WINDOW_ARMOUR: u32 = 120;
pub const WINDOW_UI: u32 = 124;

/// Entity metadata keys, types and flags.
pub const META_FLAGS: u32 = 0;
/// Other players' visible effects (packed ids).
pub const META_VISIBLE_EFFECTS: u32 = 131;
pub const META_VALUE: u32 = 15;
/// A falling block's block (runtime id), a mob's variant.
pub const META_VARIANT: u32 = 2;
/// The remaining fuse of primed TNT or a TNT minecart.
pub const META_FUSE_TIME: u32 = 55;
/// The container type metadata of a chest boat (its screen opens as a chest's).
pub const CONTAINER_CHEST_BOAT: u8 = 34;
/// The container type of horses, llamas, camels and nautiluses.
pub const CONTAINER_HORSE: u8 = 12;
/// The container type metadata of a chest minecart, a hopper minecart (their screens open as
/// a chest's and a hopper's) and a command block minecart (which is ContainerOpen's type for
/// a command block too).
pub const CONTAINER_MINECART_CHEST: u8 = 10;
pub const CONTAINER_MINECART_HOPPER: u8 = 11;
pub const CONTAINER_COMMAND_BLOCK: u8 = 16;
pub const META_T_BYTE: u32 = 0;
pub const META_T_I16: u32 = 1;
pub const META_T_I32: u32 = 2;
pub const META_T_F32: u32 = 3;
pub const META_T_STRING: u32 = 4;
pub const META_T_NBT: u32 = 5;
pub const META_T_POS: u32 = 6;
pub const META_T_I64: u32 = 7;
pub const META_T_VEC3: u32 = 8;
pub const FLAG_ON_FIRE: i64 = 0;
pub const FLAG_SNEAKING: i64 = 1;
pub const FLAG_SPRINTING: i64 = 3;
pub const FLAG_USING_ITEM: i64 = 4;
pub const FLAG_INVISIBLE: i64 = 5;
pub const FLAG_IGNITED: i64 = 10;
pub const FLAG_SHOW_NAME: i64 = 14;
pub const FLAG_FIRE_IMMUNE: i64 = 50;
pub const FLAG_NO_AI: i64 = 16;
pub const FLAG_CLIMB: i64 = 19;
pub const FLAG_GLIDING: i64 = 32;
pub const FLAG_BREATHING: i64 = 35;
pub const FLAG_HAS_COLLISION: i64 = 48;
pub const FLAG_HAS_GRAVITY: i64 = 49;
/// A riptide spin (`DAMAGE_NEARBY_MOBS`).
pub const FLAG_DAMAGE_NEARBY_MOBS: i64 = 56;

pub const ACTOR_EVENT_HURT: u8 = 2;
pub const ACTOR_EVENT_DEATH: u8 = 3;
pub const ACTOR_EVENT_FEED: u8 = 57;
pub const ACTOR_EVENT_KINETIC_DAMAGE_DEALT: u8 = 80;
pub const ACTOR_EVENT_TOTEM: u8 = 65;

pub const LEVEL_EVENT_DESTROY_BLOCK: i32 = 2001;
/// The same without the sound.
pub const LEVEL_EVENT_DESTROY_BLOCK_SILENTLY: i32 = 2021;
pub const LEVEL_EVENT_START_RAINING: i32 = 3001;
pub const LEVEL_EVENT_START_THUNDERSTORM: i32 = 3002;
pub const LEVEL_EVENT_STOP_RAINING: i32 = 3003;
pub const LEVEL_EVENT_STOP_THUNDERSTORM: i32 = 3004;
pub const LEVEL_EVENT_SOUND_TOTEM: i32 = 1052;
pub const LEVEL_EVENT_START_CRACK: i32 = 3600;
pub const LEVEL_EVENT_PARTICLES_EXPLOSION: i32 = 2025;
pub const LEVEL_EVENT_PARTICLE_BLOCK_EXPLOSION: i32 = 2026;
/// The gust of a breeze's wind charge.
pub const LEVEL_EVENT_BREEZE_WIND_EXPLOSION: i32 = 3610;
pub const LEVEL_EVENT_STOP_CRACK: i32 = 3601;
/// A new pace for cracks that are shown.
pub const LEVEL_EVENT_UPDATE_CRACK: i32 = 3602;

pub const ACTION_START_BREAK: i32 = 0;
pub const ACTION_ABORT_BREAK: i32 = 1;
pub const ACTION_CRACK_BREAK: i32 = 18;
pub const ACTION_PREDICT_DESTROY_BLOCK: i32 = 26;
/// Holding the button on to the next block (sent for the current one too, just before it breaks).
pub const ACTION_CONTINUE_DESTROY_BLOCK: i32 = 27;
/// LevelEvent: the particles of a punched block, plus the face (down, up, north, south, west,
/// east); the data is the whole block hash. (2014 packs the face into the id's top byte, which
/// only works with small runtime ids, not the hashes Flint uses.)
pub const LEVEL_EVENT_PARTICLE_PUNCH_BLOCK_DOWN: i32 = 3603;
/// The player pressed "Leave Bed" (PlayerAction, or a PlayerAuthInput block action).
pub const ACTION_STOP_SLEEPING: i32 = 6;
pub const ACTION_RESPAWN: i32 = 7;

pub trait BedrockPut: Put {
    fn b_uuid(&mut self, u: &Uuid) {
        let b = u.as_bytes();
        let mut lo: [u8; 8] = b[..8].try_into().unwrap();
        let mut hi: [u8; 8] = b[8..].try_into().unwrap();
        lo.reverse();
        hi.reverse();
        self.bytes(&lo);
        self.bytes(&hi);
    }
    fn block_pos(&mut self, x: i32, y: i32, z: i32) {
        self.zz32(x);
        self.zz32(y);
        self.zz32(z);
    }
    /// BlockPos where y is unsigned (UpdateBlock / NetworkChunkPublisherUpdate use the signed form too in
    /// recent versions; kept for clarity).
    fn vec3(&mut self, x: f32, y: f32, z: f32) {
        self.f32_le(x);
        self.f32_le(y);
        self.f32_le(z);
    }
}
impl BedrockPut for Vec<u8> {}

/// Ability bits (UpdateAbilities, AddPlayer): build, mine, doors and switches, open
/// containers, attack players and attack mobs, which every survival player has.
pub const ABILITY_SURVIVAL: u32 = 0x3f;
const ABILITY_BUILD_MINE: u32 = 0x03;
const ABILITY_INVULNERABLE: u32 = 1 << 8;
const ABILITY_FLYING: u32 = 1 << 9;
pub const ABILITY_MAY_FLY: u32 = 1 << 10;
const ABILITY_INSTABUILD: u32 = 1 << 11;
const ABILITY_NO_CLIP: u32 = 1 << 17;
/// What an operator has on top: operator commands and teleporting.
pub const ABILITY_OPERATOR: u32 = (1 << 6) | (1 << 7);
/// Every ability there is (up to vertical fly speed): a base layer sets them all, as BDS's does.
pub const ABILITY_ALL: u32 = (1 << 20) - 1;

/// The abilities of a Java game mode.
pub fn ability_values(java: u8) -> u32 {
    match java {
        1 => ABILITY_SURVIVAL | ABILITY_INVULNERABLE | ABILITY_MAY_FLY | ABILITY_INSTABUILD,
        2 => ABILITY_SURVIVAL & !ABILITY_BUILD_MINE,
        3 => ABILITY_INVULNERABLE | ABILITY_FLYING | ABILITY_MAY_FLY | ABILITY_NO_CLIP,
        _ => ABILITY_SURVIVAL,
    }
}

/// Those abilities with what a plugin gave: leave to fly, and being in the air.
pub fn with_flight(values: u32, f: &crate::game::Flight) -> u32 {
    let values = if f.allowed { values | ABILITY_MAY_FLY } else { values };
    if f.flying && values & ABILITY_MAY_FLY != 0 { values | ABILITY_FLYING } else { values }
}

/// Java game mode id to Bedrock game type.
pub fn game_type(java: u8) -> i32 {
    match java {
        1 => 1,
        2 => 2,
        3 => 6,
        _ => 0,
    }
}

#[cfg(test)]
mod ability_tests {
    use super::*;

    /// What BDS gives a survival player (values 63 in a layer that sets every ability), and
    /// creative's flight and instant breaking on top.
    #[test]
    fn game_mode_abilities() {
        assert_eq!(ability_values(0), 63);
        assert_eq!(ABILITY_ALL, 1_048_575);
        let creative = ability_values(1);
        assert_eq!(creative & 63, 63);
        assert!(creative & ABILITY_MAY_FLY != 0 && creative & ABILITY_INSTABUILD != 0);
        assert_eq!(ability_values(2) & ABILITY_BUILD_MINE, 0, "adventure players neither build nor mine");
        assert!(ability_values(3) & ABILITY_NO_CLIP != 0);
        // A plugin lets a survival player fly; one without leave stays on the ground.
        let mut f = crate::game::Flight { allowed: true, flying: true, speed: 2.0, ..Default::default() };
        assert_eq!(with_flight(ability_values(0), &f), ABILITY_SURVIVAL | ABILITY_MAY_FLY | ABILITY_FLYING);
        f.allowed = false;
        assert_eq!(with_flight(ability_values(0), &f), ABILITY_SURVIVAL);
        assert_eq!((f.wire_speed(), f.wire_walk()), (0.1, 0.1));
        f.still = true;
        assert_eq!((f.wire_speed(), f.wire_walk()), (0.0, 0.0));
    }
}

#[cfg(test)]
mod id_tests {
    /// Bedrock's packet ids skip 200-299 (gophertunnel's table restarts at `iota + 101`): an id
    /// there is a typo the game treats as some other packet, or ignores.
    #[test]
    fn no_packet_id_in_the_gap() {
        let src = include_str!("packets.rs");
        let table = &src[..src.find("pub const PLAY_STATUS_LOGIN_SUCCESS").expect("end of the id table")];
        let mut ids = 0;
        for line in table.lines() {
            let Some(rest) = line.strip_prefix("pub const ") else { continue };
            let Some((name, value)) = rest.split_once(": u32 = ") else { continue };
            let id: u32 = value.trim_end_matches(';').parse().expect("packet id");
            assert!(!(200..300).contains(&id), "{name} = {id} is in Bedrock's unused id range 200-299");
            ids += 1;
        }
        assert!(ids > 50, "only {ids} packet ids found");
        assert_eq!((super::JIGSAW_STRUCTURE_DATA, super::VOXEL_SHAPES), (313, 337));
    }
}
