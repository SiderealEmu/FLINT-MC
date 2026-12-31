//! Whether a plugin can really protect land: a stranger tries every item on every kind of block and
//! creature in a claim of the `claims` example, from inside and from next door, and nothing in it
//! may change. What the world does by itself is tried from next door as well.

use super::environment_tests::join;
use super::interact_tests::{drain, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::data::items::ITEMS;
use crate::plugin::{self as pl, Host, runtime_tests};
use std::collections::{BTreeMap, BTreeSet};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// The claim: 13 by 13 columns round (8, 8), and what is looked at of it.
const FROM: P = [2, -63, 2];
const TO: P = [14, -56, 14];
/// Where strangers click: in the middle, with a floor under it.
const SPOT: P = [8, -60, 8];

struct Trial {
    s: TestSim,
    owner: i32,
    stranger: i32,
    rx: [Rx; 2],
    /// How the land was once a trial had made it ready.
    base: Option<Land>,
}

/// A flat world in which somebody has a claim round (8, 8), and a stranger to it.
fn trial(name: &str) -> Option<Trial> {
    let mut s = sim(name);
    s.plugins.replace(Some(runtime_tests::load(name, &["claims"])?));
    // (Players have the numbers 1000 and 1001 in these tests.)
    s.next_id = 2000;
    s.rules.set("spawn_mobs", 0);
    s.rules.set("random_tick_speed", 0);
    let (owner, mut ro) = join(&mut s, [8.5, -60.0, 8.5]);
    let (stranger, rs) = join(&mut s, [8.5, -60.0, 5.5]);
    survival(&mut s, owner);
    survival(&mut s, stranger);
    s.with_plugins(|rt, h| rt.enable_all(h));
    s.handle(ToGame::Command { id: owner, line: "claim 6".into(), signed: None });
    let said = drain(&mut ro).iter().any(|e| matches!(&**e, Event::Message { text, .. } if text.to_plain().contains("your land now, 13 by 13")));
    assert!(said, "the owner has a claim");
    // The owner is out of the way.
    Host::teleport(&mut *s, owner, pl::Location { dimension: pl::Dimension::Overworld, x: 60.5, y: -60.0, z: 8.5, yaw: 0.0, pitch: 0.0 }).unwrap();
    Some(Trial { s, owner, stranger, rx: [ro, rs], base: None })
}

/// All that is in the claim: blocks, what they hold, and who and what else is there.
#[derive(PartialEq, Clone)]
struct Land {
    blocks: Vec<u16>,
    data: BTreeMap<P, String>,
    things: BTreeMap<i32, (String, String)>,
}

impl Trial {
    fn land(&mut self) -> Land {
        let mut blocks = Vec::new();
        let mut data = BTreeMap::new();
        for x in FROM[0]..=TO[0] {
            for z in FROM[2]..=TO[2] {
                for y in FROM[1]..=TO[1] {
                    let p = [x, y, z];
                    blocks.push(self.s.bs(p));
                    if let Some(d) = self.s.block_data(api(p)) {
                        data.insert(p, d);
                    }
                }
            }
        }
        let inside =
            |e: &pl::Entity| (FROM[0] as f64..(TO[0] + 1) as f64).contains(&e.location.x) && (FROM[2] as f64..(TO[2] + 1) as f64).contains(&e.location.z);
        // (Arrows that stick there and what is on its way do no harm.)
        let there = self.s.entities(pl::Dimension::Overworld);
        let shot = |e: &pl::Entity| self.s.mobs.list.get(&e.id).is_some_and(|m| mob::projectile::class(m.ty).is_some());
        let there: Vec<pl::Entity> = there.into_iter().filter(|e| e.kind != "minecraft:player" && inside(e) && !shot(e)).collect();
        let things = there.into_iter().map(|e| (e.id, (e.kind, self.s.entity_data(e.id).unwrap_or_default()))).collect();
        Land { blocks, data, things }
    }

    /// In words, what is not as it was.
    fn differs(&mut self, was: &Land) -> Option<String> {
        let now = self.land();
        if now == *was {
            return None;
        }
        let mut out = Vec::new();
        for (a, b) in was.blocks.iter().zip(&now.blocks).filter(|(a, b)| a != b) {
            out.push(format!("{} became {}", named(*a), named(*b)));
        }
        for (p, d) in &now.data {
            if was.data.get(p).is_some_and(|w| w != d) {
                out.push(format!("what {} holds", named(self.s.bs(*p))));
            }
        }
        for (id, (kind, d)) in &now.things {
            match was.things.get(id) {
                None => out.push(format!("{kind} is there")),
                Some((_, w)) if w != d => out.push(format!("{kind} is another: {}", first_difference(w, d))),
                _ => {}
            }
        }
        out.extend(was.things.iter().filter(|(id, _)| !now.things.contains_key(id)).map(|(_, (kind, _))| format!("{kind} is gone")));
        out.dedup();
        out.truncate(4);
        Some(out.join(", "))
    }

    /// Everything as at first.
    fn clear(&mut self) {
        let layers = ["bedrock", "dirt", "dirt", "grass_block"].map(|b| st(b, &[]));
        for x in FROM[0] - 4..=TO[0] + 4 {
            for z in FROM[2] - 4..=TO[2] + 4 {
                for y in FROM[1]..=TO[1] + 3 {
                    let st = layers.get((y + 64) as usize).copied().unwrap_or(0);
                    if self.s.bs([x, y, z]) != st || self.s.block_data(api([x, y, z])).is_some() {
                        self.s.set_block_flags([x, y, z], st, 2 | 16);
                    }
                }
            }
        }
        // (After the blocks: a hopper that goes spills what it holds, and some of that falls into the claim.)
        let gone: Vec<i32> = self.s.entities(pl::Dimension::Overworld).into_iter().filter(|e| e.kind != "minecraft:player").map(|e| e.id).collect();
        for id in gone {
            self.s.remove_entity(id);
        }
    }

    fn stand(&mut self, at: [f64; 3], look: [f64; 3]) {
        let d = [look[0] - at[0], look[1] - at[1] - 1.62, look[2] - at[2]];
        let (yaw, pitch) = ((d[2].atan2(d[0]).to_degrees() - 90.0) as f32, -d[1].atan2(d[0].hypot(d[2])).to_degrees() as f32);
        let id = self.stranger;
        let there = self.s.players[&id].snap.pos;
        if [there.x, there.y, there.z] != at || (there.yaw, there.pitch) != (yaw, pitch) {
            Host::teleport(&mut *self.s, id, pl::Location { dimension: pl::Dimension::Overworld, x: at[0], y: at[1], z: at[2], yaw, pitch }).unwrap();
        }
        let p = self.s.players.get_mut(&id).unwrap();
        (p.health, p.dead) = (20.0, false);
    }

    /// Their game says that they are here now.
    fn walks(&mut self, [x, y, z]: [f64; 3], on_ground: bool) {
        let id = self.stranger;
        let placed = self.s.players[&id].placed.load(std::sync::atomic::Ordering::Relaxed);
        self.s.handle(ToGame::Move { id, pos: Pos { x, y, z, yaw: 0.0, pitch: 0.0, on_ground }, placed, turns: false });
    }

    fn hold(&mut self, item: u16) {
        let p = self.s.players.get_mut(&self.stranger).unwrap();
        for slot in p.inv.slots.iter_mut() {
            *slot = ItemStack::EMPTY;
        }
        let slot = p.inv.selected;
        p.inv.set(slot, if item == 0 { ItemStack::EMPTY } else { ItemStack::new(item, 1) });
        // (What bows shoot.)
        p.inv.slots[9 + 5] = ItemStack::new(items::item_id("arrow").unwrap(), 16);
        p.food = 10;
        p.using = None;
    }

    /// A stranger clicks on a side of a block with an item, as a Java game does it: on the block,
    /// then into the air if nothing came of it.
    fn use_on(&mut self, p: P, face: u8, cursor: [f32; 3]) {
        let id = self.stranger;
        self.s.handle(ToGame::UseItemOn { id, hand: 0, x: p[0], y: p[1], z: p[2], face, cursor, sneaking: false, seq: 0 });
        self.s.handle(ToGame::UseItem { id, hand: 0, seq: 0 });
    }

    /// The stranger uses an item on a side of a block.
    fn uses(&mut self, item: &str, p: P, face: u8) {
        self.hold(items::item_id(item).unwrap());
        self.use_on(p, face, [0.5, 0.5, 0.5]);
    }

    /// The game goes on until nothing flies any more.
    fn lands(&mut self) {
        for _ in 0..60 {
            self.ticks(1);
            let thrown = |m: &mob::Mob| !matches!(mob::projectile::class(m.ty), None | Some(mob::projectile::Class::Arrow | mob::projectile::Class::Bobber));
            if !self.s.mobs.list.values().any(|m| thrown(m)) {
                break;
            }
        }
    }

    /// The game goes on for some ticks.
    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.s.run_tick();
        }
        for rx in &mut self.rx {
            drain(rx);
        }
    }
}

