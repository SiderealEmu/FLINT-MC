//! Melee by the combat rules, on the flat test world (players stand at y = -60). The same
//! fights are played by a Java player and by a Bedrock player, in the order each edition's
//! client really sends its packets, and must come out the same.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, stack};
use super::*;
use crate::game::combat::{Indicator, Rules};
use crate::game::command_out::{CmdEvent, TitleKind};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn pushes(evs: &[Arc<Event>]) -> Vec<[f64; 3]> {
    evs.iter().filter_map(|e| if let Event::Velocity(v) = **e { Some(v) } else { None }).collect()
}

fn sounds(evs: &[Arc<Event>]) -> Vec<&'static str> {
    evs.iter()
        .filter_map(|e| if let Event::Sound { java, .. } = **e { Some(java.strip_prefix("entity.player.attack.").unwrap_or(java)) } else { None })
        .collect()
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
}

fn enchanted(name: &str, ench: &str, level: i32) -> ItemStack {
    let mut st = stack(name, 1);
    let e = crate::game::enchant::by_key(ench).unwrap();
    crate::game::enchant::write(&mut st, "enchantments", &[(e.id, level)]);
    st
}

/// An attacker at the origin looking south (+z) and a victim two blocks in front of it.
struct Duel {
    t: TestSim,
    a: i32,
    v: i32,
    rx: Rx,
}

fn duel(name: &str, rules: Rules, edition: Edition, weapon: ItemStack) -> Duel {
    let mut t = sim(name);
    t.s.combat = rules;
    let (a, _rxa) = join(&mut t, [0.5, -60.0, 0.5]);
    let (v, rx) = join(&mut t, [0.5, -60.0, 2.5]);
    // The receivers of the test players that are not watched may go: sends just fail.
    let p = t.players.get_mut(&a).unwrap();
    p.snap.edition = edition;
    p.melee.no_cooldown = !rules.cooldown;
    p.inv.set(0, weapon);
    p.last_held = (p.inv.selected, p.inv.held().id);
    p.dress();
    p.age = 100;
    let mut d = Duel { t, a, v, rx };
    d.rest(100);
    d
}

impl Duel {
    /// Let ticks pass for the attacker; the victim is healed and can be hurt again.
    fn rest(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.t.tick += 1;
            self.t.tick_player(self.a);
            self.t.player_server_motion(self.v);
        }
        let v = self.t.players.get_mut(&self.v).unwrap();
        (v.health, v.invulnerable, v.dead) = (20.0, 0, false);
        drain(&mut self.rx);
    }

    /// One click on the victim, in the order the attacker's edition sends it: Java attacks
    /// and then punches, Bedrock swings and then attacks.
    fn click(&mut self) -> (f32, Vec<Arc<Event>>) {
        let before = self.t.players[&self.v].health;
        let (id, target) = (self.a, self.v);
        match self.t.players[&id].snap.edition {
            Edition::Java => {
                self.t.handle(ToGame::Attack { id, target });
                self.t.handle(ToGame::Swing { id, reset: true });
            }
            Edition::Bedrock => {
                self.t.handle(ToGame::Swing { id, reset: false });
                self.t.handle(ToGame::Attack { id, target });
            }
        }
        (before - self.t.players[&self.v].health, drain(&mut self.rx))
    }

    fn attacker(&mut self) -> &mut Player {
        self.t.players.get_mut(&self.a).unwrap()
    }

    fn victim(&mut self) -> &mut Player {
        self.t.players.get_mut(&self.v).unwrap()
    }

    /// The attacker sprints (and moves, as a sprinting player does).
    fn sprint(&mut self) {
        let tick = self.t.tick;
        let a = self.attacker();
        a.sprinting = true;
        (a.melee.known, a.melee.known_tick) = ([0.0, 0.0, 0.28], tick);
    }

    /// The attacker is in the air and falling.
    fn fall(&mut self) {
        let a = self.attacker();
        a.snap.pos.on_ground = false;
        a.melee.grounded = false;
        a.fall_distance = 0.5;
    }
}

