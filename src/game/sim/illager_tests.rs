//! Illagers and patrols (mob/kinds/raider.rs, pillager.rs, vindicator.rs, ravager.rs,
//! sim/mobs/patrols.rs) on the flat test world (players stand at y = -60 on grass).

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::interact_tests::survival;
use super::redstone_tests::sim;
use super::*;
use crate::game::mob::kinds::{pillager, raider, ravager, vindicator};
use crate::game::mob::types_gen::{id as ty, meta};
use crate::game::mob::{crossbow, slot};
use crate::game::time::OVERWORLD;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const GROUND: f64 = -60.0;

fn events(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

/// The Java sounds among some events (mob sounds and the others).
fn sounds(ev: &[Arc<Event>]) -> Vec<&'static str> {
    ev.iter()
        .filter_map(|e| match &**e {
            Event::MobSound { java, .. } | Event::Sound { java, .. } => Some(*java),
            _ => None,
        })
        .collect()
}

fn summon(t: &mut Sim, name: &str, at: [f64; 3], extra: &str) -> i32 {
    t.summon_nbt(name, at, &nbt(&format!("{{PersistenceRequired:1b{extra}}}"))).unwrap()
}

/// A mob set up as `/summon` without data does (gear, patrol leaders), kept from despawning.
fn spawn(t: &mut Sim, name: &str, at: [f64; 3]) -> i32 {
    let id = t.summon(name, at).unwrap();
    t.mobs.list.get_mut(&id).unwrap().persistent = true;
    id
}

/// A creative player watching from `at`: mobs only tick near players, and they leave a
/// creative one alone.
fn watcher(t: &mut Sim, at: [f64; 3]) -> Rx {
    let (p, rx) = join(t, at);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    rx
}

/// A full-health player that cannot die, for mobs to shoot at.
fn heal(t: &mut Sim, p: i32) -> bool {
    let pl = t.players.get_mut(&p).unwrap();
    let hurt = pl.health < 20.0;
    pl.health = 20.0;
    pl.invulnerable = 0;
    hurt
}

#[test]
fn a_pillager_loads_its_crossbow_and_shoots_a_player() {
    let mut t = sim("pillager-shoots");
    calm(&mut t);
    // Hard: the crossbow spread is 14 - 4 x difficulty, so on Easy half the shots miss at
    // seven blocks and a run of misses would fail the test by chance.
    t.s.difficulty = 3;
    t.set_clock(OVERWORLD, 18000);
    let (p, mut rx) = join(&mut t, [0.5, GROUND, -6.5]);
    survival(&mut t, p);
    let g = spawn(&mut t, "pillager", [0.5, GROUND, 0.5]);
    assert!(crossbow::is_crossbow(&t.mobs.list[&g].equipment[slot::MAINHAND]), "pillagers come with a crossbow");
    events(&mut rx);
    let (mut charging, mut loaded, mut hit, mut heard, mut ends) = (false, false, None, Vec::new(), Vec::new());
    for tick in 0..300 {
        run(&mut t, 1);
        let m = &t.mobs.list[&g];
        charging |= m.data.bool(meta::PILLAGER_IS_CHARGING_CROSSBOW);
        loaded |= !crossbow::charged(&m.equipment[slot::MAINHAND]).is_empty();
        let evs = events(&mut rx);
        heard.extend(sounds(&evs));
        ends.extend(evs.iter().filter_map(|e| match &**e {
            Event::MobSound { java: "item.crossbow.loading_end", source, .. } => Some(*source),
            _ => None,
        }));
        if heal(&mut t, p) && hit.is_none() {
            hit = Some(tick);
        }
        if hit.is_some() && tick > 120 {
            break;
        }
    }
    assert!(charging, "it drew the string (charging flag)");
    assert!(loaded, "the crossbow held an arrow");
    assert!(heard.contains(&"item.crossbow.loading_start"), "loading sounds: {heard:?}");
    assert!(heard.contains(&"item.crossbow.shoot"), "it shot: {heard:?}");
    // The loaded crossbow is heard as a hostile mob's; the loading, as everybody's, as a player's.
    assert!(!ends.is_empty() && ends.iter().all(|s| *s == 5), "the slider of the last sound: {ends:?}");
    let first = hit.expect("an arrow hit the player");
    // A second and a quarter of loading and one to two seconds of waiting come first.
    assert!(first >= 25 + 20, "hit at tick {first}: too soon");
    assert_eq!(t.mobs.list[&g].target, Some(p));
}

