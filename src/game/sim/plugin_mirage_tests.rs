//! What only one player sees (`plugin_mirages.rs`): blocks that are not there, and entities that
//! only some are shown.

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::plugin as pl;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn at(x: i32, y: i32, z: i32) -> pl::BlockPos {
    pl::BlockPos { dimension: pl::Dimension::Overworld, x, y, z }
}

fn shown(pos: pl::BlockPos, block: Option<&str>) -> pl::ShownBlock {
    pl::ShownBlock { pos, block: block.map(Into::into) }
}

/// What a client is told of blocks: what it is shown (`~`), and the real ones.
fn blocks(rx: &mut Rx) -> Vec<String> {
    let name = |s: u16| registry().block_of(s).name;
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::Mirages(list) => out.extend(list.iter().map(|(p, s, _)| format!("~{p:?} {}", s.map_or("-", name)))),
            Event::MiragesNow(list) => out.extend(list.iter().map(|(p, s, _)| format!("!{p:?} {}", s.map_or("-", name)))),
            Event::Seas(list) => out.extend(list.iter().map(|(c, sea)| format!("~~{} {} {:?}", c.x, c.z, sea.as_ref().map(|s| s.high[0])))),
            Event::StormLeaves(at) => out.push(format!("storm in {}", at.len())),
            Event::BlockChanged { x, y, z, state, .. } => out.push(format!("{:?} {}", [x, y, z], name(*state))),
            Event::BlocksChanged(c) => out.extend(c.blocks.iter().map(|b| format!("{:?} {}", c.pos(b.0), name(b.1)))),
            _ => {}
        }
    }
    out
}

