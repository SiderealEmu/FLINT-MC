//! Wardens (mob/kinds/warden.rs) on the flat test world (players stand at y = -60 on grass).

use super::brain_tests::{calm, nbt, of_type};
use super::environment_tests::join;
use super::interact_tests::{drain, survival};
use super::redstone_tests::{TestSim, sim, stack};
use super::*;
use crate::game::effect::DARKNESS;
use crate::game::gameevent::GameEvent;
use crate::game::mob::brain::Mem;
use crate::game::mob::data::pose;
use crate::game::mob::suspects::Suspects;
use crate::game::mob::types_gen::{attr, meta};
use crate::game::mob::{Damage, Mob, SpawnReason, combat};
use gameevent::GameCtx;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// Mobs, projectiles and what the listeners hear.
fn run(t: &mut Sim, n: u32) {
    for _ in 0..n {
        super::shulker_tests::run(t, 1);
        t.tick_listeners();
        t.tell_of_players();
    }
}

fn at(t: &Sim, id: i32) -> &Mob {
    &t.mobs.list[&id]
}

/// (One summoned with data of its own digs itself in at once, as in vanilla: it never got
/// its first minute.)
fn warden(t: &mut Sim, pos: [f64; 3]) -> i32 {
    t.summon("warden", pos).unwrap()
}

/// A warden that stays where it is (it has no speed) and does not sniff around.
fn rooted(t: &mut Sim, pos: [f64; 3]) -> i32 {
    let w = warden(t, pos);
    t.with_mob(w, |m, _| {
        m.attrs.set_base(attr::MOVEMENT_SPEED, 0.0);
        m.ai.mind.set(Mem::SniffCooldown, mob::brain::Val::Unit);
    });
    w
}

fn quiet(name: &str) -> TestSim {
    let mut t = sim(name);
    calm(&mut t);
    t.s.difficulty = 2;
    t
}

fn victim(t: &mut Sim, pos: [f64; 3]) -> (i32, Rx) {
    let (p, rx) = join(t, pos);
    survival(t, p);
    (p, rx)
}

fn heard(ev: &[Arc<Event>], name: &str) -> usize {
    ev.iter().filter(|e| matches!(&***e, Event::MobSound { java, .. } | Event::Sound { java, .. } if *java == name)).count()
}

/// How angry it is at one entity.
fn anger_at(t: &Sim, w: i32, id: i32) -> i32 {
    let mob::kinds::Kind::Warden(s) = &at(t, w).kind else { panic!("no warden") };
    s.anger(Some(id))
}

/// Ticks until `done` (at most `n`).
fn until(t: &mut Sim, n: u32, done: impl Fn(&Sim) -> bool) -> Option<u32> {
    (1..=n).find(|_| {
        run(t, 1);
        done(t)
    })
}

#[test]
fn a_shriekers_warden_climbs_out_of_the_ground() {
    let mut t = quiet("warden-emerge");
    let (p, mut rx) = victim(&mut t, [0.5, -60.0, 12.5]);
    let w = t.spawn_mob(mob::types_gen::id::WARDEN, [0.5, -60.0, 0.5], SpawnReason::Triggered, None);
    let m = at(&t, w);
    assert_eq!((m.pose(), m.b.spawn_data(m), m.height()), (pose::EMERGING, 1, 1.0));
    run(&mut t, 2);
    let ev = drain(&mut rx);
    assert_eq!((heard(&ev, "entity.warden.agitated"), heard(&ev, "entity.warden.emerge")), (1, 1));
    // Nothing can hurt it, it hears nothing, blasts leave it alone.
    let blow = Damage::by(DamageKind::PlayerAttack, p);
    assert_eq!(t.with_mob(w, |m, cx| combat::hurt(m, cx, blow, 5.0)), Some(false));
    t.game_event(GameEvent::Eat, [2.5, -60.0, 0.5], GameCtx::by(p));
    t.explode([1.5, -60.0, 0.5], 3.0, false, explosion::Interaction::None, None, None);
    run(&mut t, 20);
    let m = at(&t, w);
    assert_eq!((m.health, anger_at(&t, w, p), m.vel[0], m.b.pushable(m)), (500.0, 0, 0.0, false));
    let up = until(&mut t, 200, |t| at(t, w).pose() != pose::EMERGING).unwrap();
    assert!((108..=116).contains(&up), "it took {up} more ticks");
    let m = at(&t, w);
    assert_eq!((m.b.spawn_data(m), m.height() as f32, m.b.pushable(m)), (0, 2.9, true));
}