fn api(p: P) -> pl::BlockPos {
    pl::BlockPos { dimension: pl::Dimension::Overworld, x: p[0], y: p[1], z: p[2] }
}

fn named(st: u16) -> String {
    let r = registry();
    let props: Vec<String> = r.props(st).map(|(k, v)| format!("{k}={v}")).collect();
    if props.is_empty() { r.block_of(st).name.to_string() } else { format!("{}[{}]", r.block_of(st).name, props.join(",")) }
}

fn first_difference(a: &str, b: &str) -> String {
    let i = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    let near = |s: &str| s.chars().skip(i.saturating_sub(20)).take(60).collect::<String>();
    format!("`{}` for `{}`", near(b), near(a))
}

/// What came through, by what it did.
#[derive(Default)]
struct Through(BTreeMap<String, BTreeSet<String>>);

impl Through {
    fn note(&mut self, what: Option<String>, with: impl Into<String>) {
        if let Some(what) = what {
            self.0.entry(what).or_default().insert(with.into());
        }
    }
    fn none(self, test: &str) {
        for (what, with) in &self.0 {
            println!("THROUGH {test} {what}: {} with {:?}", with.len(), with.iter().take(12).collect::<Vec<_>>());
        }
        assert!(self.0.is_empty(), "{test}: {} ways through", self.0.len());
    }
}

