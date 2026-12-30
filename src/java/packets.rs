//! Java 26.4.1 packet ids (from the vanilla data generator's `packets.json`) and
//! payload encoders for the packets Flint sends.

use crate::net::buf::Put;
use uuid::Uuid;

#[allow(dead_code)]
pub mod cb {
    // status
    pub const STATUS_RESPONSE: i32 = 0;
    pub const PONG_RESPONSE: i32 = 1;
    // login
    pub const LOGIN_DISCONNECT: i32 = 0;
    pub const KEY: i32 = 1;
    pub const LOGIN_FINISHED: i32 = 2;
    pub const SETUP_COMPRESSION: i32 = 3;
    pub const APPLY_OPTIONS: i32 = 6;
    // configuration
    pub const CFG_CUSTOM_PAYLOAD: i32 = 1;
    pub const CFG_DISCONNECT: i32 = 2;
    pub const CFG_FINISH: i32 = 3;
    pub const CFG_KEEP_ALIVE: i32 = 4;
    pub const CFG_UPDATE_ENABLED_FEATURES: i32 = 13;
    pub const CFG_UPDATE_TAGS: i32 = 14;
    pub const CFG_SELECT_KNOWN_PACKS: i32 = 15;
    pub const CFG_RESOURCE_PACK_POP: i32 = 8;
    pub const CFG_RESOURCE_PACK_PUSH: i32 = 9;
    pub const CFG_REGISTRY_DATA: i32 = 7;
    pub const CFG_SERVER_LINKS: i32 = 17;
    pub const CFG_CODE_OF_CONDUCT: i32 = 20;
    // play
    pub const BUNDLE_DELIMITER: i32 = 0;
    pub const ADD_ENTITY: i32 = 1;
    pub const ADD_ENTITY_MOTION: i32 = 2;
    pub const ADD_TRANSIENT_BLOCK: i32 = 38;
    pub const ANIMATE: i32 = 3;
    pub const AWARD_STATS: i32 = 4;
    pub const BLOCK_CHANGED_ACK: i32 = 5;
    pub const BLOCK_DESTRUCTION: i32 = 6;
    pub const BLOCK_EVENT: i32 = 8;
    pub const BLOCK_UPDATE: i32 = 9;
    pub const SECTION_BLOCKS_UPDATE: i32 = 87;
    pub const BLOCK_ENTITY_DATA: i32 = 7;
    pub const SOUND_ENTITY: i32 = 119;
    pub const SOUND: i32 = 120;
    pub const START_CONFIGURATION: i32 = 121;
    pub const EXPLODE: i32 = 37;
    pub const CHANGE_DIFFICULTY: i32 = 11;
    pub const GAME_RULE_VALUES: i32 = 41;
    pub const TAG_QUERY: i32 = 127;
    pub const CHUNK_BATCH_FINISHED: i32 = 12;
    pub const CHUNK_BATCH_START: i32 = 13;
    pub const CONTAINER_CLOSE: i32 = 18;
    pub const CONTAINER_SET_CONTENT: i32 = 19;
    pub const CONTAINER_SET_DATA: i32 = 20;
    pub const CONTAINER_SET_SLOT: i32 = 21;
    pub const COOLDOWN: i32 = 23;
    pub const CUSTOM_PAYLOAD: i32 = 25;
    pub const DAMAGE_EVENT: i32 = 26;
    pub const DEBUG_BLOCK_VALUE: i32 = 27;
    pub const DEBUG_CHUNK_VALUE: i32 = 28;
    pub const DEBUG_ENTITY_VALUE: i32 = 29;
    pub const DEBUG_EVENT: i32 = 30;
    pub const DEBUG_SAMPLE: i32 = 31;
    pub const DISCONNECT: i32 = 33;
    pub const ENTITY_EVENT: i32 = 35;
    pub const ENTITY_POSITION_SYNC: i32 = 36;
    pub const FORGET_LEVEL_CHUNK: i32 = 39;
    pub const GAME_EVENT: i32 = 40;
    pub const SET_TIME: i32 = 116;
    pub const KEEP_ALIVE: i32 = 46;
    pub const LEVEL_CHUNK_WITH_LIGHT: i32 = 47;
    pub const LEVEL_EVENT: i32 = 48;
    pub const LIGHT_UPDATE: i32 = 50;
    pub const LOGIN: i32 = 51;
    pub const MAP_ITEM_DATA: i32 = 53;
    pub const MOVE_VEHICLE: i32 = 59;
    pub const MERCHANT_OFFERS: i32 = 54;
    pub const MOUNT_SCREEN_OPEN: i32 = 43;
    pub const OPEN_SCREEN: i32 = 61;
    pub const PLACE_GHOST_RECIPE: i32 = 65;
    pub const PLAYER_ABILITIES: i32 = 66;
    pub const PLAYER_COMBAT_END: i32 = 68;
    pub const PLAYER_COMBAT_ENTER: i32 = 69;
    pub const PLAYER_COMBAT_KILL: i32 = 70;
    pub const PLAYER_INFO_REMOVE: i32 = 71;
    pub const PLAYER_INFO_UPDATE: i32 = 72;
    pub const PLAYER_LOOK_AT: i32 = 73;
    pub const PING: i32 = 63;
    pub const PLAY_PONG_RESPONSE: i32 = 64;
    pub const LOW_DISK_SPACE_WARNING: i32 = 52;
    pub const SERVER_DATA: i32 = 89;
    pub const PLAYER_POSITION: i32 = 74;
    pub const PLAYER_ROTATION: i32 = 75;
    pub const RECIPE_BOOK_ADD: i32 = 76;
    pub const RECIPE_BOOK_REMOVE: i32 = 77;
    pub const RECIPE_BOOK_SETTINGS: i32 = 78;
    pub const REMOVE_ENTITIES: i32 = 79;
    pub const RESPAWN: i32 = 85;
    pub const SET_CHUNK_CACHE_CENTER: i32 = 97;
    pub const SET_CHUNK_CACHE_RADIUS: i32 = 98;
    pub const SET_SIMULATION_DISTANCE: i32 = 114;
    pub const SET_CURSOR_ITEM: i32 = 99;
    pub const SET_DEFAULT_SPAWN_POSITION: i32 = 100;
    pub const SET_ENTITY_DATA: i32 = 102;
    pub const SET_ENTITY_MOTION: i32 = 104;
    pub const HURT_ANIMATION: i32 = 44;
    pub const SET_EQUIPMENT: i32 = 105;
    pub const SET_EXPERIENCE: i32 = 106;
    pub const SET_HEALTH: i32 = 107;
    pub const SET_HELD_SLOT: i32 = 108;
    pub const SET_PLAYER_INVENTORY: i32 = 111;
    pub const SWING_ANIMATION: i32 = 124;
    pub const SYSTEM_CHAT: i32 = 125;
    pub const PLAYER_CHAT: i32 = 67;
    pub const DISGUISED_CHAT: i32 = 34;
    pub const TAB_LIST: i32 = 126;
    pub const TAKE_ITEM_ENTITY: i32 = 128;
    pub const UPDATE_RECIPES: i32 = 137;
    pub const UPDATE_TAGS: i32 = 138;
    pub const UPDATE_MOB_EFFECT: i32 = 136;
    pub const UPDATE_ATTRIBUTES: i32 = 135;
    pub const REMOVE_MOB_EFFECT: i32 = 80;
    pub const BOSS_EVENT: i32 = 10;
    pub const CLEAR_TITLES: i32 = 15;
    pub const COMMAND_SUGGESTIONS: i32 = 16;
    pub const COMMANDS: i32 = 17;
    pub const RESET_SCORE: i32 = 81;
    pub const SET_ACTION_BAR_TEXT: i32 = 90;
    pub const SET_DISPLAY_OBJECTIVE: i32 = 101;
    pub const SET_OBJECTIVE: i32 = 109;
    pub const SET_PLAYER_TEAM: i32 = 112;
    pub const SET_SCORE: i32 = 113;
    pub const SET_SUBTITLE_TEXT: i32 = 115;
    pub const SET_TITLE_TEXT: i32 = 117;
    pub const SET_TITLES_ANIMATION: i32 = 118;
    pub const STOP_SOUND: i32 = 122;
    pub const TRANSFER: i32 = 133;
    pub const INITIALIZE_BORDER: i32 = 45;
    pub const SET_BORDER_CENTER: i32 = 91;
    pub const SET_BORDER_LERP_SIZE: i32 = 92;
    pub const SET_BORDER_SIZE: i32 = 93;
    pub const SET_BORDER_WARNING_DELAY: i32 = 94;
    pub const SET_BORDER_WARNING_DISTANCE: i32 = 95;
    pub const LEVEL_PARTICLES: i32 = 49;
    pub const SET_CAMERA: i32 = 96;
    pub const GAME_TEST_HIGHLIGHT_POS: i32 = 42;
    pub const TEST_INSTANCE_BLOCK_STATUS: i32 = 130;
    pub const CHUNKS_BIOMES: i32 = 14;
    pub const UPDATE_ADVANCEMENTS: i32 = 134;
    pub const SELECT_ADVANCEMENTS_TAB: i32 = 88;
    pub const WAYPOINT: i32 = 142;
    pub const CLEAR_DIALOG: i32 = 143;
    pub const SHOW_DIALOG: i32 = 144;
    pub const POST_EFFECTS: i32 = 84;
    pub const PLAY_RESOURCE_PACK_POP: i32 = 82;
    pub const PLAY_RESOURCE_PACK_PUSH: i32 = 83;
    pub const TICKING_STATE: i32 = 131;
    pub const TICKING_STEP: i32 = 132;
    pub const OPEN_SIGN_EDITOR: i32 = 62;
    pub const OPEN_BOOK: i32 = 60;
}

