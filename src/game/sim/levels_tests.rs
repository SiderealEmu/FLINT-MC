//! Players in several dimensions at once (levels.rs).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::*;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn changes(evs: &[Arc<Event>]) -> Vec<(Dim, bool)> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::ChangeDimension(c) => Some((c.dim, c.why == crate::game::Crossing::Rebirth)),
            _ => None,
        })
        .collect()
}

fn block_changes(evs: &[Arc<Event>]) -> usize {
    evs.iter().filter(|e| matches!(***e, Event::BlockChanged { .. })).count()
}

#[test]
fn a_java_client_keeps_a_players_attributes_on_a_journey() {
    use crate::game::attribute as attr;
    let mut t = sim("dims-attributes");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, _rb) = join(&mut t, [2.5, -60.0, 0.5]);
    t.run_tick();
    let told = |t: &mut TestSim, rx: &mut Rx| -> Vec<u8> {
        t.run_tick();
        t.run_tick();
        drain(rx).iter().filter_map(|e| if let Event::Attributes { id, list, .. } = &**e { (*id == a).then_some(list) } else { None }).flatten().map(|l| l.id).collect()
    };
    let nether = |x: f64| Pos { x, y: 70.0, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: false };
    told(&mut t, &mut ra);
    t.change_dimension(a, Dim::Nether, nether(8.5), false);
    assert!(told(&mut t, &mut ra).is_empty());
    // What changed just before they went is told there.
    t.enter(Dim::Nether);
    t.console_command(&format!("attribute p{a} armor base set 3"), false);
    t.change_dimension(a, Dim::Overworld, Pos { x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: true }, false);
    assert_eq!(told(&mut t, &mut ra), [attr::ARMOR]);
    assert!(t.players.get(&b).is_some());
}

