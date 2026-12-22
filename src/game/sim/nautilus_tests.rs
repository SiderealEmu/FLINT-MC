//! Nautiluses and zombie nautiluses (mob/kinds/nautilus.rs), and their riders.

use super::decor_tests::nbt;
use super::horse_tests::{G, Rx, click, held, hold, m, sounds, ticks, world};
use super::redstone_tests::{TestSim, st, stack};
use super::*;
use crate::game::menu::MenuKind;
use crate::game::mob::brain::Mem;
use crate::game::mob::kinds::nautilus;
use crate::game::mob::types_gen::{id as ty, meta};
use crate::game::mob::vehicle::boat::key;
use crate::game::mob::{SpawnReason, leash, slot};

const OWNED: &str = "Owner:[I;0,0,0,1]";
const SADDLED: &str = "Owner:[I;0,0,0,1],equipment:{saddle:{id:\"minecraft:saddle\",count:1}}";
/// The middle of the tank.
const MID: [f64; 3] = [8.5, G + 5.0, 8.5];

/// The player at (8.5, 8.5) in a glass tank of water, 11 blocks each way.
fn tank(name: &str) -> (TestSim, i32, Rx) {
    let (mut t, p, rx) = world(name);
    for (x, y, z) in (2..=14).flat_map(|x| (-60..=-48).flat_map(move |y| (2..=14).map(move |z| (x, y, z)))) {
        let wall = [x, z].iter().any(|v| *v == 2 || *v == 14) || y == -48;
        t.set_block(x, y, z, st(if wall { "glass" } else { "water" }, &[]), false);
    }
    t.players.get_mut(&p).unwrap().snap.pos.y = MID[1];
    (t, p, rx)
}

fn put(t: &mut Sim, name: &str, at: [f64; 3], extra: &str) -> i32 {
    t.summon_nbt(name, at, &nbt(&format!("{{{extra}}}"))).unwrap()
}

/// Without the brain, which would send it for a swim.
fn still(t: &mut Sim, id: i32) {
    t.mobs.list.get_mut(&id).unwrap().ai.brain = None;
}

/// A Bedrock rider's stick, keys and look: the server moves the nautilus.
fn steer(t: &mut TestSim, p: i32, keys: u8, stick: [f32; 2], look: [f32; 2]) {
    let pl = t.players.get_mut(&p).unwrap();
    (pl.ride_keys, pl.ride_stick, pl.server_steers) = (keys, stick, true);
    (pl.snap.pos.yaw, pl.snap.pos.pitch) = (look[0], look[1]);
}

/// Pufferfish tame it, one in three; then it takes gear, opens its screen to a sneaking
/// player, eats any fish and stays where it is.
#[test]
fn pufferfish_tame_a_nautilus() {
    let (mut t, p, mut rx) = tank("nautilus-tame");
    let n = put(&mut t, "nautilus", MID, "Health:5.0f");
    still(&mut t, n);
    ticks(&mut t, 1);
    click(&mut t, p, n);
    assert!(t.vehicle_of(p).is_none(), "a wild one carries nobody");
    hold(&mut t, p, stack("saddle", 1));
    click(&mut t, p, n);
    hold(&mut t, p, stack("cod", 1));
    click(&mut t, p, n);
    assert_eq!((held(&t, p), m(&t, n).equipment[slot::SADDLE].is_empty()), (("cod", 1), true), "nor does it want these");
    sounds(&mut rx);
    let mut tries = 0;
    while !m(&t, n).tame() && tries < 200 {
        hold(&mut t, p, stack("pufferfish", 2));
        click(&mut t, p, n);
        assert_eq!(held(&t, p), ("pufferfish", 1));
        tries += 1;
    }
    assert_eq!(m(&t, n).owner, Some(t.players[&p].snap.uuid));
    assert!(sounds(&mut rx).contains(&"entity.nautilus.eat"));
    assert!(m(&t, n).persistent && m(&t, n).health == 5.0);
    hold(&mut t, p, stack("cod", 2));
    click(&mut t, p, n);
    assert_eq!((held(&t, p).1, m(&t, n).health), (1, 9.0), "twice what a cod gives");
    hold(&mut t, p, stack("cod_bucket", 1));
    click(&mut t, p, n);
    assert_eq!((held(&t, p).0, m(&t, n).health), ("water_bucket", 13.0), "a bucketed cod feeds as well");
    hold(&mut t, p, stack("saddle", 1));
    click(&mut t, p, n);
    hold(&mut t, p, stack("iron_nautilus_armor", 1));
    click(&mut t, p, n);
    let worn = |t: &Sim, s: usize| m(t, n).equipment[s].info().name;
    assert_eq!((worn(&t, slot::SADDLE), worn(&t, slot::BODY)), ("saddle", "iron_nautilus_armor"));
    let heard = sounds(&mut rx);
    assert!(heard.contains(&"item.nautilus_saddle_underwater_equip"), "{heard:?}");
    hold(&mut t, p, ItemStack::EMPTY);
    t.players.get_mut(&p).unwrap().env.sneaking = true;
    click(&mut t, p, n);
    assert!(matches!(t.players[&p].menu.kind, MenuKind::Mount { .. }), "its screen");
    t.players.get_mut(&p).unwrap().env.sneaking = false;
    // It stays about: 16 blocks around with a saddle, 32 without.
    ticks(&mut t, 1);
    let at = m(&t, n).block_pos();
    assert_eq!(m(&t, n).home, Some((at, 16)));
    t.with_mob(n, |m, _| m.set_item(slot::SADDLE, ItemStack::EMPTY));
    ticks(&mut t, 1);
    assert_eq!(m(&t, n).home.map(|h| h.1), Some(32));
}

