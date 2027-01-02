//! The simulation loop: players, item entities and experience orbs, at vanilla's 20 ticks
//! per second while anyone is online.

use super::inventory::{self, mode};
use super::container::BlockInv;
use super::menu::{self, Menu, MenuKind, Store};
use super::recipe;
use super::item::ItemStack;
use super::physics::{self, Aabb};
use super::place::{self, Ctx};
use super::gameevent::GameEvent;
use super::envattr::{self, Attr, Now, Val};
use super::player::{self, Dig as DigState, Player, SeenBy, Using};
use super::Answers;
use super::*;
use crate::game::kind::{self, Kind};
use crate::data::blocks::{flag, registry};
use crate::data::generated as ids;
use crate::data::items::{self, block_extra, tags};
use crate::data::reloaded::ItemTag;
use crate::plugin::HealCause;
use crate::text::Text;
use crate::world::{ChunkPos, Near, World};
use containers::{Clock, Containers};
pub(crate) use commands::admin::{ELSEWHERE as LISTS_ELSEWHERE, admin_dir, server_list, server_lists};
pub(crate) use commands::admin::{date_secs, date_text, now_secs};
use rustc_hash::{FxHashMap, FxHashSet};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use apart::Baton;
pub mod arm;
mod ahead;
mod apart;
mod areas;
mod at_rest;
#[cfg(test)]
mod apart_tests;
#[cfg(test)]
mod at_rest_tests;
mod blocks_ahead;
mod away;
mod returning;
mod backups;
mod biome_looks;
mod history;
#[cfg(test)]
mod backup_tests;
#[cfg(test)]
mod history_tests;
mod cross_save;
mod source;
mod live_stats;
#[cfg(test)]
mod live_stats_tests;
#[cfg(test)]
mod replay_tests;
mod replays;
pub(in crate::game) mod watch;
#[cfg(test)]
mod cross_save_tests;
#[cfg(test)]
mod afar_tests;
#[cfg(test)]
mod away_tests;
mod beacon;
mod hives;
mod bonemeal;
mod books;
mod brush;
mod conduit;
mod creaking_heart;
mod demo;
mod block_events;
mod block_touch;
#[cfg(test)]
mod block_touch_tests;
mod coral;
#[cfg(test)]
mod springs_tests;
pub(in crate::game) mod springs;
mod bundle;
mod bookshelf;
mod cake;
mod clock;
pub mod cluster;
mod composter;
mod containers;
mod tickers;
mod flower_pot;
mod jukebox;
mod lectern;
mod land;
#[cfg(test)]
mod land_tests;
mod interact;
pub(super) mod equip;
mod mace;
mod many;
mod moments;
mod marked;
pub mod meal;
#[cfg(test)]
mod buried_tests;
#[cfg(test)]
mod many_tests;
mod mob_loot;
mod near;
pub(in crate::game) mod nook;
pub(super) mod spear;
mod ice;
pub(in crate::game) mod special_items;
#[cfg(test)]
mod special_items_tests;
pub(super) mod enchant_effects;
pub(super) mod enchant_fx;
pub(in crate::game) mod effect_ends;
#[cfg(test)]
mod effect_ends_tests;
#[cfg(test)]
mod enchant_effects_tests;
#[cfg(test)]
mod spear_tests;
#[cfg(test)]
mod spear_mob_tests;
#[cfg(test)]
mod mace_tests;
#[cfg(test)]
mod equip_tests;
mod item_use;
#[cfg(test)]
mod item_use_tests;
#[cfg(test)]
mod item_ways_tests;
mod pick;
#[cfg(test)]
mod pick_tests;
mod pot;
mod shelf;
#[cfg(test)]
mod storage_tests;
#[cfg(test)]
mod tickers_tests;
#[cfg(test)]
mod guess_tests;
#[cfg(test)]
mod books_tests;
#[cfg(test)]
mod brush_tests;
#[cfg(test)]
mod conduit_tests;
#[cfg(test)]
mod creaking_tests;
#[cfg(test)]
mod warden_tests;
#[cfg(test)]
mod bundle_tests;
#[cfg(test)]
mod interact_tests;
#[cfg(test)]
mod beacon_tests;
#[cfg(test)]
mod recipe_book_tests;
#[cfg(test)]
mod jukebox_tests;
#[cfg(test)]
mod plugin_bed_tests;
#[cfg(test)]
mod plugin_block_tests;
#[cfg(test)]
mod plugin_cut_tests;
#[cfg(test)]
mod plugin_door_tests;
mod plugin_effects;
mod plugin_mob_words;
pub(crate) use plugin_mob_words::before_the_start as plain_mob_words;
#[cfg(test)]
mod plugin_mob_words_tests;
#[cfg(test)]
mod plugin_effect_tests;
mod plugin_belongings;
mod plugin_tops;
pub(crate) use plugin_belongings::read_data;
mod plugin_bonuses;
#[cfg(test)]
mod plugin_bonus_tests;
mod plugin_fallen;
#[cfg(test)]
mod plugin_fallen_tests;
#[cfg(test)]
mod plugin_reload_tests;
#[cfg(test)]
mod plugin_fence_tests;
#[cfg(test)]
mod plugin_fixed_tests;
#[cfg(test)]
mod plugin_flat_tests;
#[cfg(test)]
mod plugin_hung_tests;
#[cfg(test)]
mod plugin_liquid_tests;
#[cfg(test)]
mod plugin_tool_tests;
#[cfg(test)]
mod plugin_trait_tests;
#[cfg(test)]
mod plugin_shield_tests;
#[cfg(test)]
mod plugin_host_tests;
#[cfg(test)]
mod plugin_name_tests;
#[cfg(test)]
mod plugin_command_tests;
#[cfg(test)]
mod plugin_config_tests;
#[cfg(test)]
mod plugin_news_tests;
#[cfg(test)]
mod plugin_night_tests;
#[cfg(test)]
mod plugin_potion_tests;
#[cfg(test)]
mod plugin_yield_tests;
#[cfg(test)]
mod plugin_word_tests;
#[cfg(test)]
mod plugin_world_tests;
#[cfg(test)]
mod own_rules_tests;
#[cfg(test)]
mod plugin_score_tests;
#[cfg(test)]
mod plugin_slot_tests;
#[cfg(test)]
mod plugin_player_tests;
#[cfg(test)]
mod plugin_screen_tests;
mod signs;
mod textfilter;
#[cfg(test)]
mod signs_tests;
mod environment;
mod player_blocks;
#[cfg(test)]
mod player_blocks_tests;
pub mod player_moves;
mod guard;
mod guard_moves;
mod guard_blows;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod player_moves_tests;
mod entity_save;
mod stacks;
#[cfg(test)]
mod entity_save_tests;
#[cfg(test)]
mod live_update_tests;
#[cfg(test)]
mod command_tests;
mod stance;
mod blast;
pub(in crate::game) mod explosion;
pub(in crate::game) mod falling;
mod precipitation;
pub(in crate::game) mod speleothem;
#[cfg(test)]
mod speleothem_tests;
#[cfg(test)]
mod environment_tests;
#[cfg(test)]
mod falling_tests;
#[cfg(test)]
mod explosion_tests;
mod scaffolding;
#[cfg(test)]
mod scaffolding_tests;
mod trample;
mod turtle_egg;
mod dried_ghast;
mod frogspawn;
#[cfg(test)]
mod dried_ghast_tests;
#[cfg(test)]
mod turtle_egg_tests;
#[cfg(test)]
mod trample_tests;
mod fire;
#[cfg(test)]
mod fire_tests;
mod flora;
mod growth;
mod buckets;
mod campfire;
pub(crate) mod commands;
mod dispenser;
mod effects;
mod fluids;
pub(super) mod hopper;
mod maps;
mod melee;
#[cfg(test)]
mod shot_tests;
#[cfg(test)]
mod hit_push_tests;
#[cfg(test)]
mod push_tests;
#[cfg(test)]
mod rare_tests;
#[cfg(test)]
mod turns_tests;
#[cfg(test)]
mod loot_tests;
#[cfg(test)]
mod mob_use_tests;
#[cfg(test)]
mod mob_fall_tests;
#[cfg(test)]
mod melee_tests;
mod moblist;
pub(in crate::game) mod tagged;
mod picture;
pub(in crate::game) mod sections;
mod mobs;
mod time;
mod around;
mod pistons;
mod pearl;
mod projectile;
pub(crate) mod elytra;
#[cfg(test)]
mod firework_tests;
#[cfg(test)]
mod fishing_tests;
#[cfg(test)]
mod mob_shot_tests;
#[cfg(test)]
mod eye_tests;
mod landing;
mod player_motion;
mod player_meets;
mod quiet;
#[cfg(test)]
mod quiet_tests;
#[cfg(test)]
mod player_motion_tests;
pub use player_motion::Chime;
pub(crate) use player_motion::splash_data;
#[cfg(test)]
mod border_tests;
#[cfg(test)]
mod landing_tests;
mod lightning;
#[cfg(test)]
mod lightning_tests;
mod shield;
#[cfg(test)]
mod shield_tests;
#[cfg(test)]
mod fireball_tests;
#[cfg(test)]
mod projectile_block_tests;
#[cfg(test)]
mod projectile_tests;
mod plants;
#[cfg(test)]
mod plants_tests;
#[cfg(test)]
mod growth_tests;
mod plugin_care;
mod plugin_reload;
mod plugin_config;
mod plugin_menu;
mod plugin_server_menu;
mod chat_buttons;
mod progress_screens;
mod dialogs;
#[cfg(test)]
mod dialog_tests;
#[cfg(test)]
mod plugin_client_tests;
#[cfg(test)]
mod plugin_menu_tests;
#[cfg(test)]
mod plugin_loop_tests;
mod plugin_commands;
mod plugin_duties;
pub mod plugin_fights;
#[cfg(test)]
mod plugin_duty_tests;
#[cfg(test)]
mod plugin_fight_tests;
mod plugin_doings;
mod plugin_drops;
#[cfg(test)]
mod plugin_doings_tests;
#[cfg(test)]
mod plugin_language_tests;
#[cfg(test)]
mod plugin_unnoticed_tests;
#[cfg(test)]
mod plugin_drop_tests;
mod plugin_items;
mod plugin_liquids;
mod plugin_machines;
mod plugin_drawings;
mod plugin_mirages;
mod plugin_creatures;
mod plugin_guard;
#[cfg(test)]
mod plugin_guard_tests;
mod plugin_marks;
#[cfg(test)]
mod plugin_mark_tests;
mod structure_shades;
#[cfg(test)]
mod structure_shade_tests;
#[cfg(test)]
mod plugin_drawing_tests;
#[cfg(test)]
mod plugin_mirage_tests;
mod plugin_languages;
mod plugin_names;
mod plugin_news;
mod plugin_perms;
mod plugin_counts;
mod plugin_sounds;
#[cfg(test)]
mod plugin_sound_tests;
mod plugin_potions;
mod plugin_plants;
#[cfg(test)]
mod plugin_mob_tests;
#[cfg(test)]
mod place_tests;
#[cfg(test)]
mod plugin_cue_tests;
#[cfg(test)]
mod plugin_shape_tests;
mod plugin_players;
pub(in crate::game) use plugin_players::OwnTime;
mod plugin_structures;
mod structure_clicks;
mod structure_shots;
mod structure_solids;
mod plugin_dragon;
mod plugin_poses;
mod plugin_spawning;
#[cfg(test)]
mod plugin_spawning_tests;
#[cfg(test)]
mod plugin_pose_tests;
pub use plugin_poses::Lid;
#[cfg(test)]
mod plugin_apart_tests;
#[cfg(test)]
mod structure_click_tests;
#[cfg(test)]
mod structure_shot_tests;
#[cfg(test)]
mod structure_solid_tests;
#[cfg(test)]
mod structure_way_tests;
mod structure_contents;
mod plugin_origins;
mod plugin_raids;
#[cfg(test)]
mod plugin_raid_tests;
#[cfg(test)]
mod plugin_claim_tests;
#[cfg(test)]
mod plugin_creature_tests;
mod plugin_reads;
mod plugin_rights;
#[cfg(test)]
mod plugin_rights_tests;
mod plugin_records;
mod plugin_npcs;
mod plugin_trades;
#[cfg(test)]
mod plugin_trade_tests;
#[cfg(test)]
mod plugin_disguise_tests;
#[cfg(test)]
mod plugin_npc_tests;
mod plugin_templates;
mod plugin_times;
#[cfg(test)]
mod plugin_time_tests;
mod plugin_areas;
mod plugin_renew;
#[cfg(test)]
mod plugin_renew_tests;
mod plugin_sights;
mod plugin_zoom;
#[cfg(test)]
mod plugin_zoom_tests;
#[cfg(test)]
mod plugin_sights_tests;
#[cfg(test)]
mod on_body_tests;
pub use plugin_sights::Shaking;
mod plugin_buildings;
#[cfg(test)]
mod plugin_building_tests;
#[cfg(test)]
mod plugin_area_tests;
#[cfg(test)]
mod plugin_records_tests;
mod own_rules;
mod plugin_words;
mod plugin_follow;
#[cfg(test)]
mod plugin_follow_tests;
#[cfg(test)]
mod plugin_hear_tests;
mod plugin_worlds;
mod plugin_yields;
mod plugin_disguises;
mod plugin_cues;
pub mod plugin_skins;
#[cfg(test)]
mod plugin_skin_tests;
mod plugin_scenes;
mod plugin_shown_items;
#[cfg(test)]
mod plugin_shown_items_tests;
#[cfg(test)]
mod plugin_scene_tests;
mod plugin_scores;
mod plugin_makes;
#[cfg(test)]
mod plugin_makes_tests;
#[cfg(test)]
mod plugin_enchant_tests;
#[cfg(test)]
mod plugin_art_tests;
mod plugin_screens;
#[cfg(test)]
mod plugin_screens_tests;
mod plugin_slots;
mod player_tracking;
mod debug_views;
#[cfg(test)]
mod debug_views_tests;
mod plugins;
pub(crate) use plugins::{api_stack, block_input, game_dim, game_stack, named_state, state_string};
mod rails;
mod on_body;
mod shoulders;
mod shoves;
mod riding;
pub(crate) mod rider_news;
mod vehicles;
mod water_mobs;
mod animals;
mod minecarts;
mod decor;
mod redstone_ore;
mod cart_track;
#[cfg(test)]
mod redstone_ore_tests;
mod touch;
#[cfg(test)]
mod touch_tests;
mod press;
#[cfg(test)]
mod press_tests;
mod display;
mod entity_fire;
#[cfg(test)]
mod entity_fire_tests;
mod item_motion;
mod item_rest;
mod item_way;
mod meanwhile;
pub(crate) mod light_tracker;
#[cfg(test)]
mod light_tracker_tests;
#[cfg(test)]
mod item_motion_tests;
#[cfg(test)]
mod stacks_tests;
#[cfg(test)]
mod pistons_tests;
#[cfg(test)]
mod shape_tests;
#[cfg(test)]
mod growing_tests;
#[cfg(test)]
mod way_tests;
mod leash;
#[cfg(test)]
mod boat_tests;
#[cfg(test)]
mod decor_tests;
#[cfg(test)]
mod stand_tests;
#[cfg(test)]
mod leash_tests;
#[cfg(test)]
mod felt_tests;
#[cfg(test)]
mod giants_tests;
#[cfg(test)]
mod horse_tests;
#[cfg(test)]
mod steer_tests;
#[cfg(test)]
mod camel_tests;
#[cfg(test)]
mod happy_ghast_tests;
#[cfg(test)]
mod nautilus_tests;
#[cfg(test)]
mod llama_tests;
#[cfg(test)]
mod stick_tests;
#[cfg(test)]
mod display_tests;
#[cfg(test)]
mod minecart_tests;
#[cfg(test)]
mod cart_track_tests;
#[cfg(test)]
mod player_tracking_tests;
#[cfg(test)]
mod riding_tests;
#[cfg(test)]
mod skeleton_tests;
#[cfg(test)]
mod spider_tests;
#[cfg(test)]
mod creeper_tests;
#[cfg(test)]
mod enderman_tests;
#[cfg(test)]
mod cube_tests;
#[cfg(test)]
mod zombie_kin_tests;
#[cfg(test)]
mod witch_tests;
#[cfg(test)]
mod brain_tests;
#[cfg(test)]
mod piglin_tests;
#[cfg(test)]
mod piglin_ai_tests;
#[cfg(test)]
mod poi_tests;
#[cfg(test)]
mod villager_tests;
#[cfg(test)]
mod trade_tests;
#[cfg(test)]
mod gossip_tests;
#[cfg(test)]
mod trader_tests;
#[cfg(test)]
mod golem_tests;
#[cfg(test)]
mod customs_tests;
#[cfg(test)]
mod illager_tests;
#[cfg(test)]
mod evoker_tests;
#[cfg(test)]
mod frostbite_tests;
#[cfg(test)]
mod sulfur_cube_tests;
#[cfg(test)]
mod shulker_tests;
#[cfg(test)]
mod breeze_tests;
#[cfg(test)]
mod block_data_tests;
#[cfg(test)]
mod mob_data_tests;
#[cfg(test)]
mod wither_tests;
#[cfg(test)]
mod raid_tests;
#[cfg(test)]
mod door_goal_tests;
#[cfg(test)]
mod pickup_tests;
#[cfg(test)]
mod nether_tests;
#[cfg(test)]
mod bee_tests;
#[cfg(test)]
mod land_animal_tests;
#[cfg(test)]
mod amphibian_tests;
#[cfg(test)]
mod allay_tests;
#[cfg(test)]
mod sniffer_tests;
#[cfg(test)]
mod armadillo_tests;
mod copper_golem;
#[cfg(test)]
mod chest_tests;
#[cfg(test)]
mod copper_golem_tests;
#[cfg(test)]
mod goat_tests;
#[cfg(test)]
mod water_mob_tests;
mod redstone;
pub(crate) use redstone::note_block_beside;
mod dust;
mod ties;
#[cfg(test)]
mod dust_tests;
#[cfg(test)]
mod redstone_tests;
mod tripwire;
mod wire_experiment;
#[cfg(test)]
mod wire_experiment_tests;
mod update;
mod work;
mod levels;
mod travel;
#[cfg(test)]
mod travel_tests;
mod portal;
mod bed;
mod turns;
mod villagers;
mod golems;
mod trading;
pub(in crate::game) mod gateway;
mod gameevent;
mod spawners;
mod spawn_eggs;
mod stats;
#[cfg(test)]
mod stats_tests;
mod trial;
mod playtest;
mod vault;
mod whole;
#[cfg(test)]
mod whole_tests;
#[cfg(test)]
mod spawners_tests;
#[cfg(test)]
mod spawn_egg_tests;
#[cfg(test)]
mod trial_tests;
mod sculk;
mod player_sounds;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod player_sounds_tests;
#[cfg(test)]
mod gameevent_tests;
#[cfg(test)]
mod sculk_tests;
mod explore;
mod dragon_fight;
#[cfg(test)]
mod dragon_fight_tests;
#[cfg(test)]
mod loot_place_tests;
#[cfg(test)]
mod tag_tests;
#[cfg(test)]
mod admin_tests;
#[cfg(test)]
mod farewell_tests;
#[cfg(test)]
mod whois_tests;
#[cfg(test)]
mod suggest_tests;
#[cfg(test)]
mod textfilter_tests;
#[cfg(test)]
mod trigger_tests;
#[cfg(test)]
mod moment_tests;
#[cfg(test)]
mod gateway_tests;
#[cfg(test)]
mod explore_tests;
#[cfg(test)]
mod bed_tests;
pub mod journaled;
#[cfg(test)]
mod journaled_tests;
#[cfg(test)]
mod levels_tests;
#[cfg(test)]
mod portal_tests;
use crate::world::dim::Dim;
use gameevent::GameCtx;
use levels::Players;

/// Server rules that affect gameplay.
#[derive(Clone, Debug)]
pub struct Settings {
    pub replays: crate::config::ReplaysConfig,
    pub live_stats: crate::config::LiveStatsConfig,
    pub max_players: usize,
    /// The longest chunk radius a client is sent, in worlds without surface chunks
    /// (`Sim::view_in`).
    pub view_distance: i32,
    /// How far around players the world runs: chunks tick, mobs are loaded and spawn
    /// (vanilla's simulation distance; never more than `view_distance`).
    pub simulation_distance: i32,
    pub gamemode: u8,
    /// 0 peaceful, 1 easy, 2 normal, 3 hard.
    pub difficulty: u8,
    pub pvp: bool,
    pub keep_inventory: bool,
    pub natural_regeneration: bool,
    pub fall_damage: bool,
    pub show_death_messages: bool,
    /// The fighting rules everyone plays by (`[combat]` in flint.toml).
    pub combat: super::combat::Rules,
    /// What is done about cheating (`[anticheat]` in flint.toml).
    pub guard: super::guard::Rules,
    /// Operators, whitelist and other command settings.
    pub cmd: CmdSettings,
    /// WebAssembly plugins.
    pub plugins: crate::plugin::Settings,
    /// Where entity ids start (0: at 1). After a live update, above every id the previous
    /// process gave out, so nothing new clashes with what clients still know.
    pub first_entity_id: i32,
    /// The tick the game starts at: 0, or later if players carry on with what they did before.
    pub first_tick: u64,
    /// The experiments the world was made with (level.dat `enabled_features`).
    pub features: super::features::Features,
    /// The chat filter service, if there is one.
    pub text_filter: Option<Arc<crate::textfilter::TextFilter>>,
    /// The test of a plugin to play, instead of waiting for players.
    pub playtest: Option<Arc<crate::playtest::Part>>,
    /// Where the game is to be written down, if it is.
    pub journal: Option<journaled::Wanted>,
    /// The world runs on several machines, and this is one of them.
    pub seat: Option<Arc<crate::cluster::Seat>>,
}

pub use commands::CmdSettings;
pub(in crate::game) use commands::predicate::{provided_float, provided_int};
pub(in crate::game) use commands::triggers::Began;
use commands::predicate::LootCtx;
use commands::whois::Job;
use areas::{Deal, Levels};
pub(in crate::game) use commands::{copy_data, item_key, item_name, loot_float, loot_int, macro_template, nbt_matches};
pub(crate) use commands::packs::Zip as ZipFile;
pub(crate) use commands::packmeta;
pub use commands::start_packs;
pub use commands::gametest::TibRequest;
pub use commands::structblock::{JigsawRequest, SbRequest, bedrock_actor as bedrock_structure_actor};

impl Default for Settings {
    fn default() -> Self {
        Settings {
            replays: Default::default(), live_stats: Default::default(), max_players: 100, view_distance: 10, simulation_distance: 10, gamemode: 0, difficulty: 1, pvp: true, keep_inventory: false, natural_regeneration: true, fall_damage: true, show_death_messages: true, combat: super::combat::Rules::java(), guard: super::guard::Rules::OFF, cmd: CmdSettings::default(), plugins: crate::plugin::Settings::default(), first_entity_id: 0, first_tick: 0, features: super::features::Features::VANILLA, text_filter: None, playtest: None, journal: None, seat: None }
    }
}

const ITEM_SIZE: f64 = 0.25;
const ORB_SIZE: f64 = 0.5;
const DESPAWN_AGE: i32 = 6000;
/// `ItemEntity.setNeverPickUp`.
const NEVER_PICKED_UP: i16 = 32767;
/// The age of an item that is only shown for a moment (`makeFakeItem`).
const GIFT_AGE: i32 = DESPAWN_AGE - 1;
const SAVE_INTERVAL: u64 = 6000;
/// How often, in ticks, containers are looked through for changes the world's copy lacks.
const STORE_EVERY: u64 = 20;
/// Every so many of those times one that changes all the time is written to it.
const STORE_ALL: u64 = 10;

#[derive(Clone)]
enum Body {
    Item { stack: ItemStack, pickup_delay: i16 },
    Xp { value: i16, count: i32 },
    /// A block falling as an entity (sand, anvils...).
    Falling(Box<falling::Falling>),
    /// Lit TNT counting down.
    Tnt(Box<explosion::Tnt>),
}

/// What players picked up and nobody has heard of yet.
#[derive(Default)]
struct Taken {
    events: Vec<Event>,
    /// Items: who took them, the stack, and who threw it.
    items: Vec<(i32, ItemStack, Option<Uuid>)>,
    /// What is gone with it.
    removed: Vec<i32>,
    /// Experience plugins are asked about, and orbs that may mend something.
    gained: Vec<(i32, i32)>,
    mending: Vec<(i32, i32)>,
}

#[derive(Clone)]
struct Entity {
    uuid: Uuid,
    pos: [f64; 3],
    /// Where the level's list has it (`sections.rs`).
    listed: sections::Listed,
    vel: [f64; 3],
    /// Yaw and pitch: only commands and data packs ever see them.
    rot: [f32; 2],
    on_ground: bool,
    /// Ticks an item or orb has lain there, as vanilla counts them: gone at 6000, and never
    /// from -32768. A nether star starts at -6000.
    age: i32,
    body: Body,
    /// The same as recordings have it, which are told now and then.
    kept_pos: [f64; 3],
    /// Where it was as Bedrock's players were last told, and the tick it came there.
    last_move: ([f64; 3], u32),
    /// What Java clients were (sim/light_tracker.rs).
    told: light_tracker::Told,
    /// The portal it is in and the wait after a trip (sim/travel.rs).
    portal: crate::game::mob::portal::Portal,
    /// Vanilla `Entity.isNoGravity` (NoGravity): `applyGravity` adds nothing.
    no_gravity: bool,
    /// Just pulled out of the water by a rod (Bedrock clients are told).
    fished: bool,
    /// Health of an item or orb (vanilla 5): fire, lava and cactus take it (sim/entity_fire.rs).
    health: i16,
    /// Vanilla `remainingFireTicks`.
    fire: i32,
    /// The burning flag as clients have it (vanilla shared flag 0).
    on_fire: bool,
    /// The moves its block effects followed last (`finalMovementsThisTick`): a resting item
    /// feels them again (`applyEffectsFromBlocksForLastMovements`).
    moves: Vec<crate::game::mob::way::Move>,
    /// Vanilla `tickCount`: ticks since it was made or loaded.
    ticks: u32,
    /// The water and lava it is in (`EntityFluidInteraction`).
    wet: item_motion::Wet,
    /// `mainSupportingBlockPos` and `onGroundNoBlocks`.
    support: Option<[i32; 3]>,
    no_blocks: bool,
    /// `stuckSpeedMultiplier` (cobwebs, powder snow).
    stuck: [f64; 3],
    /// `fallDistance`.
    fall: f64,
    /// The blocks of its last moves did nothing to it.
    felt_nothing: bool,
    /// An item that lies still (sim/item_rest.rs).
    rest: Option<item_rest::Resting>,
    /// `noPhysics`: an item stuck inside blocks moves out without colliding.
    no_physics: bool,
    /// The player an orb flies to (`followingPlayer`).
    following: Option<i32>,
    /// `extinguishSoundCooldown`.
    extinguish_cooldown: i32,
    /// `Invulnerable` (`permanentlyInvulnerable`): nothing but what bypasses invulnerability
    /// hurts it.
    invulnerable: bool,
    /// `invulnerable_time`: ticks it cannot be hurt for (an item a struck cushion dropped).
    invulnerable_time: i32,
    /// `HasVisualFire`: shown burning whether or not it burns.
    visual_fire: bool,
    /// Its tags, name, owner and the like, if it has any (sim/entity_save.rs).
    more: Option<Box<entity_save::More>>,
    /// What it rides and what rides it, if anything (sim/stacks.rs).
    ride: Option<Box<stacks::Ride>>,
    /// Plugins have still to hear of it, at the end of this tick (`ask_of_new`): until then nobody
    /// is shown it, takes it or puts it together with another.
    unheard: bool,
    /// Lit TNT that goes off: out of the world, but what it blows up may still ask what did it.
    gone: bool,
}

impl Entity {
    /// A new one at the origin, at rest.
    fn new(body: Body) -> Entity {
        Entity {
            uuid: uuid::Builder::from_random_bytes(fastrand::u128(..).to_be_bytes()).into_uuid(),
            pos: [0.0; 3],
            listed: Default::default(),
            vel: [0.0; 3],
            rot: [0.0; 2],
            on_ground: false,
            age: 0,
            body,
            kept_pos: [0.0; 3],
            last_move: ([0.0; 3], 0),
            told: Default::default(),
            portal: Default::default(),
            no_gravity: false,
            fished: false,
            health: 5,
            fire: 0,
            on_fire: false,
            moves: Vec::new(),
            ticks: 0,
            wet: Default::default(),
            support: None,
            no_blocks: false,
            stuck: [0.0; 3],
            felt_nothing: false,
            rest: None,
            fall: 0.0,
            no_physics: false,
            following: None,
            extinguish_cooldown: 0,
            invulnerable: false,
            invulnerable_time: 0,
            visual_fire: false,
            more: None,
            ride: None,
            unheard: false,
            gone: false,
        }
    }

    /// An item that nobody can take and that is gone in a moment (`makeFakeItem`): only Java
    /// players are shown it.
    fn is_gift(&self) -> bool {
        self.age >= GIFT_AGE && matches!(self.body, Body::Item { pickup_delay: NEVER_PICKED_UP, .. })
    }

    /// How far players are sent it, in chunks: its type's vanilla `clientTrackingRange`
    /// (items and orbs 6, falling blocks and lit TNT 10).
    fn tracking(&self) -> i32 {
        mob::types::get(self.ty()).tracking as i32
    }

    /// Its type's number.
    fn ty(&self) -> u16 {
        use mob::types_gen::id;
        match self.body {
            Body::Item { .. } => id::ITEM,
            Body::Xp { .. } => id::EXPERIENCE_ORB,
            Body::Falling(_) => id::FALLING_BLOCK,
            Body::Tnt(_) => id::TNT,
        }
    }

    fn snapshot(&self, id: i32) -> EntitySnapshot {
        let kind = match &self.body {
            Body::Item { stack, .. } => EntityKind::Item(stack.clone()),
            Body::Xp { value, .. } => EntityKind::Xp(*value),
            Body::Falling(f) => EntityKind::FallingBlock(f.state, f.start),
            Body::Tnt(t) => EntityKind::Tnt { fuse: t.fuse, state: t.state },
        };
        let look = self.more.as_ref().filter(|m| m.look != EntityLook::default()).map(|m| Box::new(m.look.clone()));
        let t = &self.told;
        let turn = |a: u8| a as i8 as f32 * 360.0 / 256.0;
        let java = EntityToldAt { pos: t.base, vel: t.vel, yaw: turn(t.yaw), pitch: turn(t.pitch), head: 0.0 };
        EntitySnapshot { id, uuid: self.uuid, pos: self.pos, vel: self.vel, java, no_gravity: self.no_gravity, held: self.rides(), on_fire: self.on_fire, look, kind, fished: self.fished }
    }
    /// Its box, if players can point at it (`isPickable`): falling blocks and lit TNT.
    fn pickable_box(&self) -> Option<super::physics::Aabb> {
        let size = self.size();
        matches!(self.body, Body::Falling(_) | Body::Tnt(_)).then(|| super::physics::Aabb::at(self.pos, size, size))
    }
    fn size(&self) -> f64 {
        match self.body {
            Body::Item { .. } => ITEM_SIZE,
            Body::Xp { .. } => ORB_SIZE,
            Body::Falling(_) => falling::SIZE,
            Body::Tnt(_) => explosion::TNT_SIZE,
        }
    }
}

/// Who can't use which item yet: (player, item) to the tick it ends.
type Cooldowns = HashMap<(i32, std::borrow::Cow<'static, str>), u64>;

struct Sim {
    /// The active level's world (see levels.rs).
    world: Arc<World>,
    /// The chunks of it that this turn has read blocks of (`Sim::bs`).
    near: crate::world::Near,
    s: Settings,
    /// Everyone online; iterating yields the active level's players (levels.rs).
    players: Players,
    /// Every dimension's world, and the levels that are not active.
    worlds: Arc<crate::world::Worlds>,
    /// Light that helpers work out between the ticks (`light_up_in_time`).
    lighting: Vec<Arc<super::crew::Later>>,
    levels: Vec<Option<Box<levels::Level>>>,
    entities: moblist::LightList,
    next_id: i32,
    /// How far apart the numbers it gives out are: levels that tick side by side take turns.
    stride: i32,
    /// This simulation has only some of the levels for now, and what it keeps for such times.
    apart: Option<Box<apart::Apart>>,
    sides: apart::Sides,
    /// Chunks whose biomes look different by now (biome_looks.rs).
    repaint: biome_looks::Repaint,
    /// How plugins look at what is in the levels right now.
    looks: areas::Looks,
    /// The levels that are split, by level (areas.rs).
    areas: Vec<Option<Box<areas::Areas>>>,
    /// How long its last tick on its own took (ms).
    apart_took: f32,
    /// How often players came to a level anew, keeping their id (`Place`).
    arrivals: u32,
    tick: u64,
    /// Scheduled ticks thought ahead (blocks_ahead.rs), and what this simulation needs if it is
    /// one that only thinks them.
    blocks: blocks_ahead::Ahead,
    helper: Option<Box<blocks_ahead::Helper>>,
    /// The players have yet to have their own turns in this tick.
    turns_due: bool,
    online: Arc<AtomicUsize>,
    any_moved: bool,
    /// Live block inventories (loaded while a screen is open on them).
    containers: Containers,
    /// Players with each block's screen open (lids, sounds, barrels' open state).
    openers: HashMap<[i32; 3], u16>,
    /// Block entities working on their own this tick (furnaces, brewing stands) near players,
    /// in the order they started ticking, and the same as a set.
    tickers: tickers::Tickers,
    ticking: FxHashSet<[i32; 3]>,
    /// The world's ticker list version last looked at.
    tickers_seen: u32,
    /// Containers a hopper made live, with the tick it last touched them (hopper.rs).
    /// Dropped items by the block they are in, and the tick that was worked out on.
    item_index: (u64, HashMap<[i32; 3], Vec<i32>>),
    /// What a block of a moving structure holds, while a hopper or the like is at it.
    loan: Option<structure_contents::Loan>,
    /// Map data loaded so far.
    maps: Baton<super::map::Maps>,
    /// The block update engine (neighbour updates, scheduled ticks, block events).
    eng: update::Engine,
    /// Commands: operators, bans, scoreboard, storage, boss bars.
    cmd: Baton<commands::CmdState>,
    /// The chunks that tickets keep, by level.
    forced: commands::forceload::ForcedLevels,
    /// What dimensions have for themselves that are not here for now (sim/own_rules.rs).
    own_left: crate::nbt::Compound,
    /// The locator bars of the one level that this simulation has (apart.rs).
    waypoints_here: commands::waypoint::LevelWaypoints,
    /// Advancement triggers that fire at the end of the tick.
    adv_later: Vec<commands::triggers::Later>,
    /// Game rules (data/minecraft/game_rules.dat).
    rules: super::rules::Rules,
    /// The world's random sequences (loot and `/random`).
    sequences: Arc<super::sequences::Sequences>,
    /// The click on a block being handled did something (`use_item_on`).
    block_answered: Option<(usize, [i32; 3], ItemStack)>,
    /// The hidden player whose doing this is, when others are not to notice it
    /// (sim/plugin_players.rs).
    doer: Option<i32>,
    /// Who changes what, if that is kept (`history.rs`).
    log: Option<Box<history::Scribe>>,
    /// The languages of those who are about to join.
    tongues: std::collections::BTreeMap<Uuid, String>,
    /// What those play with.
    games: std::collections::BTreeMap<Uuid, Arc<super::player::PlayedOn>>,
    /// The hand of the right click being handled, for the swing it ends in (sim/arm.rs).
    click: arm::Click,
    /// World clocks (day/night) and weather.
    time: super::time::Time,
    /// Every mob and which players see it.
    mobs: mobs::Mobs,
    /// WebAssembly plugins, and their settings (for `/plugins reload`).
    plugins: apart::PluginsHere,
    /// Players who are not here, whom plugins ask for.
    aways: away::Aways,
    cross_save: cross_save::CrossSave,
    replays: replays::Replays,
    plugin_settings: crate::plugin::Settings,
    /// Items each player can't use yet (`ItemCooldowns`): (player, item) to the tick it ends.
    item_cooldowns: Baton<Cooldowns>,
    /// End gateway block entities in use (gateway.rs).
    gateways: Baton<gateway::Gateways>,
    /// The active level's dragon fight, loaded the first time the End (or another dimension
    /// that has one) ticks (dragon_fight.rs).
    fight: Option<Box<dragon_fight::Fight>>,
    /// Signs being edited and other state of the block interactions (interact.rs).
    bx: interact::State,
    /// What waits for the chat filter.
    held: textfilter::Held,
    /// What operators' clients asked to be told of the server's insides (debug_views.rs).
    debug: debug_views::DebugViews,
    /// Players are being taken out for a live update, not leaving.
    parking: bool,
    /// Those whom a live update has join anew (returning.rs).
    returning: Vec<returning::Returning>,
    /// Those who wait for land that is not there yet (land.rs).
    land: land::Waiting,
    cluster: cluster::State,
    moments: moments::State,
}

pub async fn run(mut rx: super::post::Rx<ToGame>, worlds: Arc<crate::world::Worlds>, online: Arc<AtomicUsize>, settings: Settings, control: Arc<Control>) {
    let plugins = settings.plugins.clone();
    let test = settings.playtest.clone();
    let (journal, _ours) = match settings.journal.clone() {
        Some(wanted) => wanted.begin(&worlds).unzip(),
        None => (None, None),
    };
    let seat = settings.seat.clone();
    let mut orders = seat.as_ref().and_then(|s| s.orders());
    let mut sim = Sim::with_worlds(worlds.clone(), online, settings);
    sim.cmd.control = control;
    if test.is_some() {
        crate::plugin::count_ticks();
        crate::wall::count(test.as_ref().and_then(|t| t.clock));
    }
    sim.start_plugins(&plugins);
    if let Some(part) = test {
        playtest::play(&mut sim, &part);
    }
    // (Before anybody looks how long a tick takes.)
    sim.prepare_land();
    if let Some(j) = &journal {
        j.end(Some((sim.tick, sim.sum())));
        sim.no_plugins(j);
    }
    let mut clock = clock::Clock::new(tokio::time::Instant::now());
    let alarm = tokio::time::sleep_until(clock.next);
    tokio::pin!(alarm);
    // Whether the game stood still the last time somebody looked: what it missed is not made up for.
    let mut still = false;
    // `/tick rate` changes the period; `/tick sprint` runs ticks back to back.
    let mut period = sim.tick_period();
    sim.cmd.control.tick_millis.store(period.0.as_millis() as u32, std::sync::atomic::Ordering::Relaxed);
    // Keeps the chunks around players loaded (everything else unloads when idle).
    let mut turns = land::Turns::begin();
    let mut keep = tokio::time::interval(land::Turns::EVERY);
    keep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Whether the land is there for those who want to join.
    let mut door = tokio::time::interval(Duration::from_millis(5));
    door.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut stopped = None;
    // Whether the clock on the wall shows a time that plugins do something at, while the game sleeps.
    let mut bell = tokio::time::interval(Duration::from_secs(1));
    bell.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // A tick is due, after this many messages: all that were there when its time came. (The first one comes
    // before anybody can say anything, as in vanilla.)
    let helps = seat.as_ref().is_some_and(|s| s.helper().is_some());
    let mut due = (sim.awake_while_empty() && !helps).then_some((0, false));
    // Land that is on its way to another machine is looked after this often.
    let mut yard = tokio::time::interval(Duration::from_millis(2));
    yard.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    if let Some(h) = seat.as_ref().and_then(|s| s.helper()) {
        h.done(sim.tick);
    }
    loop {
        // Plugin timers keep running while nobody is online (the game itself waits).
        // With nobody online the game runs for pause_when_empty_seconds, then only plugin
        // timers and profilers keep the loop going.
        let lead = seat.as_ref().and_then(|s| s.lead());
        let awake = !sim.players.nobody() || sim.plugins.timers || sim.cmd.prof.active() || sim.awake_while_empty() || sim.land.at_the_door() || lead.is_some_and(|l| l.others_awake());
        if let Some(h) = seat.as_ref().and_then(|s| s.helper()) {
            h.is_awake(sim.has_anything());
        }
        // All begin a tick once all have done the last one.
        if let (Some((0, _)), Some(l)) = (&due, lead) {
            tokio::select! {
                biased;
                Some(o) = next(&mut orders) => {
                    sim.order(o);
                    continue;
                }
                _ = l.all_done() => {}
                _ = yard.tick(), if sim.is_leaving() => {
                    sim.go_on_leaving();
                    continue;
                }
            }
        }
        let stood = std::mem::replace(&mut still, !awake);
        if stood && awake {
            clock.restart(tokio::time::Instant::now());
            alarm.as_mut().reset(clock.next);
        } else if !stood && !awake {
            sim.cmd.control.load.store(0, std::sync::atomic::Ordering::Relaxed);
            sim.plugins.all_away();
        }
        let turn = match &mut due {
            Some((left @ 1.., _)) => {
                *left -= 1;
                match rx.try_recv() {
                    Ok(msg) => Turn::Mail(msg),
                    Err(_) => {
                        *left = 0;
                        continue;
                    }
                }
            }
            &mut Some((_, sprint)) => {
                due = None;
                Turn::Tick { sprint }
            }
            None => tokio::select! {
                msg = rx.recv() => match msg {
                    Some(msg) => Turn::Mail(msg),
                    None => break,
                },
                _ = keep.tick(), if !sim.players.nobody() || sim.has_forced_chunks() => Turn::Keep(turns.due()),
                _ = door.tick(), if sim.land.at_the_door() => Turn::Door,
                _ = bell.tick(), if !awake && sim.plugins.has_alarms() => Turn::Bell,
                Some(o) = next(&mut orders) => {
                    sim.cmd.control.begin();
                    let goes = matches!(o, crate::cluster::Order::Go { .. });
                    sim.order(o);
                    sim.cmd.control.end();
                    if goes {
                        due = Some((rx.len(), true));
                    }
                    continue;
                }
                _ = yard.tick(), if sim.is_leaving() => {
                    sim.go_on_leaving();
                    continue;
                }
                _ = async { lead.expect("there is one").wakes().await }, if !awake && lead.is_some() => continue,
                _ = &mut alarm, if !period.1 && awake && !helps => {
                    due = Some((rx.len(), false));
                    continue;
                }
                _ = std::future::ready(()), if period.1 && !helps => {
                    due = Some((rx.len(), true));
                    continue;
                }
            },
        };
        let turn = match turn {
            Turn::Mail(ToGame::Stop { reply }) => {
                stopped = Some(reply);
                break;
            }
            Turn::Mail(ToGame::Freeze { reply }) => {
                if let Some(j) = &journal {
                    j.close("the server makes way for its next version");
                }
                sim.land.send_away("The server is updating. Please join again in a moment.");
                let _ = reply.send(sim.freeze());
                // Everything is on disk and nobody is in the game. Nothing may
                // change until the next process took over or failed to.
                loop {
                    match rx.recv().await {
                        Some(ToGame::Thaw) => break,
                        Some(ToGame::Discard { reply }) => {
                            let _ = reply.send(());
                            return;
                        }
                        Some(ToGame::Stop { reply }) => {
                            let _ = reply.send(());
                        }
                        Some(ToGame::ServerCommand { reply, .. }) => {
                            let _ = reply.send(vec!["The server is updating".into()]);
                        }
                        Some(ToGame::Management { reply, .. }) => {
                            let _ = reply.send(Err(crate::management::RpcError::Internal(Some("The server is updating".into()))));
                        }
                        Some(ToGame::Join { reply, .. }) => {
                            let _ = reply.send(Err("The server is updating. Please join again in a moment.".into()));
                        }
                        Some(ToGame::Admit { reply, .. }) => {
                            let _ = reply.send(Some("The server is updating. Please join again in a moment.".into()));
                        }
                        Some(ToGame::Freeze { reply }) => {
                            let _ = reply.send(super::Frozen { next_entity_id: sim.next_id, players: Default::default() });
                        }
                        Some(_) => {}
                        None => return,
                    }
                }
                sim.start_plugins(&plugins);
                still = true;
                sim.near.forget();
                None
            }
            Turn::Tick { sprint } => {
                let now = tokio::time::Instant::now();
                if sprint {
                    clock.restart(now);
                } else if let Some((behind, ticks)) = clock.tick(now, period.0) {
                    log::warn!("Can't keep up! Is the server overloaded? Running {}ms or {ticks} ticks behind", behind.as_millis());
                }
                alarm.as_mut().reset(clock.next);
                Some(turn)
            }
            turn => Some(turn),
        };
        if let Some(turn) = turn {
            // (Before a tick everything waits for its end.)
            let ring = due.is_none();
            let ticks = matches!(turn, Turn::Tick { .. });
            if let Some(l) = seat.as_ref().and_then(|s| s.lead()).filter(|_| ticks) {
                l.go(sim.tick + 1, || sim.shared());
            }
            match &journal {
                None => sim.turn(turn, ring),
                Some(j) => sim.turn_written(j, turn, ring),
            }
            if let Some(s) = seat.as_ref().filter(|_| ticks) {
                sim.look_after_land(s);
                sim.go_on_leaving();
                sim.look_for_moment(s);
                if let Some(h) = s.helper() {
                    h.done(sim.tick);
                }
            }
        }
        // The watchdog (max_tick_time) only counts the time spent inside a step.
        sim.cmd.control.end();
        let now = sim.tick_period();
        if now != period {
            sim.cmd.control.tick_millis.store(now.0.as_millis() as u32, std::sync::atomic::Ordering::Relaxed);
            period = now;
        }
    }
    if let Some(j) = &journal {
        j.close("the server stops");
    }
    sim.finish_taking_back();
    crate::world::worldgen::own::close();
    sim.shows_end();
    sim.recordings_end();
    sim.stop_plugins(&[]);
    sim.with_plugins(|rt, _| rt.close_databases());
    sim.everyone_leaves();
    sim.finish_rising();
    sim.each_level(|s| s.save_mobs(true));
    sim.save_all_blocking();
    sim.save_cmd();
    crate::files::settle(true);
    if let Some(reply) = stopped {
        let _ = reply.send(());
    }
}

/// What another machine wants next; never, if there is none.
async fn next(orders: &mut Option<tokio::sync::mpsc::UnboundedReceiver<crate::cluster::Order>>) -> Option<crate::cluster::Order> {
    match orders {
        Some(o) => o.recv().await,
        None => std::future::pending().await,
    }
}

/// What the game does in one go (`crate::journal`): nothing from outside changes the world between its
/// beginning and its end.
enum Turn {
    Mail(ToGame),
    /// Whether the land is there for those who want to join.
    Door,
    /// The land around those players whose turn it is, is looked after.
    Keep(std::ops::Range<u64>),
    Bell,
    Tick { sprint: bool },
}

impl Sim {
    /// `ring`: those who are to hear of what a message did, hear of it at once.
    fn turn(&mut self, turn: Turn, ring: bool) {
        match turn {
            Turn::Mail(msg) => {
                // (Whoever needs land that is not there yet waits for it, alone.)
                if let Some(msg) = self.hold_back(msg) {
                    self.cmd.control.begin();
                    // (What came of a click its client foresaw waits as well.)
                    let (answers, click) = (msg.answers(), matches!(msg, ToGame::UseItemOn { .. }));
                    self.click.placed = false;
                    let started = std::time::Instant::now();
                    self.handle(msg);
                    self.debug.between_ticks(started);
                    if ring {
                        match answers {
                            Answers::All => self.players.ring(None),
                            Answers::To(..) if click && self.click.placed => {}
                            Answers::To(id, hit) => {
                                self.players.ring(Some(id));
                                if hit.is_some() {
                                    self.players.ring(hit);
                                }
                            }
                            Answers::Later => {}
                        }
                    }
                }
            }
            Turn::Door => {
                self.cmd.control.begin();
                if self.let_in() {
                    self.players.ring(None);
                }
            }
            Turn::Bell => {
                if self.plugins.has_work() {
                    self.cmd.control.begin();
                    self.idle_tick();
                    self.players.ring(None);
                }
            }
            Turn::Keep(due) => {
                self.cmd.control.begin();
                self.keep_land_of(due.clone());
                // Each dimension's force-loaded chunks.
                let here = self.place();
                for d in Dim::all().filter(|_| land::Turns::whole(&due)) {
                    if self.any_forced(d) {
                        self.in_each_area(d, |s| s.keep_forced_loaded());
                    }
                }
                self.go_back(here);
            }
            Turn::Tick { sprint } => {
                self.cmd.control.begin();
                self.let_through();
                self.not_back(None);
                if self.helps() { self.run_helpers_tick() } else if self.count_empty_tick() || sprint { self.run_tick() } else { self.idle_tick() }
                self.plugin_sounds();
                self.players.ring(None);
            }
        }
        // (While the game sleeps, chunks may unload.)
        self.near.forget();
    }

    #[cfg(test)]
    fn new(world: Arc<World>, online: Arc<AtomicUsize>, settings: Settings) -> Sim {
        Sim::with_worlds(crate::world::Worlds::new(world), online, settings)
    }

    fn with_worlds(worlds: Arc<crate::world::Worlds>, online: Arc<AtomicUsize>, settings: Settings) -> Sim {
        let world = worlds.overworld.clone();
        let maps = super::map::Maps::new(&world.dir);
        let cmd = commands::CmdState::new(&world.dir, settings.cmd.clone(), settings.features, Arc::new(super::Control::default()));
        let mut rules = super::rules::Rules::load(&world.dir);
        let sequences = Arc::new(super::sequences::Sequences::load(&world.dir, world.seed()));
        rules.features = settings.features;
        let mut time = super::time::Time::load(&world.dir);
        let mut settings = settings;
        if world.is_debug() {
            // `MinecraftServer.setupDebugLevel`.
            if settings.cmd.initial_packs.is_some() {
                for rule in ["advance_weather", "advance_time", "spawn_wandering_traders", "tnt_explodes"] {
                    rules.set(rule, 0);
                }
                time.move_to_marker(super::time::OVERWORLD, "noon", false);
                settings.difficulty = 2;
            }
            settings.gamemode = 3;
        }
        let forced = commands::forceload::ForcedLevels::load(&world.dir);
        let mut sim = Sim::bare(worlds, online, settings, Some(cmd), rules, sequences, time, Some(maps));
        // (What is kept loaded is so by the lead.)
        sim.forced = if sim.helps() { commands::forceload::ForcedLevels::blank() } else { forced };
        if sim.helps() {
            sim.cmd.fns.forget_events();
            sim.tells_scores(true);
        }
        sim.eng.rand_value = fastrand::i32(..);
        sim.entities.sections.clock = sim.mobs.list.sections.clock.clone();
        sim.next_id = sim.s.first_entity_id.max(1);
        sim.tick = sim.s.first_tick;
        sim.apply_rules();
        sim.load_own();
        Dim::every().for_each(|d| sim.border_moved(d));
        sim
    }

    /// One without files: with the overworld as its level and nobody in it.
    #[allow(clippy::too_many_arguments)]
    fn bare(worlds: Arc<crate::world::Worlds>, online: Arc<AtomicUsize>, s: Settings, cmd: Option<commands::CmdState>, rules: super::rules::Rules, sequences: Arc<super::sequences::Sequences>, time: super::time::Time, maps: Option<super::map::Maps>) -> Sim {
        let world = worlds.overworld.clone();
        Sim { rules, sequences, block_answered: None, doer: None, log: None, tongues: Default::default(), games: Default::default(), click: Default::default(), time, world, s, players: Players::new(), worlds, lighting: Vec::new(), levels: Dim::every().map(|_| None).collect(), entities: Default::default(), next_id: 1, arrivals: 0, tick: 0, turns_due: false, online, any_moved: false, near: Near::keeping(), containers: Default::default(), openers: HashMap::new(), tickers: Default::default(), ticking: Default::default(), tickers_seen: u32::MAX, item_index: (u64::MAX, HashMap::new()), loan: None, maps: maps.map_or_else(Baton::away, Baton::new), eng: Default::default(), cmd: cmd.map_or_else(Baton::away, Baton::new), forced: Default::default(), own_left: Default::default(), waypoints_here: Default::default(), adv_later: Vec::new(), stride: 1, apart: None, sides: Default::default(), repaint: Default::default(), looks: Default::default(), areas: Vec::new(), apart_took: 0.0, mobs: mobs::Mobs::default(), plugins: Default::default(), aways: Default::default(), cross_save: Default::default(), replays: Default::default(), plugin_settings: Default::default(), item_cooldowns: Baton::new(HashMap::new()), gateways: Baton::new(HashMap::new()), fight: None, bx: Default::default(), held: Default::default(), debug: Default::default(), parking: false, returning: Vec::new(), land: Default::default(), cluster: Default::default(), moments: Default::default(), blocks: Default::default(), helper: None }
    }
}

/// Send an event to the active level's players, or to everyone for events that are not
/// about a place (chat, the tab list, the clocks).
fn broadcast_to(players: &Players, ev: Event) -> (Arc<Event>, bool) {
    let ev = Arc::new(ev);
    if is_global(&ev) {
        let about = plugin_players::shows(&ev);
        players.overhear_all(&ev);
        for p in players.within_reach().filter(|p| about.is_none_or(|id| !p.cannot_see.contains(&id))) {
            let _ = p.tx.send(ev.clone());
        }
        (ev, true)
    } else {
        players.overhear(&ev);
        for p in players.values().filter(|p| in_earshot(p, &ev)) {
            let _ = p.tx.send(ev.clone());
        }
        (ev, false)
    }
}

/// `PlayerList.broadcast` for sounds: Java players are only sent those they could hear, 16
/// blocks around and further when louder (`SoundEvent.getRange`). A Bedrock client gets the
/// sounds of all chunks it has, for how far each one carries is in its own files; only those of
/// mobs that nobody could hear from where the player is are left out. Cracks in a
/// block are for those less than 32 blocks away (`ServerLevel.destroyBlockProgress`), level
/// events within 64.
fn in_earshot(p: &Player, ev: &Event) -> bool {
    if p.snap.edition != super::Edition::Java {
        let Event::MobSound { pos, entity, bedrock, .. } = *ev else { return true };
        #[cfg(test)]
        if p.all_ears {
            return true;
        }
        let (dx, dy, dz) = (p.snap.pos.x - pos[0], p.snap.pos.y - pos[1], p.snap.pos.z - pos[2]);
        return dx * dx + dy * dy + dz * dz < crate::bedrock::sounds::worth_telling(entity, bedrock).powi(2);
    }
    if let Event::BreakProgress { by, x, y, z, .. } = *ev {
        let (dx, dy, dz) = (p.snap.pos.x - x as f64, p.snap.pos.y - y as f64, p.snap.pos.z - z as f64);
        return by == p.snap.id || dx * dx + dy * dy + dz * dz < 1024.0;
    }
    // (`ChunkMap.getPlayers`: nobody watches the chunks around a body that is gone. All of them
    // come anew with the next one.)
    if p.body_gone() && matches!(ev, Event::BlockChanged { .. } | Event::BlocksChanged { .. } | Event::ManyBlocks(..) | Event::BlockLight { .. } | Event::BlockEntityData { .. }) {
        return false;
    }
    let (pos, range) = match *ev {
        // (`ServerLevel.levelEvent`, from the block's corner.)
        Event::LevelEvent { x, y, z, .. } => ([x, y, z].map(f64::from), 64.0),
        Event::Sound { java, pos, volume, .. } | Event::MobSound { java, pos, volume, .. } => (pos, super::enchant_fx::sound_reach(java, volume)),
        _ => return true,
    };
    #[cfg(test)]
    if p.all_ears {
        return true;
    }
    let (dx, dy, dz) = (p.snap.pos.x - pos[0], p.snap.pos.y - pos[1], p.snap.pos.z - pos[2]);
    dx * dx + dy * dy + dz * dz < range * range
}

/// How far to tell of this: a sound that a data pack wrote out says itself how far it carries.
fn carries(ev: &Event, range: f64) -> f64 {
    match *ev {
        Event::Sound { java, volume, .. } | Event::MobSound { java, volume, .. } | Event::SoundFrom { java, volume, .. } if java.contains(':') => super::enchant_fx::sound_reach(java, volume),
        _ => range,
    }
}

/// Events every player gets whatever their dimension. Connections themselves only show
/// players of their own dimension (`PlayerSnapshot::dim`).
fn is_global(ev: &Event) -> bool {
    use super::command_out::CmdEvent as C;
    match ev {
        Event::Chat(_) | Event::Message { .. } | Event::ChatLine(_) | Event::ChatKey { .. } | Event::PlayerJoined(_) | Event::PlayerLeft { .. } | Event::PlayerSkin { .. } | Event::HatShown { .. } | Event::Time(_) | Event::Weather(_) => true,
        Event::Cmd(c) => !matches!(**c, C::Sound { .. } | C::StopSound { .. } | C::Particle { .. } | C::ChunkBiomes { .. } | C::Camera { .. } | C::ViewPos { .. } | C::SwingArm { .. } | C::Border(_)),
        _ => false,
    }
}

fn rand_range(lo: f64, hi: f64) -> f64 {
    lo + fastrand::f64() * (hi - lo)
}

impl Sim {
    fn broadcast(&self, ev: Event) {
        if let Some(h) = &self.helper {
            return h.tells.borrow_mut().push(blocks_ahead::Tell::All(ev));
        }
        if self.doer.is_some() && self.players.values().any(|p| !self.notices(p, &ev)) {
            let ev = Arc::new(ev);
            self.players.overhear(&ev);
            for p in self.players.values().filter(|p| in_earshot(p, &ev) && self.notices(p, &ev)) {
                let _ = p.tx.send(ev.clone());
            }
            return;
        }
        match broadcast_to(&self.players, ev) {
            (ev, true) => {
                self.tell_machines(&ev);
                self.tell_others_later(&ev)
            }
            (ev, false) => self.tell_onlookers(&ev, None),
        }
    }

    /// The same for the players of one edition only, where that is asked for.
    fn broadcast_only(&self, only: Option<Edition>, ev: Event) {
        let Some(edition) = only else { return self.broadcast(ev) };
        let ev = Arc::new(ev);
        // (A recording holds what Java players hear.)
        if edition == Edition::Java {
            self.players.overhear(&ev);
        }
        for p in self.players.values().filter(|p| p.snap.edition == edition && in_earshot(p, &ev) && self.notices(p, &ev)) {
            let _ = p.tx.send(ev.clone());
        }
        self.tell_onlookers(&ev, only);
    }

    /// A live update starts (`ToGame::Freeze`): take everyone out as if they had left, but
    /// quietly, and save everything.
    fn freeze(&mut self) -> super::Frozen {
        // (Players wait: the next process finds the files as this one left them, on the disk or not.)
        let _hurry = crate::files::hurry();
        self.shows_end();
        self.each_level(|s| {
            s.pistons_set_off();
            s.arrivals_told();
            // (What was done since the last tick.)
            s.flush();
        });
        self.recordings_end();
        let tick = self.tick;
        let players: std::collections::BTreeMap<i32, super::FrozenPlayer> = self.players.all().map(|p| (p.snap.id, super::FrozenPlayer { busy: super::Busy { live_stats: self.sees_stats(p.snap.id), ..p.busy(tick) }, ..p.frozen(tick) })).collect();
        self.live_stats_rest();
        // Their games stay in the dimensions they are in.
        let in_use: Vec<Dim> = Dim::all().filter(|&d| self.players.any_in(d)).collect();
        self.finish_taking_back();
        self.parking = true;
        for id in players.keys() {
            self.handle(ToGame::Leave { id: *id });
        }
        self.parking = false;
        crate::world::worldgen::own::close();
        self.stop_plugins(&in_use);
        self.finish_rising();
        self.each_level(|s| s.save_mobs(true));
        self.save_all_blocking();
        self.save_cmd();
        crate::files::settle(false);
        self.history_rests();
        log::info!("Game saved and paused for the update ({} player(s) carried over)", players.len());
        super::Frozen { next_entity_id: self.next_id, players }
    }

    /// `PlayerList.removeAll`: the server stops, and everybody leaves as ever: out of their beds, with
    /// their mounts and their pearls in the air; what was in their hands on a screen falls down.
    fn everyone_leaves(&mut self) {
        let closed = Arc::new(Event::Kick(Arc::new(Text::key("multiplayer.disconnect.server_shutdown"))));
        let everyone: Vec<i32> = self.players.all_ids().copied().collect();
        // (All are told first, and nothing after that.)
        for p in self.players.all_mut() {
            let _ = p.tx.send(closed.clone());
            p.tx = super::post::post().0;
        }
        for id in everyone {
            self.handle(ToGame::Leave { id });
        }
    }

    /// This tick's player movement for Bedrock viewers, who get every move, in id order.
    fn send_player_moves(&mut self) {
        if !std::mem::take(&mut self.any_moved) {
            return;
        }
        let mut moved: Vec<MoveUpdate> = self.players.values_mut().filter_map(|p| std::mem::take(&mut p.moved).then(|| MoveUpdate { id: p.snap.id, pos: p.snap.pos })).collect();
        if !moved.is_empty() {
            moved.sort_unstable_by_key(|m| m.id);
            self.broadcast(Event::Moves { moved, java: Vec::new(), wire: Default::default(), bedrock: Default::default() });
        }
    }

    fn alloc_id(&mut self) -> i32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(self.stride).max(1);
        id
    }

    /// Open a block's screen for a player (closing whatever was open).
    fn open_screen(&mut self, id: i32, kind: MenuKind, block: [i32; 3]) {
        let Some((kind, sources)) = self.screen_of(id, kind, block) else { return };
        let boxes = matches!(kind, MenuKind::Chest(_) | MenuKind::Playlist | MenuKind::ShulkerBox | MenuKind::EnderChest);
        let state = self.world.get_block(block[0], block[1], block[2]);
        self.open_screen_of(id, kind, block, sources);
        // (These count also where a lock, or a plugin, keeps it shut.)
        if self.players.get(&id).is_some_and(|p| p.gamemode != 3) {
            self.open_stats(id, kind, state);
        }
        // Piglins mind who opens a chest, barrel, shulker box or ender chest.
        if boxes && !registry().is_custom(state) {
            self.anger_nearby_piglins(id, true);
        }
    }

    /// What a block's screen shows: its kind and where the items are. None if the block cannot be opened.
    fn screen_of(&mut self, id: i32, kind: MenuKind, block: [i32; 3]) -> Option<(MenuKind, Vec<Store>)> {
        let world = self.world.clone();
        let [x, y, z] = block;
        let state = world.get_block(x, y, z);
        let spectator = self.players.get(&id)?.gamemode == 3;
        // Where the items are, and whether the block can be opened at all.
        let mut kind = kind;
        let mut sources = Vec::new();
        match kind {
            MenuKind::Crafting => {}
            // The beacon's screen owns its payment slot; its levels and effects are the block's.
            MenuKind::Beacon => self.load_container(block),
            k if k.is_work() => {}
            MenuKind::EnderChest => {
                if conductor_above(&world, x, y, z) {
                    return None;
                }
                sources.push(Store::Ender);
            }
            MenuKind::Chest(_) if registry().is_custom(state) => sources.push(Store::Block(block)),
            MenuKind::Chest(_) => {
                if conductor_above(&world, x, y, z) || self.cat_on_chest(block) {
                    return None;
                }
                sources.push(Store::Block(block));
                if let Some((px, pz)) = crate::world::encode::chest_partner(x, z, state) {
                    let other = world.get_block(px, y, pz);
                    let r = registry();
                    if r.block_of(other).name == r.block_of(state).name && crate::world::encode::chest_partner(px, pz, other) == Some((x, z)) {
                        if conductor_above(&world, px, y, pz) || self.cat_on_chest([px, y, pz]) {
                            return None;
                        }
                        // Vanilla's double chest: the RIGHT half's slots come first.
                        if r.prop(state, "type") == Some("right") {
                            sources.push(Store::Block([px, y, pz]));
                        } else {
                            sources.insert(0, Store::Block([px, y, pz]));
                        }
                        kind = MenuKind::Chest(6);
                    }
                }
                // A single chest on a jukebox shows the jukebox's playlist
                // (`ChestBlockEntity.createMenu`).
                if kind == MenuKind::Chest(3) && kind::of(world.get_block(x, y - 1, z)) == Kind::Jukebox {
                    kind = MenuKind::Playlist;
                }
            }
            MenuKind::ShulkerBox => {
                // (`getMenuProvider`, which spectators go by, does not ask.)
                if !spectator && !self.eng.box_lids.contains_key(&block) && self.lid_blocked(block, state) {
                    return None;
                }
                sources.push(Store::Block(block));
            }
            MenuKind::Inventory => return None,
            _ => sources.push(Store::Block(block)),
        }
        for s in &sources {
            if let Store::Block(pos) = *s {
                self.load_container(pos);
            }
        }
        Some((kind, sources))
    }

    fn open_screen_of(&mut self, id: i32, kind: MenuKind, block: [i32; 3], sources: Vec<Store>) {
        let world = self.world.clone();
        let [x, y, z] = block;
        let state = world.get_block(x, y, z);
        let plugins = registry().is_custom(state);
        let Some(spectator) = self.players.get(&id).map(|p| p.gamemode == 3) else { return };
        // A lock (vanilla `LockCode`) needs a matching item in the main hand.
        let held = self.players.get(&id).map(|p| p.inv.held().clone()).unwrap_or_default();
        let mut locked = sources.iter().any(|s| matches!(s, Store::Block(pos) if self.containers.get(pos).is_some_and(|c| !lock_opens(c.rest.get("lock"), &held))));
        if kind == MenuKind::Beacon {
            locked = self.containers.get(&block).is_some_and(|c| !lock_opens(c.rest.get("lock"), &held));
        }
        if locked && !spectator {
            // `BaseContainerBlockEntity.sendChestLockedNotifications`, from between the halves
            // of a double chest.
            let halves: Vec<[f64; 3]> = sources.iter().filter_map(|s| if let Store::Block(p) = *s { Some(pos_f(p)) } else { None }).collect();
            let pos = match halves[..] {
                [a, b] => [0, 1, 2].map(|i| (a[i] + b[i]) / 2.0),
                _ => pos_f(block),
            };
            let named = sources.iter().chain([&Store::Block(block)]).find_map(|s| if let Store::Block(p) = s { self.containers.get(p)?.custom_name().cloned() } else { None });
            let name = named.map_or_else(|| crate::text::Text::key(kind.title()), crate::text::Text);
            self.overlay(id, crate::text::Text::tr("container.isLocked", vec![name]));
            self.broadcast_near(pos, 16.0, Event::Sound { java: "block.chest.locked", bedrock: "", pos, volume: 1.0, pitch: 1.0 });
            return;
        }
        // A spectator does not set off the loot.
        if spectator && sources.iter().any(|s| matches!(s, Store::Block(pos) if self.containers.get(pos).is_some_and(|c| c.rest.str("LootTable").is_some()))) {
            self.overlay(id, crate::text::Text::key("container.spectatorCantOpen").color("red"));
            return;
        }
        if !self.plugin_open(id, kind, Some(block), None) {
            return;
        }
        // Loot chests fill when first opened (vanilla `unpackLootTable`).
        for s in &sources {
            if let Store::Block(pos) = *s {
                if let Some(table) = self.unpack_loot(pos, Some(id)) {
                    self.adv_container_loot(id, &table);
                }
            }
        }
        let mut title = sources.iter().find_map(|s| match s {
            Store::Block(pos) => self.containers.get(pos).and_then(|c| c.custom_name().cloned()),
            Store::Ender | Store::Entity(_) | Store::Mount(_) | Store::Player { .. } | Store::Stash(_) => None,
        });
        if kind == MenuKind::Enchanting {
            // A named enchanting table shows its name.
            title = world.block_entity(x, y, z).and_then(|be| be.get("CustomName").cloned());
        }
        if plugins && title.is_none() {
            let named = crate::plugin::content::get().and_then(|c| Some((c, c.block_at(state)?)));
            title = Some(named.map_or_else(|| crate::nbt::Tag::String(String::new()), |(c, b)| c.names.shown("block", &b.id, &b.display).0));
        }
        let beacon = match self.containers.get(&block).and_then(|c| c.machine.as_ref()) {
            Some(m @ super::machine::Machine::Beacon(_)) if kind == MenuKind::Beacon => {
                title = self.containers.get(&block).and_then(|c| c.custom_name().cloned());
                let d = m.data();
                [d[0], d[1], d[2]]
            }
            _ => [0; 3],
        };
        let (seed, bookcases) = if kind == MenuKind::Enchanting { (self.xp_seed(id), self.bookcases(block)) } else { (0, 0) };
        // `PlayerEnderChestContainer`: an ender chest opened over an ender chest's screen has no
        // block any more once that has closed (`activeChest`). Its lid stays shut.
        let blind = kind == MenuKind::EnderChest && self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Java && p.menu.kind == kind);
        self.close_for_next(id);
        // (If that was a screen of the same block, what is in it was just put away.)
        for s in &sources {
            if let Store::Block(pos) = *s {
                self.load_container(pos);
            }
        }
        if kind == MenuKind::Beacon {
            self.load_container(block);
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let window = p.next_window();
        p.menu = match kind {
            MenuKind::Crafting => Menu::crafting(window, block),
            k if k.is_work() => Menu::work_screen(kind, window, block),
            _ => Menu::storage(kind, window, block, sources.clone()),
        };
        (p.menu.work.seed, p.menu.work.bookcases) = (seed, bookcases);
        p.menu.work.beacon = beacon;
        if blind {
            p.menu.block = None;
        }
        if kind == MenuKind::Enchanting {
            p.menu.work.offers[3] = seed;
        }
        p.using = None;
        if self.doer.is_some() {
            p.menu.unseen = true;
        } else if !spectator {
            // Lids open: each chest half, the ender chest or shulker box itself. (As the menu is made,
            // before anybody hears of the screen.)
            let lids: Vec<[i32; 3]> = match kind {
                MenuKind::EnderChest if blind => Vec::new(),
                MenuKind::EnderChest => vec![block],
                _ => sources.iter().filter_map(|s| if let Store::Block(p) = s { Some(*p) } else { None }).collect(),
            };
            for pos in lids {
                self.lid(pos, 1, Some(id));
            }
        }
        // (A Bedrock client opens a chest screen on a chest only, so for a plugin's block it
        // is shown one of its own: `plugin_menu.rs`.)
        if let Some(p) = self.players.get(&id) {
            p.send(Event::OpenScreen { window, kind, block: (!plugins).then_some(block), title, entity: None });
        }
        self.screen_begins(id);
    }

    /// Make sure a block's inventory is live (read from its block entity on first use).
    fn load_container(&mut self, pos: [i32; 3]) {
        if self.containers.contains_key(&pos) {
            return;
        }
        let [x, y, z] = pos;
        let state = self.world.get_block(x, y, z);
        let name = registry().block_of(state).name;
        let ty = crate::data::block_entities::of_block(name).unwrap_or("chest");
        let be = self.world.block_entity(x, y, z);
        let new = be.as_ref().is_none_or(|c| c.get("triggered").is_none());
        let mut c = BlockInv::load(be, ty);
        // `CrafterBlock.newBlockEntity`: a new one goes by its block.
        if let (true, Some(super::machine::Machine::Crafter(m))) = (new, &mut c.machine) {
            m.triggered = kind::get_bool(state, "triggered") as i32;
        }
        self.containers.insert(pos, c);
    }

    /// Fill a container from its loot table, the first time anyone opens it. Returns the
    /// loot table it rolled.
    fn unpack_loot(&mut self, pos: [i32; 3], by: Option<i32>) -> Option<String> {
        let table = self.containers.get(&pos)?.rest.str("LootTable")?.to_string();
        let c = self.containers.get_mut(&pos)?;
        let seed = c.rest.long("LootTableSeed").unwrap_or(0);
        c.rest.remove("LootTable");
        c.rest.remove("LootTableSeed");
        let mut items = std::mem::take(&mut c.items);
        self.fill_loot(&mut items, &table, seed, [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5], by);
        let c = self.containers.get_mut(&pos)?;
        c.items = items;
        c.version = c.version.wrapping_add(1);
        self.contents_changed(pos);
        Some(table)
    }

    /// A loot table's items into the free slots (`LootTable.fill`): the same ones as in
    /// vanilla for a `seed` that is not 0. `by` is who opened it, whose luck counts.
    fn fill_loot(&mut self, slots: &mut [ItemStack], table: &str, seed: i64, origin: [f64; 3], by: Option<i32>) {
        let luck = by.and_then(|id| self.players.get(&id)).map_or(0.0, |p| p.attr(super::attribute::LUCK) as f32);
        let random = self.sequences.seeded(seed);
        let at = LootCtx { this: by, origin: Some(origin), luck, random: random.clone(), ..Default::default() };
        let rolled = self.roll_loot(table, at);
        let rolled = self.plugin_loot(table, origin, by, rolled);
        super::loot::fill(slots, rolled, &super::loot::Ctx { random, ..Default::default() });
    }

    /// Someone opened (+1) or closed (-1) a block's screen: lid animation, sounds, and a
    /// barrel's open state, like vanilla's `ContainerOpenersCounter`.
    fn lid(&mut self, pos: [i32; 3], delta: i32, by: Option<i32>) {
        let [x, y, z] = pos;
        let state = self.world.get_block(x, y, z);
        let r = registry();
        let name = r.block_of(state).name;
        let prev = self.openers.get(&pos).copied().unwrap_or(0);
        let now = (prev as i32 + delta).clamp(0, u16::MAX as i32) as u16;
        if now == 0 {
            self.openers.remove(&pos);
        } else {
            self.openers.insert(pos, now);
        }
        if prev == now {
            return;
        }
        self.trapped_chest_opened(pos, state);
        let Some(snd) = lid_sounds(name) else { return };
        if prev == 0 && !name.ends_with("shulker_box") {
            self.schedule_block(pos, r.block_index(state), 5, 0);
        }
        if snd.block_event || name == "barrel" && (prev == 0 || now == 0) {
            self.broadcast(Event::BlockAction { x, y, z, action: 1, param: now.min(255) as u8, block: r.block_index(state) });
        }
        if prev != 0 && now != 0 {
            return;
        }
        let open = now > 0;
        if name.ends_with("shulker_box") {
            self.shulker_box_lid(pos, open);
        }
        // `ContainerOpenersCounter`: the first opener and the last one to leave are heard.
        self.game_event_at(if open { GameEvent::ContainerOpen } else { GameEvent::ContainerClose }, pos, GameCtx::maybe(by));
        let mut at = [x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5];
        if snd.chest {
            // Only one half of a double chest sounds, from between the two.
            match r.prop(state, "type") {
                Some("left") => return self.after_lid(pos, open, None),
                Some("right") => {
                    if let Some((px, pz)) = crate::world::encode::chest_partner(x, z, state) {
                        at[0] += (px - x) as f64 * 0.5;
                        at[2] += (pz - z) as f64 * 0.5;
                    }
                }
                _ => {}
            }
        }
        let middle = at;
        if name == "barrel" {
            let (dx, dy, dz) = place::facing_step(r.prop(state, "facing").unwrap_or("up"));
            at = [at[0] + dx as f64 / 2.0, at[1] + dy as f64 / 2.0, at[2] + dz as f64 / 2.0];
        }
        let java = if open { snd.open } else { snd.close };
        self.after_lid(pos, open, Some(Event::Sound { java, bedrock: "", pos: at, volume: 0.5, pitch: fastrand::f32() * 0.1 + 0.9 }));
        // (`tick_heard_lids` has the sounds of Bedrock.)
        if open {
            self.bx.heard_lids.entry(pos).or_insert(HeardLid::new(snd.bedrock_open, snd.bedrock_close));
        }
        if let Some(l) = self.bx.heard_lids.get_mut(&pos) {
            (l.open, l.turns, l.at) = (open, 1, middle);
        }
    }

    /// Bedrock hears a lid once it moves: opening when it leaves the block, two ticks after the
    /// screen came up, and closing when it falls below the middle. So one who only glances into
    /// a chest doesn't hear it close. A shulker box takes twice as long.
    fn tick_heard_lids(&mut self) {
        if self.bx.heard_lids.is_empty() {
            return;
        }
        let mut lids = std::mem::take(&mut self.bx.heard_lids);
        lids.retain(|&pos, l| {
            let state = self.bs(pos);
            let name = registry().block_of(state).name;
            if lid_sounds(name).is_none_or(|s| s.bedrock_open != l.open_sound) {
                return false;
            }
            let sound = l.step(if name.ends_with("shulker_box") { 0.05 } else { 0.1 });
            if let Some(name) = sound {
                // With the block it comes from (a barrel's as it is by now), from the middle.
                self.broadcast_near(pos_f(pos), 16.0, Event::LevelSound { pos: l.at, name, extra: -1, state, entity: "" });
            }
            l.open || l.turns > 0 || l.up > 0.0
        });
        self.bx.heard_lids = lids;
    }

    /// `ContainerOpenersCounter.recheckOpeners`, five ticks after a chest was opened and as long
    /// as somebody looks into it: who comes near meanwhile sees it open.
    fn lid_tick(&mut self, pos: [i32; 3], state: u16) {
        let r = registry();
        let open = self.openers.get(&pos).copied().unwrap_or(0);
        if r.block_of(state).name != "barrel" {
            let [x, y, z] = pos;
            let ev = Arc::new(Event::BlockAction { x, y, z, action: 1, param: open.min(255) as u8, block: r.block_index(state) });
            // (Bedrock's server says it once.)
            self.players.overhear(&ev);
            for p in self.players.values().filter(|p| p.snap.edition == Edition::Java) {
                let _ = p.tx.send(ev.clone());
            }
        }
        if open > 0 {
            self.schedule_block(pos, r.block_index(state), 5, 0);
        }
    }

    fn after_lid(&mut self, pos: [i32; 3], open: bool, sound: Option<Event>) {
        if let Some(e) = sound {
            self.broadcast_near(pos_f(pos), 16.0, e);
        }
        let [x, y, z] = pos;
        let state = self.world.get_block(x, y, z);
        if registry().block_of(state).name == "barrel" {
            let s = registry().with_prop(state, "open", if open { "true" } else { "false" });
            self.set_block(x, y, z, s, true);
        }
    }

    /// A sound only Bedrock's server makes: a Java client makes it by itself.
    pub(super) fn bedrock_sound(&self, pos: [i32; 3], name: &'static str) {
        self.broadcast_near(pos_f(pos), 16.0, Event::LevelSound { pos: pos_f(pos), name, extra: -1, state: 0, entity: "" });
    }

    /// Send an event to players within `range` blocks of `pos`.
    fn broadcast_near(&self, pos: [f64; 3], range: f64, ev: Event) {
        if let Some(h) = &self.helper {
            return h.tells.borrow_mut().push(blocks_ahead::Tell::Near(pos, range, ev));
        }
        // (`levelEvent` measures from the block's corner.)
        let pos = match ev {
            Event::LevelEvent { x, y, z, .. } | Event::Dug { x, y, z, .. } => [x, y, z].map(f64::from),
            _ => pos,
        };
        let range = carries(&ev, range);
        let ev = Arc::new(ev);
        self.players.overhear(&ev);
        for p in self.players.values() {
            let (dx, dy, dz) = (p.snap.pos.x - pos[0], p.snap.pos.y - pos[1], p.snap.pos.z - pos[2]);
            if dx * dx + dy * dy + dz * dz <= range * range && self.notices(p, &ev) {
                let _ = p.tx.send(ev.clone());
            }
        }
    }

    /// `broadcast_near` for what only Bedrock's players are told: `ev` is asked for it if there is
    /// one of them, or a recording is made.
    fn tell_bedrock_near(&self, pos: [f64; 3], range: f64, ev: impl FnOnce() -> Event) {
        if self.helper.is_some() || self.players.tape.is_some() || self.players.values().any(|p| p.snap.edition == Edition::Bedrock) {
            self.broadcast_near(pos, range, ev());
        }
    }

    /// `broadcast_near` that leaves one player out: vanilla Java's `playSound(player, ..)`,
    /// for a sound the acting player's own Java client has already made. A sound a Bedrock
    /// player needs too goes out separately as `LevelSound`, to everyone: Bedrock clients
    /// leave the sounds of their own actions to the server.
    fn broadcast_near_except(&self, except: Option<i32>, pos: [f64; 3], range: f64, ev: Event) {
        if let (Some(_), None, Event::Sound { .. }) = (&self.helper, except, &ev) {
            // (Nobody is left out, so it is a sound like any other.)
            return self.broadcast_near(pos, range, ev);
        }
        if self.beyond_thought() {
            return;
        }
        let range = carries(&ev, range);
        let ev = Arc::new(ev);
        self.players.overhear(&ev);
        for (&id, p) in self.players.iter() {
            let (dx, dy, dz) = (p.snap.pos.x - pos[0], p.snap.pos.y - pos[1], p.snap.pos.z - pos[2]);
            if dx * dx + dy * dy + dz * dz <= range * range && self.notices(p, &ev) {
                if Some(id) != except {
                    let _ = p.tx.send(ev.clone());
                } else if p.snap.edition == Edition::Bedrock {
                    // (It says what a `LevelSound` is called on Java: plugin_sounds.rs.)
                    p.tx.send_note(ev.clone());
                }
            }
        }
    }

    /// `broadcast_near` for Java players alone, where Bedrock clients are told in another way.
    fn broadcast_near_java(&self, pos: [f64; 3], range: f64, ev: Event) {
        let range = carries(&ev, range);
        let ev = Arc::new(ev);
        self.players.overhear(&ev);
        for p in self.players.values().filter(|p| p.snap.edition == Edition::Java) {
            let (dx, dy, dz) = (p.snap.pos.x - pos[0], p.snap.pos.y - pos[1], p.snap.pos.z - pos[2]);
            if dx * dx + dy * dy + dz * dz <= range * range && self.notices(p, &ev) {
                let _ = p.tx.send(ev.clone());
            }
        }
    }

    /// `playSound(except, entity, ..)`: a sound Java clients hear coming from the entity,
    /// also when it moves on. A player's own Java client has made the sound of its own acts.
    #[allow(clippy::too_many_arguments)]
    fn sound_from(&self, except: Option<i32>, id: i32, at: [f64; 3], java: &'static str, volume: f32, pitch: f32, source: u8) {
        let range = super::enchant_fx::sound_reach(java, volume);
        self.broadcast_near_except(except, at, range, Event::SoundFrom { id, pos: at, java, volume, pitch, source });
    }

    /// A player put a block down (`BlockItem.place`): the place sound of its sound group.
    fn place_sound(&self, by: Option<i32>, p: [i32; 3], state: u16, item: u16) {
        let at = pos_f(p);
        if let Some(s) = crate::data::sounds::block_sounds(state) {
            self.block_sound(by, at, s.place, (s.volume + 1.0) / 2.0, s.pitch * 0.8);
        }
        if by.is_none() && registry().block_of(state).name.ends_with("shulker_box") {
            // (Mojang's Bedrock server is silent when a dispenser puts one down.)
            return;
        }
        // Bedrock names the block the item carries, whichever way the new one looks, and what
        // stands there where the item is a plain one (doors, signs, beds, and heads all the
        // same). Candles, pickles and a first layer of snow are items used on a block to it.
        let r = registry();
        let (name, block) = match r.block_of(state).name {
            "bamboo_sapling" => ("block.bamboo_sapling.place", None),
            "snow" if r.prop(state, "layers") != Some("1") => ("place", Some(item)),
            "snow" | "sea_pickle" => ("item.use.on", Some(item)),
            n if n.ends_with("candle") => ("item.use.on", Some(item)),
            n if n.ends_with("_head") || n.ends_with("_skull") => ("place", Some(0)),
            _ => ("place", Some(item)),
        };
        if r.block_of(state).name.ends_with("campfire") && r.prop(state, "lit") == Some("false") {
            // One put down in water goes out as it is placed.
            self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name: "extinguish.fire", extra: -1, state: 0, entity: "" });
        }
        let (extra, state) = match block.map(crate::bedrock::carried_block) {
            None => (-1, 0),
            Some(0) => (-1, state),
            Some(id) => (id as i32, 0),
        };
        self.broadcast_near(at, 16.0, Event::LevelSound { pos: at, name, extra, state, entity: "" });
    }

    /// A sound of a block's set (`SoundSource.BLOCKS`), for the Java players around but `by`.
    pub(super) fn block_sound(&self, by: Option<i32>, pos: [f64; 3], java: &'static str, volume: f32, pitch: f32) {
        self.sound_as(4, by, pos, java, volume, pitch);
    }

    /// A sound that data names, for the Java players around but `by`: `source` is who makes it
    /// (`SoundSource`), whatever it is called. A data pack may let a block sound like a mob.
    pub(super) fn sound_as(&self, source: u8, by: Option<i32>, pos: [f64; 3], java: &'static str, volume: f32, pitch: f32) {
        if java.is_empty() {
            return;
        }
        let ev = if crate::java::conn::sound_source(java) == source as i32 {
            Event::Sound { java, bedrock: "", pos, volume, pitch }
        } else {
            Event::MobSound { java, bedrock: "", pos, volume, pitch, source, entity: "", baby: false, block: 0 }
        };
        self.broadcast_near_except(by, pos, super::enchant_fx::sound_reach(java, volume), ev);
    }

    /// Apply something to a player's open screen with the storage behind it.
    fn with_view<R>(&mut self, id: i32, f: impl FnOnce(&mut menu::View) -> R) -> Option<R> {
        let r = self.on_view(id, |v| {
            v.judge_anew();
            f(v)
        });
        self.ask_results(id);
        r
    }

    /// The same, leaving what plugins are to be asked about the result for later.
    fn on_view<R>(&mut self, id: i32, f: impl FnOnce(&mut menu::View) -> R) -> Option<R> {
        let r = self.on_view_untold(id, f)?;
        self.tell_inventory(id);
        Some(r)
    }

    /// The same, before what changed counts (`AbstractContainerMenu.broadcastChanges` comes last).
    fn on_view_untold<R>(&mut self, id: i32, f: impl FnOnce(&mut menu::View) -> R) -> Option<R> {
        let (judged, table_asks) = (self.results_judged(id), self.table_asks(id));
        let guest = self.guest_items(id);
        let p = self.players.get_mut(&id)?;
        let mut buf = gather(&self.containers, &self.mobs.list, &p.ender, &guest, &p.menu);
        crafter_view(&self.containers, &mut p.menu, &buf);
        let creative = p.gamemode == 1;
        p.menu.work.xp_level = p.xp_level;
        p.menu.set_judged(judged);
        p.menu.work.table_asks = table_asks;
        let mut view = menu::View::new(&mut p.inv, &mut buf, &mut p.menu, creative);
        view.only = p.limited_crafting.then_some(&p.book.known);
        view.maps = Some(&mut self.maps);
        let r = f(&mut view);
        let fx = std::mem::take(&mut view.fx);
        let sources = std::mem::take(&mut p.menu.sources);
        let mut off = 0;
        let mut touched = Vec::new();
        let mut moved = None;
        let mut worn = None;
        for s in &sources {
            let dst = match *s {
                Store::Block(pos) => match self.containers.get_mut(&pos) {
                    Some(c) => {
                        let n = c.items.len().min(buf.len().saturating_sub(off));
                        if c.items[..n] != buf[off..off + n] {
                            for i in 0..n {
                                if c.items[i] != buf[off + i] {
                                    if let Some(m) = &mut c.machine {
                                        m.slot_set(i, &c.items[i], &buf[off + i]);
                                        c.machine_dirty = true;
                                    }
                                    c.items[i] = buf[off + i].clone();
                                }
                            }
                            c.version = c.version.wrapping_add(1);
                            touched.push(pos);
                        }
                        off += c.items.len();
                        continue;
                    }
                    None => continue,
                },
                Store::Entity(id) => {
                    if let Some(c) = self.mobs.list.get_mut(&id).and_then(|m| mob::vehicle::chest_mut(m)) {
                        let n = c.items.len().min(buf.len().saturating_sub(off));
                        if c.items[..n] != buf[off..off + n] {
                            c.items[..n].clone_from_slice(&buf[off..off + n]);
                            c.version = c.version.wrapping_add(1);
                        }
                        off += c.items.len();
                    }
                    continue;
                }
                Store::Player { id, ender } => {
                    moved = Some((id, ender));
                    continue;
                }
                Store::Stash(s) => {
                    self.plugins.stashes.moved(s, &buf, p.snap.uuid);
                    continue;
                }
                Store::Mount(id) => {
                    worn = Some(id);
                    continue;
                }
                Store::Ender => &mut p.ender,
            };
            let n = dst.len().min(buf.len().saturating_sub(off));
            if dst[..n] != buf[off..off + n] {
                dst[..n].clone_from_slice(&buf[off..off + n]);
                p.ender_version = p.ender_version.wrapping_add(1);
            }
            off += dst.len();
        }
        p.menu.sources = sources;
        if let Some((owner, ender)) = moved {
            self.guest_changed(owner, ender, &guest, &buf);
        }
        if !fx.is_empty() {
            self.screen_fx(id, fx);
        }
        for pos in touched {
            self.contents_changed(pos);
        }
        if let Some(id) = worn {
            self.with_mob(id, |m, cx| {
                for (i, s) in buf.into_iter().enumerate() {
                    mob::gear::set_screen_item(m, cx, i, s);
                }
            });
        }
        Some(r)
    }

    /// What changed in a player's inventory counts at once (`AbstractContainerMenu.broadcastChanges`
    /// after a click or a command), also when the next one in the same tick undoes it.
    pub(in crate::game::sim) fn tell_inventory(&mut self, id: i32) {
        let news = self.players.get_mut_aside(&id).map_or(0, |p| p.inventory_news());
        if news != 0 {
            self.adv_inventory_changed(id, news);
        }
    }

    /// A player took a furnace's output: the experience of everything cooked since the last
    /// time pops out at the player, and the recipes become known (vanilla
    /// `awardUsedRecipesAndPopExperience`).
    fn furnace_output_taken(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let Some(Store::Block(pos)) = p.menu.sources.first().copied() else { return };
        let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let Some(c) = self.containers.get_mut(&pos) else { return };
        let Some(super::machine::Machine::Furnace(f)) = &mut c.machine else { return };
        if f.recipes_used.is_empty() {
            return;
        }
        let (xp, learned) = f.take_experience();
        c.machine_dirty = true;
        if xp > 0 {
            self.award_xp(at, xp);
        }
        self.learn_recipes(id, &learned);
    }

    /// `ServerPlayer.initMenu`, right after the client was told of a new screen: all it shows of the
    /// player's inventory counts as new for `inventory_changed`, then the client gets its contents.
    fn screen_begins(&mut self, id: i32) {
        self.tell_inventory(id);
        self.resync(id);
    }

    /// Resend a player's whole open screen (after a click the client predicted differently).
    fn resync(&mut self, id: i32) {
        let guest = self.guest_items(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.menu.kind == MenuKind::Inventory {
            p.inv.all_dirty();
            if p.snap.edition == Edition::Java {
                // (At once: the next click may open a screen that does not show all of it.)
                let (slots, _) = p.inv.take_dirty();
                let slots = slots.into_iter().map(|i| (i as u8, p.inv.slots[i].clone())).collect();
                let state_id = p.inv.next_state(p.menu.window);
                p.send(Event::Inventory { window: p.menu.window, slots, cursor: Some(p.inv.cursor.clone()), state_id });
            }
            return;
        }
        let cont = gather(&self.containers, &self.mobs.list, &p.ender, &guest, &p.menu);
        crafter_view(&self.containers, &mut p.menu, &cont);
        let slots = p.menu.contents(&cont, &p.inv);
        p.menu.seen = source_versions(&self.containers, &self.mobs.list, p);
        let state_id = p.inv.next_state(p.menu.window);
        if p.snap.edition == Edition::Java {
            // (The slots of the inventory and the cursor are in there.)
            p.inv.dirty &= !p.menu.shows();
            p.inv.cursor_dirty = false;
        }
        p.send(Event::ScreenContent { window: p.menu.window, state_id, slots, cursor: p.inv.cursor.clone() });
        // (`sendInitialData`: its numbers too.)
        if p.snap.edition == Edition::Java
            && let Some((data, n)) = screen_data(&self.containers, &p.menu)
        {
            p.menu.data_sent = data;
            p.send(Event::ScreenData { window: p.menu.window, data, changed: (1 << n) - 1 });
        }
    }

    /// `ServerPlayer.openMenu` closes the screen that is still open first, and tells a Java
    /// client so. (Bedrock's takes the next screen for a change of this one.)
    /// What a Java player holds on the cursor of the inventory's screen, or has in its crafting
    /// grid, stays there meanwhile.
    fn close_for_next(&mut self, id: i32) {
        let java = self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Java);
        if !java || self.has_screen(id) {
            self.close_top_screen(id, java);
        }
        if let Some(p) = self.players.get_mut(&id).filter(|_| java) {
            p.inv.put_aside();
        }
    }

    /// Whether a player has another screen open than the inventory's (`hasContainerOpen`).
    fn has_screen(&self, id: i32) -> bool {
        self.players.get(&id).is_some_and(|p| p.menu.kind != MenuKind::Inventory) || self.reads_lectern(id)
    }

    /// Close whatever screens a player has open, the inventory's too: what is on the cursor and
    /// in crafting grids goes back to them. `tell` when the server (not the client) closes them.
    fn close_screen(&mut self, id: i32, tell: bool) {
        if self.has_screen(id) {
            self.close_top_screen(id, tell);
        }
        self.close_top_screen(id, tell);
    }

    /// The player leaves the world, or the body does (`Player.remove`): what is on the cursor and
    /// in crafting grids falls to the ground there.
    fn screens_go(&mut self, id: i32) {
        let other = self.has_screen(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        // (Under a lectern's screen it is on the cursor as ever.)
        let inventory = p.menu.kind == MenuKind::Inventory;
        let over = if inventory { ItemStack::EMPTY } else { std::mem::take(&mut p.inv.cursor) };
        if !inventory {
            p.inv.take_back();
        }
        let own = [std::mem::take(&mut p.inv.cursor)].into_iter().chain(p.inv.empty_grid());
        let own: Vec<_> = own.filter(|s| !s.is_empty()).collect();
        p.inv.cursor = over;
        // (Nobody sees an arm swing: the body is gone.)
        for s in own {
            self.throw_from(id, s, false);
        }
        if other {
            self.close_top_screen_of(id, false, true);
        }
    }

    /// Close the screen on top: a container's, or else the inventory's.
    fn close_top_screen(&mut self, id: i32, tell: bool) {
        self.close_top_screen_of(id, tell, false);
    }

    fn close_top_screen_of(&mut self, id: i32, tell: bool, gone: bool) {
        if self.reads_lectern(id) {
            return if tell { self.lectern_told_closed(id) } else { self.lectern_closed(id) };
        }
        let screen = self.plugin_screen(id);
        self.plugin_menu_closing(id);
        let merchant = self.trading_with(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        let sources = std::mem::take(&mut p.menu.sources);
        let (kind, block, unseen) = (p.menu.kind, p.menu.block, p.gamemode == 3 || p.menu.unseen);
        let (drops, closed) = p.close_menu(gone);
        if let (true, Some(window)) = (tell, closed) {
            p.send(Event::ScreenClosed { window });
        }
        if let (Some(v), Some(_)) = (merchant, closed) {
            self.trading_screen_closed(id, v);
        }
        for d in drops {
            match gone {
                true => self.throw_from(id, d, false),
                false => self.lets_go(id, d, true),
            }
        }
        if closed.is_none() {
            return;
        }
        if let Some(s) = screen {
            self.plugin_closed(id, s);
        }
        if !unseen {
            let lids: Vec<[i32; 3]> = match (kind, block) {
                (MenuKind::EnderChest, Some(b)) => vec![b],
                _ => sources.iter().filter_map(|s| if let Store::Block(p) = s { Some(*p) } else { None }).collect(),
            };
            for pos in lids {
                self.lid(pos, -1, Some(id));
            }
        }
        // `MinecartChest.stopOpen`, `AbstractChestBoat.stopOpen`: a vehicle's chest closing
        // is heard where the vehicle is.
        for s in &sources {
            if let Store::Entity(v) = s
                && let Some(m) = self.mobs.list.get(v)
                && mob::vehicle::chest(m).is_some_and(|c| c.items.len() != mob::vehicle::minecart::HOPPER_SLOTS)
            {
                let at = m.pos;
                self.game_event(GameEvent::ContainerClose, at, GameCtx::by(id));
            }
        }
        // Nobody left looking: write the inventory back and let it go (unless it keeps
        // working on its own).
        for s in sources {
            if let Store::Block(pos) = s {
                if !self.players.values().any(|p| p.menu.sources.contains(&s)) {
                    let release = !self.ticking.contains(&pos);
                    self.store_container(pos, release);
                }
            }
        }
    }

    /// Write a live inventory back to its block entity (if it changed); `release` drops the
    /// live copy too.
    fn store_container(&mut self, pos: [i32; 3], release: bool) {
        let [x, y, z] = pos;
        self.hopper_settles(&pos);
        if let Some(c) = self.containers.machine(&pos) {
            let here = crate::data::block_entities::of(registry().block_index(self.world.get_block(x, y, z)));
            if c.unsaved() && here == Some(c.ty) {
                c.saved = c.version;
                c.machine_dirty = false;
                if crate::data::block_entities::of_plugin(c.ty) {
                    self.world.set_block_entity_quiet(x, y, z, c.ty, c.to_nbt());
                } else {
                    self.world.set_block_entity(x, y, z, c.ty, c.to_nbt());
                }
            }
        }
        if release {
            self.containers.remove(&pos);
        }
    }

    /// The live inventories of these blocks go back to where they lie.
    fn containers_go(&mut self, of: impl Fn(&[i32; 3]) -> bool) {
        let all: Vec<[i32; 3]> = self.containers.iter().map(|(p, _)| *p).filter(|p| of(p)).collect();
        for p in all {
            self.ticking.remove(&p);
            self.store_container(p, true);
        }
    }

    /// Close screens whose block is gone or out of reach (vanilla `stillValid`).
    fn check_screens(&mut self) {
        if !self.bx.lectern_viewers.is_empty() {
            self.lectern_viewers_tick();
        }
        if self.tick % 5 == 0 && !self.bx.golem_lids.is_empty() {
            self.golem_lids_tick();
        }
        let close: Vec<i32> = self.players.values().filter(|p| self.screen_ends(p)).map(|p| p.snap.id).collect();
        for id in close {
            self.close_top_screen(id, true);
        }
    }

    /// Whether what a player looks into is gone or out of reach (vanilla `stillValid`, the other
    /// way round): the screen closes, and clicks in it no longer count.
    fn screen_ends(&self, p: &Player) -> bool {
        // (A dead Java player's screen lasts as long as the body.)
        let dead = p.dead && p.snap.edition == Edition::Bedrock;
        if p.menu.kind == MenuKind::Merchant {
            return !self.merchant_still_valid(p.snap.id);
        }
        if let Some(Store::Entity(v) | Store::Mount(v)) = p.menu.sources.first() {
            // ContainerEntity.isChestVehicleStillValid: the vehicle is there and within
            // the player's entity reach plus four blocks.
            // A mount's screen also closes when its chest came or went (`hasInventoryChanged`).
            let kept = |m: &mob::Mob| match p.menu.kind {
                MenuKind::Mount { columns, .. } => m.alive() && mob::gear::columns(m) == columns as usize,
                _ => true,
            };
            return dead || !self.mobs.list.get(v).filter(|m| !m.removed && kept(m)).is_some_and(|m| p.reaches_entity(&m.bb(), 4.0));
        }
        let Some([x, y, z]) = p.menu.block else {
            // Nothing to be near to: a screen a plugin opened (or none but the own inventory).
            return p.dead && p.menu.kind != MenuKind::Inventory;
        };
        // `Container.stillValidBlockEntity`: the block (both of a double chest) within the
        // player's block reach plus four blocks.
        let far = p.menu.sources.iter().any(|s| matches!(*s, Store::Block(at) if !p.reaches_block(at, 4.0)));
        let kind = p.menu.kind;
        let here = |x: i32, y: i32, z: i32| menu::screen_of(registry().block_of(self.world.get_block(x, y, z)).name).is_some_and(|k| k.same(kind));
        let gone = !here(x, y, z) || p.menu.sources.iter().any(|s| matches!(*s, Store::Block([sx, sy, sz]) if !here(sx, sy, sz)));
        dead || far || !p.reaches_block([x, y, z], 4.0) || gone
    }

    fn handle(&mut self, msg: ToGame) {
        match msg.player() {
            Some(id) => {
                self.plugins.behind = crate::plugin::Behind::who(id);
                self.doing(id, |s| if s.log.is_some() { s.take_noted(id, msg) } else { s.take(msg) });
                self.plugins.behind = Default::default();
            }
            None => self.take(msg),
        }
    }

    fn take(&mut self, msg: ToGame) {
        // Everything a player does happens in their own dimension; the console and RCON
        // run in the overworld.
        match msg.player() {
            Some(id) if msg.stays_near() => self.enter_player(id),
            who => {
                self.all_whole();
                match who {
                    Some(id) => self.enter_player(id),
                    None => self.enter(Dim::Overworld),
                }
            }
        }
        self.on_packet(&msg);
        if self.only_watches(&msg) {
            return;
        }
        if self.demo_refuses(&msg) {
            return;
        }
        // (Clicks are looked at where they are handled: the dead get an answer to theirs.)
        if let ToGame::Button { id, .. } | ToGame::SelectTrade { id, .. } | ToGame::Rename { id, .. } | ToGame::SetBeacon { id, .. } | ToGame::PlaceRecipe { id, .. } = &msg
            && self.players.get(id).is_some_and(|p| self.screen_ends(p))
        {
            return;
        }
        // Nobody has land loaded or made by naming a block in it.
        if msg.edits().is_some_and(|p| !self.world.is_loaded(crate::world::ChunkPos::of_block(p[0], p[2]))) {
            return;
        }
        let near = msg.player().filter(|_| msg.stays_near());
        let answers = msg.answers();
        // Vanilla counts chat and commands against the spam limits after handling them.
        let spam = match &msg {
            ToGame::Chat { id, .. } => Some((*id, false)),
            ToGame::Command { id, .. } => Some((*id, true)),
            _ => None,
        };
        match msg {
            ToGame::Join { uuid, name, edition, properties, bedrock, skin, ip, saved, resume, tx, reply } => self.join(uuid, name, edition, properties, bedrock, skin, ip, saved, resume, tx, reply),
            ToGame::SetSkin { id, bedrock, java } => self.skin_ready(id, bedrock, java),
            ToGame::Command { id, line, signed } => {
                self.chat_asked(id, &line);
                self.take_job(Job::Typed { id, line, signed })
            }
            ToGame::ServerCommand { line, rcon, reply } => self.take_job(Job::Server { line, rcon, reply }),
            ToGame::Management { method, param, conn, reply } => self.take_job(Job::Management { method, param, conn, reply }),
            ToGame::Suggest { id, transaction, text } => self.suggest(id, transaction, text),
            ToGame::Complete { line, reply } => _ = reply.send(self.complete(&line)),
            ToGame::FormAnswer { id, form, answer } => self.plugin_form_answer(id, form, answer),
            ToGame::Act { id, act } => self.block_act(id, act),
            ToGame::SetCommandBlock { id, pos, command, mode, track_output, conditional, automatic } => self.set_command_block(id, pos, command, mode, track_output, conditional, automatic),
            ToGame::SetStructureBlock { id, pos, request } => self.set_structure_block(id, pos, *request),
            ToGame::ExportStructure { id, pos, name, offset, size, entities } => self.export_structure(id, pos, name, offset, size, entities),
            ToGame::SetJigsawBlock { id, pos, request } => self.set_jigsaw_block(id, pos, *request),
            ToGame::JigsawGenerate { id, pos, levels, keep_jigsaws } => self.jigsaw_generate(id, pos, levels, keep_jigsaws),
            ToGame::SetTestBlock { id, pos, mode, message } => self.set_test_block(id, pos, mode, message),
            ToGame::TestInstanceAction { id, pos, action, request } => self.test_instance_action(id, pos, action, *request),
            ToGame::Flying { id, on } => {
                self.player_flies(id, on);
            }
            ToGame::Ping { id, ms } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.ping = Some(ms);
                }
            }
            ToGame::Stamp { id, stamp } => self.saw_tick(id, stamp),
            ToGame::Stepped { id } => self.tick_over(id),
            ToGame::Clock { id, tick, there } => self.guard_clock(id, tick, there),
            ToGame::Fenced { id, stamp } => self.guard_fenced(id, stamp),
            ToGame::Blind { id, on } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.guard.blind = on;
                }
            }
            ToGame::Sneak { id, sneaking } => {
                let flat = self.players.get(&id).is_some_and(|p| p.flat.is_some());
                self.plugin_sneak(id, sneaking);
                if let Some(p) = self.players.get_mut(&id) {
                    p.env.sneaking = sneaking;
                }
                if sneaking && flat {
                    self.gets_up(id);
                }
                self.bedrock_shield_sneak(id, sneaking);
                self.player_sneak(id, sneaking)
            }
            ToGame::DebugSubscriptions { id, asked } => self.debug.ask(id, asked),
            ToGame::HasPack { id } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.has_pack = true;
                }
            }
            ToGame::HasLook { id } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.has_look = true;
                }
            }
            ToGame::ViewDistance { id, view } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.view = view;
                }
            }
            ToGame::Speaks { uuid, language } => self.speaks(uuid, language),
            ToGame::MenuFor { uuid, name, language, reply } => _ = reply.send(self.server_menu_of(uuid, &name, &language)),
            ToGame::MenuPick { id, entry } => self.server_menu_pick(id, entry.as_deref()),
            ToGame::MenuPage { id } => self.server_menu_page(id),
            ToGame::PlaysOn { uuid, game } => self.plays_on(uuid, game),
            ToGame::ExpectBack { uuid, name, patience } => self.expect_back(uuid, name, patience),
            ToGame::NotBack { uuid } => self.not_back(Some(uuid)),
            ToGame::SkinLayers { id, parts, left_handed } => {
                if let Some(p) = self.players.get_mut(&id) {
                    let hat = |parts: u8| parts & 0x40 != 0;
                    let changed = hat(p.skin_parts) != hat(parts);
                    let others = p.skin_parts != parts;
                    (p.skin_parts, p.left_handed) = (parts, left_handed);
                    p.effects_dirty = true;
                    let uuid = p.snap.uuid;
                    if changed {
                        self.broadcast(Event::HatShown { uuid, on: hat(parts) });
                    }
                    if others {
                        self.skin_layers_changed(id);
                    }
                }
            }
            ToGame::ChunkRadius { id, radius } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.chunk_radius = radius.clamp(2, 128);
                }
            }
            ToGame::Plenty { id, on } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.plenty = on;
                }
            }
            ToGame::SeenAdvancements { id, tab } => self.adv_seen_tab(id, &tab),
            // `hasClientLoaded`: the client's world is there, so it can be hurt.
            ToGame::Loaded { id } => {
                if let Some(p) = self.players.get_mut(&id).filter(|p| p.snap.edition == Edition::Java) {
                    p.spawn_protection = 0;
                }
                self.plugin_ready(id);
            }
            ToGame::Arriving { id, on } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.spawn_protection = if on { u32::MAX } else { 60 };
                }
            }
            ToGame::Stands { id } => self.stands(id),
            ToGame::Together { id } => self.shares_connection(id),
            ToGame::RequestStats { id } => self.stats_request(id),
            ToGame::Ask { id, ask } => self.client_asks(id, ask),
            ToGame::Admit { uuid, name, ip, reply } => {
                let _ = reply.send(self.admit(uuid, &name, ip));
            }
            ToGame::Leave { id } => self.leave(id),
            ToGame::Move { id, pos, placed, turns } => {
                self.guard_ticked(id);
                if self.players.get_mut(&id).is_some_and(|p| !p.stale_move(placed)) {
                    self.moved(id, pos);
                } else {
                    if let Some(p) = self.players.get_mut(&id) {
                        p.guard.unheard |= pos.on_ground;
                    }
                    if turns {
                        self.only_turned(id, pos.yaw, pos.pitch);
                    }
                }
            }
            ToGame::Turn { id, yaw, pitch } => self.only_turned(id, yaw, pitch),
            ToGame::Chat { id, msg, signed } => {
                if let Some((msg, format)) = self.plugin_chat(id, msg) {
                    self.player_chat(id, msg, format, signed);
                }
            }
            ToGame::ChatKey { id, key } => self.chat_key(id, key),
            ToGame::TextFiltering { id, on } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.text_filter = on;
                }
            }
            ToGame::Filtered { ticket, masks } => self.filtered(ticket, masks),
            ToGame::Stab { id } => self.spear_jab(id),
            ToGame::Swing { id, reset } => {
                // A Bedrock spear's jab restarts the recharge itself (spear.rs); its swing at
                // nothing may arrive first.
                let jabs = |p: &Player| p.snap.edition == Edition::Bedrock && spear::jabs(p.inv.held());
                let Some(motion) = self.players.get(&id).map(|p| arm::Motion::attack(p.inv.held())) else { return };
                let charge = self.charge_of(id);
                self.arm_swing(id, false, motion, false);
                self.swing_lowers_shield(id);
                if let Some(p) = self.players.get_mut(&id).filter(|p| reset && !jabs(p)) {
                    p.attack_ticker = 0;
                    p.melee.meter_armed = true;
                }
                if reset {
                    self.plugin_swing(id, charge);
                }
            }
            ToGame::FromMod { id, channel, data } => self.from_mod(id, channel, data),
            ToGame::SwingFor { id, source } => {
                self.broadcast(Event::SwingFor { id, source, own: false });
                self.swing_lowers_shield(id);
                self.disguise_swings(id, false, None);
            }
            ToGame::Emote { id, emote } => {
                if self.players.get(&id).is_some_and(|p| !p.dead) && self.plugin_emote(id, &emote.id) {
                    self.broadcast(Event::Emote { id, emote });
                }
            }
            ToGame::Emotes { id, list } => self.broadcast(Event::Emotes { id, list }),
            ToGame::Dig { id, action, x, y, z, face, seq } => {
                self.plugin_struck(id);
                if !self.mirage_dug(id, [x, y, z], action) {
                    self.dig_side(id, action, x, y, z, face);
                }
                self.ack(id, seq);
            }
            ToGame::UseItemOn { id, hand, x, y, z, face, seq, .. } if self.mirage_used(id, hand, [x, y, z], face) => self.ack(id, seq),
            ToGame::ClickTooSoon { id, x, y, z, face, seq } => {
                // `handleUseItemOn`: told like a click that may not be, with the build height.
                let d = self.world.dim();
                if (d.min_y()..d.max_y()).contains(&y) && self.players.get(&id).is_some_and(|p| !p.dead && in_reach(p, x, y, z, self.s.combat.block_reach_buffer)) {
                    match self.under_spawn_protection(id, [x, y, z]) {
                        true => self.spawn_protection_message(id, [x, y, z]),
                        false => self.build_limit_message(id, true),
                    }
                    self.resend_block(id, [x, y, z]);
                    self.resend_block(id, commands::face_step([x, y, z], face));
                }
                self.ack(id, seq);
            }
            ToGame::UseItemOn { id, hand, x, y, z, face, cursor, sneaking, seq } => {
                // Vanilla `handleUseItemOn` resends the clicked block and the one beside it
                // after every click in reach and in the build range, so a client that guessed
                // wrong is put right.
                let d = self.world.dim();
                let resend = face <= 5 && (d.min_y()..d.max_y()).contains(&y) && self.players.get(&id).is_some_and(|p| !p.dead && in_reach(p, x, y, z, self.s.combat.block_reach_buffer));
                let resend = resend && !self.brush_keeps_blocks(id, hand);
                if hand == 1 && (self.click_was_answered(id, player::ClickStep::OffOnBlock, seq) || self.main_hand_did(id)) {
                    if resend {
                        self.resend_block(id, [x, y, z]);
                        self.resend_block(id, commands::face_step([x, y, z], face));
                    }
                    return self.ack(id, seq);
                }
                let custom = hand == 0 && (d.min_y()..d.max_y()).contains(&y) && registry().is_custom(self.world.get_block(x, y, z));
                // Whoever clicks is behind the game events the click causes.
                self.eng.actor = Some(id);
                self.arm_click(id, hand);
                let shown = self.screens_shown();
                self.plugin_clicked(Some(([x, y, z], face, cursor)));
                self.use_item_on(id, hand, x, y, z, face, cursor, sneaking);
                self.plugin_clicked(None);
                if hand == 0 {
                    // (Not if the item was used on it: the client does that too, and is done.)
                    let took = custom && self.click.by_block;
                    self.block_took_click(id, took.then_some(seq));
                    self.main_hand_clicked(id, shown, true);
                }
                self.eng.actor = None;
                // Bedrock's server sends nothing back when the click opened a screen.
                let screen = self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock && p.menu.kind != MenuKind::Inventory && p.menu.block == Some([x, y, z]));
                if resend && !screen {
                    self.resend_block(id, [x, y, z]);
                    // (A frame that hangs there now is a block to a Bedrock player, who gets it
                    // at the end of the tick: the air would only make it flicker.)
                    let next = commands::face_step([x, y, z], face);
                    let bedrock = self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock);
                    if !bedrock || self.frames_at(next).is_empty() {
                        self.resend_block(id, next);
                    }
                }
                self.ack(id, seq);
            }
            ToGame::UseItem { id, hand, seq } => {
                let step = if hand == 0 { player::ClickStep::MainItem } else { player::ClickStep::OffItem };
                if self.click_was_answered(id, step, seq) || self.meal_click(id, hand) || hand == 1 && self.main_hand_did(id) {
                    return self.ack(id, seq);
                }
                self.arm_click(id, hand);
                let shown = self.screens_shown();
                self.block_answered = None;
                self.use_item(id, hand);
                if hand == 0 {
                    self.main_hand_clicked(id, shown, false);
                }
                self.ack(id, seq);
            }
            // (A Bedrock player's shield stays up while it sneaks.)
            ToGame::ReleaseUse { id } if self.shield_by_sneaking(id) || self.meal_let_go(id) => {}
            ToGame::ReleaseUse { id } => self.stop_using(id),
            ToGame::CancelUse { id } => self.cease_using(id),
            ToGame::SelectSlot { id, slot } => {
                if let Some(p) = self.players.get_mut(&id) {
                    let slot = (slot as usize).min(8);
                    // `handleSetCarriedItem`: what the main hand was using is used no longer.
                    let was = std::mem::replace(&mut p.inv.selected, slot);
                    if slot != was && p.using.as_ref().is_some_and(|u| u.hand == 0) {
                        p.using = None;
                        self.broadcast(Event::Using { id, hand: None });
                    }
                    self.plugin_hold_slot(id, was);
                }
            }
            ToGame::SwapHands { id } => {
                if !self.plugin_swap_hands(id) {
                    return;
                }
                if let Some(p) = self.players.get_mut(&id) {
                    if p.dead || p.gamemode == 3 {
                        return;
                    }
                    let (h, o) = (p.inv.held().clone(), p.inv.slots[inventory::OFFHAND].clone());
                    let sel = p.inv.selected;
                    p.put_away(sel);
                    p.put_away(inventory::OFFHAND);
                    p.inv.set(sel, o);
                    p.inv.set(inventory::OFFHAND, h);
                    if p.using.take().is_some() {
                        self.broadcast(Event::Using { id, hand: None });
                    }
                }
            }
            ToGame::DropHeld { id, all } => {
                if let Some(p) = self.players.get_mut(&id) {
                    if p.dead || p.gamemode == 3 {
                        return;
                    }
                    let sel = p.inv.selected;
                    let s = p.inv.remove(sel, if all { u8::MAX } else { 1 });
                    // (`setRemoteSlot`: a Java client has done it already.)
                    if p.snap.edition == Edition::Java {
                        p.inv.dirty &= !(1 << sel);
                    }
                    // (`ServerPlayer.drop`: with nothing to drop too.)
                    p.attack_ticker = 0;
                    if !s.is_empty() {
                        self.toss(id, s);
                    }
                }
            }
            ToGame::DropFrom { id, what } => {
                let Some(p) = self.players.get_mut(&id) else { return };
                let may = !p.dead && p.gamemode != 3;
                let there = |&(slot, n): &(usize, u8)| may && slot < inventory::MAIN_END && n > 0 && p.inv.slots[slot].count >= n;
                if let Some((slot, n)) = what.map(|(slot, n)| (slot as usize, n)).filter(there) {
                    let s = p.inv.remove(slot, n);
                    p.attack_ticker = 0;
                    self.toss(id, s);
                } else {
                    // Mojang's server does all of it or nothing. The client has taken it out already,
                    // so it is told what it has.
                    p.inv.all_dirty();
                }
            }
            ToGame::Guess { id, guess } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.guess = Some(guess);
                }
                return;
            }
            ToGame::Click { id, window, state_id, slot, button, mode } => {
                // (With a lectern's screen open the inventory's is not, and that one has nothing to click.)
                let lectern = self.reads_lectern(id);
                let Some(p) = self.players.get_mut(&id) else { return };
                let guess = p.guess.take();
                if window != p.menu.window || lectern || p.dead && p.snap.edition == Edition::Bedrock {
                    return;
                }
                if p.gamemode == 3 || p.dead {
                    // Spectators and the dead may look but not touch.
                    self.resync(id);
                    return;
                }
                // (`isValidSlotIndex`: -1 and -999 are beside the slots.)
                let no_slot = !(matches!(slot, -1 | -999) || (0..p.menu.slots.len() as i16).contains(&slot));
                if no_slot || self.players.get(&id).is_some_and(|p| self.screen_ends(p)) {
                    return;
                }
                // Nor does anyone in a plugin's item menu: the plugin hears the click.
                if self.plugin_menu_click(id, slot, button, mode) {
                    return;
                }
                // In a plugin's item menu it has a say, and clients know nothing of its rules.
                let theirs = self.plugin_menu_open(id);
                let Some(p) = self.players.get_mut(&id) else { return };
                let stale = state_id != p.inv.state(window);
                let click = |v: &mut menu::View| v.click(slot, button, mode);
                // (A number key moves whole stacks.)
                let used = p.emit.using.filter(|_| mode == mode::SWAP).map(|u| (u.slot, p.inv.slots[u.slot].id));
                let drops = if theirs { self.plugin_menu_use(id, click) } else { self.use_screen(id, click) };
                let kept = drops.is_none();
                let drops = drops.unwrap_or_default();
                if let (Some((s, item)), Some(p)) = (used, self.players.get_mut(&id))
                    && p.inv.slots[s].id != item
                {
                    p.put_away(s);
                }
                // (The key for the other hand puts things there without the sound of a shield.)
                if (mode, button) == (mode::SWAP, inventory::OFFHAND as u8)
                    && let Some(p) = self.players.get_mut(&id)
                {
                    p.hush_worn(inventory::OFFHAND);
                }
                match guess {
                    Some(guess) if !(theirs || kept || stale) => {
                        let guest = self.guest_items(id);
                        if let Some(p) = self.players.get_mut(&id) {
                            let cont = gather(&self.containers, &self.mobs.list, &p.ender, &guest, &p.menu);
                            p.menu.guessed(&guess, &cont, &mut p.inv);
                        }
                    }
                    // The client's view may differ from ours: resend everything.
                    _ if theirs || kept || stale || mode == mode::QUICK_CRAFT || mode == mode::PICKUP_ALL => self.resync(id),
                    _ => {}
                }
                for d in drops {
                    self.toss(id, d);
                }
            }
            ToGame::StackRequest { id, req, actions } => {
                let Some(p) = self.players.get(&id) else { return };
                let blocked = if p.dead {
                    Some("dead")
                } else if p.gamemode == 3 {
                    Some("spectator")
                } else if self.plugin_menu_request(id, &actions) {
                    Some("a plugin's item menu")
                } else {
                    None
                };
                let result = match blocked {
                    Some(e) => Err(e),
                    None => {
                        let act = |v: &mut menu::View| {
                            v.apply_request(&actions).map(|(changed, drops)| {
                                // The response carries these slots; no separate update for them.
                                let slots: Vec<(inventory::ReqSlot, ItemStack)> = changed
                                    .into_iter()
                                    .map(|s| match s {
                                        // A response names a slot's item but not its data: a
                                        // filled map (a new one after locking or zooming out)
                                        // also gets a slot update, so the client learns its id.
                                        inventory::ReqSlot::Slot(i) => {
                                            if v.inv.slots[i as usize].component("map_id").is_none() {
                                                v.inv.dirty &= !(1u64 << i);
                                            }
                                            (s, v.inv.slots[i as usize].clone())
                                        }
                                        inventory::ReqSlot::Menu(i) => (s, v.menu.mark_sent(i as usize, v.cont, v.inv)),
                                        _ => {
                                            if v.inv.cursor.component("map_id").is_none() {
                                                v.inv.cursor_dirty = false;
                                            }
                                            (s, v.inv.cursor.clone())
                                        }
                                    })
                                    .collect();
                                (slots, drops)
                            })
                        };
                        if self.plugin_menu_open(id) {
                            self.plugin_menu_use(id, act).unwrap_or(Err("the plugin keeps it"))
                        } else {
                            self.use_screen(id, act).unwrap_or(Err("a plugin does not let them"))
                        }
                    }
                };
                let Some(p) = self.players.get_mut(&id) else { return };
                match result {
                    Ok((slots, drops)) => {
                        p.send(Event::StackResponse { req, ok: true, slots });
                        self.screen_surprise(id);
                        for d in drops {
                            self.toss(id, d);
                        }
                    }
                    Err(e) => {
                        log::debug!("{}: item stack request {req} refused: {e}", p.snap.name);
                        p.send(Event::StackResponse { req, ok: false, slots: Vec::new() });
                    }
                }
            }
            ToGame::CloseScreen { id } => self.close_top_screen(id, false),
            ToGame::Button { id, window, button } => {
                // A lectern's screen is kept outside the menu framework (lectern.rs).
                if self.lectern_button(id, window, button) {
                    return;
                }
                let Some(p) = self.players.get(&id) else { return };
                if p.dead || p.gamemode == 3 || window != p.menu.window {
                    return;
                }
                // (Vanilla says nothing when a button does nothing; a Bedrock client is put right.)
                let bedrock = p.snap.edition == Edition::Bedrock;
                let done = self.use_screen(id, |v| v.button(button));
                if done.is_none() || done == Some(false) && bedrock {
                    self.resync(id);
                }
            }
            ToGame::SelectTrade { id, item } => self.select_trade(id, item),
            ToGame::Rename { id, name } => {
                let Some(p) = self.players.get(&id) else { return };
                if p.dead || p.gamemode == 3 {
                    return;
                }
                self.with_view(id, |v| v.rename(&name));
            }
            ToGame::CrafterSlot { id, window, pos, slot, enabled } => {
                // Vanilla `CrafterBlockEntity.setSlotState`: only empty grid slots switch.
                let Some(p) = self.players.get(&id) else { return };
                if p.dead || p.gamemode == 3 || p.menu.kind != MenuKind::Crafter {
                    return;
                }
                if window.is_some_and(|w| w != p.menu.window) || pos.is_some_and(|b| Some(b) != p.menu.block) {
                    return;
                }
                let (Some(Store::Block(b)), Ok(slot @ 0..9)) = (p.menu.sources.first().copied(), usize::try_from(slot)) else { return };
                let Some(c) = self.containers.get_mut(&b) else { return };
                if !c.items[slot].is_empty() {
                    return;
                }
                if let Some(super::machine::Machine::Crafter(m)) = &mut c.machine {
                    if m.disabled[slot] == enabled {
                        m.disabled[slot] = !enabled;
                        c.machine_dirty = true;
                    }
                }
            }
            ToGame::MapRequest { id, map } => self.map_request(id, map),
            ToGame::SetBeacon { id, primary, secondary } => {
                let Some(p) = self.players.get(&id) else { return };
                if p.dead || p.menu.kind != MenuKind::Beacon {
                    return;
                }
                match self.use_screen(id, |v| v.set_beacon(primary, secondary)) {
                    None => self.resync(id),
                    // `handleSetBeaconPacket`: no client asks for what it can't have.
                    Some(false) => self.kick(id, Text::key("multiplayer.disconnect.generic")),
                    Some(true) => {}
                }
            }
            ToGame::PlaceRecipe { id, .. } if self.reads_lectern(id) => {}
            ToGame::PlaceRecipe { id, window, display, max } => {
                let Some(p) = self.players.get_mut(&id) else { return };
                if p.dead || p.gamemode == 3 || window != p.menu.window {
                    return;
                }
                let Some(d) = recipe::recipes().displays.get(display as usize) else { return };
                if !p.book.known.contains(&d.recipe) {
                    return;
                }
                let recipe = d.recipe;
                let Some(ghost) = self.use_screen(id, |v| v.place_recipe(recipe, max)) else { return self.resync(id) };
                let Some(p) = self.players.get(&id) else { return };
                if ghost {
                    p.send(Event::GhostRecipe { window, display });
                }
            }
            ToGame::BookSettings { id, book, open, filtering } => {
                if let Some(p) = self.players.get_mut(&id) {
                    if let Some(b) = p.book.settings.get_mut(book as usize) {
                        *b = [open, filtering];
                    }
                }
            }
            ToGame::RecipeSeen { id, display } => {
                if let (Some(p), Some(d)) = (self.players.get_mut(&id), recipe::recipes().displays.get(display as usize)) {
                    p.book.highlight.remove(&d.recipe);
                }
            }
            ToGame::CreativeSet { id, slot, item } => {
                if let Some(p) = self.players.get_mut(&id) {
                    if p.gamemode != 1 {
                        return;
                    }
                    // handleSetCreativeModeSlot: a stack too big for its item is no stack.
                    if item.count as i32 > item.max_stack() as i32 {
                        return;
                    }
                    let place = slot.map(|i| i as usize);
                    if !self.creative_may(id, place, &item) {
                        return self.resync(id);
                    }
                    let Some(p) = self.players.get_mut(&id) else { return };
                    match slot {
                        Some(i) if (i as usize) < inventory::SIZE && i as usize != inventory::RESULT => {
                            let i = i as usize;
                            p.put_away(i);
                            p.inv.set(i, item);
                            // (`setRemoteSlot`: the client has it there already.)
                            if p.menu.kind == menu::MenuKind::Inventory {
                                p.inv.dirty &= !(1 << i);
                            }
                            if i >= inventory::CRAFT {
                                self.with_view(id, |v| v.update_result());
                            }
                            self.tell_inventory(id);
                        }
                        Some(_) => {}
                        None => {
                            // `dropSpamThrottler`.
                            let thrown = &mut self.cmd.conns.entry(id).or_default().thrown;
                            if *thrown >= 1480 {
                                log::warn!("Player {} was dropping items too fast in creative mode, ignoring.", self.players[&id].snap.name);
                                return;
                            }
                            *thrown += 20;
                            if !item.is_empty() {
                                self.toss(id, item);
                            }
                        }
                    }
                }
            }
            ToGame::PickBlock { id, x, y, z, data } => self.pick_block(id, [x, y, z], data),
            ToGame::PickEntity { id, target, data } => self.pick_entity(id, target, data),
            ToGame::PickSlot { id, slot } => self.pick_slot(id, slot as usize),
            ToGame::Attack { id, target } => {
                self.plugin_struck(id);
                if !self.grip_clicked(id, target, 0, true) && self.within_border(id, target) && self.guard_blow(id, target) {
                    let blow = self.blow_at(id, target);
                    self.attack(id, target);
                    if let Some((whom, charge)) = blow {
                        let whom = self.api_entity(whom.id).or(Some(whom));
                        self.plugin_blow(id, whom, charge);
                    }
                }
            }
            ToGame::InteractEntity { hand: 1, id, .. } if self.main_hand_did(id) => {}
            ToGame::InteractEntity { id, target, hand, at } => {
                self.arm_click(id, hand);
                let shown = self.screens_shown();
                self.block_answered = None;
                if !self.grip_clicked(id, target, hand, false) && self.within_border(id, target) && self.plugin_interact_entity(id, target, hand) {
                    self.interact_mob_at(id, target, hand, at)
                }
                if hand == 0 {
                    self.main_hand_clicked(id, shown, true);
                }
            }
            ToGame::LookAt { id, target } => self.touch_look(id, target),
            ToGame::LeaveBed { id } => self.leave_bed(id),
            ToGame::Dismount { id } => {
                if self.players.get(&id).is_some_and(|p| p.vehicle.is_some()) {
                    self.stop_riding(id);
                }
            }
            ToGame::MoveVehicle { id, pos, yaw, pitch, on_ground } => self.move_vehicle(id, pos, yaw, pitch, on_ground),
            ToGame::Paddle { id, left, right } => self.paddle_boat(id, left, right),
            ToGame::CartCommand { id, entity, command, track_output } => self.set_cart_command(id, entity, command, track_output),
            ToGame::SteerBoat { id, keys } => self.steer_boat(id, keys),
            ToGame::Input { id, keys, stick, server } => {
                if let Some(p) = self.players.get_mut(&id) {
                    p.ride_keys = keys & 63;
                    p.ride_stick = stick.map(|s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 });
                    p.server_steers = server;
                }
            }
            ToGame::RideJump { id, scale } => self.ride_jump(id, scale),
            ToGame::VehicleInventory { id } => {
                if let Some(v) = self.players.get(&id).and_then(|p| p.vehicle) {
                    self.open_vehicle(id, v);
                }
            }
            ToGame::Sprint { id, on } => {
                if let Some(p) = self.players.get_mut(&id) {
                    if p.sprinting != on {
                        p.sprinting = on;
                        p.refresh_attrs();
                        self.plugin_sprint(id, on);
                    }
                }
            }
            ToGame::Glide { id, on } => self.player_glide(id, on),
            ToGame::Respawn { id } => {
                if self.players.get(&id).is_some_and(|p| p.dead || p.portal.won_game) {
                    self.demo_begins(id);
                }
                let died = self.players.get(&id).is_some_and(|p| p.dead && !p.portal.won_game);
                self.respawn(id);
                // Vanilla `handleClientCommand`: in hardcore the dead come back as spectators.
                if died && self.cmd.admin.settings.hardcore {
                    self.enter_player(id);
                    self.set_gamemode(id, 3);
                }
            }
            ToGame::Stop { .. } | ToGame::Freeze { .. } | ToGame::Thaw | ToGame::Discard { .. } => {} // handled by the game loop
            ToGame::Hold { dirs, reply } => _ = reply.send(self.this_moment(dirs)),
            ToGame::KeepHistory(pen) => self.log = Some(Box::new(history::Scribe::new(pen))),
            ToGame::Tell { who, text } => {
                if let Some(p) = who.and_then(|w| self.players.all().find(|p| p.snap.uuid == w)) {
                    p.send(Event::Message { text: Arc::new(text), overlay: false });
                }
            }
        }
        if let Some((id, command)) = spam {
            self.count_spam(id, command);
        }
        // Inventory, health and equipment changes of whoever did it go out right away, not at the
        // next tick; so does everything after a command. The rest waits for the tick, like the
        // blocks (vanilla looks for all of it once a tick).
        match answers {
            Answers::All => self.flush(),
            Answers::To(id, hit) => {
                self.tell_news(&[id]);
                if let Some(hit) = hit.filter(|h| *h != id) {
                    self.tell_news(&[hit]);
                }
                self.near.forget();
            }
            Answers::Later => self.near.forget(),
        }
        if let Some(id) = near {
            self.may_have_left_home(id);
        }
    }

    /// A player's skin for the other edition arrived after they joined (it had to be
    /// downloaded or signed first), or a Bedrock player changed skins: everyone who shows
    /// the player is told, in every dimension (the player list is global).
    fn skin_ready(&mut self, id: i32, bedrock: Option<SkinData>, java: Option<Arc<[crate::java::auth::Property]>>) {
        if self.plugins.skins.keep_own(id, &java, &bedrock) {
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let (to_java, to_bedrock) = (java.is_some(), bedrock.is_some());
        if let Some(skin) = bedrock {
            p.snap.skin = Some(skin);
        }
        if let Some(properties) = java {
            p.snap.properties = properties;
        }
        let (player, told) = (p.snap.clone(), p.told_at());
        self.broadcast(Event::PlayerSkin { player, told, java: to_java, bedrock: to_bedrock });
    }

    /// Whether there is no room for this player.
    fn full_for(&self, uuid: Uuid) -> bool {
        self.all_players() + self.returning.len() >= self.s.max_players && !self.expects(uuid) && !self.players.all().any(|p| p.snap.uuid == uuid) && !self.is_elsewhere(uuid)
    }

    /// `PlayerList.canPlayerLogin`: bans, the whitelist, the player limit.
    fn login_refusal(&mut self, uuid: Uuid, name: &str, ip: Option<std::net::IpAddr>, full: bool) -> Option<Text> {
        let reason = match self.cmd.admin.login_refusal(uuid, name, ip, full) {
            Some(r) => r,
            None => self.linked_ban(uuid)?,
        };
        let admin = &self.cmd.admin;
        let hint = if admin.knocked.first().is_some_and(|k| k.0 == uuid) { format!(" (whitelist add {} lets them in)", admin.typed_name(uuid, name)) } else { String::new() };
        log::info!("{name} was refused: {}{hint}", reason.to_plain());
        Some(reason)
    }

    /// Who is banned as one of two linked accounts is not let in as the other.
    fn linked_ban(&mut self, uuid: Uuid) -> Option<Text> {
        let l = self.cmd.control.links.of(uuid)?;
        [l.java, l.bedrock].iter().find_map(|a| self.cmd.admin.ban_refusal(a.uuid, &a.name))
    }

    /// Why somebody who was let in before may not go on: what makes players who are online leave (a
    /// ban of them, of their address or of the account theirs is linked to, an enforced whitelist).
    fn sent_away_since(&mut self, uuid: Uuid, name: &str, ip: Option<std::net::IpAddr>) -> Option<Text> {
        if self.cmd.admin.settings.enforce_whitelist {
            return self.login_refusal(uuid, name, ip, false);
        }
        let admin = &mut self.cmd.admin;
        let reason = admin.ban_refusal(uuid, name).or_else(|| ip.and_then(|ip| admin.ip_ban_refusal(&ip.to_string())));
        reason.or_else(|| self.linked_ban(uuid))
    }

    /// `ServerLoginPacketListenerImpl.verifyLoginAndFinishConnectionSetup`.
    fn admit(&mut self, uuid: Uuid, name: &str, ip: std::net::IpAddr) -> Option<Text> {
        // (Plugins may have room for them, and are asked when they join.)
        let full = self.full_for(uuid) && !self.plugins.wants(crate::plugin::Ev::Login);
        let refused = self.login_refusal(uuid, name, Some(ip), full);
        if refused.is_none() {
            self.send_away_twins(|p| p.snap.uuid == uuid);
            self.send_away_elsewhere(uuid);
        }
        refused
    }

    /// `PlayerList.disconnectAllPlayersWithProfile`: the new login wins.
    fn send_away_twins(&mut self, twin: impl Fn(&Player) -> bool) {
        self.send_away(twin, &Text::key("multiplayer.disconnect.duplicate_login"));
    }

    /// Have players leave at once, their files written.
    fn send_away(&mut self, whom: impl Fn(&Player) -> bool, why: &Text) {
        let old: Vec<i32> = self.players.all().filter(|p| whom(p)).map(|p| p.snap.id).collect();
        for id in old {
            self.enter_player(id);
            self.kick(id, why.clone());
            self.leave(id);
        }
    }

    /// A player's connection is gone.
    fn leave(&mut self, id: i32) {
        self.cmd.ips.remove(&id);
        self.is_coming(id, false);
        self.live_stats_leave(id);
        self.cameras_forget(id);
        self.adv_leave(id);
        self.cmd.borders.forget(id);
        self.stats_leave(id);
        self.leave_bed_on_quit(id);
        self.block_player_left(id);
        // Whatever is on the cursor or in a crafting grid stays behind (but for a restart that
        // the player does not notice). It falls where a rider steps down, who is saved in the seat.
        let seat = self.players.get(&id).map(|p| p.snap.pos).zip(self.steps_down_to(id));
        if let Some((_, [x, y, z])) = seat
            && let Some(p) = self.players.get_mut(&id)
        {
            p.snap.pos = Pos { x, y, z, ..p.snap.pos };
        }
        match self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Java) && !self.parking {
            true => self.screens_go(id),
            false => self.close_screen(id, false),
        }
        if let Some((seat, _)) = seat
            && let Some(p) = self.players.get_mut(&id)
        {
            p.snap.pos = seat;
        }
        self.guests_leave(id);
        self.debug.ask(id, 0);
        self.plugin_quit(id);
        // `ServerGamePacketListenerImpl.removePlayerFromWorld`.
        let line = match self.players.get(&id).map(|p| (p.snap.uuid, p.snap.name.clone())) {
            // (Who a live update carries over does not leave.)
            Some((uuid, name)) if !self.parking => {
                let msg = crate::text::Text::tr("multiplayer.player.left", vec![self.profile_display_name(uuid, &name)]).color("yellow");
                self.plugin_announce(id, crate::plugin::Announcement::Quit, msg)
            }
            _ => None,
        };
        self.leave_vehicle_on_quit(id);
        self.leave_pearls_on_quit(id);
        self.land.forget(id);
        self.filter_left(id);
        if let Some(p) = self.players.remove(&id) {
            self.count_online();
            if !self.parking {
                log::info!("{} left; {} online", p.snap.name, self.players.total());
            }
            let data = self.save_player(&p, false);
            self.away_from_now(p.snap.uuid, data);
            // (What they took out of a stash is in their own file now.)
            self.plugins.stashes.left(p.snap.uuid);
            self.save_due_stashes();
            self.maps_forget(id);
            if !self.parking {
                self.cmd.control.notify().send("players/left", || crate::management::player_json(p.snap.uuid, &p.snap.name));
            }
            self.broadcast(Event::PlayerLeft { id, uuid: p.snap.uuid });
            if p.name_tag.is_some() {
                self.tag_gone(&p.snap.name);
            }
            if let Some(line) = line {
                self.broadcast_message(line);
            }
        }
        self.update_sleeping_list();
    }

    #[allow(clippy::too_many_arguments)]
    fn join(&mut self, uuid: Uuid, name: Arc<str>, edition: Edition, properties: Arc<[crate::java::auth::Property]>, bedrock: Option<Arc<BedrockProfile>>, skin: Option<SkinData>, ip: Option<std::net::IpAddr>, saved: Option<crate::nbt::Compound>, resume: Option<super::Resume>, tx: EventTx, reply: oneshot::Sender<Result<JoinInfo, super::Refusal>>) {
        // (First, so that nothing of who is turned away stays here.)
        let (language, played_on) = (self.tongue(uuid), self.game_of(uuid));
        // Vanilla reports activity when the session server confirms a login (online mode).
        if resume.is_none() && self.cmd.admin.settings.online_mode {
            self.cmd.control.notify().login_activity();
        }
        // Bans, the whitelist and the player limit (vanilla `PlayerList.canPlayerLogin`). A
        // player a live update carried over was let in before, and the place of one whose game joins
        // anew after it was kept.
        // And somebody who comes to a helper was let in by the lead.
        let let_in = resume.is_some() || self.helps();
        let full = !let_in && self.full_for(uuid);
        let asked = self.plugins.wants(crate::plugin::Ev::Login);
        if !let_in
            && let Some(reason) = self.login_refusal(uuid, &name, ip, full && !asked)
        {
            let _ = reply.send(Err(reason.into()));
            return;
        }
        // (What makes players who are online leave holds for them too.)
        if resume.as_ref().is_some_and(|r| r.anew)
            && let Some(reason) = self.sent_away_since(uuid, &name, ip)
        {
            let _ = reply.send(Err(reason.into()));
            return;
        }
        let (refused, admitted) = self.plugin_login(&name, uuid, edition, ip);
        if let Some(reason) = refused {
            log::info!("{name} was refused by a plugin: {reason}");
            let _ = reply.send(Err(reason.into()));
            return;
        }
        if full
            && asked
            && !admitted
            && let Some(reason) = self.login_refusal(uuid, &name, ip, true)
        {
            let _ = reply.send(Err(reason.into()));
            return;
        }
        // Linked while they were on their way in: their save is the Java account's now.
        if resume.is_none() && edition == Edition::Bedrock && self.cmd.control.links.plays_as(uuid).is_some() {
            let _ = reply.send(Err("Your accounts are linked. Please join again.".into()));
            return;
        }
        if edition == Edition::Java {
            self.cmd.control.links.java_name(uuid, &name);
        }
        let known_as = self.cmd.admin.known_as(uuid).unwrap_or_else(|| name.to_string());
        self.cmd.admin.remember(uuid, &name);
        // The same account again (a Bedrock player, or two logins at once): the new one wins,
        // and goes on with what the old one had. Without accounts a name is all there is to
        // tell by. With them, two people may have the same name on Java and on Bedrock:
        // neither may put the other out.
        let accounts = self.cmd.admin.settings.online_mode;
        self.send_away_twins(|p| p.snap.uuid == uuid || *p.snap.name == *name && (!accounts || p.snap.edition == edition));
        // (With several machines the file is the only truth: they may have been elsewhere since they left here.)
        let back = self.away_back(uuid);
        let saved = back.filter(|_| self.s.seat.is_none()).or(saved);
        // A resumed player keeps the entity id its client knows itself by.
        let id = match &resume {
            Some(r) if r.id > 0 && !self.players.all().any(|p| p.snap.id == r.id) && !self.entities.contains_key(&r.id) => {
                self.next_id = self.next_id.max(r.id.wrapping_add(1).max(1));
                r.id
            }
            Some(r) if !r.anew => {
                let _ = reply.send(Err("The server was updated. Please join again.".into()));
                return;
            }
            // (Something else may have got the number while a client heard everything anew. It is told
            // of another one then, as of all the rest.)
            _ => self.alloc_id(),
        };
        // (Who played a Bedrock world alone has no name in it. They have it only once, so nobody gets it
        // who is turned away.)
        let saved = saved.or_else(|| crate::world::crossing::claim(&self.world.dir, &name, self.cmd.admin.is_op(uuid, &name)));
        // Whether they were here before the update, and never left as far as anybody knows; and
        // whether their game joins anew for it.
        let stays = resume.is_some() || self.expects(uuid);
        let anew = resume.as_ref().map_or(stays, |r| r.anew);
        // A player with no saved position appears somewhere around the world spawn (the
        // game rule `respawn_radius`).
        let world_spawn = self.world.spawn_as_set();
        let (sx, sy, sz) = if saved.is_none() {
            let [x, y, z] = self.shared_spawn_pos(world_spawn);
            (x, y, z)
        } else {
            self.world.spawn()
        };
        let spawn = Pos { x: sx, y: sy, z: sz, yaw: world_spawn.yaw, pitch: world_spawn.pitch, on_ground: true };
        let snap = PlayerSnapshot { id, uuid, name: name.clone(), edition, pos: spawn, gamemode: self.s.gamemode, properties, bedrock, skin, equipment: Arc::new(Default::default()), look: Default::default(), attrs: Default::default(), dim: world_spawn.dim, shoulders: [None; 2], on_body: None, list_name: None, list_order: 0, shown_name: None, op: false, chat_key: None };
        let mut p = Player::new(snap, tx, self.s.gamemode);
        p.language = language;
        p.played_on = played_on;
        p.newcomer = saved.is_none();
        p.snap.op = self.cmd.admin.level(uuid, &name) >= 2;
        if let Some(c) = saved {
            if let Some(pos) = p.load_nbt(c) {
                p.snap.pos = pos;
            }
        }
        // In a world that was taken back to a backup they come from where their client is.
        let home = resume.as_ref().filter(|r| !r.anew).and_then(|r| r.from).map(|from| {
            let home = (p.snap.dim, p.snap.pos);
            let [x, y, z] = from.pos;
            (p.snap.dim, p.snap.pos) = (from.dim, Pos { x, y, z, yaw: from.yaw, pitch: from.pitch, on_ground: false });
            (home, from.dead)
        });
        // `calculateGameModeForNewPlayer`. (After a live update they are where they were.)
        if self.cmd.admin.settings.force_gamemode && !stays {
            p.gamemode = self.s.gamemode;
        }
        // `GameType.updatePlayerAbilities`.
        p.flying = p.gamemode == 3 || p.gamemode == 1 && p.flying;
        // The player comes back in the dimension they left from.
        self.enter(p.snap.dim);
        p.melee.grounded = p.snap.pos.on_ground;
        p.melee.support_told = self.tick;
        p.last_held = p.inv.held().id;
        p.snap.gamemode = p.gamemode;
        p.snap.equipment = Arc::new(p.equipment());
        p.melee.no_cooldown = !self.s.combat.cooldown;
        p.dress();
        p.scale_now = p.attr(super::attribute::SCALE);
        p.snap.look = Arc::new(p.look());
        let tags = p.shoulder.clone();
        p.snap.shoulders = self.shoulder_state(&tags, [None; 2]);
        p.effects_dirty = false;
        p.new_body();
        p.cannot_see = self.hidden_from(id, uuid, &name);
        // In the order they joined, as vanilla lists them.
        let mut others: Vec<PlayerSnapshot> = self.players.all().filter(|o| !p.cannot_see.contains(&o.snap.id)).map(|o| o.snap.clone()).collect();
        self.came_here(id);
        others.extend(self.others().cloned());
        others.sort_unstable_by_key(|o| o.id);
        p.sky = self.time.skies.of(p.snap.dim).map(|_| self.sky_told(p.snap.dim, p.snap.pos.x, p.snap.pos.z));
        let info = JoinInfo { id, spawn: p.snap.pos, dim: p.snap.dim, world: self.world.clone(), gamemode: p.gamemode, flight: p.flight(), own: p.spawn_info(), others, time: self.time_told_in(p.snap.dim), weather: self.weather_for(&p), difficulty: self.s.difficulty, difficulty_locked: self.cmd.admin.settings.difficulty_locked, default_gamemode: self.s.gamemode, rules: self.rules.values(), game: None };
        p.limited_crafting = self.rules.bool("limited_crafting");
        let had_stats = resume.as_ref().map(|r| r.busy.live_stats);
        if let Some(r) = resume {
            p.sprinting = r.sprinting;
            p.env.sneaking = r.sneaking;
            p.go_on(&r.busy, self.tick);
            self.land.take_mail(id, r.mail.iter().filter_map(crate::cluster::read_mail).collect());
        }
        p.carried_over = stays;
        p.told_anew = anew;
        // log-ips: the address in brackets, or "IP hidden", like vanilla.
        let addr = match ip {
            Some(ip) if self.cmd.admin.settings.log_ips => format!("/{ip}"),
            Some(_) => "IP hidden".into(),
            None => "local".into(),
        };
        let verb = if stays { "carried on" } else { "joined" };
        log::info!("{name}[{addr}] {verb} ({edition:?}, entity {id}, {}); {} online", p.snap.dim.key(), self.players.total() + 1);
        // (Whoever wanted to join may have gone meanwhile.)
        if !crate::journal::outside(|| reply.send(Ok(info)).is_ok()) {
            return;
        }
        self.is_back(uuid);
        // Initial state, sent after the connection has its join reply.
        p.inv.begin();
        p.health_dirty = true;
        p.xp_dirty = true;
        // A resumed client may have picked another slot meanwhile: its own word comes next.
        if anew || !stays {
            p.send(Event::SelectSlot(p.inv.selected as u8));
        }
        for e in &p.effects {
            p.send(Event::EffectSet { effect: e.id, amplifier: e.amplifier, duration: e.duration, flags: e.java_flags(false), new: true });
        }
        let recipes = p.book.known.iter().map(|&r| (r, p.book.highlight.contains(&r))).collect();
        p.send(Event::RecipeBook { settings: p.book.settings, recipes });
        let held: Vec<u16> = p.inv.slots.iter().filter(|s| !s.is_empty()).map(|s| s.id).collect();
        let new = p.book.taught(&p.inv, &held);
        if !new.is_empty() {
            p.send(Event::RecipesUnlocked(new));
        }
        if p.dead {
            // (Nobody remembers what of: vanilla leaves that line empty.)
            let message = match edition {
                Edition::Java => crate::text::Text::empty(),
                Edition::Bedrock => crate::text::Text::tr("death.attack.generic", vec![crate::text::Text::plain(name.to_string())]),
            };
            p.send(Event::YouDied { message: Arc::new(message), at: p.spawn_info().death_place().unwrap_or_default() });
        }
        let level = self.cmd.admin.level(uuid, &name);
        if edition == Edition::Java {
            let tree = self.plugins.tree_for(uuid, level);
            p.send(Event::Commands { level, tree: self.with_cross_save(tree, edition), lists: None });
        }
        if self.cmd.distances.is_some() {
            p.send(self.distances_for(&p));
        }
        if p.snap.shoulders.iter().any(Option::is_some) {
            p.send(Event::Shoulders { id, shoulders: p.snap.shoulders });
        }
        let mount = p.root_vehicle.take();
        let pearls = std::mem::take(&mut p.pearls);
        self.players.insert(id, p);
        self.mobs.look_now = true;
        // `PlayerList.placeNewPlayer`: everyone already in the game hears of it, before they
        // see the player (a plugin may have the line otherwise, or hide the player).
        let line = match stays {
            true => None,
            false => {
                let shown = self.profile_display_name(uuid, &name);
                let msg = if known_as.eq_ignore_ascii_case(&name) { Text::tr("multiplayer.player.joined", vec![shown]) } else { Text::tr("multiplayer.player.joined.renamed", vec![shown, Text::plain(known_as)]) }.color("yellow");
                self.plugin_announce(id, crate::plugin::Announcement::Join, msg)
            }
        };
        let Some(snap) = self.players.get(&id).map(|p| p.snap.clone()) else { return };
        let joined = Arc::new(Event::PlayerJoined(snap));
        for p in self.players.all().filter(|p| p.snap.id != id && !p.cannot_see.contains(&id)) {
            let _ = p.tx.send(joined.clone());
        }
        self.tell_machines(&joined);
        if let Some(line) = line {
            self.message_except(Some(id), line);
        }
        if !stays {
            self.cmd.control.notify().send("players/joined", || crate::management::player_json(uuid, &name));
            self.filter_joined(id);
        }
        if let Some((home, dead)) = home {
            self.come_home(id, home, dead);
        }
        self.track_players();
        if let Some(mount) = mount {
            self.restore_root_vehicle(id, &mount);
        }
        self.restore_pearls(&pearls);
        if let Some(ip) = ip {
            self.cmd.ips.insert(id, ip);
        }
        self.cmd.conns.insert(id, Default::default());
        self.cmd.conns.entry(id).or_default().last_sign = self.tick;
        if edition == Edition::Bedrock {
            self.send_commands(id);
        } else if self.plugins.running() {
            self.tell_server_menu(id);
        }
        self.count_online();
        self.join_with_team(id);
        self.scoreboard_sync(id);
        self.tags_join(id);
        self.bossbar_sync(id);
        self.adv_join(id);
        self.stats_join(id);
        self.send_post_effects(id);
        self.tell_own_of_bedrock(id);
        self.border_sync(id);
        self.tick_rate_sync(id);
        // (`ServerLevel.onTrackingStart`.)
        self.in_ent_level(id, |s| s.update_sleeping_list());
        self.live_stats_join(id, had_stats);
        self.plugin_join(id);
    }

    /// The world was taken back to a backup: whoever carried on is put where they were in it.
    /// `dead`: their client shows that they died, which they have not done yet.
    fn come_home(&mut self, id: i32, (dim, pos): (Dim, Pos), dead: bool) {
        self.enter_player(id);
        if dim != self.dim() {
            return self.change_dimension(id, dim, pos, dead);
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        p.snap.pos = pos;
        p.moved = false;
        p.new_body();
        if dead && !p.dead {
            p.send(Event::YouRespawned { pos, own: Box::new(p.spawn_info()), why: Crossing::Rebirth });
            p.send(Event::Look { id, look: p.snap.look.clone() });
        } else {
            p.send(Event::Teleport(pos));
        }
    }

    /// Player `id` is told at the end of the tick that what they did to a block was seen, after
    /// what came of it (`flush`).
    fn ack(&mut self, id: i32, seq: i32) {
        // (`hasClientLoaded`: whatever the dead do goes unanswered.)
        if let Some(p) = self.players.get_mut(&id).filter(|p| !p.dead) {
            p.ack = p.ack.max(seq);
        }
    }

    // ---------- movement, falling, hunger from movement ----------

    /// `updateAwaitingTeleport`: who has yet to answer a teleport may still look around.
    fn only_turned(&mut self, id: i32, yaw: f32, pitch: f32) {
        if let Some(p) = self.players.get_mut(&id).filter(|p| !p.dead) {
            (p.snap.pos.yaw, p.snap.pos.pitch, p.moved) = (yaw, pitch, true);
            self.any_moved = true;
        }
    }

    fn moved(&mut self, id: i32, pos: Pos) {
        let Some(p) = self.players.get_mut(&id) else { return };
        // The client is in the new dimension once it moves there (vanilla
        // `hasChangedDimension` on the teleport confirmation that comes first).
        p.portal.changing = false;
        // (All that is heard of the dead is that a Java client is where it was put.)
        let gone = p.laid_to_rest();
        if gone || p.snap.pos == pos {
            p.move_tick = 0;
            if !gone && p.vehicle.is_none() && p.sleep.bed.is_none() {
                if pos.on_ground && !p.melee.stopped_below {
                    let feet = p.feet();
                    self.tell_support(id, feet);
                }
                if let Some(pos) = self.guard_move(id, pos) {
                    self.stays(id, pos);
                }
            }
            return;
        }
        // Asleep, the player stays in bed: vanilla puts them back if they stray a block away.
        if p.sleep.bed.is_some() {
            let o = p.snap.pos;
            if (pos.x - o.x).powi(2) + (pos.y - o.y).powi(2) + (pos.z - o.z).powi(2) > 1.0 {
                p.send(Event::Teleport(Pos { yaw: pos.yaw, pitch: pos.pitch, ..o }));
            }
            return;
        }
        // A passenger's position comes from its seat (vanilla handleMovePlayer only takes
        // the rotation while riding).
        if let Some(v) = p.vehicle {
            // A Bedrock client cannot sit on an item or falling block: put back, it stays on.
            let o = p.snap.pos;
            let strayed = (pos.x - o.x).powi(2) + (pos.y - o.y).powi(2) + (pos.z - o.z).powi(2) > 0.04;
            if strayed && p.snap.bedrock.is_some() && self.tick % 4 == 0 && self.entities.contains_key(&v) {
                p.send(Event::Teleport(Pos { yaw: pos.yaw, pitch: pos.pitch, ..o }));
            }
            if (p.snap.pos.yaw, p.snap.pos.pitch) != (pos.yaw, pos.pitch) {
                (p.snap.pos.yaw, p.snap.pos.pitch) = (pos.yaw, pos.pitch);
                p.moved = true;
                self.any_moved = true;
            }
            return;
        }
        let (old, java, held_up) = (p.snap.pos, p.snap.edition == Edition::Java, p.melee.stopped_below);
        let Some(pos) = self.guard_move(id, pos) else { return };
        let (pos, went) = if java {
            if self.moves_too_fast(id, pos) {
                let Some(p) = self.players.get(&id) else { return };
                log::warn!("{} moved too quickly! {},{},{}", p.snap.name, pos.x - old.x, pos.y - old.y, pos.z - old.z);
                self.put_back(id, old);
                return;
            }
            let Some(went) = self.client_went(id, pos) else { return };
            if let Some(p) = self.players.get_mut(&id).filter(|_| went.asked[1] != 0.0) {
                p.melee.stopped_below = went.asked[1] < 0.0 && went.moved[1] != went.asked[1];
            }
            if !went.fine {
                if let Some(p) = self.players.get_mut(&id) {
                    // It jumped all the same, and met what it met (`jumpFromGround` and `move`
                    // come before the look at where that led).
                    let (jumps, sprinting) = (p.melee.grounded && !pos.on_ground && pos.y > old.y, p.sprinting);
                    p.tracker.force |= jumps;
                    if went.asked[1] != 0.0 {
                        p.stands(p.melee.stopped_below, went.to, went.moved);
                    }
                    let on_foot = p.melee.grounded;
                    if jumps {
                        self.jumped(id, sprinting);
                    }
                    self.walked(id, went.moved, went.to, on_foot);
                }
                self.put_back(id, pos);
                self.player_falls(id, old, Pos { on_ground: pos.on_ground, ..old });
                return;
            }
            (pos, Some(went))
        } else {
            let far = (pos.x - old.x).abs().max((pos.y - old.y).abs()).max((pos.z - old.z).abs());
            if far > super::LONGEST_MOVE && self.rules.bool("player_movement_check") {
                self.put_back(id, old);
                return;
            }
            (self.border_stop(id, pos), None)
        };
        if self.plugins.wants(crate::plugin::Ev::Move) && !self.plugin_move(id, old, pos) {
            return;
        }
        let power = if pos.y > old.y && !pos.on_ground { self.jump_power(id) } else { 0.0 };
        let Some(p) = self.players.get_mut(&id) else { return };
        p.snap.pos = pos;
        p.moved = true;
        // (A place that a Bedrock game was put to comes back as 32-bit numbers, maybe a hair higher.)
        let jumps = if java { p.melee.grounded && pos.y > old.y } else { old.on_ground && pos.y > old.y + 0.001 } && !pos.on_ground;
        let step = (pos.x - old.x).powi(2) + (pos.y - old.y).powi(2) + (pos.z - old.z).powi(2);
        p.move_tick = if step > 1.0e-4 { self.tick } else { 0 };
        self.any_moved = true;
        melee::note_move(p, old, pos, self.tick, power);
        self.stepped_on(id, pos);
        self.note_floating(id, pos.y - old.y, held_up);
        self.player_moved_along(id, old, pos, went);
        // Steps, swimming and splashes are heard (`Entity.move`).
        let on_foot = self.players.get(&id).is_some_and(|p| match &went {
            Some(w) if w.asked[1] != 0.0 => p.melee.stopped_below,
            _ => pos.y == old.y && p.melee.grounded,
        });
        self.walked(id, [pos.x - old.x, pos.y - old.y, pos.z - old.z], [pos.x, pos.y, pos.z], on_foot);
        if let Some(p) = self.players.get_mut(&id) {
            p.stands(pos.on_ground, [pos.x, pos.y, pos.z], [pos.x - old.x, pos.y - old.y, pos.z - old.z]);
        }
        if pos.on_ground && !held_up {
            // (Where the server's own move went: not far within a cobweb.)
            let at = went.map_or([pos.x, pos.y, pos.z], |w| w.to);
            self.tell_support(id, at);
        }
        self.movement_stats(id, old, pos, jumps);
        // Creative players and those who may fly fall too, without the harm.
        self.player_falls(id, old, pos);
    }

    /// `forceSendPlayerSupportBlocks`: a Java client says it stands where the server saw nothing
    /// below its feet. It is told what is there, should it stand on a block that is long gone.
    fn tell_support(&mut self, id: i32, feet: [f64; 3]) {
        let now = self.tick;
        let Some(p) = self.players.get_mut(&id).filter(|p| p.snap.edition == Edition::Java && now >= p.melee.support_told + 200) else { return };
        p.melee.support_told = now;
        let half = p.width() / 2.0;
        let y = (feet[1] - 1.0e-5_f32 as f64).floor() as i32;
        let mut told = Vec::with_capacity(4);
        for (x, z) in [(-half, -half), (half, -half), (-half, half), (half, half)] {
            let at = [(feet[0] + x).floor() as i32, y, (feet[2] + z).floor() as i32];
            if !told.contains(&at) {
                told.push(at);
                self.resend_block(id, at);
            }
        }
    }

    // ---------- the tick ----------

    fn run_tick(&mut self) {
        // `/debug` and `/perf` start here; replies from background work are handed over.
        self.prof_tick_start();
        self.tick += 1;
        self.world.look_at_clock();
        self.turns_due = true;
        let started = std::time::Instant::now();
        self.tell_tick_times(started);
        // `/tick freeze`: only players tick while the game is frozen.
        let runs = self.tick_rate_begin();
        // Vanilla `MinecraftServer.tickChildren`: functions (`#minecraft:load` after a reload,
        // `#minecraft:tick`), clocks and the time sync, then the overworld's weather, before the
        // level ticks (the overworld's moves the game time on).
        // (In the first of its areas, if it is in any: that has the level's own dice.)
        self.go_back((Dim::Overworld, 0));
        let first = self.prepare_levels();
        self.give_bonus_chest();
        if runs {
            self.tick_functions();
            self.tick_time();
        }
        self.adv_refresh();
        self.adv_fire_later();
        self.tick_sight();
        if runs {
            // The world borders.
            self.tick_commands();
        }
        // Each level in vanilla's order: the overworld, the Nether, the End, then the others.
        // Asked level by level: something may just have gone into the next one.
        let mut ticked = Vec::with_capacity(3);
        let mut to_the_end = false;
        if runs {
            ticked.extend(Dim::all().filter(|&d| self.level_ticks(d)));
            self.sides.looked_before = std::mem::take(&mut self.sides.looks);
            self.sides.find_rest(self.tick);
            let apart = self.keeps_apart(&ticked);
            self.find_areas(&ticked, apart);
            let parts = self.parts(&ticked);
            if apart && parts.len() > 1 {
                // (Plugins see all levels tick, then all players. Not where players are in areas. Functions see
                // them in the order they joined in, whichever level they are in.)
                let noticed = self.turns_are_noticed() && self.players.all().any(|p| Some(p.snap.dim) != self.players.all().next().map(|p| p.snap.dim));
                to_the_end = !self.plugins.running() && !noticed || parts.iter().any(|p| p.area > 0);
                self.tick_side_by_side(&parts, to_the_end);
            } else {
                ticked.clear();
            }
        }
        self.looks.in_level = true;
        for d in Dim::all() {
            if ticked.contains(&d) {
                // (Side by side with the others.)
            } else if self.level_ticks(d) {
                self.enter(d);
                self.tick_one_level(runs);
                ticked.push(d);
            } else if self.level_unsettled(d) {
                self.enter(d);
                self.settle_level();
            }
            if !self.level_ticks(d) && d != self.dim() && !self.scattered(d) && let Some(l) = &mut self.levels[d.index()] {
                // (Its chunks may unload.)
                l.eng.living = Default::default();
                l.mobs.early_spawns = None;
            }
        }
        // (All levels share them.)
        if !self.plugins.disguises.is_empty() || !self.plugins.screens.marks.is_empty() {
            for &d in &ticked {
                self.in_all_areas(d, |s| s.tick_plugin_marks());
                if !self.plugins.disguises.is_empty() {
                    self.enter(d);
                    self.tick_disguises();
                }
            }
        }
        // (Side by side they had them there.)
        if to_the_end {
            self.turns_due = false;
            for id in self.players.all_ids().copied().collect::<Vec<_>>() {
                self.enter_player(id);
                self.count_floating(id);
            }
        } else {
            self.players_have_their_turns(&ticked, runs);
        }
        self.tick_all_maps(&ticked);
        self.tick_plugin_scenes();
        self.tick_shown_items();
        self.tick_plugin_skins();
        self.tick_repaint();
        for d in ticked.into_iter().filter(|_| !to_the_end) {
            self.enter(d);
            self.finish_level();
        }
        for d in Dim::all().filter(|_| first) {
            if self.any_forced(d) && self.level_ticks(d) {
                self.in_each_area(d, |s| s.entities_of_the_start());
            }
        }
        self.looks.in_level = false;
        self.waypoints_told();
        self.ask_of_new();
        self.enter_lightly(Dim::Overworld);
        self.update_stat_scores();
        self.tick_advancements();
        self.tick_history();
        // Spam counters and the idle kick.
        self.tick_connections();
        self.tick_demo();
        self.fight_drop_absent();
        // Vanilla `GameTestTicker`: tests tick after the levels.
        if runs {
            self.gametest_tick();
        }
        self.send_tib_changes();
        if self.tick % 20 == 0 && self.cmd.control.was_set(crate::journal::flag::LOW_DISK) {
            self.warn_of_low_disk();
        }
        if self.tick % 6000 == 0 {
            self.save_maps();
        }
        if self.tick % SAVE_INTERVAL == 0 {
            self.all_whole();
            self.save_players_soon();
            self.save_cmd();
            self.rules.save();
            self.sequences.save(&self.world.dir);
            self.save_time();
            self.save_stashes(false);
            self.plugins.stashes.all_saved();
            self.stats_save_all();
            self.adv_save_all();
            self.save_beside();
            // (All of one tick, so that what went from a chest to a player is in one of them.)
            self.cmd.control.save_chunks.notify_one();
        } else {
            self.save_due_stashes();
        }
        // (With nobody left the game may stand still from here on.)
        let last = self.players.nobody() && !self.awake_while_empty();
        if last {
            self.eng.living = Default::default();
            self.mobs.early_spawns = None;
        }
        if self.cmd.control.was_set(crate::journal::flag::ABOUT_TO_SAVE) || last {
            self.each_level(|s| s.store_machines());
        }
        self.tick_cross_save();
        self.tick_aways();
        self.players_hold_chunks();
        self.plugin_tick();
        self.flush();
        self.guard_tick();
        self.tick_replays();
        self.tick_live_stats();
        self.light_up_in_time();
        self.tick_rate_end(started);
        self.debug.tick_done(started);
        self.prof_tick_end(started);
    }

    /// One tick of the active level (vanilla `ServerLevel.tick`).
    fn tick_one_level(&mut self, runs: bool) {
        if self.on_stage() {
            return self.tick_stage();
        }
        self.settle_players();
        // Enough players asleep: morning (bed.rs). (Areas do not know of all of them.)
        let area = self.apart.as_ref().is_some_and(|a| a.in_areas());
        if !area {
            self.sleep_level_tick();
        }
        self.tick_cameras();
        #[cfg(test)]
        if let Some(f) = self.looks.at_turn {
            f(self);
        }
        // Scheduled block and fluid ticks, then block events.
        if runs {
            self.tick_level();
            // Raids (vanilla: after block ticks, before chunks and entities).
            self.tick_raids();
            self.purge_tickets();
        } else {
            // Chunks still load while the game is frozen, and new ones settle at once.
            self.post_process_chunks();
            self.arrivals_told();
            self.send_block_changes();
        }
        // (As they came into the level, like all entities.)
        let mut here: Vec<_> = self.players.values().map(|p| (p.level_place(), p.snap.id)).collect();
        here.sort_unstable();
        for (_, id) in here {
            if self.has_land(id) {
                self.player_in_level(id);
            }
        }
        // Before the mobs, which come with who rides them.
        self.track_players();
        if runs {
            // The dragon fight (vanilla ticks it between block and entity ticks).
            self.fight_tick();
            // What entities do to blocks (plugins' `on-block-change` cause).
            self.changes_by(Some(crate::plugin::BlockCause::Entity));
            self.plugins_mind_fires();
            self.tick_level_entities();
            self.plugin_targets();
            self.tick_touch();
            self.send_dragon_parts();
            self.changes_by(None);
        } else {
            self.tick_frozen_entities();
        }
        if !area {
            self.waypoints_soon();
        }
        self.refresh_tickers();
        if runs {
            self.changes_by(Some(crate::plugin::BlockCause::Piston));
            self.pistons_turn();
            self.tick_box_lids();
            self.tick_heard_lids();
            self.changes_by(Some(crate::plugin::BlockCause::BlockTick));
            self.tick_machines();
            self.tick_bells();
            self.tick_listeners();
            self.changes_by(None);
        }
        self.plugins_mind_fires();
        // Where everything is by now, also what pistons have just pushed (vanilla tells it as
        // the next tick begins).
        self.track_mobs();
        // How players look and where they are, and what hits and pushes left them with, before
        // they move on.
        self.tell_of_players();
        self.track_entities();
        self.track_lights();
        // The level's locator bar connections (vanilla updates them as entities move).
        if !area {
            self.waypoints_settle();
        }
    }

    /// The players' own turns (`ServerPlayer.doTick`), which vanilla gives them with their
    /// connections once every level is through: what they do and what the world does to them.
    fn players_have_their_turns(&mut self, levels: &[Dim], runs: bool) {
        self.turns_due = false;
        // Where nobody notices it, level by level, and what ends a turn comes when all have had theirs.
        let noticed = self.turns_are_noticed();
        // (Listed first: whoever goes through a portal has had its turn.)
        let mut turns = Vec::with_capacity(self.players.len());
        for (i, &d) in levels.iter().enumerate() {
            self.enter(d);
            // (The order of the connections: who joined first takes what two could take.)
            turns.extend(self.players.keys().map(|&id| (if noticed { 0 } else { i }, id, d)));
        }
        turns.sort_unstable_by_key(|t| (t.0, t.1));
        let mut by_x: Vec<(Dim, player_meets::ByX)> = Vec::with_capacity(1);
        // Those to whom nothing happens have had their turn already.
        let mut quiet = Vec::new();
        for (i, &(_, id, d)) in turns.iter().enumerate() {
            self.enter(d);
            let near = by_x.iter().position(|b| b.0 == d).unwrap_or_else(|| {
                by_x.push((d, self.players_by_x(runs)));
                // (In every second tick tests see whether it was foreseen right.)
                quiet = if noticed || cfg!(test) && self.tick % 2 == 0 { Vec::new() } else { self.quiet_turns(&by_x[by_x.len() - 1].1) };
                by_x.len() - 1
            });
            // (On the way through a portal, or in land that is not there yet.)
            if quiet.binary_search(&id).is_err() && !self.trip_goes_on(id) && self.has_land(id) {
                let by_x = &by_x[near].1;
                #[cfg(test)]
                let foreseen = self.foresee_turn(id);
                let began = self.turn_begins(id);
                self.doing(id, |s| {
                    s.sleep_tick(id);
                    s.on_foot(id, |s| {
                        s.boots_tick(id);
                        s.fx_tick(id);
                    });
                    s.player_base_tick(id);
                    s.player_event_tick(id);
                    s.fx_gear(id);
                    if let Some(p) = s.players.get_mut(&id) {
                        p.impulse_grace = p.impulse_grace.saturating_sub(1);
                    }
                    s.compass_tick(id);
                    s.player_stats_tick(id);
                    s.player_fall_flying(id);
                    s.player_surroundings(id);
                    s.player_meets(id, by_x);
                    s.player_food_tick(id);
                    s.stance_tick(id);
                    s.player_shoulders(id);
                    s.note_maps(id);
                    if s.apart.is_none() {
                        s.count_floating(id);
                    }
                    s.head_follows(id);
                    // Last: a portal may take the player to another level.
                    s.player_portal_tick(id);
                });
                #[cfg(test)]
                foreseen.iter().for_each(|f| self.turn_was(id, f));
                if noticed && self.players.get_here(&id).is_some() {
                    self.pickups(Some(id));
                    self.projectile_pickups(Some(id));
                    self.turn_ends(id);
                    // `ServerGamePacketListenerImpl.tickPlayer` puts them back where they were (a teleport is known
                    // there), so who got on something is on the seat with its next turn.
                    if let (Some((was, from)), Some(p)) = (began, self.players.get_mut(&id))
                        && p.vehicle.is_some()
                        && p.vehicle != was
                    {
                        (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z) = (from.x, from.y, from.z);
                    }
                }
            }
            if !noticed && turns.get(i + 1).is_none_or(|t| t.2 != d) {
                self.pickups(None);
                self.projectile_pickups(None);
            }
        }
    }

    /// The start of a player's own turn (`Player.tick`): neither spectators nor riders stand. What they ride and
    /// where they are by then.
    fn turn_begins(&mut self, id: i32) -> Option<(Option<i32>, Pos)> {
        let p = self.players.get_mut(&id)?;
        p.melee.grounded &= p.gamemode != 3 && p.vehicle.is_none();
        Some((p.vehicle, p.snap.pos))
    }

    /// Whether functions may run as players have their own turns, and so find out in which order things are done there.
    fn turns_are_noticed(&self) -> bool {
        self.adv_runs_functions() || crate::game::enchant_fx::any()
    }

    /// The end of a player's own turn (`ServerPlayer.doTick`): the scores that follow them, then what
    /// advancements ask.
    fn turn_ends(&mut self, id: i32) {
        let tick = self.tick;
        let Some(p) = self.players.get_mut(&id).filter(|p| p.turn_ended != tick) else { return };
        p.turn_ended = tick;
        self.in_ent_level(id, |s| s.combat_tick(id));
        self.follow_player(id);
        // (`ServerPlayer.tick`: what is earned behind the death screen shows after it.)
        if self.players.get(&id).is_some_and(|p| !p.body_gone()) {
            self.adv_player_tick(id);
        }
    }

    /// How many turns of their own players have had: one less than the ticks while the levels
    /// have theirs.
    fn turns(&self) -> u64 {
        self.tick - self.turns_due as u64
    }

    /// The end of a tick of the active level: what its players see, and what is put away.
    fn finish_level(&mut self) {
        self.check_screens();
        self.send_player_moves();
        self.store_containers();
        if self.tick % SAVE_INTERVAL == 0 {
            self.save_mobs_soon();
            self.store_gateways();
            self.store_listeners();
            self.store_spawners();
            self.save_fight();
            self.store_machines();
        }
        self.tell_places();
        self.scene_rests();
        self.flush();
        // (Whoever has walked into another section was there before those who come between two ticks.)
        self.mobs.list.settle();
        self.entities.settle();
    }

    /// After a tick: light what has waited long enough for it, where it is much on a thread that helps,
    /// while the game waits for the next tick.
    fn light_up_in_time(&mut self) {
        let before = std::mem::take(&mut self.lighting);
        for world in Dim::all().filter_map(|d| self.worlds.opened(d)) {
            world.light_of_the_next_tick();
            if !world.light_up_in_time() {
                continue;
            }
            let crew = super::crew::crew();
            if crew.helpers() == 0 {
                world.light_up_aside();
                continue;
            }
            // (Nobody keeps the world longer than that takes.)
            let world = parking_lot::Mutex::new(Some(world));
            self.lighting.push(crew.soon(1, move |_| {
                let world = world.lock().take();
                world.inspect(|w| w.light_up_aside());
            }));
        }
        // (It was done long ago as a rule. If it went wrong, this says so.)
        before.into_iter().for_each(|l| l.finish(super::crew::crew()));
    }

    /// Which block entities tick: those in chunks up to one further from a player than the
    /// simulation distance (`chunk_ticks`) and those in chunks that
    /// tickets keep going (`/forceload`, portals), once the entities of those are there. Looked at again when the
    /// world's list changes, when entities came and every second as players move.
    fn refresh_tickers(&mut self) {
        let v = self.world.tickers_version();
        #[cfg(test)]
        if self.land.looks_up_at_once {
            self.tickers_seen = v.wrapping_add(1);
        }
        if v == self.tickers_seen && self.tick % 20 != 0 && !std::mem::take(&mut self.tickers.more_there) {
            return;
        }
        let known = std::mem::replace(&mut self.tickers_seen, v) == v;
        let dist = self.s.simulation_distance + 1;
        let near = self.kept_going();
        let mut chunks = self.world.ticker_chunks();
        chunks.retain(|cp| (self.forced.blocks_tick((cp.x, cp.z)) || near.iter().any(|&(px, pz)| (cp.x - px).abs() <= dist && (cp.z - pz).abs() <= dist)) && self.all_there(*cp) && self.surrounded(*cp));
        let made_of = (chunks, self.eng.listeners.blocks.len());
        let same = known && made_of == self.tickers.made_of;
        // (There may be tens of thousands of them. Tests look all the same.)
        if same && !cfg!(test) {
            return;
        }
        let mut turns = Vec::new();
        for cp in &made_of.0 {
            self.world.tickers_in(*cp, &mut turns);
        }
        self.tickers.made_of = made_of;
        // Hoppers in a row depend on who goes first: the one that was there first.
        turns.sort_unstable();
        let active: FxHashSet<[i32; 3]> = turns.iter().map(|t| t.1).collect();
        let fresh: Vec<[i32; 3]> = turns.iter().map(|t| t.1).filter(|p| !self.ticking.contains(p)).collect();
        let gone: Vec<[i32; 3]> = self.tickers.iter().copied().filter(|p| !active.contains(p)).collect();
        // Game event listeners (sculk sensors, shriekers, catalysts) tick on their own list
        // (gameevent.rs): they only work when they hear something.
        let lost = self.listeners_outside(&active);
        // (One that was broken and built again between two rounds is the last in line now.)
        if gone.is_empty() && fresh.is_empty() && lost.is_empty() && turns.iter().map(|t| &t.1).filter(|p| self.tickers.has(p)).eq(self.tickers.iter()) {
            return;
        }
        #[cfg(test)]
        assert!(!same, "nothing has changed, and there are {} new machines, {} fewer and {} fewer listeners", fresh.len(), gone.len(), lost.len());
        let fresh: FxHashSet<[i32; 3]> = self.listeners_arrived(fresh).into_iter().collect();
        for pos in &gone {
            self.wake_machine(pos);
        }
        let list = turns.into_iter().map(|t| t.1).filter(|p| self.tickers.has(p) || fresh.contains(p)).collect();
        self.tickers.set(list);
        self.containers.in_order(&self.tickers);
        if self.tickers.watched_too_many() {
            self.watch_anew();
        }
        self.ticking = active;
        for pos in lost {
            self.listener_left(pos);
        }
        for pos in gone {
            self.store_gateway(pos, true);
            self.spawner_left(pos);
            self.creaking_heart_left(pos);
            // Out of everyone's range: write it back and let it go unless a screen is open.
            let viewed = self.players.values().any(|p| p.menu.sources.contains(&Store::Block(pos)));
            self.store_container(pos, !viewed);
        }
    }

    /// One tick of every working block entity.
    fn tick_machines(&mut self) {
        self.spawners_tick_start();
        let border = self.world.border();
        let other = self.tickers.begin(border) | self.tickers.other_recipes();
        self.containers.clock = Clock { round: self.tickers.round(), turn: -1 };
        if other {
            // (Nobody sleeps outside, where a wait does not go on.)
            for pos in self.tickers.sleepers() {
                self.wake_machine(&pos);
            }
        }
        self.wake_sleepers();
        self.wake_by_entities();
        let mut from = 0;
        loop {
            // (What the last one did may give those after it something to do in this round.)
            if self.containers.have_news() || self.world.watched_blocks_changed() {
                self.wake_sleepers();
            }
            let next = self.tickers.next(from);
            #[cfg(test)]
            self.sleepers_miss_nothing(from..next.unwrap_or(self.tickers.len()));
            let Some(i) = next else { break };
            from = i + 1;
            let pos = self.tickers[i];
            let [x, y, z] = pos;
            // `LevelChunk.isTicking`: nothing works outside the world border.
            if !border.contains_block(pos) {
                continue;
            }
            self.turn_of_block(pos);
            if self.hopper_turn(i, pos) {
                continue;
            }
            self.tickers.turn(i);
            self.containers.clock.turn = i as i64;
            if !self.containers.contains_key(&pos) {
                let state = self.bs(pos);
                if kind::of(state) == Kind::MovingPiston {
                    // Moving blocks tick in tick_pistons; this picks up ones saved mid-move.
                    self.adopt_moving(pos);
                    self.world.has_no_more_turns(pos);
                    continue;
                }
                if kind::of(state) == Kind::DaylightDetector {
                    self.tick_daylight_detector(pos);
                    continue;
                }
                if registry().block_of(state).name == "end_gateway" {
                    self.tick_gateway(pos);
                    continue;
                }
                if interact::ib(state) == interact::Ib::CreakingHeart {
                    self.creaking_heart_tick(pos, state);
                    continue;
                }
                if interact::is_conduit(state) {
                    self.conduit_tick(pos);
                    continue;
                }
                if interact::ib(state) == interact::Ib::Spring {
                    self.spring_tick(pos, state);
                    continue;
                }
                if self.tick_spawner_block(pos, state) {
                    continue;
                }
                if !crate::data::block_entities::of(registry().block_index(state)).is_some_and(super::container::ticks) {
                    continue;
                }
                self.load_container(pos);
            }
            let fuel = self.fuel_says(pos);
            let says = self.machine_says(pos, fuel);
            let Some(c) = self.containers.machine(&pos) else { continue };
            let Some(m) = &mut c.machine else { continue };
            match m {
                // (It was read just now, with nothing noted of it yet.)
                super::machine::Machine::Hopper(_) => {
                    self.hopper_turn(i, pos);
                    continue;
                }
                super::machine::Machine::Campfire(_) => {
                    self.tick_campfire(pos);
                    self.campfire_rests(i, pos);
                    continue;
                }
                super::machine::Machine::Beacon(_) => {
                    self.tick_beacon(pos);
                    continue;
                }
                super::machine::Machine::Crafter(_) => {
                    self.tick_crafter(pos);
                    continue;
                }
                super::machine::Machine::Jukebox(_) => {
                    self.tick_jukebox(pos);
                    continue;
                }
                _ => {}
            }
            let ty = c.ty;
            let before = m.data();
            let mut out = m.tick(&mut c.items, says, fuel);
            // A lit furnace crackles every one to five seconds (a Java client does that itself).
            let mut crackles = "";
            if let super::machine::Machine::Furnace(f) = m {
                if f.lit_remaining <= 0 {
                    f.crackle = 0;
                } else if f.crackle > 0 {
                    f.crackle -= 1;
                } else {
                    f.crackle = fastrand::u8(19..99);
                    crackles = match f.station {
                        super::recipe::Station::Blast => "block.blastfurnace.fire_crackle",
                        super::recipe::Station::Smoker => "block.smoker.smoke",
                        _ => "block.furnace.lit",
                    };
                }
            }
            if out.changed {
                c.version = c.version.wrapping_add(1);
            }
            if out.changed || m.data() != before {
                c.machine_dirty = true;
            }
            let nothing = !out.changed && out.lit.is_none() && out.bottles.is_none();
            if let super::machine::Machine::Furnace(f) = m
                && nothing
                && let Some((turns, cooks)) = f.only_counts(&before)
            {
                self.containers.only_counts(&pos, i, cooks);
                self.tickers.wait(turns + 1);
            } else if nothing && m.data() == before && fuel != Some(0) {
                // It does nothing with what it holds, and goes on doing so.
                self.rests(&tickers::Rest::beside(pos));
            }
            if out.changed {
                self.containers.touch(&pos);
                self.stacks_changed(pos, ty);
            }
            if !crackles.is_empty() {
                self.bedrock_sound(pos, crackles);
            }
            if let Some(lit) = out.lit {
                let state = self.world.get_block(x, y, z);
                let new = registry().with_prop(state, "lit", if lit { "true" } else { "false" });
                if new != state {
                    self.set_block(x, y, z, new, true);
                }
            }
            if let Some(bits) = out.bottles {
                let mut state = self.world.get_block(x, y, z);
                if registry().block_of(state).name == "brewing_stand" {
                    for (k, on) in bits.iter().enumerate() {
                        state = registry().with_prop(state, &format!("has_bottle_{k}"), if *on { "true" } else { "false" });
                    }
                    self.set_block(x, y, z, state, false);
                }
            }
            if out.brewed {
                self.broadcast_near(pos_f(pos), 64.0, Event::LevelEvent { x, y, z, java: 1035, bedrock: 0, data: 0 });
                let pitch = fastrand::f32() * 0.1 + 0.9;
                self.broadcast_near(pos_f(pos), 64.0, Event::Sound { java: "", bedrock: "potion.brewed", pos: pos_f(pos), volume: 1.0, pitch });
            }
            let drops = std::mem::take(&mut out.drops);
            if out.made.is_some() || out.cooked.is_some() {
                self.plugin_made(pos, || out.what_was_made().unwrap_or_default());
            }
            for d in drops {
                // Vanilla `Containers.dropItemStack` at the block's corner.
                self.drop_at([x as f64, y as f64, z as f64], d);
            }
        }
        self.tickers.end();
        self.containers.clock.turn = i64::MAX;
    }

    /// The machine whose turn it is has nothing to do until something changes.
    fn rests(&mut self, r: &tickers::Rest) {
        self.rests_for(r, None);
    }

    /// The same, or for so many rounds at most.
    fn rests_for(&mut self, r: &tickers::Rest, rounds: Option<i32>) {
        match rounds {
            Some(n) => self.tickers.wait_beside(n, r),
            None => self.tickers.rest(r),
        }
        for p in &r.seen[..r.n] {
            self.world.watch_block(*p);
            self.containers.watch(p);
        }
    }

    /// A machine has a turn again, its wait counted up to here.
    fn wake_machine(&mut self, pos: &[i32; 3]) {
        self.hopper_settles(pos);
        match self.containers.machine(pos).and_then(|c| c.machine.as_mut()) {
            Some(super::machine::Machine::Hopper(h)) => h.asleep = false,
            Some(super::machine::Machine::Furnace(f)) => f.asleep = None,
            Some(super::machine::Machine::Campfire(f)) => f.asleep = None,
            _ => {}
        }
        self.tickers.wake(pos);
    }

    /// The world forgets which blocks were watched: whoever rests by some has a turn, and says so again.
    fn watch_anew(&mut self) {
        self.world.unwatch_blocks();
        for pos in self.tickers.sleepers() {
            self.wake_machine(&pos);
        }
        self.wake_all_beside();
    }

    /// Those that rest beside a block or a container that has changed have a turn again.
    fn wake_sleepers(&mut self) {
        for p in self.containers.news() {
            self.wake_machine(&p);
            self.tickers.changed(&p);
        }
        self.wake_by_blocks();
    }

    /// The same for hoppers with an item on them or the chest of a vehicle beside them.
    fn wake_by_entities(&mut self) {
        if self.tickers.wants_items() {
            // (None at rest lies over a hopper: `minds_items`.)
            for (_, e) in self.entities.busy().filter(|(_, e)| matches!(e.body, Body::Item { .. })) {
                hopper::bowls_under(&e.bb(), |p| self.tickers.item_over(&p));
            }
        }
        if self.tickers.wants_vehicles() {
            for &ty in mob::vehicle::with_chests() {
                for m in self.mobs.list.of_kind(ty) {
                    let b = m.bb();
                    let [lo, hi] = [b.min.map(|v| v.floor() as i32), b.max.map(|v| v.floor() as i32)];
                    for x in lo[0]..=hi[0] {
                        for y in lo[1]..=hi[1] {
                            for z in lo[2]..=hi[2] {
                                self.tickers.changed(&[x, y, z]);
                            }
                        }
                    }
                }
            }
            for p in self.places_lent() {
                self.tickers.changed(&p);
            }
        }
    }

    /// Those asleep would do nothing in this round if they were awake.
    #[cfg(test)]
    fn sleepers_miss_nothing(&mut self, places: std::ops::Range<usize>) {
        for i in places {
            let pos = self.tickers[i];
            if !self.tickers.rests(&pos) || self.tickers.round() % 3 != 0 {
                continue;
            }
            match self.containers.get(&pos).and_then(|c| Some((c.machine.clone()?, c.items.clone()))) {
                Some((super::machine::Machine::Hopper(h), _)) => assert!(h.cooldown <= 0 && self.hopper_finds_nothing(pos), "the hopper at {pos:?} sleeps and has something to do"),
                Some((super::machine::Machine::Campfire(f), _)) => {
                    let lit = registry().prop(self.bs(pos), "lit") == Some("true");
                    assert!(!lit && (f.asleep.is_some() || f.progress.iter().all(|&p| p <= 0)), "the campfire at {pos:?} sleeps and has something to do");
                }
                Some((mut m, mut items)) => {
                    let was = (m.data(), items.clone());
                    let out = m.tick(&mut items, crate::plugin::Say::Usual, None);
                    assert!(!out.changed && was == (m.data(), items), "the machine at {pos:?} sleeps and has something to do");
                }
                None => panic!("what sleeps at {pos:?} is no machine"),
            }
        }
    }

    /// Write back the containers whose contents changed, those that go on changing (a chest being
    /// filled) only now and then: the world's copy is for the disk, and what is saved is
    /// brought up to date first (`store_machines`). And let go of those no hopper has touched for a
    /// while. There may be tens of thousands of them, so a part is looked at each tick, and each
    /// that goes on changing has a turn of its own, by its place.
    fn store_containers(&mut self) {
        let (tick, turn) = (self.tick, self.tick / STORE_EVERY % STORE_ALL);
        let (mut waiting, mut idle) = (Vec::new(), Vec::new());
        for (p, c) in self.containers.part(tick % STORE_EVERY, STORE_EVERY) {
            if c.version != c.saved {
                if !hopper::unseen(c.ty) || c.looked == c.version || (p[0] + p[1] + p[2]).rem_euclid(STORE_ALL as i32) as u64 == turn {
                    waiting.push(*p);
                }
                c.looked = c.version;
            }
            if c.used != 0 && tick.saturating_sub(c.used) >= hopper::KEEP_LOADED {
                idle.push(*p);
            }
        }
        for pos in waiting {
            self.store_container(pos, false);
        }
        for pos in idle {
            // (A hopper may sleep beside it.)
            if self.ticking.contains(&pos) {
                self.containers.stays(&pos);
            } else if self.tickers.is_watched(&pos) || self.players.values().any(|p| p.menu.sources.contains(&Store::Block(pos))) {
                self.containers.used(&pos, tick);
            } else {
                self.store_container(pos, true);
            }
        }
    }

    /// Bring the world's copy of all containers up to date, working machines' timers too.
    fn store_machines(&mut self) {
        for pos in self.tickers.sleepers() {
            self.hopper_settles(&pos);
        }
        let busy: Vec<[i32; 3]> = self.containers.iter().filter(|(_, c)| c.unsaved()).map(|(p, _)| *p).collect();
        for pos in busy {
            self.store_container(pos, false);
        }
        self.store_moving();
    }

    /// Vanilla `Containers.dropItemStack(level, x, y, z, stack)`.
    fn drop_at(&mut self, [x, y, z]: [f64; 3], mut s: ItemStack) {
        let tri = |mode: f64| mode + 0.11485000171139836 * (fastrand::f64() - fastrand::f64());
        let range = 1.0 - ITEM_SIZE;
        let pos = [x + fastrand::f64() * range + ITEM_SIZE / 2.0, y + fastrand::f64() * range, z + fastrand::f64() * range + ITEM_SIZE / 2.0];
        while !s.is_empty() {
            let part = s.split(fastrand::u8(10..=30));
            self.spawn_entity(pos, [tri(0.0), tri(0.2), tri(0.0)], Body::Item { stack: part, pickup_delay: 0 });
        }
    }

    /// The start and the end of a player's tick, without what the blocks around do.
    #[cfg(test)]
    fn tick_player(&mut self, id: i32) {
        self.player_in_level(id);
        self.player_base_tick(id);
        self.player_food_tick(id);
    }

    /// A player's tick as `players_have_their_turns` does it.
    #[cfg(test)]
    fn whole_player_tick(&mut self, id: i32) {
        self.player_in_level(id);
        self.turn_begins(id);
        self.player_base_tick(id);
        self.player_surroundings(id);
        self.player_food_tick(id);
    }

    /// `ServerPlayer.tick`, which comes with the level's entities: what a player digs goes on.
    fn player_in_level(&mut self, id: i32) {
        if self.players.get(&id).and_then(|p| p.drawings.ends).is_some_and(|t| t <= self.tick) {
            self.drawings_end(id);
        }
        let Some(p) = self.players.get_mut_aside(&id) else { return };
        if p.body_gone() {
            return;
        }
        // (Before anything that hurts, or a hit would protect for a tick less than it should.)
        p.age = p.age.wrapping_add(1);
        p.invulnerable = p.invulnerable.saturating_sub(1);
        // `ServerItemCooldowns.onCooldownEnded`.
        if !p.resting.is_empty() {
            let over = self.tick + 1;
            for (group, _) in p.resting.extract_if(.., |(_, until)| *until <= over).collect::<Vec<_>>() {
                p.send(Event::Cooldown { group, ticks: 0 });
            }
        }
        // (The dead go on with it for as long as their body is there.)
        if p.laid_to_rest() {
            return;
        }
        if p.dig.is_none() && p.late_dig.is_none() {
            return;
        }
        // (Whoever was taken far away goes on digging where they were: that may be another area's.)
        let far = |d: &super::player::Dig| !self.world.is_ours(ChunkPos::of_block(d.x, d.z));
        if self.players.get(&id).is_some_and(|p| p.dig.iter().chain(&p.late_dig).any(far)) {
            return self.with_whole_level(|s| s.doing(id, |s| s.dig_tick(id)));
        }
        self.doing(id, |s| s.dig_tick(id));
    }

    /// `ServerPlayerGameMode.tick`: the crack others see grows, and a block whose client was
    /// too early breaks once it is due. (The block may change while it is dug, as ore lights
    /// up: the digging goes on.)
    fn dig_tick(&mut self, id: i32) {
        let tick = self.tick;
        let Some(p) = self.players.get_mut(&id) else { return };
        let late = p.late_dig.is_some();
        let Some(d) = (if late { p.late_dig.as_ref() } else { p.dig.as_ref() }) else { return };
        let (x, y, z, face, spent, when_due) = (d.x, d.y, d.z, d.face, tick - d.start, d.when_due);
        let state = self.world.get_block(x, y, z);
        if registry().info(state).has(flag::AIR) {
            if late {
                p.late_dig = None;
            } else {
                p.dig = None;
                self.broadcast(Event::BreakProgress { by: id, x, y, z, stage: -1, ticks: 0 });
            }
            return;
        }
        let per_tick = destroy_progress(&self.world, p, state);
        let ticks = dig_ticks(per_tick);
        let bedrock = p.snap.edition == Edition::Bedrock;
        let sooner = d.ticks != ticks && beside_their_game(&self.world, p, state, per_tick).is_lt();
        // (A Bedrock game shows no cracks where a block breaks late while the next one is dug.)
        let shown = !(late && bedrock && p.dig.is_some());
        let Some(d) = (if late { p.late_dig.as_mut() } else { p.dig.as_mut() }) else { return };
        d.done += per_tick;
        let progress = d.progress(per_tick, tick, bedrock);
        let new_pace = std::mem::replace(&mut d.ticks, ticks) != ticks;
        if bedrock && new_pace {
            d.when_due = sooner;
        }
        // (From stage 10 on nothing is to be seen, as with -1.)
        let through = progress >= 1.0 && (late || when_due);
        let stage = if through && when_due { -1 } else { (progress * 10.0) as i32 as i8 };
        let Some(d) = (if late { p.late_dig.as_mut() } else { p.dig.as_mut() }) else { return };
        if stage != d.stage {
            // (`lastSentState` is one for both, so each reminds of the other's cracks.)
            for d in p.dig.iter_mut().chain(&mut p.late_dig) {
                d.stage = stage;
            }
            p.dug.2 = stage;
            if shown {
                self.broadcast(Event::BreakProgress { by: id, x, y, z, stage, ticks });
            }
        } else if new_pace && shown {
            // Bedrock clients draw the cracks by the pace they know: who jumps is slower.
            self.broadcast_only(Some(Edition::Bedrock), Event::BreakProgress { by: id, x, y, z, stage, ticks });
        }
        if through {
            if let Some(p) = self.players.get_mut(&id) {
                *(if late { &mut p.late_dig } else { &mut p.dig }) = None;
            }
            self.destroy_block(id, x, y, z);
        } else if !late && progress <= 1.0 {
            // Bits of the block fly off (2019), every fourth tick with the sound of the blow
            // (2020).
            self.broadcast_near([x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5], 64.0, Event::Dug { by: id, x, y, z, face, tick: spent });
        }
    }

    fn player_base_tick(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let eye = p.eye();
        let there = !p.laid_to_rest();
        for (slot, item) in std::mem::take(&mut p.broke_later) {
            // `LivingEntity.onEquippedItemBroken`: the player was told at once.
            self.broadcast_near_except(Some(id), pos, 512.0, Event::ItemBroke { id, slot });
            self.broadcast_near_except(Some(id), pos, 64.0, Event::break_sound(eye));
            self.plugin_broke(id, slot, &item);
        }
        if there {
            self.env_base_tick(id);
        }
        if let Some(p) = self.players.get_mut(&id) {
            p.hurt_time = p.hurt_time.saturating_sub(1);
        }
        // `tickDeath`, before the effects have their turn.
        if let Some(p) = self.players.get_mut(&id).filter(|p| p.dead) {
            p.death_ticks += 1;
            if p.death_ticks == 20 {
                // The body vanishes for everyone else in a puff of smoke.
                self.broadcast(Event::Poof { id });
                self.body_off_its_seat(id);
                self.screens_go(id);
                self.body_vanishes(id);
                self.player_effects_end(id);
            }
        }
        self.forget_who_hurt(id);
        self.tick_effects(id);
        // A sneaking or seated Bedrock player holds its shield up whenever it can: again once an axe's
        // cooldown is over, or with a shield it took in hand while sneaking (Mojang's
        // Bedrock server blocks again 5 seconds after the axe without a new sneak).
        if self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock && (p.env.sneaking || p.vehicle.is_some()) && p.using.is_none() && !p.dead) {
            self.bedrock_shield_sneak(id, true);
        }
        let difficulty = self.s.difficulty;
        let regen = self.s.natural_regeneration;
        let combat_rules = self.s.combat;
        let tick = self.tick;
        let aims = self.indicator_aims(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead {
            melee::draw_indicator(p, combat::Meter::Off);
            // (The body can still be dressed.)
            if !p.laid_to_rest() && p.changed_clothes() {
                p.dress();
            }
            return;
        }
        p.attack_ticker = p.attack_ticker.saturating_add(1);
        melee::melee_tick(p, &combat_rules, aims);
        p.spawn_protection = p.spawn_protection.saturating_sub(1);
        p.xp_delay = p.xp_delay.saturating_sub(1);
        // (`lastItemInMainHand`: another slot with the same in it is no change.)
        let held = p.inv.held().id;
        if held != p.last_held {
            p.last_held = held;
            p.attack_ticker = 0;
        }

        // `ServerPlayer.updateUsingItem`: using_item, each tick of a use.
        if self.players.get(&id).is_some_and(|p| p.using.is_some()) && self.adv_wants(id, commands::triggers::kind::USING_ITEM) {
            let held = self.players.get(&id).and_then(|p| {
                let u = p.using.as_ref()?;
                let st = if u.hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
                (st.id == u.item).then(|| st.clone())
            });
            if let Some(st) = held {
                self.adv_item(id, commands::triggers::kind::USING_ITEM, &st);
            }
        }

        // Eating and drinking.
        let Some(p) = self.players.get_mut(&id) else { return };
        if let Some(u) = &p.using {
            let stack = if u.hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
            if stack.id != u.item {
                p.using = None;
                broadcast_to(&self.players, Event::Using { id, hand: None });
            } else {
                let info = stack.info();
                let used = tick - u.start;
                // (`onUseTick` counts from nothing. A Bedrock game goes by its own clock.)
                let elapsed = used.saturating_sub((p.snap.edition == Edition::Java) as u64);
                if let Some(mut total) = stack.consume_ticks().map(u64::from) {
                    // (A Bedrock game drinks honey as fast as anything else.)
                    if info.name == "honey_bottle" && total == 40 && p.snap.edition == Edition::Bedrock {
                        total = 32;
                    }
                    if used >= total {
                        self.finish_using(id, false);
                    } else if elapsed > (total as f32 * 0.21875) as u64 && (total - elapsed) % 4 == 0 {
                        // `Consumable.shouldEmitParticlesAndSounds`: after the first fifth of
                        // the time, every fourth tick.
                        let stack = stack.clone();
                        self.bite(id, stack);
                    }
                } else if info.name == "crossbow" {
                    self.crossbow_tick(id, elapsed);
                } else if used >= 72_000 && p.snap.edition == Edition::Java {
                    // (A bow drawn, a shield or a spear held up for an hour: nothing comes of it.)
                    self.use_ran_out(id);
                    self.used_up_time(id);
                } else if menu::bundle::is_bundle_item(info.name) {
                    self.bundle_use_tick(id);
                } else if info.name == "brush" {
                    self.brush_use_tick(id);
                } else if info.name == "goat_horn" {
                    self.horn_tick(id, used);
                } else if spear::charges(stack) {
                    self.spear_charge_tick(id, elapsed);
                } else if info.name == "spyglass" && used >= 1200 && !self.looks_nearer(id) {
                    // `SpyglassItem.finishUsingItem`: a minute is all.
                    self.use_ran_out(id);
                    self.stop_using(id);
                } else {
                    self.held_item_tick(id, used);
                }
            }
        }

        // `ServerPlayer.tickRegeneration`: in peace health, food and what lies behind it
        // come back on their own.
        self.plugin_item_wear(id);
        if self.players.get(&id).is_some_and(|p| !p.dead && p.changed_clothes()) {
            self.plugin_wears(id);
        }
        let Some(p) = self.players.get_mut(&id).filter(|p| !p.dead) else { return };
        if p.changed_clothes() {
            p.dress();
        }
        if difficulty == 0 && regen {
            let heals = p.age % 20 == 0 && p.health < p.max_health();
            if p.age % 20 == 0 {
                if p.saturation < 20.0 {
                    p.saturation += 1.0;
                    p.health_dirty = true;
                }
            }
            if p.age % 10 == 0 && p.food < 20 {
                p.food += 1;
                p.health_dirty = true;
            }
            if heals {
                self.heal_player(id, 1.0, HealCause::Peaceful);
            }
        }
    }

    /// The end of `Player.tick` and `FoodData.tick`, after everything that may have hurt in
    /// this tick: a turtle shell's breath, hunger and natural regeneration.
    pub(super) fn player_food_tick(&mut self, id: i32) {
        let (difficulty, regen) = (self.s.difficulty, self.s.natural_regeneration);
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead {
            // The dead still get hungry, as their client sees.
            if p.snap.edition == Edition::Java && p.exhaustion > 4.0 {
                p.tires(difficulty != 0);
            }
            return;
        }
        p.fit_health();
        self.turtle_helmet_tick(id);
        let hungrier = difficulty != 0 && self.plugin_hunger(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        let mut hurt_by_hunger = false;
        // Health to come back, and how much it tires.
        let mut heals = None;
        let max = p.max_health();
        // `FoodData.tick` (in creative too, where nothing exhausts).
        if p.exhaustion > 4.0 {
            p.tires(hungrier);
        }
        let hurt = p.health < max;
        if regen && p.saturation > 0.0 && hurt && p.food >= 20 {
            p.food_timer += 1;
            if p.food_timer >= 10 {
                let f = p.saturation.min(6.0);
                heals = Some((f / 6.0, f));
                p.food_timer = 0;
            }
        } else if regen && p.food >= 18 && hurt {
            p.food_timer += 1;
            if p.food_timer >= 80 {
                heals = Some((1.0, 6.0));
                p.food_timer = 0;
            }
        } else if p.food == 0 {
            p.food_timer += 1;
            if p.food_timer >= 80 {
                hurt_by_hunger = p.health > 10.0 || difficulty == 3 || (p.health > 1.0 && difficulty == 2);
                p.food_timer = 0;
            }
        } else {
            p.food_timer = 0;
        }
        if let Some((amount, tires)) = heals
            && self.heal_player(id, amount, HealCause::Food)
            && let Some(p) = self.players.get_mut(&id)
        {
            p.exhaustion = (p.exhaustion + tires).min(40.0);
        }
        if hurt_by_hunger {
            self.hurt(id, 1.0, DamageKind::Starve, None, 0.0);
        }
    }

    /// Send what changed: blocks, and for each player what `tell_news` says.
    fn flush(&mut self) {
        self.send_block_changes();
        // The blocks an action changed go first, so the client never rolls back to stale ones.
        for p in self.players.values_mut().filter(|p| p.ack > 0) {
            let seq = std::mem::take(&mut p.ack);
            p.send(Event::BlockAck(seq));
        }
        let everyone: Vec<i32> = self.players.keys().copied().collect();
        self.tell_news(&everyone);
        self.near.forget();
    }

    /// Send what changed for these players: inventory slots, health, experience, and the
    /// equipment others see.
    fn tell_news(&mut self, ids: &[i32]) {
        let mut equip = Vec::new();
        let (mut level_ups, mut levels) = (Vec::new(), Vec::new());
        // Advancements hear of worn items at once, of the rest when the player's turn comes
        // (`adv_player_tick`).
        for &id in ids {
            if self.players.get(&id).is_some_and(|p| !p.wear_later.is_empty()) {
                self.adv_worn(id);
            }
        }
        // Screens over another player's items (that player may be in another dimension).
        let guests: HashMap<i32, Vec<ItemStack>> = ids.iter().filter_map(|id| self.players.get(id)).filter(|p| matches!(p.menu.sources.first(), Some(Store::Player { .. } | Store::Stash(_)))).map(|p| (p.snap.id, self.guest_items(p.snap.id))).collect();
        for id in ids {
            let Some(p) = self.players.get_mut(id) else { continue };
            if p.menu.kind != MenuKind::Inventory {
                // Storage screens: only look when one of the sources changed.
                let guest = guests.get(&p.snap.id).map_or(&[][..], |g| g.as_slice());
                let changed = p.menu.sources.is_empty()
                    || !guest.is_empty()
                    || p.menu.sources.iter().zip(&p.menu.seen).any(|(s, &seen)| {
                        seen != match s {
                            Store::Block(pos) => self.containers.get(pos).map_or(0, |c| c.version),
                            Store::Ender => p.ender_version,
                            Store::Player { .. } | Store::Stash(_) => 0,
                            Store::Entity(id) => self.mobs.list.get(id).and_then(|m| mob::vehicle::chest(m)).map_or(0, |c| c.version),
                            Store::Mount(id) => self.mobs.list.get(id).map_or(0, |m| mob::gear::version(m)),
                        }
                    });
                if changed {
                    let cont = gather(&self.containers, &self.mobs.list, &p.ender, guest, &p.menu);
                    crafter_view(&self.containers, &mut p.menu, &cont);
                    p.menu.seen = source_versions(&self.containers, &self.mobs.list, p);
                    let slots = p.menu.take_changes(&cont, &p.inv);
                    if !slots.is_empty() {
                        let state_id = p.inv.next_state(p.menu.window);
                        p.send(Event::ScreenSlots { window: p.menu.window, state_id, slots });
                    }
                }
                if let Some((data, n)) = screen_data(&self.containers, &p.menu) {
                    let mut mask = 0u16;
                    for i in 0..n {
                        if data[i] != p.menu.data_sent[i] {
                            mask |= 1 << i;
                        }
                    }
                    if mask != 0 {
                        p.menu.data_sent = data;
                        p.send(Event::ScreenData { window: p.menu.window, data, changed: mask });
                        if p.menu.kind == MenuKind::Enchanting {
                            // Bedrock shows the offers from their own packet.
                            let item = p.menu.own[0].clone();
                            let options = (0..3)
                                .filter(|&i| data[i] > 0)
                                .map(|i| (i as u8, data[i], p.menu.work.offered(i, &item)))
                                .collect();
                            p.send(Event::EnchantOptions(options));
                        }
                    }
                }
            }
            // (A Java player hears of what the open screen doesn't show once it is closed.)
            let behind = if p.menu.window != 0 && p.snap.edition == Edition::Java { p.inv.dirty & !p.menu.shows() } else { 0 };
            p.inv.dirty &= !behind;
            if p.inv.dirty != 0 || p.inv.cursor_dirty {
                let (slots, cursor) = p.inv.take_dirty();
                // (The cursor alone goes without a state.)
                let window = p.menu.window;
                let state_id = if slots.is_empty() { p.inv.state(window) } else { p.inv.next_state(window) };
                let slots = slots.into_iter().map(|i| (i as u8, p.inv.slots[i].clone())).collect();
                let cursor = cursor.then(|| p.inv.cursor.clone());
                p.send(Event::Inventory { window, slots, cursor, state_id });
            }
            p.inv.dirty |= behind;
            if !p.equipment_told() {
                let now = p.equipment();
                let old = std::mem::replace(&mut p.snap.equipment, Arc::new(now));
                let now = &p.snap.equipment;
                let changed = (0..6).filter(|&i| old[i] != now[i]).fold(0u8, |m, i| m | 1 << i);
                let swapped = changed & 3 == 3 && now[0] == old[1] && now[1] == old[0];
                equip.push(Event::Equipment { id: p.snap.id, equipment: now.clone(), changed, swapped });
            }
            if std::mem::take(&mut p.health_dirty) {
                p.send(Event::Health { health: p.health.max(0.0), max: p.max_health(), food: p.food, saturation: p.saturation, absorption: p.absorption });
            }
            if std::mem::take(&mut p.xp_dirty) {
                p.send(Event::Experience { progress: p.xp_progress, level: p.xp_level, total: p.xp_total });
                if let Some(was) = p.level_told.replace(p.xp_level).filter(|&l| l != p.xp_level) {
                    levels.push((p.snap.id, p.xp_level, was));
                }
                if let Some(volume) = p.level_up.take() {
                    level_ups.push(([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], volume));
                }
            }
        }
        for (pos, volume) in level_ups {
            self.level_up_sound(pos, volume);
        }
        for (id, level, was) in levels {
            self.plugin_level(id, level, was);
        }
        for ev in equip {
            self.broadcast(ev);
        }
    }

    // ---------- mining ----------

    /// A player digs a block from above.
    #[cfg(test)]
    fn dig(&mut self, id: i32, action: Dig, x: i32, y: i32, z: i32) {
        self.dig_side(id, action, x, y, z, 1);
    }

    /// A player starts, stops or finishes digging a block, `face` the side they hit.
    #[allow(clippy::too_many_arguments)]
    fn dig_side(&mut self, id: i32, action: Dig, x: i32, y: i32, z: i32, face: u8) {
        let world = self.world.clone();
        let Some(p) = self.players.get_mut(&id) else { return };
        // (Who only watches by now may still go on with what they dug before, though it will not break.)
        let (watches, java) = (p.gamemode == 3, p.snap.edition == Edition::Java);
        if p.dead || watches && !java && action != Dig::Abort {
            return;
        }
        // (Who has gone too far away can still give up.)
        if (action != Dig::Abort || p.dig.is_none()) && !in_reach(p, x, y, z, self.s.combat.block_reach_buffer) {
            return;
        }
        let state = world.get_block(x, y, z);
        // Nobody digs a liquid, but whoever is shown something else in a plugin's place can try.
        if action != Dig::Abort && super::fluid::of(state).kind >= crate::data::behavior::FIRST_OWN {
            self.resend_block(id, [x, y, z]);
            return;
        }
        // Spawn protection and the world border (vanilla `handleBlockBreakAction`); a refused
        // finish (Bedrock predicts the break) gets the block back.
        if action != Dig::Abort && !self.may_interact(id, [x, y, z]) {
            if action == Dig::Start && self.under_spawn_protection(id, [x, y, z]) {
                self.spawn_protection_message(id, [x, y, z]);
            } else {
                self.resend_block(id, [x, y, z]);
            }
            return;
        }
        if !self.guard_dig(id, action, [x, y, z], state) {
            self.resend_block(id, [x, y, z]);
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        match action {
            // (`blockActionRestricted`: also what is air goes back to them.)
            Dig::Start if java && (watches || p.gamemode == 2 && registry().info(state).has(flag::AIR)) => self.resend_block(id, [x, y, z]),
            Dig::Start => {
                if registry().info(state).has(flag::AIR) {
                    // What a Java client still sees there it digs for a tick, and nothing else.
                    if p.snap.edition == Edition::Java && p.survival_like() {
                        self.dig_begins(id, DigState { x, y, z, start: self.tick, face, stage: 10, when_due: false, done: 0.0, ticks: 1 });
                    }
                    return;
                }
                if !self.plugin_block_hit(id, [x, y, z], state, face) {
                    if let Some(p) = self.players.get_mut(&id) {
                        p.dug = Default::default();
                    }
                    return;
                }
                // What does not break goes back to a Java client as it is, which knows it by
                // then as gone.
                let Some(p) = self.players.get(&id) else { return };
                let (creative, java) = (p.gamemode == 1, p.snap.edition == Edition::Java);
                if !creative && !self.may_break(id, [x, y, z]) {
                    if java {
                        self.resend_block(id, [x, y, z]);
                    }
                    return;
                }
                if !creative && super::enchant_fx::any() {
                    self.dig_fx(id, [x, y, z], state);
                }
                // Vanilla `attack`: a Bedrock punch takes the book off a lectern.
                if !(creative && java) {
                    self.block_attack(id, [x, y, z], state);
                }
                if registry().info(world.get_block(x, y, z)).has(flag::AIR) {
                    // A dragon egg jumped away.
                    if self.players.get(&id).is_some_and(|p| !creative && destroy_progress(&world, p, state) >= 1.0) {
                        self.mines_the_air_it_left(id);
                    }
                    return;
                }
                let Some(p) = self.players.get_mut(&id) else { return };
                if creative {
                    let held = p.inv.held();
                    let spares = !held.breaks_in_creative() || crate::plugin::item_uses::spares_blocks_in_creative(held);
                    if !spares {
                        self.destroy_block(id, x, y, z);
                    }
                    if java && world.get_block(x, y, z) == state {
                        self.resend_block(id, [x, y, z]);
                    }
                    return;
                }
                // `RedStoneOreBlock.attack`.
                if redstone_ore::is_redstone_ore(state) {
                    self.redstone_ore_interact([x, y, z]);
                }
                if registry().block_of(state).name == "note_block" {
                    // Vanilla `attack`: a left-click plays the note.
                    self.note_attack(state, [x, y, z]);
                    self.award_custom(id, super::stats::custom::PLAY_NOTEBLOCK, 1);
                }
                let Some(p) = self.players.get_mut(&id) else { return };
                let per_tick = destroy_progress(&world, p, state);
                if per_tick >= 1.0 {
                    // (A dig given up without a word goes on, counted anew.)
                    p.dug.1 = self.tick;
                    if let Some(d) = p.dig.as_mut() {
                        d.start = self.tick;
                    }
                    self.destroy_block(id, x, y, z);
                    if java && world.get_block(x, y, z) == state {
                        self.resend_block(id, [x, y, z]);
                    }
                } else {
                    let stage = (per_tick * 10.0) as i8;
                    let when_due = beside_their_game(&world, p, state, per_tick).is_lt();
                    let dig = DigState { x, y, z, start: self.tick, face, stage, when_due, done: per_tick, ticks: dig_ticks(per_tick) };
                    self.dig_begins(id, dig);
                }
            }
            Dig::Side => {
                if let Some(d) = p.dig.as_mut() {
                    d.face = face;
                }
            }
            // A Bedrock game says so of a block it has long left for the next one, which goes on.
            Dig::Abort if !java && p.dig.as_ref().is_some_and(|d| [d.x, d.y, d.z] != [x, y, z]) => {}
            Dig::Abort => {
                p.dig = None;
                let other = Some(p.dug.0).filter(|&d| d != [x, y, z]);
                for [x, y, z] in other.into_iter().chain([[x, y, z]]) {
                    self.broadcast(Event::BreakProgress { by: id, x, y, z, stage: -1, ticks: 0 });
                }
            }
            Dig::WhenDue => {
                if let Some(d) = p.dig.as_mut().filter(|d| [d.x, d.y, d.z] == [x, y, z]) {
                    d.when_due = true;
                }
            }
            Dig::Finish => {
                // A plugin kept it from being dug, which a Bedrock game does not know.
                if p.dig.is_none() && p.snap.edition == Edition::Bedrock {
                    self.resend_block(id, [x, y, z]);
                    return;
                }
                let (at, start, stage) = p.dug;
                if at != [x, y, z] || registry().info(state).has(flag::AIR) {
                    if !java {
                        self.resend_block(id, [x, y, z]);
                    }
                    return;
                }
                let per_tick = destroy_progress(&world, p, state);
                // (Whatever is more, for a Bedrock game: it may have landed a tick before it said so.)
                let added = p.dig.as_ref().filter(|d| !java && [d.x, d.y, d.z] == at).map_or(0.0, |d| d.done);
                let progress = added.max(per_tick * (self.tick - start + 1) as f32);
                let too_soon = progress >= 0.7 && self.guard_too_soon(id, [x, y, z], state);
                let Some(p) = self.players.get_mut(&id) else { return };
                if progress >= 0.7 && !too_soon {
                    let java = p.snap.edition == Edition::Java;
                    p.dig = None;
                    self.broadcast(Event::BreakProgress { by: id, x, y, z, stage: -1, ticks: 0 });
                    self.destroy_block(id, x, y, z);
                    if java && world.get_block(x, y, z) == state {
                        self.resend_block(id, [x, y, z]);
                    }
                } else if p.late_dig.is_none() {
                    let begun = DigState { x, y, z, start, face, stage, when_due: false, done: progress, ticks: dig_ticks(per_tick) };
                    p.late_dig = Some(p.dig.take().unwrap_or(begun));
                    // (Their game has it gone, and does not know better.)
                    if beside_their_game(&world, p, state, per_tick).is_gt() {
                        self.resend_block(id, [x, y, z]);
                    }
                }
            }
        }
    }

    /// The digging of a block that takes a while begins, in place of any other.
    fn dig_begins(&mut self, id: i32, dig: DigState) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let (x, y, z, stage, ticks, java) = (dig.x, dig.y, dig.z, dig.stage, dig.ticks, p.snap.edition == Edition::Java);
        let before = p.dig.replace(dig);
        p.dug = ([x, y, z], self.tick, stage);
        if let Some(late) = p.late_dig.as_mut() {
            late.stage = stage;
        }
        if let Some(d) = before.filter(|d| java && [d.x, d.y, d.z] != [x, y, z]) {
            self.resend_block(id, [d.x, d.y, d.z]);
        }
        self.broadcast(Event::BreakProgress { by: id, x, y, z, stage, ticks });
    }

    /// A player breaks a block: drops, experience, tool wear, hunger.
    fn destroy_block(&mut self, id: i32, x: i32, y: i32, z: i32) {
        // (A plugin block that takes several places breaks at its first one, whichever was dug.)
        let [x, y, z] = self.first_place([x, y, z]);
        let world = self.world.clone();
        let reg = registry();
        let state = world.get_block(x, y, z);
        // `DebugStickItem.canDestroyBlock`: never, whoever holds it.
        if let Some(p) = self.players.get_mut(&id).filter(|p| p.inv.held().info().name == "debug_stick") {
            let slot = p.inv.selected;
            return self.debug_stick(id, slot, [x, y, z], false);
        }
        if !self.may_break(id, [x, y, z]) || !self.plugin_block_break(id, [x, y, z], state) {
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        if reg.info(state).has(flag::AIR) || reg.info(state).hardness < 0.0 && p.gamemode != 1 {
            return;
        }
        let survival = p.survival_like();
        // Who has seen it break already: whoever dug it, but nobody where a plugin wanted it.
        let by = if self.plugins.breaking_for.is_some() { 0 } else { id };
        // `TntBlock.playerWillDestroy`: unstable TNT lights when broken outside creative.
        if p.gamemode != 1 && kind::of(state) == Kind::Tnt && reg.prop(state, "unstable") == Some("true") {
            self.prime_tnt([x, y, z], None);
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let tool = p.inv.held().clone();
        // `DecoratedPotBlock.playerWillDestroy`: a tool shatters the pot into its sherds.
        let state = if interact::ib(state) == interact::Ib::Pot { pot::cracked_by(state, &tool) } else { state };
        let block = reg.block_index(state);
        let harvest = !reg.info(state).has(flag::REQUIRES_TOOL) || tool.tool().is_some_and(|t| t.correct_for_drops(block));
        let hardness = reg.info(state).hardness;
        // A creative player breaking a piston head takes the piston too (no drops).
        if !survival && kind::of(state) == Kind::PistonHead {
            self.head_player_will_destroy(state, [x, y, z]);
        }
        // Shears disarm string before it breaks (`TripWireBlock.playerWillDestroy`).
        if kind::of(state) == Kind::Tripwire {
            self.wire_player_will_destroy(id, [x, y, z], state, tool.info().name == "shears");
        }
        // `DoublePlantBlock.playerWillDestroy`: a tall plant drops its loot while both halves
        // still stand.
        let tall_plant = matches!(items::block_extra(block).class, "DoublePlantBlock" | "TallFlowerBlock" | "SmallDripleafBlock" | "TallSeagrassBlock" | "PitcherCropBlock");
        if tall_plant && survival {
            let items = self.block_loot(state, [x, y, z], Some(id), tool.clone(), None, None);
            let (items, xp) = self.plugin_block_drops(Some(id), [x, y, z], state, items, 0, true);
            for d in items {
                self.pop_resource(x, y, z, d);
            }
            self.pop_experience([x, y, z], xp);
        }
        // The other half of a door, bed or tall plant breaks by itself once this one is gone,
        // with its own loot. Where nothing may drop, the half that has the loot goes first
        // (`preventDropFromBottomPart`).
        let door = !tall_plant && reg.prop(state, "half") == Some("upper");
        let loot_elsewhere = reg.prop(state, "part") == Some("foot") || door || tall_plant && reg.prop(state, "half") == Some("upper");
        if (!survival || door && !harvest) && loot_elsewhere {
            if let Some((ox, oy, oz)) = place::other_half(x, y, z, state) {
                let o = world.get_block(ox, oy, oz);
                if reg.block_of(o).name == reg.block_of(state).name {
                    self.set_block_flags([ox, oy, oz], super::fluid::legacy_block(o), update::fl::ALL | update::fl::SUPPRESS_DROPS);
                    self.broadcast(Event::BlockBroken { by, x: ox, y: oy, z: oz, state: o });
                }
            }
        }
        // `Block.playerWillDestroy`: piglins mind who breaks gold or a chest, and the break
        // is heard.
        if mob::kinds::piglin::guards(block) {
            self.anger_nearby_piglins(id, false);
        }
        self.creaking_heart_broken([x, y, z], state, crate::game::mob::Damage::by(DamageKind::PlayerAttack, id));
        self.game_event_at(GameEvent::BlockDestroy, [x, y, z], GameCtx::by_block(Some(id), state));
        // A container's screens close first (writing it back), then its block entity goes.
        let mut be = self.take_block_entity([x, y, z]);
        // `Level.removeBlock`: the water it stood in stays (kelp and seagrass always have some).
        let changed = world.get_block(x, y, z) != super::fluid::legacy_block(state);
        // (Told before it goes: the other half of a bed or a door follows it.)
        self.broadcast(Event::BlockBroken { by, x, y, z, state });
        self.set_block_flags([x, y, z], super::fluid::legacy_block(state), update::fl::ALL | update::fl::HELD_IS_OUT);
        let name = reg.block_of(state).name;
        if !survival && turtle_egg::is_egg(state) {
            // Bedrock hears the eggs in creative mode too.
            let pos = [x, y, z].map(|c| c as f64 + 0.5);
            self.broadcast_near(pos, 16.0, Event::LevelSound { pos, name: "block.turtle_egg.break", extra: -1, state: 0, entity: "" });
        }
        let shulker = name.ends_with("shulker_box");
        if let Some(be) = &mut be {
            if shulker {
                // Creative players still get a filled shulker box back (vanilla
                // `ShulkerBoxBlock.playerWillDestroy`); survival drops come from the loot table.
                let items = super::container::read_items(be.list("Items"), 27);
                if !survival && items.iter().any(|s| !s.is_empty()) {
                    if let Some(item) = items::item_id(name) {
                        let mut box_item = ItemStack::new(item, 1);
                        for (k, v) in [("custom_name", be.get("CustomName")), ("lock", be.get("lock"))] {
                            if let Some(v) = v {
                                box_item.set_component(k, v.clone());
                            }
                        }
                        if let Some(c) = super::container::items_to_component(&items) {
                            box_item.set_component("container", c);
                        }
                        let pos = [x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5];
                        self.spawn_entity(pos, [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1], Body::Item { stack: box_item, pickup_delay: 10 });
                    }
                }
            } else {
                if hives::is_hive(state) && !survival {
                    self.hive_creative_drop([x, y, z], state, be);
                }
                self.spill_block_entity([x, y, z], state, be);
            }
        }
        if survival {
            // `ItemStack.mineBlock`, once the block is gone and before it drops anything. (`ShearsItem.mineBlock`:
            // shears wear on flowers and vines too.)
            let blunts = if tool.info().class == "ShearsItem" { !items::tags().block("fire").is_some_and(|t| t.contains(block)) } else { hardness != 0.0 };
            let wear = tool.tool().map_or(0, |t| t.damage_per_block());
            if let Some(sel) = self.players.get(&id).map(|p| p.inv.selected).filter(|_| blunts && wear > 0) {
                self.tool_wears(id, sel, wear);
            }
            // Statistics: the tool used and, if it could harvest the block, the block mined.
            self.mined_stats(id, block, harvest && changed, tool.tool().is_some().then_some(tool.id));
            // (`Block.playerDestroy`: only what is broken with the right tool.)
            if let Some(p) = self.players.get_mut(&id).filter(|_| harvest && changed) {
                p.add_exhaustion(0.005);
            }
        }
        if survival && !harvest && changed && !tall_plant {
            // (Plugins may have it drop something after all.)
            let (items, xp) = self.plugin_block_drops(Some(id), [x, y, z], state, Vec::new(), 0, true);
            for d in items {
                self.pop_resource(x, y, z, d);
            }
            self.pop_experience([x, y, z], xp);
        }
        if survival && harvest && changed {
            // The player is the loot's "this" entity (chorus flowers and snow check for one).
            let items = if tall_plant { Vec::new() } else { self.block_loot(state, [x, y, z], Some(id), tool.clone(), None, Some(be.clone())) };
            // `EnchantmentHelper.processBlockExperience`: Silk Touch leaves none (a spawner's
            // is not asked about).
            let mut xp = ore_xp(reg.block_of(state).name);
            if xp > 0 && name != "spawner" {
                let kept = if tool.enchantment("silk_touch") > 0 { 0 } else { xp };
                xp = enchant_fx::of_item(super::enchant_fx::What::BlockXp, &tool, &tool, xp as f32, &mut fastrand::f32).map_or(kept, |v| v as i32);
            }
            let (items, xp) = if tall_plant { (items, xp) } else { self.plugin_block_drops(Some(id), [x, y, z], state, items, xp, true) };
            for d in items {
                self.pop_resource(x, y, z, d);
            }
            self.pop_experience([x, y, z], xp);
            // `spawnAfterBreak` (silverfish leave infested blocks).
            self.infested_broken([x, y, z], state, Some(&tool));
            // `Block.playerDestroy` overrides.
            self.turtle_egg_player_destroyed([x, y, z], state);
            self.ice_player_destroyed([x, y, z], state, &tool);
            if matches!(name, "beehive" | "bee_nest") {
                // `BeehiveBlock.playerDestroy`: the bees come out (silk touch keeps them in),
                // then bee_nest_destroyed with the bees still inside.
                let inside = self.hive_player_destroyed(id, [x, y, z], state, &tool, be.as_ref());
                self.adv_bee_nest(id, state, &tool, inside);
            }
        }
    }

    /// What a removed block's block entity leaves (vanilla `preRemoveSideEffects`): a
    /// container's items spill, campfire food falls off, a furnace pops its experience.
    /// `be` is left without them, which is what its loot table then finds.
    fn spill_block_entity(&mut self, p: [i32; 3], state: u16, be: &mut crate::nbt::Compound) {
        let mut left = be.clone();
        self.spill_items(p, state, be);
        if registry().block_of(state).name.ends_with("shulker_box") {
            return;
        }
        for k in ["Items", "LootTable", "LootTableSeed", "item", "RecordItem", "ticks_since_song_started"] {
            left.remove(k);
        }
        *be = left;
    }

    fn spill_items(&mut self, [x, y, z]: [i32; 3], state: u16, be: &crate::nbt::Compound) {
        let name = registry().block_of(state).name;
        if let Some((_, holds)) = crate::data::blocks::holds(name) {
            return self.drop_contents([x, y, z], super::container::read_items(be.list("Items"), holds.slots as usize));
        }
        // A shulker box keeps its contents in the dropped box (loot table).
        if !name.ends_with("shulker_box") {
            // Looking into a chest or pot nobody opened yet fills it (`unpackLootTable`); what
            // lies in suspicious sand is gone with it.
            if let (Some(table), Some(ty)) = (be.str("LootTable"), crate::data::block_entities::of_block(name).filter(|&ty| ty != "brushable_block")) {
                let size = super::container::size_of(ty);
                let mut items = super::container::read_items(be.list("Items"), size);
                let seed = be.long("LootTableSeed").unwrap_or(0);
                self.fill_loot(&mut items, table, seed, [x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5], None);
                self.drop_contents([x, y, z], items);
                return;
            }
            if campfire::is_campfire(name) {
                // Food on a campfire falls off (vanilla `preRemoveSideEffects`).
                self.drop_contents([x, y, z], super::container::read_items(be.list("Items"), 4));
            } else if name == "jukebox" {
                // The disc pops out (`JukeboxBlockEntity.preRemoveSideEffects`).
                self.jukebox_spill([x, y, z], state, be);
            } else if name == "decorated_pot" {
                // The item stored in a pot spills (`DecoratedPotBlockEntity`).
                if let Some(item) = be.compound("item").map(ItemStack::from_nbt).filter(|s| !s.is_empty()) {
                    self.drop_contents([x, y, z], vec![item]);
                }
            } else if name == "lectern" {
                // The book drops in front (`LecternBlockEntity.preRemoveSideEffects`).
                self.lectern_spill([x, y, z], state, be);
            } else if name == "chiseled_bookshelf" {
                // The books fall out (`BlockEntity.preRemoveSideEffects` of a container).
                self.drop_contents([x, y, z], super::container::read_items(be.list("Items"), 6));
            } else if crate::data::block_entities::of_block(name) == Some("shelf") {
                self.drop_contents([x, y, z], super::container::read_items(be.list("Items"), 3));
            } else if menu::screen_of(name).is_some_and(|k| k.block_size().is_some()) {
                // Chests, barrels, dispensers, droppers, hoppers, furnaces and brewing stands
                // spill their contents.
                self.drop_contents([x, y, z], super::container::read_items(be.list("Items"), 27));
                // A furnace pops the experience it still holds (vanilla `preRemoveSideEffects`).
                let mut rest = be.clone();
                if let (Some(ty), true) = (crate::data::block_entities::of_block(name), be.get("RecipesUsed").is_some()) {
                    if let Some(super::machine::Machine::Furnace(mut f)) = super::machine::Machine::load(ty, &mut rest) {
                        let (xp, _) = f.take_experience();
                        if xp > 0 {
                            self.award_xp([x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5], xp);
                        }
                    }
                }
            }
        }
    }

    /// A block entity about to be removed with its block: open screens on it close (their
    /// changes written back) and its saved data is returned.
    fn take_block_entity(&mut self, pos: [i32; 3]) -> Option<crate::nbt::Compound> {
        self.leave_block_entity(pos);
        let [x, y, z] = pos;
        self.world.block_entity(x, y, z)
    }

    /// The same for one whose data nobody wants.
    fn leave_block_entity(&mut self, pos: [i32; 3]) {
        // Its lid falls with it: no closing animation or sound (vanilla `stopOpen`'s `remove`).
        self.openers.remove(&pos);
        let viewers: Vec<i32> = self.players.values().filter(|p| p.menu.block == Some(pos) || p.menu.sources.contains(&Store::Block(pos))).map(|p| p.snap.id).collect();
        for v in viewers {
            self.close_top_screen(v, true);
        }
        self.store_container(pos, true);
        self.flush_spawner(pos);
    }

    /// Vanilla `Containers.dropContents`: each stack spills in random clumps of 10 to 30.
    fn drop_contents(&mut self, [x, y, z]: [i32; 3], items: Vec<ItemStack>) {
        for s in items {
            self.drop_at([x as f64, y as f64, z as f64], s);
        }
    }

    /// Data a placed block takes from its item (vanilla `BlockEntity.applyComponents`): a
    /// custom name, a shulker box's contents, a lock, a loot table, a hive's bees, raw block
    /// entity data; and block state properties the item carries.
    fn apply_item_to_block(&mut self, x: i32, y: i32, z: i32, stack: &ItemStack) {
        use crate::nbt::Tag;
        if stack.components.is_none() {
            return;
        }
        let placed = self.world.get_block(x, y, z);
        let name = registry().block_of(placed).name;
        // `BlockItem.updateBlockStateFromTag`: the state the item remembers (a hive's honey).
        if let Some(Tag::Compound(props)) = stack.component("block_state") {
            let state = props.0.iter().fold(placed, |s, (k, v)| if let Tag::String(v) = v { kind::set_str(s, k, v) } else { s });
            if state != placed {
                self.set_block_flags([x, y, z], state, update::fl::CLIENTS);
            }
        }
        let Some(ty) = crate::data::block_entities::of_block(name) else { return };
        let mut be = self.world.block_entity(x, y, z).unwrap_or_default();
        let before = be.clone();
        if let Some(Tag::Compound(data)) = stack.component("block_entity_data") {
            for (k, v) in &data.0 {
                if !matches!(k.as_str(), "id" | "x" | "y" | "z") {
                    be.insert(k.clone(), v.clone());
                }
            }
        }
        if let Some(c) = &stack.components {
            super::block_data::apply(ty, &mut be, c);
        }
        if be != before && ty == "mob_spawner" && stack.component("block_entity_data").is_none() {
            // (What the item carries is no data read: the list of a new spawner stays empty.)
            be.insert("SpawnPotentials".to_string(), Tag::List(0, Vec::new()));
        }
        if be != before {
            self.world.set_block_entity(x, y, z, ty, be.clone());
            if ty == "command_block" {
                self.command_block_loaded([x, y, z], None);
            }
            if matches!(ty, "structure_block" | "jigsaw") {
                self.game_master_block_loaded([x, y, z]);
            }
            if matches!(ty, "banner" | "skull" | "campfire" | "shelf") {
                // These are drawn from the block entity (vanilla sends its update tag).
                let state = self.world.get_block(x, y, z);
                // Block changes go out first, as vanilla sends them before block entity data.
                self.send_block_changes();
                self.broadcast(Event::BlockEntityData { x, y, z, state, ty, data: std::sync::Arc::new(be) });
            }
        }
    }

    /// Set a block through the update engine: `update` is vanilla `setBlockAndUpdate`
    /// (neighbour and shape updates), otherwise only clients are told (flag 2).
    fn set_block(&mut self, x: i32, y: i32, z: i32, state: u16, update: bool) {
        self.set_block_flags([x, y, z], state, if update { update::fl::ALL } else { update::fl::CLIENTS });
    }

    // ---------- using items ----------

    /// Vanilla `handleUseItemOn`: a click on a block, and the advancement trigger for one that
    /// did anything.
    #[allow(clippy::too_many_arguments)]
    fn use_item_on(&mut self, id: i32, hand: u8, x: i32, y: i32, z: i32, face: u8, cursor: [f32; 3], sneaking: bool) {
        let in_hand = |s: &Sim| s.players.get(&id).map(|p| if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] }.clone()).unwrap_or_default();
        let before = in_hand(self);
        self.block_answered = None;
        (self.click.done, self.click.item, self.click.by_block) = (false, false, false);
        // A Java player is told of the build height, where a click is past it or could not
        // place anything for it.
        let d = self.world.dim();
        let told = self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Java && !p.dead && p.reaches_block([x, y, z], self.s.combat.block_reach_buffer));
        if told && !(d.min_y()..d.max_y()).contains(&y) {
            return self.build_limit_message(id, y >= d.max_y());
        }
        self.click_block(id, hand, x, y, z, face, cursor, sneaking);
        if told && self.block_answered.is_none() && (face == 1 && y == d.max_y() - 1 || face == 0 && y == d.min_y()) && self.may_interact(id, [x, y, z]) && self.would_place(id, &before) {
            self.build_limit_message(id, face == 1);
        }
        if self.click.done && self.click.item {
            let slot = self.players.get(&id).map_or(0, |p| if hand == 0 { p.inv.selected } else { inventory::OFFHAND });
            self.after_use(id, slot, &before, false);
        }
        self.click.by_block = self.block_answered.is_some() && !self.click.item;
        // (What is left of the stack that was used: nothing, if it became something else.)
        self.adv_click_over(id, |s| Some(in_hand(s)).filter(|left| left.id == before.id).unwrap_or(ItemStack::EMPTY));
    }

    /// A click with the main hand is over: a plugin's block took it (the number of the packet),
    /// or not.
    fn block_took_click(&mut self, id: i32, took: Option<i32>) {
        let tick = self.tick;
        let Some(p) = self.players.get_mut(&id) else { return };
        p.answered = took.filter(|_| p.snap.edition == Edition::Java).map(|seq| player::Answered { tick, seq, step: player::ClickStep::MainOnBlock });
        if p.answered.is_some() {
            // (The client may have placed what it holds.)
            p.inv.dirty |= 1 << p.inv.selected;
        }
    }

    /// Whether this packet of a Java client only goes on with a click that a plugin's block took
    /// (`Answered`). What the client did by itself is put right then.
    fn click_was_answered(&mut self, id: i32, step: player::ClickStep, seq: i32) -> bool {
        let tick = self.tick;
        let Some(p) = self.players.get_mut(&id) else { return false };
        let goes_on = |a: &player::Answered| a.step < step && seq == a.seq.wrapping_add(1) && tick - a.tick <= 2;
        let Some(a) = p.answered.take().filter(goes_on) else { return false };
        p.answered = Some(player::Answered { seq, step, ..a });
        let main = matches!(step, player::ClickStep::MainOnBlock | player::ClickStep::MainItem);
        p.inv.dirty |= 1 << if main { p.inv.selected } else { inventory::OFFHAND };
        // (It may have begun to eat, or to draw a bow.)
        if p.using.is_none() && matches!(step, player::ClickStep::MainItem | player::ClickStep::OffItem) {
            p.send(Event::Using { id, hand: None });
        }
        true
    }

    /// `wasBlockPlacementAttempt`: an item that places something, if it is not cooling down.
    fn would_place(&self, id: i32, stack: &ItemStack) -> bool {
        let i = stack.info();
        let places = i.block != crate::data::items::NONE || i.name.ends_with("_bucket") && i.name != "milk_bucket" || matches!(i.name, "flint_and_steel" | "fire_charge");
        !stack.is_empty() && places && !self.on_cooldown(id, stack)
    }

    #[allow(clippy::too_many_arguments)]
    fn click_block(&mut self, id: i32, hand: u8, x: i32, y: i32, z: i32, face: u8, cursor: [f32; 3], sneaking: bool) {
        let world = self.world.clone();
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead || !in_reach(p, x, y, z, self.s.combat.block_reach_buffer) || face > 5 {
            return;
        }
        if !self.guard_click(id, [x, y, z], face) {
            return;
        }
        // Spawn protection and the world border (vanilla `handleUseItemOn`: outside the
        // border it shows the build height message); the caller sends both blocks back.
        if !self.may_interact(id, [x, y, z]) {
            if self.under_spawn_protection(id, [x, y, z]) {
                self.spawn_protection_message(id, [x, y, z]);
            } else {
                self.build_limit_message(id, true);
            }
            return;
        }
        // (Of a plugin block that takes several places, the first one is meant, whichever is clicked.)
        let first = self.first_place([x, y, z]);
        if !self.plugin_interact(id, hand, Some(first)) {
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.gamemode == 3 {
            let java = p.snap.edition == Edition::Java;
            // Spectators can look into containers and go through portals, nothing else.
            let state = world.get_block(x, y, z);
            // (An ender chest is no `MenuProvider`.)
            if let Some(kind) = menu::screen_of(registry().block_of(state).name).filter(|k| !java || *k != MenuKind::EnderChest) {
                self.open_screen(id, kind, first);
                self.block_answered = Some((commands::triggers::kind::ANY_BLOCK_USE, [x, y, z], ItemStack::EMPTY));
            } else if lectern::has_book(state) {
                self.lectern_open(id, [x, y, z]);
                self.block_answered = Some((commands::triggers::kind::ANY_BLOCK_USE, [x, y, z], ItemStack::EMPTY));
            } else if java && self.spectator_uses_portal(id, [x, y, z]) {
                self.block_answered = Some((commands::triggers::kind::ANY_BLOCK_USE, [x, y, z], ItemStack::EMPTY));
            }
            return;
        }
        let c = Ctx { x, y, z, face, cursor, yaw: p.snap.pos.yaw, pitch: p.snap.pos.pitch, sneaking, from: None };
        let clicked = world.get_block(x, y, z);
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let both_empty = p.inv.held().is_empty() && p.inv.slots[inventory::OFFHAND].is_empty();
        // Beds and respawn anchors (bed.rs); `pass`: the block passed, the item is used.
        let pass = if !sneaking || both_empty {
            match self.respawn_block_use(id, hand, slot, [x, y, z], clicked) {
                Some(interact::Use::Done) => return self.adv_used_on_block([x, y, z], &stack),
                Some(interact::Use::Bare) => return self.adv_block_answers([x, y, z]),
                Some(interact::Use::Pass) => true,
                None => false,
            }
        } else {
            false
        };
        // `NoteBlock.useItemOn`: a mob's head goes on top of a note block, which stays as tuned.
        static NOTE_BLOCK_TOPS: ItemTag = ItemTag::new("noteblock_top_instruments");
        let pass = pass || face == 1 && NOTE_BLOCK_TOPS.has(stack.id) && kind::of(clicked) == kind::Kind::NoteBlock;
        // Block interactions first (doors, gates...), unless sneaking with something in hand.
        if (!sneaking || both_empty) && !pass {
            if self.use_on_fire_block(id, slot, [x, y, z], clicked) || self.light_tnt_with_item(id, slot, [x, y, z], clicked) {
                return self.adv_used_on_block([x, y, z], &stack);
            }
            // `FenceBlock.useWithoutItem`: a click on a fence ties what the player holds on
            // leads to it.
            if hand == 0 && mob::decor::knot::is_fence(clicked) && self.bind_player_mobs(id, [x, y, z]) {
                self.swing(id);
                return self.adv_block_answers([x, y, z]);
            }
            // Signs and the other blocks of interact.rs answer the click themselves.
            match self.block_use(id, hand, slot, [x, y, z], clicked, face, cursor) {
                interact::Use::Done => return self.adv_used_on_block([x, y, z], &stack),
                interact::Use::Bare => return self.adv_block_answers([x, y, z]),
                interact::Use::Pass => {}
            }
            // Command blocks hand their data to operators in creative mode (cmdblock.rs).
            // (From here on what `useWithoutItem` does, but for vaults and ore: with the main hand
            // alone.)
            let bare = hand == 0;
            if bare && (self.command_block_use(id, [x, y, z], clicked) || self.game_master_block_use(id, [x, y, z], clicked)) {
                self.swing(id);
                return self.adv_block_answers([x, y, z]);
            }
            if let Some(kind) = menu::screen_of(registry().block_of(clicked).name).filter(|_| bare) {
                self.open_screen(id, kind, first);
                self.swing(id);
                return self.adv_block_answers([x, y, z]);
            }
            if bare && self.sit_where_clicked(id, first, [x as f64 + cursor[0] as f64, y as f64 + cursor[1] as f64, z as f64 + cursor[2] as f64]) {
                self.swing(id);
                return self.adv_block_answers([x, y, z]);
            }
            let may_build = self.players.get(&id).is_some_and(|p| p.gamemode != 2);
            if bare && self.redstone_use([x, y, z], clicked, may_build) {
                // (A button that is in already takes the click without an answer.)
                if kind::of(clicked) != Kind::Button || !kind::get_bool(clicked, "powered") {
                    self.swing(id);
                }
                return self.adv_block_answers([x, y, z]);
            }
            if self.vault_use(id, slot, [x, y, z], clicked) {
                self.swing_server(id);
                return self.adv_used_on_block([x, y, z], &stack);
            }
            if bare && self.bell_use([x, y, z], clicked, face, cursor[1] as f64) {
                self.swing(id);
                return self.adv_block_answers([x, y, z]);
            }
            if bare && self.plant_use([x, y, z], clicked, &stack, Some(id)) {
                self.swing(id);
                return self.adv_block_answers([x, y, z]);
            }
            // `RedStoneOreBlock.useItemOn`: the ore lights up; a block in hand is still
            // placed, any other item is not used.
            if redstone_ore::is_redstone_ore(clicked) {
                self.redstone_ore_interact([x, y, z]);
                let block = stack.info().block;
                let front = self.bs(update::rel([x, y, z], face));
                if block == items::NONE || !(registry().info(front).has(flag::AIR) || place::can_be_replaced(front, block)) {
                    self.swing(id);
                    return self.adv_used_on_block([x, y, z], &stack);
                }
            }
            if let Some(changes) = bare.then(|| place::interact(&world, x, y, z, clicked, &c)).flatten() {
                // Doors and gates: vanilla flags 10 (no neighbour updates; the other half
                // follows through its shape update); trapdoors flag 2.
                let flags = match super::kind::of(clicked) {
                    super::kind::Kind::Door | super::kind::Kind::FenceGate => update::fl::CLIENTS | update::fl::IMMEDIATE,
                    super::kind::Kind::TrapDoor => update::fl::CLIENTS,
                    _ => update::fl::ALL,
                };
                // (Its neighbours may have shut it again by the time it is heard.)
                let open = changes.iter().any(|&(cx, cy, cz, s)| [cx, cy, cz] == [x, y, z] && registry().prop(s, "open") == Some("true"));
                for (cx, cy, cz, s) in changes {
                    self.set_block_flags([cx, cy, cz], s, flags);
                }
                if super::kind::of(clicked) == super::kind::Kind::TrapDoor && registry().prop(clicked, "waterlogged") == Some("true") {
                    self.schedule_fluid([x, y, z], crate::data::behavior::WATER, 5);
                }
                // A door, trapdoor or gate swinging is heard.
                if matches!(super::kind::of(clicked), super::kind::Kind::Door | super::kind::Kind::TrapDoor | super::kind::Kind::FenceGate) {
                    self.swing_sound(Some(id), clicked, [x, y, z], open);
                    self.game_event_at(if open { GameEvent::BlockOpen } else { GameEvent::BlockClose }, [x, y, z], GameCtx::by(id));
                }
                self.swing(id);
                return self.adv_block_answers([x, y, z]);
            }
        }
        if stack.is_empty() || self.item_cools(id, hand) {
            return;
        }
        // `ItemStack.useOn`: adventure players only with an item made for this block.
        if !self.may_use_on(id, &stack, [x, y, z]) {
            return;
        }
        self.click.item = true;
        if let Some(done) = self.map_on_banner(&stack, [x, y, z], clicked) {
            if !done {
                return;
            }
            self.swing(id);
            return self.adv_used_on_block([x, y, z], &stack);
        }
        let info = stack.info();
        if self.compass_use_on(id, slot, [x, y, z], clicked) {
            return;
        }
        if info.name == "debug_stick" {
            self.debug_stick(id, slot, [x, y, z], true);
            if self.game_master(id) {
                self.adv_used_on_block([x, y, z], &stack);
            }
            return;
        }
        match self.item_on_fire_block(id, slot, [x, y, z], clicked, face) {
            Some(true) => return self.adv_used_on_block([x, y, z], &stack),
            Some(false) => return,
            None => {}
        }
        if info.name == "brush" {
            // `BrushItem.useOn` (brush.rs).
            self.brush_use_on(id, hand, [x, y, z], face);
            return self.adv_used_on_block([x, y, z], &stack);
        }
        if mob::own::hatched_by(&stack).is_some() {
            self.use_spawn_egg(id, slot, [x, y, z], clicked, face);
            return self.adv_used_on_block([x, y, z], &stack);
        }
        if info.name == "end_crystal" {
            if self.use_end_crystal(id, slot, [x, y, z], clicked) {
                self.adv_used_on_block([x, y, z], &stack);
            }
            return;
        }
        if info.name == "firework_rocket" {
            if self.use_firework_on(id, hand, [x, y, z], face, cursor) {
                self.adv_used_on_block([x, y, z], &stack);
            }
            return;
        }
        if info.name == "ender_eye" && self.use_ender_eye_on(id, slot, [x, y, z]) {
            return self.adv_used_on_block([x, y, z], &stack);
        }
        if Self::hanging_of_item(info.name).is_some() {
            // `HangingEntityItem.useOn`: item frames and paintings go on the clicked face.
            if self.use_hanging_item(id, hand, [x, y, z], face) {
                self.adv_used_on_block([x, y, z], &stack);
            }
            return;
        }
        if info.name == "lead" && mob::decor::knot::is_fence(clicked) {
            // `LeadItem.useOn` (the fence itself passed: sneaking, or the off hand).
            if self.bind_player_mobs(id, [x, y, z]) {
                self.swing_server(id);
                self.adv_used_on_block([x, y, z], &stack);
            }
            return;
        }
        if info.name == "armor_stand" {
            // `ArmorStandItem.useOn`.
            if self.use_armor_stand_item(id, hand, [x, y, z], face) {
                self.adv_used_on_block([x, y, z], &stack);
            }
            return;
        }
        if info.name.ends_with("_cushion") {
            // `CushionItem.useOn`.
            if self.use_cushion_item(id, hand, [x, y, z], face, cursor) {
                self.adv_used_on_block([x, y, z], &stack);
            }
            return;
        }
        if mob::vehicle::minecart::of_item(info.name).is_some() {
            // `MinecartItem.useOn`: on a rail it sets its cart down, elsewhere nothing.
            if self.use_minecart_item(id, hand, [x, y, z]) {
                self.adv_used_on_block([x, y, z], &stack);
            }
            return;
        }
        // Tools, honeycomb, shears on vines, water bottles on dirt (item_use.rs).
        let whose = item_use::Whose::of(&stack);
        if whose != item_use::Whose::Place && self.item_use_on(id, hand, slot, [x, y, z], face, sneaking) {
            return;
        }
        if Self::boat_of_item(info.name).is_some() {
            // As with buckets below: Java clients follow up with a use-item packet, Bedrock
            // clients send the spot they aimed at.
            if self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock) {
                self.use_boat_item(id, hand, Some([x as f64 + cursor[0] as f64, y as f64 + cursor[1] as f64, z as f64 + cursor[2] as f64]));
            }
            return;
        }
        if buckets::is_bucket(&stack) {
            // Java clients follow up with a use-item packet (the bucket traces the view
            // itself); Bedrock clients send the block they aimed at, fluids included.
            if self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock) {
                self.use_bucket(id, hand, Some(([x, y, z], face)));
            }
            return;
        }
        if info.name == "glass_bottle" {
            if self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock) {
                self.bottle_water(id, hand, Some([x, y, z]));
            }
            return;
        }
        if info.name == "bone_meal" {
            // `BoneMealItem.useOn`: grow the block, else seagrass in the water in front of a
            // sturdy face. Creative players keep their bone meal.
            let at = [x, y, z];
            let front = update::rel(at, face);
            self.plugins.gardener = Some(id);
            let grown = self.deed_at(at, |s| s.grow_crop(at));
            self.plugins.gardener = None;
            let used = if grown {
                self.bonemeal_particles(at);
                true
            } else if crate::data::behavior::sturdy(clicked, face, crate::data::behavior::Support::Full) && self.deed_at(at, |s| s.grow_water_plant(front, Some(face))) {
                self.bonemeal_particles(front);
                true
            } else {
                false
            };
            if used {
                self.award_item_stat(id, super::stats::USED, stack.id, 1);
                self.adv_used_on_block([x, y, z], &stack);
                if let Some(p) = self.players.get_mut(&id) {
                    if p.gamemode != 1 {
                        let mut s = p.inv.slots[slot].clone();
                        s.shrink(1);
                        p.inv.set(slot, s);
                    }
                }
                // Even in creative the last one is used up for a moment.
                if stack.count > 1 {
                    self.use_vibration(GameEvent::ItemInteractFinish, id, slot);
                }
                self.swing_server(id);
            }
            return;
        }
        if info.class == "PlaceOnFluidBlockItem" {
            // Lily pads and frogspawn go on the water in view: Java clients follow up with a
            // use-item packet, Bedrock clients send the water they aimed at.
            if self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock) {
                self.place_on_water(id, hand, Some(([x, y, z], face)));
            }
            return;
        }
        let (block_item, java) = (info.block != items::NONE, self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Java));
        self.place_block_item(id, slot, c, stack.clone());
        if !self.click.done && whose == item_use::Whose::Place && self.item_use_on(id, hand, slot, [x, y, z], face, sneaking) {
            return;
        }
        // `BlockItem.useOn`: what can't be placed here is eaten, if it can be (carrots,
        // potatoes, berries). A Java client asks for nothing more after such a click.
        if !self.click.done && block_item && java && stack.consume_ticks().is_some() && self.start_consuming(id, hand) {
            if self.players.get(&id).is_some_and(|p| p.using.is_some()) {
                self.click.done = true;
                self.award_item_stat(id, super::stats::USED, stack.id, 1);
                self.adv_used_on_block([x, y, z], &stack);
            }
        }
    }

    /// `BlockItem.useOn`: the block in inventory slot `slot` goes where `c` says.
    fn place_block_item(&mut self, id: i32, slot: usize, c: Ctx, stack: ItemStack) {
        let world = self.world.clone();
        let info = stack.info();
        // A plugin block's item places its block (the item itself is a plain carrier).
        let plugin_block = crate::plugin::content::get().and_then(|c| c.placed_by(&stack));
        let snow = info.name == "powder_snow_bucket";
        let (block, wall_block) = plugin_block.map_or((info.block, info.wall_block), |s| (s, items::NONE));
        if block == items::NONE {
            return;
        }
        // `GameMasterBlockItem`: command, structure, jigsaw and test blocks are placed by
        // operators in creative mode only.
        if info.class == "GameMasterBlockItem" && !self.game_master(id) {
            return;
        }
        let Some(changes) = place::place(&world, &c, block, wall_block, info.name) else { return };
        let Some(changes) = self.fit_in(changes) else { return };
        let main = changes[0];
        // (`Level.setBlock` says no to what is there already: a vine that finds no further side.)
        if self.bs([main.0, main.1, main.2]) == main.3 {
            return;
        }
        if !self.plugin_block_place(id, [main.0, main.1, main.2], main.3, c.face, slot) {
            return;
        }
        if crate::data::places::of(main.3).is_some() {
            // Each of the places of a plugin block that takes several is asked for.
            for &(x, y, z, s) in &changes[1..] {
                if !self.plugin_block_place(id, [x, y, z], s, c.face, slot) {
                    return;
                }
            }
        }
        let Some(stack) = self.put_placed(Some(id), changes, stack) else { return };
        self.adv_used_on_block([c.x, c.y, c.z], &stack);
        // `ItemStack.useOn`: an item that did something to a block counts as used.
        self.award_item_stat(id, super::stats::USED, stack.id, 1);
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.gamemode != 1 {
            let mut s = p.inv.slots[slot].clone();
            s.shrink(1);
            // (`SolidBucketItem`)
            p.inv.set(slot, if snow { ItemStack::new(items::item_id("bucket").unwrap(), 1) } else { s });
        }
        if plugin_block.is_some() {
            // A Java client does not know this item places a block: it neither swings
            // the arm nor plays the sound, so the server does both.
            if let Some(snd) = crate::data::sounds::block_sounds(main.3) {
                self.block_sound(None, pos_f([main.0, main.1, main.2]), snd.place, (snd.volume + 1.0) / 2.0, snd.pitch * 0.8);
            }
            self.swing_server(id);
            return;
        }
        self.click.placed = true;
        self.swing(id);
    }

    /// The rest of `BlockItem.place`, once it is known what goes where (`changes`, the block that
    /// was placed first): the blocks stand there, take what the item carries and are heard. `by`:
    /// the player; nobody for a dispenser. Gives the item as the block took it; None: a plugin's
    /// block that takes several places finds one of them taken.
    fn put_placed(&mut self, by: Option<i32>, mut changes: Vec<place::Change>, stack: ItemStack) -> Option<ItemStack> {
        let main = changes[0];
        if crate::data::places::of(main.3).is_some() {
            let all: Vec<_> = changes.drain(..).map(|(x, y, z, s)| ([x, y, z], s)).collect();
            if !self.put_whole(&all, update::fl::ALL | update::fl::IMMEDIATE) {
                return None;
            }
        }
        if stack.info().class == "DoubleHighBlockItem" {
            // The upper half's block goes first, unseen by its neighbours: water stays water,
            // and nothing in it can push the new block out again.
            let above = [main.0, main.1 + 1, main.2];
            let fl = crate::game::fluid::of(self.bs(above));
            let left = if fl.kind == crate::data::behavior::WATER { ids::WATER } else { ids::AIR };
            self.set_block_flags(above, left, update::fl::NEIGHBORS | update::fl::CLIENTS | update::fl::IMMEDIATE | update::fl::KNOWN_SHAPE);
        }
        for (i, (cx, cy, cz, s)) in changes.into_iter().enumerate() {
            // (A bed's head comes after the foot, unless a neighbour has pushed that out again,
            // as a vine does that nothing holds and that goes.)
            if i > 0 && kind::block(self.bs([main.0, main.1, main.2])) != kind::block(main.3) {
                break;
            }
            // (What the neighbours made of the first half goes for the second too: a wire that
            // had power left shuts a door again.)
            let s = match kind::of(s) {
                Kind::Door if i > 0 => kind::set_str(self.bs([main.0, main.1, main.2]), "half", "upper"),
                _ => s,
            };
            self.set_block(cx, cy, cz, s, true);
        }
        let at = [main.0, main.1, main.2];
        let nobody = by.unwrap_or(0);
        // (The last block of a golem is gone by now.)
        let stack = if kind::block(self.bs(at)) == kind::block(main.3) {
            let stack = self.placed_item_data(nobody, at, stack);
            self.apply_item_to_block(main.0, main.1, main.2, &stack);
            // Vanilla `setPlacedBy`.
            self.diode_placed(at);
            if kind::of(main.3) == Kind::Crafter && kind::get_bool(main.3, "triggered") {
                self.schedule_block(at, kind::block(main.3), 4, redstone::prio::NORMAL);
                self.crafter_set_triggered(at, true);
            }
            self.block_placed_by(by, at, &stack);
            self.wither_skull_placed(at);
            self.command_block_placed(at, &stack);
            self.structure_block_placed(nobody, at);
            self.adv_block_used(nobody, commands::triggers::kind::PLACED_BLOCK, at, &stack);
            if stack.info().name == "powder_snow_bucket" {
                self.powder_snow_sound(by, at);
            } else {
                self.place_sound(by, at, main.3, stack.id);
            }
            self.game_event_at(GameEvent::BlockPlace, at, GameCtx::by_block(by, main.3));
            stack
        } else {
            let there = self.bs(at);
            self.place_sound(by, at, there, stack.id);
            self.game_event_at(GameEvent::BlockPlace, at, GameCtx::by_block(by, there));
            stack
        };
        Some(stack)
    }

    /// What `getStateForPlacement` makes of the redstone round a new block, and `isUnobstructed`:
    /// None when a player, a mob or a boat is in the way.
    fn fit_in(&self, mut changes: Vec<place::Change>) -> Option<Vec<place::Change>> {
        let halves = if kind::of(changes[0].3) == Kind::Door { 2 } else { 1 };
        for c in changes.iter_mut().take(halves) {
            c.3 = self.redstone_placement_state([c.0, c.1, c.2], c.3);
        }
        changes.iter().all(|&(x, y, z, s)| !self.obstructed([x, y, z], s)).then_some(changes)
    }

    /// A right click at nothing (`ServerPlayerGameMode.useItem`).
    fn use_item(&mut self, id: i32, hand: u8) {
        let Some(p) = self.players.get(&id) else { return };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let before = p.inv.slots[slot].clone();
        self.click.done = false;
        self.use_item_in(id, hand);
        self.plugin_clicked(None);
        // (`ItemStack.use`: a crossbow and a bundle are of the items that take time.)
        if self.click.done && before.info().name != "crossbow" && !menu::bundle::is_bundle_item(before.info().name) {
            self.after_use(id, slot, &before, false);
        }
    }

    fn use_item_in(&mut self, id: i32, hand: u8) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.dead || p.gamemode == 3 {
            return;
        }
        if self.item_cools(id, hand) {
            return;
        }
        if !self.plugin_item_used(id, hand) {
            return self.refuse_held_item(id, hand);
        }
        if self.hold_item(id, hand) || self.use_projectile_item(id, hand) {
            return;
        }
        let held = self.players.get(&id).map(|p| (if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] }).info().name);
        if held.and_then(Self::boat_of_item).is_some() {
            self.use_boat_item(id, hand, None);
            return;
        }
        let bottle = self.players.get(&id).is_some_and(|p| (if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] }).info().name == "glass_bottle");
        if bottle {
            // `BottleItem.use`: dragon's breath, else water in view (Bedrock clients send
            // the water they aimed at as a clicked block, see `use_item_on`).
            if !self.bottle_dragon_breath(id, hand) && self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Java) {
                self.bottle_water(id, hand, None);
            }
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let stack = if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        if stack.is_empty() {
            return;
        }
        let info = stack.info();
        let (item, hatches, bucket) = (stack.id, mob::own::hatched_by(stack).is_some(), buckets::is_bucket(stack));
        if info.name == "map" {
            return self.use_empty_map(id, hand);
        }
        if self.horn_use(id, hand) || self.knowledge_book_use(id, hand) || self.book_use(id, hand) || self.bundle_use(id, hand) {
            return;
        }
        if bucket {
            return self.use_bucket(id, hand, None);
        }
        if info.class == "PlaceOnFluidBlockItem" {
            return self.place_on_water(id, hand, None);
        }
        if hatches {
            return self.use_spawn_egg_on_water(id, hand);
        }
        if self.start_consuming(id, hand) || self.swap_equipment(id, hand) {
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let stack = if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        if stack.is_shield() {
            // (A Bedrock player raises one by sneaking; a click does nothing.)
            if p.snap.edition == Edition::Java {
                self.start_using(id, hand);
            }
        } else if spear::charges(stack) {
            self.spear_lower(id, hand);
        } else if info.name == "spyglass" {
            // `SpyglassItem.use`: the sound for the others (the player's client plays its
            // own), the statistic, and a use that lasts until released.
            let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            self.start_using(id, hand);
            self.broadcast_near_except(Some(id), pos, 16.0, Event::Sound { java: "item.spyglass.use", bedrock: "", pos, volume: 1.0, pitch: 1.0 });
            self.award_item_stat(id, crate::game::stats::USED, item, 1);
        }
    }

    /// `LivingEntity.startUsingItem`: a hand goes up, unless something is in use already, which
    /// goes on. (Of a Bedrock game the latest click counts.)
    pub(super) fn start_using(&mut self, id: i32, hand: u8) {
        let start = self.tick;
        let Some(p) = self.players.get_mut(&id) else { return };
        let stack = if hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
        if stack.is_empty() || p.using.is_some() && p.snap.edition == Edition::Java {
            return;
        }
        p.using = Some(Using { hand, start, item: stack.id });
        self.broadcast(Event::Using { id, hand: Some(hand) });
    }

    /// `Consumable.startConsuming`: eating or drinking begins, or is over at once for what
    /// takes no time. False: the item in that hand is nothing to consume.
    fn start_consuming(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get_mut(&id) else { return false };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = &p.inv.slots[slot];
        let Some(ticks) = stack.consume_ticks() else { return false };
        // `canConsume`: food only by the hungry.
        if stack.food().is_some_and(|f| !(f.always || p.food < 20 || p.gamemode == 1)) {
            return true;
        }
        if ticks > 0 {
            self.start_using(id, hand);
            return true;
        }
        let java = p.snap.edition == Edition::Java;
        let other = p.using.replace(Using { hand, start: self.tick, item: stack.id });
        self.finish_using(id, true);
        // (What was in use goes on.)
        if let Some(u) = other {
            let hand = u.hand;
            if let Some(p) = self.players.get_mut(&id) {
                p.using = Some(u);
            }
            if !java {
                self.broadcast(Event::Using { id, hand: Some(hand) });
            }
        }
        true
    }

    /// A bite or a sip (`LivingEntity.triggerItemUseEffects`): Bedrock clients get the event
    /// that makes the crumbs and the crunch, the eater's included; Java players other than
    /// the eater get the sound (`Player.playSound` leaves the player itself out).
    fn bite(&mut self, id: i32, stack: ItemStack) {
        self.bite_sound(id, &stack);
        let Some(p) = self.players.get(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        self.broadcast_near(pos, 64.0, Event::Bite { id, stack });
    }

    /// What the others hear of a bite or a sip.
    fn bite_sound(&self, id: i32, stack: &ItemStack) {
        let (volume, pitch) = if stack.is_drunk() {
            (0.5, fastrand::f32() * 0.1 + 0.9)
        } else {
            (0.5 + 0.5 * fastrand::u32(0..2) as f32, (fastrand::f32() - fastrand::f32()) * 0.2 + 1.0)
        };
        self.mouth_sound(id, stack, volume, pitch);
    }

    /// The sound of eating or drinking this, for everyone around but the player.
    fn mouth_sound(&self, id: i32, stack: &ItemStack, volume: f32, pitch: f32) {
        let (Some(p), Some(java)) = (self.players.get(&id), stack.consume_sound()) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        // (A player's sound, also when the item makes the noise of something else.)
        let ev = Event::MobSound { java, bedrock: "", pos, volume, pitch, source: 7, entity: "minecraft:player", baby: false, block: 0 };
        self.broadcast_near_except(Some(id), pos, 16.0, ev);
    }

    /// `LivingEntity.stopUsingItem`: what was in use is put down and does nothing more.
    pub(super) fn cease_using(&mut self, id: i32) {
        if let Some(u) = self.players.get_mut(&id).and_then(|p| p.using.take()) {
            self.horn_ends(id, &u);
            self.broadcast(Event::Using { id, hand: None });
        }
    }

    /// `LivingEntity.releaseUsingItem`: the player lets go of what is in use.
    fn stop_using(&mut self, id: i32) {
        // (`useOnRelease`: a crossbow has one tick more.)
        if let Some(u) = self.players.get(&id).filter(|p| p.snap.edition == Edition::Java).and_then(|p| p.using.as_ref()) {
            self.crossbow_tick(id, self.tick.saturating_sub(u.start));
        }
        let let_go = self.item_let_go(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        let Some(u) = p.using.take() else { return };
        // (Those of bows and tridents: `release_projectile_item`.)
        let slot = if u.hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let used = Some(p.inv.slots[slot].clone()).filter(|s| s.id == u.item);
        if let Some(used) = used.filter(|s| s.info().name == "spyglass" || s.info().name == "crossbow" && !projectile::charged(s).is_empty()) {
            self.after_use(id, slot, &used, false);
        }
        let Some(p) = self.players.get(&id) else { return };
        if crate::data::items::item(u.item).name == "spyglass" {
            // `SpyglassItem.stopUsing`.
            let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            self.broadcast_near_except(Some(id), pos, 16.0, Event::Sound { java: "item.spyglass.stop_using", bedrock: "", pos, volume: 1.0, pitch: 1.0 });
        }
        self.horn_ends(id, &u);
        self.release_projectile_item(id, u);
        self.broadcast(Event::Using { id, hand: None });
        self.plugin_item_release(id, let_go, false);
    }

    /// What is being eaten or drunk is gone. `at_once`: it took no time, so the use never
    /// began, and a Java client has seen to it all by itself.
    fn finish_using(&mut self, id: i32, at_once: bool) {
        let begun = self.players.get(&id).and_then(|p| p.using.as_ref()).filter(|_| !at_once).map(|u| (u.hand, u.start));
        if !self.plugin_consume(id) {
            if let Some((hand, start)) = begun {
                self.meal_over(id, hand, start);
            }
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let Some(u) = p.using.take() else { return };
        let slot = if u.hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let (food, drink) = (stack.food(), stack.is_drunk());
        let told = !at_once || p.snap.edition == Edition::Bedrock;
        if told {
            p.send(Event::UseFinished { stack: stack.clone(), drink });
        }
        // `Consumable.onConsume`: the last bite is heard by the others (the eater's client
        // makes its own of the event above).
        self.bite_sound(id, &stack);
        let Some(p) = self.players.get(&id) else { return };
        if food.is_some() {
            // `FoodProperties.onConsume`: one more bite and the burp, for everyone around (the
            // eater's Java client makes its own).
            self.mouth_sound(id, &stack, 1.0, (fastrand::f32() - fastrand::f32()) * 0.4 + 1.0);
            let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
            let pitch = 0.9 + fastrand::f32() * 0.1;
            self.broadcast_near_except(Some(id), pos, 16.0, Event::Sound { java: "entity.player.burp", bedrock: "", pos, volume: 0.5, pitch });
            // Mojang's Bedrock server places it at the mouth.
            let mouth = [pos[0], pos[1] + 1.52, pos[2]];
            self.broadcast_near(pos, 16.0, Event::PlayerSound { id, pos: mouth, name: "burp", extra: -1 });
        }
        // (BDS 1.26.71.)
        let end = match stack.info().name {
            "potion" => "bottle.empty",
            "ominous_bottle" => "ominous_bottle.end_use",
            _ => "",
        };
        if !end.is_empty() && let Some(p) = self.players.get(&id) {
            let pos = [p.snap.pos.x, p.snap.pos.y + 1.42, p.snap.pos.z];
            self.broadcast_near(pos, 16.0, Event::LevelSound { pos, name: end, extra: -1, state: 0, entity: "" });
        }
        // Food and drink count as used.
        self.award_item_stat(id, super::stats::USED, stack.id, 1);
        self.adv_item(id, commands::triggers::kind::CONSUME_ITEM, &stack);
        self.consume_effects(id, &stack);
        // Eating and drinking are heard by what listens for vibrations.
        self.entity_game_event(if drink { GameEvent::Drink } else { GameEvent::Eat }, id);
        self.consume_one(id, slot);
        self.after_use(id, slot, &stack, true);
        if told {
            self.broadcast(Event::Using { id, hand: None });
        }
        if let Some((hand, start)) = begun {
            self.meal_over(id, hand, start);
        }
    }

    /// `ItemStack.applyAfterUseComponentSideEffects` for what was `before` in the slot: what is
    /// left of an item that was used up, and its rest. `all`: also what vanilla's items leave
    /// by themselves, which most uses see to in their own way.
    pub(super) fn after_use(&mut self, id: i32, slot: usize, before: &ItemStack, all: bool) {
        if let Some(p) = self.players.get_mut(&id) {
            let left = p.inv.slots[slot].clone();
            let used = p.gamemode != 1 && left.count < before.count && (all || before.has_own_remainder());
            if let Some(r) = before.use_remainder().filter(|_| used) {
                if left.is_empty() {
                    p.inv.set(slot, r);
                } else {
                    // `Player.handleExtraItemsCreatedOnUse`.
                    let rest = p.add_item(r);
                    if !rest.is_empty() {
                        self.lets_go(id, rest, false);
                    }
                }
            }
        }
        if let Some(ticks) = before.use_cooldown() {
            self.start_cooldown(id, before, ticks);
        }
    }

    // ---------- combat ----------

    /// Players cannot hit or click what stands outside the world border.
    fn within_border(&self, id: i32, target: i32) -> bool {
        self.entity_position(target).is_none_or(|p| self.border_for(id).contains(p[0].floor(), p[2].floor()))
    }

    fn attack(&mut self, id: i32, target: i32) {
        if self.spear_attack(id, target) || self.cheats(id, target) {
            return;
        }
        if self.mobs.list.contains_key(&target) || self.dragon_part(target).is_some() {
            return self.attack_mob(id, target);
        }
        // A blow at a falling block or lit TNT does nothing, but it is heard.
        if let Some(bb) = self.entities.get(&target).filter(|e| matches!(e.body, Body::Falling(_) | Body::Tnt(_))).map(|e| e.bb()) {
            if let Some(h) = self.melee_begin(id, target, &bb, None, false) {
                self.melee_end(id, &h, false, target, &bb, None);
            }
            return self.post_piercing(id);
        }
        self.attack_player(id, target)
    }

    /// `handleAttack`: a blow at something no client lets its player hit (oneself, items,
    /// orbs, arrows) ends the connection.
    fn cheats(&mut self, id: i32, target: i32) -> bool {
        let Some(p) = self.players.get(&id).filter(|p| p.snap.edition == Edition::Java && p.gamemode != 3 && p.spawn_protection == 0) else { return false };
        let bb = if id == target {
            p.bb()
        } else if let Some(m) = self.mobs.list.get(&target) {
            if !matches!(m.t.name, "arrow" | "spectral_arrow" | "trident") {
                return false;
            }
            m.bb()
        } else if let Some(e) = self.entities.get(&target).filter(|e| matches!(e.body, Body::Item { .. } | Body::Xp { .. })) {
            e.bb()
        } else {
            return false;
        };
        if !melee::in_entity_reach(p, &bb, &self.s.combat) {
            return false;
        }
        log::warn!("Player {} tried to attack an invalid entity", p.snap.name);
        self.kick(id, Text::key("multiplayer.disconnect.invalid_entity_attacked"));
        true
    }

    /// `DamageSource.scalesWithDifficulty` and `Player.hurtServer`: what mobs (and blasts)
    /// do to players depends on the difficulty. Peaceful: nothing.
    fn difficulty_scaled(&self, amount: f32, kind: DamageKind, attacker: Option<i32>) -> f32 {
        let by_mob = || attacker.is_some_and(|a| self.mobs.list.get(&a).is_some_and(|m| m.t.has(mob::types::MobType::LIVING)));
        if !(kind.scaling() == damage::Scaling::Always || kind.scaling() == damage::Scaling::ByMobs && by_mob()) {
            return amount;
        }
        match self.s.difficulty {
            0 => 0.0,
            1 => (amount / 2.0 + 1.0).min(amount),
            3 => amount * 3.0 / 2.0,
            _ => amount,
        }
    }

    /// Damage a player. Returns whether it took effect.
    fn hurt(&mut self, id: i32, amount: f32, kind: DamageKind, attacker: Option<i32>, fell: f64) -> bool {
        let outer = self.harm_begins(id, &mob::Damage { attacker, ..mob::Damage::of(kind) });
        let hurt = self.hurt_now(id, amount, kind, attacker, fell);
        self.blow_ends(outer);
        hurt
    }

    fn hurt_now(&mut self, id: i32, amount: f32, kind: DamageKind, attacker: Option<i32>, fell: f64) -> bool {
        self.reach_doer(attacker);
        let from = self.eng.damage_from.take();
        let direct = self.take_direct();
        let shot = from.and_then(|f| f.shot);
        let Some(p) = self.players.get_mut(&id) else { return false };
        if !p.alive() || amount <= 0.0 {
            return false;
        }
        let bypass = kind.bypasses_invulnerability();
        if !bypass && (!p.survival_like() || p.spawn_protection > 0) {
            return false;
        }
        if attacker.is_some_and(|a| !self.players_may_harm(id, a)) {
            return false;
        }
        // `Player.isInvulnerableTo`: the damage game rules.
        let rule = match kind {
            k if k.is_drowning() => Some("drowning_damage"),
            k if k.is_fall() => Some("fall_damage"),
            k if k.is_fire() => Some("fire_damage"),
            k if k.is_freezing() => Some("freeze_damage"),
            _ => None,
        };
        if rule.is_some_and(|r| !self.rules.bool(r)) {
            return false;
        }
        let Some(p) = self.players.get_mut(&id) else { return false };
        if kind.is_fire() && p.effect(super::effect::FIRE_RESISTANCE).is_some() {
            return false;
        }
        // Frost walker (enchantment effect damage_immunity for burn_from_stepping).
        if kind.burns_from_stepping() && !bypass && p.inv.slots[inventory::FEET].enchantment("frost_walker") > 0 {
            return false;
        }
        // What data packs' enchantments make of it.
        let near = attacker.filter(|a| !kind.is_projectile() || self.weapon_says(*a, kind));
        let hit_by = shot.or(from.and_then(|f| f.direct_living)).or(near);
        let doer = shield::cause(kind, attacker, shot);
        let guard = self.fx_guard(id, &mob::Damage { direct: hit_by, attacker: doer, ..mob::Damage::of(kind) });
        let breach = from.map_or(0, |f| f.breach).max(self.breach_of(hit_by));
        if guard.as_ref().is_some_and(|g| g.immune) {
            return false;
        }
        // `Player.hurtServer`: any hurt shakes the parrots off the shoulders.
        self.drop_shoulder_parrots(id);
        let amount = self.difficulty_scaled(amount, kind, attacker);
        if amount <= 0.0 {
            return false;
        }
        let Some(amount) = self.plugin_damage(id, amount, kind, attacker) else { return false };
        self.wake_up(id);
        // What the advancement triggers see of the damage (the shooter, the direct entity).
        let blow = mob::Damage { kind, attacker, direct: hit_by, pos: None, breach: 0 };
        let original = amount;
        // A raised shield takes what it can (`applyItemBlocking`).
        let blocked = self.apply_item_blocking(id, amount, kind, attacker, from);
        if let Some(b) = blocked.filter(|b| b.amount > 0.0 && b.amount < 3.4e37) {
            self.award_custom(id, super::stats::custom::DAMAGE_BLOCKED_BY_SHIELD, (b.amount * 10.0).round() as i32);
        }
        let mut amount = amount - blocked.map_or(0.0, |b| b.amount);
        let Some(p) = self.players.get_mut(&id) else { return false };
        // Falling anvils, blocks and stalactites wear the helmet and do a quarter less.
        if kind.damages_helmet() && !p.inv.slots[inventory::HEAD].is_empty() {
            if amount > 0.0 && enchant_fx::wears_when_hurt(&p.inv.slots[inventory::HEAD], kind) {
                damage_item(p, inventory::HEAD, ((amount / 4.0) as u16).max(1));
                self.adv_worn(id);
            }
            amount *= 0.75;
        }
        let Some(p) = self.players.get_mut(&id) else { return false };
        let mut dealt;
        let full;
        if p.rests() && !kind.bypasses_cooldown() {
            if amount <= p.last_hurt {
                return false;
            }
            dealt = amount - p.last_hurt;
            p.last_hurt = amount;
            full = false;
        } else {
            p.last_hurt = amount;
            p.rest_begins();
            dealt = amount;
            full = true;
        }
        // `LivingEntity.resolveMobResponsibleForDamage`, of blows on a shield too: who hit it
        // last is what tamed animals and neutral mobs read.
        if let Some(a) = attacker {
            self.note_attacker(id, a, kind);
        }
        let Some(p) = self.players.get_mut(&id) else { return false };
        let pos = p.snap.pos;
        // Fully blocked: no harm, and the attacker's hit "failed" (no knockback, an arrow
        // bounces off). Others hear both the block and the hurt.
        if let Some(b) = blocked.filter(|_| amount <= 0.0) {
            if full {
                match b.broke {
                    true => self.tell_hurt(super::sim::shield::told(id, kind, attacker, from, pos, false)),
                    false => self.on_blocked(id, b),
                }
                self.player_hurt_sound(id, kind, false);
            }
            self.adv_player_hurt(id, &blow, original, amount, true);
            return false;
        }
        // Damage types outside the bypasses_armor tag.
        let armor_applies = !kind.bypasses_armor();
        if armor_applies {
            // Armor wears down by a quarter of the damage, at least 1.
            let wear = ((dealt / 4.0) as u16).max(1);
            for slot in inventory::FEET..=inventory::HEAD {
                if dealt > 0.0 && enchant_fx::wears_when_hurt(&p.inv.slots[slot], kind) {
                    damage_item(p, slot, wear);
                }
            }
        }
        // (Told before the harm is done.)
        self.adv_worn(id);
        let Some(p) = self.players.get_mut(&id) else { return false };
        if armor_applies {
            // (`getArmorValue` is a whole number.)
            let armor = p.attr(super::attribute::ARMOR).floor() as f32;
            let tough = p.attr(super::attribute::ARMOR_TOUGHNESS) as f32;
            let f = 2.0 + tough / 4.0;
            let eff = (armor - dealt / f).clamp(armor * 0.2, 20.0);
            let share = guard.as_ref().map_or(eff / 25.0, |g| g.armor(eff / 25.0, &mut fastrand::f32));
            dealt *= 1.0 - (share - 0.15 * breach as f32).clamp(0.0, 1.0);
        }
        // Resistance: 20% less per level (not for starving, the void or /kill).
        let mut resisted = 0.0;
        if !kind.bypasses_effects() && !kind.bypasses_resistance() {
            let lvl = p.effect_level(super::effect::RESISTANCE) as f32;
            if lvl > 0.0 {
                resisted = dealt;
                dealt = (dealt * (25.0 - 5.0 * lvl) / 25.0).max(0.0);
                resisted -= dealt;
            }
        }
        // Protection enchantments (vanilla "enchantment protection factor", capped at 20).
        if !kind.bypasses_effects() && !kind.bypasses_enchantments() {
            let worn = || (inventory::FEET..=inventory::HEAD).map(|s| mob::combat::protection_points(&p.inv.slots[s], kind)).sum::<u32>() as f32;
            let epf = guard.and_then(|g| g.protection).unwrap_or_else(worn);
            dealt *= 1.0 - epf.clamp(0.0, 20.0) / 25.0;
        }
        // (Worked out as in `Player.actuallyHurt`, to the same last bit.)
        let rest = (dealt - p.absorption).max(0.0);
        let absorbed = dealt - rest;
        p.absorption = (p.absorption - absorbed).max(0.0);
        dealt = rest;
        p.health_dirty = true;
        // (Health above a maximum that was just lowered stays if absorption took all of it.)
        if dealt != 0.0 {
            p.health = (p.health - dealt).min(p.max_health()).max(0.0);
            p.add_exhaustion(kind.exhaustion());
        }
        let dead = p.health <= 0.0;
        let deadly = dead && (kind.bypasses_invulnerability() || super::sim::effects::totem(p).is_none());
        p.last_damage = Some((kind, self.world.game_time()));
        let pos = p.snap.pos;
        self.damage_stats(id, resisted, absorbed, dealt);
        match blocked {
            Some(b) if full && !b.broke => self.on_blocked(id, b),
            _ if full => self.tell_hurt(super::sim::shield::told(id, kind, attacker, from, pos, deadly)),
            _ => {}
        }
        if full {
            self.jolt(id, kind, attacker, from, blocked.is_some());
            if !dead {
                self.player_hurt_sound(id, kind, false);
            }
        }
        if dealt != 0.0 {
            self.record_damage(id, kind, dealt, attacker, direct, fell);
            self.entity_game_event(GameEvent::EntityDamage, id);
        }
        if dead {
            self.die(id, &blow, full);
        }
        self.adv_player_hurt(id, &blow, original, amount, blocked.is_some());
        self.struck(id, &blow);
        self.player_infested(id);
        true
    }

    fn die(&mut self, id: i32, blow: &mob::Damage, heard: bool) {
        if let Some((by, mob)) = self.players.get(&id).map(|p| (p.hurt_by_player.map(|b| b.0), p.hurt_by.map(|b| b.uuid))) {
            by.into_iter().chain(mob).for_each(|u| self.reach_player(u));
        }
        let kind = blow.kind;
        if self.player_is_saved(id, blow, heard) {
            return;
        }
        if heard {
            self.player_hurt_sound(id, kind, true);
        }
        // (Spectators keep what they have.)
        let keep = self.s.keep_inventory || self.players.get(&id).is_some_and(|p| p.gamemode == 3);
        self.drop_shoulder_parrots(id);
        self.wake_up(id);
        // The open screen closes: cursor and grid go back in first. (A Java player's stays, until
        // the body goes.)
        if self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock) {
            self.close_screen(id, true);
        }
        // Statistics (sim/stats.rs): what killed the player, the death, and the killer's kill.
        let credit = self.kill_credit(id);
        let killer_type = credit.and_then(|a| if self.players.contains_key(&a) { Some(items::entity_type("player")) } else { self.mobs.list.get(&a).map(|m| m.ty as i32) });
        // Scoreboard criteria (commands/scores.rs): deathCount, then the killer's kills.
        self.death_scores(id);
        self.death_stats(id, killer_type);
        if let Some(a) = credit.filter(|a| *a != id) {
            self.kill_stats(a, true);
            self.kill_scores(a, id);
        }
        self.adv_player_died(id, credit, blow);
        // `ServerPlayer.die`: the death message (sim/commands/deaths.rs), empty on the death
        // screen when the rule hides it.
        let shown = self.s.show_death_messages;
        let message = if shown { self.death_message(id) } else { crate::text::Text::empty() };
        let Some(p) = self.players.get_mut(&id) else { return };
        p.dead = true;
        p.flat = None;
        // (The keys count as they are now, and no longer change.)
        (p.stance.crouching, p.stance.sprinting) = (p.env.sneaking, p.sprinting);
        p.death_ticks = 0;
        p.health = 0.0;
        // (`updatingUsingItem`: what it ate or held up falls out of its hands.)
        let lets_go = p.using.take().is_some() && !keep && p.snap.edition == Edition::Java;
        p.fall_distance = 0.0;
        (p.env.fire, p.env.burns, p.env.frozen) = (0, false, 0);
        p.health_dirty = true;
        let at = p.died_here();
        p.send(Event::YouDied { message: Arc::new(message.clone()), at });
        self.forgiven_in_death(id);
        self.player_loot(id, blow);
        let (pos, drops, xp) = self.part_with_belongings(id, keep, blow.attacker);
        if shown {
            self.plugin_announce_death(id, message.clone());
        }
        for s in drops {
            self.throw_from(id, s, true);
        }
        if lets_go {
            self.broadcast(Event::Using { id, hand: None });
        }
        if killer_type == Some(mob::types_gen::id::WITHER as i32) {
            self.wither_rose(pos);
        }
        // `LivingEntity.die`: the death is heard (a sculk catalyst nearby takes the experience).
        self.entity_died(id, pos, xp, true);
        let ev = Arc::new(Event::Died { id });
        self.players.overhear(&ev);
        for o in self.players.values() {
            let _ = o.tx.send(ev.clone());
        }
        self.plugin_death(id, &message.to_plain());
        self.combat_recheck(id);
        self.env_sync(id);
    }

    /// `ServerPlayer.tellNeutralMobsThatIDied`: with forgive_dead_players, the neutral mobs around are no
    /// longer angry at the player who died.
    fn forgiven_in_death(&mut self, id: i32) {
        if !self.rules.bool("forgive_dead_players") {
            return;
        }
        let Some((uuid, at)) = self.players.get(&id).map(|p| (p.snap.uuid, [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z].map(f64::floor))) else { return };
        let area = Aabb { min: [at[0] - 32.0, at[1] - 10.0, at[2] - 32.0], max: [at[0] + 33.0, at[1] + 11.0, at[2] + 33.0] };
        let angry: Vec<i32> = self.mobs.list.near_that(&area, None, |m| m.angry_at == Some(uuid)).into_iter().map(|m| m.id).collect();
        for m in angry {
            if let Some(m) = self.mobs.list.get_mut(&m) {
                mob::kinds::tame::stop_being_angry(m);
            }
        }
    }

    /// What a new body knows nothing of (`PlayerList.respawn` makes a new player), after death
    /// and after the credits.
    fn starts_over(&mut self, id: i32) {
        self.item_cooldowns.retain(|(who, _), _| *who != id);
        let Some(p) = self.players.get_mut(&id) else { return };
        (p.last_damage, p.hurt_by, p.hurt_by_player, p.hurt_mob) = (None, None, None, None);
        // Breath, burning and freezing start over. (A Java client that still crouches says so again;
        // for a Bedrock client it stays as it was.)
        p.env = super::player::Env { sneaking: p.env.sneaking && p.snap.edition == Edition::Bedrock, air_sent: p.env.air_sent, ..Default::default() };
        (p.dig, p.late_dig, p.dug) = (None, None, Default::default());
        (p.melee.server_vel, p.melee.owed) = ([0.0; 3], combat::Owed::Nothing);
        (p.fall_distance, p.invulnerable, p.hurt_time) = (0.0, 0, 0);
    }

    /// The rest of it that is so at once: how old it is, whose turn is when, how it stands and
    /// what it wears.
    fn has_a_new_body(&mut self, id: i32) {
        // Those around the old body stay for whoever comes back: its chunks were let go of at once.
        self.mobs.watched_from.remove(&id);
        self.arrivals = self.arrivals.wrapping_add(1);
        let place = Some((self.next_id.wrapping_sub(1), self.arrivals));
        let Some(p) = self.players.get_mut(&id) else { return };
        (p.age, p.level_up_age) = (0, 0);
        (p.place, p.listed) = (super::player::Place { online: place, level: place }, Default::default());
        // It stands, however low the old one had to crouch.
        (p.stance, p.stance_shown) = Default::default();
        // (A Java client whose new body runs on says so again.)
        p.sprinting &= p.snap.edition == Edition::Bedrock;
        p.worn = std::array::from_fn(|_| ItemStack::EMPTY);
        p.emit = Default::default();
        (p.attack_ticker, p.last_held) = (0, 0);
    }

    fn respawn(&mut self, id: i32) {
        // Leaving the end credits (portal.rs).
        if self.players.get(&id).is_some_and(|p| p.portal.won_game) {
            self.credits_respawn(id);
            return;
        }
        let Some(from) = self.players.get(&id).filter(|p| p.dead).map(|p| p.snap.dim) else { return };
        self.body_off_its_seat(id);
        // A spawn point, if it still works (an anchor loses a charge), else the world spawn
        // (portal.rs).
        let (to, [sx, sy, sz], spawn_yaw, spawn_pitch) = self.respawn_target(id, true, true);
        // Back before the body was gone: its effects end now (`Player.remove`), and what it had on
        // the cursor falls.
        self.screens_go(id);
        self.player_effects_end(id);
        self.take_effects(id);
        self.adv_levitates(id, false);
        let keep = self.s.keep_inventory;
        self.item_cooldowns.retain(|(who, _), _| *who != id);
        let Some(p) = self.players.get_mut(&id) else { return };
        p.dead = false;
        p.lands_in_a_new_body(self.s.gamemode);
        p.death_ticks = 0;
        self.has_a_new_body(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        // (`restoreFrom`: the score goes with the inventory.)
        if !keep && p.gamemode != 3 {
            p.score = 0;
            // (A Java client's new body has its first slot in the hand.)
            if p.snap.edition == Edition::Java {
                p.inv.selected = 0;
            }
        }
        self.starts_over(id);
        self.takes_over_belongings(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        p.effects_dirty = true;
        super::attribute::forget_modifiers(&mut p.extra);
        p.refresh_attrs();
        // The client's new body has the usual attributes: whatever else holds is told again.
        p.attrs_sent = p.attrs.iter().filter(|a| a.is_default()).cloned().collect();
        p.attrs_changed = true;
        p.show_attrs();
        // (The new body grows at the end of its first turn.)
        p.scale_now = 1.0;
        p.health = p.max_health();
        p.absorption = 0.0;
        p.food = 20;
        p.saturation = 5.0;
        p.exhaustion = 0.0;
        p.food_timer = 0;
        p.spawn_protection = 60;
        p.health_dirty = true;
        p.xp_dirty = true;
        p.inv.begin();
        p.snap.equipment = Arc::new(p.equipment());
        // Others see the new body whole (not with the health it died with).
        p.snap.look = Default::default();
        p.snap.look = Arc::new(p.look());
        let pos = Pos { x: sx, y: sy, z: sz, yaw: spawn_yaw, pitch: spawn_pitch, on_ground: true };
        if from != to {
            // The spawn point is in another dimension.
            self.change_dimension(id, to, pos, true);
            self.enter(from);
            self.respawn_anchor_sound(id);
            self.plugin_respawn(id);
            return;
        }
        self.back_in_the_same_level(id, pos, Crossing::Rebirth);
        self.respawn_anchor_sound(id);
        self.plugin_respawn(id);
    }

    /// The end of `PlayerList.respawn` for somebody whose spawn point is in the level they were in.
    fn back_in_the_same_level(&mut self, id: i32, pos: Pos, why: Crossing) {
        let Some(p) = self.players.get_mut(&id) else { return };
        p.snap.pos = pos;
        p.melee.grounded = false;
        p.new_body();
        self.plugins.skins.has_new_body(id);
        p.send(Event::YouRespawned { pos: p.snap.pos, own: Box::new(p.spawn_info()), why });
        // The new body's data for the player itself, as vanilla's new player sends it.
        p.send(Event::Look { id, look: p.snap.look.clone() });
        self.border_sync(id);
        // (`PlayerList.sendLevelInfo` tells of the rain again.)
        if let Some(p) = self.players.get(&id).filter(|p| p.snap.edition == Edition::Java)
            && let Some((rain, thunder)) = self.weather_for(p)
        {
            p.send(Event::Weather(super::time::WeatherUpdate { started: Some(true), rain: Some(rain), thunder: Some(thunder) }));
        }
        self.tick_rate_sync(id);
        // A new body, also for those who still have the old one (`PlayerList.respawn`).
        self.take_body(id);
        self.track_players();
        self.send_post_effects(id);
    }

    // ---------- entities ----------

    fn spawn_entity(&mut self, pos: [f64; 3], vel: [f64; 3], body: Body) -> i32 {
        // Items and orbs lie any way round (their constructors).
        let yaw = if matches!(body, Body::Item { .. } | Body::Xp { .. }) { fastrand::f32() * 360.0 } else { 0.0 };
        let mut e = Entity::new(body);
        (e.pos, e.vel, e.rot) = (pos, vel, [yaw, 0.0]);
        self.add_entity(e)
    }

    /// `ServerLevel.addFreshEntity`: a new item, orb, falling block or lit TNT comes into the
    /// world.
    fn add_entity(&mut self, mut e: Entity) -> i32 {
        e.track_from_here();
        let id = self.alloc_id();
        self.entities.insert(id, e);
        // Plugins see it in the world before anyone is shown it, and may take it out again.
        if self.plugins.wants(crate::plugin::Ev::EntitySpawn) {
            if self.asks_of_new_later() && let Some(e) = self.entities.get_mut(&id).filter(|e| matches!(e.body, Body::Item { .. } | Body::Xp { .. })) {
                e.unheard = true;
                self.mobs.unheard.push(id);
                return id;
            }
            if !self.plugin_entity_spawn(id) {
                self.entities.remove(&id);
                return id;
            }
        }
        self.show_entity(id);
        id
    }

    /// Show a new item, orb, falling block or TNT to the players who see it now, rather than
    /// at the end of the tick (`track_entities`).
    pub(super) fn show_entity(&mut self, id: i32) {
        let Some(e) = self.entities.get(&id).filter(|e| !e.unheard) else { return };
        let mut told = None;
        for w in self.watchers() {
            if w.sees(e.tracking(), e.pos) && !(e.is_gift() && !w.java) && e.seen_by().is_none_or(|by| by.contains(&w.uuid)) {
                let seen = self.mobs.seen_entities.entry(w.id).or_default();
                // (Mostly the newest of all.)
                let at = if seen.last().is_none_or(|l| *l < id) { seen.len() } else { seen.partition_point(|s| *s < id) };
                if seen.get(at) == Some(&id) {
                    continue;
                }
                seen.insert(at, id);
                if let Some(p) = self.players.get(&w.id) {
                    p.send_shared(told.get_or_insert_with(|| Arc::new(Event::EntitySpawned(e.snapshot(id)))).clone());
                }
            }
        }
    }

    /// Show and hide items, orbs, falling blocks and lit TNT as they and the players move, by
    /// the rule mobs follow (`track_mobs`), each with its type's tracking range: a player is
    /// sent only what is near enough, as vanilla does. Their movement, changes and removal go
    /// out to everyone, and each connection passes on only what it was shown.
    fn track_entities(&mut self) {
        self.tell_stacks();
        if self.entities.is_empty() && self.mobs.seen_entities.values().all(|s| s.is_empty()) {
            return;
        }
        let watchers = self.watchers();
        let mut all = std::mem::take(&mut self.mobs.seen_entities);
        all.retain(|id, _| watchers.iter().any(|w| w.id == *id));
        let on = self.shown_on_bedrock(&watchers);
        if watchers.is_empty() {
            self.mobs.seen_entities = all;
            return;
        }
        // In id order, the order they were made. What is told of one to many is made once.
        let mut here: Vec<mobs::Mark> = self.entities.rest.asleep().copied().collect();
        let mut private: Vec<(i32, Arc<[Uuid]>)> = self.entities.rest.private().map(|(id, by)| (id, by.clone())).collect();
        let mut gifts = Vec::new();
        for (id, e) in self.entities.busy().filter(|(_, e)| !e.unheard) {
            here.push(mobs::Mark::new(id, e.pos, e.tracking()));
            private.extend(e.seen_by().map(|by| (id, by.clone())));
            if e.is_gift() {
                gifts.push(id);
            }
        }
        here.sort_by_key(|m| m.id);
        private.sort_by_key(|p| p.0);
        gifts.extend(on.iter().flat_map(|on| here.iter().filter(|m| !on.contains(m.chunk)).map(|m| m.id)));
        gifts.sort_unstable();
        gifts.dedup();
        let mut look = mobs::Look::default();
        let mut told: FxHashMap<i32, Arc<Event>> = FxHashMap::default();
        for w in &watchers {
            let seen = all.entry(w.id).or_default();
            let Some((shown, mut hidden)) = look.at(&here, &private, w, seen, if w.java { &[] } else { &gifts }) else { continue };
            // (Of those that are gone everyone was told, `EntitiesRemoved`.)
            hidden.retain(|id| self.entities.get(id).is_some_and(|e| !e.unheard));
            let Some(p) = self.players.get(&w.id) else { continue };
            for id in shown {
                let Some(e) = self.entities.as_now(id) else { continue };
                p.send_shared(told.entry(id).or_insert_with(|| Arc::new(Event::EntitySpawned(e.snapshot(id)))).clone());
                for ev in self.stack_events(id) {
                    p.send(ev);
                }
            }
            if !hidden.is_empty() {
                p.send(Event::EntitiesRemoved(hidden));
            }
        }
        self.mobs.seen_entities = all;
    }

    /// Vanilla `Block.popResource`: an item at a random spot in the block, hopping up.
    fn pop_resource(&mut self, x: i32, y: i32, z: i32, stack: ItemStack) {
        // Vanilla `Block.popResource`: nothing with the game rule `block_drops` off.
        if stack.is_empty() || !self.rules.bool("block_drops") {
            return;
        }
        let pos = [x as f64 + 0.5 + rand_range(-0.25, 0.25), y as f64 + 0.5 + rand_range(-0.25, 0.25) - ITEM_SIZE / 2.0, z as f64 + 0.5 + rand_range(-0.25, 0.25)];
        let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
        self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 10 });
    }

    /// A player throws a stack (Q, dragging out of the inventory, or scattering on death).
    fn throw_from(&mut self, id: i32, stack: ItemStack, scatter: bool) {
        // Plugins may make a player keep what they drop (not what a death scatters).
        if let Some(stack) = self.plugin_drop_item(id, stack, scatter) {
            self.throw_item(id, stack, scatter);
        }
    }

    /// A stack the player has no room for (`LivingEntity.drop`, not `thrownFromHand`): the arm
    /// swings here too. `own`: their client did not foresee it (`Prediction.SERVER_ONLY`).
    pub(super) fn lets_go(&mut self, id: i32, stack: ItemStack, own: bool) {
        if !stack.is_empty() && self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Java) {
            self.arm_swing(id, false, Default::default(), own);
        }
        self.throw_from(id, stack, false);
    }

    /// A stack thrown by hand (`ServerPlayer.drop` with `thrownFromHand`): it counts in the
    /// statistics, and the item knows who threw it.
    pub(super) fn toss(&mut self, id: i32, stack: ItemStack) {
        self.drop_stats(id, &stack);
        let Some(stack) = self.plugin_drop_item(id, stack, false) else { return };
        let Some((uuid, java)) = self.players.get(&id).map(|p| (p.snap.uuid, p.snap.edition == Edition::Java)) else { return };
        if java {
            self.arm_swing(id, false, Default::default(), false);
        }
        if let Some(e) = self.throw_item(id, stack, false).and_then(|i| self.entities.get_mut(&i)) {
            e.more_mut().thrower = Some(uuid);
        }
    }

    /// What of a gift (`/give`, an advancement's reward) does not fit in the inventory: it
    /// drops at the player's feet, theirs alone, to be picked up at once.
    pub(super) fn drop_gift(&mut self, id: i32, stack: ItemStack) {
        let Some(uuid) = self.players.get(&id).map(|p| p.snap.uuid) else { return };
        if let Some(e) = self.throw_item(id, stack, false).and_then(|i| self.entities.get_mut(&i)) {
            if let Body::Item { pickup_delay, .. } = &mut e.body {
                *pickup_delay = 0;
            }
            e.more_mut().owner = Some(uuid);
        }
    }

    /// `ItemEntity.makeFakeItem`: `/give` lets an item that nobody can pick up jump out of
    /// the player for a moment. Mojang's Bedrock server shows nothing (`Entity::is_gift`).
    pub(super) fn show_gift(&mut self, id: i32, stack: ItemStack) {
        let Some((pos, vel)) = self.leaves_hand(id, false) else { return };
        let mut e = Entity::new(Body::Item { stack, pickup_delay: NEVER_PICKED_UP });
        (e.pos, e.vel, e.rot) = (pos, vel, [fastrand::f32() * 360.0, 0.0]);
        e.age = GIFT_AGE;
        self.add_entity(e);
    }

    /// Something given went into the inventory: heard at the player's feet on Java, at the
    /// head on Bedrock.
    pub(super) fn gift_sound(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let head = [pos[0], pos[1] + 1.62, pos[2]];
        let pitch = ((fastrand::f32() - fastrand::f32()) * 0.7 + 1.0) * 2.0;
        self.broadcast_near(pos, 16.0, Event::Sound { java: "entity.item.pickup", bedrock: "", pos, volume: 0.2, pitch });
        self.broadcast_near(pos, 16.0, Event::LevelSound { pos: head, name: "pop", extra: -1, state: 0, entity: "" });
    }

    /// `LivingEntity.createItemStackToDrop`: the item leaves the player the way they look,
    /// or any way (`scatter`). Its entity id.
    fn throw_item(&mut self, id: i32, stack: ItemStack, scatter: bool) -> Option<i32> {
        let (pos, vel) = self.leaves_hand(id, scatter)?;
        let item = self.spawn_entity(pos, vel, Body::Item { stack, pickup_delay: 40 });
        self.entities.contains_key(&item).then_some(item)
    }

    /// Where such an item starts, and how fast.
    fn leaves_hand(&self, id: i32, scatter: bool) -> Option<([f64; 3], [f64; 3])> {
        let p = self.players.get(&id)?;
        let pp = p.snap.pos;
        let pos = [pp.x, p.eye()[1] - 0.3_f32 as f64, pp.z];
        let vel = if scatter {
            let f = fastrand::f64() * 0.5;
            let a = fastrand::f64() * std::f64::consts::TAU;
            [-a.sin() * f, 0.2, a.cos() * f]
        } else {
            let (pitch, yaw) = ((pp.pitch as f64).to_radians(), (pp.yaw as f64).to_radians());
            let a = fastrand::f64() * std::f64::consts::TAU;
            let r = 0.02 * fastrand::f64();
            [-yaw.sin() * pitch.cos() * 0.3 + a.cos() * r, -pitch.sin() * 0.3 + 0.1 + (fastrand::f64() - fastrand::f64()) * 0.1, yaw.cos() * pitch.cos() * 0.3 + a.sin() * r]
        };
        Some((pos, vel))
    }

    /// Experience orbs worth `amount` in total (vanilla `ExperienceOrb.award`).
    fn award_xp(&mut self, pos: [f64; 3], amount: i32) {
        self.award_xp_towards(pos, [0.0; 3], amount);
    }

    /// (Tests may tick dropped items and the like apart from the mobs.)
    #[cfg(test)]
    fn tick_entities(&mut self) {
        self.entities_have_their_turns(turns::Who::Lights);
        if !self.turns_due {
            self.pickups(None);
        }
    }

    /// Those who pick up what lies around them, of all players here (but those of whom it is known that there is nothing)
    /// or of one. Who joined first has their turn first.
    pub(super) fn takers(&self, only: Option<i32>) -> Vec<i32> {
        let picks = |p: &Player| p.alive() && p.picks_up();
        match only {
            Some(id) => self.players.get_here(&id).filter(|p| picks(p)).map(|p| p.snap.id).into_iter().collect(),
            None => {
                let mut ids: Vec<i32> = self.players.iter().filter(|(id, p)| !self.has_ended(**id) && picks(p)).map(|(id, _)| *id).collect();
                ids.sort_unstable();
                ids
            }
        }
    }

    /// What lies around players goes to them (all, or only one).
    fn pickups(&mut self, only: Option<i32>) {
        // (player, item) pairs a plugin said no to this tick.
        let denied = self.plugin_pickups(only);
        let mut taken = Taken::default();
        for id in self.takers(only) {
            for eid in self.lies_around(id) {
                if denied.contains(&(id, eid)) {
                    continue;
                }
                self.takes(id, eid, &mut taken);
                // Somebody may notice: one thing is over with all of it before the next is taken.
                if only.is_some() {
                    self.is_taken(&mut taken, only);
                }
            }
        }
        self.is_taken(&mut taken, None);
    }

    /// What a player who picks things up touches (`Player.aiStep`): the items one after the other,
    /// then one of the orbs, whichever.
    fn lies_around(&self, id: i32) -> Vec<i32> {
        let Some(p) = self.players.get(&id) else { return Vec::new() };
        let body = p.bb();
        // (A rider reaches around the mount too.)
        let mount = p.vehicle.and_then(|v| match self.mobs.list.get(&v) {
            Some(m) => (!m.removed).then(|| m.bb()),
            None => self.entities.get(&v).map(|e| Aabb::at(e.pos, e.size(), e.size())),
        });
        let reach = match mount {
            Some(m) => {
                let (a, b): ([f64; 3], [f64; 3]) = (std::array::from_fn(|i| body.min[i].min(m.min[i])), std::array::from_fn(|i| body.max[i].max(m.max[i])));
                Aabb { min: a, max: b }.inflate(1.0, 0.0, 1.0)
            }
            None => body.inflate(1.0, 0.5, 1.0),
        };
        let near = self.entities.near(&reach).into_iter().filter(|e| !e.unheard).map(|e| (matches!(e.body, Body::Xp { .. }), e.listed.id));
        let (orbs, near): (Vec<_>, Vec<_>) = near.partition(|e| e.0);
        let mut near: Vec<i32> = near.into_iter().map(|e| e.1).collect();
        if p.xp_delay == 0 && !orbs.is_empty() {
            near.push(orbs[fastrand::usize(0..orbs.len())].1);
        }
        near
    }

    /// `playerTouch` of an item or orb.
    fn takes(&mut self, id: i32, eid: i32, t: &mut Taken) {
        let (ask_xp, ask_mend) = (self.plugins.wants(crate::plugin::Ev::Experience), self.plugins.wants(crate::plugin::Ev::Mend));
        let (Some(p), Some(e)) = (self.players.get_mut(&id), self.entities.get_mut(&eid).filter(|_| !t.removed.contains(&eid))) else { return };
        let (owner, thrower) = e.more.as_ref().map_or((None, None), |m| (m.owner, m.thrower));
        match &mut e.body {
            Body::Item { stack, pickup_delay } => {
                if *pickup_delay != 0 || owner.is_some_and(|o| o != p.snap.uuid) {
                    return;
                }
                let rest = p.add_item(stack.clone());
                if !rest.is_empty() {
                    // (Nobody hears of a part being taken.)
                    if rest.count < stack.count {
                        *stack = rest;
                        t.events.push(Event::EntityChanged { now: e.changed(eid), was: None });
                    }
                    return;
                }
                t.items.push((id, stack.clone(), thrower));
                t.events.push(Event::TakeItem { collector: id, item: eid, count: stack.count, orb: None });
                t.removed.push(eid);
            }
            Body::Falling(_) | Body::Tnt(_) => {}
            Body::Xp { value, count } => {
                p.xp_delay = 2;
                let v = *value as i32;
                let left = if ask_mend { 0 } else { enchant_fx::mend(p, v) };
                if ask_mend {
                    t.mending.push((id, v));
                } else if left > 0 && ask_xp {
                    t.gained.push((id, left));
                } else if left > 0 {
                    p.give_xp(left);
                }
                t.events.push(Event::TakeItem { collector: id, item: eid, count: 1, orb: Some(e.pos) });
                *count -= 1;
                if *count == 0 {
                    t.removed.push(eid);
                }
            }
        }
    }

    /// Everybody hears of it. `by`: the one who took it, if somebody may notice in which order.
    fn is_taken(&mut self, t: &mut Taken, by: Option<i32>) {
        let t = std::mem::take(t);
        for ev in t.events {
            self.broadcast(ev);
        }
        if let Some(id) = by.filter(|_| !t.items.is_empty()) {
            // `ServerPlayer.take`: advancements hear of the inventory while the item, empty now, is
            // still there.
            for eid in &t.removed {
                if let Some(Body::Item { stack, .. }) = self.entities.get_mut(eid).map(|e| &mut e.body) {
                    *stack = ItemStack::EMPTY;
                }
            }
            self.tell_inventory(id);
        }
        for &id in &t.removed {
            self.remove_light(id);
        }
        if !t.removed.is_empty() {
            self.broadcast(Event::EntitiesRemoved(t.removed));
        }
        for (id, stack, _) in &t.items {
            self.award_item_stat(*id, super::stats::PICKED_UP, stack.id, stack.count as i32);
        }
        for (id, stack, thrower) in t.items {
            if let Some(thrower) = thrower {
                self.thrown_item_taken(id, thrower, &stack);
            }
        }
        if !t.gained.is_empty() {
            self.plugin_experience(t.gained);
        }
        if !t.mending.is_empty() {
            self.plugin_mend(t.mending);
        }
    }

    /// `LivingEntity.onItemPickup` and `ServerPlayer.onItemPickup`: a player or mob took an
    /// item somebody threw.
    fn thrown_item_taken(&mut self, taker: i32, thrower: Uuid, stack: &ItemStack) {
        use commands::triggers::kind;
        self.reach_player(thrower);
        let Some(thrower) = self.ent_by_uuid(thrower) else { return };
        if self.players.contains_key(&thrower) {
            self.adv_item_entity(thrower, kind::THROWN_ITEM_PICKED_UP_BY_ENTITY, stack, Some(taker));
        }
        if self.players.contains_key(&taker) {
            self.adv_item_entity(taker, kind::THROWN_ITEM_PICKED_UP_BY_PLAYER, stack, Some(thrower));
        }
    }

    // ---------- saving ----------

    /// Hand what the game itself keeps of the active level's blocks to its chunks.
    fn save_level(&mut self) {
        self.store_gateways();
        self.store_listeners();
        self.store_spawners();
        self.save_fight();
        self.store_machines();
    }

    /// Have what is kept beside the world saved with it.
    fn save_beside(&mut self) {
        self.with_plugins(|rt, _| rt.save());
        if let Some(l) = &self.log {
            l.save();
        }
    }

    fn save_all_blocking(&mut self) {
        self.save_all_with(|s| s.save_mobs(false));
    }

    /// `mobs` saves the entities of each level.
    fn save_all_with(&mut self, mut mobs: impl FnMut(&mut Sim)) {
        self.save_beside();
        self.adv_save_all();
        self.stats_save_all();
        self.save_maps();
        self.rules.save();
        self.sequences.save(&self.world.dir);
        self.save_time();
        self.save_stashes(true);
        self.each_level(|s| {
            mobs(s);
            s.save_level();
        });
        self.write_aways(true);
        for p in self.players.all() {
            self.save_player(p, true);
        }
    }
}

fn is_water(state: u16) -> bool {
    state == ids::WATER || registry().block_of(state).name == "water" || registry().prop(state, "waterlogged") == Some("true")
}

/// A screen's container slots, gathered from its sources in slot order (padded so every
/// container slot exists even if a source went missing).
fn gather(containers: &Containers, mobs: &std::collections::BTreeMap<i32, Box<mob::Mob>>, ender: &[ItemStack], guest: &[ItemStack], menu: &Menu) -> Vec<ItemStack> {
    if menu.sources.is_empty() {
        return Vec::new();
    }
    let mut v = Vec::with_capacity(menu.kind.own_count());
    for s in &menu.sources {
        match s {
            Store::Block(pos) => match containers.get(pos) {
                Some(c) => v.extend_from_slice(&c.items),
                None => v.resize(v.len() + menu.kind.block_size().unwrap_or(27), ItemStack::EMPTY),
            },
            Store::Ender => v.extend_from_slice(ender),
            Store::Player { .. } | Store::Stash(_) => v.extend_from_slice(guest),
            Store::Entity(id) => match mobs.get(id).and_then(|m| mob::vehicle::chest(m)) {
                Some(c) => v.extend_from_slice(&c.items),
                None => v.resize(v.len() + menu.kind.block_size().unwrap_or(27), ItemStack::EMPTY),
            },
            Store::Mount(id) => v.extend(mobs.get(id).map(|m| mob::gear::items(m)).unwrap_or_default()),
        }
    }
    v.resize(v.len().max(menu.kind.own_count()), ItemStack::EMPTY);
    v
}

/// A crafter screen's view of its block: the switched-off slots (for the slot rules) and the
/// result preview of the grid (vanilla `CrafterMenu.refreshRecipeResult`).
fn crafter_view(containers: &Containers, menu: &mut Menu, cont: &[ItemStack]) {
    if menu.kind != MenuKind::Crafter {
        return;
    }
    if let Some(Store::Block(pos)) = menu.sources.first() {
        if let Some(m @ super::machine::Machine::Crafter(_)) = containers.get(pos).and_then(|c| c.machine.as_ref()) {
            menu.work.crafter = m.data();
        }
    }
    if cont.len() >= 9 {
        menu.own[0] = recipe::recipes().craft(&cont[..9], 3).map(|(_, s)| s).unwrap_or_default();
    }
}

/// The numbers of a screen (vanilla `DataSlot`s), and how many of them it has.
fn screen_data(containers: &Containers, menu: &Menu) -> Option<([i32; 10], usize)> {
    if menu.kind.has_data() {
        let Some(Store::Block(pos)) = menu.sources.first() else { return None };
        let m = containers.machine_now(pos)?;
        Some((m.data(), if menu.kind == MenuKind::Crafter { 10 } else { 4 }))
    } else if menu.kind == MenuKind::Playlist {
        // The jukebox under the chest says which slot its disc came from.
        let Some(&Store::Block([x, y, z])) = menu.sources.first() else { return None };
        Some((jukebox::playlist_data(containers, [x, y - 1, z]), 1))
    } else {
        menu.work_data()
    }
}

/// The current version of each of a player's screen sources.
fn source_versions(containers: &Containers, mobs: &std::collections::BTreeMap<i32, Box<mob::Mob>>, p: &Player) -> Vec<u32> {
    p.menu
        .sources
        .iter()
        .map(|s| match s {
            Store::Block(pos) => containers.get(pos).map_or(0, |c| c.version),
            Store::Ender => p.ender_version,
            Store::Player { .. } | Store::Stash(_) => 0,
            Store::Entity(id) => mobs.get(id).and_then(|m| mob::vehicle::chest(m)).map_or(0, |c| c.version),
            Store::Mount(id) => mobs.get(id).map_or(0, |m| mob::gear::version(m)),
        })
        .collect()
}

/// Vanilla `ChestBlock.isBlockedChestByBlock`: a solid block on top keeps the lid shut.
fn conductor_above(world: &World, x: i32, y: i32, z: i32) -> bool {
    registry().info(world.get_block(x, y + 1, z)).has(flag::CONDUCTOR)
}

/// Vanilla `LockCode.canUnlock`: no lock, or the held item matches the lock's predicate
/// (item ids and an exact custom name).
fn lock_opens(lock: Option<&crate::nbt::Tag>, held: &ItemStack) -> bool {
    use crate::nbt::Tag;
    let Some(Tag::Compound(l)) = lock else { return true };
    if held.is_empty() {
        return false;
    }
    if let Some(items) = l.get("items") {
        let name = format!("minecraft:{}", held.info().name);
        let ok = match items {
            Tag::String(s) => *s == name || s.strip_prefix('#').is_some_and(|t| items::tags().item(t).is_some_and(|b| b.contains(held.id))),
            Tag::List(_, v) => v.iter().any(|t| matches!(t, Tag::String(s) if *s == name)),
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    if let Some(Tag::Compound(c)) = l.get("components") {
        for (k, v) in &c.0 {
            if held.component(k.strip_prefix("minecraft:").unwrap_or(k)) != Some(v) {
                return false;
            }
        }
    }
    true
}

/// Open and close sounds of a block with a lid.
struct LidSounds {
    open: &'static str,
    close: &'static str,
    bedrock_open: &'static str,
    bedrock_close: &'static str,
    /// Sends `blockEvent` 1 with the viewer count (chests, ender chests, shulker boxes).
    block_event: bool,
    /// Double chest rules (one half sounds).
    chest: bool,
}

/// Who makes a sound (`SoundSource`): a player.
const PLAYERS: u8 = 7;

/// How far up a lid is for Bedrock, for the sounds it makes (measured on BDS 1.26.71 with
/// tools/bedrock_diff script `lids`).
pub(super) struct HeardLid {
    /// From 0 to 1. Added up in small numbers as Mojang's server does: whether it reaches the
    /// middle depends on it.
    up: f32,
    open: bool,
    /// Ticks until it follows `open`; meanwhile it goes on as it went.
    turns: u8,
    /// Where it is heard: the middle of the block, or between the halves of a double chest.
    at: [f64; 3],
    open_sound: &'static str,
    close_sound: &'static str,
}

impl HeardLid {
    fn new(open_sound: &'static str, close_sound: &'static str) -> HeardLid {
        HeardLid { up: 0.0, open: false, turns: 0, at: [0.0; 3], open_sound, close_sound }
    }

    /// One tick, and what is heard of it.
    fn step(&mut self, by: f32) -> Option<&'static str> {
        let up = self.open != (self.turns > 0);
        self.turns = self.turns.saturating_sub(1);
        let was = self.up;
        self.up = if up { (was + by).min(1.0) } else { (was - by).max(0.0) };
        if was == 0.0 && self.up > 0.0 {
            Some(self.open_sound)
        } else {
            (was >= 0.5 && self.up < 0.5).then_some(self.close_sound)
        }
    }
}

fn lid_sounds(name: &str) -> Option<LidSounds> {
    if name.contains(':') {
        return None; // a plugin's block: its plugin makes the sounds
    }
    let s = |open, close, bedrock_open, bedrock_close, block_event, chest| Some(LidSounds { open, close, bedrock_open, bedrock_close, block_event, chest });
    match name {
        "chest" | "trapped_chest" => s("block.chest.open", "block.chest.close", "chest.open", "chest.closed", true, true),
        n if n.ends_with("weathered_copper_chest") => s("block.copper_chest_weathered.open", "block.copper_chest_weathered.close", "chest.open", "chest.closed", true, true),
        n if n.ends_with("oxidized_copper_chest") => s("block.copper_chest_oxidized.open", "block.copper_chest_oxidized.close", "chest.open", "chest.closed", true, true),
        n if n.ends_with("copper_chest") => s("block.copper_chest.open", "block.copper_chest.close", "chest.open", "chest.closed", true, true),
        "ender_chest" => s("block.ender_chest.open", "block.ender_chest.close", "enderchest.open", "enderchest.closed", true, false),
        n if n.ends_with("shulker_box") => s("block.shulker_box.open", "block.shulker_box.close", "shulkerbox.open", "shulkerbox.closed", true, false),
        "barrel" => s("block.barrel.open", "block.barrel.close", "block.barrel.open", "block.barrel.close", false, false),
        _ => None,
    }
}

fn pos_f([x, y, z]: [i32; 3]) -> [f64; 3] {
    [x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5]
}

/// `Player.canInteractWithBlock(pos, buffer)`: from the eyes to the block's cube, within
/// the player's block reach plus the server's buffer ([combat] block_reach_buffer).
fn in_reach(p: &Player, x: i32, y: i32, z: i32, buffer: f64) -> bool {
    y >= crate::world::min_y() && p.reaches_block([x, y, z], buffer)
}

/// Vanilla `BlockBehaviour.getDestroyProgress`: the fraction of a block mined per tick.
fn destroy_progress(world: &World, p: &Player, state: u16) -> f32 {
    progress_of(world, p, state, Pace::Now)
}

/// The same for one who stands on dry land.
fn destroy_progress_at_best(world: &World, p: &Player, state: u16) -> f32 {
    progress_of(world, p, state, Pace::AtBest)
}

/// A Bedrock player's dig beside what their own game believes of it: less, if the block is through sooner. That game counts by
/// the item itself, by its enchantments and by effects. It knows neither of another `tool` that a data pack gave the item nor
/// of attributes, and would go on digging for long after the block is through, or have it gone too soon.
fn beside_their_game(world: &World, p: &Player, state: u16, per_tick: f32) -> std::cmp::Ordering {
    if p.snap.edition != Edition::Bedrock {
        return std::cmp::Ordering::Equal;
    }
    // (For ever is the longest.)
    let long = |per_tick| dig_ticks(per_tick).wrapping_sub(1);
    long(per_tick).cmp(&long(progress_of(world, p, state, Pace::AsBedrockCounts)))
}

/// Whose count of a dig it is.
#[derive(Clone, Copy, PartialEq)]
enum Pace {
    Now,
    AtBest,
    AsBedrockCounts,
}

/// How long a dig at this pace takes; 0 is for ever.
fn dig_ticks(per_tick: f32) -> u16 {
    if per_tick > 0.0 { (1.0 / per_tick).ceil().min(60000.0) as u16 } else { 0 }
}

fn progress_of(world: &World, p: &Player, state: u16, pace: Pace) -> f32 {
    let (best, told) = (pace == Pace::AtBest, pace != Pace::AsBedrockCounts);
    let reg = registry();
    let info = reg.info(state);
    // (A Bedrock game counts by its own numbers: by Java's its block would break too late.)
    let own = if p.snap.edition == Edition::Bedrock { crate::bedrock::blocks::hardness(state) } else { None };
    let hardness = own.unwrap_or(info.hardness);
    if hardness < 0.0 {
        return 0.0;
    }
    // (What has no hardness breaks at once, infinitely fast; but not for somebody whose speed is
    // nothing: 0 / 0 is never enough.)
    let block = reg.block_index(state);
    let tool = p.inv.held();
    let t = if told { tool.tool() } else { tool.usual_tool() };
    // Vanilla Player.getDestroySpeed.
    use super::{attribute, effect};
    let mut speed = t.as_ref().map_or(1.0, |t| t.speed(block));
    if speed > 1.0 {
        let own = tool.enchantment_level("efficiency") as f32;
        speed += if told { p.attr(attribute::MINING_EFFICIENCY) as f32 } else if own > 0.0 { own * own + 1.0 } else { 0.0 };
    }
    let dig_boost = p.effect_level(effect::HASTE).max(p.effect_level(effect::CONDUIT_POWER));
    if dig_boost > 0 {
        speed *= 1.0 + dig_boost as f32 * 0.2;
    }
    if let Some(f) = p.effect(effect::MINING_FATIGUE) {
        speed *= 0.3f64.powi(f.amplifier as i32 + 1) as f32;
    }
    if told {
        speed *= p.attr(mob::types_gen::attr::BLOCK_BREAK_SPEED) as f32;
    }
    let e = p.eye();
    let head = world.get_block(e[0].floor() as i32, e[1].floor() as i32, e[2].floor() as i32);
    if is_water(head) && !best {
        let aqua = p.inv.slots[inventory::HEAD].enchantment_level("aqua_affinity") > 0;
        speed *= if told { p.attr(attribute::SUBMERGED_MINING_SPEED) as f32 } else if aqua { 1.0 } else { 0.2 };
    }
    if !p.on_ground() && !best {
        speed /= 5.0;
    }
    let correct = !info.has(flag::REQUIRES_TOOL) || t.is_some_and(|t| t.correct_for_drops(block));
    speed / hardness / if correct { 30.0 } else { 100.0 }
}

impl Sim {
    /// `ItemStack.hurtAndBreak` for what `id` works with: worn, and told of at once, before
    /// anything else that the use does. Never in creative mode.
    fn tool_wears(&mut self, id: i32, slot: usize, amount: u16) {
        if let Some(p) = self.players.get_mut(&id).filter(|p| p.survival_like()) {
            damage_item(p, slot, amount);
            self.adv_worn(id);
        }
    }
}

/// Wear an item down (with Unbreaking's chance to skip), breaking it when worn out.
fn damage_item(p: &mut Player, slot: usize, amount: u16) {
    wear_item(p, slot, amount as i32);
}

/// The same for wear that may also be less than none, which mends (data packs' enchantments).
fn wear_item(p: &mut Player, slot: usize, amount: i32) {
    let n = enchant_fx::wear(&p.inv.slots[slot], amount, &mut fastrand::f32);
    if n > 0 && p.wear_asks {
        // Plugins have a say in it, later in this tick (sim/plugin_makes.rs).
        p.wear_asked.push((slot, p.inv.slots[slot].clone(), n));
    } else if n != 0 {
        wear_by(p, slot, n);
    }
}

/// Wear an item down by just that.
fn wear_by(p: &mut Player, slot: usize, n: i32) {
    let mut s = p.inv.slots[slot].clone();
    let d = (s.damage() as i32 + n).clamp(0, u16::MAX as i32) as u16;
    p.wear_later.push((slot, s.clone(), d));
    if d >= s.max_damage() {
        p.inv.set(slot, ItemStack::EMPTY);
        p.forget_worn(slot);
        let which = match slot {
            inventory::OFFHAND => 1,
            inventory::FEET => 2,
            inventory::LEGS => 3,
            inventory::CHEST => 4,
            inventory::HEAD => 5,
            _ => 0,
        };
        p.send(Event::ItemBroke { id: p.snap.id, slot: which });
        p.send(Event::break_sound(p.eye()));
        p.broke_later.push((which, s));
        p.worn[which as usize] = ItemStack::EMPTY;
        // `onEquippedItemBroken`: what it gave is gone at once, also for the blow that broke it.
        p.refresh_attrs();
    } else {
        s.set_damage(d);
        p.inv.set(slot, s);
    }
}

/// Experience that comes out of a broken ore, sculk or spawner (vanilla `DropExperienceBlock` ranges).
fn ore_xp(name: &str) -> i32 {
    let (lo, hi) = match name.strip_prefix("deepslate_").unwrap_or(name) {
        "coal_ore" => (0, 2),
        "diamond_ore" | "emerald_ore" => (3, 7),
        "lapis_ore" | "nether_quartz_ore" => (2, 5),
        "redstone_ore" => (1, 5),
        "nether_gold_ore" => (0, 1),
        "sculk" => (1, 1),
        "sculk_catalyst" | "sculk_shrieker" | "sculk_sensor" | "calibrated_sculk_sensor" => (5, 5),
        // `SpawnerBlock.spawnAfterBreak`.
        "spawner" => return 15 + fastrand::i32(0..15) + fastrand::i32(0..15),
        _ => return 0,
    };
    fastrand::i32(lo..=hi)
}