const EDITIONS: [Edition; 2] = [Edition::Java, Edition::Bedrock];

#[test]
fn the_cooldown_is_the_same_for_both_editions() {
    let mut weak = Vec::new();
    for ed in EDITIONS {
        let mut d = duel(&format!("melee_cooldown_{ed:?}"), Rules::java(), ed, stack("iron_sword", 1));
        // Recharged: the full 6 of an iron sword.
        let (dmg, evs) = d.click();
        assert_eq!(dmg, 6.0, "{ed:?}: a recharged iron sword");
        assert!(sounds(&evs).contains(&"sweep") || sounds(&evs).contains(&"strong"), "{ed:?}: {:?}", sounds(&evs));
        // Again 5 ticks later: an iron sword needs 12.5, so this one is weak.
        d.rest(5);
        let (dmg, evs) = d.click();
        let scale = (5.0 + 0.5) / 12.5f32;
        assert!((dmg - 6.0 * (0.2 + scale * scale * 0.8)).abs() < 1e-4, "{ed:?}: a hit 5 ticks after the last did {dmg}");
        assert_eq!(sounds(&evs), ["weak"], "{ed:?}");
        weak.push(dmg);
        // And after the full recharge it is strong again.
        d.rest(13);
        assert_eq!(d.click().0, 6.0, "{ed:?}: recharged again");
        // A swing at nothing restarts the recharge on both.
        d.rest(20);
        let id = d.a;
        d.t.handle(ToGame::Swing { id, reset: true });
        assert!(d.click().0 < 2.0, "{ed:?}: a hit right after a missed swing is weak");
    }
    assert_eq!(weak[0], weak[1], "Java and Bedrock players hit equally hard");
}

#[test]
fn java_knockback_is_the_same_for_both_editions() {
    for ed in EDITIONS {
        let mut d = duel(&format!("melee_kb_{ed:?}"), Rules::java(), ed, stack("stick", 1));
        // A plain hit: 0.4 away and 0.3608 up (0.4 and half of what gravity pulls one who
        // stands), as measured on the vanilla server.
        let (dmg, evs) = d.click();
        assert_eq!(dmg, 1.0);
        assert!(near(pushes(&evs)[0], [0.0, 0.3608, 0.4]), "{ed:?}: {:?}", pushes(&evs));
        // Sprinting: half a block more along the look, and the knockback sound.
        d.rest(20);
        d.sprint();
        let (_, evs) = d.click();
        assert!(near(pushes(&evs)[0], [0.0, 0.4, 0.7]), "{ed:?}: sprint hit {:?}", pushes(&evs));
        assert_eq!(sounds(&evs), ["knockback", "strong"], "{ed:?}");
        assert!(d.attacker().sprinting, "{ed:?}: sprinting is the client's to stop");
        // A victim in the air is not lifted (Java).
        d.rest(20);
        d.attacker().sprinting = false;
        d.victim().melee.grounded = false;
        let (_, evs) = d.click();
        assert!(near(pushes(&evs)[0], [0.0, -0.0784, 0.4]), "{ed:?}: in the air {:?}", pushes(&evs));
        d.victim().melee.grounded = true;
        // Inside the half second after a hit a stronger one only does the difference, and
        // does not push again.
        d.rest(20);
        d.click();
        d.attacker().inv.set(0, stack("iron_sword", 1));
        d.attacker().dress();
        d.attacker().attack_ticker = 100;
        let (dmg, evs) = d.click();
        assert_eq!(dmg, 5.0, "{ed:?}: 6 after 1 does 5 more");
        assert!(pushes(&evs).is_empty(), "{ed:?}: no second push {:?}", pushes(&evs));
    }
}

