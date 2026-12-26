//! Piglin brutes (mob/kinds/piglin_brute.rs, piglin_base.rs) on the flat test world
//! (players stand at y = -60 on grass). The test world is the Overworld, where a piglin
//! turns into a zombified piglin after 15 seconds: the brutes of most tests are immune.

use super::brain_tests::{blows, calm, flat_dist, nbt, of_type, run};
use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::brain::{Activity, Mem, Tracker};
use crate::game::mob::slot;
use crate::game::mob::types_gen::{id as ty, meta};

/// A brute as the game spawns it (golden axe, a home), made immune to zombification.
fn brute(t: &mut Sim, pos: [f64; 3]) -> i32 {
    let id = t.summon("piglin_brute", pos).unwrap();
    let m = t.mobs.list.get_mut(&id).unwrap();
    m.data.set_bool(meta::ABSTRACT_PIGLIN_IMMUNE_TO_ZOMBIFICATION, true);
    m.persistent = true;
    id
}

pub(super) fn item(name: &str) -> u16 {
    crate::data::items::item_id(name).unwrap()
}

/// A creative player: keeps the area ticking without being prey.
pub(super) fn watcher(t: &mut Sim, pos: [f64; 3]) -> i32 {
    let (p, _rx) = join(t, pos);
    t.players.get_mut(&p).unwrap().gamemode = 1;
    p
}

fn open(t: &Sim, p: [i32; 3]) -> bool {
    registry().prop(t.bs(p), "open") == Some("true")
}

#[test]
fn brutes_attack_every_player_they_see() {
    let mut t = sim("brute-attack");
    calm(&mut t);
    t.s.difficulty = 2; // on easy a blow does less
    let (p, mut rx) = join(&mut t, [1.5, -60.0, 0.5]);
    let b = brute(&mut t, [0.5, -60.0, 0.5]);
    let m = &t.mobs.list[&b];
    assert_eq!(m.max_health(), 50.0);
    assert_eq!(m.equipment[slot::MAINHAND].id, item("golden_axe"), "it spawns with a golden axe");
    assert_eq!(m.ai.mind.global(Mem::Home), Some(("minecraft:overworld", [0, -60, 0])), "where it spawned is its home");
    assert!(m.can_pick_up_loot && m.ai.nav.can_open_doors);
    let hits = blows(&mut t, b, p, &mut rx, 4);
    assert_eq!(hits.len(), 4, "it kept hitting: {hits:?}");
    let m = &t.mobs.list[&b];
    assert_eq!(m.target, Some(p), "the player is its attack target");
    assert!(m.ai.mind.is_active(Activity::Fight) && m.aggressive(), "it fights and shows it");
    // Seven of its own and six for the axe.
    assert!(hits.iter().all(|h| h.1 == 13.0), "{hits:?}");
    let gaps: Vec<u32> = hits.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(gaps.iter().all(|&g| g >= 20), "a second between blows: {gaps:?}");
    // A creative player is left alone.
    t.players.get_mut(&p).unwrap().gamemode = 1;
    run(&mut t, 45);
    let m = &t.mobs.list[&b];
    assert!(m.target.is_none() && m.ai.mind.is_active(Activity::Idle) && !m.aggressive(), "back to idling");
}