#[test]
fn a_patrol_holds_its_ground_until_the_player_comes_close_then_all_attack() {
    let mut t = sim("patrol-hold");
    calm(&mut t);
    t.set_clock(OVERWORLD, 18000);
    let (p, _rx) = join(&mut t, [0.5, GROUND, -14.5]);
    survival(&mut t, p);
    // Three patrol members side by side.
    let ids: Vec<i32> = (0..3).map(|i| summon(&mut t, "pillager", [-2.5 + 2.0 * i as f64, GROUND, 0.5], ",Patrolling:1b")).collect();
    // Where each stood when it saw the player: until then it may stroll.
    let mut start = [[0.0; 3]; 3];
    for _ in 0..100 {
        for (id, s) in ids.iter().zip(&mut start) {
            let m = &t.mobs.list[id];
            if m.target.is_none() {
                *s = m.pos;
            }
        }
        run(&mut t, 1);
    }
    for (id, s) in ids.iter().zip(&start) {
        let m = &t.mobs.list[id];
        assert_eq!(m.target, Some(p), "each saw the player");
        assert!(!m.aggressive(), "nobody attacks at 14 blocks");
        let moved = ((m.pos[0] - s[0]).powi(2) + (m.pos[2] - s[2]).powi(2)).sqrt();
        assert!(moved < 1.0, "a pillager holding its ground walked {moved} blocks");
    }
    // Closer than ten blocks: the nearest goes for it and calls the others.
    t.players.get_mut(&p).unwrap().snap.pos.z = -7.5;
    run(&mut t, 20);
    for id in &ids {
        let m = &t.mobs.list[id];
        assert_eq!(m.target, Some(p));
        assert!(m.aggressive(), "{id} joined the attack");
    }
}

#[test]
fn a_patrol_leader_leads_and_a_lone_member_stops_patrolling() {
    let mut t = sim("patrol-walk");
    calm(&mut t);
    let _rx = watcher(&mut t, [0.5, GROUND, 30.5]);
    // On its first tick a summoned mob is not on the ground yet, so its first path fails and
    // the patrol waits out the 200-tick cooldown before it sets off (vanilla does the same).
    // Meanwhile the members stroll about and may end up more than 16 blocks from the leader,
    // who then leaves them behind with no stop. So they start standing (OnGround) and
    // falling a little: a mob that does not move on a tick is off the ground the next (its
    // move does not touch the floor), and the members first walk on their second tick. The
    // leader then sets off at once and the members follow. A path that fails later (the
    // leader mid-step) costs another 200 ticks, so give it time.
    let standing = ",OnGround:1b,Motion:[0.0d,-0.08d,0.0d],Patrolling:1b";
    let leader = summon(&mut t, "pillager", [0.5, GROUND, 0.5], &format!("{standing},PatrolLeader:1b,patrol_target:[I;200,-60,0]"));
    let a = summon(&mut t, "pillager", [0.5, GROUND, 3.5], standing);
    let b = summon(&mut t, "vindicator", [-2.5, GROUND, 0.5], standing);
    let mut lx = 0.0;
    for _ in 0..60 {
        run(&mut t, 20);
        lx = t.mobs.list[&leader].pos[0];
        if lx > 16.0 {
            break;
        }
    }
    assert!(lx > 16.0, "the patrol leader walked east towards its target: {lx}");
    for id in [a, b] {
        let m = &t.mobs.list[&id];
        let goal = raider::patrol_target(m).expect("the leader gave each member a stop");
        assert!(goal[0] > 0, "the stop is on the way east: {goal:?}");
        assert!((m.pos[0] - lx).abs() < 16.0, "{id} kept up with the leader: {} vs {lx}", m.pos[0]);
        assert!(raider::is_patrolling(m));
    }
    // A member with no one within 16 blocks gives up.
    let lone = summon(&mut t, "pillager", [0.5, GROUND, 40.5], ",Patrolling:1b,patrol_target:[I;0,-60,200]");
    run(&mut t, 40);
    let l = &t.mobs.list[&lone];
    assert!(!raider::is_patrolling(l), "a lone member stops patrolling (age {}, pos {:?})", l.age, l.pos);
}

