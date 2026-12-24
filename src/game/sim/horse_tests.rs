//! Horses, donkeys, mules, skeleton and zombie horses (mob/kinds/horse.rs), what mounts wear
//! (mob/gear.rs) and players steering them (mob/steer.rs).

use super::decor_tests::nbt;
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::*;
use crate::game::menu::{Menu, MenuKind, Store};
use crate::game::mob::kinds::horse;
use crate::game::mob::types_gen::{attr, id as ty, meta};
use crate::game::mob::vehicle::boat::key;
use crate::game::mob::{Mob, slot};

pub(super) type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

pub(super) const G: f64 = -60.0;

/// A quiet flat world with a player at (8.5, 8.5).
pub(super) fn world(name: &str) -> (TestSim, i32, Rx) {
    let mut t = sim(name);
    t.rules.set("spawn_mobs", 0);
    let (p, rx) = join(&mut t, [8.5, G, 8.5]);
    (t, p, rx)
}

fn horse_at(s: &mut Sim, name: &str, extra: &str) -> i32 {
    let tag = format!("{{OnGround:1b,Motion:[0.0d,-0.0784d,0.0d],{extra}}}");
    s.summon_nbt(name, [10.5, G, 8.5], &nbt(&tag)).unwrap()
}

pub(super) fn m(s: &Sim, id: i32) -> &Mob {
    &s.mobs.list[&id]
}

pub(super) fn hold(s: &mut Sim, p: i32, i: ItemStack) {
    let p = s.players.get_mut(&p).unwrap();
    let at = p.inv.selected;
    p.inv.set(at, i);
}

pub(super) fn held(s: &Sim, p: i32) -> (&'static str, u8) {
    let i = s.players[&p].inv.held();
    (i.info().name, i.count)
}

pub(super) fn click(s: &mut Sim, p: i32, target: i32) {
    s.interact_mob_at(p, target, 0, [0.0, 1.0, 0.0]);
}

pub(super) fn ticks(s: &mut Sim, n: u32) {
    for _ in 0..n {
        let now = s.world.game_time() + 1;
        s.world.set_game_time(now);
        s.tick_mobs();
    }
}

pub(super) fn sounds(rx: &mut Rx) -> Vec<&'static str> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::MobSound { java, .. } | Event::Sound { java, .. } | Event::SoundFrom { java, .. } = &*e {
            out.push(*java);
        }
    }
    out
}

pub(super) fn drops(s: &Sim) -> Vec<&'static str> {
    let mut v: Vec<_> = s.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some(stack.info().name) } else { None }).collect();
    v.sort_unstable();
    v
}

/// Riding a wild horse with full temper tames it; with none it throws the rider off and
/// remembers it a little more kindly.
#[test]
fn riding_a_wild_horse_tames_it_or_ends_on_the_ground() {
    let (mut t, p, _rx) = world("horse-tame");
    let h = horse_at(&mut t, "horse", "Temper:0");
    click(&mut t, p, h);
    assert_eq!(t.vehicle_of(p), Some(h), "an empty hand gets on");
    let mut left = 20_000;
    while t.vehicle_of(p).is_some() && left > 0 {
        ticks(&mut t, 1);
        left -= 1;
    }
    let s = horse::state(m(&t, h)).unwrap();
    assert!(!m(&t, h).tame() && s.temper == 5, "the first try always fails: {}", s.temper);
    assert!(horse::is_standing(m(&t, h)), "it rears");

    t.mobs.list.get_mut(&h).unwrap().removed = true;
    let h = horse_at(&mut t, "horse", "Temper:100");
    t.players.get_mut(&p).unwrap().boarding_cooldown = 0;
    assert!(t.start_riding(p, h, true));
    let mut left = 20_000;
    while !m(&t, h).tame() && left > 0 {
        ticks(&mut t, 1);
        left -= 1;
    }
    let uuid = t.players[&p].snap.uuid;
    assert!(m(&t, h).tame() && m(&t, h).owner == Some(uuid));
    assert!(crate::game::mob::save::save(m(&t, h)).get("Owner").is_some(), "saved with its owner");
    assert_eq!(t.vehicle_of(p), Some(h), "the rider stays on");
}

