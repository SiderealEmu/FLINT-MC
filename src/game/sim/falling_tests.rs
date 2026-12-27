//! Falling blocks on the flat test world (grass top at y = -61, so blocks land at -60).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::update::*;
use super::*;

fn name_at(s: &Sim, p: P) -> &'static str {
    registry().block_of(s.bs(p)).name
}

/// Game ticks as `run_tick` orders them: block ticks, then entities, then block entities.
pub(super) fn step(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick_level();
        s.tick_entities();
        s.tick_pistons();
    }
}

fn falling_count(s: &Sim) -> usize {
    s.entities.values().filter(|e| matches!(e.body, Body::Falling(_))).count()
}

fn items(s: &Sim, name: &str) -> u32 {
    let id = crate::data::items::item_id(name).unwrap();
    s.entities
        .values()
        .filter_map(|e| match &e.body {
            Body::Item { stack, .. } if stack.id == id => Some(stack.count as u32),
            _ => None,
        })
        .sum()
}

#[test]
fn sand_falls_and_stacks() {
    let mut s = sim("fall_stack");
    s.command_setblock([0, -50, 0], "stone");
    for y in -49..=-47 {
        s.command_setblock([0, y, 0], if y == -48 { "gravel" } else { "sand" });
    }
    step(&mut s, 5);
    assert_eq!(falling_count(&s), 0, "held up by the stone");
    s.command_setblock([0, -50, 0], "air");
    step(&mut s, 2);
    assert_eq!(name_at(&s, [0, -49, 0]), "air", "the bottom block left its place");
    assert!(falling_count(&s) >= 1);
    step(&mut s, 60);
    assert_eq!(falling_count(&s), 0, "all landed");
    let col: Vec<_> = (-60..=-58).map(|y| name_at(&s, [0, y, 0])).collect();
    assert_eq!(col, ["sand", "gravel", "sand"], "the column lands in the same order");
    assert_eq!(name_at(&s, [0, -57, 0]), "air");
}

#[test]
fn sand_breaks_on_a_torch_and_drops() {
    let mut s = sim("fall_torch");
    s.command_setblock([0, -60, 0], "torch");
    s.command_setblock([0, -56, 0], "sand");
    step(&mut s, 40);
    assert_eq!(falling_count(&s), 0);
    assert_eq!(name_at(&s, [0, -60, 0]), "torch", "torches are not replaced");
    assert_eq!(items(&s, "sand"), 1, "the sand dropped as an item");
    // A short grass plant is replaced instead.
    s.command_setblock([3, -60, 0], "short_grass");
    s.command_setblock([3, -56, 0], "sand");
    step(&mut s, 40);
    assert_eq!(name_at(&s, [3, -60, 0]), "sand");
}

#[test]
fn concrete_powder_sets_in_water() {
    let mut s = sim("fall_concrete");
    for d in [NORTH, SOUTH, WEST, EAST] {
        s.command_setblock(rel([0, -60, 0], d), "stone");
    }
    s.command_setblock([0, -60, 0], "water");
    s.command_setblock([0, -54, 0], "red_concrete_powder");
    step(&mut s, 40);
    assert_eq!(name_at(&s, [0, -60, 0]), "red_concrete", "landed in the water and set");
    // Placed next to water it sets at once.
    let c = place::Ctx { x: 1, y: -61, z: 0, face: UP, cursor: [0.5; 3], yaw: 0.0, pitch: 60.0, sneaking: false, from: None };
    let powder = registry().block("blue_concrete_powder").unwrap().default;
    let changes = place::place(&s.world, &c, powder, crate::data::items::NONE, "blue_concrete_powder");
    assert!(changes.is_none(), "stone is in the way at [1,-60,0]");
    s.command_setblock([0, -59, 2], "stone");
    s.command_setblock([0, -60, 2], "water");
    let c = place::Ctx { x: 1, y: -61, z: 2, face: UP, cursor: [0.5; 3], yaw: 0.0, pitch: 60.0, sneaking: false, from: None };
    let changes = place::place(&s.world, &c, powder, crate::data::items::NONE, "blue_concrete_powder").unwrap();
    assert_eq!(registry().block_of(changes[0].3).name, "blue_concrete");
    // Powder that gets water beside it later sets too.
    s.command_setblock([5, -60, 0], "white_concrete_powder");
    s.command_setblock([6, -60, 0], "water");
    assert_eq!(name_at(&s, [5, -60, 0]), "white_concrete");
}