/// All of it takes minutes: that is for whoever changes something here
/// (`FLINT_ALL_CLAIM_TRIALS=1`). Otherwise some of it has to do.
fn everything() -> bool {
    std::env::var_os("FLINT_ALL_CLAIM_TRIALS").is_some()
}

fn threads() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(1).build().unwrap()
}

/// Items that do something to blocks or creatures.
const TOOLS: [&str; 58] = [
    "air",
    "stick",
    "honeycomb",
    "iron_axe",
    "iron_shovel",
    "iron_hoe",
    "iron_pickaxe",
    "iron_sword",
    "mace",
    "trident",
    "shears",
    "flint_and_steel",
    "fire_charge",
    "bone_meal",
    "water_bucket",
    "lava_bucket",
    "bucket",
    "powder_snow_bucket",
    "milk_bucket",
    "glass_bottle",
    "honey_bottle",
    "potion",
    "brush",
    "red_dye",
    "ink_sac",
    "glow_ink_sac",
    "lead",
    "name_tag",
    "saddle",
    "wheat",
    "wheat_seeds",
    "carrot",
    "golden_carrot",
    "golden_apple",
    "apple",
    "bone",
    "cod",
    "beef",
    "chicken",
    "slime_ball",
    "torch",
    "redstone",
    "string",
    "candle",
    "book",
    "writable_book",
    "written_book",
    "music_disc_cat",
    "glowstone",
    "ender_eye",
    "emerald",
    "gold_ingot",
    "iron_ingot",
    "chest",
    "tnt",
    "diamond_horse_armor",
    "leather_chestplate",
    "firework_rocket",
];

#[test]
fn strangers_change_nothing_with_any_item() {
    let threads = threads();
    let _in = threads.enter();
    let Some(mut t) = trial("claim_items") else { return };
    let mut through = Through::default();
    for spot in ["grass_block", "water", "farmland", "cauldron"] {
        for (item, info) in ITEMS.iter().enumerate() {
            if !everything() && item % 11 != 0 && !TOOLS.contains(&info.name) {
                continue;
            }
            t.clear();
            // (Water lies in the ground.)
            let at = if spot == "water" { [SPOT[0], SPOT[1] - 1, SPOT[2]] } else { SPOT };
            t.s.command_setblock(at, spot);
            let was = t.land();
            t.hold(item as u16);
            t.stand([8.5, -60.0, 6.5], [8.5, at[1] as f64 + 0.9, 8.3]);
            t.use_on(at, 1, [0.5, 1.0, 0.3]);
            t.lands();
            through.note(t.differs(&was).map(|w| format!("{spot}: {w}")), info.name);
        }
    }
    through.none("items");
}