#[test]
fn players_in_two_dimensions() {
    let mut t = sim("dims");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut t, [2.5, -60.0, 0.5]);
    t.track_players();
    drain(&mut ra);
    drain(&mut rb);

    // `a` goes to the Nether.
    t.change_dimension(a, Dim::Nether, Pos { x: 8.5, y: 70.0, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    let ea = drain(&mut ra);
    assert_eq!(changes(&ea), vec![(Dim::Nether, false)], "the traveller's client changes dimension");
    let Some(Event::ChangeDimension(c)) = ea.iter().map(|e| &**e).find(|e| matches!(e, Event::ChangeDimension(_))) else { unreachable!() };
    assert_eq!(c.world.dim(), Dim::Nether, "chunks now come from the Nether's world");
    let eb = drain(&mut rb);
    assert!(eb.iter().any(|e| matches!(&**e, Event::PlayersHidden(l) if l[..] == [a])), "others lose the player's body");
    assert_eq!(t.players[&a].snap.dim, Dim::Nether);

    // Each level only sees its own players; everyone is still online.
    t.enter(Dim::Overworld);
    assert_eq!(t.players.keys().copied().collect::<Vec<_>>(), vec![b]);
    assert_eq!(t.players.total(), 2);
    t.enter(Dim::Nether);
    assert_eq!(t.players.keys().copied().collect::<Vec<_>>(), vec![a]);

    // A block change in the Nether reaches only the player there, and goes into the
    // Nether's world, not the overworld's.
    t.set_block_flags([8, 64, 8], st("netherrack", &[]), 3);
    t.flush();
    assert_eq!(block_changes(&drain(&mut ra)), 1);
    assert_eq!(block_changes(&drain(&mut rb)), 0);
    assert_eq!(t.worlds.get(Dim::Nether).get_block(8, 64, 8), st("netherrack", &[]));
    assert_eq!(t.worlds.overworld.get_block(8, 64, 8), ids::AIR);

    // Chat reaches every dimension.
    t.broadcast(Event::Chat("hi".into()));
    assert!(drain(&mut ra).iter().any(|e| matches!(**e, Event::Chat(_))));
    assert!(drain(&mut rb).iter().any(|e| matches!(**e, Event::Chat(_))));

    // `execute in` runs in another dimension; `/tp` from there brings `b` along.
    let out = t.console_command("execute in minecraft:the_nether run setblock 1 64 1 minecraft:glowstone", false);
    assert!(out.iter().any(|l| l.contains("Changed the block")), "{out:?}");
    assert_eq!(t.worlds.get(Dim::Nether).get_block(1, 64, 1), st("glowstone", &[]));
    assert_eq!(t.worlds.overworld.get_block(1, 64, 1), ids::AIR);
    t.console_command(&format!("execute in minecraft:the_nether run tp p{b} 3.5 65 3.5"), false);
    assert_eq!(changes(&drain(&mut rb)), vec![(Dim::Nether, false)]);
    assert_eq!(t.players[&b].snap.dim, Dim::Nether);
    // `a` sees `b` arrive.
    assert!(drain(&mut ra).iter().any(|e| matches!(&**e, Event::PlayerShown(p, _) if p.id == b && p.dim == Dim::Nether)));
    // Selectors without a position see every dimension; the console's `/tp` (overworld)
    // brings a player back.
    t.console_command(&format!("tp p{a} 0.5 -60 0.5"), false);
    assert_eq!(changes(&drain(&mut ra)), vec![(Dim::Overworld, false)]);
    let out = t.console_command("execute if entity @a[name=p1000]", false);
    assert!(out.iter().any(|l| l.contains("passed")), "{out:?}");

    // Saved with its dimension, and a player who dies in the Nether respawns in the overworld.
    assert_eq!(t.players[&b].to_nbt().str("Dimension"), Some("minecraft:the_nether"));
    t.enter(Dim::Nether);
    t.players.get_mut(&b).unwrap().dead = true;
    t.respawn(b);
    assert_eq!(changes(&drain(&mut rb)), vec![(Dim::Overworld, true)]);
    assert_eq!(t.players[&b].snap.dim, Dim::Overworld);
    t.enter(Dim::Nether);
    assert_eq!(t.players.keys().count(), 0, "the Nether is empty again");

    // Ticking every level with players in different ones works.
    t.change_dimension(a, Dim::End, Pos { x: 100.5, y: 49.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: true }, false);
    for _ in 0..3 {
        t.run_tick();
    }
    assert_eq!(t.worlds.get(Dim::End).game_time(), t.worlds.overworld.game_time(), "the End follows the overworld's game time");
}

#[test]
fn a_new_skin_reaches_every_dimension() {
    let mut t = sim("skins");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut t, [2.5, -60.0, 0.5]);
    t.change_dimension(b, Dim::Nether, Pos { x: 8.5, y: 70.0, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    t.enter(Dim::Overworld);
    drain(&mut ra);
    drain(&mut rb);

    // The Bedrock form of a skin: others on Bedrock are told, Java players need not be.
    let skin = crate::bedrock::skin::SkinData::new(b"pixels");
    t.skin_ready(a, Some(skin.clone()), None);
    t.flush();
    let seen = |evs: Vec<Arc<Event>>| -> Vec<(bool, bool)> {
        evs.iter()
            .filter_map(|e| match &**e {
                Event::PlayerSkin { player, java, bedrock, .. } if player.id == a => Some((*java, *bedrock)),
                _ => None,
            })
            .collect()
    };
    assert_eq!(seen(drain(&mut rb)), vec![(false, true)], "a player in the Nether hears about it too");
    assert_eq!(seen(drain(&mut ra)), vec![(false, true)]);
    assert_eq!(t.players[&a].snap.skin.as_ref(), Some(&skin), "later joiners get the new skin");

    // The signed Java form arrives later and leaves the Bedrock form alone.
    let signed: Arc<[crate::java::auth::Property]> = Arc::new([crate::java::auth::Property { name: "textures".into(), value: "v".into(), signature: Some("s".into()) }]);
    t.skin_ready(a, None, Some(signed));
    t.flush();
    assert_eq!(seen(drain(&mut rb)), vec![(true, false)]);
    assert_eq!(t.players[&a].snap.properties.len(), 1);
    assert_eq!(t.players[&a].snap.skin.as_ref(), Some(&skin));

    // Someone who left in the meantime is simply skipped.
    t.skin_ready(9999, Some(skin), None);
    t.flush();
    assert!(seen(drain(&mut rb)).is_empty());
}

/// Bedrock keeps the water of a wet block in a second block layer, so a block change says
/// whether that layer has to be sent too (`Event::BlockChanged::layer`): whenever water was
/// or is in the spot inside or under another block, and never for dry changes or for water
/// that only flows.
#[test]
fn block_changes_say_when_water_is_involved() {
    let mut t = sim("water_layer");
    let (_a, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    const AT: [i32; 3] = [4, -61, 4];
    let mut change = |t: &mut super::redstone_tests::TestSim, state: u16| -> bool {
        // Without neighbour updates: only this block changes.
        t.set_block_flags(AT, state, 2);
        t.flush();
        let evs = drain(&mut rx);
        let mut layers = evs.iter().filter_map(|e| match **e {
            Event::BlockChanged { x, y, z, state: s, layer } if [x, y, z] == AT => Some((s, layer)),
            _ => None,
        });
        let (s, layer) = layers.next().expect("the change is sent");
        assert_eq!(s, state);
        assert!(layers.next().is_none(), "once");
        layer
    };
    let water = crate::data::generated::WATER;
    assert!(!change(&mut t, st("stone", &[])), "dry land: grass to stone");
    assert!(!change(&mut t, water), "stone to water: water is one block");
    assert!(!change(&mut t, st("water", &[("level", "3")])), "water changing level");
    assert!(change(&mut t, st("kelp", &[])), "kelp in the water: the water moves to the second layer");
    assert!(change(&mut t, st("kelp", &[("age", "3")])), "the kelp changes: it still holds water");
    assert!(change(&mut t, water), "the kelp breaks: the second layer empties");
    assert!(change(&mut t, st("oak_fence_gate", &[])), "a dry block into water: a Bedrock client may have kept the water");
    assert!(!change(&mut t, st("stone", &[])), "dry to dry again");
    assert!(change(&mut t, st("oak_slab", &[("waterlogged", "true")])), "a waterlogged block appears");
    assert!(change(&mut t, st("stone", &[])), "and is replaced by a dry one");
    for wet in [st("seagrass", &[]), st("tall_seagrass", &[("half", "upper")]), st("bubble_column", &[("drag", "true")])] {
        assert!(change(&mut t, wet));
    }
}

/// Vanilla `findEntities`: selectors without a position look in every level, and commands
/// act on each entity in its own level (commands thread).
#[test]
fn selectors_reach_entities_in_every_level() {
    let mut t = sim("dims-select");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.change_dimension(a, Dim::Nether, Pos { x: 8.5, y: 70.0, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    let run = |t: &mut Sim, line: &str| t.console_command(line, false).join("\n");
    run(&mut t, "execute in minecraft:the_nether run summon zombie 8.5 70 8.5 {NoAI:1b,Tags:[\"nz\"]}");
    run(&mut t, "execute in minecraft:the_nether run summon item 9.5 70 8.5 {NoGravity:1b,Item:{id:\"minecraft:stick\"},Tags:[\"ni\"]}");
    run(&mut t, "summon pig 0.5 -60 0.5 {NoAI:1b,Tags:[\"op\"]}");
    t.enter(Dim::Nether);
    let zombie = t.mobs.list.iter().find(|(_, m)| m.tags.iter().any(|x| x == "nz")).map(|(id, _)| *id).expect("the zombie is in the Nether");
    let item = t.entities.keys().copied().next().expect("the item is in the Nether");
    t.enter(Dim::Overworld);
    assert_eq!(t.ent_level(zombie), Some(Dim::Nether));

    // From the console (overworld) the zombie is found; with a distance the selector keeps
    // to the overworld.
    assert!(run(&mut t, "execute if entity @e[tag=nz]").contains("passed"));
    assert!(!run(&mut t, "execute if entity @e[tag=nz,distance=0..]").contains("passed"));
    assert_eq!(run(&mut t, "tag @e[tag=nz] add found"), "Added tag 'found' to Zombie");
    assert!(run(&mut t, "data get entity @e[tag=nz,limit=1] Tags").contains("\"found\""));
    assert_eq!(run(&mut t, "effect give @e[tag=nz] minecraft:speed"), "Applied 1 effect(s) to Zombie");
    // `execute as` keeps the source's level, `@s` still finds the entity; `at` takes its level.
    run(&mut t, "execute as @e[tag=nz] run tag @s add via_as");
    // A distance keeps a selector to the source's level: after `at` that is the Nether.
    assert!(run(&mut t, "execute as @e[tag=nz] at @s if entity @e[tag=ni,distance=..2]").contains("passed"));
    assert!(!run(&mut t, "execute positioned 8.5 70 8.5 if entity @e[tag=ni,distance=..2]").contains("passed"));
    t.enter(Dim::Nether);
    let tags = t.mobs.list[&zombie].tags.clone();
    assert!(tags.contains(&"found".to_string()) && tags.contains(&"via_as".to_string()), "{tags:?}");
    assert!(t.mobs.list[&zombie].effects.iter().any(|e| e.id == crate::game::effect::by_name("speed").unwrap()));
    t.enter(Dim::Overworld);
    // Everything, overworld first.
    drain(&mut ra);
    run(&mut t, "say @e[type=!player]");
    let said: Vec<String> = drain(&mut ra).iter().filter_map(|e| if let Event::ChatLine(m) = &**e { Some(m.text().to_plain()) } else { None }).collect();
    assert!(said.iter().any(|s| s.contains("Pig, Zombie, Stick")), "{said:?}");

    // `kill` removes the Nether's item there and tells the player in the Nether.
    drain(&mut ra);
    assert_eq!(run(&mut t, "kill @e[tag=ni]"), "Killed Stick");
    assert!(drain(&mut ra).iter().any(|e| matches!(&**e, Event::EntitiesRemoved(ids) if ids.contains(&item))));
    t.enter(Dim::Nether);
    assert!(!t.entities.contains_key(&item));
    t.enter(Dim::Overworld);
    run(&mut t, "kill @e[tag=nz]");
    t.enter(Dim::Nether);
    assert!(t.mob(zombie).is_none_or(|m| !m.alive()), "the zombie died");
}

/// Each dimension has its own force-loaded chunks, and a dimension with some keeps ticking
/// with nobody in it (commands thread).
#[test]
fn forceload_per_dimension() {
    let mut t = sim("dims-forceload");
    let run = |t: &mut Sim, line: &str| t.console_command(line, false).join("\n");
    assert_eq!(run(&mut t, "execute in minecraft:the_nether run forceload add 0 0"), "Marked chunk [0, 0] in minecraft:the_nether to be force loaded");
    assert_eq!(run(&mut t, "forceload query"), "No force loaded chunks were found in minecraft:overworld");
    assert_eq!(run(&mut t, "execute in minecraft:the_nether run forceload query"), "A force loaded chunk was found in minecraft:the_nether at: [0, 0]");
    assert_eq!(Dim::all().filter(|&d| t.level_ticks(d)).collect::<Vec<_>>(), vec![Dim::Overworld, Dim::Nether]);
    t.enter(Dim::Overworld);
    assert!(!t.forced.entities_tick((0, 0)));
    t.enter(Dim::Nether);
    assert!(t.forced.entities_tick((0, 0)));
    t.save_cmd();
    let world = std::env::temp_dir().join(format!("flint-redstone-dims-forceload-{}", std::process::id()));
    let file = Dim::Nether.folder(&world).join("data/minecraft/chunk_tickets.dat");
    assert!(file.exists(), "saved in the Nether's own folder like 26.x");
    run(&mut t, "execute in minecraft:the_nether run forceload remove all");
    assert_eq!(Dim::all().filter(|&d| t.level_ticks(d)).collect::<Vec<_>>(), vec![Dim::Overworld]);
}

/// `/worldborder` and `/setworldspawn` act on the level they run in: every dimension has a
/// border of its own, and the one world spawn can be in any of them.
#[test]
fn borders_and_the_world_spawn_by_level() {
    use crate::game::command_out::{BorderOp, CmdEvent};
    let mut t = sim("level-borders");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut t, [2.5, -60.0, 0.5]);
    t.change_dimension(b, Dim::End, Pos { x: 100.5, y: 60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: true }, false);
    drain(&mut ra);
    drain(&mut rb);
    let sizes = |evs: &[Arc<Event>]| evs.iter().filter(|e| matches!(&***e, Event::Cmd(c) if matches!(**c, CmdEvent::Border(BorderOp::Size(_))))).count();
    assert_eq!(t.console_command("execute in the_end run worldborder set 100", false), ["Set the world border to 100.0 block(s) wide"]);
    assert_eq!((sizes(&drain(&mut ra)), sizes(&drain(&mut rb))), (0, 1), "only players there hear of it");
    assert_eq!(t.console_command("execute in the_end run worldborder get", false), ["The world border is currently 100 block(s) wide"]);
    assert_eq!(t.console_command("worldborder get", false), ["The world border is currently 59999968 block(s) wide"]);
    assert_eq!((t.border_contains(Dim::End, [60, 0, 0]), t.border_contains(Dim::Overworld, [60, 0, 0])), (false, true));
    // Out there it hurts, and going back sends the overworld's border again.
    let health = t.players[&b].health;
    for _ in 0..12 {
        t.run_tick();
    }
    assert!(t.players[&b].health < health && t.players[&a].health == health);
    t.change_dimension(b, Dim::Overworld, Pos { x: 2.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: true }, false);
    assert!(drain(&mut rb).iter().any(|e| matches!(&**e, Event::Cmd(c) if matches!(**c, CmdEvent::Border(BorderOp::Init { old, .. }) if old > 1.0e7))));
    // Kept with the dimension.
    t.save_cmd();
    assert!(Dim::End.folder(&t.dir).join("data/minecraft/world_border.dat").exists());
    assert!(!t.dir.join("data/minecraft/world_border.dat").exists());

    // The world spawn in the End: whoever dies without a bed appears there, looking its way.
    assert_eq!(
        t.console_command("execute in the_end run setworldspawn 20 70 -8 90 10", false),
        ["Set the world spawn point to 20, 70, -8 [90.0, 10.0] in minecraft:the_end"]
    );
    let at = crate::world::SpawnPoint { dim: Dim::End, pos: [20, 70, -8], yaw: 90.0, pitch: 10.0 };
    assert_eq!((t.world.spawn_point(), t.worlds.get(Dim::Nether).spawn_point()), (at, at));
    let (d, _, yaw, pitch) = t.respawn_target(a, false, false);
    assert_eq!((d, yaw, pitch), (Dim::End, 90.0, 10.0));
    let level = crate::world::read_gzip_nbt(&t.dir.join("level.dat")).unwrap();
    let saved = level.compound("Data").unwrap().compound("spawn").unwrap();
    assert_eq!((saved.str("dimension"), saved.float("yaw")), (Some("minecraft:the_end"), Some(90.0)));
    // The console stands there too. A border that leaves it out moves it to its middle.
    assert_eq!(t.console_command("execute if dimension the_end if entity @a", false).len(), 1);
    t.console_command("worldborder center 500 500", false);
    t.run_tick();
    assert_eq!((t.world.spawn_point().dim, t.world.spawn_point().pos[0], t.world.spawn_point().pos[2]), (Dim::End, 500, 500));
    t.console_command("worldborder center 0 0", false);
    t.run_tick();
    assert_eq!(t.world.spawn_point(), at);
}

/// What the client is told with every respawn (where the player last died, the game mode
/// before) goes along and is saved; `/execute in` moves the position by the dimensions'
/// scales, and `/time` goes by the clock of the dimension it runs in.
#[test]
fn last_death_and_positions_by_dimension() {
    let mut t = sim("level-last-death");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    t.set_gamemode(a, 1);
    t.set_gamemode(a, 0);
    t.change_dimension(a, Dim::Nether, Pos { x: 40.5, y: 60.2, z: -8.5, yaw: 0.0, pitch: 0.0, on_ground: true }, false);
    drain(&mut ra);
    t.console_command("kill @a", false);
    assert!(t.players.get(&a).unwrap().dead);
    t.handle(crate::game::ToGame::Respawn { id: a });
    let own = drain(&mut ra).iter().find_map(|e| match &**e {
        Event::ChangeDimension(c) => Some(c.own.clone()),
        _ => None,
    });
    let own = own.expect("back in the overworld");
    assert_eq!((own.previous_gamemode, own.last_death), (Some(1), Some(("minecraft:the_nether".to_string(), [40, 60, -9]))));
    let saved = t.players.get(&a).unwrap().to_nbt();
    assert_eq!(saved.int("previousPlayerGameType"), Some(1));
    assert_eq!(saved.compound("LastDeathLocation").and_then(|d| d.str("dimension")), Some("minecraft:the_nether"));

    for d in [Dim::Overworld, Dim::Nether] {
        t.worlds.get(d).read_chunk(crate::world::ChunkPos { x: 0, z: 0 }, |_| ());
    }
    let mut run = |line: &str| t.console_command(line, false).join("\n");
    assert_eq!(run("execute positioned 80 64 80 in the_nether run setblock ~ ~ ~ stone"), "Changed the block at 10, 64, 10");
    assert_eq!(run("execute in the_nether positioned 1 64 1 in overworld run setblock ~ ~ ~ stone"), "Changed the block at 12, 64, 12");
    assert_eq!(run("execute in the_nether run setblock 0 -10 0 stone"), "That position is out of this world!");
    assert_eq!(run("execute in the_nether run time query time"), "There is no default clock in dimension minecraft:the_nether");
    assert!(run("execute in the_end run time query time").starts_with("Clock minecraft:the_end is at "));
}

/// Blocks that change together are sent together, a chunk section at a time
/// (`ChunkHolder.broadcastChanges`), each once and as it is in the end.
#[test]
fn blocks_that_change_together_are_sent_together() {
    let mut t = sim("sections");
    let (_a, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let (stone, dirt) = (st("stone", &[]), st("dirt", &[]));
    drain(&mut rx);
    for p in [[-1, -50, -3], [-16, -49, -16], [-2, -33, -3], [5, -50, 5]] {
        t.set_block_flags(p, stone, 2);
    }
    t.set_block_flags([-1, -50, -3], dirt, 2);
    t.flush();
    let mut one = Vec::new();
    let mut many = Vec::new();
    for e in drain(&mut rx) {
        match &*e {
            Event::BlockChanged { x, y, z, state, .. } => one.push(([*x, *y, *z], *state)),
            Event::BlocksChanged(s) => many.push((s.section, s.blocks.iter().map(|b| (s.pos(b.0), b.1)).collect::<Vec<_>>())),
            _ => {}
        }
    }
    assert_eq!(one, [([-2, -33, -3], stone), ([5, -50, 5], stone)]);
    assert_eq!(many, [([-1, -4, -1], vec![([-1, -50, -3], dirt), ([-16, -49, -16], stone)])]);
}

/// Many blocks go out all together, by section as few do; one fewer than many do not.
#[test]
fn many_blocks_are_sent_as_one() {
    let mut t = sim("many");
    let (_a, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let (stone, dirt) = (st("stone", &[]), st("dirt", &[]));
    for count in [ManyBlocks::FROM as i32 - 1, ManyBlocks::FROM as i32, 300] {
        drain(&mut rx);
        let places: Vec<[i32; 3]> = (0..count).map(|i| [i * 7 % 40 - 20, -50 + i / 40, i % 3 * 9]).collect();
        let state = |t: &TestSim, p: [i32; 3]| if t.world.get_block(p[0], p[1], p[2]) == stone { dirt } else { stone };
        let want: HashMap<[i32; 3], u16> = places.iter().map(|&p| (p, state(&t, p))).collect();
        assert_eq!(want.len(), count as usize);
        for (&p, &state) in &want {
            t.set_block_flags(p, state, 2);
        }
        t.flush();
        let (mut few, mut many) = (Vec::new(), Vec::new());
        for e in drain(&mut rx) {
            match &*e {
                Event::BlockChanged { x, y, z, state, .. } => few.push(([*x, *y, *z], *state)),
                Event::BlocksChanged(s) => few.extend(s.blocks.iter().map(|b| (s.pos(b.0), b.1))),
                Event::ManyBlocks(m) => many.push(m.sections.iter().flat_map(|s| s.blocks.iter().map(|b| (s.pos(b.0), b.1))).collect::<Vec<_>>()),
                _ => {}
            }
        }
        assert_eq!(many.len(), (count >= ManyBlocks::FROM as i32) as usize);
        let told = many.pop().unwrap_or_else(|| std::mem::take(&mut few));
        assert!(few.is_empty());
        assert_eq!(told.len(), want.len());
        assert_eq!(told.into_iter().collect::<HashMap<_, _>>(), want);
    }
}

/// A piston's head has no more to say than its block (`ChunkHolder.broadcastBlockEntityIfNeeded`),
/// other than a mob's.
#[test]
fn a_piston_head_is_no_skull() {
    let mut t = sim("heads");
    let (_a, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    for (block, told) in [("piston_head", 0), ("zombie_head", 1), ("skeleton_wall_skull", 1)] {
        drain(&mut rx);
        t.set_block_flags([3, -50, 3], st(block, &[]), 2);
        t.flush();
        let data = drain(&mut rx).iter().filter(|e| matches!(&***e, Event::BlockEntityData { .. })).count();
        assert_eq!(data, told, "{block}");
    }
}

/// Whoever has a copy of a map is known to all others who have one, be they far off or in another
/// dimension: nobody is forgotten and told of the whole map again in each tick.
#[test]
fn far_off_carriers_share_a_map() {
    let mut t = sim("mapshared");
    let (a, mut ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut t, [40.5, -60.0, 0.5]);
    let (c, _rc) = join(&mut t, [4000.5, -60.0, 0.5]);
    t.sides.split_small = true;
    let slot = t.players[&a].inv.selected;
    t.players.get_mut(&a).unwrap().inv.slots[slot] = ItemStack::new(items::item_id("map").unwrap(), 1);
    t.use_empty_map(a, 0);
    let stack = t.players[&a].inv.slots[slot].clone();
    let id = super::maps::map_id(&stack).unwrap();
    for (p, at) in [(b, slot), (c, 20)] {
        t.players.get_mut(&p).unwrap().inv.slots[at] = stack.clone();
    }
    t.change_dimension(b, Dim::Nether, Pos { x: 20.5, y: 70.0, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    for _ in 0..40 {
        t.run_tick();
    }
    let holders: Vec<(i32, i32)> = t.maps.get(id).unwrap().holders.iter().map(|h| (h.player, h.step)).collect();
    assert_eq!(holders.len(), 3, "{holders:?}");
    assert!(holders.iter().any(|h| h.0 == a && h.1 >= 32), "{holders:?}");
    for rx in [&mut ra, &mut rb] {
        let whole = drain(rx).iter().filter(|e| matches!(&***e, Event::MapData(u) if u.patch.as_ref().is_some_and(|p| (p.w, p.h) == (128, 128)))).count();
        assert_eq!(whole, 1);
    }
}

/// What a map remembers of the land is the land as it is now.
#[test]
fn maps_see_every_change() {
    use crate::game::map::{Land, MapData};
    let mut t = sim("mapland");
    let (a, _ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let blocks = ["stone", "water", "glass", "oak_leaves", "air", "gold_block", "short_grass", "lava"];
    let name = t.players[&a].snap.name.clone();
    for scale in [0, 1, 3] {
        let fresh = || MapData::fresh(10.0, 10.0, scale, true, false, "minecraft:overworld");
        let (mut kept, mut anew, mut land) = (fresh(), fresh(), Land::default());
        for i in 0..150 {
            for _ in 0..fastrand::usize(0..4) {
                let p = [fastrand::i32(-30..30), fastrand::i32(-61..-56), fastrand::i32(-30..30)];
                t.world.set_block(p[0], p[1], p[2], st(blocks[fastrand::usize(..blocks.len())], &[]));
            }
            let (x, z) = ((i / 20) as f64, -((i / 30) as f64));
            kept.render(&t.world, &mut land, a, &name, x, z, false);
            anew.render(&t.world, &mut Land::default(), a, &name, x, z, false);
            assert!(kept.colors == anew.colors, "scale {scale}, step {i}");
            if i % 50 == 0 {
                land.tidy(t.world.look_at_clock());
            }
        }
        assert!(kept.colors.iter().filter(|c| **c != 0).count() > 100);
    }
}

/// `MapItem.update` and `tickCarriedBy`: a map shows its own dimension only, the Nether as the
/// speckles of its roof, and a carrier who goes elsewhere leaves their marker where it was.
#[test]
fn a_map_keeps_to_its_dimension() {
    let mut t = sim("mapdims");
    let (a, _ra) = join(&mut t, [0.5, -60.0, 0.5]);
    let map = |t: &mut Sim, a: i32| {
        let p = t.players.get_mut(&a).unwrap();
        let slot = p.inv.selected;
        p.inv.slots[slot] = ItemStack::new(items::item_id("map").unwrap(), 1);
        t.use_empty_map(a, 0);
        super::maps::map_id(&t.players[&a].inv.slots[slot]).unwrap()
    };
    let first = map(&mut t, a);
    t.tick_maps(a);
    let shown = t.maps.get(first).unwrap().save();
    let name = t.players[&a].snap.name.clone();
    assert!(t.maps.get(first).unwrap().has_decoration(&name));
    t.change_dimension(a, Dim::Nether, Pos { x: 20.5, y: 70.0, z: 8.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    t.enter(Dim::Nether);
    for _ in 0..16 {
        t.tick_maps(a);
    }
    assert_eq!(t.maps.get(first).unwrap().save(), shown, "nothing of the Nether on it");
    let second = map(&mut t, a);
    for _ in 0..16 {
        t.tick_maps(a);
    }
    let saved = t.maps.get(second).unwrap().save();
    let saved = saved.compound("data").unwrap_or(&saved);
    assert_eq!(saved.str("dimension"), Some("minecraft:the_nether"));
    let mut kinds: Vec<u8> = saved.byte_array("colors").unwrap().iter().map(|c| c / 4).collect();
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(kinds, [0, 10, 11], "dirt and stone, whatever lies below");
}