/// `handleEating`: what each food does for health, growing up, temper and love.
#[test]
fn food_heals_calms_and_breeds() {
    let (mut t, p, mut rx) = world("horse-food");
    let h = horse_at(&mut t, "horse", "Health:10.0f,Temper:0");
    hold(&mut t, p, stack("apple", 3));
    let before = m(&t, h).health;
    click(&mut t, p, h);
    assert_eq!((m(&t, h).health, horse::state(m(&t, h)).unwrap().temper, held(&t, p)), (before + 3.0, 3, ("apple", 2)));
    assert!(sounds(&mut rx).contains(&"entity.horse.eat"));
    assert!(t.vehicle_of(p).is_none(), "food does not get the player on");
    // Anything else makes a wild one rear.
    hold(&mut t, p, stack("stick", 1));
    click(&mut t, p, h);
    assert!(horse::is_standing(m(&t, h)) && sounds(&mut rx).contains(&"entity.horse.angry"));
    t.mobs.list.get_mut(&h).unwrap().removed = true;

    // A tame, healthy one eats only what makes it fall in love.
    let h = horse_at(&mut t, "horse", "Tame:1b,Temper:100");
    hold(&mut t, p, stack("sugar", 2));
    click(&mut t, p, h);
    assert_eq!((held(&t, p), t.vehicle_of(p)), (("sugar", 2), None), "refused food is not a ride either");
    hold(&mut t, p, stack("golden_carrot", 2));
    click(&mut t, p, h);
    assert_eq!((m(&t, h).in_love > 0, held(&t, p)), (true, ("golden_carrot", 1)));
    t.mobs.list.get_mut(&h).unwrap().removed = true;

    // A foal grows by what it eats: hay is worth three minutes.
    let h = horse_at(&mut t, "horse", "Age:-24000");
    hold(&mut t, p, stack("hay_block", 1));
    click(&mut t, p, h);
    assert_eq!((m(&t, h).baby_age, held(&t, p).1), (-24000 + 3600, 0));
}

/// The numbers a foal gets lie around its parents' and inside the range of the kind; a
/// horse and a donkey have a mule.
#[test]
fn foals_take_after_their_parents() {
    let (mut t, p, _rx) = world("horse-foal");
    let speed = |s: &Sim, id| m(s, id).attrs.base(attr::MOVEMENT_SPEED);
    let a = horse_at(
        &mut t,
        "horse",
        "Tame:1b,Variant:513,attributes:[{id:\"minecraft:movement_speed\",base:0.2d},{id:\"minecraft:jump_strength\",base:0.5d},{id:\"minecraft:max_health\",base:20.0d}],Health:20.0f",
    );
    let b = t.summon_nbt("donkey", [11.5, G, 8.5], &nbt("{Tame:1b,Health:53.0f}")).unwrap();
    for id in [a, b] {
        let max = m(&t, id).max_health();
        let mob = t.mobs.list.get_mut(&id).unwrap();
        mob.set_health(max);
        mob.in_love = 600;
        mob.love_cause = Some(Uuid::from_u128(p as u128));
    }
    let mut left = 600;
    let mule = loop {
        ticks(&mut t, 1);
        if let Some(id) = t.mobs.list.values().find(|m| m.ty == ty::MULE).map(|m| m.id) {
            break id;
        }
        left -= 1;
        assert!(left > 0, "no mule");
    };
    assert!(m(&t, mule).is_baby());
    let v = speed(&t, mule);
    assert!((0.1125..=0.3375).contains(&v), "{v}");
    let max = m(&t, mule).max_health();
    assert!((15.0..=30.0).contains(&max), "{max}");

    let mut r = crate::game::mob::Rng::new();
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for _ in 0..20_000 {
        let v = horse::offspring_attribute(0.3375, 0.3, (0.1125, 0.3375), &mut r);
        (lo, hi) = (lo.min(v), hi.max(v));
    }
    // The mean 0.31875, half of |a - b| + 2 x 0.15 x range = 0.105 to either side, folded back
    // at the top of the range.
    assert!(lo > 0.26625 && hi <= 0.3375 && hi > 0.337, "{lo} {hi}");
}

