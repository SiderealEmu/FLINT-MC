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
pub const REMOVE_ACTOR: u32 = 14;
pub const MOVE_ACTOR_ABSOLUTE: u32 = 18;
pub const MOVE_PLAYER: u32 = 19;
pub const UPDATE_BLOCK: u32 = 21;
pub const INVENTORY_TRANSACTION: u32 = 30;
pub const ANIMATE: u32 = 44;
pub const LEVEL_CHUNK: u32 = 58;
pub const PLAYER_LIST: u32 = 63;
pub const REQUEST_CHUNK_RADIUS: u32 = 69;
pub const CHUNK_RADIUS_UPDATED: u32 = 70;
pub const COMMAND_REQUEST: u32 = 77;
pub const SET_LOCAL_PLAYER_AS_INITIALISED: u32 = 113;
pub const NETWORK_CHUNK_PUBLISHER_UPDATE: u32 = 121;
pub const BIOME_DEFINITION_LIST: u32 = 122;
pub const NETWORK_SETTINGS: u32 = 143;
pub const PLAYER_AUTH_INPUT: u32 = 144;
pub const CREATIVE_CONTENT: u32 = 145;
pub const ITEM_REGISTRY: u32 = 162;
pub const REQUEST_NETWORK_SETTINGS: u32 = 193;
pub const JIGSAW_STRUCTURE_DATA: u32 = 213;
pub const VOXEL_SHAPES: u32 = 237;

pub const PLAY_STATUS_LOGIN_SUCCESS: i32 = 0;
pub const PLAY_STATUS_FAILED_CLIENT: i32 = 1;
pub const PLAY_STATUS_FAILED_SERVER: i32 = 2;
pub const PLAY_STATUS_PLAYER_SPAWN: i32 = 3;

/// PlayerAuthInput flag bits we care about.
pub const INPUT_SNEAKING: u32 = 8;
pub const INPUT_START_SPRINTING: u32 = 25;
pub const INPUT_STOP_SPRINTING: u32 = 26;
pub const INPUT_MISSED_SWING: u32 = 39;
pub const INPUT_VERTICAL_COLLISION: u32 = 50;
pub const INPUT_SWAP_OFFHAND: u32 = 65;
pub const INPUT_PERFORM_ITEM_INTERACTION: u32 = 34;
pub const INPUT_PERFORM_BLOCK_ACTIONS: u32 = 35;
pub const INPUT_PERFORM_ITEM_STACK_REQUEST: u32 = 36;
pub const INPUT_FLAG_COUNT: u32 = 66;

pub const ACTION_START_BREAK: i32 = 0;
pub const ACTION_ABORT_BREAK: i32 = 1;
pub const ACTION_CRACK_BREAK: i32 = 18;
pub const ACTION_PREDICT_DESTROY_BLOCK: i32 = 26;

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

/// Java game mode id to Bedrock game type.
pub fn game_type(java: u8) -> i32 {
    match java {
        1 => 1,
        2 => 2,
        3 => 6,
        _ => 0,
    }
}
