//! Villager brains (mob/kinds/villager.rs, mob/brain/village.rs) on the flat test world
//! (players stand at y = -60 on grass): claiming job blocks, beds and bells, the day's
//! schedule, panic, giving claims back.

use super::brain_tests::{calm, flat_dist, nbt, run};
use super::piglin_tests::{item, watcher};
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::damage::DamageKind;
use crate::game::mob::brain::{Activity, Mem, Val};
use crate::game::mob::kinds::villager;
use crate::game::time::OVERWORLD;

const STILL: &str = "{PersistenceRequired:1b,NoAI:1b}";

fn villager_at(t: &mut Sim, pos: [f64; 3]) -> i32 {
    t.summon_nbt("villager", pos, &nbt("{PersistenceRequired:1b}")).unwrap()
}

/// Put a block down and let the points of interest catch up (vanilla's are updated at once;
/// Flint's at the end of the tick).
fn place(t: &mut Sim, p: [i32; 3], state: u16) {
    t.set_and_update(p, state);
    t.mobs.poi.apply_changes();
}

fn place_bed(t: &mut Sim, head: [i32; 3]) {
    place(t, [head[0], head[1], head[2] - 1], st("red_bed", &[("part", "foot"), ("facing", "south")]));
    place(t, head, st("red_bed", &[("part", "head"), ("facing", "south")]));
}

