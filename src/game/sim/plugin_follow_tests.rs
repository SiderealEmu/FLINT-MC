//! Blocks that plugins follow: whatever puts them there or takes them away. On the flat test world
//! (grass top at y = -61).

use super::environment_tests::join;
use super::explosion::Interaction;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::plugin::{self as pl, BlockNews, BlockNews::*, Host, follow::Told};

type Heard = Vec<([i32; 3], String, BlockNews)>;

fn told(news: Vec<(String, Vec<Told>)>, plugin: &str) -> Heard {
    let mine = news.into_iter().filter(|(id, _)| id == plugin).flat_map(|(_, n)| n);
    mine.map(|t| (t.pos, registry().block_of(t.state).name.to_string(), t.news)).collect()
}

fn hears(s: &mut Sim) -> Heard {
    told(s.followed_news(), "pit")
}

fn names(kinds: &[&str]) -> Vec<String> {
    kinds.iter().map(|k| k.to_string()).collect()
}

fn run(s: &mut Sim, line: &str) {
    s.console_command(line, false);
}

fn world(name: &str) -> TestSim {
    let mut s = sim(name);
    for x in -1..=1 {
        for z in -1..=1 {
            s.mobs.all_in_play((x, z));
        }
    }
    s
}

#[test]
fn whatever_puts_a_followed_block_there_or_takes_it_away() {
    let mut s = world("follow_whatever");
    run(&mut s, "setblock 1 -60 1 lantern");
    s.follow_blocks("pit", &names(&["minecraft:lantern", "redstone_lamp", "#minecraft:beds"]), true).unwrap();
    let is = |p: [i32; 3], block: &str, news| (p, block.to_string(), news);
    // What is there already.
    assert_eq!(hears(&mut s), [is([1, -60, 1], "lantern", Here)]);
    assert!(hears(&mut s).is_empty());

    // Commands.
    run(&mut s, "fill 2 -60 1 4 -60 1 lantern");
    run(&mut s, "setblock 5 -60 1 stone");
    assert_eq!(hears(&mut s), [2, 3, 4].map(|x| is([x, -60, 1], "lantern", Here)));
    run(&mut s, "setblock 3 -60 1 lantern[hanging=true]");
    run(&mut s, "setblock 4 -60 1 red_bed");
    assert_eq!(hears(&mut s), [is([3, -60, 1], "lantern", Turned), is([4, -60, 1], "lantern", Gone), is([4, -60, 1], "red_bed", Here)]);
    // Away and back within a tick: nothing to tell.
    run(&mut s, "setblock 2 -60 1 air");
    run(&mut s, "setblock 2 -60 1 lantern");
    assert!(hears(&mut s).is_empty());

    // Another plugin that changes many blocks at once.
    let area = pl::BlockArea {
        width: 3,
        height: 1,
        depth: 1,
        palette: names(&["minecraft:redstone_lamp", "minecraft:air", "minecraft:stone"]),
        blocks: vec![0, 1, 2],
        data: Vec::new(),
    };
    let how = pl::AreaPlacing { turn: pl::TemplateTurn::None, mirror: pl::TemplateMirror::None, updates: false };
    let at = pl::BlockPos { dimension: pl::Dimension::Overworld, x: 1, y: -60, z: 1 };
    s.set_blocks(at, &area, how).unwrap();
    assert_eq!(
        hears(&mut s),
        [is([1, -60, 1], "lantern", Gone), is([1, -60, 1], "redstone_lamp", Here), is([2, -60, 1], "lantern", Gone), is([3, -60, 1], "lantern", Gone)]
    );

    // Redstone lights it, a piston moves it, an explosion takes it.
    s.set_block_flags([1, -60, 2], st("redstone_block", &[]), fl::ALL);
    s.run(2);
    assert_eq!(hears(&mut s), [is([1, -60, 1], "redstone_lamp", Turned)]);
    s.set_block_flags([1, -60, 2], 0, fl::ALL);
    s.run(8);
    assert_eq!(hears(&mut s), [is([1, -60, 1], "redstone_lamp", Turned)]);
    s.set_block_flags([0, -60, 1], st("piston", &[("facing", "east"), ("extended", "false")]), fl::ALL);
    s.set_block_flags([0, -61, 1], st("redstone_block", &[]), fl::ALL);
    s.run(8);
    let mut heard = hears(&mut s);
    heard.sort_by_key(|h| h.0);
    assert_eq!(heard.first(), Some(&is([1, -60, 1], "redstone_lamp", Gone)));
    assert!(heard.contains(&is([2, -60, 1], "redstone_lamp", Here)), "{heard:?}");
    s.explode([2.5, -59.0, 1.5], 4.0, false, Interaction::Tnt, None, None);
    assert_eq!(hears(&mut s), [is([2, -60, 1], "redstone_lamp", Gone)]);

    // No more of it.
    s.follow_blocks("pit", &[], false).unwrap();
    run(&mut s, "setblock 1 -60 1 lantern");
    assert!(hears(&mut s).is_empty() && !s.world.follow.any());
}