/// A saddle goes on a tame horse by a click, armour too; shears take the armour off first,
/// then the saddle.
#[test]
fn saddles_and_armour_go_on_and_come_off() {
    let (mut t, p, mut rx) = world("horse-gear");
    let h = horse_at(&mut t, "horse", "Tame:1b");
    hold(&mut t, p, stack("saddle", 1));
    click(&mut t, p, h);
    assert_eq!((m(&t, h).equipment[slot::SADDLE].info().name, held(&t, p).1), ("saddle", 0));
    assert!(sounds(&mut rx).contains(&"entity.horse.saddle"));
    hold(&mut t, p, stack("iron_horse_armor", 1));
    click(&mut t, p, h);
    assert_eq!((m(&t, h).equipment[slot::BODY].info().name, held(&t, p).1), ("iron_horse_armor", 0));
    ticks(&mut t, 1);
    assert_eq!(m(&t, h).attrs.get(attr::ARMOR), 5.0);
    assert!(t.vehicle_of(p).is_none());

    hold(&mut t, p, stack("shears", 1));
    click(&mut t, p, h);
    assert_eq!((drops(&t), m(&t, h).equipment[slot::BODY].is_empty()), (vec!["iron_horse_armor"], true));
    click(&mut t, p, h);
    assert_eq!(drops(&t), ["iron_horse_armor", "saddle"]);
    assert_eq!(t.players[&p].inv.held().damage(), 2);
    // Nothing left to shear: the click is a ride.
    click(&mut t, p, h);
    assert_eq!(t.vehicle_of(p), Some(h));
    // Donkeys wear no armour, and a wild one takes no saddle.
    let d = horse_at(&mut t, "donkey", "");
    t.stop_riding(p);
    hold(&mut t, p, stack("saddle", 1));
    click(&mut t, p, d);
    assert!(m(&t, d).equipment[slot::SADDLE].is_empty() && horse::is_standing(m(&t, d)));
}

/// A donkey's chest: put on by a click, opened by a sneaking player, and all of it drops
/// when the donkey dies.
#[test]
fn a_donkey_carries_a_chest() {
    let (mut t, p, mut rx) = world("horse-chest");
    let d = horse_at(&mut t, "donkey", "Tame:1b");
    hold(&mut t, p, stack("chest", 2));
    click(&mut t, p, d);
    assert_eq!((horse::chest(m(&t, d)).unwrap().items.len(), held(&t, p)), (15, ("chest", 1)));
    assert!(m(&t, d).data.bool(meta::ABSTRACT_CHESTED_HORSE_ID_CHEST) && sounds(&mut rx).contains(&"entity.donkey.chest"));

    t.players.get_mut(&p).unwrap().env.sneaking = true;
    click(&mut t, p, d);
    let menu = &t.players[&p].menu;
    assert_eq!((menu.kind, menu.slots.len()), (MenuKind::Mount { mount: ty::DONKEY, columns: 5 }, 17 + 36));
    assert!(matches!(menu.sources[..], [Store::Mount(e)] if e == d));
    // Shift-click: the saddle to its slot, armour (not for donkeys) and the rest into the chest.
    let pl = t.players.get_mut(&p).unwrap();
    for (i, it) in ["saddle", "iron_horse_armor", "diamond"].into_iter().enumerate() {
        pl.inv.set(9 + i, stack(it, 1));
    }
    for i in 0..3 {
        t.with_view(p, |v| v.click(17 + i, 0, 1));
    }
    let c = horse::chest(m(&t, d)).unwrap();
    assert_eq!((m(&t, d).equipment[slot::SADDLE].info().name, c.items[0].info().name, c.items[1].info().name), ("saddle", "iron_horse_armor", "diamond"));
    assert!(m(&t, d).equipment[slot::BODY].is_empty() && m(&t, d).persistent);

    // Saved and loaded with everything in it.
    let saved = crate::game::mob::save::save(m(&t, d));
    assert_eq!((saved.int("ChestedHorse"), saved.list("Items").map(|l| l.len())), (Some(1), Some(2)));

    t.players.get_mut(&p).unwrap().env.sneaking = false;
    t.with_mob(d, |m, cx| {
        crate::game::mob::combat::hurt(m, cx, crate::game::mob::Damage::of(DamageKind::Kill), 1000.0);
    });
    let got = drops(&t);
    for want in ["chest", "diamond", "iron_horse_armor", "saddle"] {
        assert!(got.contains(&want), "{want} of {got:?}");
    }
    t.check_screens();
    assert_eq!(t.players[&p].menu.kind, MenuKind::Inventory, "the screen of a dead donkey closes");
}

