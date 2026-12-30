//! What plugins have to say in fights (`plugin_fights.rs`): how far a blow throws, whether fire
//! takes, who is saved from death; and the brawl example, where friends help each other up.

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::interact_tests::{Rx, drain, survival};
use super::plugin_mob_tests::new;
use super::redstone_tests::{TestSim, sim, st, stack};
use super::*;
use crate::game::combat::Rules;
use crate::plugin::{self as pl, Ev, Host, runtime_tests};

/// Two players two blocks from each other, with the brawl example if it is to be there.
struct Ring {
    s: TestSim,
    a: i32,
    v: i32,
    rx: Rx,
}

fn ring(name: &str, edition: Edition, rules: Rules, plugin: bool) -> Option<Ring> {
    let mut s = sim(name);
    calm(&mut s);
    s.s.combat = rules;
    let (a, _) = join(&mut s, [0.5, -60.0, 0.5]);
    let (v, rx) = join(&mut s, [0.5, -60.0, 2.5]);
    for id in [a, v] {
        survival(&mut s, id);
        let p = s.players.get_mut(&id).unwrap();
        p.snap.edition = edition;
        (p.age, p.attack_ticker) = (100, 100);
    }
    if plugin {
        let rt = runtime_tests::load(name, &["brawl"])?;
        s.plugins.replace(Some(rt));
        s.with_plugins(|rt, h| rt.enable_all(h));
    }
    let mut r = Ring { s, a, v, rx };
    r.turns(3);
    Some(r)
}

impl Ring {
    /// The players' own turns, as the tick has them, after the mobs'.
    fn turns(&mut self, n: u32) {
        for _ in 0..n {
            self.s.plugins_mind_fires();
            run(&mut self.s, 1);
            self.s.plugins_mind_fires();
            self.s.tell_of_players();
            for id in [self.a, self.v] {
                self.s.tick_player(id);
                self.s.player_surroundings(id);
                self.s.player_server_motion(id);
            }
            self.s.plugin_tick();
        }
    }

    fn rules(&mut self, word: &str) {
        self.s.console_command(&format!("brawl {word}"), false);
        drain(&mut self.rx);
    }

    /// A blow, and what the client of whom it hits is told of their speed, now or when the tick ends.
    fn blow(&mut self) -> Vec<[f64; 3]> {
        self.s.players.get_mut(&self.a).unwrap().attack_ticker = 100;
        let (id, target) = (self.a, self.v);
        self.s.handle(ToGame::Attack { id, target });
        self.s.tell_of_players();
        drain(&mut self.rx).iter().filter_map(|e| if let Event::Velocity(v) = &**e { Some(*v) } else { None }).collect()
    }

    fn health(&self, id: i32) -> f32 {
        self.s.players[&id].health
    }
    fn harm(&mut self, id: i32, amount: f32, kind: DamageKind) -> bool {
        self.s.players.get_mut(&id).unwrap().invulnerable = 0;
        self.s.hurt(id, amount, kind, None, 0.0)
    }
    fn help(&mut self) {
        let (id, target) = (self.a, self.v);
        self.s.handle(ToGame::InteractEntity { id, target, hand: 0, at: [0.0, 1.0, 0.0] });
    }
}

fn rounded(v: [f64; 3]) -> [f64; 3] {
    v.map(|c| (c * 1000.0).round() / 1000.0)
}

const EDITIONS: [Edition; 2] = [Edition::Java, Edition::Bedrock];