#[test]
fn strangers_change_no_kind_of_block() {
    let threads = threads();
    let _in = threads.enter();
    let Some(mut t) = trial("claim_blocks") else { return };
    let mut through = Through::default();
    let r = registry();
    for (n, b) in r.blocks.iter().take(r.vanilla_blocks).enumerate() {
        // (Spawners and vaults count by themselves, sensors hear what goes on.)
        if ["water", "lava", "fire", "soul_fire", "spawner", "vault", "sculk_sensor", "calibrated_sculk_sensor"].contains(&&*b.name)
            || b.name.ends_with("air")
            || !everything() && n % 13 != 0
        {
            continue;
        }
        let mut was = None;
        for (i, tool) in TOOLS.iter().enumerate() {
            let before = match was.take() {
                Some(w) => w,
                None => {
                    t.clear();
                    t.s.set_block_flags(SPOT, b.default, 2 | 16);
                    // (What cannot stay there without something under it goes at once.)
                    t.ticks(1);
                    t.land()
                }
            };
            if t.s.bs(SPOT) == 0 {
                break;
            }
            t.hold(items::item_id(tool).unwrap());
            t.stand([8.5, -60.0, 6.0], [8.5, -59.6, 8.2]);
            t.use_on(SPOT, 2, [0.5, 0.5, 0.0]);
            if i < 3 {
                let (id, [x, y, z]) = (t.stranger, SPOT);
                t.s.players.get_mut(&id).unwrap().gamemode = i as u8 % 2;
                for action in [Dig::Start, Dig::Finish] {
                    t.s.handle(ToGame::Dig { id, action, x, y, z, face: 2, seq: 0 });
                }
                t.s.players.get_mut(&id).unwrap().gamemode = 0;
            }
            t.ticks(1);
            match t.differs(&before) {
                None => was = Some(before),
                what => through.note(what, format!("{tool} on {}", b.name)),
            }
        }
    }
    through.none("blocks");
}

#[test]
fn strangers_do_nothing_to_any_creature() {
    let threads = threads();
    let _in = threads.enter();
    let Some(mut t) = trial("claim_creatures") else { return };
    let mut through = Through::default();
    for (n, kind) in (0..mob::types::get_count()).map(|ty| mob::types::get(ty).name).enumerate() {
        // (An interaction notes who hit it, which is all it is there for.)
        if ["player", "lightning_bolt", "fishing_bobber", "ender_dragon", "tnt", "interaction"].contains(&kind) {
            continue;
        }
        for (i, tool) in TOOLS.iter().enumerate() {
            if !everything() && i > 0 && (i + n) % 8 != 0 {
                continue;
            }
            t.clear();
            let at = pl::Location { dimension: pl::Dimension::Overworld, x: 8.5, y: -60.0, z: 8.5, yaw: 0.0, pitch: 0.0 };
            let Ok(target) = Host::spawn_entity(&mut *t.s, &format!("minecraft:{kind}"), at, Some("{NoAI:1b,NoGravity:1b,PersistenceRequired:1b}")) else {
                break;
            };
            t.hold(items::item_id(tool).unwrap());
            t.stand([8.5, -60.0, 6.5], [8.5, -59.5, 8.5]);
            let id = t.stranger;
            // As it is after a moment on its own, and what a moment more does to it by itself.
            t.ticks(1);
            let was = t.land();
            t.s.handle(ToGame::InteractEntity { id, target, hand: 0, at: [0.0, 0.5, 0.0] });
            t.s.handle(ToGame::UseItem { id, hand: 0, seq: 0 });
            if i < 9 {
                t.s.handle(ToGame::Attack { id, target });
            }
            let what = t.differs(&was);
            through.note(what, format!("{tool} on {kind}"));
        }
    }
    through.none("creatures");
}

