//! What plugins know and decide of mobs (`plugin_creatures.rs`): whose they are, sitting, young
//! ones, leads, saddles; and the kennel example, which keeps pets and horses safe.

use super::brain_tests::{calm, run};
use super::environment_tests::join;
use super::interact_tests::{Rx, drain, give, survival};
use super::plugin_mob_tests::new;
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::mob::types_gen::id as ty;
use crate::plugin::{self as pl, BoltCause, Ev, Host, LeadEnd, runtime_tests};

const OVERWORLD: pl::Dimension = pl::Dimension::Overworld;

fn item(id: &str) -> pl::ItemStack {
    pl::ItemStack { id: format!("minecraft:{id}"), count: 1, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None }
}

fn state(s: &mut Sim, id: i32) -> pl::MobState {
    s.get_mob(id).unwrap()
}

fn fence(s: &mut Sim, x: i32, z: i32) -> pl::BlockPos {
    s.set_and_update([x, -60, z], st("oak_fence", &[]));
    pl::BlockPos { dimension: OVERWORLD, x, y: -60, z }
}

fn world(name: &str) -> (TestSim, i32, Rx) {
    let mut s = sim(name);
    calm(&mut s);
    let (me, rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, me);
    (s, me, rx)
}

#[test]
fn plugins_give_pets_and_horses_away() {
    let (mut s, me, _rx) = world("plugin_owner");
    let uuid = s.players[&me].snap.uuid.to_string();
    let wolf = new(&mut s, "minecraft:wolf", 2.5, 0.5, None);
    assert_eq!((state(&mut s, wolf).owner, state(&mut s, wolf).tame, state(&mut s, wolf).sitting), (None, false, false));
    // A wild one does as it likes, and gets up again by itself.
    assert!(s.set_sitting(wolf, true).unwrap_err().contains("belongs to nobody"));
    assert!(s.set_owner(wolf, Some("me")).unwrap_err().contains("no player's UUID"));
    s.set_owner(wolf, Some(&uuid)).unwrap();
    let m = &s.mobs.list[&wolf];
    assert_eq!((m.health, m.max_health()), (40.0, 40.0), "as healthy as one that was tamed with bones");
    s.set_sitting(wolf, true).unwrap();
    let now = state(&mut s, wolf);
    assert_eq!((now.owner.as_deref(), now.tame, now.sitting, now.stays), (Some(uuid.as_str()), true, true, true));
    run(&mut s, 30);
    assert!(state(&mut s, wolf).sitting && s.mobs.list[&wolf].in_sitting_pose());
    // It goes to somebody who is away, sitting and hurt as it is.
    s.mobs.list.get_mut(&wolf).unwrap().health = 11.0;
    let other = Uuid::from_u128(7).to_string();
    s.set_owner(wolf, Some(&other)).unwrap();
    let now = state(&mut s, wolf);
    assert_eq!((now.owner, now.sitting, s.mobs.list[&wolf].health), (Some(other), true, 11.0));
    s.set_owner(wolf, None).unwrap();
    let now = state(&mut s, wolf);
    assert_eq!((now.owner, now.tame, now.sitting), (None, false, false));
    run(&mut s, 30);
    assert!(!s.mobs.list[&wolf].in_sitting_pose());
    // A horse is tame and belongs to somebody, but does not sit.
    let horse = new(&mut s, "minecraft:horse", 4.5, 0.5, None);
    s.set_owner(horse, Some(&uuid)).unwrap();
    assert_eq!((state(&mut s, horse).owner, state(&mut s, horse).tame), (Some(uuid.clone()), true));
    assert!(s.set_sitting(horse, true).unwrap_err().contains("does not sit"));
    let cow = new(&mut s, "minecraft:cow", 6.5, 0.5, None);
    assert!(s.set_owner(cow, Some(&uuid)).unwrap_err().contains("nobody can tame"));
    // Players are no mobs, and neither is a boat.
    let boat = new(&mut s, "minecraft:oak_boat", 6.5, 4.5, None);
    assert!(s.get_mob(me).is_none() && s.get_mob(boat).is_none() && s.get_mob(-7).is_none());
}