#[test]
fn brutes_fight_wither_skeletons_and_whoever_hurt_them() {
    let mut t = sim("brute-nemesis");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 10.5]);
    let b = brute(&mut t, [0.5, -60.0, 0.5]);
    let skeleton = t.summon_nbt("wither_skeleton", [6.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    let golem = t.summon_nbt("iron_golem", [-2.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    // The brute stays put until it has picked its target (each sensor looks once a second).
    for _ in 0..60 {
        run(&mut t, 1);
        t.mobs.list.get_mut(&b).unwrap().pos = [0.5, -60.0, 0.5];
        if t.mobs.list[&b].target.is_some() {
            break;
        }
    }
    let m = &t.mobs.list[&b];
    assert_eq!(m.ai.mind.entity(Mem::NearestVisibleNemesis), Some(skeleton));
    assert_eq!(m.target, Some(skeleton), "a wither skeleton is its nemesis; a golem is nothing to it");
    // What hurts it comes first, for thirty seconds.
    t.hurt_mob(b, 1.0, DamageKind::MobAttack, Some(golem));
    let m = &t.mobs.list[&b];
    assert_eq!(m.ai.mind.uuid(Mem::AngryAt), Some(t.mobs.list[&golem].uuid), "angry at the golem");
    assert!((590..=600).contains(&m.ai.mind.ttl(Mem::AngryAt)), "for thirty seconds: {}", m.ai.mind.ttl(Mem::AngryAt));
    run(&mut t, 3);
    assert_eq!(t.mobs.list[&b].target, Some(golem), "the one it is angry at is the nearest valid target");
    // The golem dies: the anger is over and the skeleton is next.
    t.mobs.list.get_mut(&golem).unwrap().health = 1.0;
    for _ in 0..200 {
        run(&mut t, 1);
        if t.mobs.list[&b].target == Some(skeleton) {
            break;
        }
    }
    let m = &t.mobs.list[&b];
    assert!(!m.ai.mind.has(Mem::AngryAt), "the dead are forgotten");
    assert_eq!(m.target, Some(skeleton), "back to the skeleton");
}

#[test]
fn a_hurt_brute_makes_the_piglins_near_it_angry_seen_or_not() {
    let mut t = sim("brute-anger");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 12.5]);
    // A wall hides the second brute from the first and from the golem (a short one: a
    // brute's path search gives up on long detours).
    for x in -2..=2 {
        for y in -60..=-58 {
            t.set_block(x, y, 3, st("stone", &[]), true);
        }
    }
    let a = brute(&mut t, [0.5, -60.0, 0.5]);
    let b = brute(&mut t, [0.5, -60.0, 5.5]);
    let golem = t.summon_nbt("iron_golem", [0.5, -60.0, -2.5], &nbt("{PersistenceRequired:1b,NoAI:1b}")).unwrap();
    for _ in 0..45 {
        run(&mut t, 1);
        t.mobs.list.get_mut(&a).unwrap().pos = [0.5, -60.0, 0.5];
        t.mobs.list.get_mut(&b).unwrap().pos = [0.5, -60.0, 5.5];
    }
    assert_eq!(t.mobs.list[&a].ai.mind.entities(Mem::NearbyAdultPiglins), &[b], "it knows of the other, wall or not");
    assert!(t.mobs.list[&a].target.is_none() && t.mobs.list[&b].target.is_none());
    let golem_uuid = t.mobs.list[&golem].uuid;
    t.hurt_mob(a, 1.0, DamageKind::MobAttack, Some(golem));
    assert_eq!(t.mobs.list[&a].ai.mind.uuid(Mem::AngryAt), Some(golem_uuid));
    assert_eq!(t.mobs.list[&b].ai.mind.uuid(Mem::AngryAt), Some(golem_uuid), "the brute behind the wall was told");
    run(&mut t, 3);
    for id in [a, b] {
        let m = &t.mobs.list[&id];
        assert!(m.target == Some(golem) && m.ai.mind.is_active(Activity::Fight) && m.aggressive(), "both fight what neither need see");
    }
    // The one behind the wall walks around it to the golem.
    let at = t.mobs.list[&golem].pos;
    let mut reached = false;
    for _ in 0..600 {
        run(&mut t, 1);
        t.mobs.list.get_mut(&golem).unwrap().health = 100.0;
        if flat_dist(&t, b, at) < 3.0 {
            reached = true;
            break;
        }
    }
    assert!(reached, "the second brute came around the wall: {:?}", t.mobs.list[&b].pos);
    // Piglins do not turn on each other.
    let mut t = sim("brute-anger-kin");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 12.5]);
    let a = brute(&mut t, [0.5, -60.0, 0.5]);
    let b = brute(&mut t, [2.5, -60.0, 0.5]);
    run(&mut t, 45);
    t.hurt_mob(a, 1.0, DamageKind::MobAttack, Some(b));
    run(&mut t, 3);
    assert!(!t.mobs.list[&a].ai.mind.has(Mem::AngryAt) && t.mobs.list[&a].target.is_none(), "no revenge on a piglin");
}

#[test]
fn brutes_forgive_dead_players_only_by_rule() {
    for forgive in [true, false] {
        let mut t = sim(if forgive { "brute-forgive" } else { "brute-grudge" });
        calm(&mut t);
        t.rules.set("forgive_dead_players", forgive as i32);
        let (p, _rx) = join(&mut t, [4.5, -60.0, 0.5]);
        let b = brute(&mut t, [0.5, -60.0, 0.5]);
        run(&mut t, 2);
        t.hurt_mob(b, 1.0, DamageKind::PlayerAttack, Some(p));
        assert!(t.mobs.list[&b].ai.mind.has(Mem::AngryAt), "angry at the player that hit it");
        t.players.get_mut(&p).unwrap().dead = true;
        run(&mut t, 3);
        assert_eq!(t.mobs.list[&b].ai.mind.has(Mem::AngryAt), !forgive, "forgive_dead_players = {forgive}");
    }
}

