//! Item frames, glow item frames and paintings (mob/decor, sim/decor.rs). The numbers come
//! from a vanilla 26.4.1 server (tools/parity/entities/frames.txt has Flint and vanilla
//! agree on every tick; tools/decor_bot.py passes on both).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::mob::decor;
use crate::game::mob::types_gen::id as ty;

const GROUND: i32 = -60;

fn world(name: &str) -> TestSim {
    let mut t = sim(name);
    join(&mut t, [8.5, GROUND as f64, 8.5]);
    t
}

pub(super) fn step(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_level();
        s.tick_entities();
        s.tick_mobs();
        s.refresh_tickers();
        s.tick_pistons();
        s.tick_machines();
    }
}

pub(super) fn nbt(text: &str) -> crate::nbt::Compound {
    crate::command::snbt::parse_str(text).ok().unwrap().as_compound().unwrap().clone()
}

fn hang(s: &mut Sim, kind: &str, at: [i32; 3], data: &str) -> i32 {
    s.summon_nbt(kind, [at[0] as f64, at[1] as f64, at[2] as f64], &nbt(data)).unwrap()
}

pub(super) fn there(s: &Sim, id: i32) -> bool {
    s.mobs.list.get(&id).is_some_and(|m| !m.removed)
}

pub(super) fn items(s: &Sim, name: &str) -> u32 {
    s.entities.values().map(|e| if let Body::Item { stack, .. } = &e.body { if stack.info().name == name { stack.count as u32 } else { 0 } } else { 0 }).sum()
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
}

/// Where a frame sits for each of the six facings (probed on vanilla): flat against the
/// block behind it, a thirty-second of a block out.
#[test]
fn frames_sit_flat_against_their_block() {
    let mut t = world("decor_facings");
    let s = &mut *t;
    let want = [
        (0, [2.5, -57.03125, 2.5], [0.0, 90.0]),
        (1, [2.5, -57.96875, 2.5], [0.0, -90.0]),
        (2, [2.5, -57.5, 2.96875], [180.0, 0.0]),
        (3, [2.5, -57.5, 2.03125], [0.0, 0.0]),
        (4, [2.96875, -57.5, 2.5], [90.0, 0.0]),
        (5, [2.03125, -57.5, 2.5], [270.0, 0.0]),
    ];
    for (facing, pos, rot) in want {
        let id = hang(s, "item_frame", [2, -58, 2], &format!("{{Facing:{facing}b}}"));
        let m = &s.mobs.list[&id];
        assert!(near(m.pos, pos), "facing {facing}: {:?}", m.pos);
        assert_eq!([m.yaw, m.pitch], rot.map(|v: f64| v as f32), "facing {facing}");
        assert_eq!(decor::hang(m).unwrap().pos, [2, -58, 2]);
        s.mobs.list.get_mut(&id).unwrap().removed = true;
    }
    // A frame summoned with nothing said faces down; a painting faces south and is the
    // registry's first picture.
    let id = hang(s, "item_frame", [4, -58, 2], "{Invisible:0b}");
    assert_eq!(decor::direction(&s.mobs.list[&id]), decor::DOWN);
    let id = hang(s, "painting", [6, -58, 2], "{Invulnerable:0b}");
    let m = &s.mobs.list[&id];
    assert_eq!(decor::direction(m), decor::SOUTH);
    assert!(near(m.pos, [6.5, -57.5, 2.03125]), "{:?}", m.pos);
}

/// Paintings hang by their middle: even sizes sit half a block off the block they are
/// placed in (vanilla positions).
#[test]
fn paintings_sit_by_their_size() {
    let mut t = world("decor_paintings");
    let s = &mut *t;
    for (facing, variant, pos) in [
        (0, "skeleton", [3.0, -57.5, 2.03125]),
        (1, "pool", [2.96875, -57.5, 3.0]),
        (2, "pointer", [2.0, -57.0, 2.96875]),
        (3, "wanderer", [2.03125, -57.0, 2.5]),
    ] {
        let id = hang(s, "painting", [2, -58, 2], &format!("{{facing:{facing}b,variant:\"minecraft:{variant}\"}}"));
        assert!(near(s.mobs.list[&id].pos, pos), "{variant}: {:?}", s.mobs.list[&id].pos);
        s.mobs.list.get_mut(&id).unwrap().removed = true;
    }
}