#[test]
fn plugins_say_how_old_a_mob_is_and_when_it_is_in_love() {
    let (mut s, me, _rx) = world("plugin_age");
    let cow = new(&mut s, "minecraft:cow", 2.5, 0.5, None);
    s.set_baby(cow, Some(40)).unwrap();
    let now = state(&mut s, cow);
    assert_eq!((now.baby, now.grows_in, now.rests), (true, Some(40), 0));
    assert!(s.set_in_love(cow, 600, None).unwrap_err().contains("too young"));
    run(&mut s, 20);
    assert_eq!(state(&mut s, cow).grows_in, Some(20));
    run(&mut s, 21);
    assert_eq!((state(&mut s, cow).baby, state(&mut s, cow).grows_in), (false, None));
    // From one tick to the next, too.
    s.set_baby(cow, Some(24_000)).unwrap();
    s.set_baby(cow, None).unwrap();
    assert!(!state(&mut s, cow).baby);
    // A zombie stays as small as it is, a skeleton is never small.
    let zombie = new(&mut s, "minecraft:zombie", 9.5, 0.5, Some("{IsBaby:0b,NoAI:1b}"));
    s.set_baby(zombie, Some(5)).unwrap();
    assert_eq!((state(&mut s, zombie).baby, state(&mut s, zombie).grows_in), (true, None));
    s.set_baby(zombie, None).unwrap();
    assert!(!state(&mut s, zombie).baby);
    assert!(s.set_in_love(zombie, 600, None).unwrap_err().contains("does not breed"));
    let skeleton = new(&mut s, "minecraft:skeleton", 9.5, 4.5, Some("{NoAI:1b}"));
    assert!(s.set_baby(skeleton, Some(5)).unwrap_err().contains("has no young"));
    // Two in love have a young one, and whoever saw to it gets the experience and the credit.
    let other = new(&mut s, "minecraft:cow", 4.5, 0.5, None);
    for id in [cow, other] {
        s.set_in_love(id, 600, Some(me)).unwrap();
        assert!(state(&mut s, id).in_love == 600);
    }
    let calves = |s: &TestSim| s.mobs.list.values().filter(|m| m.ty == ty::COW && m.is_baby()).count();
    for _ in 0..400 {
        run(&mut s, 1);
        if calves(&s) > 0 {
            break;
        }
    }
    assert_eq!(calves(&s), 1);
    let now = state(&mut s, cow);
    assert!(now.in_love == 0 && now.rests > 5000, "it rests: {}", now.rests);
    assert!(s.set_in_love(cow, 600, None).unwrap_err().contains("rests for"));
}

#[test]
fn plugins_put_mobs_on_leads() {
    let (mut s, me, mut rx) = world("plugin_leads");
    s.plugins.want(Ev::Lead);
    let cow = new(&mut s, "minecraft:cow", 2.5, 0.5, Some("{NoAI:1b}"));
    s.set_lead(cow, Some(LeadEnd::Entity(me))).unwrap();
    assert_eq!(state(&mut s, cow).lead, Some(LeadEnd::Entity(me)));
    // From the hand to a fence, which gets a knot, and to another one, which leaves none.
    let (here, there) = (fence(&mut s, 3, 3), fence(&mut s, 5, 3));
    let knots = |s: &TestSim| s.mobs.list.values().filter(|m| !m.removed && m.ty == ty::LEASH_KNOT).count();
    s.set_lead(cow, Some(LeadEnd::Fence(here))).unwrap();
    assert_eq!((state(&mut s, cow).lead, knots(&s)), (Some(LeadEnd::Fence(here)), 1));
    s.set_lead(cow, Some(LeadEnd::Fence(there))).unwrap();
    run(&mut s, 2);
    assert_eq!((state(&mut s, cow).lead, knots(&s)), (Some(LeadEnd::Fence(there)), 1));
    s.set_lead(cow, None).unwrap();
    run(&mut s, 2);
    assert_eq!((state(&mut s, cow).lead, knots(&s)), (None, 0));
    assert!(s.entities.values().all(|e| !matches!(e.body, Body::Item { .. })), "no lead falls down");
    // What does not go.
    let mut no = |id, to, why: &str| {
        let said = s.set_lead(id, Some(to)).unwrap_err();
        assert!(said.contains(why), "{said}");
    };
    no(cow, LeadEnd::Entity(cow), "nothing leads itself");
    no(cow, LeadEnd::Fence(pl::BlockPos { x: 4, ..here }), "no fence at 4 -60 3");
    no(cow, LeadEnd::Fence(pl::BlockPos { dimension: pl::Dimension::Nether, ..here }), "another dimension");
    no(cow, LeadEnd::Entity(-7), "too far away");
    no(-7, LeadEnd::Entity(me), "no such entity");
    let far = fence(&mut s, 40, 3);
    assert!(s.set_lead(cow, Some(LeadEnd::Fence(far))).unwrap_err().contains("too far away"));
    assert_eq!(knots(&s), 0, "and no knot is left there");
    let villager = new(&mut s, "minecraft:villager", 2.5, 4.5, Some("{NoAI:1b}"));
    assert!(s.set_lead(villager, Some(LeadEnd::Entity(me))).unwrap_err().contains("no lead goes on"));
    drain(&mut rx);
}