#[test]
fn anvils_hurt_what_they_land_on() {
    let mut s = sim("fall_anvil");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().gamemode = 0;
    s.command_setblock([0, -55, 0], "anvil");
    step(&mut s, 30);
    assert_eq!(falling_count(&s), 0);
    assert!(name_at(&s, [0, -60, 0]).ends_with("anvil"), "landed: {}", name_at(&s, [0, -60, 0]));
    // Five blocks: ceil(5 - 1) = 4 (or 5 with rounding) times 2 damage.
    let h = s.players[&id].health;
    assert!(h == 12.0 || h == 10.0, "health {h}");
    // A helmet takes a quarter off and wears down.
    s.command_setblock([0, -60, 0], "air");
    let (id2, _rx2) = join(&mut s, [3.5, -60.0, 0.5]);
    s.players.get_mut(&id2).unwrap().gamemode = 0;
    let helmet = crate::data::items::item_id("leather_helmet").unwrap();
    s.players.get_mut(&id2).unwrap().inv.set(inventory::HEAD, ItemStack::new(helmet, 1));
    s.command_setblock([3, -55, 0], "anvil");
    step(&mut s, 30);
    let p = &s.players[&id2];
    assert!(p.inv.slots[inventory::HEAD].damage() > 0, "the helmet wore down");
    assert!(p.health > 12.0 && p.health < 20.0, "less damage with a helmet: {}", p.health);
    // Creative players are not hurt.
    let (id3, _rx3) = join(&mut s, [6.5, -60.0, 0.5]);
    s.players.get_mut(&id3).unwrap().gamemode = 1;
    s.command_setblock([6, -55, 0], "anvil");
    step(&mut s, 30);
    assert_eq!(s.players[&id3].health, 20.0);
}

#[test]
fn anvils_chip_and_break() {
    assert_eq!(falling::Fb::Anvil, falling::fallable(registry().block("damaged_anvil").unwrap().default).unwrap());
    let mut s = sim("fall_chip");
    fastrand::seed(3);
    // A long fall chips an anvil most of the time: 0.05 + 19 * 0.05 = 100%.
    s.command_setblock([0, -40, 0], "anvil[facing=east]");
    step(&mut s, 60);
    assert_eq!(name_at(&s, [0, -60, 0]), "chipped_anvil");
    assert_eq!(s.prop([0, -60, 0], "facing"), "east", "keeps its facing");
    s.command_setblock([2, -40, 0], "damaged_anvil");
    step(&mut s, 60);
    assert_eq!(name_at(&s, [2, -60, 0]), "air", "a damaged anvil breaks");
    assert_eq!(items(&s, "damaged_anvil"), 0, "and drops nothing");
}

#[test]
fn falling_stalactites_shatter() {
    let mut s = sim("fall_stalactite");
    s.command_setblock([0, -50, 0], "stone");
    s.command_setblock([0, -51, 0], "pointed_dripstone[vertical_direction=down,thickness=frustum]");
    s.command_setblock([0, -52, 0], "pointed_dripstone[vertical_direction=down,thickness=tip]");
    s.command_setblock([0, -50, 0], "air");
    step(&mut s, 4);
    assert!(falling_count(&s) >= 1, "it falls");
    step(&mut s, 40);
    assert_eq!(falling_count(&s), 0);
    assert!((-60..=-50).all(|y| name_at(&s, [0, y, 0]) == "air"), "a stalactite can't stand on the floor");
    assert_eq!(items(&s, "pointed_dripstone"), 2, "both pieces drop");
}

#[test]
fn suspicious_sand_crumbles() {
    let mut s = sim("fall_sus");
    s.command_setblock([0, -55, 0], "suspicious_sand");
    step(&mut s, 30);
    assert_eq!(falling_count(&s), 0);
    assert_eq!(name_at(&s, [0, -60, 0]), "air");
    assert_eq!(items(&s, "suspicious_sand"), 0);
}