#[test]
fn a_jump_changes_java_knockback_like_vanilla() {
    let mut d = duel("melee_jump", Rules::java(), Edition::Java, stack("stick", 1));
    let v = d.v;
    // The victim jumps. Hit right away it still has the 0.42 of the jump, then gravity
    // pulls: 0.3332 a tick later, 0.2481, 0.1648... (all measured on the vanilla server).
    let mut at = Pos { x: 0.5, y: -59.58, z: 2.5, yaw: 0.0, pitch: 0.0, on_ground: false };
    let mut vel = 0.42_f32 as f64;
    for _ in 0..9 {
        d.t.moved(v, at);
        d.victim().invulnerable = 0;
        let (_, evs) = d.click();
        let p = pushes(&evs)[0];
        assert!((p[1] - vel).abs() < 1.0e-6 && (p[2] - 0.4_f32 as f64).abs() < 1.0e-9, "{p:?}, not {vel}");
        d.t.player_server_motion(v);
        vel = (vel - 0.08) * 0.98_f32 as f64;
        at.y += vel;
    }
    // Landed, only the pull is left of it.
    d.t.moved(v, Pos { y: -60.0, on_ground: true, ..at });
    d.t.player_server_motion(v);
    d.victim().invulnerable = 0;
    let (_, evs) = d.click();
    assert!(near(pushes(&evs)[0], [0.0, 0.3608, 0.4]), "{:?}", pushes(&evs));
}

#[test]
fn crits_and_sweeps_by_java_rules() {
    for ed in EDITIONS {
        let mut d = duel(&format!("melee_crit_{ed:?}"), Rules::java(), ed, stack("iron_sword", 1));
        // A cow next to the victim and one far away.
        let side = d.t.summon("cow", [1.5, -60.0, 2.5]).unwrap();
        let far = d.t.summon("cow", [0.5, -60.0, 8.5]).unwrap();
        for c in [side, far] {
            d.t.mobs.list.get_mut(&c).unwrap().set_no_ai(true);
        }
        let hp = |d: &Duel, c: i32| d.t.mobs.list[&c].health;
        let (dmg, evs) = d.click();
        assert_eq!(dmg, 6.0);
        assert_eq!(sounds(&evs), ["sweep"], "{ed:?}: a standing sword hit sweeps");
        assert_eq!(hp(&d, side), 9.0, "{ed:?}: the cow beside the victim takes 1");
        assert_eq!(hp(&d, far), 10.0, "{ed:?}: the far one nothing");
        // Falling: critical, half more, no sweep.
        d.rest(20);
        d.fall();
        let (dmg, evs) = d.click();
        assert_eq!(dmg, 9.0, "{ed:?}: critical");
        assert_eq!(sounds(&evs), ["crit"], "{ed:?}");
        assert!(evs.iter().any(|e| matches!(**e, Event::Crit { magic: false, .. })), "{ed:?}: sparkles");
        assert_eq!(hp(&d, side), 9.0, "{ed:?}: no sweep on a critical hit");
        // Falling but not recharged: no critical hit.
        d.rest(4);
        d.fall();
        let (dmg, _) = d.click();
        assert!(dmg < 3.0, "{ed:?}: a weak falling hit is not critical ({dmg})");
        // Sprinting and falling: a knockback hit instead.
        d.rest(20);
        d.fall();
        d.sprint();
        let (dmg, evs) = d.click();
        assert_eq!(dmg, 6.0, "{ed:?}: sprinting takes the critical hit away");
        assert_eq!(sounds(&evs), ["knockback", "strong"], "{ed:?}");
    }
}

#[test]
fn sharpness_sparkles_and_knockback_enchantment() {
    let mut d = duel("melee_ench", Rules::java(), Edition::Java, enchanted("iron_sword", "sharpness", 5));
    let (dmg, evs) = d.click();
    assert_eq!(dmg, 9.0, "Java: Sharpness V adds 3");
    assert!(evs.iter().any(|e| matches!(**e, Event::Crit { magic: true, .. })), "the enchantment's sparkles");
    let mut d = duel("melee_ench2", Rules::java(), Edition::Bedrock, enchanted("stick", "knockback", 2));
    let (_, evs) = d.click();
    assert!(near(pushes(&evs)[0], [0.0, 0.4, 1.2]), "Knockback II: {:?}", pushes(&evs));
}