#[test]
fn plugins_saddle_mobs_and_have_them_stand_still() {
    let (mut s, _me, _rx) = world("plugin_saddle");
    let horse = new(&mut s, "minecraft:horse", 2.5, 0.5, None);
    s.set_gear(horse, true, Some(&item("saddle"))).unwrap();
    s.set_gear(horse, false, Some(&item("golden_horse_armor"))).unwrap();
    let now = state(&mut s, horse);
    assert_eq!((now.saddle.unwrap().id.as_str(), now.body.unwrap().id.as_str()), ("minecraft:saddle", "minecraft:golden_horse_armor"));
    assert!(s.set_gear(horse, false, Some(&item("wolf_armor"))).unwrap_err().contains("does not wear"));
    assert!(s.set_gear(horse, true, Some(&item("stone"))).unwrap_err().contains("does not wear"));
    s.set_gear(horse, true, None).unwrap();
    assert!(state(&mut s, horse).saddle.is_none() && state(&mut s, horse).body.is_some());
    let cow = new(&mut s, "minecraft:cow", 9.5, 0.5, None);
    assert!(s.set_gear(cow, true, Some(&item("saddle"))).is_err());
    // One that does not think stays where it is.
    s.set_thinks(cow, false).unwrap();
    assert!(!state(&mut s, cow).thinks);
    let was = s.mobs.list[&cow].pos;
    run(&mut s, 600);
    assert_eq!(s.mobs.list[&cow].pos, was);
    s.set_thinks(cow, true).unwrap();
    assert!(state(&mut s, cow).thinks);
    // Monsters vanish when nobody is near, but for those that are to stay.
    let zombie = new(&mut s, "minecraft:zombie", 20.5, 0.5, Some("{NoAI:1b}"));
    s.set_stays(zombie, false).unwrap();
    assert!(!state(&mut s, zombie).stays && state(&mut s, cow).stays);
    s.set_stays(zombie, true).unwrap();
    assert!(state(&mut s, zombie).stays);
}

// ---------- the kennel example ----------

fn kennel(name: &str) -> Option<TestSim> {
    let mut s = sim(name);
    calm(&mut s);
    s.plugins.replace(Some(runtime_tests::load(name, &["kennel"])?));
    s.with_plugins(|rt, h| rt.enable_all(h));
    Some(s)
}

/// What a player reads above the hotbar and in the chat.
fn reads(rx: &mut Rx) -> String {
    drain(rx).iter().map(|e| format!("{e:?}\n")).collect()
}

fn stand(s: &mut Sim, who: i32, at: [f64; 3], look: [f64; 3]) {
    let d = [look[0] - at[0], look[1] - at[1] - 1.62, look[2] - at[2]];
    let p = s.players.get_mut(&who).unwrap();
    p.snap.pos = Pos {
        x: at[0],
        y: at[1],
        z: at[2],
        yaw: (-d[0]).atan2(d[2]).to_degrees() as f32,
        pitch: (-d[1]).atan2(d[0].hypot(d[2])).to_degrees() as f32,
        on_ground: true,
    };
}