#[test]
fn dragon_eggs_wait_five_ticks() {
    let mut s = sim("fall_egg");
    s.command_setblock([0, -55, 0], "dragon_egg");
    step(&mut s, 4);
    assert_eq!(name_at(&s, [0, -55, 0]), "dragon_egg");
    step(&mut s, 1);
    assert_eq!(name_at(&s, [0, -55, 0]), "air");
    step(&mut s, 30);
    assert_eq!(name_at(&s, [0, -60, 0]), "dragon_egg");
}

/// `/summon` with NoGravity: falling blocks, TNT, items and orbs hang where they are
/// (vanilla `Entity.applyGravity` adds nothing), the flag is saved, and 26.x block states
/// are a name or {id, properties} (an old `Name` is read as nothing: sand, like vanilla).
#[test]
fn no_gravity_entities_stay_put() {
    let mut s = sim("fall_nogravity");
    let run = |s: &mut Sim, line: &str| s.console_command(line, false).join("\n");
    run(&mut s, "summon falling_block 3.5 -55 3.5 {NoGravity:1b,BlockState:\"minecraft:stone\",Tags:[\"a\"]}");
    run(&mut s, "summon falling_block 5.5 -55 3.5 {BlockState:{id:\"minecraft:oak_log\",properties:{axis:\"x\"}},Tags:[\"b\"]}");
    run(&mut s, "summon falling_block 7.5 -55 3.5 {NoGravity:1b,BlockState:{Name:\"minecraft:stone\"},Tags:[\"c\"]}");
    run(&mut s, "summon tnt 9.5 -55 3.5 {NoGravity:1b,fuse:200,Tags:[\"d\"]}");
    run(&mut s, "summon item 11.5 -55 3.5 {NoGravity:1b,Item:{id:\"minecraft:stick\"},Tags:[\"e\"]}");
    run(&mut s, "summon experience_orb 13.5 -55 3.5 {NoGravity:1b,Tags:[\"f\"]}");
    step(&mut s, 40);
    for tag in ["a", "c", "d", "e", "f"] {
        let y = run(&mut s, &format!("data get entity @e[tag={tag},limit=1] Pos[1]"));
        assert!(y.ends_with("-55.0d"), "{tag} hangs: {y}");
        assert!(run(&mut s, &format!("data get entity @e[tag={tag},limit=1] NoGravity")).ends_with("1b"), "{tag} keeps the flag");
    }
    assert!(run(&mut s, "data get entity @e[tag=c,limit=1] BlockState").ends_with("\"minecraft:sand\""));
    assert!(run(&mut s, "data get entity @e[tag=a,limit=1] BlockState").ends_with("\"minecraft:stone\""));
    // The log without NoGravity fell and landed with its properties.
    assert_eq!(name_at(&s, [5, -60, 3]), "oak_log");
    assert_eq!(registry().prop(s.bs([5, -60, 3]), "axis"), Some("x"));
    // Taking the flag away lets it fall.
    run(&mut s, "data merge entity @e[tag=a,limit=1] {NoGravity:0b}");
    step(&mut s, 40);
    assert_eq!(name_at(&s, [3, -60, 3]), "stone");
}