#[allow(dead_code)]
pub mod sb {
    // handshake
    pub const INTENTION: i32 = 0;
    // status
    pub const STATUS_REQUEST: i32 = 0;
    pub const PING_REQUEST: i32 = 1;
    // login
    pub const HELLO: i32 = 0;
    pub const KEY: i32 = 1;
    pub const LOGIN_QUERY_ANSWER: i32 = 2;
    pub const LOGIN_ACKNOWLEDGED: i32 = 3;
    pub const LOGIN_COOKIE_RESPONSE: i32 = 4;
    pub const OPTIONS_APPLIED: i32 = 5;
    // configuration
    pub const CFG_CLIENT_INFORMATION: i32 = 0;
    pub const CFG_COOKIE_RESPONSE: i32 = 1;
    pub const CFG_CUSTOM_PAYLOAD: i32 = 2;
    pub const CFG_FINISH: i32 = 3;
    pub const CFG_KEEP_ALIVE: i32 = 4;
    pub const CFG_SELECT_KNOWN_PACKS: i32 = 7;
    pub const CFG_RESOURCE_PACK: i32 = 6;
    pub const CFG_ACCEPT_CODE_OF_CONDUCT: i32 = 9;
    // play
    pub const ACCEPT_TELEPORTATION: i32 = 0;
    pub const ATTACK: i32 = 1;
    pub const INTERACT: i32 = 26;
    pub const CHAT_ACK: i32 = 6;
    pub const CHAT_COMMAND: i32 = 7;
    pub const CHAT_COMMAND_SIGNED: i32 = 8;
    pub const CUSTOM_CLICK_ACTION: i32 = 68;
    pub const COMMAND_SUGGESTION: i32 = 15;
    pub const CHAT: i32 = 9;
    pub const CHAT_SESSION_UPDATE: i32 = 10;
    pub const CHUNK_BATCH_RECEIVED: i32 = 11;
    pub const CLIENT_COMMAND: i32 = 12;
    pub const CLIENT_TICK_END: i32 = 13;
    pub const PONG: i32 = 45;
    pub const PLAY_RESOURCE_PACK: i32 = 50;
    pub const CLIENT_INFORMATION: i32 = 14;
    pub const CONFIGURATION_ACKNOWLEDGED: i32 = 16;
    pub const CONTAINER_BUTTON_CLICK: i32 = 17;
    pub const CONTAINER_CLICK: i32 = 18;
    pub const COOKIE_RESPONSE: i32 = 21;
    pub const CUSTOM_PAYLOAD: i32 = 22;
    pub const RENAME_ITEM: i32 = 49;
    pub const SELECT_TRADE: i32 = 52;
    pub const SEEN_ADVANCEMENTS: i32 = 51;
    pub const SET_BEACON: i32 = 53;
    pub const CONTAINER_SLOT_STATE_CHANGED: i32 = 20;
    pub const CONTAINER_CLOSE: i32 = 19;
    pub const DEBUG_SUBSCRIPTION_REQUEST: i32 = 23;
    pub const KEEP_ALIVE: i32 = 28;
    pub const MOVE_PLAYER_POS: i32 = 30;
    pub const MOVE_PLAYER_POS_ROT: i32 = 31;
    pub const MOVE_PLAYER_ROT: i32 = 32;
    pub const MOVE_PLAYER_STATUS_ONLY: i32 = 33;
    pub const MOVE_VEHICLE: i32 = 34;
    pub const PADDLE_BOAT: i32 = 35;
    pub const PICK_ITEM_FROM_BLOCK: i32 = 36;
    pub const PICK_ITEM_FROM_ENTITY: i32 = 37;
    pub const PLACE_RECIPE: i32 = 39;
    pub const PLAYER_ABILITIES: i32 = 40;
    pub const PLAYER_ACTION: i32 = 41;
    pub const PLAYER_COMMAND: i32 = 42;
    pub const PLAYER_INPUT: i32 = 43;
    pub const PLAYER_LOADED: i32 = 44;
    pub const PUNCH: i32 = 46;
    pub const RECIPE_BOOK_CHANGE_SETTINGS: i32 = 47;
    pub const RECIPE_BOOK_SEEN_RECIPE: i32 = 48;
    pub const SET_CARRIED_ITEM: i32 = 54;
    pub const SET_COMMAND_BLOCK: i32 = 55;
    pub const SET_COMMAND_MINECART: i32 = 56;
    pub const SET_CREATIVE_MODE_SLOT: i32 = 57;
    pub const SET_JIGSAW_BLOCK: i32 = 59;
    pub const SET_STRUCTURE_BLOCK: i32 = 60;
    pub const SET_TEST_BLOCK: i32 = 61;
    pub const TEST_INSTANCE_BLOCK_ACTION: i32 = 65;
    pub const JIGSAW_GENERATE: i32 = 27;
    pub const USE_ITEM_ON: i32 = 66;
    pub const BLOCK_ENTITY_TAG_QUERY: i32 = 2;
    pub const CHANGE_DIFFICULTY: i32 = 4;
    pub const CHANGE_GAME_MODE: i32 = 5;
    pub const ENTITY_TAG_QUERY: i32 = 25;
    pub const PLAY_PING_REQUEST: i32 = 38;
    pub const LOCK_DIFFICULTY: i32 = 29;
    pub const SET_GAME_RULE: i32 = 58;
    pub const SPECTATOR_ACTION: i32 = 63;
    pub const TELEPORT_TO_ENTITY: i32 = 64;
    pub const USE_ITEM: i32 = 67;
    pub const SIGN_UPDATE: i32 = 62;
    pub const EDIT_BOOK: i32 = 24;
    pub const BUNDLE_ITEM_SELECTED: i32 = 3;
}

