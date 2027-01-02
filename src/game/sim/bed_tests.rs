//! Beds, sleeping, spawn points and respawn anchors (bed.rs).

use super::bed::*;
use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::update::*;
use super::*;
use crate::nbt::Tag;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

/// The translation keys of the messages in `evs` (overlay or not).
fn messages(evs: &[Arc<Event>], overlay: bool) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::Message { text, overlay: o } if *o == overlay => Some(text.to_plain()),
            _ => None,
        })
        .collect()
}

fn said(evs: &[Arc<Event>], overlay: bool, key: &str) -> bool {
    let want = crate::text::Text::key(key).to_plain();
    messages(evs, overlay).contains(&want)
}

/// Netherrack to stand on at y 63 and nothing above it, whatever the test world's Nether is.
fn nether_floor(s: &mut Sim) {
    s.enter(Dim::Nether);
    for x in -4..=4 {
        for z in -4..=4 {
            s.set_block_flags([x, 63, z], st("netherrack", &[]), fl::CLIENTS);
            for y in 64..68 {
                s.set_block_flags([x, y, z], ids::AIR, fl::CLIENTS);
            }
        }
    }
}

/// A bed with its foot at `foot`, the head toward `facing`.
pub(super) fn bed(s: &mut Sim, name: &str, foot: P, facing: &str) -> P {
    let d = kind::DIR_NAMES.iter().position(|n| *n == facing).unwrap() as u8;
    let head = rel(foot, d);
    let f = st(name, &[("facing", facing), ("part", "foot"), ("occupied", "false")]);
    s.set_block_flags(foot, f, fl::CLIENTS | fl::KNOWN_SHAPE);
    s.set_block_flags(head, st(name, &[("facing", facing), ("part", "head"), ("occupied", "false")]), fl::CLIENTS | fl::KNOWN_SHAPE);
    head
}

pub(super) fn night(s: &mut Sim) {
    s.set_clock(crate::game::time::OVERWORLD, 18000);
}

pub(super) fn right_click(s: &mut Sim, id: i32, at: P) {
    s.enter_player(id);
    s.use_item_on(id, 0, at[0], at[1], at[2], 1, [0.5, 0.5, 0.5], false);
    s.flush();
}

/// A level tick as far as sleeping goes: the night check, then each player.
fn tick(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.enter(Dim::Overworld);
        s.sleep_level_tick();
        let ids: Vec<i32> = s.players.keys().copied().collect();
        for id in ids {
            s.sleep_tick(id);
        }
        s.flush();
    }
}

fn give(s: &mut Sim, id: i32, item: &str, n: u8) {
    let p = s.players.get_mut(&id).unwrap();
    let slot = p.inv.selected;
    p.inv.set(slot, ItemStack::new(items::item_id(item).unwrap(), n));
}

#[test]
fn dimension_rules_come_from_the_data_pack() {
    let now = |d, a| Now::on_day(d, 0).at(a, || 0);
    let rules = |d| (BedRule::read(&now(d, Attr::BED_RULE)), BedRule::read(&now(d, Attr::STRAW_BED_RULE)), now(d, Attr::RESPAWN_ANCHOR_WORKS).as_bool());
    let (bed, straw, anchor_works) = rules(Dim::Overworld);
    assert_eq!((bed.can_sleep, bed.can_set_spawn, bed.destroy_on_use), (When::Dark, When::Always, false));
    assert_eq!(bed.error, Some(crate::text::Text::key("block.minecraft.bed.no_sleep")));
    assert_eq!((straw.can_set_spawn, straw.destroy_on_leave), (When::Never, true));
    assert!(!anchor_works);
    let (bed, straw, anchor_works) = rules(Dim::Nether);
    assert!(bed.destroy_on_use && straw.destroy_on_use && anchor_works);
    assert_eq!(bed.can_sleep, When::Never);
    let (bed, _, anchor_works) = rules(Dim::End);
    assert!(bed.destroy_on_use && !anchor_works);
    // `sleepersNeeded`: at least one, rounded up.
    assert_eq!(SleepCount { active: 3, sleeping: 0 }.needed(50), 2);
    assert_eq!(SleepCount { active: 0, sleeping: 0 }.needed(100), 1);
    assert_eq!(SleepCount { active: 4, sleeping: 0 }.needed(0), 1);
}