/// `bedrock_diff run -only events`: what falls and finds no place, or falls into water, says so on
/// Bedrock; Java hears of anvils and dripstone only.
#[test]
fn what_is_heard_of_a_fall() {
    let heard = |what: &str, on: &str| {
        let mut s = sim("fall_heard");
        let (_, mut rx) = join(&mut s, [3.5, -60.0, 3.5]);
        s.command_setblock([0, -60, 0], on);
        // (Its fall may chip an anvil.)
        let bits = ["chipped_anvil", what].map(|b| {
            s.command_setblock([0, -57, 0], b);
            crate::data::java_to_bedrock()[s.bs([0, -57, 0]) as usize] as i32
        });
        while rx.try_recv().is_ok() {}
        step(&mut s, 30);
        let (mut java, mut bedrock) = (Vec::new(), Vec::new());
        while let Ok(e) = rx.try_recv() {
            match *e {
                Event::LevelEvent { java: j, bedrock: b, data, .. } => {
                    java.extend((j != 0).then_some((j, data)));
                    bedrock.extend((b != 0).then_some((b, bits.contains(&data))));
                }
                Event::BedrockLevelEvent { id, data, .. } => bedrock.push((id, bits.contains(&data))),
                Event::LevelSound { name: "splash", entity, .. } => assert_eq!(entity, "minecraft:falling_block"),
                _ => {}
            }
        }
        (java, bedrock)
    };
    assert_eq!(heard("sand", "torch"), (vec![], vec![(2001, true)]));
    assert_eq!(heard("sand", "air"), (vec![], vec![]));
    assert_eq!(heard("anvil", "torch"), (vec![(1029, 0)], vec![(2001, true)]));
    assert_eq!(heard("anvil", "air"), (vec![(1031, 0)], vec![(1022, false)]));
    assert_eq!(heard("pointed_dripstone[vertical_direction=down]", "air"), (vec![(1045, 0)], vec![(2021, true), (1064, true)]));
    assert_eq!(heard("sand", "water"), (vec![], vec![]));
}

/// Whoever watches sand fall is told of each block once, and has it again before it stops falling.
#[test]
fn many_blocks_falling_are_told_once_and_in_order() {
    let mut s = sim("fall_told");
    let (_, mut near) = join(&mut s, [8.5, -40.0, 8.5]);
    let (late, mut far) = join(&mut s, [8.5, -40.0, 8.5]);
    s.players.get_mut(&late).unwrap().snap.pos.x = 5000.0;
    for x in 0..16 {
        for z in 0..16 {
            s.command_setblock([x, -52, z], "stone");
            s.command_setblock([x, -51, z], "sand");
        }
    }
    s.send_block_changes();
    step(&mut s, 3);
    for rx in [&mut near, &mut far] {
        while rx.try_recv().is_ok() {}
    }
    for x in 0..16 {
        for z in 0..16 {
            s.command_setblock([x, -52, z], "air");
        }
    }
    let mut seen = Vec::new();
    for tick in 0..40 {
        s.tick += 1;
        step(&mut s, 1);
        if tick == 6 {
            // One who comes near later sees those that are in the air then.
            s.players.get_mut(&late).unwrap().snap.pos.x = 8.5;
        }
        s.track_entities();
        s.flush();
        for shown in s.mobs.seen_entities.values() {
            assert!(shown.is_sorted_by(|a, b| a < b), "{shown:?}");
        }
        seen.push(falling_count(&s));
    }
    assert!(seen.contains(&256) && seen.last() == Some(&0), "{seen:?}");
    for rx in [&mut near, &mut far] {
        let (mut there, mut told, mut landed) = (std::collections::BTreeSet::new(), 0, 0);
        let mut blocks = std::collections::HashMap::new();
        let (mut began, mut ended) = (0, 0);
        while let Ok(ev) = rx.try_recv() {
            match &*ev {
                Event::BedrockFalls(l) => l.iter().for_each(|f| {
                    assert!(!f.landed || there.contains(&f.id));
                    *if f.landed { &mut ended } else { &mut began } += 1;
                }),
                Event::EntitySpawned(e) => {
                    assert!(there.insert(e.id), "{} came twice", e.id);
                    told += 1;
                }
                Event::BlockChanged { x, y, z, state, .. } => drop(blocks.insert([*x, *y, *z], *state)),
                Event::BlocksChanged(c) => blocks.extend(c.blocks.iter().map(|b| (c.pos(b.0), b.1))),
                Event::ManyBlocks(m) => blocks.extend(m.sections.iter().flat_map(|c| c.blocks.iter().map(|b| (c.pos(b.0), b.1)))),
                Event::FallsLanded(l) => l.iter().for_each(|l| {
                    assert!(there.contains(&l.id));
                    assert_eq!(blocks.get(&l.at), Some(&l.state), "the block comes first");
                    landed += 1;
                }),
                Event::EntitiesRemoved(l) => l.iter().for_each(|id| assert!(there.remove(id))),
                _ => {}
            }
        }
        assert_eq!((told, landed, there.len()), (256, 256, 0));
        assert_eq!((began, ended), (256, 256));
    }
}