/// A brute goes through a door to a player. Whether it shut the door behind it.
fn through_a_door(time: i32) -> bool {
    let mut t = sim(&format!("brute-door-{time}"));
    calm(&mut t);
    // A long wall with one wooden door between the brute and the player.
    for z in -9..=9 {
        for y in -60..=-58 {
            t.set_block(3, y, z, st("stone", &[]), true);
        }
    }
    let door = [3, -60, 0];
    t.set_block(3, -60, 0, st("oak_door", &[("half", "lower"), ("facing", "east")]), true);
    t.set_block(3, -59, 0, st("oak_door", &[("half", "upper"), ("facing", "east")]), true);
    assert!(!open(&t, door));
    let (p, _rx) = join(&mut t, [7.5, -60.0, 0.5]);
    let b = brute(&mut t, [-1.5, -60.0, 0.5]);
    run(&mut t, 2);
    t.hurt_mob(b, 1.0, DamageKind::PlayerAttack, Some(p));
    let (mut opened, mut shut_again, mut hit) = (None, None, None);
    for tick in 0..1500 {
        run(&mut t, 1);
        let pl = t.players.get_mut(&p).unwrap();
        if pl.health < 20.0 && hit.is_none() {
            hit = Some(tick);
        }
        pl.health = 20.0;
        pl.invulnerable = 0;
        // Its anger lasts thirty seconds: keep it up.
        if tick % 200 == 199 {
            t.hurt_mob(b, 0.0, DamageKind::PlayerAttack, Some(p));
        }
        let is_open = open(&t, door);
        if is_open && opened.is_none() {
            opened = Some(tick);
            assert!(open(&t, [3, -59, 0]), "both halves swing");
            assert!(t.mobs.list[&b].pos[0] < 3.0, "it opened the door from its side: {:?}", t.mobs.list[&b].pos);
        }
        if !is_open && opened.is_some() && shut_again.is_none() {
            shut_again = Some(tick);
            assert!(!open(&t, [3, -59, 0]), "both halves shut");
            assert!(t.mobs.list[&b].pos[0] > 4.0, "it shut the door behind it: {:?}", t.mobs.list[&b].pos);
        }
        if hit.is_some() && shut_again.is_some() {
            break;
        }
    }
    assert!(opened.is_some(), "the brute opened the door: {:?}", t.mobs.list[&b].pos);
    assert!(hit.is_some(), "and reached the player");
    shut_again.is_some()
}

#[test]
fn brutes_open_doors_and_shut_them_behind() {
    // It looks at doors again only a second after its last look (`interact_with_door`), and is
    // sometimes with the player before that: then the door stays open, as in vanilla.
    assert!((0..5).any(through_a_door), "it shut the door behind it once in five times");
    // An iron door is not for mobs: the brute walks around the wall instead.
    let mut t = sim("brute-iron-door");
    calm(&mut t);
    let door = [3, -60, 0];
    for z in -2..=2 {
        for y in -60..=-58 {
            t.set_block(3, y, z, st("stone", &[]), true);
        }
    }
    t.set_block(3, -60, 0, st("iron_door", &[("half", "lower"), ("facing", "east")]), true);
    t.set_block(3, -59, 0, st("iron_door", &[("half", "upper"), ("facing", "east")]), true);
    let (p, _rx) = join(&mut t, [7.5, -60.0, 0.5]);
    let b = brute(&mut t, [-1.5, -60.0, 0.5]);
    run(&mut t, 2);
    t.hurt_mob(b, 1.0, DamageKind::PlayerAttack, Some(p));
    let mut hit = false;
    for _ in 0..900 {
        run(&mut t, 1);
        let pl = t.players.get_mut(&p).unwrap();
        hit |= pl.health < 20.0;
        pl.health = 20.0;
        pl.invulnerable = 0;
        assert!(!open(&t, door), "an iron door stays shut");
        if hit {
            break;
        }
    }
    assert!(hit, "it came around the wall: {:?}", t.mobs.list[&b].pos);
}

