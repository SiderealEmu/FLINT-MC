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

/// Tick until the points of interest of the test's chunks are in. (All of them: with a slow
/// disk, a bed in the next chunk was not known yet.)
pub(super) fn wait_for_poi(t: &mut Sim) {
    for _ in 0..2000 {
        run(t, 1);
        if (-2..=2).all(|cx| (-2..=2).all(|cz| t.mobs.poi.is_loaded(cx, cz))) {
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
    // Walled in: a villager free to stroll off sometimes went beyond reach under load.
    pen(&mut t, [-4, -4], [8, 5]);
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
    pen(&mut t, [-6, -2], [5, 7]);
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
    // (Near: before it looked around, a villager on a walk got eight blocks away from one that
    // stood twice as far off, once in 1,500 times.)
    const AT: [f64; 3] = [2.5, -60.0, 0.5];
    let z = t.summon_nbt("zombie", AT, &nbt(STILL)).unwrap();
    let ok = run_until(&mut t, 60, |t| activity(t, v) == Some(Activity::Panic));
    assert!(ok, "it never panicked ({:.1} blocks off)", flat_dist(&t, v, AT));
    assert_eq!(t.mobs.list[&v].ai.mind.entity(Mem::NearestHostile), Some(z));
    // It keeps running while the zombie is under 6 blocks away (how far each dash goes is
    // random).
    let ok = run_until(&mut t, 300, |t| flat_dist(t, v, AT) > 6.0);
    assert!(ok, "it never ran away ({:.1} blocks off)", flat_dist(&t, v, AT));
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
    // Walled in, so its strolls by day never take it out of the player's ticking range.
    pen(&mut t, [-6, -2], [5, 7]);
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

/// One that sleeps when its chunk comes in is shown lying the way its bed does from the first moment,
/// also far from everybody, where it does not tick (Bedrock players saw it float above the bed).
#[test]
fn a_villager_loaded_asleep_is_shown_lying_as_its_bed_does() {
    let mut t = setup("villager-loaded-asleep", 13000);
    let bed = [-4, -60, 4];
    let v = sleeper(&mut t, bed);
    assert!(run_until(&mut t, 200, |t| asleep(t, v).is_some()), "it never went to bed");
    let facing = t.mobs.list[&v].data.snapshot().bed_facing;
    assert!(facing.is_some());
    let c = crate::game::mob::save::save(&t.mobs.list[&v]);
    t.mobs.list.remove(&v);
    let back = t.load_with_passengers(&c).unwrap();
    let shown = crate::game::mob::track::spawn(&t.mobs.list[&back]);
    assert_eq!(shown.data.bed_facing, facing);
    // The same when a command has its data read again.
    assert!(t.load_mob_nbt(back, &c));
    assert_eq!(t.mobs.list[&back].data.snapshot().bed_facing, facing);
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

/// A farmer at work by the composter at `site` (claimed), carrying `inventory` (SNBT list).
fn farmer(t: &mut Sim, at: [f64; 3], site: [i32; 3], inventory: &str) -> i32 {
    place(t, site, st("composter", &[]));
    assert!(t.mobs.poi.acquire(site));
    let brain =
        format!("Brain:{{memories:{{\"minecraft:job_site\":{{value:{{dimension:\"minecraft:overworld\",pos:[I;{},{},{}]}}}}}}}}", site[0], site[1], site[2]);
    let data = "VillagerData:{profession:\"minecraft:farmer\",level:1,type:\"minecraft:plains\"}";
    t.summon_nbt("villager", at, &nbt(&format!("{{PersistenceRequired:1b,{data},{brain},Inventory:{inventory}}}"))).unwrap()
}

/// Farmland (wet) from `from` to `to` (x and z, both ends included) under the crop `crop`
/// at `age` (no crop when None).
fn field(t: &mut Sim, from: [i32; 2], to: [i32; 2], crop: Option<(&str, &str)>) {
    for x in from[0]..=to[0] {
        for z in from[1]..=to[1] {
            t.set_and_update([x, -61, z], st("farmland", &[("moisture", "7")]));
            if let Some((name, age)) = crop {
                t.set_and_update([x, -60, z], st(name, &[("age", age)]));
            }
        }
    }
    t.mobs.poi.apply_changes();
}

fn carried(t: &Sim, id: i32, name: &str) -> i32 {
    villager::state(&t.mobs.list[&id]).unwrap().inventory.iter().filter(|s| !s.is_empty() && s.info().name == name).map(|s| s.count as i32).sum()
}

fn age_at(t: &Sim, p: [i32; 3], name: &str) -> Option<i32> {
    let s = t.bs(p);
    (registry().block_of(s).name == name).then(|| registry().prop(s, "age").unwrap().parse().unwrap())
}

#[test]
fn farmers_harvest_ripe_wheat_and_plant_seeds_on_bare_farmland() {
    let mut t = setup("villager-harvest", 3000);
    // Ripe wheat on one side of the farmer, bare farmland on the other.
    field(&mut t, [-1, 4], [1, 4], Some(("wheat", "7")));
    field(&mut t, [-1, 6], [1, 6], None);
    field(&mut t, [-1, 5], [1, 5], None);
    let v = farmer(&mut t, [0.5, -60.0, 5.5], [3, -60, 5], "[{id:\"minecraft:wheat_seeds\",count:10}]");
    let ripe = |t: &Sim| (-1..=1).filter(|&x| age_at(t, [x, -60, 4], "wheat") == Some(7)).count();
    let planted = |t: &Sim| (-1..=1).flat_map(|x| [5, 6].map(|z| [x, -60, z])).filter(|&p| age_at(t, p, "wheat") == Some(0)).count();
    let ok = run_until(&mut t, 8000, |t| ripe(t) < 3 && planted(t) > 0);
    assert!(ok, "ripe left {}, planted {}, seeds {}", ripe(&t), planted(&t), carried(&t, v, "wheat_seeds"));
    assert!(carried(&t, v, "wheat_seeds") < 10, "the seeds came from its inventory");
    let drops = t.entities.values().filter(|e| matches!(&e.body, Body::Item { stack, .. } if matches!(stack.info().name, "wheat" | "wheat_seeds"))).count();
    assert!(drops > 0, "the harvest dropped");
    // Where mobs may not change blocks, farmers leave the crops alone (once the harvest
    // under way is over).
    t.rules.set("mob_griefing", 0);
    run(&mut t, 100);
    for x in -1..=1 {
        t.set_and_update([x, -60, 4], st("wheat", &[("age", "7")]));
    }
    run(&mut t, 3000);
    assert_eq!(ripe(&t), 3);
}

#[test]
fn farmers_use_bone_meal_on_growing_crops() {
    let mut t = setup("villager-bonemeal", 3000);
    field(&mut t, [-1, 4], [1, 6], Some(("carrots", "0")));
    let v = farmer(&mut t, [0.5, -60.0, 5.5], [3, -60, 5], "[{id:\"minecraft:bone_meal\",count:4}]");
    let mut held = false;
    let grown = |t: &Sim| (-1..=1).flat_map(|x| [4, 5, 6].map(|z| [x, -60, z])).filter(|&p| age_at(t, p, "carrots").is_some_and(|a| a > 0)).count();
    let ok = run_until(&mut t, 8000, |t| {
        held |= t.mobs.list[&v].equipment[crate::game::mob::slot::MAINHAND].info().name == "bone_meal";
        grown(t) > 0
    });
    assert!(ok, "no crop grew; bone meal left {}", carried(&t, v, "bone_meal"));
    assert!(held, "it held bone meal while it worked");
    assert!(carried(&t, v, "bone_meal") < 4);
    // It puts the bone meal away again.
    let ok = run_until(&mut t, 200, |t| t.mobs.list[&v].equipment[crate::game::mob::slot::MAINHAND].is_empty());
    assert!(ok);
}

#[test]
fn farmers_bake_bread_and_compost_spare_seeds_at_their_composter() {
    let mut t = setup("villager-composter", 3000);
    let site = [1, -60, 1];
    let v = farmer(&mut t, [0.5, -60.0, 0.5], site, "[{id:\"minecraft:wheat\",count:10},{id:\"minecraft:wheat_seeds\",count:15}]");
    let ok = run_until(&mut t, 8000, |t| carried(t, v, "bread") > 0);
    assert!(ok, "it never baked");
    // Three bread at most from nine of its ten wheat; five of its fifteen seeds go in (it
    // keeps ten), and an empty composter always takes the first.
    assert_eq!((carried(&t, v, "bread"), carried(&t, v, "wheat"), carried(&t, v, "wheat_seeds")), (3, 1, 10));
    let level: i32 = registry().prop(t.bs(site), "level").unwrap().parse().unwrap();
    assert!((1..=5).contains(&level), "composter level {level}");
}

/// A wall two blocks high around x `x0..=x1`, z `z0..=z1` (the inside is one block in from
/// each side), so strolling villagers stay in sight of each other.
pub(super) fn pen(t: &mut Sim, [x0, z0]: [i32; 2], [x1, z1]: [i32; 2]) {
    let stone = st("stone", &[]);
    for x in x0..=x1 {
        for z in z0..=z1 {
            if x == x0 || x == x1 || z == z0 || z == z1 {
                t.set_and_update([x, -60, z], stone);
                t.set_and_update([x, -59, z], stone);
            }
        }
    }
}

fn fed_villager(t: &mut Sim, pos: [f64; 3]) -> i32 {
    t.summon_nbt("villager", pos, &nbt("{PersistenceRequired:1b,Inventory:[{id:\"minecraft:bread\",count:3}]}")).unwrap()
}

fn baby_villager(t: &Sim) -> Option<i32> {
    t.mobs.list.values().find(|m| m.ty == crate::game::mob::types_gen::id::VILLAGER && m.is_baby()).map(|m| m.id)
}

#[test]
fn fed_villagers_with_a_spare_bed_have_a_baby_that_sleeps_there() {
    let mut t = setup("villager-breed", 1000);
    pen(&mut t, [-6, -2], [5, 7]);
    let beds = [[-4, -60, 4], [-2, -60, 4], [0, -60, 4]];
    for b in beds {
        place_bed(&mut t, b);
    }
    let a = fed_villager(&mut t, [0.5, -60.0, 0.5]);
    let b = fed_villager(&mut t, [2.5, -60.0, 0.5]);
    assert!(villager::can_breed(&t.mobs.list[&a]), "three bread is enough");
    let ok = run_until(&mut t, 6000, |t| baby_villager(t).is_some());
    assert!(ok, "no baby; bread left {} and {}, at {:?} and {:?}", carried(&t, a, "bread"), carried(&t, b, "bread"), t.mobs.list[&a].pos, t.mobs.list[&b].pos);
    let c = baby_villager(&t).unwrap();
    // Both parents ate their three bread (12 food, all of it spent on the baby) and wait
    // five minutes before the next one.
    for p in [a, b] {
        let m = &t.mobs.list[&p];
        assert!((5990..=6000).contains(&m.baby_age), "parent age {}", m.baby_age);
        assert_eq!((carried(&t, p, "bread"), villager::state(m).unwrap().food), (0, 0));
        assert!(!villager::can_breed(m));
    }
    let baby = &t.mobs.list[&c];
    assert_eq!(baby.baby_age, -24000);
    assert_eq!(villager::get(baby).profession, villager::NONE);
    assert!(villager::finalized(baby), "its type is settled at birth");
    let home = mind_pos(&t, c, Mem::Home).expect("the baby has a bed");
    assert!(beds.contains(&home), "home {home:?}");
    assert_eq!(free(&t, home), 0, "the baby's bed is taken");
    assert!(flat_dist(&t, c, t.mobs.list[&a].pos) < 3.0, "born next to its parents");
    // A baby's brain (it plays instead of working) and its bed survive the rebuild.
    run(&mut t, 5);
    assert_eq!(mind_pos(&t, c, Mem::Home), Some(home));
}

#[test]
fn without_a_free_bed_villagers_eat_and_look_angry_but_have_no_baby() {
    let mut t = setup("villager-breed-no-bed", 1000);
    pen(&mut t, [-6, -2], [5, 7]);
    let (_p, mut rx) = super::environment_tests::join(&mut t, [0.5, -60.0, -4.5]);
    let a = fed_villager(&mut t, [0.5, -60.0, 0.5]);
    let b = fed_villager(&mut t, [2.5, -60.0, 0.5]);
    let ok = run_until(&mut t, 6000, |t| carried(t, a, "bread") == 0 || carried(t, b, "bread") == 0);
    assert!(ok, "they never got as far as eating: at {:?} and {:?}", t.mobs.list[&a].pos, t.mobs.list[&b].pos);
    run(&mut t, 2);
    assert!(baby_villager(&t).is_none());
    use crate::game::mob::track::MobUpdate;
    let mut angry = Vec::new();
    while let Ok(e) = rx.try_recv() {
        if let Event::MobUpdates(v) = &*e {
            angry.extend(v.iter().filter_map(|m| match m {
                MobUpdate::Event { id, event: 13 } => Some(*id),
                _ => None,
            }));
        }
    }
    angry.sort();
    assert_eq!(angry, [a.min(b), a.max(b)], "both look angry");
    for p in [a, b] {
        assert_eq!(t.mobs.list[&p].baby_age, 0, "no rest without a baby");
        assert_eq!(carried(&t, p, "bread"), 0, "the food is eaten all the same");
    }
}

#[test]
fn villagers_throw_the_hero_of_the_village_a_gift_from_their_job() {
    let mut t = setup("villager-gift", 1000);
    pen(&mut t, [-6, -2], [5, 7]);
    let (p, _rx) = super::environment_tests::join(&mut t, [-3.5, -60.0, 5.5]);
    let lib = "VillagerData:{profession:\"minecraft:librarian\",level:1,type:\"minecraft:plains\"}";
    let v = t.summon_nbt("villager", [2.5, -60.0, 0.5], &nbt(&format!("{{PersistenceRequired:1b,Xp:1,{lib}}}"))).unwrap();
    let thrown = |t: &Sim| {
        t.entities.values().find_map(|e| match &e.body {
            Body::Item { stack, .. } => Some((stack.info().name, stack.count, e.pos, e.vel)),
            _ => None,
        })
    };
    // No hero, no gift.
    run(&mut t, 900);
    assert!(thrown(&t).is_none());
    // The first gift waits until it has seen the hero for 30 seconds.
    t.players.get_mut(&p).unwrap().effects.push(crate::game::effect::Effect::new(crate::game::effect::HERO_OF_THE_VILLAGE, 100000, 0));
    run(&mut t, 400);
    assert!(thrown(&t).is_none(), "too soon");
    // A walk that ends exactly 5 blocks off (in a straight line) is too far to throw from,
    // as in vanilla: the next try is 30 seconds to 5.5 minutes later.
    let ok = run_until(&mut t, 16000, |t| thrown(t).is_some());
    assert!(ok, "no gift");
    let (name, count, at, vel) = thrown(&t).unwrap();
    assert_eq!((name, count), ("book", 1), "a librarian's gift");
    // Thrown from within 5 blocks, towards the player.
    let to = {
        let q = t.players[&p].snap.pos;
        [q.x, q.y, q.z]
    };
    let vp = t.mobs.list[&v].pos;
    assert!(((vp[0] - to[0]).powi(2) + (vp[2] - to[2]).powi(2)).sqrt() < 6.0);
    assert!(vel[0] * (to[0] - at[0]) + vel[2] * (to[2] - at[2]) > 0.0, "thrown towards the hero");
    // The next one is at least 30 seconds away.
    t.entities.retain(|_, e| !matches!(e.body, Body::Item { .. }));
    run(&mut t, 590);
    assert!(thrown(&t).is_none(), "a second gift too soon");
}

#[test]
fn villagers_hide_by_a_bed_for_15_seconds_when_a_bell_rings() {
    let mut t = setup("villager-bell", 1000);
    pen(&mut t, [-6, -2], [5, 7]);
    let bed = [-4, -60, 4];
    place_bed(&mut t, bed);
    let bell = [3, -60, 5];
    place(&mut t, bell, st("bell", &[("facing", "north"), ("attachment", "floor")]));
    let v = villager_at(&mut t, [2.5, -60.0, 0.5]);
    let near = t.summon_nbt("villager", [8.5, -60.0, 5.5], &nbt(STILL)).unwrap();
    let far = t.summon_nbt("villager", [36.5, -60.0, 5.5], &nbt(STILL)).unwrap();
    run(&mut t, 40);
    assert_eq!(activity(&t, v), Some(Activity::Idle));
    // A click on the bell's open side rings it: everyone within 32 blocks hears it.
    let state = t.bs(bell);
    assert!(t.bell_hit(state, bell, 2, 0.5));
    let rang = t.world.game_time() as i64;
    assert_eq!(t.mobs.list[&near].ai.mind.long(Mem::HeardBellTime), Some(rang));
    assert!(!t.mobs.list[&far].ai.mind.has(Mem::HeardBellTime), "too far to hear");
    run(&mut t, 2);
    assert_eq!(activity(&t, v), Some(Activity::Hide));
    // It runs to the bed (the only one, so its hiding place) and stays by it.
    // (It picks the place once it has nowhere else to walk: a walk to claim the bed as its
    // home may come first.)
    let ok = run_until(&mut t, 250, |t| flat_dist(t, v, [-3.5, -60.0, 4.5]) < 2.5 && mind_pos(t, v, Mem::HidingPlace) == Some(bed));
    assert!(ok, "it never hid by the bed ({:.1} blocks off, place {:?})", flat_dist(&t, v, [-3.5, -60.0, 4.5]), mind_pos(&t, v, Mem::HidingPlace));
    assert_eq!(activity(&t, v), Some(Activity::Hide));
    // Fifteen seconds after the bell it comes out and goes back to the time of day's task.
    let ok = run_until(&mut t, 400, |t| activity(t, v) == Some(Activity::Idle));
    assert!(ok, "it never came out");
    let out = t.world.game_time() as i64;
    assert!((rang + 300..=rang + 302).contains(&out), "out after {} ticks", out - rang);
    assert!(!t.mobs.list[&v].ai.mind.has(Mem::HeardBellTime) && mind_pos(&t, v, Mem::HidingPlace).is_none());
}
