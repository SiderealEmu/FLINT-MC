//! Which volume slider a sound belongs to on Java clients.

const RECORDS: i32 = 2;
const BLOCKS: i32 = 4;
const HOSTILE: i32 = 5;
const NEUTRAL: i32 = 6;
const PLAYERS: i32 = 7;
const AMBIENT: i32 = 8;

/// The `SoundSource` vanilla plays a world sound with, by the sound's name. Sounds of mobs
/// carry their own source (`Event::MobSound`); these are the ones of blocks, players, items
/// in use and projectiles.
pub(super) fn sound_source(name: &str) -> i32 {
    let Some((group, rest)) = name.split_once('.') else { return BLOCKS };
    let of = rest.split('.').next().unwrap_or("");
    match (group, of) {
        ("block", "trial_spawner") if rest.ends_with("about_to_spawn_item") => NEUTRAL,
        ("block", "note_block") => RECORDS,
        ("item", "goat_horn") => RECORDS,
        ("event", "mob_effect") => PLAYERS,
        ("entity", "tnt" | "copper_golem_become_statue" | "ghastling") => BLOCKS,
        ("entity", "turtle") if rest.contains(".egg_") => BLOCKS,
        ("entity", "firework_rocket") if rest.ends_with("shoot") => BLOCKS,
        ("entity", "firework_rocket") if rest.ends_with("launch") => AMBIENT,
        ("entity", "silverfish" | "zombie") => HOSTILE,
        ("entity", "arrow") if rest.ends_with("shoot") || rest.ends_with("hit_player") => PLAYERS,
        ("entity", "ice_ball") if rest.ends_with("break") => NEUTRAL,
        ("entity", "egg" | "ice_ball" | "splash_potion" | "player" | "generic" | "item") => PLAYERS,
        ("entity", "cow" | "goat") if rest.ends_with("milk") => PLAYERS,
        ("entity", _) => NEUTRAL,
        ("item", "bottle") if rest.ends_with("dragonbreath") => NEUTRAL,
        ("item", "book") if rest.ends_with("put") => BLOCKS,
        ("item", "axe" | "dye" | "shovel" | "shears" | "brush" | "crop" | "hoe" | "honeycomb" | "bone_meal" | "firecharge" | "ink_sac" | "glow_ink_sac") => BLOCKS,
        ("item", "bucket") if ["_fish", "_axolotl", "_tadpole"].iter().any(|m| rest.ends_with(m)) => NEUTRAL,
        ("item", "bucket") if rest.starts_with("bucket.empty") => BLOCKS,
        ("item", "bottle") => BLOCKS,
        ("item", "lead") => NEUTRAL,
        ("item", "crossbow" | "trident") if rest.contains(".hit") || rest.ends_with("return") => NEUTRAL,
        ("item", _) => PLAYERS,
        _ => BLOCKS,
    }
}