/// Every way a blow throws a player, as it is and with a plugin that only watches, or says more
/// or less.
#[test]
fn plugins_say_how_far_a_blow_throws_players() {
    for (rules, by) in [(Rules::java(), "java"), (Rules::bedrock(), "bedrock")] {
        for edition in EDITIONS {
            let name = |n: &str| format!("fight_push_{by}_{edition:?}_{n}");
            let mut plain = ring(&name("plain"), edition, rules, false).unwrap();
            let usual = plain.blow();
            assert_eq!(usual.len(), 1, "{by} {edition:?}");
            let usual = usual[0];
            assert!(usual[2] > 0.3 && usual[1] > 0.2, "{by} {edition:?}: {usual:?}");
            let Some(mut r) = ring(&name("asked"), edition, rules, true) else { return };
            assert!(r.s.plugins.wants(Ev::Knockback) && r.s.plugins.wants(Ev::Dying) && r.s.plugins.wants(Ev::Ignite));
            assert_eq!(r.blow(), [usual], "{by} {edition:?}: as without the plugin");
            let hurt = r.health(r.v);
            assert_eq!(hurt, plain.health(plain.v));
            for (word, times) in [("combos", 0.5), ("sumo", 2.0)] {
                let Some(mut r) = ring(&name(word), edition, rules, true) else { return };
                r.rules(word);
                let still = r.s.players[&r.v].melee.server_vel;
                let v = r.blow();
                assert_eq!(v.len(), 1, "{by} {edition:?} {word}");
                assert!(
                    (v[0][2] - usual[2] * times).abs() < 1e-6 && (v[0][1] - usual[1]).abs() < 1e-6,
                    "{by} {edition:?} {word}: {v:?}, usually {usual:?}, from {still:?}"
                );
                assert!(if word == "sumo" { r.health(r.v) > 19.9 } else { r.health(r.v) == hurt }, "{word}");
            }
            // Somebody who is knocked out stays where they are, and is told of no speed.
            let Some(mut r) = ring(&name("down"), edition, rules, true) else { return };
            r.harm(r.v, 50.0, DamageKind::Magic);
            r.turns(12);
            drain(&mut r.rx);
            r.s.players.get_mut(&r.v).unwrap().absorption = 20.0;
            let from = r.s.players[&r.v].melee.server_vel;
            assert_eq!(r.blow(), Vec::<[f64; 3]>::new(), "{by} {edition:?}");
            assert_eq!(r.s.players[&r.v].melee.server_vel, from, "{by} {edition:?}");
            assert!(r.s.players[&r.v].absorption < 20.0, "it hit them");
        }
    }
}

#[test]
fn sprinting_and_enchantments_belong_to_the_push() {
    let push = |name: &str, plugin: bool, word: &str| -> Option<[f64; 3]> {
        let mut r = ring(name, Edition::Java, Rules::java(), plugin)?;
        if plugin {
            r.rules(word);
        }
        let mut sword = stack("wooden_sword", 1);
        let e = crate::game::enchant::by_key("knockback").unwrap();
        crate::game::enchant::write(&mut sword, "enchantments", &[(e.id, 2)]);
        let p = r.s.players.get_mut(&r.a).unwrap();
        p.inv.set(p.inv.selected, sword);
        p.last_held = p.inv.held().id;
        p.dress();
        let v = r.blow();
        assert_eq!(v.len(), 1, "{name}: one push for all of it");
        Some(v[0])
    };
    let usual = push("fight_knockback_plain", false, "").unwrap();
    assert!(usual[2] > 0.8, "{usual:?}");
    let Some(same) = push("fight_knockback_same", true, "normal") else { return };
    assert_eq!(same, usual);
    let half = push("fight_knockback_half", true, "combos").unwrap();
    assert!((half[2] - usual[2] / 2.0).abs() < 1e-6 && (half[1] - usual[1]).abs() < 1e-6, "{half:?} of {usual:?}");
}