#[test]
fn noise_makes_it_look_then_roar_then_attack() {
    let mut t = quiet("warden-noise");
    let (p, mut rx) = victim(&mut t, [0.5, -60.0, 12.5]);
    let w = warden(&mut t, [0.5, -60.0, 0.5]);
    t.with_mob(w, |m, _| m.ai.mind.set_for(Mem::SniffCooldown, mob::brain::Val::Unit, 5000));
    run(&mut t, 5);
    drain(&mut rx);
    t.game_event(GameEvent::BlockPlace, [0.5, -60.0, 9.5], GameCtx::by(p));
    run(&mut t, 14);
    assert_eq!(anger_at(&t, w, p), 35);
    let ev = drain(&mut rx);
    assert_eq!((heard(&ev, "entity.warden.tendril_clicks"), heard(&ev, "entity.warden.listening")), (1, 1));
    assert_eq!(at(&t, w).ai.mind.pos(Mem::DisturbanceLocation), Some([0, -60, 9]));
    // It goes there, and hears nothing else for two seconds.
    t.game_event(GameEvent::BlockPlace, [0.5, -60.0, 9.5], GameCtx::by(p));
    run(&mut t, 20);
    assert!(anger_at(&t, w, p) <= 35 && at(&t, w).pos[2] > 1.5, "at {:?}", at(&t, w).pos);
    assert_eq!(at(&t, w).data.get(meta::WARDEN_CLIENT_ANGER_LEVEL).as_int(), anger_at(&t, w, p));
    for more in [68, 103] {
        until(&mut t, 41, |t| !at(t, w).ai.mind.has(Mem::VibrationCooldown)).unwrap();
        t.game_event(GameEvent::BlockPlace, [0.5, -60.0, 12.5], GameCtx::by(p));
        run(&mut t, 14);
        assert!((more - 8..=more).contains(&anger_at(&t, w, p)) || at(&t, w).pose() == pose::ROARING, "{}", anger_at(&t, w, p));
    }
    until(&mut t, 5, |t| at(t, w).pose() == pose::ROARING).expect("it roars");
    run(&mut t, 26);
    let ev = drain(&mut rx);
    assert_eq!((heard(&ev, "entity.warden.listening_angry"), heard(&ev, "entity.warden.roar")), (2, 1));
    assert_eq!(at(&t, w).target, None);
    until(&mut t, 90, |t| at(t, w).target == Some(p)).expect("it goes for the player after its roar");
    let health = t.players[&p].health;
    until(&mut t, 200, |t| t.players[&p].health < health || t.players[&p].dead).expect("a blow");
    assert!(t.players[&p].dead, "30 damage");
    assert_eq!(heard(&drain(&mut rx), "entity.warden.attack_impact"), 1);
    // The dead are forgotten.
    run(&mut t, 21);
    assert_eq!((at(&t, w).target, anger_at(&t, w, p)), (None, 0));
}