/// What strangers throw and shoot into a claim from next door.
#[test]
fn nothing_thrown_from_next_door_does_any_harm() {
    let threads = threads();
    let _in = threads.enter();
    let Some(mut t) = trial("claim_throws") else { return };
    let mut through = Through::default();
    let thrown = [
        "snowball",
        "egg",
        "brown_egg",
        "blue_egg",
        "ender_pearl",
        "experience_bottle",
        "wind_charge",
        "splash_potion{potion:\"minecraft:strong_harming\"}",
        "splash_potion{potion:\"minecraft:water\"}",
        "lingering_potion{potion:\"minecraft:strong_harming\"}",
        "ender_eye",
        "trident",
        "bow",
        "fishing_rod",
    ];
    let spots = [
        "stone",
        "tnt",
        "bell[attachment=floor]",
        "target",
        "oak_door[half=lower]",
        "oak_trapdoor",
        "decorated_pot",
        "chorus_flower",
        "lever[face=floor]",
        "campfire",
        "pointed_dripstone",
        "oak_button[face=floor]",
        "candle[lit=true]",
        "cow",
        "armor_stand",
        "item_frame",
        "boat",
    ];
    for item in thrown {
        for spot in spots {
            t.clear();
            let floor = [SPOT[0], SPOT[1], 4];
            match spot {
                "cow" | "armor_stand" | "item_frame" | "boat" => {
                    let at = pl::Location { dimension: pl::Dimension::Overworld, x: 8.5, y: -60.0, z: 4.5, yaw: 0.0, pitch: 0.0 };
                    let kind = if spot == "boat" { "oak_boat" } else { spot };
                    Host::spawn_entity(&mut *t.s, &format!("minecraft:{kind}"), at, Some("{NoAI:1b,PersistenceRequired:1b}")).unwrap();
                }
                _ => t.s.command_setblock(floor, spot),
            }
            t.ticks(2);
            let was = t.land();
            let (name, tag) = item.split_once('{').map_or((item, None), |(n, _)| (n, Some(item[n.len()..].to_string())));
            t.hold(items::item_id(name).unwrap());
            if let Some(tag) = tag {
                let id = t.stranger;
                let p = &t.s.players[&id].snap.name;
                let potion = tag.split('"').nth(1).unwrap();
                let line = format!("item replace entity {p} weapon.mainhand with {name}[potion_contents=\"{potion}\"]");
                t.s.console_command(&line, false);
            }
            // (Next door is north of z = 2.)
            t.stand([8.5, -60.0, 0.5], [8.5, -59.6, 4.5]);
            let id = t.stranger;
            t.s.handle(ToGame::UseItem { id, hand: 0, seq: 0 });
            if matches!(item, "bow" | "trident") {
                for _ in 0..25 {
                    t.ticks(1);
                }
                t.s.handle(ToGame::ReleaseUse { id });
            }
            t.ticks(25);
            if item == "fishing_rod" {
                t.s.handle(ToGame::UseItem { id, hand: 0, seq: 0 });
                t.ticks(3);
            }
            t.ticks(15);
            through.note(t.differs(&was), format!("{item} at {spot}"));
        }
    }
    through.none("throws");
}