#[test]
fn the_patrol_spawner_brings_a_leader_with_the_banner_and_its_patrol() {
    let mut t = sim("patrol-spawn");
    calm(&mut t);
    t.s.difficulty = 2;
    let _rx = watcher(&mut t, [0.5, GROUND, 0.5]);
    let mut rng = crate::game::mob::Rng::new();
    // The first five days have no patrols.
    t.set_clock(OVERWORLD, 6000);
    let env = t.mob_env();
    assert!(t.patrol_at([30, -60, 30], &env, &mut rng).is_empty(), "no patrols before day five");
    t.set_clock(OVERWORLD, 120_000 + 6000);
    let env = t.mob_env();
    let ids = t.patrol_at([30, -60, 30], &env, &mut rng);
    // Normal difficulty that early: local difficulty 1.5 and a bit, so 2 + 1.
    assert_eq!(ids.len(), 3, "a patrol of three");
    let lead = &t.mobs.list[&ids[0]];
    assert!(raider::is_leader(lead) && raider::is_patrolling(lead));
    assert!(raider::is_captain(lead), "the leader wears the ominous banner");
    assert_eq!(lead.drop_chances[slot::HEAD], 2.0, "and always drops it");
    let goal = raider::patrol_target(lead).expect("the leader picks where to go");
    assert!((goal[0] - 30).abs() <= 500 && (goal[2] - 30).abs() <= 500);
    for id in &ids[1..] {
        let m = &t.mobs.list[id];
        assert_eq!(m.ty, ty::PILLAGER);
        assert!(raider::is_patrolling(m) && !raider::is_leader(m));
        assert!(m.equipment[slot::HEAD].is_empty(), "only the leader carries the banner");
        assert!((m.pos[0] - 30.0).abs() <= 12.0 && (m.pos[2] - 30.0).abs() <= 12.0, "members come a few blocks apart: {:?}", m.pos);
    }
    // Patrol members do not despawn near players but do far away.
    assert!(!lead.b.remove_when_far_away(lead, 100.0 * 100.0));
    assert!(lead.b.remove_when_far_away(lead, 129.0 * 129.0));
}

#[test]
fn raider_state_is_saved_like_vanilla() {
    let mut t = sim("raider-save");
    calm(&mut t);
    let _rx = watcher(&mut t, [0.5, GROUND, 10.5]);
    let g = summon(&mut t, "pillager", [0.5, GROUND, 0.5], ",PatrolLeader:1b,Patrolling:1b,patrol_target:[I;5,-60,7],Wave:2,CanJoinRaid:1b");
    let m = &t.mobs.list[&g];
    assert!(m.can_pick_up_loot, "a loaded pillager picks loot up");
    let c = crate::game::mob::save::save(m);
    assert_eq!(c.get("patrol_target"), Some(&crate::nbt::Tag::IntArray(vec![5, -60, 7])));
    for (k, v) in [("PatrolLeader", 1), ("Patrolling", 1), ("Wave", 2), ("CanJoinRaid", 1)] {
        assert_eq!(c.int(k), Some(v), "{k}");
    }
    assert!(c.list("Inventory").is_some(), "the pillager's bag is saved");
    // A witch that spawns naturally never joins raids; one summoned does.
    let w = t.spawn_mob(ty::WITCH, [4.5, GROUND, 0.5], crate::game::mob::SpawnReason::Natural, None);
    assert!(!raider::can_join_raid(&t.mobs.list[&w]));
    let w = t.spawn_mob(ty::WITCH, [6.5, GROUND, 0.5], crate::game::mob::SpawnReason::Command, None);
    assert!(raider::can_join_raid(&t.mobs.list[&w]));
}

#[test]
fn vindicators_carry_axes_and_johnny_attacks_anything() {
    let mut t = sim("johnny");
    calm(&mut t);
    t.set_clock(OVERWORLD, 18000);
    let _rx = watcher(&mut t, [0.5, GROUND, -20.5]);
    let v = spawn(&mut t, "vindicator", [0.5, GROUND, 0.5]);
    assert_eq!(t.mobs.list[&v].equipment[slot::MAINHAND].info().name, "iron_axe");
    // Summoned with the name in its data it is not Johnny (the saved flag wins).
    let named = summon(&mut t, "vindicator", [20.5, GROUND, 20.5], ",CustomName:\"Johnny\"");
    assert!(!vindicator::is_johnny(&t.mobs.list[&named]));
    let cow = summon(&mut t, "cow", [4.5, GROUND, 0.5], ",NoAI:1b");
    run(&mut t, 40);
    assert_ne!(t.mobs.list[&v].target, Some(cow), "an ordinary vindicator leaves cows alone");
    // Named afterwards (a name tag), it is Johnny for good.
    let name = Arc::new(crate::nbt::Tag::String("Johnny".into()));
    t.mobs.list.get_mut(&v).unwrap().set_custom_name(Some(name));
    assert!(vindicator::is_johnny(&t.mobs.list[&v]));
    assert_eq!(crate::game::mob::save::save(&t.mobs.list[&v]).int("Johnny"), Some(1));
    let mut hit = false;
    for _ in 0..200 {
        run(&mut t, 1);
        hit |= t.mobs.list.get(&cow).is_none_or(|c| c.health < 10.0);
        if hit {
            break;
        }
    }
    assert!(hit, "Johnny went for the cow");
}