#[test]
fn sleeping_through_the_night() {
    let mut s = sim("bed-night");
    let head = bed(&mut s, "red_bed", [0, -60, 0], "south");
    let (a, mut ra) = join(&mut s, [2.5, -60.0, 0.5]);
    drain(&mut ra);

    // By day: the spawn point is set, but no sleeping.
    right_click(&mut s, a, [0, -60, 0]);
    let evs = drain(&mut ra);
    assert!(said(&evs, false, "block.minecraft.set_spawn"), "{:?}", messages(&evs, false));
    assert!(said(&evs, true, "block.minecraft.bed.no_sleep"), "{:?}", messages(&evs, true));
    assert!(s.players[&a].sleep.bed.is_none());
    let spawn = Spawn::of(&s.players[&a]).unwrap();
    assert_eq!((spawn.dim, spawn.pos, spawn.forced), (Dim::Overworld, head, false));

    // At night: into bed (the foot was clicked; the head is where it happens).
    night(&mut s);
    right_click(&mut s, a, [0, -60, 0]);
    let evs = drain(&mut ra);
    assert!(!said(&evs, false, "block.minecraft.set_spawn"), "the same spawn point again says nothing");
    assert_eq!(s.players[&a].sleep.bed, Some(head));
    let p = s.players[&a].snap.pos;
    assert_eq!((p.x, p.y, p.z), (0.5, -60.0 + 0.5625 + 0.125, 1.5));
    assert!(evs.iter().any(|e| matches!(&**e, Event::Sleeping { id, bed: Some(b) } if *id == a && *b == head)));
    assert!(evs.iter().any(|e| matches!(&**e, Event::Teleport(_))));
    for q in [[0, -60, 0], head] {
        assert_eq!(s.prop(q, "occupied"), "true", "both halves are occupied");
    }
    // The only player is asleep: "Sleeping through this night".
    assert!(said(&evs, true, "sleep.skipping_night"), "{:?}", messages(&evs, true));

    // Moving is ignored while asleep.
    s.moved(a, Pos { x: 0.7, ..p });
    assert_eq!(s.players[&a].snap.pos, p);

    // A hundred ticks of deep sleep, then morning.
    tick(&mut s, 99);
    assert_eq!(s.players[&a].sleep.bed, Some(head), "not long enough yet");
    tick(&mut s, 2);
    assert!(s.players[&a].sleep.bed.is_none(), "woken by the morning");
    assert_eq!(s.time.day_time() % 24000, 0, "the clock moved to the wake-up time");
    // 100 on waking, and the same tick's player tick counts on.
    assert_eq!(s.players[&a].sleep.counter, 101);
    assert_eq!(s.prop(head, "occupied"), "false");
    let p = s.players[&a].snap.pos;
    assert!(p.y == -60.0 && (p.x - 0.5).abs() >= 1.0 || (p.z - 1.5).abs() >= 1.0, "standing beside the bed at {p:?}");
    let evs = drain(&mut ra);
    assert!(evs.iter().any(|e| matches!(&**e, Event::Sleeping { id, bed: None } if *id == a)));
    // The counter runs out after waking.
    tick(&mut s, 10);
    assert_eq!(s.players[&a].sleep.counter, 0);
}

/// `LivingEntity.startSleeping`: whoever sits in a cart gets out of it into the bed.
#[test]
fn getting_into_bed_from_a_cart() {
    let mut s = sim("bed-cart");
    let head = bed(&mut s, "red_bed", [0, -60, 0], "south");
    let (a, _ra) = join(&mut s, [2.5, -60.0, 0.5]);
    night(&mut s);
    let cart = s.summon("minecart", [2.5, -60.0, 0.5]).unwrap();
    assert!(s.start_riding(a, cart, true));
    right_click(&mut s, a, head);
    let p = &s.players[&a];
    assert_eq!((p.sleep.bed, p.vehicle.is_some(), p.snap.pos.x, p.snap.pos.z), (Some(head), false, 0.5, 1.5));
    assert!(s.mobs.list[&cart].passengers.is_empty());
}

