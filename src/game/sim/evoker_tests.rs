//! Evokers, vexes, evoker fangs and illusioners (mob/kinds/spellcaster.rs, evoker.rs, vex.rs,
//! illusioner.rs, mob/fangs.rs) on the flat test world (players stand at y = -60 on grass).

use super::brain_tests::{calm, nbt, run};
use super::environment_tests::join;
use super::interact_tests::survival;
use super::redstone_tests::sim;
use super::*;
use crate::game::mob::kinds::{animal, raider, spellcaster, vex};
use crate::game::mob::types_gen::{id as ty, meta};
use crate::game::mob::{fangs, slot};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const GROUND: f64 = -60.0;

fn events(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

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

/// A mob set up as `/summon` without data does, kept from despawning.
fn spawn(t: &mut Sim, name: &str, at: [f64; 3]) -> i32 {
    let id = t.summon(name, at).unwrap();
    t.mobs.list.get_mut(&id).unwrap().persistent = true;
    id
}

/// A creative player watching from `at`: mobs only tick near players, and they leave a
/// creative one alone.
fn watcher(t: &mut Sim, at: [f64; 3]) -> Rx {
    let (p, rx) = join(t, at);
    let p = t.players.get_mut(&p).unwrap();
    p.gamemode = 1;
    p.all_ears = true;
    rx
}

fn of_type(t: &Sim, ty: u16) -> Vec<i32> {
    let mut v: Vec<i32> = t.mobs.list.values().filter(|m| m.ty == ty && !m.removed).map(|m| m.id).collect();
    v.sort_unstable();
    v
}

/// An evoker sees twelve blocks far: one that has seen nobody yet is kept from strolling off.
fn stay(t: &mut Sim, e: i32) {
    let m = t.mobs.list.get_mut(&e).unwrap();
    if m.target.is_none() {
        (m.pos[0], m.pos[2]) = (0.5, 0.5);
    }
}

#[test]
fn an_evoker_summons_three_vexes_then_calls_up_fangs() {
    let mut t = sim("evoker-spells");
    calm(&mut t);
    let (p, mut rx) = join(&mut t, [0.5, GROUND, 8.5]);
    survival(&mut t, p);
    let e = spawn(&mut t, "evoker", [0.5, GROUND, 0.5]);
    events(&mut rx);
    let (mut vexes, mut most_fangs, mut heard, mut casting) = (Vec::new(), 0, Vec::new(), false);
    let mut home = [0; 3];
    for _ in 0..2000 {
        run(&mut t, 1);
        stay(&mut t, e);
        let pl = t.players.get_mut(&p).unwrap();
        pl.health = 20.0;
        heard.extend(sounds(&events(&mut rx)));
        casting |= t.mobs.list[&e].data.byte(meta::SPELLCASTER_ILLAGER_SPELL_CASTING) != 0;
        if vexes.is_empty() {
            vexes = of_type(&t, ty::VEX);
            home = t.mobs.list[&e].block_pos();
        }
        most_fangs = most_fangs.max(of_type(&t, ty::EVOKER_FANGS).len());
        if !vexes.is_empty() && most_fangs > 0 {
            break;
        }
    }
    assert!(casting, "the evoker shows its spell while casting");
    assert_eq!(vexes.len(), 3, "the first spell with a target and no vexes about is the vex summoning");
    let ev = &t.mobs.list[&e];
    for v in &vexes {
        let m = &t.mobs.list[v];
        assert_eq!(vex::owner_uuid(m), Some(ev.uuid), "an evoker's vexes are its own");
        assert!(!m.tame(), "and not tamed");
        let b = vex::bound(m).expect("bound to where it was called");
        assert!((b[0] - home[0]).abs() <= 3 && (b[2] - home[2]).abs() <= 3 && b[1] >= home[1], "bound near the evoker: {b:?} {home:?}");
        let life = vex::life(m).expect("a summoned vex has a limited life");
        assert!((1..=2380).contains(&life), "30 to 120 seconds: {life}");
        assert_eq!(m.equipment[slot::MAINHAND].info().name, "iron_sword");
        assert_eq!(m.drop_chances[slot::MAINHAND], 0.0, "the sword never drops");
        assert!(raider::illager_allies(ev, &super::mobs::mob_ent(m)), "an evoker counts its own vexes as allies");
    }
    assert!(most_fangs > 0, "then fangs");
    assert!(heard.contains(&"entity.evoker.prepare_summon") && heard.contains(&"entity.evoker.prepare_attack"), "{heard:?}");
    assert!(heard.contains(&"entity.evoker.cast_spell"), "{heard:?}");
}

#[test]
fn fangs_bite_after_their_warm_up_and_then_go() {
    let mut t = sim("fangs-bite");
    calm(&mut t);
    let (p, _rx) = join(&mut t, [0.5, GROUND, 0.5]);
    survival(&mut t, p);
    let f = summon(&mut t, "evoker_fangs", [0.5, GROUND, 0.5], ",Warmup:0");
    run(&mut t, 7);
    assert_eq!(t.players[&p].health, 20.0, "they snap eight ticks after the warm-up");
    run(&mut t, 1);
    assert_eq!(t.players[&p].health, 14.0, "6 magic damage with no evoker behind them");
    run(&mut t, 14);
    assert!(t.mobs.list.contains_key(&f), "still there 22 ticks after the warm-up");
    run(&mut t, 1);
    assert!(!t.mobs.list.contains_key(&f), "gone after 23");
}

#[test]
fn fangs_spare_their_evoker_and_its_allies() {
    let mut t = sim("fangs-allies");
    calm(&mut t);
    let _rx = watcher(&mut t, [0.5, GROUND, -8.5]);
    let e = summon(&mut t, "evoker", [0.5, GROUND, 0.5], ",NoAI:1b");
    let v = summon(&mut t, "vindicator", [4.5, GROUND, 0.5], ",NoAI:1b");
    let c = summon(&mut t, "cow", [8.5, GROUND, 0.5], ",NoAI:1b");
    let owner = t.mobs.list[&e].uuid;
    for x in [0.5, 4.5, 8.5] {
        let m = fangs::new([x, GROUND, 0.5], 0.0, 0, owner);
        t.add_mob(m);
    }
    run(&mut t, 10);
    let health = |t: &Sim, id: i32| t.mobs.list[&id].health;
    assert_eq!(health(&t, e), 24.0, "not the evoker");
    assert_eq!(health(&t, v), 24.0, "nor an illager on no team");
    assert!(health(&t, c) < 10.0, "a cow is bitten: {}", health(&t, c));
}

#[test]
fn an_evoker_turns_a_blue_sheep_red_when_mobs_may_grief() {
    for griefing in [true, false] {
        let mut t = sim("evoker-wololo");
        calm(&mut t);
        t.rules.set("mob_griefing", griefing as i32);
        let mut rx = watcher(&mut t, [0.5, GROUND, -8.5]);
        let s = summon(&mut t, "sheep", [4.5, GROUND, 0.5], ",NoAI:1b,Color:11b");
        spawn(&mut t, "evoker", [0.5, GROUND, 0.5]);
        events(&mut rx);
        let mut heard = Vec::new();
        for _ in 0..200 {
            run(&mut t, 1);
            heard.extend(sounds(&events(&mut rx)));
            if animal::sheep_color(&t.mobs.list[&s]) != 11 {
                break;
            }
        }
        let color = animal::sheep_color(&t.mobs.list[&s]);
        if griefing {
            assert_eq!(color, 14, "wololo: red");
            assert!(heard.contains(&"entity.evoker.prepare_wololo") && heard.contains(&"entity.evoker.cast_spell"), "{heard:?}");
        } else {
            assert_eq!(color, 11, "with mob_griefing off it stays blue");
        }
    }
}

#[test]
fn a_vex_wastes_away_once_its_time_is_up() {
    let mut t = sim("vex-life");
    calm(&mut t);
    let _rx = watcher(&mut t, [0.5, GROUND, -8.5]);
    let v = summon(&mut t, "vex", [0.5, GROUND + 3.0, 0.5], ",NoAI:1b,life_ticks:2");
    run(&mut t, 1);
    assert_eq!(t.mobs.list[&v].health, 14.0);
    run(&mut t, 1);
    assert_eq!(t.mobs.list[&v].health, 13.0, "starving: 1 damage");
    assert_eq!(vex::life(&t.mobs.list[&v]), Some(20), "then once a second");
    run(&mut t, 20);
    assert_eq!(t.mobs.list[&v].health, 12.0);
    assert!(t.mobs.list[&v].no_gravity, "vexes float");
}

#[test]
fn a_vex_flies_through_blocks_without_choking() {
    let mut t = sim("vex-walls");
    calm(&mut t);
    let _rx = watcher(&mut t, [0.5, GROUND, -8.5]);
    let stone = crate::world::worldgen::feature::level::default_state("stone");
    for y in -60..-55 {
        t.set_block(0, y, 0, stone, false);
    }
    let v = summon(&mut t, "vex", [0.5, GROUND + 2.0, 0.5], ",NoAI:1b");
    run(&mut t, 40);
    assert_eq!(t.mobs.list[&v].health, 14.0, "no suffocation inside stone");
    let z = summon(&mut t, "zombie", [0.5, GROUND + 2.0, 0.5], ",NoAI:1b");
    run(&mut t, 40);
    assert!(t.mobs.list[&z].health < 20.0, "a zombie in the same spot chokes");
}

#[test]
fn a_vex_goes_for_its_evokers_target_and_charges_it() {
    let mut t = sim("vex-copy");
    calm(&mut t);
    let mut rx = watcher(&mut t, [0.5, GROUND, -12.5]);
    // The vex darts about within 7 blocks of its spot when it does not charge. These two stand still
    // here and have to be out of that: a vex that wants to get to where one stands, or behind it,
    // is pushed back for ever.
    let e = summon(&mut t, "evoker", [0.5, GROUND, 9.5], ",NoAI:1b");
    // A tall target: a vex aims at the eyes and, coming from above a short mob, can stop
    // just over its head without touching it (vanilla does the same).
    let g = summon(&mut t, "iron_golem", [6.5, GROUND, 0.5], ",NoAI:1b");
    t.mobs.list.get_mut(&e).unwrap().target = Some(g);
    let v = summon(&mut t, "vex", [0.5, GROUND + 2.0, 0.5], "");
    let ev = t.mobs.list.remove(&e).unwrap();
    vex::set_summoned(t.mobs.list.get_mut(&v).unwrap(), &ev, [-3, -59, 0], 2400);
    t.mobs.list.insert(e, ev);
    events(&mut rx);
    let (mut targeted, mut charged, mut hit, mut heard) = (false, false, false, Vec::new());
    for _ in 0..1200 {
        run(&mut t, 1);
        heard.extend(sounds(&events(&mut rx)));
        let m = &t.mobs.list[&v];
        targeted |= m.target == Some(g);
        // (One right beside its target charges and hits within a tick, and all that is left of that
        // is the sound.)
        charged |= vex::charging(m) || heard.contains(&"entity.vex.charge");
        hit |= t.mobs.list[&g].health < 100.0;
        if hit && charged {
            break;
        }
    }
    let m = &t.mobs.list[&v];
    let state = (m.pos, m.vel, m.target, m.ai.mover.has_wanted(), m.ai.mover.wanted, m.ai.goals.running_names());
    assert!(targeted, "the vex copies its evoker's target: {state:?}");
    assert!(charged, "and charges: {state:?}");
    assert!(heard.contains(&"entity.vex.charge"), "{heard:?}");
    assert!(hit, "the golem is hit: {state:?}");
}

#[test]
fn an_evokers_vexes_join_its_team() {
    let mut t = sim("vex-team");
    calm(&mut t);
    t.console_command("team add red", false);
    let (p, _rx) = join(&mut t, [0.5, GROUND, 8.5]);
    survival(&mut t, p);
    let e = spawn(&mut t, "evoker", [0.5, GROUND, 0.5]);
    let u = t.mobs.list[&e].uuid.to_string();
    t.console_command(&format!("team join red {u}"), false);
    for _ in 0..2000 {
        run(&mut t, 1);
        stay(&mut t, e);
        t.players.get_mut(&p).unwrap().health = 20.0;
        if !of_type(&t, ty::VEX).is_empty() {
            break;
        }
    }
    let vexes = of_type(&t, ty::VEX);
    assert_eq!(vexes.len(), 3);
    for v in vexes {
        assert_eq!(t.mobs.list[&v].team.as_deref(), Some("red"));
    }
}

#[test]
fn spellcasters_save_their_countdown_and_vexes_their_ties() {
    let mut t = sim("vex-save");
    calm(&mut t);
    let _rx = watcher(&mut t, [0.5, GROUND, -8.5]);
    let e = summon(&mut t, "evoker", [0.5, GROUND, 0.5], ",NoAI:1b,SpellTicks:30");
    assert!(spellcaster::is_casting(&t.mobs.list[&e]));
    let v = summon(&mut t, "vex", [0.5, GROUND + 2.0, 4.5], ",NoAI:1b,life_ticks:300,bound_pos:[I;1,2,3],owner:[I;0,0,0,7]");
    let m = &t.mobs.list[&v];
    assert_eq!((vex::bound(m), vex::life(m), vex::owner_uuid(m)), (Some([1, 2, 3]), Some(300), Some(uuid::Uuid::from_u128(7))));
    let mut c = crate::nbt::Compound::new();
    m.b.save(m, &mut c);
    assert_eq!(c.int("life_ticks"), Some(300));
    assert!(c.get("bound_pos").is_some() && c.get("owner").is_some());
}

#[test]
fn an_illusioner_turns_invisible_and_shoots_with_its_bow() {
    let mut t = sim("illusioner-mirror");
    calm(&mut t);
    t.set_clock(crate::game::time::OVERWORLD, 18000);
    let (p, mut rx) = join(&mut t, [0.5, GROUND, 10.5]);
    survival(&mut t, p);
    let i = spawn(&mut t, "illusioner", [0.5, GROUND, 0.5]);
    assert_eq!(t.mobs.list[&i].equipment[slot::MAINHAND].info().name, "bow");
    events(&mut rx);
    let (mut invisible, mut arrows, mut heard) = (false, false, Vec::new());
    for _ in 0..400 {
        run(&mut t, 1);
        t.players.get_mut(&p).unwrap().health = 20.0;
        heard.extend(sounds(&events(&mut rx)));
        invisible |= t.mobs.list[&i].has_effect(crate::game::effect::INVISIBILITY);
        arrows |= t.mobs.list.values().any(|m| m.ty == ty::ARROW);
        if invisible && arrows {
            break;
        }
    }
    assert!(invisible, "the mirror spell: a minute of invisibility");
    assert!(arrows, "it shoots arrows");
    assert!(heard.contains(&"entity.illusioner.prepare_mirror") && heard.contains(&"entity.illusioner.cast_spell"), "{heard:?}");
}

#[test]
fn an_illusioner_blinds_a_new_target_only_on_hard_days() {
    for (difficulty, blinds) in [(3, true), (2, false)] {
        let mut t = sim("illusioner-blind");
        calm(&mut t);
        t.s.difficulty = difficulty;
        let (p, _rx) = join(&mut t, [0.5, GROUND, 10.5]);
        survival(&mut t, p);
        spawn(&mut t, "illusioner", [0.5, GROUND, 0.5]);
        let mut blind = false;
        // (Now and then its mirror spell comes first, and then a while of nothing.)
        for _ in 0..if blinds { 2000 } else { 300 } {
            run(&mut t, 1);
            t.players.get_mut(&p).unwrap().health = 20.0;
            blind |= t.players[&p].effects.iter().any(|e| e.id == crate::game::effect::BLINDNESS);
            if blind {
                break;
            }
        }
        assert_eq!(blind, blinds, "difficulty {difficulty}: blinded {blind}");
    }
}
