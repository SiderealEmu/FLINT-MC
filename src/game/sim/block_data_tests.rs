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
fn data(t: &TestSim) -> Compound {
    t.block_entity_data(AT).expect("block data")
}

/// The block with this data, after `ticks`.
fn with(name: &str, block: &str, ticks: u32) -> TestSim {
    let mut t = sim(name);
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
        assert_eq!(data(&t).compound("SpawnData"), Some(&pig), "{c}");
    }
    cmd(&mut t, "data remove block 3 -60 3 SpawnCount");
    assert_eq!(data(&t).int("SpawnCount"), Some(4), "and nothing else");
}

#[test]
fn a_vault_keeps_the_parts_that_are_not_there() {
    let mut t = with("block-data-vault", "vault{server_data:{total_ejections_needed:4},shared_data:{connected_particles_range:4d}}", 1);
    cmd(&mut t, "data remove block 3 -60 3 server_data");
    assert_eq!(data(&t).compound("server_data").and_then(|c| c.int("total_ejections_needed")), Some(4));
    cmd(&mut t, "data modify block 3 -60 3 shared_data set value []");
    assert_eq!(data(&t).compound("shared_data").and_then(|c| c.double("connected_particles_range")), Some(4.0));
}

#[test]
fn a_gateway_at_work_takes_what_it_is_told() {
    let mut t = with("block-data-gateway", "end_gateway{Age:300L}", 3);
    cmd(&mut t, "data merge block 3 -60 3 {exit_portal:[I;1,-60,1],ExactTeleport:1b,Age:500L}");
    for ticks in 0..2 {
        let c = data(&t);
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
        let t = with("block-data-gone", block, 0);
        assert!(data(&t).get(gone).is_none(), "{block}: {:?}", data(&t));
    }
}

#[test]
fn music_goes_on_until_the_disc_changes() {
    let mut t = with("block-data-music", "jukebox{RecordItem:{id:\"minecraft:music_disc_cat\",count:1},ticks_since_song_started:50L}", 2);
    let ticks = |t: &TestSim| data(t).long("ticks_since_song_started");
    assert_eq!(ticks(&t), Some(52));
    cmd(&mut t, "data remove block 3 -60 3 ticks_since_song_started");
    assert_eq!(ticks(&t), Some(52), "the data says nothing of the music");
    cmd(&mut t, "data modify block 3 -60 3 ticks_since_song_started set value 80L");
    assert_eq!(ticks(&t), Some(80));
    cmd(&mut t, "data modify block 3 -60 3 RecordItem.id set value \"minecraft:music_disc_far\"");
    t.run_tick();
    let c = data(&t);
    assert_eq!(c.compound("RecordItem").and_then(|c| c.str("id")), Some("minecraft:music_disc_far"));
}