#[test]
fn half_the_players_asleep_is_not_enough() {
    let mut s = sim("bed-two");
    bed(&mut s, "white_bed", [0, -60, 0], "north");
    let (a, mut ra) = join(&mut s, [1.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [5.5, -60.0, 5.5]);
    night(&mut s);
    drain(&mut ra);
    drain(&mut rb);
    right_click(&mut s, a, [0, -60, 0]);
    assert!(s.players[&a].sleep.bed.is_some());
    let evs = drain(&mut rb);
    assert!(messages(&evs, true).iter().any(|m| m.contains('1') && m.contains('2')), "1/2 players sleeping: {:?}", messages(&evs, true));
    tick(&mut s, 150);
    assert!(s.players[&a].sleep.bed.is_some(), "still night");
    assert_eq!(s.time.day_time(), 18000);
    // At 50% one is enough.
    s.rules.set("players_sleeping_percentage", 50);
    tick(&mut s, 1);
    assert!(s.players[&a].sleep.bed.is_none());
    let _ = b;
}

/// The numbers a Bedrock player's bed screen shows (tools/bedrock_diff, `sleepers`).
#[test]
fn bedrock_players_are_told_how_many_sleep() {
    let mut s = sim("bed-count");
    let head = bed(&mut s, "white_bed", [0, -60, 0], "north");
    let (a, mut ra) = join(&mut s, [1.5, -60.0, 0.5]);
    s.players.get_mut(&a).unwrap().snap.edition = Edition::Bedrock;
    night(&mut s);
    drain(&mut ra);
    let mut told = |s: &mut Sim| {
        tick(s, 1);
        drain(&mut ra).iter().filter_map(|e| if let Event::BedrockSleepers { able, needed, sleeping } = **e { Some((able, needed, sleeping)) } else { None }).collect::<Vec<_>>()
    };
    let (b, mut rb) = join(&mut s, [5.5, -60.0, 5.5]);
    drain(&mut rb);
    assert_eq!(told(&mut s), [(true, 2, 0)], "somebody comes");
    right_click(&mut s, a, head);
    assert_eq!(told(&mut s), [(true, 2, 1)]);
    s.leave_bed(a);
    assert_eq!(told(&mut s), [(true, 2, 0)]);
    assert_eq!(told(&mut s), []);
    s.rules.set("players_sleeping_percentage", 101);
    right_click(&mut s, a, head);
    assert_eq!(told(&mut s), [(false, 3, 1)], "no sleep passes this night");
    s.players.get_mut(&b).unwrap().gamemode = 3;
    assert_eq!(told(&mut s), [(false, 2, 1)], "spectators need no sleep");
    assert!(!drain(&mut rb).iter().any(|e| matches!(**e, Event::BedrockSleepers { .. })), "Java players read it");
}

#[test]
fn getting_up_and_being_woken() {
    let mut s = sim("bed-wake");
    let head = bed(&mut s, "blue_bed", [0, -60, 0], "east");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 2.5]);
    night(&mut s);
    right_click(&mut s, a, head);
    assert_eq!(s.players[&a].sleep.bed, Some(head));
    drain(&mut ra);
    // "Leave Bed".
    s.leave_bed(a);
    assert!(s.players[&a].sleep.bed.is_none());
    assert_eq!(s.players[&a].sleep.counter, 100, "not forceful");
    assert_eq!(s.prop(head, "occupied"), "false");
    assert_eq!(s.prop([0, -60, 0], "occupied"), "false");
    // Hurt in bed: woken forcefully.
    right_click(&mut s, a, head);
    assert!(s.players[&a].sleep.bed.is_some());
    s.hurt(a, 1.0, DamageKind::Generic, None, 0.0);
    assert!(s.players[&a].sleep.bed.is_none());
    assert_eq!(s.players[&a].sleep.counter, 0);
    // The bed breaks under a sleeper.
    right_click(&mut s, a, head);
    assert!(s.players[&a].sleep.bed.is_some());
    s.set_and_update(head, ids::AIR);
    assert_eq!(s.bs([0, -60, 0]), ids::AIR, "the foot goes with the head");
    tick(&mut s, 1);
    assert!(s.players[&a].sleep.bed.is_none());
    // Morning without a night skip (a 0% rule never skips): the day wakes them.
    let head = bed(&mut s, "blue_bed", [0, -60, 0], "east");
    right_click(&mut s, a, head);
    assert!(s.players[&a].sleep.bed.is_some());
    s.rules.set("players_sleeping_percentage", 101);
    s.set_clock(crate::game::time::OVERWORLD, 24000 + 1000);
    tick(&mut s, 1);
    assert!(s.players[&a].sleep.bed.is_none(), "day wakes sleepers");
}

