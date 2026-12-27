//! What `/data` and `/setblock` write into the data of a block that is there: what it keeps where the data
//! says nothing it can read, and what one at work does with it. Found by taking every field of every kind
//! away and writing it wrongly, beside vanilla.

use super::brain_tests::nbt;
use super::redstone_tests::{TestSim, sim};
use super::update::P;
use crate::nbt::Compound;

const AT: P = [3, -60, 3];

fn cmd(t: &mut TestSim, c: &str) -> String {
    t.console_command(c, false).join("\n")
}

/// The data of the block there, as `/data get` tells it.
fn data(t: &mut TestSim) -> Compound {
    t.block_entity_data(AT).expect("block data")
}

/// The block with this data, after `ticks`.
fn with(name: &str, block: &str, ticks: u32) -> TestSim {
    let mut t = sim(name);
    super::environment_tests::join(&mut t, [20.5, -60.0, 20.5]);
    t.run_tick();
    assert_eq!(cmd(&mut t, &format!("setblock 3 -60 3 {block}")), "Changed the block at 3, -60, 3");
    for _ in 0..ticks {
        t.run_tick();
    }
    t
}

#[test]
fn a_spawner_keeps_what_it_makes_next() {
    let mut t = with("block-data-spawner", "spawner{SpawnData:{entity:{id:\"minecraft:pig\"}},SpawnCount:2s}", 1);
    let pig = nbt("{entity:{id:\"minecraft:pig\"}}");
    for c in ["data remove block 3 -60 3 SpawnData", "data modify block 3 -60 3 SpawnData set value 3", "setblock 3 -60 3 spawner{SpawnCount:3s} strict"] {
        cmd(&mut t, c);
        assert_eq!(data(&mut t).compound("SpawnData"), Some(&pig), "{c}");
    }
    cmd(&mut t, "data remove block 3 -60 3 SpawnCount");
    assert_eq!(data(&mut t).int("SpawnCount"), Some(4), "and nothing else");
}

#[test]
fn a_vault_keeps_the_parts_that_are_not_there() {
    let mut t = with("block-data-vault", "vault{server_data:{rewarded_players:[[I;1,2,3,4]]},shared_data:{connected_particles_range:4d}}", 1);
    cmd(&mut t, "data remove block 3 -60 3 server_data");
    assert_eq!(data(&mut t).compound("server_data").and_then(|c| c.list("rewarded_players")).map(<[_]>::len), Some(1));
    cmd(&mut t, "data modify block 3 -60 3 shared_data set value []");
    assert_eq!(data(&mut t).compound("shared_data").and_then(|c| c.get("connected_particles_range")?.as_f64()), Some(4.0));
}

#[test]
fn a_gateway_at_work_takes_what_it_is_told() {
    let mut t = with("block-data-gateway", "end_gateway{Age:300L}", 3);
    cmd(&mut t, "data merge block 3 -60 3 {exit_portal:[I;1,-60,1],ExactTeleport:1b,Age:500L}");
    for ticks in 0..2 {
        let c = data(&mut t);
        assert_eq!((c.long("Age"), c.int("ExactTeleport")), (Some(500 + ticks), Some(1)));
        assert_eq!(c.ints::<3>("exit_portal"), Some([1, -60, 1]));
        t.run_tick();
    }
}

#[test]
fn nothing_unknown_and_nothing_empty_stays() {
    for (block, gone) in [
        ("structure_block{name:\"a:b\",foo:1}", "foo"),
        ("white_banner{patterns:[]}", "patterns"),
        ("decorated_pot{sherds:{}}", "sherds"),
        ("jukebox{ticks_since_song_started:50L}", "ticks_since_song_started"),
        ("jukebox{RecordItem:{id:\"minecraft:music_disc_cat\",count:1},ticks_since_song_started:99999999L}", "ticks_since_song_started"),
    ] {
        let mut t = with("block-data-gone", block, 0);
        assert!(data(&mut t).get(gone).is_none(), "{block}: {:?}", data(&mut t));
    }
}