#[test]
fn a_kennel_keeps_pets_safe() {
    let Some(mut s) = kennel("kennel_safe") else { return };
    let (me, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (stranger, mut theirs) = join(&mut s, [4.5, -60.0, 0.5]);
    survival(&mut s, me);
    survival(&mut s, stranger);
    let uuid = s.players[&me].snap.uuid.to_string();
    let wolf = new(&mut s, "minecraft:wolf", 2.5, 0.5, Some("{NoAI:1b}"));
    let horse = new(&mut s, "minecraft:horse", 2.5, 3.5, Some("{NoAI:1b}"));
    for id in [wolf, horse] {
        s.set_owner(id, Some(&uuid)).unwrap();
    }
    // Blows, clicks, a lead, a ride: not for a stranger, who hears why.
    let health = |s: &TestSim| (s.mobs.list[&wolf].health, s.mobs.list[&horse].health);
    let was = health(&s);
    drain(&mut theirs);
    s.handle(ToGame::Attack { id: stranger, target: wolf });
    assert!(reads(&mut theirs).contains("This is p1000's"));
    give(&mut s, stranger, "lead", 1);
    s.handle(ToGame::InteractEntity { id: stranger, target: horse, hand: 0, at: [0.0; 3] });
    assert!(state(&mut s, horse).lead.is_none());
    give(&mut s, stranger, "stick", 1);
    s.handle(ToGame::InteractEntity { id: stranger, target: horse, hand: 0, at: [0.0; 3] });
    run(&mut s, 2);
    assert_eq!((health(&s), s.mobs.list[&horse].passengers.len()), (was, 0));
    // The owner does as they like, with a lead and with a bite of a sword.
    give(&mut s, me, "lead", 1);
    s.handle(ToGame::InteractEntity { id: me, target: horse, hand: 0, at: [0.0; 3] });
    assert_eq!(state(&mut s, horse).lead, Some(LeadEnd::Entity(me)));
    give(&mut s, me, "iron_sword", 1);
    run(&mut s, 30);
    s.handle(ToGame::Attack { id: me, target: horse });
    assert!(health(&s).1 < was.1);
    // Nobody ties the horse that is on its owner's lead to a fence but its owner: strangers who
    // click the fence lead nothing.
    let post = fence(&mut s, 3, 2);
    give(&mut s, me, "air", 0);
    s.use_item_on(me, 0, post.x, post.y, post.z, 1, [0.5; 3], false);
    assert_eq!(state(&mut s, horse).lead, Some(LeadEnd::Fence(post)));
    // Shears take a lead off, but not for strangers.
    give(&mut s, stranger, "shears", 1);
    s.handle(ToGame::InteractEntity { id: stranger, target: horse, hand: 0, at: [0.0; 3] });
    assert_eq!(state(&mut s, horse).lead, Some(LeadEnd::Fence(post)));
    // And the knot, which they may click like any other: the horse stays on it.
    let knot = s.mobs.list.values().find(|m| m.ty == ty::LEASH_KNOT).unwrap().id;
    s.handle(ToGame::InteractEntity { id: stranger, target: knot, hand: 0, at: [0.0; 3] });
    run(&mut s, 2);
    assert_eq!(state(&mut s, horse).lead, Some(LeadEnd::Fence(post)));
}

#[test]
fn a_kennel_keeps_lightning_away_from_pets() {
    let Some(mut s) = kennel("kennel_bolts") else { return };
    let (me, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let uuid = s.players[&me].snap.uuid.to_string();
    let cat = new(&mut s, "minecraft:cat", 2.5, 0.5, Some("{NoAI:1b}"));
    assert!(s.plugin_lightning([2.5, -60.0, 0.5], BoltCause::Weather, None), "a wild one has nobody");
    s.set_owner(cat, Some(&uuid)).unwrap();
    assert!(!s.plugin_lightning([2.5, -60.0, 0.5], BoltCause::Weather, None));
    assert!(!s.plugin_lightning([9.5, -60.0, 0.5], BoltCause::Enchantment, Some(me)));
    assert!(s.plugin_lightning([60.5, -60.0, 0.5], BoltCause::Weather, None));
}

#[test]
fn pets_come_stay_and_change_hands() {
    let Some(mut s) = kennel("kennel_words") else { return };
    let threads = tokio::runtime::Runtime::new().unwrap();
    let _in = threads.enter();
    let (me, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (other, _rx2) = join(&mut s, [20.5, -60.0, 0.5]);
    let (mine, theirs) = (s.players[&me].snap.uuid.to_string(), s.players[&other].snap.uuid.to_string());
    let dogs = [new(&mut s, "minecraft:wolf", 4.5, 0.5, Some("{NoAI:1b}")), new(&mut s, "minecraft:wolf", 14.5, 9.5, Some("{NoAI:1b}"))];
    for id in dogs {
        s.set_owner(id, Some(&mine)).unwrap();
    }
    let mut asked = |s: &mut TestSim, line: &str| {
        drain(&mut rx);
        s.player_command(me, line);
        reads(&mut rx)
    };
    assert!(asked(&mut s, "pets stay").contains("2 stay where they are"));
    assert!(dogs.iter().all(|d| state(&mut s, *d).sitting));
    assert!(asked(&mut s, "pets come").contains("2 came to you"));
    assert!(dogs.iter().all(|d| !state(&mut s, *d).sitting));
    assert!(dogs.iter().all(|d| (s.mobs.list[d].pos[0] - 0.5).abs() < 0.1));
    // The one that is looked at.
    s.teleport(dogs[0], pl::Location { dimension: OVERWORLD, x: 4.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 }).unwrap();
    s.teleport(dogs[1], pl::Location { dimension: OVERWORLD, x: 0.5, y: -60.0, z: 9.5, yaw: 0.0, pitch: 0.0 }).unwrap();
    s.set_baby(dogs[0], Some(3000)).unwrap();
    stand(&mut s, me, [0.5, -60.0, 0.5], [4.5, -59.8, 0.5]);
    let r = asked(&mut s, "pets");
    assert!(r.contains("This wolf is p1000's, grown up in 3 minutes"), "{r}");
    assert!(asked(&mut s, "pets give p1001").contains("This wolf is p1001's now"));
    assert_eq!(state(&mut s, dogs[0]).owner, Some(theirs));
    assert!(asked(&mut s, "pets free").contains("This wolf is not yours"));
    assert!(asked(&mut s, "pets stay").contains("1 stay where they are"));
    s.set_owner(dogs[0], Some(&mine)).unwrap();
    assert!(asked(&mut s, "pets free").contains("nobody's now"));
    assert!(state(&mut s, dogs[0]).owner.is_none());
}