#[test]
fn what_stops_a_player_from_sleeping() {
    let mut s = sim("bed-problems");
    let head = bed(&mut s, "green_bed", [0, -60, 0], "south");
    night(&mut s);
    // Too far: more than 3 blocks across or 2 up.
    let (a, mut ra) = join(&mut s, [4.2, -60.0, 0.5]);
    drain(&mut ra);
    right_click(&mut s, a, head);
    assert!(said(&drain(&mut ra), true, "block.minecraft.bed.too_far_away"));
    // Something solid above the bed.
    s.players.get_mut(&a).unwrap().snap.pos.x = 1.5;
    s.set_block_flags(rel(head, UP), st("stone", &[]), fl::CLIENTS);
    right_click(&mut s, a, head);
    assert!(said(&drain(&mut ra), true, "block.minecraft.bed.obstructed"));
    s.set_block_flags(rel(head, UP), ids::AIR, fl::CLIENTS);
    // A monster nearby (creative players don't care).
    s.summon("zombie", [4.5, -60.0, 4.5]).unwrap();
    right_click(&mut s, a, head);
    assert!(said(&drain(&mut ra), true, "block.minecraft.bed.not_safe"));
    assert!(s.players[&a].sleep.bed.is_none());
    s.players.get_mut(&a).unwrap().gamemode = 1;
    right_click(&mut s, a, head);
    assert!(s.players[&a].sleep.bed.is_some());
    // Someone else already in it.
    let (b, mut rb) = join(&mut s, [1.5, -60.0, 1.5]);
    drain(&mut rb);
    right_click(&mut s, b, head);
    assert!(said(&drain(&mut rb), true, "block.minecraft.bed.occupied"));
}

#[test]
fn beds_explode_in_the_nether() {
    let mut s = sim("bed-nether");
    nether_floor(&mut s);
    let head = bed(&mut s, "red_bed", [0, 64, 0], "south");
    let (a, mut ra) = join(&mut s, [2.5, 64.0, 0.5]);
    s.players.get_mut(&a).unwrap().snap.dim = Dim::Nether;
    s.enter_player(a);
    drain(&mut ra);
    right_click(&mut s, a, head);
    assert_eq!(s.bs(head), ids::AIR);
    assert_eq!(s.bs([0, 64, 0]), ids::AIR);
    assert!(s.players[&a].health < 20.0, "hurt by the blast");
    assert!(Spawn::of(&s.players[&a]).is_none(), "no spawn point");
    let evs = drain(&mut ra);
    assert!(evs.iter().any(|e| matches!(&**e, Event::Explosion { .. })));
    assert!(evs.iter().any(|e| matches!(&**e, Event::Hurt { kind: DamageKind::BadRespawnPoint, .. })));
}

#[test]
fn straw_beds_never_set_spawn_and_fall_apart() {
    let mut s = sim("bed-straw");
    let head = bed(&mut s, "straw_bed", [0, -60, 0], "south");
    let (a, mut ra) = join(&mut s, [2.5, -60.0, 0.5]);
    night(&mut s);
    right_click(&mut s, a, head);
    assert_eq!(s.players[&a].sleep.bed, Some(head));
    let p = s.players[&a].snap.pos;
    assert_eq!(p.y, -60.0 + 0.25 + 0.125, "lying on the straw");
    assert!(Spawn::of(&s.players[&a]).is_none());
    drain(&mut ra);
    s.leave_bed(a);
    assert_eq!(s.bs(head), ids::AIR, "gone when left");
    assert_eq!(s.bs([0, -60, 0]), ids::AIR);
}