#[test]
fn one_player_is_shown_other_blocks() {
    let mut s = sim("mirage-blocks");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    s.set_block(3, -60, 3, st("oak_sign", &[]), false);
    blocks(&mut ra);
    blocks(&mut rb);
    let gold = |x, z| shown(at(x, -60, z), Some("gold_block"));
    s.plug_show_blocks(a, &[gold(2, 3), gold(3, 3)], false).unwrap();
    assert_eq!(blocks(&mut ra), ["~[2, -60, 3] gold_block", "~[3, -60, 3] gold_block"]);
    // The same again is no news, and nothing of it is in the world or on another's screen.
    s.plug_show_blocks(a, &[gold(2, 3)], false).unwrap();
    assert!(blocks(&mut ra).is_empty() && blocks(&mut rb).is_empty());
    assert!(registry().info(s.bs([2, -60, 3])).has(flag::AIR));
    // Something wrong with one of them: none is shown.
    let bad = [gold(5, 5), shown(at(6, -60, 5), Some("gold_blok"))];
    assert!(s.plug_show_blocks(a, &bad, false).is_err() && s.plug_show_blocks(a, &[shown(at(0, 5000, 0), Some("stone"))], false).is_err());
    let many: Vec<_> = (0..65537).map(|i| gold(i % 128, i / 128)).collect();
    assert!(s.plug_show_blocks(a, &many, false).unwrap_err().contains("65536"));
    assert!(blocks(&mut ra).is_empty());

    // The real ones come back with what they hold.
    s.plug_show_blocks(a, &[shown(at(2, -60, 3), None), shown(at(9, -60, 9), None)], false).unwrap();
    assert_eq!(blocks(&mut ra), ["~[2, -60, 3] -", "[2, -60, 3] air"]);
    s.plug_show_real(a);
    assert_eq!(blocks(&mut ra), ["~[3, -60, 3] -", "[3, -60, 3] oak_sign"]);
    s.plug_show_real(a);
    assert!(blocks(&mut ra).is_empty());

    // At once: all in one go, and the connection tells of the real ones itself. Only what holds something of its
    // own comes as ever.
    let (now, none) = ([gold(2, 3), gold(3, 3)], [shown(at(2, -60, 3), None), shown(at(3, -60, 3), None)]);
    s.plug_show_blocks(a, &now, true).unwrap();
    assert_eq!(blocks(&mut ra), ["![2, -60, 3] gold_block", "![3, -60, 3] gold_block"]);
    s.plug_show_blocks(a, &none, true).unwrap();
    assert_eq!(blocks(&mut ra), ["![2, -60, 3] -", "~[3, -60, 3] -", "[3, -60, 3] oak_sign"]);

    // Those of another dimension are told when the player is there.
    let there = pl::BlockPos { dimension: pl::Dimension::Nether, ..at(1, 60, 1) };
    s.plug_show_blocks(a, &[shown(there, Some("ice")), gold(2, 3)], false).unwrap();
    assert_eq!(blocks(&mut ra), ["~[2, -60, 3] gold_block"]);
    s.change_dimension(a, Dim::Nether, Pos { x: 0.5, y: 60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    assert!(blocks(&mut ra).contains(&"~[1, 60, 1] ice".to_string()));
    s.change_dimension(a, Dim::Overworld, Pos { x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    assert!(blocks(&mut ra).contains(&"~[2, -60, 3] gold_block".to_string()));
    // The plugins stop.
    s.plugin_screens_clear();
    assert_eq!(blocks(&mut ra), ["~[2, -60, 3] -", "[2, -60, 3] air"]);
    assert!(s.players[&a].mirages.is_empty());
}

/// The real blocks of a section come back together.
#[test]
fn many_real_blocks_come_back_at_once() {
    let mut s = sim("mirage-many");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let of = |block| (0..5).map(|x| shown(at(x, -60, 3), block)).collect::<Vec<_>>();
    s.plug_show_blocks(a, &of(Some("water")), false).unwrap();
    blocks(&mut ra);
    s.plug_show_blocks(a, &of(None), false).unwrap();
    let layers = |ra: &mut Rx| -> Vec<Vec<bool>> {
        std::iter::from_fn(|| ra.try_recv().ok())
            .filter_map(|e| if let Event::BlocksChanged(c) = &*e { Some(c.blocks.iter().map(|b| b.2).collect()) } else { None })
            .collect()
    };
    assert_eq!(layers(&mut ra), [[false; 5]]);
    // Bedrock is told of the water in kelp, and that it is gone.
    s.plug_show_blocks(a, &of(Some("kelp")), false).unwrap();
    s.plug_show_blocks(a, &of(None), false).unwrap();
    assert_eq!(layers(&mut ra), [[true; 5]]);
}

/// Leaves that shake as in a storm are the player's own matter: the world has the same leaves, and
/// what is new or goes in such a chunk is shown as it should be.
#[test]
fn leaves_shake_where_a_storm_is() {
    let mut s = sim("mirage-storm");
    let oak = st("oak_leaves", &[("persistent", "true")]);
    let wet = st("oak_leaves", &[("persistent", "true"), ("waterlogged", "true")]);
    let storm = |wet: bool| registry().with_prop(st("flint:storm_in_oak_leaves", &[]), "waterlogged", if wet { "true" } else { "false" });
    s.set_block(3, -50, 3, oak, false);
    s.set_block(4, -50, 3, wet, false);
    s.set_block(20, -50, 3, oak, false);
    s.set_block(5, -50, 3, st("birch_leaves", &[]), false);
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    blocks(&mut ra);
    let chunk = |x| pl::ChunkPos { dimension: pl::Dimension::Overworld, x, z: 0 };
    s.plug_show_storm_leaves(a, &[chunk(0)]).unwrap();
    s.plug_show_storm_leaves(a, &[chunk(0)]).unwrap();
    assert_eq!(blocks(&mut ra), ["storm in 1"], "told once");
    // (Those of another dimension are told of when they go there.)
    s.plug_show_storm_leaves(a, &[chunk(0), pl::ChunkPos { dimension: pl::Dimension::Nether, x: 0, z: 0 }]).unwrap();
    assert!(blocks(&mut ra).is_empty());
    assert!(s.plug_show_storm_leaves(a, &vec![chunk(1); 1025]).unwrap_err().contains("1024"));
    assert!(!s.players[&a].is_shown_things(), "a click on them is one on the real leaves");

    // What the connection makes of it.
    let mut m = crate::game::mirage::Mirages::default();
    let (here, beside) = (ChunkPos { x: 0, z: 0 }, ChunkPos { x: 1, z: 0 });
    let set = |list: &[ChunkPos]| Arc::new(list.iter().copied().collect::<std::collections::HashSet<_>>());
    let now = |m: &mut crate::game::mirage::Mirages, s: &Sim| {
        let late = m.late.all();
        m.told(late, true, &s.world)
    };
    m.set_storm(&set(&[here, beside]), |c| *c == here, &s.world);
    let both = vec![([3, -50, 3], storm(false), false), ([4, -50, 3], storm(true), false)];
    assert_eq!(now(&mut m, &s), both, "the client does not have the other chunk yet, and birch has no stand-in in tests");
    assert_eq!(m.of_chunk(beside, &s.world), [([20, -50, 3], storm(false))], "it comes with the chunk");
    assert_eq!((m.shown([6, -50, 3], oak), m.shown([6, -50, 35], oak), m.shown([6, -50, 3], 1)), (storm(false), oak, 1));
    assert!(!m.no_blocks() && m.at([3, -50, 3]).is_none());
    // A block that a plugin shows goes before them.
    m.set([3, -50, 3], Some(1));
    assert_eq!((m.shown([3, -50, 3], oak), m.of_chunk(here, &s.world).len()), (1, 2));
    m.set([3, -50, 3], None);
    m.set_storm(&set(&[beside]), |_| true, &s.world);
    assert_eq!(now(&mut m, &s), [([3, -50, 3], oak, false), ([4, -50, 3], wet, false)]);
    m.set_storm(&set(&[]), |_| true, &s.world);
    assert_eq!((now(&mut m, &s), m.is_empty()), (vec![([20, -50, 3], oak, false)], true));

    // It ends with the plugin.
    s.plugin_did("daybreak", crate::plugin::deeds::Deed::StormLeaves(a), true);
    s.plugin_gone("daybreak");
    assert_eq!(blocks(&mut ra), ["storm in 0"]);
    assert!(s.players[&a].storm_leaves.is_empty());
}

/// Water stands over a boat, but its driver is shown a sea that is lower: they stay on board.
#[test]
fn a_boat_floats_on_the_water_its_driver_is_shown() {
    for lower in [false, true] {
        let mut s = sim(&format!("mirage-boat-{lower}"));
        for x in -3..=3 {
            for z in -3..=3 {
                for y in -60..=-57 {
                    s.set_block(x, y, z, st("water", &[]), false);
                }
            }
        }
        let (a, _ra) = join(&mut s, [0.5, -59.0, 0.5]);
        let boat = s.summon("oak_boat", [0.5, -59.0, 0.5]).unwrap();
        assert!(s.start_riding(a, boat, true));
        if lower {
            s.plug_show_blocks(a, &[shown(at(0, -58, 0), Some("air"))], false).unwrap();
        }
        for _ in 0..80 {
            s.tick += 1;
            s.tick_mobs();
        }
        assert_eq!(s.players[&a].vehicle, lower.then_some(boat));
        // For a moment nothing else is shown there: a wave went by.
        if lower {
            s.plug_show_blocks(a, &[shown(at(0, -58, 0), None)], false).unwrap();
            s.tick += 1;
            s.tick_mobs();
            assert_eq!(s.players[&a].vehicle, Some(boat));
        }
    }
}

fn sea(x: i32, z: i32, high: i8) -> pl::ShownSea {
    pl::ShownSea { chunk: pl::ChunkPos { dimension: pl::Dimension::Overworld, x, z }, y: -58, heights: vec![high; 256] }
}

#[test]
fn a_sea_is_shown_chunk_by_chunk() {
    let mut s = sim("mirage-sea");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    blocks(&mut ra);
    blocks(&mut rb);
    // Chunks that are not loaded too.
    s.plug_show_sea(a, &[sea(0, 0, 12), sea(500, -3, -4)]).unwrap();
    assert_eq!(blocks(&mut ra), ["~~0 0 Some(12)", "~~500 -3 Some(-4)"]);
    // The same again is no news.
    s.plug_show_sea(a, &[sea(0, 0, 12), sea(1, 1, 0)]).unwrap();
    assert!(blocks(&mut ra).is_empty() && blocks(&mut rb).is_empty());
    let seen = |s: &Sim, y| s.players[&a].shown_at(Dim::Overworld, [3, y, 3]);
    assert_eq!([-58, -57, -56, -55].map(|y| seen(&s, y)), [None, Some(st("water", &[])), Some(st("water", &[("level", "4")])), None]);
    assert!(s.mirage_near(&s.players[&a], [15, -57, 0], [20, -50, 3]) && !s.mirage_near(&s.players[&a], [16, -57, 0], [20, -50, 3]));
    assert!(!s.mirage_near(&s.players[&a], [0, -55, 0], [3, -50, 3]));
    // A block shown by itself goes before the sea.
    s.plug_show_blocks(a, &[shown(at(3, -57, 3), Some("air"))], false).unwrap();
    assert_eq!(seen(&s, -57), Some(st("air", &[])));
    s.plug_show_blocks(a, &[shown(at(3, -57, 3), None)], false).unwrap();
    assert_eq!(seen(&s, -57), Some(st("water", &[])));
    blocks(&mut ra);

    // Wrong ones show nothing.
    let short = pl::ShownSea { heights: vec![1; 255], ..sea(0, 0, 0) };
    assert!(s.plug_show_sea(a, &[sea(0, 0, 3), short]).unwrap_err().contains("256"));
    assert!(s.plug_show_sea(a, &[pl::ShownSea { y: 5000, ..sea(0, 0, 3) }]).is_err());
    let many: Vec<_> = (0..16384).map(|i| sea(i % 128, 50 + i / 128, 1)).collect();
    assert!(s.plug_show_sea(a, &many).unwrap_err().contains("16384"));
    assert!(blocks(&mut ra).is_empty());

    s.plug_show_sea(a, &[pl::ShownSea { heights: Vec::new(), ..sea(500, -3, 0) }]).unwrap();
    assert_eq!(blocks(&mut ra), ["~~500 -3 None"]);
    s.plug_show_real(a);
    assert_eq!(blocks(&mut ra), ["~~0 0 None"]);
    assert!(!s.players[&a].is_shown_things());
}

#[test]
fn what_lies_on_a_sea_goes_up_and_down_with_it() {
    let mut s = sim("mirage-cover");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let covers = ["snow".to_string(), "white_carpet".to_string()];
    let show = |s: &mut Sim, high: i8, n: u8| {
        let mut cover = vec![0; 256];
        cover[3 + 3 * 16] = n;
        s.plug_show_covered_sea(a, &covers, &[pl::CoveredSea { sea: sea(0, 0, high), cover }])
    };
    let seen = |s: &Sim, x| (-64..-50).filter_map(|y| Some((y, s.players[&a].shown_at(Dim::Overworld, [x, y, 3])?))).filter(|(_, b)| ![st("water", &[]), st("water", &[("level", "4")]), st("air", &[])].contains(b)).collect::<Vec<_>>();
    for (high, y) in [(8, -56), (12, -55), (0, -57), (-8, -58), (-12, -58), (-16, -59)] {
        show(&mut s, high, 2).unwrap();
        assert_eq!((seen(&s, 3), seen(&s, 4)), (vec![(y, st("white_carpet", &[]))], vec![]), "{high}");
    }
    blocks(&mut ra);
    show(&mut s, -16, 1).unwrap();
    assert_eq!(blocks(&mut ra).len(), 1);
    assert_eq!(seen(&s, 3), [(-59, st("snow", &[]))]);
    assert!(show(&mut s, 8, 3).unwrap_err().contains("only 2"));
    s.plug_show_sea(a, &[sea(0, 0, -16)]).unwrap();
    assert!(seen(&s, 3).is_empty());
}

#[test]
fn a_boat_floats_on_the_sea_its_driver_is_shown() {
    for high in [0, -8] {
        let mut s = sim(&format!("sea-boat{high}"));
        for x in -3..=3 {
            for z in -3..=3 {
                for y in -60..=-58 {
                    s.set_block(x, y, z, st("water", &[]), false);
                }
            }
        }
        let (a, _ra) = join(&mut s, [0.5, -59.0, 0.5]);
        let boat = s.summon("oak_boat", [0.5, -59.0, 0.5]).unwrap();
        assert!(s.start_riding(a, boat, true));
        s.plug_show_sea(a, &[(-1, -1), (-1, 0), (0, -1), (0, 0)].map(|(x, z)| sea(x, z, high))).unwrap();
        for _ in 0..80 {
            s.tick += 1;
            s.tick_mobs();
        }
        assert_eq!(s.players[&a].vehicle, (high < 0).then_some(boat));
    }
}

/// Who is shown air where their eyes are does not drown in the water that is there.
#[test]
fn one_breathes_where_one_is_shown_air() {
    let mut s = sim("mirage-breath");
    for y in -60..=-57 {
        s.set_block(0, y, 0, st("water", &[]), false);
    }
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    assert!(s.player_eye_in_water(&s.players[&a]));
    for (what, wet) in [("air", false), ("water", true), ("white_carpet", false), ("oak_slab[waterlogged=true]", true)] {
        s.plug_show_blocks(a, &[shown(at(0, -59, 0), Some(what))], false).unwrap();
        assert_eq!(s.player_eye_in_water(&s.players[&a]), wet, "{what}");
    }
    s.plug_show_real(a);
    s.plug_show_sea(a, &[pl::ShownSea { y: -57, ..sea(0, 0, -24) }]).unwrap();
    assert!(!s.player_eye_in_water(&s.players[&a]));
}

/// Clicks on what is not there reach the plugins and nothing else.
#[test]
fn clicks_on_blocks_only_one_player_sees() {
    let mut s = sim("mirage-clicks");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let Some(rt) = pl::runtime_tests::load("mirage-clicks", &["hunt"]) else { return };
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let command = |s: &mut Sim, line: &str| s.handle(ToGame::Command { id, line: line.into(), signed: None });
    command(&mut s, "hunt");
    let gold = blocks(&mut rx);
    assert_eq!(gold.len(), 5, "{gold:?}");
    // The words are shown to nobody else.
    let words = |s: &Sim| s.mobs.list.values().filter(|m| m.t.name == "text_display").map(|m| m.id).collect::<Vec<_>>();
    let w = words(&s);
    assert_eq!((w.len(), s.plug_seen_by(w[0])), (1, Some(vec![s.players[&id].snap.uuid.to_string()])));

    // Hit in creative mode, one is found; the ground under it is whole.
    let ground = s.bs([0, -61, 4]);
    s.handle(ToGame::Dig { id, action: Dig::Start, x: 0, y: -60, z: 4, face: 2, seq: 1 });
    assert_eq!(blocks(&mut rx), ["[0, -60, 4] air", "~[0, -60, 4] -", "[0, -60, 4] air"]);
    assert_eq!((s.players[&id].mirages.len(), s.bs([0, -61, 4])), (4, ground));
    // Used with a block in the hand: nothing is put against it.
    s.players.get_mut(&id).unwrap().inv.set(0, ItemStack::new(items::item_id("stone").unwrap(), 5));
    for hand in [0, 1] {
        s.handle(ToGame::UseItemOn { id, hand, x: 4, y: -60, z: 1, face: 4, cursor: [0.0, 0.5, 0.5], sneaking: false, seq: 2 });
    }
    assert_eq!((s.players[&id].mirages.len(), registry().block_of(s.bs([3, -60, 1])).name), (3, "air"));
    // A real block there changes nothing, and one that is too far away cannot be clicked.
    s.set_block(3, -60, -4, st("stone", &[]), false);
    s.players.get_mut(&id).unwrap().snap.pos.x = 40.5;
    s.handle(ToGame::Dig { id, action: Dig::Start, x: 3, y: -60, z: -4, face: 2, seq: 3 });
    s.players.get_mut(&id).unwrap().snap.pos.x = 0.5;
    assert_eq!((s.players[&id].mirages.len(), registry().block_of(s.bs([3, -60, -4])).name), (3, "stone"));
    for (x, z) in [(3, -4), (-3, -4), (-4, 1)] {
        s.handle(ToGame::Dig { id, action: Dig::Start, x, y: -60, z, face: 2, seq: 4 });
    }
    assert!(s.players[&id].mirages.is_empty() && words(&s).iter().all(|w| s.mobs.list[w].removed));
    assert_eq!(registry().block_of(s.bs([3, -60, -4])).name, "stone");
    // Now the real block is one again.
    s.handle(ToGame::Dig { id, action: Dig::Start, x: 3, y: -60, z: -4, face: 2, seq: 5 });
    assert_eq!(registry().block_of(s.bs([3, -60, -4])).name, "air");
}

/// A mob and an item that one player only is shown; both are saved so.
#[test]
fn entities_only_some_players_see() {
    let mut s = sim("mirage-entities");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    let uuid = |s: &Sim, id: i32| s.players[&id].snap.uuid.to_string();
    // Which come and go for a client.
    let seen = |s: &mut Sim, rx: &mut Rx| -> Vec<String> {
        s.track_mobs();
        s.track_entities();
        let mut out = Vec::new();
        while let Ok(e) = rx.try_recv() {
            match &*e {
                Event::MobsShown(l) => out.extend(l.iter().map(|m| format!("+{}", m.id))),
                Event::MobsHidden(l) => out.extend(l.iter().map(|id| format!("-{id}"))),
                Event::EntitySpawned(e) => out.push(format!("+{}", e.id)),
                Event::EntitiesRemoved(l) => out.extend(l.iter().map(|id| format!("-{id}"))),
                _ => {}
            }
        }
        out
    };
    let cow = s.summon_nbt("cow", [4.5, -60.0, 0.5], &crate::nbt::Compound::new()).unwrap();
    let mine = uuid(&s, a);
    s.plug_set_seen_by(cow, Some(vec![mine.clone()])).unwrap();
    assert_eq!((seen(&mut s, &mut ra), seen(&mut s, &mut rb)), (vec![format!("+{cow}")], vec![]));
    assert_eq!(s.plug_seen_by(cow), Some(vec![mine.clone()]));
    // The other one instead, then nobody, then everybody.
    let other = uuid(&s, b);
    s.plug_set_seen_by(cow, Some(vec![other.clone(), other.clone()])).unwrap();
    assert_eq!((seen(&mut s, &mut ra), seen(&mut s, &mut rb)), (vec![format!("-{cow}")], vec![format!("+{cow}")]));
    s.plug_set_seen_by(cow, Some(vec![])).unwrap();
    assert_eq!((seen(&mut s, &mut ra), seen(&mut s, &mut rb)), (vec![], vec![format!("-{cow}")]));
    // Saved and read again it is as private, and so is the item.
    s.plug_set_seen_by(cow, Some(vec![mine.clone()])).unwrap();
    let back = mob::save::read(&mob::save::save(&s.mobs.list[&cow]), 900_000).unwrap();
    assert_eq!(back.seen_by, s.mobs.list[&cow].seen_by);
    s.plug_set_seen_by(cow, None).unwrap();
    assert_eq!((seen(&mut s, &mut ra), seen(&mut s, &mut rb)), (vec![format!("+{cow}")], vec![format!("+{cow}")]));
    assert_eq!(s.plug_seen_by(cow), None);
    let plain = mob::save::save(&s.mobs.list[&cow]);
    assert!(plain.list("flint:seen_by").is_none(), "vanilla's data stays vanilla's");

    let drop = |s: &mut Sim| {
        s.spawn_entity([4.5, -60.0, 3.5], [0.0; 3], Body::Item { stack: ItemStack::new(items::item_id("diamond").unwrap(), 1), pickup_delay: 40 })
    };
    let (one, two) = (drop(&mut s), drop(&mut s));
    seen(&mut s, &mut ra);
    seen(&mut s, &mut rb);
    s.plug_set_seen_by(one, Some(vec![mine.clone()])).unwrap();
    assert_eq!((seen(&mut s, &mut ra), seen(&mut s, &mut rb)), (vec![], vec![format!("-{one}")]));
    assert_eq!((s.plug_seen_by(one), s.plug_seen_by(two)), (Some(vec![mine]), None));

    // Players are hidden in another way, and what is no UUID is said.
    assert!(s.plug_set_seen_by(a, None).is_err() && s.plug_set_seen_by(cow, Some(vec!["Steve".into()])).is_err() && s.plug_set_seen_by(-5, None).is_err());
}

/// What stands still for one player only rests as all others do, unseen by the rest: also for who comes
/// later, and until it is for somebody else.
#[test]
fn what_one_player_sees_rests() {
    let mut s = sim("mirage-rest");
    s.rules.set("spawn_mobs", 0);
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, _rb) = join(&mut s, [2.5, -60.0, 0.5]);
    let [mine, other] = [a, b].map(|id| s.players[&id].snap.uuid.to_string());
    let mut signs = [0; 3].map(|_| s.summon_nbt("item_display", [4.5, -60.0, 0.5], &crate::nbt::Compound::new()).unwrap());
    signs.sort_unstable();
    for (sign, by) in signs.iter().zip([Some(vec![mine.clone()]), None, Some(vec![other.clone()])]) {
        s.plug_set_seen_by(*sign, by).unwrap();
    }
    let turns = |s: &mut Sim| (0..5).for_each(|_| s.run_tick());
    turns(&mut s);
    assert_eq!(s.mobs.list.rest.len(), 3);
    let sees = |s: &Sim, id: i32| s.mobs.seen.get(&id).cloned().unwrap_or_default();
    assert_eq!((sees(&s, a), sees(&s, b)), (vec![signs[0], signs[1]], vec![signs[1], signs[2]]));
    let (c, _rc) = join(&mut s, [1.5, -60.0, 0.5]);
    turns(&mut s);
    assert_eq!((s.mobs.list.rest.len(), sees(&s, c)), (3, vec![signs[1]]));
    // Now the other one is shown it.
    s.plug_set_seen_by(signs[0], Some(vec![other])).unwrap();
    turns(&mut s);
    assert_eq!((s.mobs.list.rest.len(), sees(&s, a), sees(&s, b)), (3, vec![signs[1]], signs.to_vec()));
}

/// The lights a client is told of, by place.
fn lights(rx: &mut Rx) -> Vec<Vec<([i32; 3], u8)>> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|e| if let Event::Lights(l) = &*e { Some(l.iter().map(|(p, v)| (*p, *v)).collect()) } else { None })
        .collect()
}

#[test]
fn a_player_is_shown_the_lights_of_all_plugins() {
    let mut s = sim("mirage-lights");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    let light = |x, level| pl::ShownLight { pos: at(x, -59, 0), level };
    lights(&mut ra);
    s.plug_show_lights("lamps", a, vec![light(1, 14), light(2, 7)]).unwrap();
    s.plug_show_lights("glow", a, vec![light(2, 9)]).unwrap();
    assert_eq!(lights(&mut ra), [vec![([1, -59, 0], 14), ([2, -59, 0], 7)], vec![([1, -59, 0], 14), ([2, -59, 0], 9)]]);
    // The same again is no news, and it lights nothing for others or in the world.
    s.plug_show_lights("glow", a, vec![light(2, 9)]).unwrap();
    assert!(lights(&mut ra).is_empty() && lights(&mut rb).is_empty());
    assert_eq!(s.world.block_light(1, -59, 0), 0);
    // Each plugin's list takes the place of its own.
    s.plug_show_lights("lamps", a, vec![]).unwrap();
    assert_eq!(lights(&mut ra), [vec![([2, -59, 0], 9)]]);
    let many = (0..257).map(|x| light(x, 1)).collect();
    assert!(s.plug_show_lights("lamps", a, many).unwrap_err().contains("256"));
    assert!(s.plug_show_lights("lamps", a, vec![light(1, 0)]).is_err() && s.plug_show_lights("lamps", a, vec![light(1, 16)]).is_err());

    // They are gone in another dimension, and there again on the way back.
    s.change_dimension(a, Dim::Nether, Pos { x: 0.5, y: 60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    assert!(lights(&mut ra).is_empty());
    s.change_dimension(a, Dim::Overworld, Pos { x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    assert_eq!(lights(&mut ra), [vec![([2, -59, 0], 9)]]);

    // One plugin stops, and then all of them.
    s.plug_show_lights("lamps", a, vec![light(1, 14)]).unwrap();
    lights(&mut ra);
    s.plugin_gone("glow");
    assert_eq!(lights(&mut ra), [vec![([1, -59, 0], 14)]]);
    s.plugin_screens_clear();
    assert_eq!(lights(&mut ra), [vec![]]);
}

/// A light is there only in air and still water, and never in place of a block.
#[test]
fn a_light_gives_way_to_blocks() {
    let s = sim("mirage-light-in");
    let mut m = crate::game::mirage::Mirages::default();
    let (p, level) = ([1, -59, 1], |n: &str, wet: &str| st("light", &[("level", n), ("waterlogged", wet)]));
    m.set_lights(&[(p, 14)].into(), &s.world);
    assert!(!m.is_empty() && m.no_blocks());
    let (stone, flows) = (st("stone", &[]), st("water", &[("level", "3")]));
    assert_eq!(m.shown(p, 0), level("14", "false"));
    assert_eq!(m.shown(p, st("cave_air", &[])), level("14", "false"));
    assert_eq!(m.shown(p, st("water", &[])), level("14", "true"));
    assert_eq!([stone, flows, st("kelp", &[]), st("torch", &[])].map(|b| m.shown(p, b)), [stone, flows, st("kelp", &[]), st("torch", &[])]);
    assert_eq!(m.shown([1, -58, 1], 0), 0);
    // It is lit in what another plugin shows there, too: the air in a ship, a wave.
    m.set(p, Some(st("water", &[])));
    assert_eq!((m.shown(p, stone), m.at(p)), (level("14", "true"), Some(st("water", &[]))));
    m.set(p, Some(stone));
    assert_eq!(m.shown(p, 0), stone);
    m.set(p, None);

    // The client is told of where one was and of where one is, together.
    let now = std::time::Instant::now();
    m.late.take(now, 1, true, ChunkPos { x: 0, z: 0 });
    m.set_lights(&[([2, -59, 1], 14), ([3, -59, 1], 5)].into(), &s.world);
    m.set_lights(&[([2, -59, 1], 14), ([3, -59, 1], 6)].into(), &s.world);
    let told: Vec<_> = m.late.take(now, 1, true, ChunkPos { x: 0, z: 0 }).into_keys().map(|at| (at[0], m.now_at(at, &s.world).map(|b| m.lit(at, b)))).collect();
    assert_eq!(told, [(1, Some(0)), (2, Some(level("14", "false"))), (3, Some(level("6", "false")))]);
    // Who gets the chunk gets them with it.
    let listed: Vec<_> = m.of_chunk(ChunkPos { x: 0, z: 0 }, &s.world).into_iter().map(|(at, b)| (at[0], m.lit(at, b))).collect();
    assert_eq!(listed, [(2, level("14", "false")), (3, level("6", "false"))]);

    // Who has one where nobody knows any more what is there gets the chunk again, once.
    let far = [5000, 70, 0];
    assert!(m.set_lights(&[(far, 14)].into(), &s.world).is_empty());
    assert!(m.set_lights(&[].into(), &s.world).is_empty(), "the client never had it");
    m.set_lights(&[(far, 14), (p, 14)].into(), &s.world);
    m.tells([far, p, [9, 9, 9]]);
    assert_eq!(m.set_lights(&[].into(), &s.world), [ChunkPos::of_block(5000, 0)]);
    assert!(m.set_lights(&[].into(), &s.world).is_empty() && m.is_empty());
    assert!(m.late.all().contains_key(&p) && m.late.is_empty());
}