/// Tick until the column's points of interest are in.
fn wait_for_poi(t: &mut Sim) {
    for _ in 0..400 {
        run(t, 1);
        if t.mobs.poi.is_loaded(0, 0) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the points of interest never came in");
}

fn setup(name: &str, day_time: i64) -> redstone_tests::TestSim {
    let mut t = sim(name);
    calm(&mut t);
    t.set_clock(OVERWORLD, day_time);
    watcher(&mut t, [0.5, -60.0, -6.5]);
    wait_for_poi(&mut t);
    t
}

fn mind_pos(t: &Sim, id: i32, mem: Mem) -> Option<[i32; 3]> {
    match t.mobs.list[&id].ai.mind.get(mem) {
        Some(Val::Global(_, p)) => Some(*p),
        _ => None,
    }
}

fn activity(t: &Sim, id: i32) -> Option<Activity> {
    t.mobs.list[&id].ai.mind.activity()
}

fn free(t: &Sim, p: [i32; 3]) -> i32 {
    t.mobs.poi.get(p).map_or(-1, |r| r.free_tickets())
}

/// Run until the test holds (at most `ticks`).
fn run_until(t: &mut Sim, ticks: u32, mut test: impl FnMut(&Sim) -> bool) -> bool {
    for _ in 0..ticks {
        run(t, 1);
        if test(t) {
            return true;
        }
    }
    false
}

#[test]
fn a_villager_without_a_job_becomes_a_librarian_at_a_lectern() {
    let mut t = setup("villager-job", 1000);
    let lectern = [5, -60, 1];
    place(&mut t, lectern, st("lectern", &[]));
    let v = villager_at(&mut t, [0.5, -60.0, 0.5]);
    assert_eq!(villager::get(&t.mobs.list[&v]).profession, villager::NONE);
    let ok = run_until(&mut t, 1200, |t| villager::get(&t.mobs.list[&v]).profession == 9);
    assert!(ok, "it never took the job");
    assert_eq!(mind_pos(&t, v, Mem::JobSite), Some(lectern));
    assert!(!t.mobs.list[&v].ai.mind.has(Mem::PotentialJobSite));
    assert_eq!(free(&t, lectern), 0, "the lectern is claimed");
    assert!(flat_dist(&t, v, [5.5, -60.0, 1.5]) < 2.5, "it walked over to it");
    // In working hours it works there.
    t.set_clock(OVERWORLD, 3000);
    run(&mut t, 30);
    assert_eq!(activity(&t, v), Some(Activity::Work));
    // A second villager finds the lectern taken.
    let w = villager_at(&mut t, [-2.5, -60.0, 0.5]);
    run(&mut t, 200);
    assert!(!t.mobs.list[&w].ai.mind.has(Mem::PotentialJobSite));
    assert_eq!(villager::get(&t.mobs.list[&w]).profession, villager::NONE);
}

#[test]
fn villagers_claim_a_bed_and_the_bell_and_give_them_back_when_they_die() {
    let mut t = setup("villager-bed", 1000);
    let bed = [-4, -60, 4];
    let bell = [3, -60, 5];
    place_bed(&mut t, bed);
    place(&mut t, bell, st("bell", &[]));
    let v = villager_at(&mut t, [0.5, -60.0, 0.5]);
    let ok = run_until(&mut t, 600, |t| mind_pos(t, v, Mem::Home).is_some() && mind_pos(t, v, Mem::MeetingPoint).is_some());
    assert!(ok, "home {:?} meeting {:?}", mind_pos(&t, v, Mem::Home), mind_pos(&t, v, Mem::MeetingPoint));
    assert_eq!(mind_pos(&t, v, Mem::Home), Some(bed));
    assert_eq!(mind_pos(&t, v, Mem::MeetingPoint), Some(bell));
    assert_eq!(free(&t, bed), 0);
    assert_eq!(free(&t, bell), 31, "a bell has room for 32");
    assert!(t.mobs.poi.is_village([0, -60, 0]), "a claimed bed makes a village");
    // At night it heads home; in the evening, to the bell.
    t.set_clock(OVERWORLD, 9500);
    run(&mut t, 30);
    assert_eq!(activity(&t, v), Some(Activity::Meet));
    t.set_clock(OVERWORLD, 13000);
    run(&mut t, 30);
    assert_eq!(activity(&t, v), Some(Activity::Rest));
    let ok = run_until(&mut t, 600, |t| flat_dist(t, v, [-3.5, -60.0, 4.5]) < 2.0);
    assert!(ok, "it never got to its bed");
    t.hurt_mob(v, f32::MAX, DamageKind::Kill, None);
    run(&mut t, 2);
    assert_eq!(free(&t, bed), 1, "the bed is free again");
    assert_eq!(free(&t, bell), 32);
}

#[test]
fn the_schedule_sets_the_activity_once_a_second() {
    let mut t = setup("villager-schedule", 1000);
    let v = villager_at(&mut t, [0.5, -60.0, 0.5]);
    let b = t.summon_nbt("villager", [2.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,Age:-24000}")).unwrap();
    run(&mut t, 2);
    assert_eq!(activity(&t, v), Some(Activity::Idle));
    // Working hours without a job site: work needs one, so it idles.
    t.set_clock(OVERWORLD, 3500);
    run(&mut t, 25);
    assert_eq!(activity(&t, v), Some(Activity::Idle));
    assert_eq!(activity(&t, b), Some(Activity::Play), "babies play");
    t.set_clock(OVERWORLD, 12500);
    run(&mut t, 25);
    assert_eq!((activity(&t, v), activity(&t, b)), (Some(Activity::Rest), Some(Activity::Rest)));
    // A baby growing up gets a grown villager's brain.
    t.mobs.list.get_mut(&b).unwrap().set_baby_age(0);
    t.set_clock(OVERWORLD, 3500);
    run(&mut t, 25);
    assert_eq!(activity(&t, b), Some(Activity::Idle), "no more play");
}

#[test]
fn villagers_run_from_zombies_and_calm_down_when_they_are_gone() {
    let mut t = setup("villager-panic", 1000);
    let v = villager_at(&mut t, [0.5, -60.0, 0.5]);
    let z = t.summon_nbt("zombie", [4.5, -60.0, 0.5], &nbt(STILL)).unwrap();
    let ok = run_until(&mut t, 60, |t| activity(t, v) == Some(Activity::Panic));
    assert!(ok, "it never panicked");
    assert_eq!(t.mobs.list[&v].ai.mind.entity(Mem::NearestHostile), Some(z));
    run(&mut t, 80);
    let d = flat_dist(&t, v, [4.5, -60.0, 0.5]);
    assert!(d > 6.0, "it ran away ({d:.1} blocks off)");
    t.mobs.list.get_mut(&z).unwrap().removed = true;
    let ok = run_until(&mut t, 80, |t| activity(t, v) == Some(Activity::Idle));
    assert!(ok, "it never calmed down");
}

#[test]
fn a_librarian_without_a_lectern_loses_the_job_unless_it_traded() {
    let mut t = setup("villager-fired", 1000);
    let data = "VillagerData:{profession:\"minecraft:librarian\",level:1,type:\"minecraft:plains\"}";
    let fresh = t.summon_nbt("villager", [0.5, -60.0, 0.5], &nbt(&format!("{{PersistenceRequired:1b,{data}}}"))).unwrap();
    let traded = t.summon_nbt("villager", [2.5, -60.0, 0.5], &nbt(&format!("{{PersistenceRequired:1b,Xp:3,{data}}}"))).unwrap();
    run(&mut t, 3);
    assert_eq!(villager::get(&t.mobs.list[&fresh]).profession, villager::NONE);
    assert_eq!(villager::get(&t.mobs.list[&traded]).profession, 9);
}

#[test]
fn of_two_villagers_holding_one_job_site_the_more_experienced_keeps_it() {
    let mut t = setup("villager-compete", 3000);
    let lectern = [3, -60, 3];
    place(&mut t, lectern, st("lectern", &[]));
    assert!(t.mobs.poi.acquire(lectern));
    let brain = "Brain:{memories:{\"minecraft:job_site\":{value:{dimension:\"minecraft:overworld\",pos:[I;3,-60,3]}}}}";
    let data = "VillagerData:{profession:\"minecraft:librarian\",level:2,type:\"minecraft:plains\"}";
    let mk =
        |t: &mut Sim, x: f64, xp: i32| t.summon_nbt("villager", [x, -60.0, 2.5], &nbt(&format!("{{PersistenceRequired:1b,Xp:{xp},{data},{brain}}}"))).unwrap();
    let novice = mk(&mut t, 1.5, 0);
    let expert = mk(&mut t, 4.5, 10);
    let tie = mk(&mut t, 5.5, 10);
    run(&mut t, 60);
    assert_eq!(mind_pos(&t, novice, Mem::JobSite), None, "the novice gave it up");
    // Of equal experience the later one keeps it, as when vanilla ticks them in order.
    assert_eq!(mind_pos(&t, expert, Mem::JobSite), None);
    assert_eq!(mind_pos(&t, tie, Mem::JobSite), Some(lectern));
}

#[test]
fn villagers_pick_up_food_and_keep_it_over_a_save() {
    let mut t = setup("villager-food", 1000);
    // Like vanilla's, a villager summoned with data cannot pick things up unless told to.
    let v = t.summon_nbt("villager", [0.5, -60.0, 0.5], &nbt("{PersistenceRequired:1b,CanPickUpLoot:1b}")).unwrap();
    t.spawn_entity([1.0, -60.0, 0.5], [0.0; 3], Body::Item { stack: ItemStack::new(item("bread"), 3), pickup_delay: 0 });
    t.spawn_entity([0.0, -60.0, 1.0], [0.0; 3], Body::Item { stack: ItemStack::new(item("diamond"), 1), pickup_delay: 0 });
    run(&mut t, 40);
    let m = &t.mobs.list[&v];
    let inv: Vec<(&str, u8)> = villager::state(m).unwrap().inventory.iter().filter(|s| !s.is_empty()).map(|s| (s.info().name, s.count)).collect();
    assert_eq!(inv, vec![("bread", 3)], "it took the bread, not the diamond");
    let c = crate::game::mob::save::save(m);
    let back = crate::game::mob::save::load(&c, 999).unwrap();
    let s = villager::state(&back).unwrap();
    assert_eq!((s.inventory[0].info().name, s.inventory[0].count), ("bread", 3));
}

fn asleep(t: &Sim, id: i32) -> Option<[i32; 3]> {
    crate::game::mob::sleep::bed(&t.mobs.list[&id])
}

fn occupied(t: &Sim, p: [i32; 3]) -> bool {
    registry().prop(t.bs(p), "occupied") == Some("true")
}

/// A villager standing by the bed at `bed` (head; the foot is to the north), which it has
/// claimed as its home.
fn sleeper(t: &mut Sim, bed: [i32; 3]) -> i32 {
    place_bed(t, bed);
    assert!(t.mobs.poi.acquire(bed));
    let brain = format!("Brain:{{memories:{{\"minecraft:home\":{{value:{{dimension:\"minecraft:overworld\",pos:[I;{},{},{}]}}}}}}}}", bed[0], bed[1], bed[2]);
    let at = [bed[0] as f64 + 1.5, bed[1] as f64, bed[2] as f64 + 0.5];
    t.summon_nbt("villager", at, &nbt(&format!("{{PersistenceRequired:1b,{brain}}}"))).unwrap()
}

#[test]
fn villagers_sleep_in_their_beds_at_night_and_get_up_in_the_morning() {
    use crate::game::mob::data::pose;
    let mut t = setup("villager-sleep", 1000);
    let bed = [-4, -60, 4];
    place_bed(&mut t, bed);
    let v = villager_at(&mut t, [0.5, -60.0, 0.5]);
    assert!(run_until(&mut t, 600, |t| mind_pos(t, v, Mem::Home) == Some(bed)), "it never claimed the bed");
    run(&mut t, 100);
    assert_eq!(asleep(&t, v), None, "no sleeping by day");
    t.set_clock(OVERWORLD, 13000);
    assert!(run_until(&mut t, 1200, |t| asleep(t, v).is_some()), "it never went to bed");
    assert_eq!(asleep(&t, v), Some(bed));
    let m = &t.mobs.list[&v];
    assert_eq!(m.pose(), pose::SLEEPING);
    assert!(m.ai.mind.long(Mem::LastSlept).is_some());
    assert_eq!((m.pos[0], m.pos[2]), (-3.5, 4.5), "it lies on the bed");
    assert!(m.pos[1] > -59.5 && m.pos[1] < -59.0, "on top of it: y = {}", m.pos[1]);
    assert_eq!((m.width(), m.height()), (0.2, 0.2));
    // Both halves show someone lies in the bed.
    assert!(occupied(&t, bed) && occupied(&t, [-4, -60, 3]));
    run(&mut t, 200);
    assert_eq!(asleep(&t, v), Some(bed), "it sleeps through the night");
    // The idle part of the schedule starts at 10: it gets up.
    t.set_clock(OVERWORLD, 100);
    assert!(run_until(&mut t, 60, |t| asleep(t, v).is_none()), "it never got up");
    let m = &t.mobs.list[&v];
    assert_eq!(m.pose(), pose::STANDING);
    assert!(m.ai.mind.long(Mem::LastWoken).is_some());
    assert!(!occupied(&t, bed) && !occupied(&t, [-4, -60, 3]), "the bed is free");
    assert_eq!(m.pos[1], -60.0, "it stands beside the bed");
    assert!(flat_dist(&t, v, [-3.5, -60.0, 4.5]) < 2.0);
    assert_eq!(free(&t, bed), 0, "and keeps it as its home");
}

#[test]
fn a_sleeping_villager_wakes_when_hurt_or_kicked_out_and_sleeps_on_over_a_save() {
    let mut t = setup("villager-wake", 13000);
    let bed = [-4, -60, 4];
    let v = sleeper(&mut t, bed);
    assert!(run_until(&mut t, 200, |t| asleep(t, v).is_some()), "it never went to bed");
    // Saved and loaded, it is still in bed.
    let c = crate::game::mob::save::save(&t.mobs.list[&v]);
    let back = crate::game::mob::save::load(&c, 999).unwrap();
    assert_eq!(crate::game::mob::sleep::bed(&back), Some(bed));
    assert_eq!(back.pose(), crate::game::mob::data::pose::SLEEPING);
    // Hurt, it gets up at once and waits five seconds before it lies down again.
    t.hurt_mob(v, 1.0, DamageKind::Generic, None);
    run(&mut t, 1);
    assert_eq!(asleep(&t, v), None, "it woke up");
    assert!(!occupied(&t, bed));
    let woken = t.mobs.list[&v].ai.mind.long(Mem::LastWoken).unwrap();
    assert!(run_until(&mut t, 400, |t| asleep(t, v).is_some()), "it never went back to bed");
    let slept = t.mobs.list[&v].ai.mind.long(Mem::LastSlept).unwrap();
    assert!(slept - woken >= 100, "it waited {} ticks", slept - woken);
    // A player using the bed it lies in gets it out instead of lying down.
    let (p, _rx) = super::environment_tests::join(&mut t, [-2.5, -60.0, 4.5]);
    t.enter_player(p);
    t.use_item_on(p, 0, bed[0], bed[1], bed[2], 1, [0.5, 0.5, 0.5], false);
    assert_eq!(asleep(&t, v), None, "it was kicked out of bed");
    assert!(!occupied(&t, bed));
    assert!(t.players[&p].sleep.bed.is_none(), "the player did not lie down");
    // Breaking the bed under a sleeper wakes it too.
    assert!(run_until(&mut t, 400, |t| asleep(t, v).is_some()), "it never went back to bed");
    t.set_and_update(bed, ids::AIR);
    run(&mut t, 2);
    assert_eq!(asleep(&t, v), None, "no bed, no sleep");
    assert_eq!(t.mobs.list[&v].pose(), crate::game::mob::data::pose::STANDING);
}