#[test]
fn respawning_at_a_bed() {
    let mut s = sim("bed-respawn");
    let head = bed(&mut s, "red_bed", [10, -60, 10], "south");
    let (a, mut ra) = join(&mut s, [12.5, -60.0, 10.5]);
    right_click(&mut s, a, head);
    assert!(Spawn::of(&s.players[&a]).is_some());
    // Respawns beside the bed, facing it.
    match s.find_respawn(a, true) {
        Respawn::At(Dim::Overworld, at, yaw, pitch) => {
            assert!((at[0] - 10.5).abs() <= 2.0 && (at[2] - 11.5).abs() <= 2.0 && at[1] == -60.0, "{at:?}");
            assert!(head != [at[0].floor() as i32, -60, at[2].floor() as i32]);
            assert_eq!(pitch, 0.0);
            assert!((-180.0..180.0).contains(&yaw));
        }
        r => panic!("{r:?}"),
    }
    // The bed broke: the world spawn, "no respawn block", and the spawn point is forgotten.
    s.set_and_update(head, ids::AIR);
    drain(&mut ra);
    let (d, ..) = s.respawn_target(a, true, true);
    assert_eq!(d, Dim::Overworld);
    let evs = drain(&mut ra);
    assert!(evs.iter().any(|e| matches!(&**e, Event::Cmd(c) if matches!(**c, super::command_out::CmdEvent::NoRespawnBlock))));
    assert!(Spawn::of(&s.players[&a]).is_none());
}