#[test]
fn plugins_say_how_far_mobs_are_thrown() {
    let thrown = |name: &str, plugin: bool, word: &str| -> Option<([f64; 3], f32)> {
        let mut r = ring(name, Edition::Java, Rules::java(), plugin)?;
        if plugin {
            r.rules(word);
        }
        let cow = new(&mut r.s, "minecraft:cow", 2.5, 0.5, None);
        // (One that sets out for a walk just now is thrown from its walk.)
        r.s.mobs.list.get_mut(&cow).unwrap().rng = crate::game::mob::Rng::seeded(1);
        run(&mut r.s, 3);
        let (id, before) = (r.a, r.s.mobs.list[&cow].vel);
        r.s.players.get_mut(&id).unwrap().attack_ticker = 100;
        r.s.handle(ToGame::Attack { id, target: cow });
        let m = &r.s.mobs.list[&cow];
        Some(([0, 1, 2].map(|i| m.vel[i] - before[i]), m.health))
    };
    let (usual, health) = thrown("fight_cow_plain", false, "").unwrap();
    assert!(usual[0] > 0.3 && health == 9.0, "{usual:?} {health}");
    let Some(same) = thrown("fight_cow_same", true, "normal") else { return };
    assert_eq!(same, (usual, health));
    let (half, _) = thrown("fight_cow_half", true, "combos").unwrap();
    assert!((half[0] - usual[0] / 2.0).abs() < 1e-9 && (half[1] - usual[1]).abs() < 1e-9, "{half:?} of {usual:?}");
}

/// What mobs do to players and to each other goes by the plugin too, and so do shots.
#[test]
fn blows_of_mobs_and_shots_are_asked_about() {
    let push = |name: &str, plugin: bool, word: &str, shot: bool| -> Option<[f64; 3]> {
        let mut r = ring(name, Edition::Java, Rules::java(), plugin)?;
        if plugin {
            r.rules(word);
        }
        let v = r.v;
        drain(&mut r.rx);
        if shot {
            r.s.summon_nbt("arrow", [0.5, -58.8, 1.2], &nbt("{Motion:[0.0,0.0,1.5]}")).unwrap();
        } else {
            let z = r.s.summon_nbt("zombie", [0.5, -60.0, 1.5], &nbt("{NoAI:1b}")).unwrap();
            r.s.with_mob(z, |m, cx| mob::combat::do_hurt_target(m, cx, v));
        }
        for _ in 0..6 {
            run(&mut r.s, 1);
            r.s.tell_of_players();
        }
        let told: Vec<_> = drain(&mut r.rx).iter().filter_map(|e| if let Event::Velocity(v) = &**e { Some(rounded(*v)) } else { None }).collect();
        assert_eq!(told.len(), 1, "{name}: {told:?}");
        Some(told[0])
    };
    for (what, shot) in [("zombie", false), ("arrow", true)] {
        let usual = push(&format!("fight_{what}_plain"), false, "", shot).unwrap();
        assert!(usual[2] > 0.3, "{what} {usual:?}");
        let Some(same) = push(&format!("fight_{what}_same"), true, "normal", shot) else { return };
        assert_eq!(same, usual, "{what}");
        let double = push(&format!("fight_{what}_double"), true, "sumo", shot).unwrap();
        assert!((double[2] - 2.0 * usual[2]).abs() < 0.002 && double[1] == usual[1], "{what} {double:?} of {usual:?}");
    }
}

/// Whoever would die is knocked out: they live, cannot move, and a friend helps them up.
#[test]
fn nobody_dies_in_a_brawl_at_once() {
    for edition in EDITIONS {
        let Some(mut r) = ring(&format!("fight_down_{edition:?}"), edition, Rules::java(), true) else { return };
        let (a, v) = (r.a, r.v);
        assert!(r.harm(v, 50.0, DamageKind::Fall));
        assert_eq!((r.health(v), r.s.players[&v].dead, r.s.players[&v].held_still), (2.0, false, true));
        assert!(!drain(&mut r.rx).iter().any(|e| matches!(&**e, Event::Died { .. })), "no death screen");
        // They are helped up by whoever is near.
        r.s.players.get_mut(&a).unwrap().snap.pos.z = -4.5;
        r.help();
        assert!(r.s.players[&v].held_still, "too far away");
        r.s.players.get_mut(&a).unwrap().snap.pos.z = 0.5;
        r.help();
        let p = &r.s.players[&v];
        assert_eq!((p.health, p.absorption, p.held_still, p.dead), (8.0, 8.0, false, false));
        // The golden hearts take the next blow, and stay until they are used up.
        r.turns(45);
        assert!(r.harm(v, 5.0, DamageKind::Generic));
        assert_eq!((r.health(v), r.s.players[&v].absorption), (8.0, 3.0));
        // Knocked out again. (What becomes of them if nobody comes is in the plugin's own test, where
        // half a minute takes no time.)
        r.harm(v, 50.0, DamageKind::Generic);
        assert_eq!((r.health(v), r.s.players[&v].absorption, r.s.players[&v].held_still), (2.0, 0.0, true));
    }
}