/// Its rider swims it where they look, breathes with it, and the jump key dashes.
#[test]
fn a_nautilus_swims_and_dashes() {
    let (mut t, p, mut rx) = tank("nautilus-ride");
    let n = put(&mut t, "nautilus", [8.5, G + 5.0, 3.5], SADDLED);
    still(&mut t, n);
    ticks(&mut t, 1);
    click(&mut t, p, n);
    assert_eq!(t.vehicle_of(p), Some(n));
    ticks(&mut t, 1);
    let breath = t.players[&p].effect(crate::game::effect::BREATH_OF_THE_NAUTILUS).expect("breathes with it");
    assert!(breath.ambient && breath.duration > 55);
    // A terminal speed of 0.0325 / 0.1 blocks a tick, straight where the rider looks.
    steer(&mut t, p, 0, [0.0, 1.0], [0.0, 0.0]);
    ticks(&mut t, 20);
    let a = m(&t, n).pos;
    ticks(&mut t, 1);
    let step = m(&t, n).pos[2] - a[2];
    assert!(step > 0.27 && step < 0.326, "{step}");
    steer(&mut t, p, 0, [0.0, 0.0], [0.0, -90.0]);
    ticks(&mut t, 60);
    let a = m(&t, n).pos;
    steer(&mut t, p, 0, [0.0, 1.0], [0.0, -90.0]);
    ticks(&mut t, 5);
    let b = m(&t, n).pos;
    assert!(b[1] - a[1] > 0.4 && (b[2] - a[2]).abs() < 0.01, "up {} ahead {}", b[1] - a[1], b[2] - a[2]);
    steer(&mut t, p, 0, [0.0, 0.0], [180.0, 0.0]);
    ticks(&mut t, 100);
    assert!((m(&t, n).yaw.abs() - 180.0).abs() < 1.0, "it turned round: {}", m(&t, n).yaw);

    // Dashing: 1.2 blocks a tick at first, and then not for two seconds.
    sounds(&mut rx);
    let a = m(&t, n).pos;
    steer(&mut t, p, key::JUMP, [0.0, 0.0], [180.0, 0.0]);
    ticks(&mut t, 11);
    steer(&mut t, p, 0, [0.0, 0.0], [180.0, 0.0]);
    ticks(&mut t, 1);
    assert!((a[2] - m(&t, n).pos[2] - 1.2).abs() < 0.01, "{}", a[2] - m(&t, n).pos[2]);
    assert!(m(&t, n).data.bool(meta::ABSTRACT_NAUTILUS_DASH));
    assert!(sounds(&mut rx).contains(&"entity.nautilus.dash"));
    ticks(&mut t, 10);
    assert!(!m(&t, n).data.bool(meta::ABSTRACT_NAUTILUS_DASH));
    let b = m(&t, n).b;
    let mut waited = 11;
    while b.jump_cooldown(m(&t, n)) > 0 {
        ticks(&mut t, 1);
        waited += 1;
    }
    assert_eq!(waited, 40);
    assert!(sounds(&mut rx).contains(&"entity.nautilus.dash_ready"));
}