#[test]
fn respawn_anchors() {
    let mut s = sim("bed-anchor");
    let at = [0, -60, 0];
    s.set_block_flags(at, st("respawn_anchor", &[("charges", "0")]), fl::CLIENTS);
    let (a, mut ra) = join(&mut s, [2.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [2.5, 64.0, 0.5]);
    s.players.get_mut(&b).unwrap().snap.dim = Dim::Nether;
    // Empty: an empty hand does nothing.
    right_click(&mut s, a, at);
    assert_eq!(s.prop(at, "charges"), "0");
    // Glowstone charges it, one at a time.
    give(&mut s, a, "glowstone", 2);
    right_click(&mut s, a, at);
    right_click(&mut s, a, at);
    assert_eq!(s.prop(at, "charges"), "2");
    assert!(s.players[&a].inv.held().is_empty(), "both used");
    // In the overworld, using it explodes it.
    drain(&mut ra);
    right_click(&mut s, a, at);
    assert_eq!(s.bs(at), ids::AIR);
    assert!(drain(&mut ra).iter().any(|e| matches!(&**e, Event::Hurt { kind: DamageKind::BadRespawnPoint, .. })));

    // In the Nether it sets the spawn point; respawning uses a charge.
    nether_floor(&mut s);
    let at = [0, 64, 0];
    s.set_block_flags(at, st("respawn_anchor", &[("charges", "2")]), fl::CLIENTS);
    s.enter_player(b);
    drain(&mut rb);
    right_click(&mut s, b, at);
    let evs = drain(&mut rb);
    assert!(said(&evs, false, "block.minecraft.set_spawn"));
    assert!(evs.iter().any(|e| matches!(&**e, Event::SpawnPoint { dim: Dim::Nether, pos } if *pos == at)));
    assert_eq!(s.bs(at), st("respawn_anchor", &[("charges", "2")]), "not used up by setting");
    s.enter(Dim::Overworld);
    match s.find_respawn(b, true) {
        Respawn::At(Dim::Nether, p, ..) => assert!((p[0] - 0.5).abs() <= 1.0 && (p[2] - 0.5).abs() <= 1.0 && p[1] == 64.0, "{p:?}"),
        r => panic!("{r:?}"),
    }
    s.enter(Dim::Nether);
    assert_eq!(s.prop(at, "charges"), "1");
    // Credits and the End exit don't use charges.
    s.find_respawn(b, false);
    assert_eq!(s.prop(at, "charges"), "1");
    s.find_respawn(b, true);
    assert_eq!(s.prop(at, "charges"), "0");
    // Out of charges: missing.
    assert_eq!(s.find_respawn(b, true), Respawn::Missing);
    // The deplete sound goes to the player alone, where the anchor is.
    s.respawn_anchor_sound(b);
    assert!(drain(&mut rb).iter().any(|e| matches!(&**e, Event::Sound { java: "block.respawn_anchor.deplete", .. })));
}

#[test]
fn anchors_next_to_water_shield_what_is_behind_them() {
    let blast = |water: bool| {
        let mut s = sim(&format!("bed-anchor-water-{water}"));
        let at = [0, -60, 0];
        s.set_block_flags(at, st("respawn_anchor", &[("charges", "1")]), fl::CLIENTS);
        if water {
            s.set_block_flags([1, -60, 0], ids::WATER, fl::CLIENTS);
        }
        // Planks around, at a distance the blast reaches.
        for x in -3..=3 {
            s.set_block_flags([x, -60, -2], st("oak_planks", &[]), fl::CLIENTS);
        }
        let (a, _ra) = join(&mut s, [0.5, -60.0, 3.5]);
        s.players.get_mut(&a).unwrap().gamemode = 1;
        right_click(&mut s, a, at);
        (-3..=3).filter(|&x| s.bs([x, -60, -2]) != ids::AIR).count()
    };
    let (dry, wet) = (blast(false), blast(true));
    assert!(dry < 7, "the blast breaks planks ({dry} left)");
    assert_eq!(wet, 7, "the anchor's spot stops every ray");
}

#[test]
fn stand_up_spots() {
    let mut s = sim("bed-stand");
    let head = bed(&mut s, "red_bed", [0, -60, 0], "south");
    let (a, _ra) = join(&mut s, [2.5, -60.0, 0.5]);
    night(&mut s);
    // Looking east (yaw -90): get up on the west side, the one looked away from.
    s.players.get_mut(&a).unwrap().snap.pos.yaw = -90.0;
    right_click(&mut s, a, head);
    s.leave_bed(a);
    let p = s.players[&a].snap.pos;
    assert_eq!((p.x, p.y, p.z), (-0.5, -60.0, 1.5), "beside the head, on the west");
    assert!((p.yaw - -90.0).abs() < 1e-3, "facing the bed: {}", p.yaw);
    // Walls all around but in front of the foot.
    for q in [[-1, -60, 1], [-1, -60, 0], [-1, -60, -1], [0, -60, -1], [1, -60, -1], [1, -60, 0], [1, -60, 1], [0, -60, 2], [1, -60, 2], [-1, -60, 2]] {
        s.set_block_flags(q, st("stone", &[]), fl::CLIENTS);
        s.set_block_flags(rel(q, UP), st("stone", &[]), fl::CLIENTS);
    }
    right_click(&mut s, a, head);
    s.leave_bed(a);
    let p = s.players[&a].snap.pos;
    assert_eq!((p.x, p.y, p.z), (0.5, -60.0 + 0.5625, 1.5), "on top of the bed when there is no room: {p:?}");
}

#[test]
fn sleep_is_saved() {
    let mut s = sim("bed-save");
    let head = bed(&mut s, "red_bed", [0, -60, 0], "south");
    let (a, _ra) = join(&mut s, [2.5, -60.0, 0.5]);
    night(&mut s);
    right_click(&mut s, a, head);
    tick(&mut s, 5);
    let c = s.players[&a].to_nbt();
    assert_eq!(c.int("SleepTimer"), Some(5));
    assert!(matches!(c.get("sleeping_pos"), Some(Tag::IntArray(v)) if v[..] == head[..]));
    let mut p = Player::new(s.players[&a].snap.clone(), s.players[&a].tx.clone(), 0);
    p.load_nbt(c);
    assert_eq!(p.sleep.counter, 5);
    assert!(p.sleep.bed.is_none() && p.extra.get("sleeping_pos").is_none(), "woken on loading");
}

/// Whoever lies in a bed is still held by what they stood on before, and the game looks for what
/// is hot below them in that column, at the bed's height.
#[test]
fn magma_beside_the_bed_burns_who_stood_above_it() {
    let mut s = sim("bed-magma");
    let head = bed(&mut s, "red_bed", [0, -60, 0], "south");
    let (a, _ra) = join(&mut s, [1.5, -58.0, 1.5]);
    night(&mut s);
    for (magma, harmed) in [([1, -60, 1], true), ([1, -60, 0], false)] {
        s.command_setblock([1, -60, 0], "stone");
        s.command_setblock([1, -60, 1], "stone");
        s.command_setblock([1, -59, 1], "stone");
        s.command_setblock(magma, "magma_block");
        let p = s.players.get_mut(&a).unwrap();
        (p.health, p.invulnerable) = (20.0, 0);
        (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z) = (1.5, -58.0, 1.5);
        p.stands(true, [1.5, -58.0, 1.5], [0.0; 3]);
        s.player_block_effects(a);
        assert_eq!(s.players[&a].health, 20.0, "stone under the feet");
        right_click(&mut s, a, head);
        assert!(s.players[&a].sleep.bed.is_some());
        s.player_block_effects(a);
        assert_eq!((s.players[&a].health < 20.0, s.players[&a].sleep.bed.is_none()), (harmed, harmed), "{magma:?}");
    }
}