#[test]
fn the_second_blow_kills_and_totems_work_as_ever() {
    let Some(mut r) = ring("fight_second", Edition::Java, Rules::java(), true) else { return };
    let (a, v) = (r.a, r.v);
    r.harm(v, 50.0, DamageKind::Generic);
    r.harm(v, 50.0, DamageKind::Generic);
    assert!(r.s.players[&v].dead && !r.s.players[&v].held_still);
    // With a totem.
    let totem = |r: &mut Ring, id: i32| r.s.players.get_mut(&id).unwrap().inv.slots[crate::game::inventory::OFFHAND] = stack("totem_of_undying", 1);
    let left = |r: &Ring, id: i32| r.s.players[&id].inv.slots[crate::game::inventory::OFFHAND].count;
    totem(&mut r, a);
    r.harm(a, 50.0, DamageKind::Generic);
    assert_eq!((r.health(a), left(&r, a), r.s.players[&a].held_still), (1.0, 0, false));
    // In the last round it saves nobody, and stays whole.
    r.rules("final");
    totem(&mut r, a);
    r.s.rules.set("keep_inventory", 1);
    r.s.apply_rules();
    r.harm(a, 50.0, DamageKind::Generic);
    assert!(r.s.players[&a].dead);
    assert_eq!(left(&r, a), 1);
    // `/kill` asks nobody.
    let Some(mut r) = ring("fight_kill", Edition::Java, Rules::java(), true) else { return };
    r.s.console_command("kill p1001", false);
    assert!(r.s.players[&v].dead);
}

/// Mobs: a pet is with its owner instead of dead, others die as ever, with and without totem.
#[test]
fn plugins_save_mobs_from_death() {
    let Some(mut r) = ring("fight_pets", Edition::Java, Rules::java(), true) else { return };
    let owner = r.s.players[&r.a].snap.uuid.to_string();
    let wolf = new(&mut r.s, "minecraft:wolf", 9.5, 0.5, None);
    r.s.set_owner(wolf, Some(&owner)).unwrap();
    assert!(r.s.hurt_mob(wolf, 200.0, DamageKind::Generic, None));
    let m = &r.s.mobs.list[&wolf];
    assert_eq!((m.health, m.dead, m.pos[0]), (2.0, false, 0.5));
    // The same where mobs do it, by their own turn's harm.
    r.s.console_command("tp @e[type=wolf] 9.5 -60 0.5", false);
    r.s.mobs.list.get_mut(&wolf).unwrap().invulnerable_time = 0;
    r.s.mobs.list.get_mut(&wolf).unwrap().health = 1.0;
    r.s.set_and_update([9, -60, 0], st("lava", &[("level", "0")]));
    run(&mut r.s, 3);
    let m = &r.s.mobs.list[&wolf];
    // (It may have set out for a step of its own since.)
    assert!(!m.dead && (m.pos[0] - 0.5).abs() < 1.0 && m.health > 0.0, "{} {:?}", m.health, m.pos);
    r.s.set_and_update([9, -60, 0], st("air", &[]));
    // Somebody's cow is nobody's pet.
    let cow = new(&mut r.s, "minecraft:cow", 4.5, 4.5, None);
    assert!(r.s.hurt_mob(cow, 200.0, DamageKind::Generic, None));
    assert!(r.s.mobs.list[&cow].dead);
    // A totem saves its holder, but not in the last round.
    for (word, saved) in [("normal", true), ("final", false)] {
        r.rules(word);
        let z = r.s.summon_nbt("zombie", [6.5, -60.0, 6.5], &nbt("{NoAI:1b,equipment:{offhand:{id:\"minecraft:totem_of_undying\",count:1}}}")).unwrap();
        assert!(r.s.hurt_mob(z, 200.0, DamageKind::Generic, None));
        let m = &r.s.mobs.list[&z];
        assert_eq!((m.dead, m.health == 1.0, m.equipment[mob::slot::OFFHAND].count), (!saved, saved, !saved as u8), "{word}");
    }
    let z = r.s.summon_nbt("zombie", [8.5, -60.0, 6.5], &nbt("{NoAI:1b}")).unwrap();
    r.s.console_command("kill @e[type=zombie]", false);
    assert!(r.s.mobs.list.get(&z).is_none_or(|m| m.dead));
}