/// Hurt, it charges at whoever did it (only in water), once every four seconds; tame ones
/// and babies do not, and nobody can put a lead on an angry one.
#[test]
fn a_nautilus_charges_at_its_enemies() {
    let (mut t, p, mut rx) = tank("nautilus-charge");
    let pl = t.players.get_mut(&p).unwrap();
    pl.snap.pos.x = 40.0; // out of the way
    pl.all_ears = true;
    let n = put(&mut t, "nautilus", [6.5, G + 5.0, 8.5], "");
    let z = put(&mut t, "zombie", [11.5, G + 5.0, 8.5], "NoAI:1b,NoGravity:1b");
    ticks(&mut t, 2);
    assert!(leash::can_be_leashed(m(&t, n)));
    let hurt = |t: &mut Sim, id: i32, by: i32| {
        t.with_mob(id, move |m, cx| {
            let d = crate::game::mob::Damage { kind: DamageKind::MobAttack, attacker: Some(by), direct: Some(by), pos: None, breach: 0 };
            crate::game::mob::combat::hurt(m, cx, d, 1.0);
        });
    };
    hurt(&mut t, n, z);
    assert!(nautilus::aggravated(m(&t, n)) && !leash::can_be_leashed(m(&t, n)));
    let full = m(&t, z).health;
    let mut left = 400;
    while m(&t, z).health == full && left > 0 {
        ticks(&mut t, 1);
        left -= 1;
    }
    let lost = full - m(&t, z).health;
    assert!(lost > 2.9 && lost <= 3.0, "it rammed the zombie, which wears a little armour: {lost}");
    assert!(sounds(&mut rx).contains(&"entity.nautilus.dash"));
    assert!(m(&t, n).ai.mind.int(Mem::ChargeCooldownTicks).is_some_and(|c| c > 75), "and rests");
    assert!(!m(&t, n).ai.mind.has(Mem::AttackTarget));
    let saved = crate::game::mob::save::save(m(&t, n));
    let memories = saved.compound("Brain").and_then(|b| b.compound("memories")).unwrap();
    assert!(memories.get("minecraft:charge_cooldown_ticks").is_some() && memories.get("minecraft:angry_at").is_some());

    for (kind, extra) in [("tame", OWNED), ("baby", "Age:-24000")] {
        t.with_mob(n, |m, _| m.removed = true);
        ticks(&mut t, 1);
        let n = put(&mut t, "nautilus", [6.5, G + 5.0, 8.5], extra);
        ticks(&mut t, 2);
        hurt(&mut t, n, z);
        for _ in 0..200 {
            ticks(&mut t, 1);
            assert!(!m(&t, n).ai.mind.has(Mem::AttackTarget), "a {kind} one fights nobody");
        }
        t.with_mob(n, |m, _| m.removed = true);
    }
}

/// With nothing else to do it goes for a pufferfish, about every other time it thinks of it.
#[test]
fn a_nautilus_hunts_pufferfish() {
    let (mut t, p, _rx) = tank("nautilus-hunt");
    t.players.get_mut(&p).unwrap().snap.pos.x = 40.0;
    let n = put(&mut t, "nautilus", [6.5, G + 5.0, 8.5], "");
    let f = put(&mut t, "pufferfish", [10.5, G + 5.0, 8.5], "NoAI:1b,NoGravity:1b");
    let mut thought = 0;
    for _ in 0..4000 {
        ticks(&mut t, 1);
        let mind = &mut t.mobs.list.get_mut(&n).unwrap().ai.mind;
        if mind.entity(Mem::AttackTarget) == Some(f) {
            assert!(mind.int(Mem::AttackTargetCooldown).is_some_and(|c| (2398..=3600).contains(&c)));
            return;
        }
        // It would wait two to three minutes to think of it again.
        if mind.has(Mem::AttackTargetCooldown) {
            thought += 1;
            mind.erase(Mem::AttackTargetCooldown);
        }
    }
    panic!("never went for it in {thought} tries");
}