/// What the world does by itself over the border, which is between z = 1 and z = 2.
#[test]
fn nothing_comes_over_the_border() {
    let threads = threads();
    let _in = threads.enter();
    let Some(mut t) = trial("claim_border") else { return };
    let mut through = Through::default();
    // What is in the claim, what happens next door, and for how long it goes on.
    type Act = fn(&mut Trial);
    let own: [(&str, Act); 3] = [
        ("a house", |t| {
            for x in 5..=11 {
                // (Grass dies in the dark, and spreads.)
                t.s.command_setblock([x, -61, 2], "coarse_dirt");
            }
            for (p, b) in [
                ([5, -60, 2], "redstone_lamp"),
                ([8, -60, 2], "oak_planks"),
                ([7, -60, 2], "glass"),
                ([9, -60, 2], "oak_leaves[persistent=true]"),
                ([6, -60, 2], "tnt"),
                ([10, -60, 2], "chest[facing=east]"),
            ] {
                t.s.command_setblock(p, b);
            }
        }),
        ("a yard", |t| {
            for x in 5..=11 {
                t.s.command_setblock([x, -61, 2], if x == 8 { "water" } else { "farmland[moisture=7]" });
            }
            t.s.command_setblock([7, -60, 2], "wheat[age=7]");
            t.s.command_setblock([9, -60, 3], "turtle_egg[eggs=3]");
            for (kind, x) in [("cow", 6.5), ("armor_stand", 10.5)] {
                let at = pl::Location { dimension: pl::Dimension::Overworld, x, y: -60.0, z: 3.5, yaw: 0.0, pitch: 0.0 };
                Host::spawn_entity(&mut *t.s, &format!("minecraft:{kind}"), at, Some("{NoAI:1b}")).unwrap();
            }
        }),
        ("a field", |_| {}),
    ];
    let acts: [(&str, u32, Act); 33] = [
        ("water", 60, |t| _ = t.s.set_and_update([8, -60, 1], st("water", &[]))),
        ("lava", 120, |t| _ = t.s.set_and_update([8, -60, 1], st("lava", &[]))),
        ("fire", 400, |t| {
            t.s.command_setblock([8, -61, 1], "netherrack");
            for x in 5..12 {
                t.s.command_setblock([x, -61, 1], "netherrack");
                t.s.set_and_update([x, -60, 1], st("fire", &[]));
            }
        }),
        ("a piston pushes", 10, |t| {
            t.s.command_setblock([8, -60, 0], "piston[facing=south]");
            t.s.command_setblock([8, -60, 1], "stone");
            t.s.set_and_update([8, -60, -1], st("redstone_block", &[]));
        }),
        ("a piston pulls", 20, |t| {
            t.s.command_setblock([8, -60, 0], "sticky_piston[facing=south]");
            t.s.set_and_update([8, -60, -1], st("redstone_block", &[]));
            t.ticks(6);
            t.s.set_and_update([8, -60, -1], 0);
        }),
        ("TNT", 100, |t| _ = t.s.summon_nbt("tnt", [8.5, -60.0, 1.2], &super::decor_tests::nbt("{fuse:5}"))),
        ("a creeper", 60, |t| _ = t.s.summon_nbt("creeper", [8.5, -60.0, 1.2], &super::decor_tests::nbt("{ignited:1b,Fuse:5s}"))),
        ("a ghast's fireball", 60, |t| {
            _ = t.s.summon_nbt("fireball", [8.5, -59.5, -2.0], &super::decor_tests::nbt("{Motion:[0.0d,0.0d,0.6d],ExplosionPower:3b}"))
        }),
        ("a blaze's fireball", 60, |t| _ = t.s.summon_nbt("small_fireball", [6.5, -59.5, -2.0], &super::decor_tests::nbt("{Motion:[0.0d,0.0d,0.6d]}"))),
        ("a wither's skull", 60, |t| {
            _ = t.s.summon_nbt("wither_skull", [6.5, -59.5, -2.0], &super::decor_tests::nbt("{Motion:[0.0d,0.0d,0.6d],dangerous:1b}"))
        }),
        ("lightning", 40, |t| _ = t.s.summon("lightning_bolt", [8.5, -60.0, 1.5])),
        ("falling sand", 40, |t| {
            _ = t.s.summon_nbt(
                "falling_block",
                [8.5, -57.0, 0.5],
                &super::decor_tests::nbt("{BlockState:{Name:\"minecraft:sand\"},Time:1,Motion:[0.0d,0.3d,0.25d]}"),
            )
        }),
        ("a snow golem", 40, |t| _ = t.s.summon("snow_golem", [8.5, -60.0, 3.5])),
        ("an enderman with a block", 600, |t| {
            // (By day they are off at once.)
            t.s.console_command("time set midnight", false);
            for _ in 0..16 {
                _ = t.s.summon_nbt("enderman", [8.5, -60.0, 4.5], &super::decor_tests::nbt("{carriedBlockState:{Name:\"minecraft:dirt\"}}"))
            }
        }),
        ("endermen", 600, |t| {
            t.s.console_command("time set midnight", false);
            (0..16).for_each(|_| _ = t.s.summon("enderman", [8.5, -60.0, 4.5]));
        }),
        ("a ravager", 100, |t| _ = t.s.summon("ravager", [8.5, -60.0, 1.5])),
        ("sheep", 1500, |t| (0..5).for_each(|_| _ = t.s.summon("sheep", [8.5, -60.0, 6.5]))),
        ("a wither", 260, |t| _ = t.s.summon("wither", [8.5, -58.0, 1.5])),
        ("bone meal on grass", 5, |t| (0..12).for_each(|_| t.uses("bone_meal", [8, -61, 1], 1))),
        ("bone meal on moss", 5, |t| {
            t.s.command_setblock([8, -61, 1], "moss_block");
            for x in 5..=11 {
                for z in 2..=5 {
                    t.s.command_setblock([x, -61, z], "stone");
                }
            }
            // (What the wheat left behind.)
            t.s.console_command("kill @e[type=item]", false);
            t.ticks(1);
            t.base = Some(t.land());
            (0..12).for_each(|_| t.uses("bone_meal", [8, -61, 1], 1));
        }),
        ("bone meal on a sapling", 5, |t| {
            t.s.command_setblock([8, -60, 1], "oak_sapling[stage=1]");
            (0..30).for_each(|_| t.uses("bone_meal", [8, -60, 1], 1));
        }),
        ("a sponge", 5, |t| {
            // (Beside the pond.)
            t.s.command_setblock([8, -61, 1], "air");
            t.ticks(12);
            t.uses("sponge", [8, -62, 1], 1);
        }),
        ("a bed", 5, |t| t.uses("red_bed", [8, -61, 1], 1)),
        ("a chest", 5, |t| {
            t.stand([13.5, -60.0, 1.5], [10.5, -61.0, 1.5]);
            t.uses("chest", [10, -61, 1], 1);
        }),
        ("a piston's head", 5, |t| {
            t.s.command_setblock([5, -60, 1], "piston[facing=south]");
            t.s.set_and_update([5, -60, 0], st("redstone_block", &[]));
        }),
        ("a wind charge", 20, |t| {
            t.stand([6.5, -60.0, -1.5], [6.5, -60.0, 1.7]);
            t.uses("wind_charge", [8, -61, -3], 1);
        }),
        ("half a bed that goes", 5, |t| {
            t.s.command_setblock([8, -60, 2], "white_bed[part=head,facing=south]");
            t.s.command_setblock([8, -60, 1], "white_bed[part=foot,facing=south]");
            t.base = Some(t.land());
            let (id, [x, y, z]) = (t.stranger, [8, -60, 1]);
            t.s.players.get_mut(&id).unwrap().gamemode = 1;
            t.s.handle(ToGame::Dig { id, action: Dig::Start, x, y, z, face: 2, seq: 0 });
            t.s.players.get_mut(&id).unwrap().gamemode = 0;
        }),
        ("redstone", 10, |t| {
            t.s.command_setblock([5, -60, 1], "repeater[facing=north]");
            t.s.set_and_update([5, -60, 0], st("redstone_block", &[]));
        }),
        ("a dragon egg", 5, |t| {
            for _ in 0..40 {
                t.s.command_setblock([8, -60, 1], "dragon_egg");
                t.uses("air", [8, -60, 1], 2);
            }
        }),
        ("a hopper", 40, |t| {
            t.s.command_setblock([10, -60, 1], "hopper[facing=south]");
            t.s.console_command("item replace block 10 -60 1 container.0 with diamond 5", false);
        }),
        ("a sculk catalyst", 120, |t| {
            t.s.command_setblock([8, -61, 1], "sculk_catalyst");
            for _ in 0..6 {
                let cow = t.s.summon("cow", [8.5, -60.0, 1.5]).unwrap();
                t.s.console_command("xp set p1001 5 levels", false);
                let id = t.stranger;
                t.s.hurt_mob(cow, 100.0, crate::game::DamageKind::PlayerAttack, Some(id));
            }
        }),
        ("a stranger who jumps about", 1, |t| {
            for (x, z) in [(7.5, 2.5), (9.5, 3.5), (6.5, 2.5)] {
                for _ in 0..20 {
                    t.stand([x, -57.0, z], [x, -60.0, z]);
                    for i in 0..12 {
                        let y = (-57.0 - 0.3 * i as f64).max(-60.0);
                        t.walks([x, y, z], y == -60.0);
                        t.ticks(1);
                    }
                }
            }
        }),
        ("frost walker", 3, |t| {
            t.s.console_command("item replace entity p1001 armor.feet with iron_boots[enchantments={frost_walker:2}]", false);
            for z in [-1.0, -0.5, 0.0, 0.5, 1.0, 1.5, 2.0, 2.5] {
                t.walks([8.5, -60.0, z], true);
                t.ticks(1);
            }
        }),
    ];
    // Once more without the plugin, to see that all this does something. (A stranger's work: some of
    // it takes its time, and an enderman may not feel like it.)
    let control = everything();
    let mut idle: BTreeSet<&str> = acts.iter().map(|a| a.0).collect();
    for (claimed, (what, build)) in [true, false].into_iter().filter(|c| *c || control).flat_map(|c| own.map(|o| (c, o))) {
        if !claimed {
            t.s.plugins.replace(None);
        }
        for (how, ticks, act) in acts {
            t.clear();
            t.s.console_command("time set noon", false);
            build(&mut t);
            t.ticks(2);
            t.hold(0);
            t.stand([8.5, -60.0, -1.5], [8.5, -59.5, 4.0]);
            t.base = None;
            let mut was = t.land();
            t.s.rules.set("random_tick_speed", if ["fire", "lava"].contains(&how) { 30 } else { 0 });
            act(&mut t);
            t.ticks(ticks);
            t.s.rules.set("random_tick_speed", 0);
            if let Some(base) = t.base.take() {
                was = base;
            }
            if ["a snow golem", "an enderman with a block", "endermen", "a ravager", "sheep"].contains(&how) {
                // (They walk into the cattle.)
                was.things.clear();
            }
            // Who is there now has come by themselves. (But not lit TNT: that was a block of the claim.)
            let came = |t: &mut Trial, was: &Land| {
                let mut now = t.land();
                now.things.retain(|id, (kind, _)| was.things.contains_key(id) || kind == "minecraft:tnt");
                now
            };
            let now = came(&mut t, &was);
            if now != was && claimed {
                through.note(t.differs(&was), format!("{how} beside {what}"));
            } else if now != was {
                idle.remove(how);
            }
        }
    }
    through.none("border");
    assert!(!control || idle.is_empty(), "nobody would have noticed: {idle:?}");
}