/// What a mob leaves behind and who hears of it is the same with a plugin that has nothing to say.
#[test]
fn a_death_asked_about_is_like_any_other() {
    let dies = |name: &str, plugin: bool| -> Option<(Vec<String>, bool, u32)> {
        let mut r = ring(name, Edition::Java, Rules::java(), plugin)?;
        let cow = new(&mut r.s, "minecraft:cow", 2.5, 0.5, None);
        run(&mut r.s, 2);
        r.s.mobs.list.get_mut(&cow).unwrap().health = 0.5;
        drain(&mut r.rx);
        let id = r.a;
        r.s.handle(ToGame::Attack { id, target: cow });
        let heard = drain(&mut r.rx)
            .iter()
            .filter_map(|e| match &**e {
                Event::Sound { java, .. } | Event::MobSound { java, .. } => Some(java.replace("cow_moody", "cow")),
                _ => None,
            })
            .collect();
        let dead = r.s.mobs.list[&cow].dead;
        run(&mut r.s, 25);
        assert!(!r.s.mobs.list.contains_key(&cow));
        let kills = r.s.stat_value(id, crate::game::stats::Stat::custom(crate::game::stats::custom::MOB_KILLS));
        Some((heard, dead, kills as u32))
    };
    let usual = dies("fight_cow_dies", false).unwrap();
    assert!(usual.1 && usual.2 == 1 && usual.0.iter().any(|s| s == "entity.cow.death"), "{usual:?}");
    let Some(asked) = dies("fight_cow_dies_asked", true) else { return };
    assert_eq!(asked, usual);
}

