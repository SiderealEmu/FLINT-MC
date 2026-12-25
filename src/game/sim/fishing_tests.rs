//! Fishing on the flat test world (grass top at y = -61, so players stand at y = -60).

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::*;
use crate::game::loot;
use crate::game::mob::projectile::{self as pj, HookState};
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::meta;

fn fly(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn sounded(evs: &[Arc<Event>], name: &str) -> bool {
    evs.iter().any(|e| matches!(&**e, Event::Sound { java, .. } if *java == name))
}

/// Water sources three deep, their surface level with the grass.
fn pond(s: &mut Sim, xs: std::ops::RangeInclusive<i32>, zs: std::ops::RangeInclusive<i32>) {
    for x in xs {
        for z in zs.clone() {
            for y in -63..=-61 {
                s.command_setblock([x, y, z], "water");
            }
        }
    }
}

fn hook_state(s: &Sim, h: i32) -> HookState {
    pj::hook(&s.mobs.list[&h]).unwrap().state
}

/// Fly until the bobber is in a state (at most `n` ticks).
fn fly_until(s: &mut Sim, h: i32, state: HookState, n: u32) -> u32 {
    for i in 0..n {
        if s.mobs.list.get(&h).is_some_and(|m| pj::hook(m).unwrap().state == state) {
            return i;
        }
        fly(s, 1);
    }
    panic!("the bobber never got to {state:?}");
}

fn items(s: &Sim) -> Vec<(i32, [f64; 3], [f64; 3], ItemStack)> {
    s.entities
        .iter()
        .filter_map(|(&id, e)| match &e.body {
            Body::Item { stack, .. } => Some((id, e.pos, e.vel, stack.clone())),
            _ => None,
        })
        .collect()
}

fn orbs(s: &Sim) -> usize {
    s.entities.values().filter(|e| matches!(e.body, Body::Xp { .. })).count()
}

fn rod_damage(s: &Sim, id: i32) -> u16 {
    s.players[&id].inv.slots[0].damage()
}

#[test]
fn a_cast_bobber_flies_out_and_bobs_in_the_water() {
    let mut s = sim("fish_cast");
    pond(&mut s, -4..=4, 3..=16);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.set(0, stack("fishing_rod", 1));
    assert!(s.use_projectile_item(id, 0));
    assert!(sounded(&drain(&mut rx), "entity.fishing_bobber.throw"));
    let h = s.fishing_hook_of(id).expect("a bobber is out");
    let m = &s.mobs.list[&h];
    // Looking south: 0.3 behind... in front of the eyes, flung at about 0.6 + 0.5 a tick.
    assert!((m.pos[0] - 0.5).abs() < 1e-6 && (m.pos[1] + 58.38).abs() < 1e-6 && (m.pos[2] - 0.8).abs() < 1e-6, "{:?}", m.pos);
    assert!((m.vel[2] - 1.1).abs() <= 0.0104 && m.vel[0].abs() < 1e-6 && m.vel[1].abs() < 1e-6, "{:?}", m.vel);
    assert_eq!(pj::proj(m).unwrap().owner_id, id, "clients find the owner (the line) in the spawn data");
    let t = fly_until(&mut s, h, HookState::Bobbing, 40);
    assert!(t > 2, "it flew a while first: {t}");
    let m = &s.mobs.list[&h];
    assert!((3.0..17.0).contains(&m.pos[2]), "in the pond: {:?}", m.pos);
    fly(&mut s, 60);
    let m = &s.mobs.list[&h];
    assert_eq!(hook_state(&s, h), HookState::Bobbing);
    assert!((m.pos[1] - (-61.0 + 8.0 / 9.0)).abs() < 0.3, "floating at the surface: {}", m.pos[1]);
    assert!(m.vel[0].abs() < 0.01 && m.vel[2].abs() < 0.01, "settled: {:?}", m.vel);
}

#[test]
fn a_fish_bites_and_reeling_in_lands_the_catch() {
    let mut s = sim("fish_catch");
    pond(&mut s, -4..=4, 3..=16);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.set(0, stack("fishing_rod", 1));
    s.use_projectile_item(id, 0);
    let h = s.fishing_hook_of(id).unwrap();
    fly_until(&mut s, h, HookState::Bobbing, 40);
    fly(&mut s, 20);
    drain(&mut rx);
    // Skip the wait: the fish is about to reach the bobber.
    pj::proj_mut(s.mobs.list.get_mut(&h).unwrap()).unwrap().hook.until_lured = 0;
    pj::proj_mut(s.mobs.list.get_mut(&h).unwrap()).unwrap().hook.until_hooked = 5;
    fly(&mut s, 1);
    let mut bit = false;
    for _ in 0..20 {
        let p = pj::proj_mut(s.mobs.list.get_mut(&h).unwrap()).unwrap();
        if p.hook.nibble == 0 {
            p.hook.until_lured = 0;
            p.hook.until_hooked = 1;
        }
        fly(&mut s, 1);
        if pj::hook(&s.mobs.list[&h]).unwrap().biting {
            bit = true;
            break;
        }
    }
    assert!(bit, "it bit");
    let m = &s.mobs.list[&h];
    let hk = pj::hook(m).unwrap();
    assert!((19..=40).contains(&hk.nibble), "20 to 40 ticks to reel it in: {}", hk.nibble);
    assert!(m.data.get(meta::FISHING_HOOK_BITING).as_bool(), "clients see the bite");
    assert!(hk.open_water, "a wide, deep pond is open water");
    let evs = drain(&mut rx);
    assert!(sounded(&evs, "entity.fishing_bobber.splash"), "splash");
    // Bedrock's game is told where the fish swims, and that it bites.
    let fish: Vec<(u8, [f32; 3])> = evs
        .iter()
        .filter_map(|e| if let Event::MobUpdates(l) = &**e { Some(l.iter().filter_map(|u| if let MobUpdate::Fish { event, at, .. } = u { Some((*event, *at)) } else { None }).collect::<Vec<_>>()) } else { None })
        .flatten()
        .collect();
    assert_eq!(fish.iter().filter(|f| f.0 == 13).count(), 1, "{fish:?}");
    let (_, [x, z, angle]) = *fish.iter().find(|f| f.0 == 12).expect("it swims up");
    assert!((x.hypot(z) - 0.4).abs() < 0.1 && (angle.sin() * 0.4 - x).abs() < 0.1, "{fish:?}");
    assert!(evs.iter().any(|e| matches!(&**e, Event::Cmd(c) if matches!(&**c, crate::game::command_out::CmdEvent::Particle { .. }))), "bubbles");
    let hook_z = m.pos[2];
    assert!(items(&s).is_empty() && orbs(&s) == 0);
    assert!(s.use_projectile_item(id, 0));
    fly(&mut s, 0);
    assert!(s.mobs.list.get(&h).is_none_or(|m| m.removed), "reeled in");
    assert!(s.fishing_hook_of(id).is_none());
    let caught = items(&s);
    assert!(!caught.is_empty(), "a catch");
    for (_, pos, vel, st) in &caught {
        assert!((pos[2] - hook_z).abs() < 1e-9, "from the bobber");
        assert!(vel[2] < 0.0 && vel[1] > 0.0, "flying up to the player: {vel:?}");
        assert!(!st.is_empty());
    }
    assert_eq!(orbs(&s), caught.len(), "an orb for each catch");
    assert!(s.entities.values().all(|e| e.fished == matches!(e.body, Body::Item { .. })));
    assert_eq!(rod_damage(&s, id), 1, "a catch wears the rod by 1");
    assert!(sounded(&drain(&mut rx), "entity.fishing_bobber.retrieve"));

    // Too late: once the fish has gone, reeling in catches nothing (and a bobber in the
    // water costs nothing).
    s.use_projectile_item(id, 0);
    let h = s.fishing_hook_of(id).unwrap();
    fly_until(&mut s, h, HookState::Bobbing, 40);
    let before = items(&s).len();
    s.use_projectile_item(id, 0);
    assert_eq!(items(&s).len(), before);
    assert_eq!(rod_damage(&s, id), 1);
}

#[test]
fn a_bobber_hooks_mobs_and_items_and_reeling_in_pulls_them() {
    let mut s = sim("fish_hook");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let cow = s.summon("cow", [0.5, -60.0, 4.5]).unwrap();
    {
        let p = s.players.get_mut(&id).unwrap();
        p.inv.set(0, stack("fishing_rod", 1));
        p.snap.pos.pitch = 10.0;
    }
    s.use_projectile_item(id, 0);
    let h = s.fishing_hook_of(id).unwrap();
    fly_until(&mut s, h, HookState::HookedInEntity, 10);
    let m = &s.mobs.list[&h];
    assert_eq!(m.data.get(meta::FISHING_HOOK_HOOKED_ENTITY).as_int(), cow + 1, "clients know what it caught on");
    fly(&mut s, 3);
    let (m, c) = (&s.mobs.list[&h], &s.mobs.list[&cow]);
    assert!((m.pos[1] - (c.pos[1] + c.height() * 0.8)).abs() < 1e-9 && m.pos[2] == c.pos[2], "it rides on the cow: {:?} {:?}", m.pos, c.pos);
    drain(&mut rx);
    let vz = s.mobs.list[&cow].vel[2];
    s.use_projectile_item(id, 0);
    let evs = drain(&mut rx);
    assert!(
        evs.iter().any(|e| matches!(&**e, Event::MobUpdates(u) if u.iter().any(|u| matches!(u, MobUpdate::Event { id: i, event: 31 } if *i == h)))),
        "entity event 31"
    );
    let pulled = s.mobs.list[&cow].vel[2] - vz;
    assert!((pulled - (0.5 - 4.5) * 0.1).abs() < 0.05, "a tenth of the way to the player: {pulled}");
    assert_eq!(rod_damage(&s, id), 5, "an entity wears the rod by 5");

    // An item on the ground.
    s.mobs.list.remove(&cow);
    let item = s.spawn_entity([0.5, -60.0, 3.5], [0.0; 3], Body::Item { stack: stack("stone", 1), pickup_delay: 40 });
    s.use_projectile_item(id, 0);
    let h = s.fishing_hook_of(id).unwrap();
    // Straight at it, just above the grass.
    let m = s.mobs.list.get_mut(&h).unwrap();
    (m.pos, m.vel) = ([0.5, -59.9, 3.0], [0.0, 0.0, 0.6]);
    fly_until(&mut s, h, HookState::HookedInEntity, 3);
    assert_eq!(s.mobs.list[&h].data.get(meta::FISHING_HOOK_HOOKED_ENTITY).as_int(), item + 1);
    s.use_projectile_item(id, 0);
    assert!(s.entities[&item].vel[2] < -0.2, "pulled in: {:?}", s.entities[&item].vel);
    assert_eq!(rod_damage(&s, id), 8, "an item wears the rod by 3");
}

#[test]
fn bobbers_go_when_the_rod_is_put_away_or_left_behind_and_wear_rods_on_the_ground() {
    let mut s = sim("fish_stop");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.set(0, stack("fishing_rod", 1));
    s.use_projectile_item(id, 0);
    let h = s.fishing_hook_of(id).unwrap();
    fly(&mut s, 1);
    s.players.get_mut(&id).unwrap().inv.selected = 1;
    fly(&mut s, 1);
    assert!(!s.mobs.list.contains_key(&h), "no rod in hand");

    // Held in the off hand is enough.
    let rod = s.players[&id].inv.slots[0].clone();
    let p = s.players.get_mut(&id).unwrap();
    p.inv.set(0, ItemStack::EMPTY);
    p.inv.set(inventory::OFFHAND, rod);
    s.use_projectile_item(id, 1);
    let h = s.fishing_hook_of(id).unwrap();
    fly(&mut s, 5);
    assert!(s.mobs.list.contains_key(&h));
    s.players.get_mut(&id).unwrap().snap.pos.x = 40.0;
    fly(&mut s, 1);
    assert!(!s.mobs.list.contains_key(&h), "over 32 blocks away");

    // On the grass: reeling in costs 2.
    s.players.get_mut(&id).unwrap().snap.pos.x = 0.5;
    s.use_projectile_item(id, 1);
    let h = s.fishing_hook_of(id).unwrap();
    for _ in 0..40 {
        fly(&mut s, 1);
        if s.mobs.list[&h].on_ground {
            break;
        }
    }
    let m = &s.mobs.list[&h];
    assert!(m.on_ground && m.vel == [0.0; 3], "it lies still: {:?}", m.vel);
    assert_eq!(hook_state(&s, h), HookState::Flying);
    s.use_projectile_item(id, 1);
    assert_eq!(s.players[&id].inv.slots[inventory::OFFHAND].damage(), 2);
}

#[test]
fn lure_and_luck_of_the_sea_go_onto_the_bobber() {
    let mut s = sim("fish_ench");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let mut rod = stack("fishing_rod", 1);
    let e = |k: &str| crate::game::enchant::by_key(k).unwrap().id;
    crate::game::enchant::write(&mut rod, "enchantments", &[(e("lure"), 3), (e("luck_of_the_sea"), 2)]);
    s.players.get_mut(&id).unwrap().inv.set(0, rod);
    s.use_projectile_item(id, 0);
    let h = s.fishing_hook_of(id).unwrap();
    let hk = pj::hook(&s.mobs.list[&h]).unwrap();
    assert_eq!((hk.lure_speed, hk.luck), (300, 2), "lure: 5 s a level; luck of the sea: 1 a level");
}

#[test]
fn luck_weighs_toward_treasure_and_treasure_needs_open_water() {
    let rod = stack("fishing_rod", 1);
    let name = |s: &ItemStack| s.info().name;
    let treasure = ["name_tag", "saddle", "bow", "fishing_rod", "book", "enchanted_book", "nautilus_shell"];
    let open = loot::This { open_water: Some(true), ..Default::default() };
    let closed = loot::This { open_water: Some(false), ..Default::default() };
    // Luck 100: junk weighs 10 - 200 and fish 85 - 100, so nothing; treasure 5 + 200.
    let lucky = loot::Ctx { tool: Some(&rod), this: Some(&open), luck: 100.0, ..Default::default() };
    for _ in 0..50 {
        let got = loot::roll("gameplay/fishing", &lucky);
        assert_eq!(got.len(), 1);
        assert!(treasure.contains(&name(&got[0])), "{}", name(&got[0]));
    }
    let shut = loot::Ctx { tool: Some(&rod), this: Some(&closed), luck: 100.0, ..Default::default() };
    assert!((0..20).all(|_| loot::roll("gameplay/fishing", &shut).is_empty()), "no treasure out of open water");
    let plain = loot::Ctx { tool: Some(&rod), this: Some(&closed), ..Default::default() };
    let mut fish = 0;
    for _ in 0..300 {
        let got = loot::roll("gameplay/fishing", &plain);
        assert_eq!(got.len(), 1);
        let n = name(&got[0]);
        assert!(!["name_tag", "saddle", "nautilus_shell", "book", "enchanted_book"].contains(&n), "{n}");
        fish += ["cod", "salmon", "tropical_fish", "pufferfish"].contains(&n) as u32;
    }
    assert!((220..290).contains(&fish), "85 in 95 are fish: {fish}");
}

#[test]
fn bamboo_only_comes_up_in_jungles() {
    let roll = |biome: &str| {
        let ctx = loot::Ctx { biome: Some(biome), ..Default::default() };
        (0..400).filter(|_| loot::roll("gameplay/fishing/junk", &ctx).iter().any(|s| s.info().name == "bamboo")).count()
    };
    assert!(roll("minecraft:bamboo_jungle") > 0);
    assert_eq!(roll("minecraft:plains"), 0);
}

#[test]
fn a_bobber_that_came_ashore_stays() {
    let mut s = sim("fish_ashore");
    pond(&mut s, -4..=4, 3..=16);
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.set(0, stack("fishing_rod", 1));
    s.use_projectile_item(id, 0);
    let h = s.fishing_hook_of(id).unwrap();
    // Thrown straight ahead: no hair to the side.
    assert_eq!(s.mobs.list[&h].pos[0], 0.5);
    fly_until(&mut s, h, HookState::Bobbing, 40);
    s.mobs.list.get_mut(&h).unwrap().pos = [0.5, -60.0, -3.5];
    let mut ground = 0;
    for _ in 0..1300 {
        fly(&mut s, 1);
        ground += s.mobs.list[&h].on_ground as i32;
    }
    // (Nothing pulls it down on the ground, so every other tick it is not "on" it, and the minute never ends.)
    assert!((500..=800).contains(&ground), "on the ground in {ground} of 1300 ticks");
}