/// Out of the water a nautilus dries out; a zombie one does not, but the sun burns it unless
/// it wears armour.
#[test]
fn a_nautilus_belongs_in_the_water() {
    let (mut t, _p, _rx) = world("nautilus-land");
    t.world.set_game_time(1000);
    let n = put(&mut t, "nautilus", [10.5, G, 8.5], "NoAI:0b,Air:3s");
    still(&mut t, n);
    let mut left = 100;
    while m(&t, n).health == 15.0 && left > 0 {
        ticks(&mut t, 1);
        left -= 1;
    }
    assert_eq!(m(&t, n).health, 13.0);
    assert_eq!(m(&t, n).last_damage.map(|d| d.kind), Some(DamageKind::DryOut));
    let z = put(&mut t, "zombie_nautilus", [6.5, G, 8.5], "Air:3s");
    let armour = "equipment:{body:{id:\"minecraft:iron_nautilus_armor\",count:1}},drop_chances:{body:2.0f}";
    let covered = put(&mut t, "zombie_nautilus", [6.5, G, 12.5], armour);
    still(&mut t, z);
    still(&mut t, covered);
    let b = m(&t, z).b;
    assert!(b.burns_in_daylight(m(&t, z)) && b.sun_protection_slot(m(&t, z)) == slot::BODY);
    ticks(&mut t, 60);
    assert!(m(&t, z).last_damage.is_none_or(|d| d.kind != DamageKind::DryOut));
}

/// A calf of tame parents is born to the same owner; babies grow on a fish.
#[test]
fn nautiluses_have_young() {
    let (mut t, p, _rx) = tank("nautilus-breed");
    let a = put(&mut t, "nautilus", [7.5, G + 5.0, 8.5], OWNED);
    let b = put(&mut t, "nautilus", [9.5, G + 5.0, 8.5], OWNED);
    ticks(&mut t, 1);
    for n in [a, b] {
        hold(&mut t, p, stack("cod", 1));
        click(&mut t, p, n);
        assert!(m(&t, n).in_love > 0);
    }
    hold(&mut t, p, ItemStack::EMPTY);
    let baby = |t: &Sim| t.mobs.list.values().find(|m| m.ty == ty::NAUTILUS && m.is_baby()).map(|m| m.id);
    let mut left = 600;
    while baby(&t).is_none() && left > 0 {
        ticks(&mut t, 1);
        left -= 1;
    }
    let c = baby(&t).expect("a young one");
    assert_eq!(m(&t, c).owner, m(&t, a).owner);
    assert!(m(&t, c).tame() && !m(&t, c).b.can_use_slot(m(&t, c), slot::SADDLE));
    let age = m(&t, c).baby_age;
    t.with_mob(c, |m, _| m.pos = MID);
    hold(&mut t, p, stack("salmon_bucket", 1));
    click(&mut t, p, c);
    assert_eq!(held(&t, p).0, "water_bucket");
    assert!(m(&t, c).baby_age > age + 1000);
}

/// Half of the drowned with a trident come riding, which steers for them.
#[test]
fn drowned_come_on_zombie_nautiluses() {
    let (mut t, _p, _rx) = tank("nautilus-jockey");
    let (mut armed, mut riding) = (0, 0);
    for _ in 0..8000 {
        let id = t.spawn_mob(ty::DROWNED, MID, SpawnReason::Natural, None);
        let d = m(&t, id);
        let trident = d.equipment[slot::MAINHAND].info().name == "trident" && !d.is_baby();
        let mount = d.vehicle.map(|v| (v, m(&t, v).ty));
        if let Some((v, ty::ZOMBIE_NAUTILUS)) = mount {
            assert!(trident);
            assert!(m(&t, v).controlled_by_mob && !m(&t, v).persistent && !leash::can_be_leashed(m(&t, v)));
            assert!(m(&t, v).ai.mind.has(Mem::AttackTargetCooldown), "it was made ready like any other");
            riding += 1;
        }
        armed += trident as i32;
        t.mobs.list.clear();
    }
    assert!(armed > 200 && (riding - armed / 2).abs() < armed / 5, "{riding} of {armed}");
}