#[test]
fn plugins_say_whether_fire_takes() {
    let Some(mut r) = ring("fight_fire", Edition::Java, Rules::java(), true) else { return };
    let (a, v) = (r.a, r.v);
    let fire = |r: &Ring, id: i32| r.s.players[&id].env.fire;
    let out = |r: &mut Ring, id: i32| r.s.players.get_mut(&id).unwrap().env.fire = -20;
    // Fire Aspect: as ever, half as long, or not at all.
    let mut sword = stack("wooden_sword", 1);
    let e = crate::game::enchant::by_key("fire_aspect").unwrap();
    crate::game::enchant::write(&mut sword, "enchantments", &[(e.id, 1)]);
    let p = r.s.players.get_mut(&a).unwrap();
    p.inv.set(p.inv.selected, sword);
    p.last_held = p.inv.held().id;
    p.dress();
    for (word, ticks) in [("normal", 80), ("combos", 40), ("sumo", -20)] {
        r.rules(word);
        out(&mut r, v);
        r.s.players.get_mut(&v).unwrap().invulnerable = 0;
        r.blow();
        r.s.plugins_mind_fires();
        assert_eq!(fire(&r, v), ticks, "{word}");
        let cow = new(&mut r.s, "minecraft:cow", 2.5, 0.5, None);
        r.s.players.get_mut(&a).unwrap().attack_ticker = 100;
        r.s.handle(ToGame::Attack { id: a, target: cow });
        r.s.plugins_mind_fires();
        assert_eq!(r.s.mobs.list[&cow].fire_ticks, ticks.max(0), "{word}");
        r.s.console_command("kill @e[type=cow]", false);
        run(&mut r.s, 21);
    }
    r.rules("normal");
    out(&mut r, v);
    // Flames: they set alight whoever stands in them, but not somebody who is knocked out.
    r.s.set_and_update([0, -60, 2], st("fire", &[]));
    r.turns(30);
    assert!(fire(&r, v) > 100, "{}", fire(&r, v));
    out(&mut r, v);
    r.s.players.get_mut(&v).unwrap().health = 20.0;
    r.harm(v, 50.0, DamageKind::Generic);
    r.s.players.get_mut(&v).unwrap().absorption = 20.0;
    r.s.players.get_mut(&v).unwrap().health = 2.0;
    // (The flames on them are seen until their next turn is over, as in the game.)
    r.turns(2);
    for _ in 0..60 {
        r.turns(1);
        assert!(!r.s.players[&v].snap.look.on_fire && fire(&r, v) <= 0);
    }
}

/// Mobs are thought ahead while blocks have their turns, and catch fire in a thought: plugins are
/// asked as soon as it is so.
#[test]
fn plugins_are_asked_of_mobs_that_caught_fire_in_a_thought() {
    let Some(mut r) = ring("fight_fire_thought", Edition::Java, Rules::java(), true) else { return };
    // (Thinking again whether a thought holds would light one more fire.)
    (r.s.mobs.luck.patient, r.s.mobs.luck.trusted) = (true, true);
    let cow = new(&mut r.s, "minecraft:cow", 4.5, 4.5, None);
    r.s.run_tick();
    r.s.set_and_update([4, -60, 4], st("lava", &[]));
    let used = r.s.mobs.luck.used;
    for tick in 0..6 {
        r.s.run_tick();
        let cow = r.s.mobs.list.get_mut(&cow).unwrap();
        assert!(cow.fire_ticks > 0, "tick {tick}: it does not burn");
        assert!(cow.lit.is_none(), "tick {tick}: it burns, and no plugin was asked");
        // (It is put out, and the lava sets it alight again.)
        cow.fire_ticks = 0;
    }
    assert!(r.s.mobs.luck.used > used, "none of it was thought ahead");
}

/// Zombies in the sun, a burning arrow, lava: what set them alight is told, once.
#[test]
fn what_set_somebody_alight_is_told_once() {
    let mut s = sim("fight_lit");
    calm(&mut s);
    let (me, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, me);
    let lit = |s: &Sim, id: i32| s.mobs.list[&id].lit;
    let z = new(&mut s, "minecraft:zombie", 4.5, 0.5, Some("{NoAI:1b}"));
    let m = s.mobs.list.get_mut(&z).unwrap();
    mob::motion::ignite_for_ticks(m, 100, Some(pl::FireCause::Sun.into()));
    assert_eq!(lit(&s, z), Some(pl::FireCause::Sun.into()));
    // It burns on, longer: that is not told again.
    let m = s.mobs.list.get_mut(&z).unwrap();
    m.lit = None;
    mob::motion::ignite_for_ticks(m, 200, Some(pl::FireCause::Lava.into()));
    assert_eq!((m.fire_ticks, m.lit), (200, None));
    // What does not burn is never asked about.
    let b = new(&mut s, "minecraft:blaze", 6.5, 0.5, Some("{NoAI:1b}"));
    mob::motion::ignite_for_ticks(s.mobs.list.get_mut(&b).unwrap(), 100, Some(pl::FireCause::Sun.into()));
    assert_eq!(lit(&s, b), None);
}