#[test]
fn it_sniffs_out_who_stands_still() {
    let mut t = quiet("warden-sniff");
    let (p, mut rx) = victim(&mut t, [0.5, -60.0, 4.5]);
    let w = rooted(&mut t, [0.5, -60.0, 0.5]);
    t.with_mob(w, |m, _| m.ai.mind.erase(Mem::SniffCooldown));
    until(&mut t, 45, |t| at(t, w).pose() == pose::SNIFFING).expect("it sniffs as soon as it can");
    assert_eq!(anger_at(&t, w, p), 0);
    until(&mut t, 90, |t| at(t, w).pose() == pose::STANDING).unwrap();
    assert!((34..=35).contains(&anger_at(&t, w, p)));
    assert_eq!(at(&t, w).ai.mind.pos(Mem::DisturbanceLocation), Some([0, -60, 4]));
    assert_eq!(heard(&drain(&mut rx), "entity.warden.sniff"), 1);
    // Creative players, other wardens and armor stands are nothing to it.
    let other = warden(&mut t, [2.5, -60.0, 0.5]);
    let stand = t.summon("armor_stand", [0.5, -60.0, 2.5]).unwrap();
    t.players.get_mut(&p).unwrap().gamemode = 1;
    until(&mut t, 60, |t| !at(t, w).ai.mind.has(Mem::NearestAttackable)).expect("nobody left to smell");
    assert!(t.mobs.list.contains_key(&other) && t.mobs.list.contains_key(&stand));
}

#[test]
fn it_booms_at_whom_it_cannot_reach() {
    let mut t = quiet("warden-boom");
    let (p, mut rx) = victim(&mut t, [4.5, -50.0, 0.5]);
    for (slot, item) in [(inventory::HEAD, "netherite_helmet"), (inventory::HEAD + 1, "netherite_chestplate")] {
        t.players.get_mut(&p).unwrap().inv.slots[slot] = stack(item, 1);
    }
    t.players.get_mut(&p).unwrap().dress();
    for y in -60..-50 {
        t.command_setblock([4, y, 0], "stone");
    }
    let w = rooted(&mut t, [0.5, -60.0, 0.5]);
    run(&mut t, 2);
    // A blow from the front: it attacks at once, but uses its fists for ten seconds.
    let blow = Damage::by(DamageKind::PlayerAttack, p);
    t.with_mob(w, |m, cx| combat::hurt(m, cx, blow, 1.0));
    assert_eq!((anger_at(&t, w, p), at(&t, w).ai.mind.entity(Mem::AttackTarget)), (100, Some(p)));
    let charge = until(&mut t, 260, |t| at(t, w).data.snapshot().lifetime == 1).expect("a sonic boom");
    assert!((198..=204).contains(&charge), "after {charge} ticks");
    let ev = drain(&mut rx);
    assert_eq!(heard(&ev, "entity.warden.sonic_charge"), 1);
    let health = t.players[&p].health;
    let melee = &mut t.players.get_mut(&p).unwrap().melee;
    (melee.server_vel, melee.grounded) = ([0.0, -0.0784, 0.0], true); // it stands
    let boom = until(&mut t, 60, |t| t.players[&p].health < health).unwrap();
    assert!((34..=36).contains(&boom), "it went off after {boom} ticks");
    assert_eq!(t.players[&p].health, health - 10.0, "no armour helps");
    let ev = drain(&mut rx);
    assert_eq!(heard(&ev, "entity.warden.sonic_boom"), 1);
    let puffs = ev.iter().filter(|e| matches!(&***e, Event::Cmd(c) if matches!(&**c, crate::game::command_out::CmdEvent::Particle { .. }))).count();
    // From the chest (1.6 up) to the eyes and seven blocks on.
    let d = ((4.0_f64).powi(2) + (10.0_f64 + 1.62 - 1.6).powi(2)).sqrt();
    assert_eq!(puffs, d.floor() as usize + 6);
    // The push of any hit, and the boom's own on top, both a tenth less for the helmet.
    let r = 1.0 - 0.1;
    let want = [0.4 * r + 4.0 / d * 2.5 * r, -0.0784 / 2.0 + 0.4 * r + (10.0 + 1.62 - 1.6) / d * 0.5 * r, 0.0];
    let pushes: Vec<_> = ev.iter().filter_map(|e| if let Event::Velocity(v) = &**e { Some(*v) } else { None }).collect();
    assert!(pushes.len() == 1 && (0..3).all(|a| (pushes[0][a] - want[a]).abs() < 1e-3), "pushed away, once: {pushes:?}, not {want:?}");
    // The next one 26 + 40 ticks after this one went off.
    let again = until(&mut t, 120, |t| at(t, w).data.snapshot().lifetime == 1 && t.players[&p].health == health - 10.0);
    assert!(again.is_some());
}