/// A Bedrock rider's stick and jump key move a saddled horse on the server, at the speed
/// and height its attributes give; nobody steers one without a saddle.
#[test]
fn a_saddled_horse_goes_where_its_rider_steers() {
    let (mut t, p, _rx) = world("horse-steer");
    let gear = "Tame:1b,equipment:{saddle:{id:\"minecraft:saddle\",count:1}},attributes:[{id:\"minecraft:movement_speed\",base:0.225d},{id:\"minecraft:jump_strength\",base:0.7d}]";
    let h = horse_at(&mut t, "horse", gear);
    assert!(t.start_riding(p, h, true));
    let keys = |t: &mut TestSim, keys: u8, z: f32| {
        let pl = t.players.get_mut(&p).unwrap();
        (pl.ride_keys, pl.ride_stick, pl.server_steers) = (keys, [0.0, z], true);
        pl.snap.pos.yaw = 0.0;
    };
    keys(&mut t, key::UP, 1.0);
    ticks(&mut t, 60);
    let z = m(&t, h).pos[2];
    ticks(&mut t, 10);
    let per_tick = (m(&t, h).pos[2] - z) / 10.0;
    // speed x 0.98 / (1 - 0.6 x 0.91) on plain ground.
    assert!((per_tick - 0.225 * 0.98 / 0.454).abs() < 0.01, "{per_tick}");
    // Backwards is a quarter of it.
    keys(&mut t, key::DOWN, -1.0);
    ticks(&mut t, 40);
    let z = m(&t, h).pos[2];
    ticks(&mut t, 10);
    let back = (m(&t, h).pos[2] - z) / 10.0;
    assert!((back + per_tick / 4.0).abs() < 0.01, "{back}");

    // A full charge jumps with the horse's whole strength (0.7, less 0.08 x 0.98 a tick).
    keys(&mut t, key::JUMP, 0.0);
    ticks(&mut t, 12);
    assert_eq!(m(&t, h).pos[1], G, "not before the key is let go");
    keys(&mut t, 0, 0.0);
    let mut top = G;
    for _ in 0..40 {
        ticks(&mut t, 1);
        top = m(&t, h).pos[1].max(top);
    }
    assert!((top - G - 3.1243).abs() < 0.001, "{}", top - G);
    assert_eq!(m(&t, h).pos[1], G);

    // Without the saddle the keys do nothing.
    t.with_mob(h, |m, _| m.set_item(slot::SADDLE, ItemStack::EMPTY));
    ticks(&mut t, 1);
    assert!(m(&t, h).controller.is_none());
}

