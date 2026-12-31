//! Items, orbs, falling blocks and lit TNT kept on disk with their chunks, standing still
//! where nobody is near, and the data commands give them (sim/entity_save.rs).

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::nbt::Compound;

fn cmd(s: &mut Sim, c: &str) -> String {
    s.console_command(c, false).join("\n")
}

fn open(dir: &std::path::Path) -> Sim {
    let world = World::open(dir, 1, 256).unwrap();
    let mut s = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default());
    for (rule, v) in [("random_tick_speed", 0), ("respawn_radius", 0), ("spawn_mobs", 0), ("advance_time", 0)] {
        s.rules.set(rule, v);
    }
    for c in 0..=2 {
        for d in 0..=2 {
            s.world.get_block(c * 16, 0, d * 16);
        }
    }
    s
}

/// Tick until `done`, giving the disk time.
fn until(s: &mut Sim, what: &str, done: impl Fn(&Sim) -> bool) {
    for _ in 0..400 {
        s.run_tick();
        if done(s) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("never: {what}");
}

/// Every one there is, by its first tag, without what a tick changes.
fn saved(s: &Sim) -> Vec<(String, Compound)> {
    let mut v: Vec<(String, Compound)> = s
        .entities
        .keys()
        .map(|&id| {
            let c = s.simple_nbt(id).unwrap();
            (s.ent_tags(id).first().map_or_else(String::new, |t| t.to_string()), c)
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

const SUMMONS: [&str; 4] = [
    r#"summon item 4.5 -60 4.5 {Tags:["a"],NoGravity:1b,Item:{id:"minecraft:diamond_sword",count:1,components:{"minecraft:damage":7}},Age:-32768,PickupDelay:32767s,Health:3s,CustomName:"Prize",CustomNameVisible:1b,Glowing:1b,Silent:1b,data:{x:5},Owner:[I;1,2,3,4],Thrower:[I;5,6,7,8],Fire:-20s,Air:250s,TicksFrozen:3}"#,
    r#"summon experience_orb 40.5 -60 4.5 {Tags:["b"],NoGravity:1b,Value:17s,Count:3,Age:-30000s,Invulnerable:1b}"#,
    r#"summon falling_block 4.5 -40 40.5 {Tags:["c"],NoGravity:1b,BlockState:{id:"minecraft:chest",properties:{facing:"west"}},Time:-20000,DropItem:0b,CancelDrop:1b,HurtEntities:1b,FallHurtAmount:2.5f,FallHurtMax:12,TileEntityData:{CustomName:"Loot"}}"#,
    r#"summon tnt 40.5 -40 40.5 {Tags:["d"],NoGravity:1b,fuse:20000s,block_state:"minecraft:stone",explosion_power:1.5f,owner:[I;9,10,11,12],PortalCooldown:9000,Air:-7s}"#,
];

#[test]
fn they_survive_a_restart_and_a_chunk_left_behind() {
    let dir = std::env::temp_dir().join(format!("flint-simple-restart-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let before;
    {
        let mut s = open(&dir);
        let (p, _r) = join(&mut s, [0.5, -60.0, 0.5]);
        until(&mut s, "the chunks come in", |s| [(0, 0), (2, 0), (0, 2), (2, 2)].iter().all(|&c| s.entities_loaded(c)));
        for c in SUMMONS {
            cmd(&mut s, c);
        }
        before = saved(&s);
        assert_eq!(before.len(), 4);
        // Everybody goes far away: saved with their chunks and out of the world.
        s.players.get_mut(&p).unwrap().snap.pos.x = 5000.5;
        until(&mut s, "they are put away", |s| s.entities.is_empty());
        s.players.get_mut(&p).unwrap().snap.pos.x = 0.5;
        until(&mut s, "they come back", |s| s.entities.len() == 4);
        s.save_mobs(true);
        s.world.save_all();
    }
    let mut s = open(&dir);
    let _p = join(&mut s, [0.5, -60.0, 0.5]);
    until(&mut s, "they are read", |s| s.entities.len() == 4);
    let after = saved(&s);
    for ((tag, a), (_, b)) in before.iter().zip(&after) {
        for (k, v) in &a.0 {
            // What ticks on: counters, and the fall of time.
            if matches!(k.as_str(), "Age" | "Time" | "fuse" | "PortalCooldown" | "OnGround" | "Fire") && k != "Age" || (tag == "b" && k == "Age") {
                assert!(b.get(k).is_some(), "{tag} {k}");
                continue;
            }
            assert_eq!(b.get(k), Some(v), "{tag} {k}");
        }
    }
    let item = &after[0].1;
    assert_eq!((item.int("Age"), item.int("Health"), item.str("CustomName")), (Some(-32768), Some(3), Some("Prize")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a plugin makes for the moment goes with its chunk, and is not on the disk.
#[test]
fn what_is_not_saved_is_gone_with_its_chunk() {
    use crate::plugin::Host;
    let dir = std::env::temp_dir().join(format!("flint-unsaved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let left = |s: &Sim| (s.entities.len(), s.mobs.list.values().filter(|m| !m.removed).count());
    {
        let mut s = open(&dir);
        let (p, _r) = join(&mut s, [0.5, -60.0, 0.5]);
        let here = crate::plugin::BlockPos { dimension: crate::plugin::Dimension::Overworld, x: 4, y: -60, z: 4 };
        until(&mut s, "the chunks come in", |s| s.entities_loaded((0, 0)));
        assert!(s.is_in_play(here));
        for _ in 0..2 {
            cmd(&mut s, r#"summon text_display 4.5 -60 4.5 {text:"x"}"#);
            cmd(&mut s, r#"summon item 8.5 -60 8.5 {NoGravity:1b,PickupDelay:32767s,Item:{id:"minecraft:stick",count:64}}"#);
        }
        // (A stand that is kept, and one on it that is not.)
        cmd(&mut s, r#"summon armor_stand 2.5 -60 4.5 {Passengers:[{id:"minecraft:armor_stand"}]}"#);
        assert_eq!(left(&s), (2, 4));
        let item = *s.entities.keys().min().unwrap();
        let ids: Vec<i32> = s.mobs.list.keys().copied().collect();
        for id in [item, ids[0], ids[3]] {
            s.set_saved(id, false).unwrap();
        }
        assert!(s.set_saved(p, false).is_err() && s.set_saved(-7, false).is_err());
        // Its UUID finds an entity, its id changes when it comes back.
        let kept = s.mobs.list[&ids[1]].uuid.to_string();
        assert_eq!(s.entity_by_uuid(&kept).map(|e| e.id), Some(ids[1]));
        s.players.get_mut(&p).unwrap().snap.pos.x = 5000.5;
        until(&mut s, "they are put away", |s| left(s) == (0, 0));
        assert!(s.entity_by_uuid(&kept).is_none());
        // (The land may still be loaded, but nobody is in it.)
        s.world.get_block(4, -60, 4);
        assert!(s.is_loaded(here) && !s.is_in_play(here));
        s.players.get_mut(&p).unwrap().snap.pos.x = 0.5;
        until(&mut s, "the others come back", |s| left(s) == (1, 2));
        let back = s.entity_by_uuid(&kept).unwrap();
        assert!(back.id != ids[1] && back.kind == "minecraft:text_display");
        // Two more, which a stop of the server does not keep.
        s.set_saved(back.id, false).unwrap();
        let item = *s.entities.keys().next().unwrap();
        s.set_saved(item, false).unwrap();
        s.save_mobs(true);
        s.world.save_all();
        // Nor do the plugins leave them behind.
        s.plugin_screens_clear();
        assert_eq!(left(&s), (0, 1));
    }
    let mut s = open(&dir);
    let _p = join(&mut s, [0.5, -60.0, 0.5]);
    until(&mut s, "they are read", |s| left(s) == (0, 1));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Who is dying as its chunk is put away, or as the server stops, is saved like the others and goes on dying
/// when it is read back: it drops nothing twice, and a slime still falls apart.
#[test]
fn the_dying_go_on_dying_when_they_come_back() {
    let dir = std::env::temp_dir().join(format!("flint-dying-saved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let there = |s: &Sim| s.mobs.list.values().filter(|m| !m.removed).count();
    let dying = |s: &Sim| -> Vec<(&str, f32, bool)> {
        let mut v: Vec<_> = s.mobs.list.values().filter(|m| !m.removed).map(|m| (m.t.name, m.health, m.death_time < -100)).collect();
        v.sort_by_key(|d| d.0);
        v
    };
    let both = [("pig", 0.0, true), ("slime", 0.0, true)];
    {
        let mut s = open(&dir);
        let (p, _r) = join(&mut s, [0.5, -60.0, 0.5]);
        until(&mut s, "the chunks come in", |s| s.entities_loaded((0, 0)));
        cmd(&mut s, "summon pig 4.5 -60 12.5 {NoAI:1b}");
        cmd(&mut s, "summon slime 12.5 -60 4.5 {NoAI:1b,PersistenceRequired:1b,Size:3}");
        cmd(&mut s, "kill @e[type=!player]");
        // (Slowly, so that the disk has its time.)
        for m in s.mobs.list.values_mut() {
            assert!(m.dead);
            m.death_time = -10_000;
        }
        cmd(&mut s, "kill @e[type=item]");
        s.players.get_mut(&p).unwrap().snap.pos.x = 5000.5;
        until(&mut s, "they are put away", |s| there(s) == 0);
        s.players.get_mut(&p).unwrap().snap.pos.x = 0.5;
        until(&mut s, "they come back", |s| there(s) == 2);
        assert_eq!(dying(&s), both);
        s.save_mobs(true);
        s.world.save_all();
    }
    let mut s = open(&dir);
    let _p = join(&mut s, [0.5, -60.0, 0.5]);
    until(&mut s, "they are read", |s| there(s) == 2);
    assert_eq!(dying(&s), both);
    for m in s.mobs.list.values_mut() {
        m.death_time = 18;
    }
    for _ in 0..3 {
        s.run_tick();
    }
    let left = dying(&s);
    assert!((2..=4).contains(&left.len()) && left.iter().all(|m| m.0 == "slime" && m.1 > 0.0), "{left:?}");
    assert!(s.entities.values().all(|e| !matches!(e.body, Body::Item { .. })), "nothing falls twice");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `scale` in its data makes an entity larger with its first tick, and it moves to where it has room around its
/// old middle; one of another size than its kind (young, sitting, a large salmon) is measured with it from the
/// start, and who gets up from a bed stays where they are (heights as vanilla has them).
#[test]
fn who_comes_larger_looks_for_room() {
    let dir = std::env::temp_dir().join(format!("flint-scaled-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = open(&dir);
    let _p = join(&mut s, [0.5, -60.0, 0.5]);
    until(&mut s, "the chunks come in", |s| s.entities_loaded((0, 0)));
    let kinds = [("cow", "Age:0", -50.20999997854233), ("wolf", "Age:-20000", -50.0), ("salmon", "type:\"large\"", -50.0), ("villager", "sleeping_pos:[I;0,-60,0]", -50.0)];
    for (i, (kind, own, _)) in kinds.iter().enumerate() {
        cmd(&mut s, &format!("summon {kind} {}.5 -50 9.5 {{{own},NoAI:1b,NoGravity:1b,attributes:[{{id:scale,base:1.3}}]}}", i * 4));
    }
    for _ in 0..3 {
        s.run_tick();
    }
    for (kind, _, y) in kinds {
        let m = s.mobs.list.values().find(|m| m.t.name == kind).unwrap();
        assert!((m.pos[1] - y).abs() < 1e-12, "{kind}: {}", m.pos[1]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Land that tickets hold is there before the first tick of a world, and its entities at the end of it: until then its
/// clocks wait, so a pressure plate stays down under who stood on it, and a hopper loses no turn.
#[test]
fn forced_land_goes_on_where_it_stopped() {
    let dir = std::env::temp_dir().join(format!("flint-forced-start-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (plate, hopper) = ([4, -60, 4], [9, -60, 4]);
    let down = |s: &Sim| s.world.get_block(4, -60, 4) == st("stone_pressure_plate", &[("powered", "true")]);
    let cooldown = |s: &mut Sim| cmd(s, "data get block 9 -60 4 TransferCooldown").rsplit(' ').next().unwrap().parse::<i32>().unwrap();
    let left;
    {
        let mut s = open(&dir);
        cmd(&mut s, "forceload add 0 0");
        until(&mut s, "its entities are there", |s| s.entities_loaded((0, 0)));
        cmd(&mut s, "setblock 4 -60 4 stone_pressure_plate");
        cmd(&mut s, "summon cow 4.5 -60 4.5 {NoAI:1b,PersistenceRequired:1b}");
        until(&mut s, "it is down", down);
        for _ in 0..13 {
            s.run_tick();
        }
        cmd(&mut s, "setblock 9 -60 4 hopper{TransferCooldown:8}");
        s.run_tick();
        left = cooldown(&mut s);
        assert!(down(&s) && s.has_block_tick(plate, kind::block(s.bs(plate))) && (5..=8).contains(&left), "{left}");
        s.save_mobs(true);
        s.world.save_all();
        s.save_all_blocking();
        s.save_cmd();
        crate::files::settle(true);
    }
    let world = World::open(&dir, 1, 256).unwrap();
    let mut s = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default());
    s.rules.set("spawn_mobs", 0);
    s.prepare_land();
    assert!(s.any_forced(Dim::Overworld));
    assert!(s.world.is_loaded(ChunkPos { x: 0, z: 0 }));
    assert!(down(&s) && s.mobs.list.is_empty());
    s.run_tick();
    assert!(s.entities_loaded((0, 0)) && s.mobs.list.len() == 1);
    assert_eq!(s.mobs.list.values().map(|m| m.age).collect::<Vec<_>>(), [0], "its first turn is in the second tick");
    assert_eq!(cooldown(&mut s), left);
    for i in 1..=3 {
        s.run_tick();
        assert_eq!(cooldown(&mut s), left - i);
    }
    for _ in 0..30 {
        assert!(down(&s));
        s.run_tick();
    }
    assert!(s.ticking.contains(&hopper));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Nothing ages, falls or burns down where nobody is near.
#[test]
fn time_stands_still_away_from_players() {
    let mut s = sim("simple_still");
    s.eng.tick_all = false;
    for cx in 0..=30 {
        s.world.get_block(cx * 16, 0, 0);
    }
    let _p = join(&mut s, [0.5, -60.0, 0.5]);
    let near = s.spawn_entity([8.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: ItemStack::new(1, 1), pickup_delay: 32767 });
    let x = (s.s.simulation_distance * 16 + 24) as f64 + 0.5;
    let far = s.spawn_entity([x, -40.0, 0.5], [0.0; 3], Body::Item { stack: ItemStack::new(1, 1), pickup_delay: 32767 });
    let tnt = s.spawn_primed_tnt([x, 100.0, 0.5], None, Some(3));
    for _ in 0..10 {
        s.tick_entities();
    }
    assert_eq!((s.entities[&near].age, s.entities[&far].age), (10, 0));
    assert_eq!(s.entities[&far].pos[1], -40.0);
    assert!(s.entities.contains_key(&tnt), "its fuse waits");
    // A ticket (`/forceload`) sets it going.
    cmd(&mut s, &format!("forceload add {} 0", x as i32));
    for _ in 0..10 {
        s.tick_entities();
    }
    assert!(s.entities[&far].age == 10 && s.entities[&far].pos[1] < -40.0);
    assert!(!s.entities.contains_key(&tnt));
}

/// One chunk further than entities tick, scheduled ticks and block entities still go on
/// (`inBlockTickingRange`): gravel comes loose there and hangs in the air. Another chunk on, nothing does.
#[test]
fn blocks_tick_one_chunk_further_than_entities() {
    let mut s = sim("one-further");
    s.eng.tick_all = false;
    let d = s.s.simulation_distance;
    for (cx, cz) in (-1..=d + 3).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        s.world.get_block(cx * 16, 0, cz * 16);
    }
    let _p = join(&mut s, [0.5, -60.0, 0.5]);
    for c in [d, d + 1, d + 2] {
        s.set_block(c * 16 + 8, 100, 8, st("gravel", &[]), true);
        s.set_block(c * 16 + 8, -60, 12, st("hopper", &[]), true);
    }
    for _ in 0..25 {
        // (Blocks wait for what the disk says of a chunk's entities.)
        s.mob_store().wait_read();
        s.run_tick();
        // (Nothing goes on in a chunk before the entities there have been read.)
        s.mob_store().wait_read();
    }
    let block = |s: &Sim, c: i32| s.world.get_block(c * 16 + 8, 100, 8) == st("gravel", &[]);
    assert_eq!([d, d + 1, d + 2].map(|c| block(&s, c)), [false, false, true]);
    assert_eq!([d, d + 1, d + 2].map(|c| s.ticking.contains(&[c * 16 + 8, -60, 12])), [true, true, false]);
    let hangs = s.entities.values().find(|e| e.chunk().0 == d + 1).expect("the loose gravel");
    assert_eq!(hangs.pos[1], 100.0);
}

/// Past the simulation distance mobs stand still, but they are there: Java players see them as far as ever,
/// Bedrock players do not (as with Mojang's servers), and they count when new ones want to come. Two chunks
/// past all that they are put away.
#[test]
fn who_stands_still_far_out_is_there() {
    let mut s = sim("far-out");
    s.eng.tick_all = false;
    s.s.simulation_distance = 4;
    for (cx, cz) in (-1..=15).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        s.world.get_block(cx * 16, 0, cz * 16);
    }
    let (java, _a) = join(&mut s, [0.5, -60.0, 0.5]);
    let (bedrock, _b) = join(&mut s, [2.5, -60.0, 0.5]);
    s.players.get_mut(&bedrock).unwrap().snap.edition = crate::game::Edition::Bedrock;
    let cows = [3, 5, 6, 9, 11, 12, 14].map(|c| (c, s.summon("cow", [c as f64 * 16.0 + 8.0, -60.0, 0.5]).unwrap()));
    for _ in 0..12 {
        s.run_tick();
    }
    let which = |f: &dyn Fn(i32) -> bool| cows.iter().filter(|c| f(c.1)).map(|c| c.0).collect::<Vec<_>>();
    assert_eq!(which(&|id| s.mobs.list.contains_key(&id)), [3, 5, 6, 9, 11, 12]);
    assert_eq!(which(&|id| s.mobs.seen[&java].contains(&id)), [3, 5, 6, 9]);
    assert_eq!(which(&|id| s.mobs.seen[&bedrock].contains(&id)), [3, 5]);
    assert_eq!(which(&|id| s.mobs.list.get(&id).is_some_and(|m| m.age > 0)), [3]);
}

/// Monsters that stand still far out go when everybody is more than 128 blocks away, and those a player
/// teleports away from do not wait there. Named ones and animals do, and all of them if nobody is left in the world.
#[test]
fn monsters_do_not_wait_where_nobody_is() {
    let mut s = sim("nobody-there");
    s.eng.tick_all = false;
    s.s.simulation_distance = 4;
    for (cx, cz) in (-1..=12).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        s.world.get_block(cx * 16, 0, cz * 16);
    }
    let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    let mut put = |c: i32| {
        let ids = ["zombie", "zombie", "cow"].map(|ty| s.summon(ty, [c as f64 * 16.0 + 8.0, -60.0, 0.5]).unwrap());
        s.mobs.list.get_mut(&ids[1]).unwrap().persistent = true;
        ids
    };
    let (close, still, out) = (put(1), put(6), put(9));
    for _ in 0..10 {
        s.run_tick();
    }
    let there = |s: &Sim, ids: [i32; 3]| ids.map(|id| s.mobs.list.contains_key(&id));
    assert_eq!([close, still, out].map(|g| there(&s, g)), [[true; 3], [true; 3], [false, true, true]]);
    let away = |s: &mut Sim, x: f64| {
        s.players.get_mut(&p).unwrap().snap.pos.x = x;
        for _ in 0..10 {
            s.run_tick();
        }
    };
    let count = |s: &Sim, ty: &str| s.mobs.list.values().filter(|m| !m.removed && m.t.name == ty).count();
    away(&mut s, 50_000.5);
    assert_eq!((count(&s, "zombie"), count(&s, "cow")), (0, 0), "all are away");
    away(&mut s, 0.5);
    until(&mut s, "they are back", |s| count(s, "cow") == 3);
    assert_eq!(count(&s, "zombie"), 3, "the named ones");
}

/// Whoever stands where nothing ticks gets no shoves (they would add up till somebody comes near).
#[test]
fn nobody_shoves_those_who_stand_still_far_out() {
    let mut s = sim("still-far-out");
    s.eng.tick_all = false;
    s.s.simulation_distance = 2;
    for (cx, cz) in (-1..=6).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        s.world.get_block(cx * 16, 0, cz * 16);
    }
    let (_, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    // The end of the ticking land is at 48.
    let cow = |s: &mut Sim, x: f64| s.summon("cow", [x, -60.0, 0.5]).unwrap();
    let (awake, still) = (cow(&mut s, 47.7), cow(&mut s, 48.1));
    for _ in 0..20 {
        s.run_tick();
        s.mobs.list.get_mut(&awake).unwrap().pos = [47.7, -60.0, 0.5];
    }
    assert!(s.mobs.list[&awake].age > 0 && s.mobs.list[&still].age == 0);
    assert_eq!(s.mobs.list[&still].vel, [0.0; 3]);
    s.s.simulation_distance = 4;
    s.run_tick();
    s.run_tick();
    assert_ne!(s.mobs.list[&still].vel[0], 0.0, "now they do");
}

/// Mobs come up to eight chunks from a player also where nothing ticks, as far as the view goes, and stand still there.
#[test]
fn mobs_come_past_the_simulation_distance() {
    let mut s = sim("come-far-out");
    s.eng.tick_all = false;
    s.rules.set("spawn_mobs", 1);
    s.s.simulation_distance = 2;
    s.s.difficulty = 3;
    cmd(&mut s, "time set midnight");
    for (cx, cz) in (-7..=7).flat_map(|x| (-7..=7).map(move |z| (x, z))) {
        s.world.get_block(cx * 16, 0, cz * 16);
    }
    let (p, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    let far = |s: &Sim| s.mobs.list.values().filter(|m| m.pos[0].abs().max(m.pos[2].abs()) > 64.0).map(|m| m.age).collect::<Vec<_>>();
    until(&mut s, "some are far out", |s| far(s).len() > 3);
    assert!(far(&s).iter().all(|&age| age == 0));
}

/// What a full inventory leaves of `/give` is for that player alone.
#[test]
fn a_gift_is_for_its_player() {
    let mut s = sim("simple_gift");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, _rb) = join(&mut s, [1.0, -60.0, 0.5]);
    for i in 0..inventory::SIZE {
        s.players.get_mut(&a).unwrap().inv.set(i, ItemStack::new(1, 64));
    }
    let name = s.players[&a].snap.name.to_string();
    cmd(&mut s, &format!("give {name} stick 3"));
    let (&id, e) = s.entities.iter().next().expect("it drops");
    assert_eq!(e.owner(), Some(s.players[&a].snap.uuid));
    s.entities.get_mut(&id).unwrap().vel = [0.0; 3];
    s.tick_entities();
    assert!(s.entities.contains_key(&id), "nobody else takes it");
    s.players.get_mut(&a).unwrap().inv.set(5, ItemStack::EMPTY);
    s.tick_entities();
    assert!(!s.entities.contains_key(&id));
    assert!(!(0..inventory::SIZE).any(|i| s.players[&b].inv.slots[i].info().name == "stick"));
}

/// Oh Shiny: an item knows who threw it, and that player hears of the piglin that takes it.
#[test]
fn a_piglin_takes_gold_somebody_threw() {
    let mut s = sim("simple_thrower");
    s.rules.set("spawn_mobs", 0);
    let (p, _r) = join(&mut s, [0.5, -60.0, 0.5]);
    s.adv_join(p);
    let gold = super::redstone_tests::stack("gold_ingot", 1).id;
    s.toss(p, ItemStack::new(gold, 1));
    let (&id, e) = s.entities.iter().next().unwrap();
    assert_eq!(e.more.as_ref().unwrap().thrower, Some(s.players[&p].snap.uuid));
    let e = s.entities.get_mut(&id).unwrap();
    (e.pos, e.vel) = ([4.5, -60.0, 0.5], [0.0; 3]);
    s.players.get_mut(&p).unwrap().snap.pos.x = -8.5;
    cmd(&mut s, "summon piglin 4.5 -60 0.5 {IsImmuneToZombification:1b,CanPickUpLoot:1b,OnGround:1b}");
    let shiny = s.cmd.adv.tree.get("minecraft:nether/distract_piglin").unwrap();
    until(&mut s, "Oh Shiny", |s| s.cmd.adv.is_done(p, shiny));
}

/// A falling chest hands its block entity what it fell with.
#[test]
fn a_falling_chest_keeps_its_contents() {
    let mut s = sim("simple_chest");
    let _p = join(&mut s, [0.5, -60.0, 0.5]);
    cmd(&mut s, r#"summon falling_block 5.5 -59 5.5 {BlockState:"minecraft:chest",Time:1,TileEntityData:{Items:[{Slot:4b,id:"minecraft:apple",count:3}]}}"#);
    for _ in 0..20 {
        s.run_tick();
    }
    assert_eq!(s.bs([5, -60, 5]), st("chest", &[]));
    assert!(cmd(&mut s, "data get block 5 -60 5 Items").contains("minecraft:apple"));
}

/// `Entity.load` puts what the data leaves out back to its default.
#[test]
fn left_out_data_is_the_default() {
    let mut s = sim("simple_defaults");
    let _p = join(&mut s, [0.5, -60.0, 0.5]);
    cmd(&mut s, r#"summon falling_block 5 -50 5 {BlockState:"minecraft:anvil"}"#);
    cmd(&mut s, "summon tnt 6 -50 5");
    let out = saved(&s);
    let of = |id: &str| out.iter().map(|o| &o.1).find(|c| c.str("id") == Some(id)).unwrap();
    let anvil = of("minecraft:falling_block");
    assert_eq!((anvil.int("HurtEntities"), anvil.int("DropItem"), anvil.int("FallHurtMax")), (Some(1), Some(1), Some(40)));
    assert_eq!(of("minecraft:tnt").int("fuse"), Some(80));
    // Without an Item it is gone at once, though vanilla says otherwise.
    let there = s.entities.len();
    assert!(cmd(&mut s, "summon item 5 -50 5").contains("Summoned new Air"));
    assert_eq!(s.entities.len(), there);
}

/// `/save-all` right after something was put into land that has only just come, with its own entities still
/// on the disk or not even asked for: all of it is written, and nothing of it twice.
#[test]
fn a_save_waits_for_what_the_disk_still_has() {
    let mut s = sim("simple_soon");
    s.eng.tick_all = false;
    let _p = join(&mut s, [0.5, -60.0, 0.5]);
    s.rules.set("spawn_mobs", 0);
    s.world.get_block(4000, 0, 0);
    for n in 1..3 {
        cmd(&mut s, "forceload add 4000 0");
        assert!(!s.entities_loaded((250, 0)));
        cmd(&mut s, r#"summon item 4000.5 -60 0.5 {NoGravity:1b,Item:{id:"minecraft:stick"}}"#);
        s.save_mobs(false);
        assert!(s.entities_loaded((250, 0)) && s.entities.len() == n);
        s.mob_store().read(250, 0);
        s.mob_store().wait_read();
        let read = s.mob_store().take_loaded(|_| true);
        assert_eq!(read[0].entities.iter().filter(|e| e.str("id") == Some("minecraft:item")).count(), n);
        cmd(&mut s, "forceload remove 4000 0");
        until(&mut s, "they are put away", |s| s.entities.is_empty());
    }
}

/// A chunk left and wanted again while the disk is still busy with the first time it was
/// read: what was put away in between must not be lost.
#[test]
fn a_slow_disk_loses_nothing() {
    let mut s = sim("simple_slow");
    s.eng.tick_all = false;
    let _p = join(&mut s, [0.5, -60.0, 0.5]);
    s.world.get_block(4000, 0, 0);
    let run = |s: &mut Sim, n: usize| (0..n).for_each(|_| s.run_tick());
    run(&mut s, 1);
    let disk = s.mob_store().stall();
    cmd(&mut s, "forceload add 4000 0");
    run(&mut s, 6);
    cmd(&mut s, r#"summon item 4000.5 -60 0.5 {Item:{id:"minecraft:stick"}}"#);
    cmd(&mut s, "summon cow 4004.5 -60 0.5 {NoAI:1b,Tags:[\"mine\"]}");
    // Other animals may come with the fresh chunk.
    let cows = |s: &Sim| s.mobs.list.values().filter(|m| m.tags.has("mine")).count();
    cmd(&mut s, "forceload remove 4000 0");
    run(&mut s, 6);
    assert!(s.entities.is_empty() && cows(&s) == 0, "put away");
    cmd(&mut s, "forceload add 4000 0");
    run(&mut s, 6);
    drop(disk);
    until(&mut s, "they come back", |s| s.entities.len() == 1 && cows(s) == 1);
}

/// `/execute summon`: the rest of the command runs as the new entity, where the source stood.
/// It is no fork, so what goes wrong is told.
#[test]
fn execute_summon_goes_on_as_the_new_entity() {
    let mut s = sim("execute_summon");
    s.rules.set("spawn_mobs", 0);
    assert_eq!(cmd(&mut s, "execute positioned 3 -60 3 summon pig run data get entity @s Pos"), "Pig has the following entity data: [3.5d, -60.0d, 3.5d]");
    cmd(&mut s, "execute summon marker run tag @s add made");
    assert_eq!(cmd(&mut s, "execute if entity @e[tag=made,type=marker]"), "Test passed. Count: 1");
    assert_eq!(cmd(&mut s, "execute positioned 0 1000000000 0 summon pig run say hi"), "Invalid position for summon");
    assert_eq!(cmd(&mut s, "execute summon player run say hi"), "Can't summon entity of type minecraft:player");
}

/// Of all armour only what players wear (and what horses and wolves have on) wears down
/// when its wearer is hurt; elytra do not, nor does netherite in fire.
#[test]
fn whose_armour_wears_down() {
    let mut s = sim("armour_wear");
    let (_, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    cmd(&mut s, "gamerule spawn_mobs false");
    cmd(&mut s, "summon zombie 3 -60 3 {Tags:[t],Health:20f,equipment:{chest:{id:iron_chestplate},head:{id:iron_helmet}}}");
    cmd(&mut s, "damage @e[tag=t,limit=1] 8 mob_attack");
    cmd(&mut s, "damage @e[tag=t,limit=1] 9 falling_anvil");
    assert!(!cmd(&mut s, "data get entity @e[tag=t,limit=1] equipment").contains("damage"));
    let worn = |s: &mut Sim, item: &str, hurt: &str| {
        cmd(s, &format!("item replace entity p1000 armor.chest with {item}"));
        let p = s.players.values_mut().next().unwrap();
        (p.invulnerable, p.health) = (0, 20.0);
        cmd(s, &format!("damage p1000 {hurt}"));
        s.players.values().next().unwrap().inv.slots[inventory::CHEST].damage()
    };
    assert_eq!(worn(&mut s, "iron_chestplate", "9 mob_attack"), 2);
    assert_eq!(worn(&mut s, "iron_chestplate", "1 mob_attack"), 1);
    assert_eq!(worn(&mut s, "iron_chestplate", "9 magic"), 0);
    assert_eq!(worn(&mut s, "elytra", "9 mob_attack"), 0);
    assert_eq!(worn(&mut s, "netherite_chestplate", "9 lava"), 0);
    assert_eq!(worn(&mut s, "netherite_chestplate", "9 mob_attack"), 2);
    assert_eq!(worn(&mut s, "netherite_chestplate[equippable={slot:chest,damage_on_hurt:false}]", "9 mob_attack"), 0);
}

/// `/enchant` is for whatever lives and holds something, not for players alone.
#[test]
fn enchant_works_on_mobs() {
    let mut s = sim("enchant_mobs");
    cmd(&mut s, "summon zombie 3 -60 3 {Tags:[t],NoAI:1b,equipment:{mainhand:{id:iron_sword}}}");
    cmd(&mut s, "summon pig 5 -60 3 {Tags:[p],NoAI:1b}");
    assert_eq!(cmd(&mut s, "enchant @e[tag=t] sharpness 3"), "Applied enchantment Sharpness III to Zombie's item");
    assert_eq!(cmd(&mut s, "data get entity @e[tag=t,limit=1] equipment.mainhand.components"), "Zombie has the following entity data: {\"minecraft:enchantments\": {\"minecraft:sharpness\": 3}}");
    assert_eq!(cmd(&mut s, "enchant @e[tag=t] smite"), "Iron Sword cannot support that enchantment");
    assert_eq!(cmd(&mut s, "enchant @e[tag=p] smite"), "Pig is not holding any item");
    cmd(&mut s, "summon marker 5 -60 3 {Tags:[m]}");
    assert_eq!(cmd(&mut s, "enchant @e[tag=m] smite"), "Marker is not a valid entity for this command");
}

/// `ChunkMap.updatePlayerStatus`: around somebody who stays on the death screen the world stands
/// still once the body is gone, so what they dropped does not vanish meanwhile.
#[test]
fn what_the_dead_dropped_waits_for_them() {
    let mut s = sim("dead-drops-wait");
    s.eng.tick_all = false;
    for (cx, cz) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        s.world.get_block(cx * 16, 0, cz * 16);
    }
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let item = s.spawn_entity([3.5, -60.0, 0.5], [0.0; 3], Body::Item { stack: ItemStack::new(1, 1), pickup_delay: 32767 });
    assert_eq!(s.ticking_entities(), [item]);
    let p = s.players.get_mut(&id).unwrap();
    (p.dead, p.death_ticks) = (true, 19);
    assert_eq!(s.ticking_entities(), [item]);
    s.players.get_mut(&id).unwrap().death_ticks = 20;
    assert!(s.ticking_entities().is_empty());
    assert!(!s.chunk_ticks(crate::world::ChunkPos { x: 0, z: 0 }));
}

/// `/summon`, `/setblock` and `/data` read what was typed and write it their own way; what is no
/// such thing is gone.
#[test]
fn typed_data_is_written_as_vanilla_writes_it() {
    let mut s = sim("typed_data");
    join(&mut s, [8.5, -60.0, 8.5]);
    let get = |s: &mut Sim, what: &str| cmd(s, &format!("data get {what}"));
    cmd(&mut s, r##"summon pig 4.5 -60 4.5 {Tags:["p"],CustomName:{text:"a",color:"#ff00aa"},Passengers:[{id:"minecraft:cow",Tags:["c"],CustomName:{text:"b"}}]}"##);
    assert!(get(&mut s, "entity @e[tag=p,limit=1] CustomName").contains("#FF00AA"));
    assert!(get(&mut s, "entity @e[tag=c,limit=1] CustomName").ends_with(r#""b""#));
    cmd(&mut s, r##"setblock 5 -60 5 chest{CustomName:{text:"a",color:"#ff00aa"}}"##);
    assert!(get(&mut s, "block 5 -60 5 CustomName").contains("#FF00AA"));
    cmd(&mut s, r#"setblock 6 -60 5 decorated_pot{sherds:["minecraft:brick"]}"#);
    assert!(!get(&mut s, "block 6 -60 5").contains("sherds"));
    cmd(&mut s, r#"setblock 6 -60 6 decorated_pot{sherds:{front:"minecraft:angler_pottery_sherd"}}"#);
    assert!(get(&mut s, "block 6 -60 6").contains("angler_pottery_sherd"));
    // A zombie villager on its way to be cured is strong, and weak no more.
    cmd(&mut s, r#"summon zombie_villager 7.5 -60 4.5 {Tags:["z"],ConversionTime:900,active_effects:[{id:"minecraft:weakness",duration:99}]}"#);
    let z = get(&mut s, "entity @e[tag=z,limit=1]");
    assert!(z.contains("effect.strength") && !z.contains("weakness"), "{z}");
}