/// What a plugin keeps where it is does not light and burst as well, or fill a bucket.
#[test]
fn what_stays_is_neither_lit_nor_scooped_up() {
    let threads = threads();
    let _in = threads.enter();
    let Some(mut t) = trial("claim_stays") else { return };
    for block in ["tnt", "water", "powder_snow", "oak_slab[waterlogged=true]"] {
        for (z, stays) in [(4, true), (0, false)] {
            t.clear();
            let p = [8, -60, z];
            t.s.command_setblock(p, block);
            let state = t.s.bs(p);
            let taken = t.s.on_foot(t.stranger, |s| match block {
                "tnt" => {
                    let lit = s.prime_tnt(p, None);
                    if lit {
                        s.remove_block(p, false);
                    }
                    lit
                }
                _ => s.pickup_block(p, state, false).is_some(),
            });
            assert_eq!((taken, t.s.bs(p) == state), (!stays, stays), "{block} at z = {z}");
            let lit = t.s.entities(pl::Dimension::Overworld).iter().filter(|e| e.kind == "minecraft:tnt").count();
            assert_eq!(lit, (block == "tnt" && !stays) as usize, "{block} at z = {z}");
        }
    }
}

/// Nobody brings a portal into a claim, neither with fire from next door nor through the Nether.
#[test]
fn no_strangers_portal_opens_in_a_claim() {
    use crate::game::player::PortalKind;
    let threads = threads();
    let _in = threads.enter();
    let Some(mut t) = trial("claim_portals") else { return };
    // An old frame across the border, which is between z = 1 and z = 2.
    let lit = |t: &mut Trial| {
        t.clear();
        for y in -61..=-57 {
            for z in 0..=3 {
                t.s.command_setblock([8, y, z], if y == -61 || y == -57 || z == 0 || z == 3 { "obsidian" } else { "air" });
            }
        }
        t.stand([10.5, -60.0, 1.5], [8.5, -61.0, 1.5]);
        t.uses("flint_and_steel", [8, -61, 1], 1);
        [1, 2].map(|z| registry().block_of(t.s.bs([8, -60, z])).name.to_string())
    };
    assert_eq!(lit(&mut t), ["fire", "air"], "the fire burns in a frame that stays empty");
    // From the Nether it is eight times as far: (1, 1) there is (8, 8) here.
    let goes = |t: &mut Trial, id: i32| {
        t.clear();
        t.s.enter(Dim::Nether);
        let who = super::portal::Traveller { pos: [1.5, 64.0, 1.5], width: 0.6, height: 1.8, id, centred: true, player: Some(id), spectator: false };
        let exit = t.s.portal_exit(&who, PortalKind::Nether, [1, 64, 1]);
        t.s.enter(Dim::Overworld);
        let new: usize = (0..2).flat_map(|x| (0..2).map(move |z| ChunkPos { x, z })).map(|c| t.s.world.portal_blocks(c).len()).sum();
        (exit.is_some(), new)
    };
    let (owner, stranger) = (t.owner, t.stranger);
    assert_eq!(goes(&mut t, stranger), (false, 0), "a stranger stays in the Nether");
    assert_eq!(goes(&mut t, owner), (true, 6), "the owner has a portal at home");
    t.s.plugins.replace(None);
    assert_eq!(lit(&mut t), ["nether_portal", "nether_portal"], "nobody's land");
}

/// Where the other half of a block is, seen from both of them.
#[test]
fn blocks_that_take_up_two_places() {
    let at = api([5, 70, 5]);
    let half = |b: &str| Sim::plug_other_half(at, b).map(|o| [o.x - 5, o.y - 70, o.z - 5]);
    for (one, way, other) in [
        ("red_bed[part=foot,facing=south]", [0, 0, 1], "red_bed[part=head,facing=south]"),
        ("oak_door[half=lower]", [0, 1, 0], "oak_door[half=upper]"),
        ("sunflower[half=lower]", [0, 1, 0], "sunflower[half=upper]"),
        ("chest[facing=north,type=left]", [1, 0, 0], "chest[facing=north,type=right]"),
        ("sticky_piston[facing=west,extended=true]", [-1, 0, 0], "piston_head[facing=west,type=sticky]"),
    ] {
        assert_eq!(half(one), Some(way), "{one}");
        assert_eq!(half(other), Some(way.map(|d| -d)), "{other}");
    }
    for whole in ["stone", "chest", "piston", "oak_stairs[half=top]", "oak_trapdoor[half=bottom]", "nobodys_block"] {
        assert_eq!(half(whole), None, "{whole}");
    }
}