/// With `rules = "bedrock"` both editions get what Mojang's Bedrock server does
/// (tools/bedrock_diff pvp scenarios against BDS 1.26.71).
#[test]
fn bedrock_rules_match_mojangs_server_for_both_editions() {
    for ed in EDITIONS {
        let mut d = duel(&format!("melee_bedrock_{ed:?}"), Rules::bedrock(), ed, stack("iron_sword", 1));
        assert!(d.attacker().attr(crate::game::attribute::ATTACK_SPEED) >= 1000.0, "{ed:?}: no cooldown meter for Java clients");
        // 7 for an iron sword, 0.4 flat and 0.4 up.
        let (dmg, evs) = d.click();
        assert_eq!(dmg, 7.0, "{ed:?}");
        assert!(near(pushes(&evs)[0], [0.0, 0.4, 0.4]), "{ed:?}: {:?}", pushes(&evs));
        assert_eq!(sounds(&evs), ["strong"], "{ed:?}: no sweeping");
        // No cooldown: the next hit is as hard as soon as the victim can be hurt again.
        d.rest(1);
        assert_eq!(d.click().0, 7.0, "{ed:?}: no recharge");
        // But the victim's half second still holds.
        let (dmg, evs) = d.click();
        assert_eq!(dmg, 0.0, "{ed:?}: hurt again too soon");
        assert_eq!(sounds(&evs), ["nodamage"], "{ed:?}");
        // Sprint hit: 0.6 flat, 0.32 up.
        d.rest(20);
        d.sprint();
        let (_, evs) = d.click();
        assert!(near(pushes(&evs)[0], [0.0, 0.32, 0.6]), "{ed:?}: sprint {:?}", pushes(&evs));
        // Sprinting and falling: critical too, 10.5.
        d.rest(20);
        d.fall();
        d.sprint();
        let (dmg, evs) = d.click();
        assert_eq!(dmg, 10.5, "{ed:?}: sprinting crit");
        assert!(near(pushes(&evs)[0], [0.0, 0.32, 0.6]), "{ed:?}: {:?}", pushes(&evs));
        d.attacker().sprinting = false;
        d.attacker().snap.pos.on_ground = true;
        d.attacker().melee.grounded = true;
        d.attacker().fall_distance = 0.0;
        // The sprint flag alone, standing still, is no sprint hit for a Bedrock client.
        d.rest(20);
        d.attacker().sprinting = true;
        let (_, evs) = d.click();
        let flat = if ed == Edition::Bedrock { 0.4 } else { 0.6 };
        assert!((pushes(&evs)[0][2] - flat).abs() < 1e-4, "{ed:?}: sprint flag while standing {:?}", pushes(&evs));
        d.attacker().sprinting = false;
        // A falling victim is lifted: half of its falling speed plus 0.48.
        d.rest(20);
        let v = d.v;
        d.t.tick += 1;
        d.t.moved(v, Pos { x: 0.5, y: -59.0, z: 2.5, yaw: 0.0, pitch: 0.0, on_ground: false });
        d.t.moved(v, Pos { x: 0.5, y: -59.2277, z: 2.5, yaw: 0.0, pitch: 0.0, on_ground: false });
        let (_, evs) = d.click();
        assert!(near(pushes(&evs)[0], [0.0, 0.48 + (-0.2277 - 0.08) * 0.98 / 2.0, 0.4]), "{ed:?}: falling victim {:?}", pushes(&evs));
        d.t.moved(v, Pos { x: 0.5, y: -60.0, z: 2.5, yaw: 0.0, pitch: 0.0, on_ground: true });
        // Axes are weaker than swords, Sharpness is 1.25 a level rounded down.
        for (weapon, dmg) in [
            (stack("iron_axe", 1), 6.0),
            (stack("netherite_sword", 1), 9.0),
            (stack("wooden_hoe", 1), 3.0),
            (stack("stick", 1), 1.0),
            (enchanted("iron_sword", "sharpness", 5), 13.0),
        ] {
            d.rest(20);
            d.attacker().inv.set(0, weapon.clone());
            d.attacker().dress();
            assert_eq!(d.click().0, dmg, "{ed:?}: {}", weapon.info().name);
        }
        // Knockback II: 1.12 flat.
        d.rest(20);
        d.attacker().inv.set(0, enchanted("iron_sword", "knockback", 2));
        let (_, evs) = d.click();
        assert!(near(pushes(&evs)[0], [0.0, 0.4, 1.12]), "{ed:?}: Knockback II {:?}", pushes(&evs));
    }
}

