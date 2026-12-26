//! Players who sit, lie and crawl because a plugin has them do so (`plugin_poses.rs`, `whole.rs`).

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::attribute as at;
use crate::game::mirage::LID;
use crate::game::player::PlayedOn;
use crate::game::stance::pose;
use crate::plugin::{self as pl, BodyPose, Host};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// What a player's game is told of what is over their head.
fn lids(rx: &mut Rx) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::ShoveNobody(who) => out.push(format!("{} shove nobody", who.len())),
            Event::MobsShown(l) => out.push(format!("{} come", l.len())),
            Event::MobsHidden(l) => out.push(format!("{} go", l.len())),
            Event::MobUpdates(l) => out.push(format!("{} move", l.list.len())),
            Event::Lights(l) => out.push(format!("{} lids", l.values().filter(|v| **v == LID).count())),
            Event::Flight(f) => out.push(format!("still: {}", f.still)),
            _ => {}
        }
    }
    out
}

fn at(x: f64, y: f64, z: f64, yaw: f32) -> pl::Location {
    pl::Location { dimension: super::plugins::api_dim(crate::world::dim::Dim::Overworld), x, y, z, yaw, pitch: 0.0 }
}

fn step(s: &mut Sim, id: i32) -> u8 {
    s.stance_tick(id);
    s.keep_flat();
    s.players.get_mut(&id).unwrap().show_stance();
    s.players[&id].stance_shown.pose
}

#[test]
fn a_java_player_crawls_under_a_lid() {
    let mut s = sim("pose_java");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    lids(&mut rx);
    s.set_pose(id, Some(BodyPose::Crawling)).unwrap();
    assert_eq!((step(&mut s, id), s.pose(id)), (pose::SWIMMING, Some(BodyPose::Crawling)));
    assert_eq!(lids(&mut rx), ["404 shove nobody", "2 come"]);
    let look = s.players[&id].look();
    assert!(look.stance.crawling() && look.stance.flat);
    // It goes along with them, once they are away from under its middle.
    for (x, told) in [(0.55, vec![]), (0.7, vec!["1 move"]), (0.75, vec![])] {
        s.players.get_mut(&id).unwrap().snap.pos.x = x;
        step(&mut s, id);
        assert_eq!(lids(&mut rx), told, "at {x}");
    }
    s.set_pose(id, None).unwrap();
    assert_eq!((step(&mut s, id), s.pose(id)), (pose::STANDING, None));
    assert_eq!(lids(&mut rx), ["2 go"]);
}

/// Versions that draw the heads of shulkers nobody is to see get four that are too small for it.
#[test]
fn an_older_java_player_crawls_under_four_tiny_ones() {
    let mut s = sim("pose_older");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().played_on = Arc::new(PlayedOn { version: "1.21.1".into(), ..Default::default() });
    s.set_pose(id, Some(BodyPose::Crawling)).unwrap();
    lids(&mut rx);
    step(&mut s, id);
    assert_eq!(lids(&mut rx), ["404 shove nobody", "8 come"]);
    s.players.get_mut(&id).unwrap().snap.pos.x = 0.7;
    step(&mut s, id);
    assert_eq!(lids(&mut rx), ["4 move"]);
    s.set_pose(id, None).unwrap();
    step(&mut s, id);
    assert_eq!(lids(&mut rx), ["8 go"]);
}

#[test]
fn a_bedrock_player_crawls_under_barriers() {
    let mut s = sim("pose_bedrock");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    lids(&mut rx);
    s.set_pose(id, Some(BodyPose::Crawling)).unwrap();
    assert_eq!((step(&mut s, id), lids(&mut rx)), (pose::SWIMMING, vec!["9 lids".to_string()]));
    let over = |s: &Sim| Sim::lights_in(&s.players[&id], s.dim()).into_keys().collect::<Vec<_>>();
    assert_eq!((over(&s)[0], over(&s)[8]), ([-1, -59, -1], [1, -59, 1]));
    // On a slab they are half a block higher: the barrier is where it leaves room to crawl.
    s.players.get_mut(&id).unwrap().snap.pos.y = -59.5;
    step(&mut s, id);
    assert_eq!((over(&s)[0], lids(&mut rx)), ([-1, -58, -1], vec!["9 lids".to_string()]));
    // Lights of plugins are there as well, and stay.
    let light = pl::ShownLight { pos: pl::BlockPos { x: 5, y: -59, z: 5, dimension: super::plugins::api_dim(s.dim()) }, level: 9 };
    s.plug_show_lights("a", id, vec![light]).unwrap();
    assert_eq!(over(&s).len(), 10);
    s.set_pose(id, None).unwrap();
    assert_eq!(over(&s), [[5, -59, 5]]);
}