#[test]
fn it_breaks_through_shields() {
    let mut t = quiet("warden-shield");
    let (p, _rx) = victim(&mut t, [0.5, -60.0, 2.0]);
    t.players.get_mut(&p).unwrap().snap.pos.yaw = 180.0;
    t.players.get_mut(&p).unwrap().inv.set(inventory::OFFHAND, stack("shield", 1));
    t.use_item(p, 1);
    let w = rooted(&mut t, [0.5, -60.0, 0.5]);
    run(&mut t, 6);
    assert!(t.is_blocking(p));
    t.with_mob(w, |m, cx| m.b.do_hurt_target(m, cx, p));
    let shield = t.players[&p].inv.slots[inventory::OFFHAND].id;
    assert_eq!(t.players[&p].health, 20.0);
    assert!(!t.is_blocking(p));
    assert_eq!(t.item_cooldowns.get(&(p, "shield".into())).map(|until| until - t.tick), Some(100));
}

#[test]
fn left_alone_it_digs_itself_in() {
    let mut t = quiet("warden-dig");
    // (Out of its way: it would mind bumping into them.)
    let (p, mut rx) = join(&mut t, [0.5, -50.0, 0.5]);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    let w = warden(&mut t, [0.5, -60.0, 0.5]);
    run(&mut t, 1195);
    assert_eq!(at(&t, w).pose(), pose::STANDING);
    drain(&mut rx);
    let digs = until(&mut t, 300, |t| at(t, w).pose() == pose::DIGGING).expect("it digs");
    assert!(at(&t, w).b.ignores_explosions(at(&t, w)));
    run(&mut t, 1);
    assert_eq!(heard(&drain(&mut rx), "entity.warden.dig"), 1, "after {digs}");
    let gone = until(&mut t, 120, |t| !t.mobs.list.contains_key(&w)).expect("gone");
    assert!((98..=101).contains(&gone), "{gone} ticks");
    // One that must not vanish stays.
    let named = rooted(&mut t, [0.5, -60.0, 0.5]);
    t.with_mob(named, |m, _| {
        m.persistent = true;
        m.ai.mind.set_for(Mem::DigCooldown, mob::brain::Val::Unit, 20);
    });
    run(&mut t, 60);
    assert_eq!(at(&t, named).pose(), pose::STANDING);
}

#[test]
fn shots_turn_it_on_the_shooter() {
    let mut t = quiet("warden-shots");
    let (p, _rx) = victim(&mut t, [0.5, -60.0, 14.5]);
    let w = rooted(&mut t, [0.5, -60.0, 0.5]);
    run(&mut t, 2);
    let land = |t: &mut Sim, x: f64| {
        // (It is not to hear the throw itself.)
        t.with_mob(w, |m, _| m.ai.mind.set_for(Mem::VibrationCooldown, mob::brain::Val::Unit, 1));
        let mut ball = mob::projectile::new(mob::types_gen::id::SNOWBALL, [x, -58.0, 3.5]);
        mob::projectile::set_owner(&mut ball, Some((p, t.players[&p].snap.uuid, true)));
        t.add_mob(ball);
        run(t, 25);
    };
    // The first shot: where it landed. The second one within five seconds: the shooter.
    land(&mut t, 4.5);
    assert!((9..=10).contains(&anger_at(&t, w, p)));
    assert_eq!(at(&t, w).ai.mind.pos(Mem::DisturbanceLocation).map(|p| (p[0], p[2])), Some((4, 3)));
    run(&mut t, 25);
    let before = anger_at(&t, w, p);
    land(&mut t, 4.5);
    assert!((before + 33..=before + 35).contains(&anger_at(&t, w, p)));
    assert_eq!(at(&t, w).ai.mind.pos(Mem::DisturbanceLocation), Some([0, -60, 14]));
}