#[test]
fn bedrock_rules_throw_the_attacker_off_a_shield() {
    let mut d = duel("melee_recoil", Rules::bedrock(), Edition::Bedrock, stack("iron_sword", 1));
    let (a, v) = (d.a, d.v);
    // The victim faces the attacker with a raised shield.
    d.victim().snap.pos.yaw = 180.0;
    d.victim().inv.set(inventory::OFFHAND, stack("shield", 1));
    d.t.use_item(v, 1);
    d.t.tick += 6;
    assert!(d.t.is_blocking(v));
    let (tx, mut rxa) = tokio::sync::mpsc::unbounded_channel();
    d.t.players.get_mut(&a).unwrap().tx = tx.into();
    let (dmg, _) = d.click();
    assert_eq!(dmg, 0.0, "blocked");
    let back = pushes(&drain(&mut rxa));
    assert!(near(back[0], [0.0, 0.4, -0.6]), "the attacker is thrown back: {back:?}");
}

#[test]
fn reach_is_measured_from_the_eyes_to_the_targets_box() {
    for ed in EDITIONS {
        let mut d = duel(&format!("melee_reach_{ed:?}"), Rules::java(), ed, stack("stick", 1));
        // 3 blocks of reach + 3 of buffer, to the near side of the victim's box (0.3 in).
        d.victim().snap.pos.z = 0.5 + 6.25;
        assert_eq!(d.click().0, 1.0, "{ed:?}: 5.95 from the box");
        d.rest(20);
        d.victim().snap.pos.z = 0.5 + 6.35;
        let (dmg, evs) = d.click();
        assert_eq!(dmg, 0.0, "{ed:?}: 6.05 from the box is out of reach");
        assert!(sounds(&evs).is_empty() && pushes(&evs).is_empty(), "{ed:?}: nothing but the arm swing happens");
        // Creative players reach two blocks further.
        d.rest(20);
        d.attacker().gamemode = 1;
        d.attacker().dress();
        assert_eq!(d.click().0, 1.0, "{ed:?}: creative reach");
        // A strict server can cut the buffer.
        d.rest(20);
        d.attacker().gamemode = 0;
        d.attacker().dress();
        d.t.s.combat.reach_buffer = 0.5;
        d.victim().snap.pos.z = 0.5 + 3.9;
        assert_eq!(d.click().0, 0.0, "{ed:?}: 3.6 with half a block of buffer");
        d.rest(20);
        d.victim().snap.pos.z = 0.5 + 3.7;
        assert_eq!(d.click().0, 1.0, "{ed:?}: 3.4 with half a block of buffer");
    }
}