/// A Java rider's client moves the horse; the server follows, and a horse sent through a
/// wall is put back.
#[test]
fn a_java_client_moves_its_horse() {
    let (mut t, p, mut rx) = world("horse-client");
    let h = horse_at(&mut t, "horse", "Tame:1b,equipment:{saddle:{id:\"minecraft:saddle\",count:1}}");
    assert!(t.start_riding(p, h, true));
    ticks(&mut t, 1);
    t.count_floating(p);
    let at = m(&t, h).pos;
    t.move_vehicle(p, [at[0], at[1], at[2] + 0.4], 0.0, 0.0, Some(true));
    ticks(&mut t, 1);
    assert_eq!(m(&t, h).pos, [at[0], at[1], at[2] + 0.4]);
    for x in 8..=13 {
        for y in -60..=-57 {
            t.set_block(x, y, 11, st("stone", &[]), false);
        }
    }
    while rx.try_recv().is_ok() {}
    t.move_vehicle(p, [at[0], at[1], at[2] + 2.0], 0.0, 0.0, Some(true));
    ticks(&mut t, 1);
    assert_eq!(m(&t, h).pos[2], at[2] + 0.4);
    let mut told = false;
    while let Ok(e) = rx.try_recv() {
        told |= matches!(&*e, Event::VehicleMove { id, .. } if *id == h);
    }
    assert!(told, "the client hears where its horse is");
}

/// The rider of a falling horse shares its fall.
#[test]
fn riders_fall_with_their_horse() {
    let (mut t, p, _rx) = world("horse-fall");
    let h = t.summon_nbt("horse", [10.5, G + 14.0, 8.5], &nbt("{Tame:1b,NoAI:0b}")).unwrap();
    let max = m(&t, h).health;
    assert!(t.start_riding(p, h, true));
    let mut left = 100;
    while !m(&t, h).on_ground && left > 0 {
        ticks(&mut t, 1);
        left -= 1;
    }
    // Horses: 6 blocks are free and every one after is half a heart less half (x 0.5).
    let hurt = max - m(&t, h).health;
    assert!((3.0..=5.0).contains(&hurt), "{hurt}");
    let hp = t.players[&p].health;
    assert!((8.0..=10.0).contains(&hp), "14 blocks less 3: {hp}");
}

/// A skeleton trap waits; a player within ten blocks turns it into four horsemen.
#[test]
fn a_skeleton_trap_springs() {
    let (mut t, p, _rx) = world("horse-trap");
    t.s.difficulty = 2;
    let trap = t.spawn_skeleton_trap([20.5, G, 8.5]);
    ticks(&mut t, 10);
    assert_eq!(t.mobs.list.len(), 1, "twelve blocks away nothing happens");
    t.players.get_mut(&p).unwrap().snap.pos.x = 14.5;
    // A horse that stopped to graze does nothing else until it is done.
    let mut left = 200;
    while horse::state(m(&t, trap)).unwrap().trap && left > 0 {
        ticks(&mut t, 1);
        left -= 1;
    }
    let horses: Vec<&Mob> = t.mobs.list.values().map(|m| &**m).filter(|m| m.ty == ty::SKELETON_HORSE).collect();
    assert_eq!(horses.len(), 4);
    for h in &horses {
        assert!(h.tame() && h.passengers.len() == 1, "{} {:?}", h.tame(), h.passengers);
        let rider = m(&t, h.passengers[0]);
        assert!(rider.ty == ty::SKELETON && !rider.equipment[slot::HEAD].is_empty() && rider.persistent);
    }
    assert!(!horse::state(m(&t, trap)).unwrap().trap);
    assert_eq!(t.mobs.list.values().filter(|m| m.ty == ty::LIGHTNING_BOLT).count(), 1);
}