pub trait JavaPut: Put {
    fn uuid(&mut self, u: &Uuid) {
        self.bytes(u.as_bytes())
    }
    fn block_pos(&mut self, x: i32, y: i32, z: i32) {
        let v = ((x as i64 & 0x3FF_FFFF) << 38) | ((z as i64 & 0x3FF_FFFF) << 12) | (y as i64 & 0xFFF);
        self.i64_be(v)
    }
    /// Vanilla `Vec3.LP_STREAM_CODEC` (`LpVec3`): a velocity packed into 6 bytes, plus a
    /// VarInt when the largest component is 4 or more.
    fn lp_vec3(&mut self, v: [f64; 3]) {
        const MAX: f64 = 1.7179869183E10;
        let s = |d: f64| if d.is_nan() { 0.0 } else { d.clamp(-MAX, MAX) };
        let (x, y, z) = (s(v[0]), s(v[1]), s(v[2]));
        let m = x.abs().max(y.abs()).max(z.abs());
        if m < 3.051944088384301E-5 {
            self.u8(0);
            return;
        }
        let scale = m.ceil() as i64;
        let cont = (scale & 3) != scale;
        let markers = if cont { (scale & 3) | 4 } else { scale };
        let pack = |d: f64| ((d * 0.5 + 0.5) * 32766.0).round() as i64;
        let sc = scale as f64;
        let v = markers | pack(x / sc) << 3 | pack(y / sc) << 18 | pack(z / sc) << 33;
        self.u8(v as u8);
        self.u8((v >> 8) as u8);
        self.i32_be((v >> 16) as i32);
        if cont {
            self.var((scale >> 2) as i32);
        }
    }
    /// Anonymous network NBT holding a translated text component.
    fn translate_nbt(&mut self, key: &str) {
        self.u8(0x0a);
        self.u8(0x08);
        self.u16_be(9);
        self.bytes(b"translate");
        self.u16_be(key.len() as u16);
        self.bytes(key.as_bytes());
        self.u8(0);
    }
    /// Anonymous network NBT holding a text with `§` codes.
    fn text_nbt(&mut self, s: &str) {
        // (Not the text's own bytes: Java writes letters beyond U+FFFF in another way.)
        let mut b = Vec::with_capacity(s.len() + 3);
        crate::text::Text::plain(s).write_java(&mut b);
        self.bytes(&b);
    }
}
impl JavaPut for Vec<u8> {}