#[test]
fn idle_brutes_go_home_and_walk_up_to_other_piglins() {
    let mut t = sim("brute-idle");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 0.5]);
    let a = brute(&mut t, [2.5, -60.0, 2.5]);
    let b = brute(&mut t, [5.5, -60.0, 2.5]);
    let home = [2, -60, 2];
    let (mut went_home, mut met, mut looked, mut walked) = (false, false, false, 0.0);
    let mut last = t.mobs.list[&a].pos;
    for _ in 0..6000 {
        run(&mut t, 1);
        let m = &t.mobs.list[&a];
        walked += ((m.pos[0] - last[0]).powi(2) + (m.pos[2] - last[2]).powi(2)).sqrt();
        last = m.pos;
        if let Some(w) = m.ai.mind.walk_target() {
            went_home |= matches!(w.target, Tracker::Block { pos, .. } if pos == home) && w.close_enough == 2;
        }
        met |= m.ai.mind.entity(Mem::InteractionTarget) == Some(b);
        looked |= m.ai.mind.look_target().is_some();
        assert!(m.target.is_none() && !m.aggressive(), "nothing to fight");
        if went_home && met && looked && walked > 8.0 {
            break;
        }
    }
    assert!(went_home, "it set out for home");
    assert!(met, "it walked up to the other brute");
    assert!(looked && walked > 8.0, "it looked around and strolled ({walked:.1} blocks)");
    // Its home is saved the way vanilla saves it.
    let c = crate::game::mob::save::save(&t.mobs.list[&a]);
    let brain = c.compound("Brain").and_then(|b| b.compound("memories")).and_then(|m| m.compound("minecraft:home")).and_then(|h| h.compound("value")).cloned();
    let brain = brain.expect("a saved home");
    assert_eq!(brain.str("dimension"), Some("minecraft:overworld"));
    assert_eq!(brain.get("pos"), Some(&crate::nbt::Tag::IntArray(vec![2, -60, 2])));
    // And comes back with it.
    let mut copy = c.clone();
    copy.remove("UUID");
    let back = t.summon_nbt("piglin_brute", [8.5, -60.0, 8.5], &copy).unwrap();
    assert_eq!(t.mobs.list[&back].ai.mind.global(Mem::Home), Some(("minecraft:overworld", home)));
}

#[test]
fn brutes_turn_into_zombified_piglins_outside_the_nether() {
    let mut t = sim("brute-zombify");
    calm(&mut t);
    watcher(&mut t, [0.5, -60.0, 6.5]);
    let b = t.summon("piglin_brute", [0.5, -60.0, 0.5]).unwrap();
    t.mobs.list.get_mut(&b).unwrap().persistent = true;
    let immune = brute(&mut t, [-3.5, -60.0, 0.5]);
    run(&mut t, 1);
    assert!(t.mobs.list[&b].data.snapshot().shaking, "Bedrock is told it shakes");
    assert!(!t.mobs.list[&immune].data.snapshot().shaking);
    let c = crate::game::mob::save::save(&t.mobs.list[&b]);
    assert_eq!((c.int("TimeInOverworld"), c.int("IsImmuneToZombification")), (Some(1), Some(0)));
    assert_eq!(crate::game::mob::save::save(&t.mobs.list[&immune]).int("IsImmuneToZombification"), Some(1));
    run(&mut t, 299);
    assert_eq!(of_type(&t, ty::PIGLIN_BRUTE).len(), 2, "fifteen seconds as brutes");
    run(&mut t, 2);
    assert_eq!(of_type(&t, ty::PIGLIN_BRUTE), vec![immune], "only the immune one is left");
    let zombified = of_type(&t, ty::ZOMBIFIED_PIGLIN);
    assert_eq!(zombified.len(), 1);
    let z = &t.mobs.list[&zombified[0]];
    assert_eq!(z.equipment[slot::MAINHAND].id, item("golden_axe"), "it keeps its axe");
    assert!(z.has_effect(crate::game::effect::NAUSEA), "and is dizzy");
    assert!(z.persistent);
}

/// What structures come with is as new as what spawns: a bastion's brutes have their axes.
/// Where its maker did not ask for it (an igloo's
/// zombie villager) it stays as its template says.
#[test]
fn structures_make_whole_mobs() {
    use crate::world::worldgen::structure::{FINALIZE, scattered::structure_mob};
    let mut t = sim("structure_mobs");
    let at = |x| crate::world::worldgen::feature::level::P::new(x, -60, 0);
    let brute = t.add_generated(&structure_mob("minecraft:piglin_brute", at(0)), &mut Default::default()).unwrap();
    let m = &t.mobs.list[&brute];
    assert_eq!(m.equipment[slot::MAINHAND].id, item("golden_axe"));
    assert!(m.persistent && m.first_reason() == crate::game::mob::SpawnReason::Structure);
    assert!(m.attrs.modifiers().iter().any(|a| a.id == "minecraft:random_spawn_bonus"));
    let mut plain = structure_mob("minecraft:piglin_brute", at(4));
    plain.remove(FINALIZE);
    let brute = t.add_generated(&plain, &mut Default::default()).unwrap();
    assert!(t.mobs.list[&brute].equipment[slot::MAINHAND].is_empty());
    // A horse draws its own maximum. One that comes with new land has been read back from the
    // chunk since, one of `/place` has not.
    let horse = structure_mob("minecraft:horse", at(8));
    let placed = t.add_generated(&horse, &mut Default::default()).unwrap();
    let came = t.add_with_land(&horse, &mut Default::default()).unwrap();
    let (placed, came) = (&t.mobs.list[&placed], &t.mobs.list[&came]);
    assert!(placed.health == 53.0 && placed.max_health() <= 30.0);
    assert!(came.health == came.max_health() && came.max_health() <= 30.0);
}