#[test]
fn illagers_leave_baby_villagers_alone() {
    let mut t = sim("illager-babies");
    calm(&mut t);
    t.set_clock(OVERWORLD, 18000);
    let _rx = watcher(&mut t, [0.5, GROUND, -20.5]);
    let g = spawn(&mut t, "pillager", [0.5, GROUND, 0.5]);
    let baby = summon(&mut t, "villager", [4.5, GROUND, 0.5], ",NoAI:1b,Age:-24000");
    run(&mut t, 60);
    assert_ne!(t.mobs.list[&g].target, Some(baby), "a baby villager is never a target");
    let adult = summon(&mut t, "villager", [-4.5, GROUND, 0.5], ",NoAI:1b");
    // (It looks around for one every tenth tick, by chance.)
    let found = (0..200).any(|_| {
        run(&mut t, 1);
        t.mobs.list[&g].target == Some(adult)
    });
    assert!(found, "a grown villager is");
}

/// `Ravager.updateControlFlags`: a mob that steers its mount moves for it, but a raider on
/// a ravager leaves it its own mind.
#[test]
fn a_ravager_goes_after_its_prey_under_a_raider() {
    let walked = |rider: &str| {
        let mut t = sim(&format!("ravager-rider-{rider}"));
        calm(&mut t);
        let (p, _rx) = join(&mut t, [0.5, GROUND, 12.5]);
        let rider = format!(",Passengers:[{{id:\"minecraft:{rider}\",NoAI:1b,PersistenceRequired:1b}}]");
        let r = summon(&mut t, "ravager", [0.5, GROUND, 0.5], &rider);
        for _ in 0..200 {
            heal(&mut t, p);
            run(&mut t, 1);
            if t.mobs.list[&r].pos[2] > 8.0 {
                return true;
            }
        }
        false
    };
    assert!(walked("vindicator"), "it stood still under a raider");
    assert!(!walked("zombie"), "it went its own way with a zombie at the reins");
}

/// Java's game throws its own player back when a ravager roars (entity event 69), Bedrock's
/// has to be told.
#[test]
fn a_roar_throws_players_back_on_both_editions() {
    for ed in [Edition::Java, Edition::Bedrock] {
        let mut t = sim(&format!("ravager-roar-{ed:?}"));
        calm(&mut t);
        t.set_clock(OVERWORLD, 18000);
        let (p, mut rx) = super::environment_tests::join(&mut t, [0.5, GROUND, 4.5]);
        t.players.get_mut(&p).unwrap().snap.edition = ed;
        summon(&mut t, "ravager", [0.5, GROUND, 0.5], ",NoAI:1b,StunTick:1");
        t.players.get_mut(&p).unwrap().melee.grounded = true;
        run(&mut t, 14);
        t.tell_of_players();
        assert!(t.players[&p].health < 20.0, "hurt");
        let sent = super::interact_tests::drain(&mut rx);
        let motions: Vec<f64> = sent.iter().filter_map(|e| if let Event::Velocity(v) = **e { Some(v[2]) } else { None }).collect();
        let far = if ed == Edition::Bedrock { 1.4 } else { 0.4 };
        assert!(motions.len() == 1 && (motions[0] - far).abs() < 0.01, "{ed:?}: {motions:?}");
    }
}

#[test]
fn a_stunned_ravager_roars_and_throws_everything_back() {
    let mut t = sim("ravager-roar");
    calm(&mut t);
    t.set_clock(OVERWORLD, 18000);
    let _rx = watcher(&mut t, [0.5, GROUND, -20.5]);
    let r = summon(&mut t, "ravager", [0.5, GROUND, 0.5], ",NoAI:1b,StunTick:2");
    let cow = summon(&mut t, "cow", [3.5, GROUND, 0.5], ",NoAI:1b");
    let pill = summon(&mut t, "pillager", [-3.5, GROUND, 0.5], ",NoAI:1b");
    run(&mut t, 2);
    // The stun ran out: the roar comes half a second later.
    assert_eq!(ravager::state(&t.mobs.list[&r]).roar, 20);
    assert!(t.mobs.list[&r].b.immobile(&t.mobs.list[&r]), "still while roaring");
    let mut thrown = (false, false);
    for _ in 0..12 {
        run(&mut t, 1);
        thrown.0 |= t.mobs.list[&cow].vel[0] > 0.3;
        thrown.1 |= t.mobs.list[&pill].vel[0] < -0.3;
    }
    assert_eq!(t.mobs.list[&cow].health, 4.0, "the roar hurts for 6");
    assert_eq!(t.mobs.list[&pill].health, 24.0, "but spares illagers");
    assert!(thrown.0 && thrown.1, "both were thrown back: {thrown:?}");
    let s = ravager::state(&t.mobs.list[&r]);
    assert_eq!((s.stun, s.attack), (0, 0));
    // Its own data comes back from a save.
    let c = crate::game::mob::save::save(&t.mobs.list[&r]);
    assert!(c.int("RoarTick").is_some() && c.int("StunTick") == Some(0));
    let _ = pillager::inventory(&t.mobs.list[&pill]);
}