#[test]
fn followed_blocks_come_and_go_with_their_land() {
    let mut s = world("follow_land");
    run(&mut s, "setblock 1 -60 1 lantern");
    run(&mut s, "forceload add 100 100");
    run(&mut s, "setblock 100 -60 100 lantern");
    s.follow_blocks("pit", &names(&["lantern"]), false).unwrap();
    let lantern = |p: [i32; 3], news| (p, "lantern".to_string(), news);
    assert_eq!(hears(&mut s), [lantern([1, -60, 1], Here)]);
    // Land that comes into play, with what is in it, and leaves it.
    s.mobs.all_in_play((6, 6));
    s.plugin_chunks(vec![(6, 6, false)], Vec::new());
    assert_eq!(hears(&mut s), [lantern([100, -60, 100], Here)]);
    s.mobs.out_of_play((6, 6));
    s.plugin_chunks(Vec::new(), vec![(6, 6)]);
    assert_eq!(hears(&mut s), [lantern([100, -60, 100], Away)]);
    // Out there nobody hears of anything.
    run(&mut s, "setblock 101 -60 100 lantern");
    assert!(hears(&mut s).is_empty());

    // Other dimensions.
    s.enter(Dim::Nether);
    s.mobs.all_in_play((0, 0));
    s.world.set_block(3, 40, 3, st("lantern", &[]));
    s.enter(Dim::Overworld);
    let news = s.followed_news();
    assert_eq!((news[0].1[0].dim, news[0].1[0].pos), (Dim::Nether, [3, 40, 3]));

    // Plugins that begin anew ask anew.
    s.plugins.follows.clear();
    assert!(hears(&mut s).is_empty() && !s.world.follow.any());
    s.follow_blocks("pit", &names(&["lantern"]), false).unwrap();
    assert_eq!(hears(&mut s), [lantern([1, -60, 1], Here), lantern([3, 40, 3], Here)]);
}

#[test]
fn what_cannot_be_followed() {
    let mut s = world("follow_not");
    let (_id, _rx) = join(&mut s, [2.0, -60.0, 2.0]);
    let no = |s: &mut Sim, kinds: &[&str]| s.follow_blocks("pit", &names(kinds), false).unwrap_err();
    assert_eq!(no(&mut s, &["lantern", "lanternn"]), "there is no block lanternn: did you mean minecraft:lantern?");
    assert_eq!(no(&mut s, &["#minecraft:bedss"]), "there is no block tag #minecraft:bedss");
    assert_eq!(no(&mut s, &["air"]), "air is nothing to follow");
    assert!(!s.plugins.follows.any());
    // More than anybody may: the others go on.
    s.follow_blocks("pit", &names(&["dirt", "lantern"]), false).unwrap();
    s.follow_blocks("else", &names(&["lantern"]), false).unwrap();
    s.followed_news();
    run(&mut s, "setblock 1 -60 1 lantern");
    let news = s.followed_news();
    assert_eq!(told(news.clone(), "else").len(), 1);
    assert!(told(news, "pit").is_empty());
}