fn meter(evs: &[Arc<Event>], kind: TitleKind) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::Cmd(c) => match &**c {
                CmdEvent::Title { kind: k, text } if *k == kind => Some(text.to_legacy()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// A Bedrock client with Java's look is told how its sword fills, and gets no dots.
#[test]
fn bedrock_players_with_javas_look_get_its_indicator() {
    use crate::game::combat::Meter;
    let swords = |evs: &[Arc<Event>]| -> Vec<Meter> { evs.iter().filter_map(|e| if let Event::AttackMeter(m) = **e { Some(m) } else { None }).collect() };
    let mut d = duel("melee_look", Rules::java(), Edition::Bedrock, stack("iron_sword", 1));
    let (tx, mut rxa) = tokio::sync::mpsc::unbounded_channel();
    let (a, v) = (d.a, d.v);
    d.attacker().tx = tx.into();
    d.attacker().has_look = true;
    let mut ticks = |d: &mut Duel, n: usize| {
        for _ in 0..n {
            d.t.tick_player(a);
        }
        let evs = drain(&mut rxa);
        assert!(meter(&evs, TitleKind::ActionBar).is_empty(), "no dots");
        swords(&evs)
    };
    let columns = |all: &[Meter]| -> Vec<u8> { all.iter().filter_map(|m| if let Meter::Filling { columns, .. } = m { Some(*columns) } else { None }).collect() };
    ticks(&mut d, 30);
    // Pointing at nothing, the sword fills by the tick and goes when it is full.
    d.click();
    let all = ticks(&mut d, 20);
    assert_eq!(columns(&all), [1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14, 16]);
    assert_eq!(all.last(), Some(&Meter::Off));
    assert!(ticks(&mut d, 30).is_empty(), "nothing more to say");
    // Pointing at someone in reach, it says that it is ready, and now and then again.
    d.attacker().touch.target = v;
    assert_eq!(ticks(&mut d, 21), [Meter::Ready; 3]);
    d.victim().snap.pos.z += 30.0;
    assert_eq!(ticks(&mut d, 5), [Meter::Off], "out of reach");
    // Another item in the hand recharges too, as Java shows (from the tick after).
    d.attacker().inv.set(0, stack("diamond_axe", 1));
    assert_eq!(columns(&ticks(&mut d, 4)).len(), 3);
    // The dead see none.
    d.attacker().dead = true;
    assert_eq!(ticks(&mut d, 3), [Meter::Off]);
}

#[test]
fn bedrock_players_get_a_cooldown_meter_and_java_players_do_not() {
    for ed in EDITIONS {
        let mut d = duel(&format!("melee_meter_{ed:?}"), Rules::java(), ed, stack("iron_sword", 1));
        let (tx, mut rxa) = tokio::sync::mpsc::unbounded_channel();
        let a = d.a;
        d.t.players.get_mut(&a).unwrap().tx = tx.into();
        d.click();
        let mut drawn = Vec::new();
        for _ in 0..20 {
            d.t.tick_player(a);
            drawn.extend(meter(&drain(&mut rxa), TitleKind::ActionBar));
        }
        match ed {
            Edition::Java => assert!(drawn.is_empty(), "Java's client draws its own: {drawn:?}"),
            Edition::Bedrock => {
                let filled: Vec<usize> = drawn.iter().map(|t| t.split("\u{a7}7").next().unwrap().chars().filter(|c| *c == '\u{2d9}').count()).collect();
                assert!(filled.len() >= 8, "redrawn as it fills: {filled:?}");
                assert!(filled[..filled.len() - 1].windows(2).all(|w| w[0] < w[1]), "fills up: {filled:?}");
                assert_eq!(drawn.last().map(String::as_str), Some(" "), "and is wiped when full");
            }
        }
    }
    // Changing the held item restarts the recharge but draws no meter.
    let mut d = duel("melee_meter_switch", Rules::java(), Edition::Bedrock, stack("iron_sword", 1));
    let (tx, mut rxa) = tokio::sync::mpsc::unbounded_channel();
    let a = d.a;
    d.t.players.get_mut(&a).unwrap().tx = tx.into();
    d.attacker().inv.set(0, stack("diamond_sword", 1));
    for _ in 0..20 {
        d.t.tick_player(a);
    }
    assert!(meter(&drain(&mut rxa), TitleKind::ActionBar).is_empty());
    // Switched off, or with no cooldown, nothing is drawn.
    for rules in [Rules { indicator: Indicator::Off, ..Rules::java() }, Rules::bedrock()] {
        let mut d = duel("melee_meter_off", rules, Edition::Bedrock, stack("iron_sword", 1));
        let (tx, mut rxa) = tokio::sync::mpsc::unbounded_channel();
        let a = d.a;
        d.t.players.get_mut(&a).unwrap().tx = tx.into();
        d.click();
        for _ in 0..20 {
            d.t.tick_player(a);
        }
        assert!(meter(&drain(&mut rxa), TitleKind::ActionBar).is_empty());
    }
}

#[test]
fn mobs_are_hit_by_the_same_rules() {
    for (rules, sword, axe) in [(Rules::java(), 6.0, 9.0), (Rules::bedrock(), 7.0, 6.0)] {
        for ed in EDITIONS {
            let mut d = duel(&format!("melee_mob_{ed:?}_{}", rules.cooldown), rules, ed, stack("iron_sword", 1));
            let a = d.a;
            let hit = |d: &mut Duel, weapon: &str| {
                let cow = d.t.summon("cow", [0.5, -60.0, 2.0]).unwrap();
                d.t.mobs.list.get_mut(&cow).unwrap().set_no_ai(true);
                d.attacker().inv.set(0, stack(weapon, 1));
                d.attacker().dress();
                d.attacker().attack_ticker = 100;
                match d.t.players[&a].snap.edition {
                    Edition::Java => {
                        d.t.handle(ToGame::Attack { id: a, target: cow });
                        d.t.handle(ToGame::Swing { id: a, reset: true });
                    }
                    Edition::Bedrock => {
                        d.t.handle(ToGame::Swing { id: a, reset: false });
                        d.t.handle(ToGame::Attack { id: a, target: cow });
                    }
                }
                let hp = d.t.mobs.list.get(&cow).map_or(0.0, |m| m.health);
                d.t.mobs.list.remove(&cow);
                10.0 - hp
            };
            assert_eq!(hit(&mut d, "iron_sword"), sword, "{ed:?}, cooldown {}", rules.cooldown);
            assert_eq!(hit(&mut d, "iron_axe"), axe, "{ed:?}, cooldown {}", rules.cooldown);
        }
    }
}

#[test]
fn a_sneaking_bedrock_player_blocks_again_after_an_axe() {
    let mut d = duel("melee_axe", Rules::java(), Edition::Java, stack("iron_axe", 1));
    let v = d.v;
    d.victim().snap.edition = Edition::Bedrock;
    d.victim().snap.pos.yaw = 180.0;
    d.victim().inv.set(inventory::OFFHAND, stack("shield", 1));
    d.t.handle(ToGame::Sneak { id: v, sneaking: true });
    d.t.tick += 6;
    assert!(d.t.is_blocking(v));
    // The axe is blocked and knocks the shield down for 5 seconds.
    assert_eq!(d.click().0, 0.0);
    assert!(!d.t.is_blocking(v));
    for _ in 0..99 {
        d.t.tick += 1;
        d.t.tick_player(v);
    }
    assert!(!d.t.is_blocking(v), "still down after 99 ticks");
    // Still sneaking when the 5 seconds are over: the shield comes up by itself.
    for _ in 0..8 {
        d.t.tick += 1;
        d.t.tick_player(v);
    }
    assert!(d.t.is_blocking(v), "up again without a new sneak");
    d.attacker().attack_ticker = 100;
    assert_eq!(d.click().0, 0.0, "and blocks");
}

#[test]
fn block_reach_is_measured_from_the_eyes_to_the_block() {
    let mut t = sim("melee_block_reach");
    let (id, _rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let stone = super::redstone_tests::st("stone", &[]);
    t.set_gamemode(id, 1);
    let break_at = |t: &mut TestSim, z: i32| {
        t.set_block(0, -59, z, stone, false);
        t.handle(ToGame::Dig { id, action: Dig::Start, x: 0, y: -59, z, face: 1, seq: 1 });
        t.world.get_block(0, -59, z) != stone
    };
    // Creative: 5 blocks of reach and 1 of buffer, from the eyes (z 0.5) to the block's
    // near face.
    assert!(break_at(&mut t, 6), "5.5 blocks away");
    assert!(!break_at(&mut t, 7), "6.5 blocks away");
    t.players.get_mut(&id).unwrap().snap.pos.z += 0.7;
    assert!(break_at(&mut t, 7), "5.8 blocks away");
    t.players.get_mut(&id).unwrap().snap.pos.z -= 0.6;
    assert!(!break_at(&mut t, 7), "6.4 blocks away");
    t.players.get_mut(&id).unwrap().snap.pos.z = 0.5;
    // A Bedrock client reaches 12 blocks in creative by itself.
    t.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    assert!(break_at(&mut t, 7), "Bedrock creative, 6.5 blocks away");
    assert!(break_at(&mut t, 13), "Bedrock creative, 12.5 blocks away");
    assert!(!break_at(&mut t, 14), "Bedrock creative, 13.5 blocks away");
}

#[test]
fn impaling_hurts_what_lives_in_water() {
    let mut t = sim("melee-impaling");
    let trident = enchanted("trident", "impaling", 5);
    let bonus = |t: &TestSim, id: i32| melee::enchant_bonus(t.s.combat.damage, &trident, Some(t.mobs.list[&id].ty));
    let (turtle, cow) = (t.summon("turtle", [0.5, -60.0, 2.5]).unwrap(), t.summon("cow", [2.5, -60.0, 0.5]).unwrap());
    assert_eq!((bonus(&t, turtle), bonus(&t, cow)), (12.5, 0.0));
}

#[test]
fn blows_at_the_dying_are_heard() {
    let mut t = sim("melee-dying");
    let (a, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
    let cow = t.summon("cow", [0.5, -60.0, 2.0]).unwrap();
    t.players.get_mut(&a).unwrap().inv.set(0, stack("netherite_axe", 1));
    t.players.get_mut(&a).unwrap().dress();
    t.mobs.list.get_mut(&cow).unwrap().health = 1.0;
    let mut blow = |t: &mut TestSim| {
        t.players.get_mut(&a).unwrap().attack_ticker = 100;
        drain(&mut rx);
        t.attack(a, cow);
        sounds(&drain(&mut rx)).into_iter().filter(|s| !s.contains('.')).collect::<Vec<_>>()
    };
    let first = blow(&mut t);
    assert!(t.mobs.list[&cow].health <= 0.0 && !first.contains(&"nodamage"), "{first:?}");
    assert_eq!(blow(&mut t), ["nodamage"]);
}

/// `Player.itemAttackInteraction`: a weapon is used, and wears, on what is alive.
#[test]
fn a_weapon_is_used_on_the_living_only() {
    let mut d = duel("weapon_used", Rules::java(), Edition::Java, stack("iron_sword", 1));
    let used = |d: &Duel| d.t.stat_value(d.a, crate::game::stats::Stat::item(crate::game::stats::USED, items::item_id("iron_sword").unwrap()));
    let worn = |d: &Duel| d.t.players[&d.a].inv.slots[0].damage();
    d.t.attack(d.a, d.v);
    assert_eq!((used(&d), worn(&d)), (1, 1));
    for (kind, counts) in [("cow", 1), ("oak_boat", 0), ("armor_stand", 1)] {
        let before = (used(&d), worn(&d));
        let target = super::growing_tests::summon(&mut d.t, kind, [1.5, -60.0, 1.5], "");
        d.rest(20);
        d.t.attack(d.a, target);
        assert_eq!((used(&d) - before.0, worn(&d) - before.1), (counts, counts as u16), "{kind}");
    }
}