/// A frame with nothing behind it drops off at its look at the wall (the 101st tick), one
/// with a block or a repeater behind it stays, and a fixed frame stays whatever happens.
#[test]
fn a_frame_needs_its_wall() {
    let mut t = world("decor_wall");
    let s = &mut *t;
    s.set_block(2, GROUND, 1, st("stone", &[]), false);
    s.set_block(6, GROUND, 1, st("repeater", &[("facing", "north")]), false);
    let held = hang(s, "item_frame", [2, GROUND, 2], "{Facing:3b}");
    let loose = hang(s, "item_frame", [4, GROUND + 1, 2], "{Facing:3b,Item:{id:\"minecraft:stick\",count:1}}");
    let diode = hang(s, "item_frame", [6, GROUND, 2], "{Facing:3b}");
    let fixed = hang(s, "glow_item_frame", [8, GROUND + 1, 2], "{Facing:3b,Fixed:1b}");
    step(s, 100);
    assert!(there(s, loose), "nothing happens before the look");
    step(s, 1);
    assert!(!there(s, loose) && there(s, held) && there(s, diode) && there(s, fixed));
    assert_eq!((items(s, "item_frame"), items(s, "stick")), (1, 1));
    // The wall goes: the frame follows at its next look.
    s.set_block(2, GROUND, 1, 0, false);
    step(s, 101);
    assert!(!there(s, held));
    assert_eq!(items(s, "item_frame"), 2);
    // A block put into a frame pushes it off too.
    s.set_block(6, GROUND, 2, st("stone", &[]), false);
    step(s, 101);
    assert!(!there(s, diode));
}

/// Two frames in one place: the one that looks first falls, and the other, alone by then,
/// stays (vanilla ticks them one after the other). Frames facing different ways share a
/// block.
#[test]
fn crowded_frames_fall_in_order() {
    let mut t = world("decor_crowd");
    let s = &mut *t;
    let first = hang(s, "item_frame", [2, GROUND, 2], "{Facing:1b}");
    let second = hang(s, "item_frame", [2, GROUND, 2], "{Facing:1b}");
    s.set_block(4, GROUND, 1, st("stone", &[]), false);
    let floor = hang(s, "item_frame", [4, GROUND, 2], "{Facing:1b}");
    let wall = hang(s, "glow_item_frame", [4, GROUND, 2], "{Facing:3b}");
    step(s, 101);
    assert!(!there(s, first) && there(s, second));
    assert!(there(s, floor) && there(s, wall));
    assert_eq!(items(s, "item_frame"), 1);
}

/// Pictures hang in scaffolding, which is only in the way of what stands on it.
#[test]
fn pictures_hang_in_scaffolding() {
    let mut t = world("decor_scaffold");
    let s = &mut *t;
    for x in [3, 6] {
        s.set_block(x, GROUND, 1, st("stone", &[]), false);
    }
    let painting = hang(s, "painting", [6, GROUND, 2], "{facing:0b,variant:\"minecraft:kebab\"}");
    let frame = hang(s, "item_frame", [3, GROUND, 2], "{Facing:3b}");
    for x in [3, 6] {
        s.set_block(x, GROUND, 2, st("scaffolding", &[("distance", "0")]), false);
    }
    step(s, 101);
    assert!(there(s, painting) && there(s, frame));
}