#[test]
fn the_copy_of_a_new_jigsaw_turns_as_it_does() {
    let mut t = with("block-data-jigsaw", "jigsaw", 0);
    assert_eq!(data(&mut t).str("joint"), Some("rollable"));
    cmd(&mut t, "clone 3 -60 3 3 -60 3 5 -60 3");
    assert_eq!(t.block_entity_data([5, -60, 3]).unwrap().str("joint"), Some("rollable"));
    cmd(&mut t, "setblock 5 -60 3 jigsaw{name:\"a:b\"}");
    assert_eq!(t.block_entity_data([5, -60, 3]).unwrap().str("joint"), Some("aligned"), "data that says nothing of it");
}

#[test]
fn the_copy_of_a_gateway_is_as_old() {
    let mut t = with("block-data-gateway-copy", "end_gateway{Age:300L}", 5);
    cmd(&mut t, "clone 3 -60 3 3 -60 3 5 -60 3");
    assert_eq!(t.block_entity_data([5, -60, 3]).unwrap().long("Age"), Some(305));
}

/// `/loot` asks `canPlaceItem`: a slot of a shelf that holds as much as fits of the new item takes none, nothing
/// at all counts as something of which one fits, and a shulker box takes another one (hoppers may not do that).
#[test]
fn loot_goes_where_the_block_takes_it() {
    let mut t = with("block-data-loot", "oak_shelf{Items:[{Slot:0b,id:\"minecraft:stone\",count:64},{Slot:1b,id:\"minecraft:stone\",count:3}]}", 0);
    cmd(&mut t, "setblock 5 -60 3 stone");
    cmd(&mut t, "setblock 6 -60 3 red_shulker_box");
    let items = |t: &mut TestSim, x: i32| -> Vec<(i32, String, i64)> {
        let c = t.block_entity_data([x, -60, 3]).unwrap();
        let of = |c: &Compound| (c.int("Slot").unwrap() as i32, c.str("id").unwrap()["minecraft:".len()..].to_string(), c.int("count").unwrap() as i64);
        c.list("Items").unwrap_or(&[]).iter().filter_map(|t| t.as_compound()).map(of).collect()
    };
    let is = |slots: &[(i32, &str, i64)]| slots.iter().map(|(s, n, c)| (*s, n.to_string(), *c)).collect::<Vec<_>>();
    cmd(&mut t, "loot replace block 3 -60 3 container.0 3 mine 5 -60 3");
    assert_eq!(items(&mut t, 3), is(&[(0, "stone", 64), (1, "stone", 3)]), "nothing for the first, and nothing lies nowhere");
    cmd(&mut t, "loot replace block 3 -60 3 container.1 1 mine 5 -60 3");
    assert_eq!(items(&mut t, 3), is(&[(0, "stone", 64), (1, "cobblestone", 1)]));
    cmd(&mut t, "loot insert 6 -60 3 mine 6 -60 3");
    cmd(&mut t, "loot replace block 6 -60 3 container.4 mine 6 -60 3");
    assert_eq!(items(&mut t, 6), is(&[(0, "red_shulker_box", 1), (4, "red_shulker_box", 1)]));
}

#[test]
fn music_goes_on_until_the_disc_changes() {
    let mut t = with("block-data-music", "jukebox[has_record=true]{RecordItem:{id:\"minecraft:music_disc_cat\",count:1},ticks_since_song_started:50L}", 2);
    let ticks = |t: &mut TestSim| data(t).long("ticks_since_song_started");
    assert_eq!(ticks(&mut t), Some(52));
    cmd(&mut t, "data remove block 3 -60 3 ticks_since_song_started");
    assert_eq!(ticks(&mut t), Some(52), "the data says nothing of the music");
    cmd(&mut t, "data modify block 3 -60 3 ticks_since_song_started set value 80L");
    assert_eq!(ticks(&mut t), Some(80));
    cmd(&mut t, "data modify block 3 -60 3 RecordItem.id set value \"minecraft:music_disc_far\"");
    t.run_tick();
    let c = data(&mut t);
    assert_eq!(c.compound("RecordItem").and_then(|c| c.str("id")), Some("minecraft:music_disc_far"));
}