#[test]
fn it_blames_who_breaks_a_painting() {
    let mut t = quiet("warden-painting");
    let (p, _rx) = victim(&mut t, [0.5, -60.0, 14.5]);
    let w = rooted(&mut t, [0.5, -60.0, 0.5]);
    run(&mut t, 2);
    let painting = t.summon_nbt("painting", [4.0, -58.0, 4.0], &nbt("{facing:0b}")).unwrap();
    t.hurt_mob(painting, 1.0, DamageKind::PlayerAttack, Some(p));
    run(&mut t, 15);
    assert!(!t.mobs.list.contains_key(&painting));
    assert_eq!(anger_at(&t, w, p), 35);
}

#[test]
fn it_darkens_the_sight_of_those_around() {
    let mut t = quiet("warden-dark");
    let (near, _a) = victim(&mut t, [0.5, -60.0, 12.5]);
    let (far, _b) = victim(&mut t, [0.5, -60.0, 24.5]);
    let (friend, _c) = victim(&mut t, [2.5, -60.0, 12.5]);
    let w = warden(&mut t, [0.5, -60.0, 0.5]);
    let name = t.players[&friend].snap.name.clone();
    t.console_command("team add dark", false);
    t.console_command(&format!("team join dark {name}"), false);
    t.console_command("team join dark @e[type=warden]", false);
    run(&mut t, 125);
    let dark = |t: &Sim, p: i32| t.players[&p].effects.iter().find(|e| e.id == DARKNESS).map(|e| (e.amplifier, e.duration > 100));
    assert_eq!((dark(&t, near), dark(&t, far), dark(&t, friend)), (Some((0, true)), None, None));
    assert_eq!(of_type(&t, mob::types_gen::id::WARDEN), [w]);
}

#[test]
fn bumping_into_it_is_a_bad_idea_and_grudges_are_saved() {
    let mut t = quiet("warden-bump");
    let (p, _rx) = victim(&mut t, [0.5, -60.0, 14.5]);
    let w = rooted(&mut t, [0.5, -60.0, 0.5]);
    let cow = t.summon_nbt("cow", [0.9, -60.0, 0.5], &nbt("{NoAI:1b}")).unwrap();
    run(&mut t, 3);
    assert_eq!(anger_at(&t, w, cow), 35);
    t.game_event(GameEvent::BlockPlace, [0.5, -60.0, 9.5], GameCtx::by(p));
    run(&mut t, 12);
    assert!(anger_at(&t, w, p) > 30);
    let mut c = crate::nbt::Compound::new();
    let m = at(&t, w);
    m.b.save(m, &mut c);
    let saved = c.compound("anger").unwrap();
    let Some(crate::nbt::Tag::List(_, list)) = saved.get("suspects") else { panic!("{saved:?}") };
    assert_eq!(list.len(), 2);
    assert!(c.compound("listener").unwrap().compound("selector").is_some());
    // Read back, it looks for them, and finds them within two seconds.
    let copy = warden(&mut t, [-6.5, -60.0, 0.5]);
    let anger = Suspects::load(Some(saved));
    assert_eq!(anger.anger(None), 0);
    t.with_mob(copy, |m, _| {
        m.kind = mob::kinds::Kind::Warden(anger);
        m.no_ai = false;
    });
    run(&mut t, 41);
    assert!(anger_at(&t, copy, p) > 25 && anger_at(&t, copy, cow) > 25);
}