/// A hit knocks the item out, the next knocks the frame off; a painting comes off at once;
/// a fixed frame shrugs it off; /kill leaves nothing.
#[test]
fn hits_knock_things_off() {
    let mut t = world("decor_hits");
    let s = &mut *t;
    let frame = hang(s, "item_frame", [2, GROUND, 2], "{Facing:1b,Item:{id:\"minecraft:diamond\",count:1},ItemRotation:3b}");
    let fixed = hang(s, "item_frame", [4, GROUND, 2], "{Facing:1b,Fixed:1b,Item:{id:\"minecraft:diamond\",count:1}}");
    let painting = hang(s, "painting", [6, GROUND, 2], "{facing:0b,variant:\"minecraft:kebab\"}");
    let killed = hang(s, "item_frame", [8, GROUND, 2], "{Facing:1b,Item:{id:\"minecraft:stick\",count:1}}");
    for id in [frame, fixed, painting] {
        s.hurt_mob(id, 1.0, DamageKind::Generic, None);
    }
    assert!(there(s, frame) && decor::item(&s.mobs.list[&frame]).is_empty(), "the item is out, the frame stays");
    assert!(there(s, fixed) && !decor::item(&s.mobs.list[&fixed]).is_empty(), "a fixed frame keeps its item");
    assert!(!there(s, painting));
    assert_eq!((items(s, "diamond"), items(s, "painting"), items(s, "item_frame")), (1, 1, 0));
    s.hurt_mob(frame, 1.0, DamageKind::Generic, None);
    assert!(!there(s, frame));
    assert_eq!(items(s, "item_frame"), 1);
    t.console_command("kill @e[type=item_frame,x=8,y=-60,z=2,distance=..2]", false);
    assert!(!there(&t, killed));
    assert_eq!((items(&t, "stick"), items(&t, "item_frame")), (0, 1));
}

/// What players hear and see of blocks and things on walls since the last look: Java's
/// sounds and Bedrock's sounds and level events.
fn noticed(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        match &*ev {
            Event::Sound { java, .. } | Event::MobSound { java, .. } => out.push(java.to_string()),
            Event::PlayerSound { name, .. } | Event::LevelSound { name, .. } => out.push(format!("bedrock {name}")),
            Event::BedrockLevelEvent { id, pos, .. } => out.push(format!("bedrock {id} at {pos:?}")),
            _ => {}
        }
    }
    out
}

/// `skipAttackInteraction`: a player's hit takes a frame's item out and then the frame down,
/// or a painting, a knot or a cushion, without being an attack: no sound of a blow, no wear
/// on the sword, no hunger, nobody beside it hurt. A fixed frame shrugs it off with the
/// sound of a miss.
#[test]
fn hitting_things_on_walls_is_no_attack() {
    let mut t = world("decor_no_attack");
    let (p, mut rx) = join(&mut t, [2.5, GROUND as f64, 4.5]);
    let s = &mut *t;
    s.players.get_mut(&p).unwrap().inv.set(0, ItemStack::new(crate::data::items::item_id("iron_sword").unwrap(), 1));
    let pig = s.summon_nbt("pig", [3.5, GROUND as f64, 2.5], &nbt("{NoAI:1b}")).unwrap();
    let frame = hang(s, "item_frame", [2, GROUND, 2], "{Facing:3b,Item:{id:\"minecraft:diamond\",count:1}}");
    let painting = hang(s, "painting", [1, GROUND, 2], "{facing:0b,variant:\"minecraft:kebab\"}");
    let cushion = s.summon("cushion", [2.5, GROUND as f64, 6.5]).unwrap();
    let hunger = s.players[&p].exhaustion;
    let mut hit = |s: &mut Sim, id: i32| {
        while rx.try_recv().is_ok() {}
        s.players.get_mut(&p).unwrap().attack_ticker = 100;
        s.attack(p, id);
        noticed(&mut rx)
    };
    let seen = hit(s, frame);
    assert_eq!(seen, ["entity.item_frame.remove_item", "bedrock 1043 at [2.0, -60.0, 2.0]"]);
    assert!(there(s, frame) && decor::item(&s.mobs.list[&frame]).is_empty());
    let seen = hit(s, frame);
    assert_eq!(seen, ["entity.item_frame.break", "bedrock 2001 at [2.5, -59.5, 2.5]"]);
    assert!(!there(s, frame));
    let seen = hit(s, painting);
    assert!(!there(s, painting));
    assert_eq!(seen[0], "entity.painting.break");
    assert!(seen[1].starts_with("bedrock 9818 at") && seen[2].starts_with("bedrock 2021 at") && seen.len() == 3, "{seen:?}");
    hit(s, cushion);
    assert!(!there(s, cushion));
    let a = &s.players[&p];
    assert_eq!(a.inv.held().component("damage"), None, "the sword is as good as new");
    assert_eq!(a.exhaustion, hunger);
    assert_eq!(s.mobs.list[&pig].health, 10.0, "no sweep");
    let fixed = hang(s, "item_frame", [4, GROUND, 2], "{Facing:3b,Fixed:1b}");
    let seen = hit(s, fixed);
    assert!(there(s, fixed));
    assert_eq!(seen, ["entity.player.attack.nodamage"]);
}