/// Shift-clicks in a horse's screen (`AbstractMountInventoryMenu.quickMoveStack`).
#[test]
fn quick_moves_follow_the_mount() {
    // The routes alone: a horse's screen has no chest, so what it does not wear moves
    // between the inventory and the hotbar.
    let kind = MenuKind::Mount { mount: ty::HORSE, columns: 0 };
    let menu = Menu::mount(kind, 1, 5);
    assert_eq!((kind.own_count(), menu.slots.len(), kind.java_type()), (2, 38, None));
    let (mut t, p, _rx) = world("horse-quick");
    let h = horse_at(&mut t, "horse", "Tame:1b");
    t.open_vehicle(p, h);
    let pl = t.players.get_mut(&p).unwrap();
    pl.inv.set(9, stack("diamond_horse_armor", 1));
    pl.inv.set(10, stack("dirt", 5));
    for i in [2, 3] {
        t.with_view(p, |v| v.click(i, 0, 1));
    }
    assert_eq!(m(&t, h).equipment[slot::BODY].info().name, "diamond_horse_armor");
    let pl = &t.players[&p];
    assert_eq!((pl.inv.slots[0].info().name, pl.inv.slots[10].is_empty()), ("dirt", true));
}

/// Dispensers put saddles and armour on horses, and chests on tame donkeys only.
#[test]
fn dispensers_dress_mounts() {
    let (mut t, _p, _rx) = world("horse-dispenser");
    let state = st("dispenser", &[("facing", "south")]);
    let shoot = |t: &mut TestSim, item: &str| {
        t.containers.remove(&[10, -60, 6]);
        t.put_container([10, -60, 6], state, "dispenser", 9, &[stack(item, 1)]);
        t.dispense_from(crate::game::kind::Kind::Dispenser, state, [10, -60, 6]);
        t.containers[&[10, -60, 6]].items[0].count
    };
    let h = t.summon_nbt("horse", [10.5, G, 7.5], &nbt("{NoAI:1b,Tame:1b}")).unwrap();
    assert_eq!(shoot(&mut t, "saddle"), 0);
    assert_eq!(shoot(&mut t, "gold_nugget"), 0);
    assert_eq!(shoot(&mut t, "golden_horse_armor"), 0);
    let mob = m(&t, h);
    assert_eq!((mob.equipment[slot::SADDLE].info().name, mob.equipment[slot::BODY].info().name, mob.persistent), ("saddle", "golden_horse_armor", true));
    assert_eq!(drops(&t), ["gold_nugget"]);
    t.mobs.list.get_mut(&h).unwrap().removed = true;
    for (tag, takes) in [("{NoAI:1b}", false), ("{NoAI:1b,Tame:1b}", true)] {
        let d = t.summon_nbt("donkey", [10.5, G, 7.5], &nbt(tag)).unwrap();
        let before = drops(&t).len();
        shoot(&mut t, "chest");
        assert_eq!((horse::chest(m(&t, d)).is_some(), drops(&t).len() - before), (takes, !takes as usize), "{tag}");
        t.mobs.list.get_mut(&d).unwrap().removed = true;
    }
}

/// Two that touch shove each other, each in its own turn. The dying shove still, but are left
/// alone, horses aside (`AbstractHorse.isPushable`): beside those one is shoved twice.
#[test]
fn dying_horses_are_shoved_as_the_living_are() {
    let (mut t, _p, _rx) = world("dying-horse");
    for (kind, shoves) in [("cow", 1.0), ("horse", 2.0), ("camel", 2.0), ("ravager", 1.0)] {
        let still = nbt("{NoAI:1b,NoGravity:1b}");
        let big = t.summon_nbt(kind, [4.5, G, 3.5], &still).unwrap();
        let pig = t.summon_nbt("pig", [4.0, G, 4.0], &still).unwrap();
        let beside = |t: &mut TestSim| {
            t.mobs.list.get_mut(&pig).unwrap().vel = [0.0; 3];
            ticks(t, 1);
            -m(t, pig).vel[0]
        };
        beside(&mut t);
        let living = beside(&mut t);
        assert!(living > 0.0, "{kind}");
        t.console_command(&format!("kill @e[type={kind}]"), false);
        let dying = beside(&mut t);
        assert!(!m(&t, big).alive() && (dying / living - shoves / 2.0).abs() < 1.0e-6, "{kind}: {living} {dying}");
        t.console_command("kill @e[type=!player]", false);
        ticks(&mut t, 25);
    }
}