#[test]
fn who_lies_stays_where_they_are() {
    let mut s = sim("pose_lie");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().refresh_attrs();
    let speed = |s: &Sim| s.players[&id].attr_values[at::MOVEMENT_SPEED as usize];
    let walks = speed(&s);
    lids(&mut rx);
    s.set_pose(id, Some(BodyPose::Lying)).unwrap();
    assert_eq!((step(&mut s, id), speed(&s)), (pose::SLEEPING, 0.0));
    assert_eq!(lids(&mut rx), ["still: true", "404 shove nobody", "2 come"]);
    // Others see them asleep; their own game is not to think that they are in a bed.
    let stance = s.players[&id].stance_shown;
    assert_eq!((stance.for_themselves().pose, s.players[&id].sleep.bed), (pose::SWIMMING, None));
    // From lying to crawling: they can go again.
    s.set_pose(id, Some(BodyPose::Crawling)).unwrap();
    assert_eq!((step(&mut s, id), speed(&s)), (pose::SWIMMING, walks));
    s.plugin_players_clear();
    assert_eq!((step(&mut s, id), s.pose(id)), (pose::STANDING, None));
}

#[test]
fn they_get_up_by_themselves() {
    let mut s = sim("pose_up");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let down = |s: &mut Sim| s.set_pose(id, Some(BodyPose::Crawling));
    down(&mut s).unwrap();
    s.handle(ToGame::Sneak { id, sneaking: true });
    assert_eq!(s.pose(id), None);
    // (Holding the key on does not get them up from the next one.)
    down(&mut s).unwrap();
    step(&mut s, id);
    assert!(s.pose(id).is_some());
    s.handle(ToGame::Sneak { id, sneaking: false });
    assert!(s.pose(id).is_some());
    // Sitting down on something, or dying.
    s.sit_at(id, at(0.5, -60.0, 0.5, 90.0)).unwrap();
    step(&mut s, id);
    assert_eq!(s.pose(id), None);
    assert_eq!(down(&mut s).unwrap_err(), "they are riding something");
    s.stop_riding(id);
    down(&mut s).unwrap();
    s.players.get_mut(&id).unwrap().gamemode = 3;
    step(&mut s, id);
    assert_eq!(s.pose(id), None);
    assert!(s.set_pose(999_999, None).is_err());
}

#[test]
fn anybody_sits_down_anywhere() {
    let mut s = sim("pose_sit");
    let (id, _rx) = join(&mut s, [3.5, -60.0, 0.5]);
    s.world.set_block(0, -60, 0, st("oak_stairs", &[("facing", "west")]));
    // On the lower half of the stairs, looking away from the upper one.
    s.sit_at(id, at(0.5, -59.5, 0.5, -90.0)).unwrap();
    let seat = s.players[&id].vehicle.expect("a seat");
    assert_eq!((s.mobs.list[&seat].pos, s.players[&id].snap.pos.yaw), ([0.5, -59.5, 0.5], -90.0));
    // They get up before it.
    s.stop_riding(id);
    let p = s.players[&id].feet();
    assert_eq!([p[0].floor(), p[1], p[2].floor()], [1.0, -60.0, 0.0]);
    // On the ground they get up where they sat.
    s.sit_at(id, at(5.25, -60.0, 5.75, 0.0)).unwrap();
    s.stop_riding(id);
    assert_eq!(s.players[&id].feet(), [5.25, -60.0, 5.75]);
    // The seat goes with the block, and when nobody sits there.
    s.sit_at(id, at(0.5, -59.5, 0.5, -90.0)).unwrap();
    s.seats_tick();
    assert!(s.players[&id].vehicle.is_some());
    s.world.set_block(0, -60, 0, 0);
    for _ in 0..3 {
        s.seats_tick();
    }
    assert!(s.players[&id].vehicle.is_none() && s.eng.seats.is_empty());
    let end = pl::Location { dimension: super::plugins::api_dim(crate::world::dim::Dim::End), ..at(0.5, 70.0, 0.5, 0.0) };
    assert!(s.sit_at(id, end).is_err());
}