/// An arrow finds a frame as it finds a mob: the hit knocks the item out and the arrow is
/// used up; the next one takes the frame down.
#[test]
fn arrows_hit_frames() {
    use crate::game::mob::projectile as pj;
    let mut t = world("decor_arrows");
    let s = &mut *t;
    s.set_block(0, GROUND + 1, 9, st("stone", &[]), true);
    let frame = hang(s, "item_frame", [0, GROUND + 1, 8], "{Facing:2b,Item:{id:\"minecraft:diamond\",count:1}}");
    let skeleton = s.summon("skeleton", [0.5, GROUND as f64, 5.5]).unwrap();
    for round in 0..2 {
        let shooter = pj::Shooter::of_mob(&s.mobs.list[&skeleton]);
        let target = s.mobs.list[&frame].pos;
        let mut a = pj::mob_arrow(&shooter, &super::redstone_tests::stack("arrow", 1), 1.0, None, crate::game::mob::Difficulty::Normal);
        let dir = pj::aim_at(a.pos, target, 0.0);
        pj::shoot(&mut a, dir, 3.0, 0.0);
        let arrow = s.add_mob(a);
        for _ in 0..12 {
            s.tick += 1;
            s.tick_projectiles();
        }
        assert!(!there(s, arrow), "the arrow is used up on the frame: {:?}", s.mobs.list.get(&arrow).map(|m| (m.pos, pj::proj(m).unwrap().in_ground)));
        if round == 0 {
            assert!(there(s, frame) && decor::item(&s.mobs.list[&frame]).is_empty(), "the first arrow knocks the item out");
            assert_eq!((items(s, "diamond"), items(s, "item_frame")), (1, 0));
        } else {
            assert!(!there(s, frame), "the second arrow takes the frame down");
            assert_eq!(items(s, "item_frame"), 1);
        }
    }
}

/// A comparator reads a frame through the block the frame hangs on: nothing for an empty
/// frame, the item's turn plus one for a full one, and nothing when two frames share the
/// spot and the way they face.
#[test]
fn comparators_read_frames() {
    let mut t = world("decor_comparator");
    let s = &mut *t;
    s.set_block(3, GROUND, 2, st("stone", &[]), false);
    let frame = hang(s, "item_frame", [2, GROUND, 2], "{Facing:4b}");
    assert_eq!(s.item_frame_signal([2, GROUND, 2], decor::WEST), Some(0));
    assert_eq!(s.item_frame_signal([2, GROUND, 2], decor::EAST), None);
    assert_eq!(s.item_frame_signal([2, GROUND + 1, 2], decor::WEST), None);
    // As `/data merge` does it: the saved form with the new values, read back.
    let mut saved = s.mob_nbt(frame).unwrap();
    for (k, v) in nbt("{Item:{id:\"minecraft:stone\",count:1},ItemRotation:5b}").0 {
        saved.insert(k, v);
    }
    s.load_mob_nbt(frame, &saved);
    step(s, 1);
    assert_eq!(s.item_frame_signal([2, GROUND, 2], decor::WEST), Some(6));
    // The comparator itself, on the far side of the block.
    // (It looks when something beside it changes.)
    s.set_and_update([4, GROUND, 2], st("comparator", &[("facing", "west")]));
    s.set_and_update([4, GROUND + 1, 2], st("stone", &[]));
    step(s, 4);
    assert_eq!(s.comparator_output([4, GROUND, 2]), 6);
    hang(s, "item_frame", [2, GROUND, 2], "{Facing:4b}");
    assert_eq!(s.item_frame_signal([2, GROUND, 2], decor::WEST), None);
}