pub fn unpack_block_pos(v: i64) -> (i32, i32, i32) {
    let x = (v >> 38) as i32;
    let z = ((v << 26) >> 38) as i32;
    let y = ((v << 52) >> 52) as i32;
    (x, y, z)
}

#[inline]
pub fn angle(deg: f32) -> u8 {
    crate::game::mob::track::pack_degrees(deg)
}

/// The status reply in vanilla's field order (`ServerStatus.CODEC`): fields that are empty or
/// false are left out, as vanilla does.
pub fn status_json(motd: &str, online: usize, max: usize, sample: Option<&[(Uuid, std::sync::Arc<str>)]>, favicon: Option<&str>, secure_chat: bool, contact: &str) -> String {
    let mut players = format!(r#"{{"max":{max},"online":{online}"#);
    if let Some(sample) = sample.filter(|s| !s.is_empty()) {
        let list: Vec<String> = sample.iter().map(|(id, name)| format!(r#"{{"id":"{}","name":{}}}"#, id.hyphenated(), serde_json::to_string(&**name).unwrap())).collect();
        players.push_str(&format!(r#","sample":[{}]"#, list.join(",")));
    }
    players.push('}');
    let mut json = format!(r#"{{"description":{},"players":{players},"version":{{"name":"{}","protocol":{}}}"#, crate::text::json(motd), super::VERSION_NAME, super::PROTOCOL);
    if let Some(icon) = favicon {
        json.push_str(&format!(r#","favicon":"data:image/png;base64,{icon}""#));
    }
    if secure_chat {
        json.push_str(r#","enforcesSecureChat":true"#);
    }
    if !contact.is_empty() {
        json.push_str(&format!(r#","contact":{}"#, serde_json::to_string(contact).unwrap()));
    }
    json.push('}');
    json
}

pub fn offline_uuid(name: &str) -> Uuid {
    // Same as vanilla: UUID v3 of "OfflinePlayer:<name>".
    let mut hash = md5(format!("OfflinePlayer:{name}").as_bytes());
    hash[6] = (hash[6] & 0x0f) | 0x30;
    hash[8] = (hash[8] & 0x3f) | 0x80;
    Uuid::from_bytes(hash)
}

/// Minimal MD5 (RFC 1321) used only for offline-mode UUIDs.
pub fn md5(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11,
        16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: [u32; 64] = std::array::from_fn(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32);
    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());
    for chunk in msg.chunks(64) {
        let m: [u32; 16] = std::array::from_fn(|i| u32::from_le_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap()));
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f2 = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f2.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    out[..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..].copy_from_slice(&d0.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn md5_known() {
        assert_eq!(md5(b"").iter().map(|b| format!("{b:02x}")).collect::<String>(), "d41d8cd98f00b204e9800998ecf8427e");
    }
    #[test]
    fn offline_uuid_matches_uuid_crate() {
        // uuid v3 with a nil namespace is MD5(name) with version/variant bits, same as Java's nameUUIDFromBytes.
        assert_eq!(offline_uuid("Notch").to_string(), "b50ad385-829d-3141-a216-7e7d7539ba7f");
    }
    /// What a plugin says to all is written as Java reads it, also when it is long or has emoji.
    #[test]
    fn texts_are_as_java_writes_them() {
        let nbt = |s: &str| {
            let mut b = Vec::new();
            b.text_nbt(s);
            b
        };
        assert_eq!(nbt("é!"), [8, 0, 3, 0xc3, 0xa9, b'!']);
        assert_eq!(nbt("\u{1f389}"), [8, 0, 6, 0xed, 0xa0, 0xbc, 0xed, 0xbe, 0x89]);
        assert_eq!(nbt(&"x".repeat(70_000))[..4], [8, 0xff, 0xff, b'x']);
    }
    #[test]
    fn block_pos_roundtrip() {
        let mut v = Vec::new();
        v.block_pos(-1234, -61, 98765);
        let n = i64::from_be_bytes(v[..8].try_into().unwrap());
        assert_eq!(unpack_block_pos(n), (-1234, -61, 98765));
    }
}