/// With no rest after a blow every one counts; with a long one hardly any.
#[test]
fn plugins_say_how_soon_the_next_blow_counts() {
    let Some(mut r) = ring("fight_rest", Edition::Java, Rules::java(), true) else { return };
    let v = r.v;
    let cow = new(&mut r.s, "minecraft:iron_golem", 6.5, 0.5, None);
    let both = |r: &mut Ring, n: u32| {
        for _ in 0..n {
            r.s.hurt(v, 1.0, DamageKind::Generic, None, 0.0);
            r.s.hurt_mob(cow, 1.0, DamageKind::Generic, None);
        }
        let got = (20.0 - r.health(v), 100.0 - r.s.mobs.list[&cow].health);
        r.s.players.get_mut(&v).unwrap().health = 20.0;
        r.s.mobs.list.get_mut(&cow).unwrap().health = 100.0;
        got
    };
    assert_eq!((r.s.rest_after_hurt(v), r.s.rest_after_hurt(cow)), (Some(10), Some(10)));
    assert_eq!(both(&mut r, 5), (1.0, 1.0));
    r.s.set_rest_after_hurt(v, Some(0)).unwrap();
    r.s.set_rest_after_hurt(cow, Some(0)).unwrap();
    assert_eq!(both(&mut r, 5), (5.0, 5.0));
    for (rest, counts) in [(Some(30), 2.0), (None, 4.0), (Some(4), 10.0)] {
        r.turns(60);
        (r.s.players.get_mut(&v).unwrap().health, r.s.mobs.list.get_mut(&cow).unwrap().health) = (20.0, 100.0);
        r.s.set_rest_after_hurt(v, rest).unwrap();
        r.s.set_rest_after_hurt(cow, rest).unwrap();
        for _ in 0..40 {
            r.s.hurt(v, 1.0, DamageKind::Generic, None, 0.0);
            r.s.hurt_mob(cow, 1.0, DamageKind::Generic, None);
            r.turns(1);
        }
        assert_eq!((20.0 - r.health(v), 100.0 - r.s.mobs.list[&cow].health), (counts, counts), "{rest:?}");
    }
    assert!(r.s.set_rest_after_hurt(99999, None).is_err() && r.s.rest_after_hurt(99999).is_none());
    // The world keeps it with a mob, and nothing is left of it afterwards.
    r.s.set_rest_after_hurt(cow, None).unwrap();
    assert!(r.s.mobs.list[&cow].custom_data.is_none());
    // The brawl's own rules hold for whoever is there.
    r.rules("combos");
    assert_eq!((r.s.rest_after_hurt(r.a), r.s.rest_after_hurt(v)), (Some(0), Some(0)));
    r.rules("normal");
    assert_eq!(r.s.rest_after_hurt(v), Some(10));
}