/// Being moved knocks it off: a piston's push, a teleport to where nothing holds it.
#[test]
fn moving_knocks_them_off() {
    let mut t = world("decor_moved");
    let s = &mut *t;
    let pushed = hang(s, "item_frame", [4, GROUND, 2], "{Facing:1b}");
    s.set_block(2, GROUND, 2, st("piston", &[("facing", "east")]), false);
    s.set_block(3, GROUND, 2, st("stone", &[]), false);
    s.set_and_update([1, GROUND, 2], st("redstone_block", &[]));
    step(s, 6);
    assert!(!there(s, pushed));
    assert_eq!(items(s, "item_frame"), 1);
    // Teleported: it takes the block it lands in, and falls at its next look.
    let moved = hang(s, "item_frame", [8, GROUND, 6], "{Facing:1b}");
    t.console_command("tp @e[type=item_frame,x=8,y=-60,z=6,distance=..2] 8.3 -57.8 6.7", false);
    let s = &mut *t;
    let m = &s.mobs.list[&moved];
    assert_eq!(decor::hang(m).unwrap().pos, [8, -58, 6]);
    assert!(near(m.pos, [8.5, -57.96875, 6.5]), "{:?}", m.pos);
    step(s, 101);
    assert!(!there(s, moved));
}

/// Blasts knock them off, except the blast of something standing in water.
/// What hangs takes the block it is carried to, and has to hang there: as `/ride` a frame on a painting does
/// on vanilla 26.4.1.
#[test]
fn a_frame_on_a_painting_hangs_where_that_is() {
    let mut t = world("decor-carried");
    for x in -9..9 {
        for y in GROUND..GROUND + 6 {
            t.set_block(x, y, 8, st("stone", &[]), false);
        }
    }
    let frame = hang(&mut t, "item_frame", [-7, GROUND + 2, 7], r#"{Facing:2b}"#);
    let painting = hang(&mut t, "painting", [1, GROUND + 4, 7], r#"{facing:2b,variant:skull_and_roses}"#);
    step(&mut t, 5);
    assert!(t.start_riding(frame, painting, true));
    step(&mut t, 1);
    let m = &t.mobs.list[&frame];
    assert_eq!(decor::hang(m).unwrap().pos, [1, GROUND + 5, 7]);
    assert!(near(m.pos, [1.5, GROUND as f64 + 5.5, 7.96875]), "{:?}", m.pos);
    // Two that face the same way have no room for each other: the painting looks first, and falls.
    step(&mut t, 150);
    assert!(!there(&t, painting) && there(&t, frame));
    assert_eq!(t.mobs.list[&frame].vehicle, None);
}

#[test]
fn blasts_and_water() {
    let mut t = world("decor_blast");
    let s = &mut *t;
    let dry = hang(s, "item_frame", [3, GROUND, 2], "{Facing:1b}");
    s.spawn_primed_tnt([2.5, GROUND as f64, 2.5], None, Some(2));
    step(s, 3);
    assert!(!there(s, dry));
    s.set_block(12, GROUND - 1, 12, st("water", &[]), false);
    let wet = hang(s, "item_frame", [13, GROUND, 12], "{Facing:1b}");
    let picture = hang(s, "painting", [13, GROUND, 13], "{facing:0b,variant:\"minecraft:kebab\",Invulnerable:1b}");
    s.spawn_primed_tnt([12.5, (GROUND - 1) as f64, 12.5], None, Some(2));
    step(s, 3);
    assert!(there(s, wet) && there(s, picture));
}

/// Saved and read back, a frame is where it was with what it held; `/data merge` keeps the
/// count towards its next look at the wall.
#[test]
fn frames_save_and_load() {
    let mut t = world("decor_save");
    let s = &mut *t;
    s.set_block(2, GROUND, 1, st("stone", &[]), false);
    let id =
        hang(s, "glow_item_frame", [2, GROUND, 2], "{Facing:3b,Item:{id:\"minecraft:diamond\",count:5},ItemRotation:11b,ItemDropChance:0.5f,Invisible:1b}");
    let saved = s.mob_nbt(id).unwrap();
    assert_eq!(saved.int("ItemRotation"), Some(3), "the turn is kept below eight");
    assert_eq!(saved.compound("Item").and_then(|i| i.int("count")), Some(1), "a frame holds one");
    assert_eq!((saved.int("Facing"), saved.int("Invisible"), saved.int("Fixed")), (Some(3), Some(1), Some(0)));
    assert!(matches!(saved.get("block_pos"), Some(crate::nbt::Tag::IntArray(p)) if p[..] == [2, GROUND, 2]));
    step(s, 60);
    s.load_mob_nbt(id, &saved);
    let m = &s.mobs.list[&id];
    assert_eq!(decor::hang(m).unwrap().since_check, 60);
    assert!(near(m.pos, [2.5, -59.5, 2.03125]), "{:?}", m.pos);
    assert_eq!((decor::rotation(m), decor::item(m).info().name, decor::hang(m).unwrap().drop_chance), (3, "diamond", 0.5));
    let painting = hang(s, "painting", [6, GROUND, 2], "{facing:3b,variant:\"minecraft:wanderer\"}");
    let saved = s.mob_nbt(painting).unwrap();
    assert_eq!((saved.int("facing"), saved.str("variant")), (Some(3), Some("minecraft:wanderer")));
}

/// A painting item hangs the biggest picture that fits the wall, and only on walls; a
/// frame item hangs on any face, but not where a frame already hangs.
#[test]
fn hanging_from_items() {
    let mut t = world("decor_items");
    let (a, _rx) = join(&mut t, [4.5, GROUND as f64, 4.5]);
    let s = &mut *t;
    for y in 0..4 {
        for x in 2..6 {
            s.set_block(x, GROUND + y, 1, st("stone", &[]), false);
        }
    }
    let slot = s.players[&a].inv.selected;
    let give = |s: &mut Sim, name: &str| s.players.get_mut(&a).unwrap().inv.set(slot, ItemStack::new(items::item_id(name).unwrap(), 3));
    give(s, "painting");
    assert!(!s.use_hanging_item(a, 0, [8, GROUND - 1, 8], decor::UP), "no paintings on floors");
    assert!(s.use_hanging_item(a, 0, [3, GROUND + 1, 1], decor::SOUTH));
    let m = s.mobs.list.values().find(|m| m.ty == ty::PAINTING).unwrap();
    assert_eq!(decor::painting_size(decor::variant(m)), (4, 4), "the wall takes a 4x4: {}", decor::variant_name(decor::variant(m)));
    assert_eq!(s.players[&a].inv.slots[slot].count, 2, "one painting is used up");
    give(s, "item_frame");
    assert!(s.use_hanging_item(a, 0, [8, GROUND - 1, 8], decor::UP));
    assert!(!s.use_hanging_item(a, 0, [8, GROUND - 1, 8], decor::UP), "no second frame in the same place");
    let frames: Vec<&Box<mob::Mob>> = s.mobs.list.values().filter(|m| m.ty == ty::ITEM_FRAME).collect();
    assert_eq!(frames.len(), 1);
    assert!(near(frames[0].pos, [8.5, -59.96875, 8.5]));
    assert_eq!(s.players[&a].inv.slots[slot].count, 2);
}

/// A map in a frame gets the frame's marker and is kept up to date for every player; the
/// marker goes when the map leaves the frame.
#[test]
fn framed_maps_are_marked() {
    let mut t = world("decor_maps");
    let s = &mut *t;
    let map = s.maps.add(crate::game::map::MapData::fresh(0.0, 0.0, 0, true, false, "minecraft:overworld"));
    s.set_block(2, GROUND, 1, st("stone", &[]), false);
    let frame =
        hang(s, "item_frame", [2, GROUND, 2], &format!("{{Facing:3b,Item:{{id:\"minecraft:filled_map\",count:1,components:{{\"minecraft:map_id\":{map}}}}}}}"));
    step(s, 10);
    assert_eq!(s.tick % 10, 0);
    s.tick_all_maps(&[Dim::Overworld]);
    let data = s.maps.get(map).unwrap();
    assert!(data.has_decoration(&format!("frame-{frame}")));
    assert_eq!(data.holders.len(), 1, "the watching player is kept up to date");
    let saved = data.save();
    assert_eq!(saved.compound("data").and_then(|d| d.list("frames")).map(|f| f.len()), Some(1));
    s.hurt_mob(frame, 1.0, DamageKind::Generic, None);
    let data = s.maps.get(map).unwrap();
    assert!(!data.has_decoration(&format!("frame-{frame}")));
    assert_eq!(data.save().compound("data").and_then(|d| d.list("frames")).map(|f| f.len()), Some(0));
}

/// `Cushion.hurtServer`: a player under spawn protection (not an operator, with operators
/// on the server) cannot break a cushion there, by hand or with a shot; an operator can, and
/// so can anyone outside the protected square.
#[test]
fn spawn_protection_keeps_players_from_breaking_cushions() {
    let mut s = world("cushion_spawn_protect");
    let (guest, _rx) = join(&mut s, [2.5, -60.0, 0.5]);
    let (op, _rx2) = join(&mut s, [2.5, -60.0, 2.5]);
    let op_name = s.players[&op].snap.name.to_string();
    s.console_command(&format!("op {op_name}"), false);
    s.cmd.admin.settings.spawn_protection = 4;
    let (sx, _, sz) = s.worlds.overworld.spawn();
    let at = |dx: f64| [sx.floor() + 0.5 + dx, -60.0, sz.floor() + 0.5];
    let near = s.summon("cushion", at(0.0)).unwrap();
    let far = s.summon("cushion", at(10.0)).unwrap();
    let alive = |s: &Sim, id: i32| s.mobs.list.get(&id).is_some_and(|m| !m.removed);
    assert!(!s.hurt_mob(near, 1.0, DamageKind::PlayerAttack, Some(guest)));
    assert!(!s.hurt_mob(near, 1.0, DamageKind::Arrow, Some(guest)));
    assert!(alive(&s, near), "spawn protection holds the guest back");
    assert!(s.hurt_mob(far, 1.0, DamageKind::PlayerAttack, Some(guest)));
    assert!(!alive(&s, far), "outside it the guest breaks one");
    assert!(s.hurt_mob(near, 1.0, DamageKind::PlayerAttack, Some(op)));
    assert!(!alive(&s, near), "an operator breaks one anywhere");
}

/// Data written into a frame puts what is in it there anew (`ItemFrame.readAdditionalSaveData`), and
/// that is heard, whatever the data changed.
#[test]
fn data_written_into_a_frame_is_heard() {
    let mut t = world("decor_data_heard");
    let (_, mut rx) = join(&mut t, [2.5, GROUND as f64, 4.5]);
    let s = &mut *t;
    s.set_block(2, GROUND, 1, st("stone", &[]), false);
    hang(s, "item_frame", [2, GROUND, 2], "{Facing:3b}");
    let mut heard = |s: &mut Sim, change: &str| {
        while rx.try_recv().is_ok() {}
        s.console_command(&format!("data modify entity @e[type=item_frame,limit=1] {change}"), false);
        noticed(&mut rx).iter().filter(|n| *n == "entity.item_frame.add_item").count()
    };
    assert_eq!(heard(s, "Invisible set value 1b"), 0, "nothing is in it");
    assert_eq!(heard(s, "Item set value {id:\"minecraft:clock\"}"), 1);
    assert_eq!(heard(s, "ItemRotation set value 3b"), 1);
}
