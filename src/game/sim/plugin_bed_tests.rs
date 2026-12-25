//! Beds of plugins' own, in the game: where they are put, who sleeps in them and comes back to them,
//! what clients of both editions are shown of them, and what they drop.
//! (`data::blocks::TEST_BED`, on the flat test world: grass top at y = -61.)

use super::bed::Respawn;
use super::environment_tests::join;
use super::interact_tests::drain;
use super::plugin_hung_tests::{dropped, hang};
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::data::blocks::{TEST_BED, registry};
use crate::game::blockfx;
use crate::game::mob::poi::{self, Kind};
use crate::plugin::content::tests::with_test_blocks;

const UP: u8 = 1;
const FOOT: P = [2, -60, 5];
const HEAD: P = [2, -60, 4];

type Received = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// Somebody who has just put a bed before them, away from them, and has a bare hand again.
fn at_a_bed(name: &str) -> (TestSim, i32, Received) {
    let mut s = sim(name);
    let (id, rx) = join(&mut s, [2.5, -60.0, 7.5]);
    s.players.get_mut(&id).unwrap().snap.pos.yaw = 180.0;
    hang(&mut s, id, TEST_BED, [FOOT[0], -61, FOOT[2]], UP);
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, ItemStack::EMPTY);
    (s, id, rx)
}

fn lie_down(s: &mut Sim, id: i32) {
    s.set_clock(crate::game::time::OVERWORLD, 18000);
    s.use_item_on(id, 0, FOOT[0], FOOT[1], FOOT[2], UP, [0.5; 3], false);
    s.flush();
}

fn is(part: &str, occupied: bool) -> u16 {
    st(TEST_BED, &[("facing", "north"), ("part", part), ("occupied", if occupied { "true" } else { "false" })])
}

#[test]
fn one_sleeps_in_a_bed_of_a_plugin_and_comes_back_to_it() {
    let _content = with_test_blocks();
    let (mut s, id, mut rx) = at_a_bed("plugin_bed");
    assert_eq!((s.bs(FOOT), s.bs(HEAD)), (is("foot", false), is("head", false)));

    lie_down(&mut s, id);
    assert_eq!(s.players[&id].sleep.bed, Some(HEAD));
    assert_eq!((s.bs(FOOT), s.bs(HEAD)), (is("foot", true), is("head", true)));
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::Sleeping { bed: Some(HEAD), .. })));
    for _ in 0..102 {
        s.enter(Dim::Overworld);
        s.sleep_level_tick();
        s.sleep_tick(id);
        s.flush();
    }
    assert!(s.players[&id].sleep.bed.is_none() && s.time.day_time() % 24000 < 10, "the night has passed");
    assert_eq!(s.bs(HEAD), is("head", false));
    match s.find_respawn(id, true) {
        Respawn::At(Dim::Overworld, at, ..) => assert!((at[0] - 2.5).abs() <= 2.0 && (at[2] - 4.5).abs() <= 2.5 && at[1] == -60.0, "{at:?}"),
        r => panic!("{r:?}"),
    }
}

#[test]
fn a_bed_of_a_plugin_goes_as_a_whole_and_drops_once() {
    let _content = with_test_blocks();
    let (mut s, ..) = at_a_bed("plugin_bed_drops");
    for broken in [HEAD, FOOT] {
        s.set_block_flags(FOOT, is("foot", false), fl::CLIENTS | fl::KNOWN_SHAPE);
        s.set_block_flags(HEAD, is("head", false), fl::CLIENTS | fl::KNOWN_SHAPE);
        dropped(&mut s);
        s.destroy_block_world(broken, true, 512);
        s.flush();
        assert_eq!((s.bs(FOOT), s.bs(HEAD)), (ids::AIR, ids::AIR));
        let left = dropped(&mut s);
        assert!(left.len() <= 1 && left.iter().all(|id| id == TEST_BED), "{left:?}");
        assert!(broken == FOOT || left.len() == 1, "the head half drops it");
    }
}

/// To villagers it is a home, by its head, and to the tables of blocks a bed.
#[test]
fn a_bed_of_a_plugin_is_a_home() {
    let _content = with_test_blocks();
    let r = registry();
    assert_eq!((poi::kind_of(is("head", false)), poi::kind_of(is("foot", false))), (Some(Kind::Home), None));
    assert_eq!(r.acts_as(is("head", false)), "blue_bed");
    let index = r.block_index(is("head", false));
    assert!(["beds", "villagers_can_sleep_on_bed"].iter().all(|tag| crate::data::items::tags().block(tag).unwrap().contains(index)));
}

/// Java's players see the same bed whether somebody is in it or not, and Bedrock's one of the
/// game's for as long as somebody is.
#[test]
fn who_sleeps_lies_in_a_bed_on_both_editions() {
    let _content = with_test_blocks();
    let (r, bedrock) = (registry(), crate::data::java_to_bedrock());
    for part in ["foot", "head"] {
        let (empty, taken) = (is(part, false), is(part, true));
        let shown = crate::data::java_blocks::shown(empty);
        assert_eq!(shown, crate::data::java_blocks::shown(taken));
        assert!(r.block_of(shown).name.ends_with("_bed") && r.prop(shown, "part") == Some(part) && r.prop(shown, "facing") == Some("north"));

        let blue = st("blue_bed", &[("facing", "north"), ("part", part), ("occupied", "true")]);
        assert_eq!(bedrock[taken as usize], bedrock[blue as usize]);
        assert_ne!(bedrock[empty as usize], bedrock[taken as usize]);
        // (Such a bed gets its colour from its block entity.)
        assert!(blockfx::bedrock_block_actor(empty, 0, 0, 0, None).is_none());
        let [actor, like] = [taken, blue].map(|state| blockfx::bedrock_block_actor(state, 0, 0, 0, None).expect("a bed's"));
        assert_eq!(actor, like);
    }
}