#[test]
fn plugins_give_breath_and_golden_hearts() {
    let mut s = sim("fight_breath");
    calm(&mut s);
    let (me, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    survival(&mut s, me);
    let cow = new(&mut s, "minecraft:cow", 4.5, 0.5, Some("{NoAI:1b}"));
    let axolotl = new(&mut s, "minecraft:axolotl", 6.5, 0.5, Some("{NoAI:1b}"));
    let breath = |s: &mut Sim, id: i32| s.get_breath(id).map(|b| (b.left, b.most));
    assert_eq!((breath(&mut s, me), breath(&mut s, cow)), (Some((300, 300)), Some((300, 300))));
    assert_eq!(breath(&mut s, axolotl).unwrap().1, 6000);
    let stick = pl::ItemStack { id: "minecraft:stick".into(), count: 1, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None };
    let stick = s.drop_item(&stick, pl::Location { dimension: pl::Dimension::Overworld, x: 2.0, y: -60.0, z: 2.0, yaw: 0.0, pitch: 0.0 }).unwrap();
    assert!(s.get_breath(stick).is_none() && s.set_absorption(stick, 2.0).is_err(), "a stick neither breathes nor lives");
    for id in [me, cow] {
        s.set_breath(id, 40).unwrap();
        assert_eq!(breath(&mut s, id), Some((40, 300)));
    }
    s.set_breath(me, u32::MAX).unwrap();
    assert_eq!(breath(&mut s, me), Some((300, 300)));
    assert!(s.set_breath(99999, 1).is_err() && s.get_breath(99999).is_none());
    // Golden hearts: there, used up by harm, more than the effect gives, and gone when taken.
    drain(&mut rx);
    for id in [me, cow] {
        assert_eq!(s.get_absorption(id), 0.0);
        s.set_absorption(id, 6.0).unwrap();
        assert_eq!(s.get_absorption(id), 6.0);
    }
    s.hurt(me, 4.0, DamageKind::Magic, None, 0.0);
    s.hurt_mob(cow, 4.0, DamageKind::Magic, None);
    assert_eq!((s.players[&me].health, s.get_absorption(me), s.mobs.list[&cow].health, s.get_absorption(cow)), (20.0, 2.0, 10.0, 2.0));
    s.console_command("effect give p1000 absorption 1 1", false);
    assert!(s.get_absorption(me) >= 8.0, "{}", s.get_absorption(me));
    for _ in 0..25 {
        s.tick_effects(me);
    }
    assert!(s.get_absorption(me) <= 6.0, "the effect's own go with it: {}", s.get_absorption(me));
    for id in [me, cow] {
        s.set_absorption(id, 0.0).unwrap();
        assert_eq!(s.get_absorption(id), 0.0);
    }
    assert!(s.set_absorption(99999, 1.0).is_err() && s.get_absorption(99999) == 0.0);
}

/// A plugin's own harm has the kind it says, with all that goes with that, and a blast can be
/// somebody's: they did it to whoever it kills.
#[test]
fn plugins_say_what_harms_and_whose_blast_it_is() {
    let mut s = sim("fight_kinds");
    let (a, _a) = join(&mut s, [0.5, -60.0, 0.5]);
    let (v, mut told) = join(&mut s, [2.5, -60.0, 0.5]);
    survival(&mut s, v);
    let hurt = |s: &mut TestSim, kind: Option<&str>| {
        s.players.get_mut(&v).unwrap().invulnerable = 0;
        Host::damage(&mut **s, v, 4.0, None, kind)
    };
    s.console_command("effect give p1001 fire_resistance", false);
    assert_eq!(hurt(&mut s, Some("minecraft:lava")), Ok(false), "fire does nothing to them");
    assert_eq!(hurt(&mut s, Some("magic")), Ok(true));
    assert_eq!(hurt(&mut s, None), Ok(true));
    assert_eq!(s.players[&v].health, 12.0);
    let e = hurt(&mut s, Some("lavva")).unwrap_err();
    assert!(e.contains("kind of damage") && e.contains("lava"), "{e}");
    assert_eq!(Host::damage(&mut *s, 9999, 4.0, None, None).unwrap_err(), pl::fails::NO_ENTITY);

    let near = pl::Location { dimension: pl::Dimension::Overworld, x: 2.5, y: -60.0, z: 1.5, yaw: 0.0, pitch: 0.0 };
    s.players.get_mut(&v).unwrap().invulnerable = 0;
    Host::explode(&mut *s, near, 4.0, false, false, Some(a)).unwrap();
    assert!(s.players[&v].dead);
    let died = std::iter::from_fn(|| told.try_recv().ok()).find_map(|e| if let Event::YouDied { message, .. } = &*e { Some(format!("{message:?}")) } else { None }).expect("died");
    assert!(died.contains("death.attack.explosion.player") && died.contains("p1000"), "{died}");
    assert_eq!(Host::explode(&mut *s, near, 4.0, false, false, Some(9999)), Err(pl::fails::NO_ENTITY.into()));
}
