//! What only villagers think (vanilla `VillagerGoalPackages` and the behaviours and sensors
//! it uses): claiming job blocks, beds and bells, walking the village, the day's schedule
//! and panic. Claims are asked for with `Action::TakePoi` and given back with
//! `Action::ReleasePoi`; the sim applies them in order once every mob has ticked.
//!
//! Vanilla draws some of these random numbers from the level's random; here every one
//! comes from the villager's own.

use super::memory::{Mem, Status, Tracker, Val, WalkTarget, block_of};
use super::sense::{self, Sense};
use super::tasks::{self, closer_to_center};
use super::{Activity, Run, Task, do_nothing, gate, one_shot, run_one, run_one_if, timed};
use crate::data::blocks::registry;
use crate::game::mob::goals::{self, pos};
use crate::game::ItemStack;
use crate::game::mob::kinds::animal::{BlockTag, ItemTag};
use crate::game::mob::kinds::villager;
use crate::game::mob::poi::{Kind, Occupancy};
use crate::game::mob::scene::Ent;
use crate::game::mob::types::{self, Category};
use crate::game::mob::types_gen::id as ty;
use crate::game::mob::{Action, Cx, Mob, motion, nav, sleep};
use crate::game::physics::Aabb;
use Status::{Absent, Present, Registered};
use std::collections::BTreeMap;
use std::f64::consts::FRAC_PI_2;

type Prio = Vec<(i32, Box<dyn Task>)>;

static CAN_SLEEP_ON: BlockTag = BlockTag::new("villagers_can_sleep_on_bed");
static CAN_JUMP_ON: BlockTag = BlockTag::new("villager_babies_can_jump_on_bed");

// ----- helpers -----

fn profession(m: &Mob) -> i32 {
    villager::get(m).profession
}

/// A `GlobalPos` memory: its dimension and block.
fn global(m: &Mob, mem: Mem) -> Option<(std::sync::Arc<str>, [i32; 3])> {
    match m.ai.mind.get(mem) {
        Some(Val::Global(d, p)) => Some((d.clone(), *p)),
        _ => None,
    }
}

fn here(cx: &Cx, dim: &str) -> bool {
    dim == cx.dim.name
}

fn manhattan(a: [i32; 3], b: [i32; 3]) -> i32 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()
}

fn dist_sqr(a: [i32; 3], b: [i32; 3]) -> i64 {
    (0..3).map(|i| ((a[i] - b[i]) as i64).pow(2)).sum()
}

fn block_in(cx: &Cx, tag: &BlockTag, p: [i32; 3]) -> bool {
    let reg = registry();
    tag.has(reg.block_index(cx.view.block(p[0], p[1], p[2])))
}

/// A bed someone sleeps in (`BedBlock.OCCUPIED`).
fn bed_occupied(cx: &Cx, p: [i32; 3]) -> bool {
    registry().prop(cx.view.block(p[0], p[1], p[2]), "occupied") == Some("true")
}

pub(crate) fn section(p: [i32; 3]) -> [i32; 3] {
    [p[0] >> 4, p[1] >> 4, p[2] >> 4]
}

/// `Vec3.atBottomCenterOf`.
pub(crate) fn bottom_center(p: [i32; 3]) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5]
}

fn sleeping(m: &Mob) -> bool {
    sleep::sleeping(m)
}

fn is_villager(e: &Ent) -> bool {
    e.ty == ty::VILLAGER
}
fn is_cat(e: &Ent) -> bool {
    e.ty == ty::CAT
}
fn is_player(e: &Ent) -> bool {
    e.player
}

/// `PathNavigation.createPath(targets, maxRange)` towards the nearest of `pois` it can
/// get to (`AcquirePoi.findPathToPois`): the path's goal if it gets there.
fn path_to_pois(m: &mut Mob, cx: &Cx, pois: &[(Kind, [i32; 3])]) -> Option<[i32; 3]> {
    if pois.is_empty() {
        return None;
    }
    let reach = pois.iter().map(|p| p.0.valid_range()).fold(1, i32::max);
    let targets: Vec<[i32; 3]> = pois.iter().map(|p| p.1).collect();
    let path = goals::nav(m, |n, m| n.create_path_to_any(m, cx, &targets, reach))?;
    path.reached.then_some(path.target)
}

// ----- sensors -----

/// `NearestBedSensor`: for babies, the nearest bed they can get to (NEAREST_BED). Beds it
/// could not reach are left alone for two seconds.
#[derive(Default)]
pub struct NearestBed {
    cache: BTreeMap<[i32; 3], i64>,
    tried: i32,
    last_update: i64,
}

impl Sense for NearestBed {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestBed]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !m.is_baby() {
            return;
        }
        self.tried = 0;
        self.last_update = cx.tick as i64 + m.rng.int(20) as i64;
        let mut pois = Vec::new();
        for r in cx.poi.in_range(|k| k == Kind::Home, m.block_pos(), 48, Occupancy::Any) {
            if self.cache.contains_key(&r.pos) {
                continue;
            }
            self.tried += 1;
            if self.tried >= 5 {
                continue;
            }
            self.cache.insert(r.pos, self.last_update + 40);
            pois.push((r.kind, r.pos));
        }
        match path_to_pois(m, cx, &pois) {
            Some(t) if cx.poi.kind_at(t).is_some() => m.ai.mind.set(Mem::NearestBed, Val::Pos(t)),
            Some(_) => {}
            None if self.tried < 5 => {
                let last = self.last_update;
                self.cache.retain(|_, v| *v >= last);
            }
            None => {}
        }
    }
}

/// `VillagerHostilesSensor`: the nearest monster in sight close enough to frighten
/// (NEAREST_HOSTILE).
pub struct Hostiles;

/// `VillagerHostilesSensor.ACCEPTABLE_DISTANCE_FROM_HOSTILES`.
fn fear_distance(t: u16) -> Option<f64> {
    Some(match t {
        ty::DROWNED | ty::FROSTBITE | ty::HUSK | ty::VEX | ty::ZOMBIE | ty::ZOMBIE_VILLAGER => 8.0,
        ty::EVOKER | ty::ILLUSIONER | ty::RAVAGER => 12.0,
        ty::PILLAGER => 15.0,
        ty::VINDICATOR | ty::ZOGLIN => 10.0,
        _ => return None,
    })
}

impl Sense for Hostiles {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestHostile]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let found = sense::find_closest(m, cx, |m, e| fear_distance(e.ty).is_some_and(|d| m.dist_sqr(e.pos) <= d * d));
        m.ai.mind.set_opt(Mem::NearestHostile, found.map(Val::Entity));
    }
}

/// `VillagerBabiesSensor`: the baby villagers in sight.
pub struct Babies;

impl Sense for Babies {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::VisibleVillagerBabies]
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let found = sense::find_all(m, cx, |_, e| is_villager(e) && e.has(Ent::BABY));
        m.ai.mind.set(Mem::VisibleVillagerBabies, Val::Entities(found));
    }
}

/// `SecondaryPoiSensor`: the blocks around that its profession also works at (farmland
/// for farmers), every two seconds.
pub struct SecondaryPois;

impl Sense for SecondaryPois {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::SecondaryJobSite]
    }
    fn scan_rate(&self) -> i32 {
        40
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let mut found = Vec::new();
        if profession(m) == villager::FARMER {
            let reg = registry();
            let c = m.block_pos();
            for x in -4..=4 {
                for y in -2..=2 {
                    for z in -4..=4 {
                        let p = [c[0] + x, c[1] + y, c[2] + z];
                        if reg.block_of(cx.view.block(p[0], p[1], p[2])).name == "farmland" {
                            found.push(p);
                        }
                    }
                }
            }
        }
        if found.is_empty() { m.ai.mind.erase(Mem::SecondaryJobSite) } else { m.ai.mind.set(Mem::SecondaryJobSite, Val::Blocks(found)) }
    }
}

/// `GolemSensor`: an iron golem among the living around it is remembered for 30 seconds
/// (villagers then do not summon another).
pub struct GolemDetected;

impl Sense for GolemDetected {
    fn requires(&self) -> &'static [Mem] {
        &[Mem::NearestLivingEntities, Mem::GolemDetectedRecently]
    }
    fn scan_rate(&self) -> i32 {
        200
    }
    fn sense(&mut self, m: &mut Mob, cx: &mut Cx) {
        let seen = m.ai.mind.entities(Mem::NearestLivingEntities).iter().any(|&id| cx.scene.get(id).is_some_and(|e| e.ty == ty::IRON_GOLEM));
        if seen {
            m.ai.mind.set_for(Mem::GolemDetectedRecently, Val::Bool(true), 599);
        }
    }
}

// ----- claiming places -----

/// `AcquirePoi.JitteredLinearRetry`: a place it could not get to is tried again later,
/// a little later each time.
struct Retry {
    prev: i64,
    next: i64,
    delay: i32,
}

impl Retry {
    fn new(m: &mut Mob, now: i64) -> Retry {
        let mut r = Retry { prev: 0, next: 0, delay: 0 };
        r.mark(m, now);
        r
    }
    fn mark(&mut self, m: &mut Mob, now: i64) {
        self.prev = now;
        self.delay = (self.delay + m.rng.int(40) + 40).min(400);
        self.next = now + self.delay as i64;
    }
    fn still_valid(&self, now: i64) -> bool {
        now - self.prev < 400
    }
    fn should_retry(&self, now: i64) -> bool {
        now >= self.next
    }
}

/// `AcquirePoi.create`: about once a second, of the five nearest free places (within 48
/// blocks) of the kinds `test(kind, profession)` accepts, claim the one it finds a way to
/// and remember it in `mem`. With `validate` that memory must be empty too.
pub fn acquire_poi(
    test: fn(Kind, i32) -> bool,
    validate: Option<Mem>,
    mem: Mem,
    only_if_adult: bool,
    event: Option<u8>,
    valid: fn(&Cx, [i32; 3]) -> bool,
) -> Box<dyn Task> {
    let mut next_start = 0i64;
    let mut cache: BTreeMap<[i32; 3], Retry> = BTreeMap::new();
    let mut conds = vec![(mem, Absent)];
    if let Some(v) = validate {
        conds.push((v, Absent));
    }
    one_shot(&conds, move |m, cx| {
        if only_if_adult && m.is_baby() {
            return false;
        }
        let now = cx.tick as i64;
        if next_start == 0 {
            next_start = now + m.rng.int(20) as i64;
            return false;
        }
        if now < next_start {
            return false;
        }
        next_start = now + 20 + m.rng.int(20) as i64;
        cache.retain(|_, r| r.still_valid(now));
        let prof = profession(m);
        let center = m.block_pos();
        // Vanilla sorts the whole stream, so the retry test meets every place in range.
        let mut found: Vec<(Kind, [i32; 3])> = Vec::new();
        for r in cx.poi.in_range(move |k| test(k, prof), center, 48, Occupancy::HasSpace) {
            let ok = match cache.get_mut(&r.pos) {
                None => true,
                Some(retry) if !retry.should_retry(now) => false,
                Some(retry) => {
                    retry.mark(m, now);
                    true
                }
            };
            if ok {
                found.push((r.kind, r.pos));
            }
        }
        found.sort_by_key(|p| dist_sqr(p.1, center));
        found.truncate(5);
        found.retain(|p| valid(cx, p.1));
        match path_to_pois(m, cx, &found) {
            Some(target) => {
                if cx.poi.kind_at(target).is_some() {
                    cx.push(Action::TakePoi { id: m.id, pos: target, test, arg: prof, mem, event });
                    cache.clear();
                }
            }
            None => {
                for p in &found {
                    if !cache.contains_key(&p.1) {
                        let r = Retry::new(m, now);
                        cache.insert(p.1, r);
                    }
                }
            }
        }
        true
    })
}

fn any_place(_: &Cx, _: [i32; 3]) -> bool {
    true
}

/// `VillagerGoalPackages.validateBedPoi`: a bed villagers sleep in that nobody is in.
fn bed_free(cx: &Cx, p: [i32; 3]) -> bool {
    block_in(cx, &CAN_SLEEP_ON, p) && !bed_occupied(cx, p)
}

/// `ValidateNearbyPoi.create`: within 16 blocks, forget a claimed place that is gone (or
/// no longer of a kind it takes), and a bed someone else now sleeps in (giving that claim
/// back unless a villager sleeps there).
pub fn validate_nearby_poi(test: fn(Kind, i32) -> bool, mem: Mem) -> Box<dyn Task> {
    one_shot(&[(mem, Present)], move |m, cx| {
        let Some((dim, p)) = global(m, mem) else { return false };
        if !here(cx, &dim) || !closer_to_center(p, m.pos, 16.0) {
            return false;
        }
        let prof = profession(m);
        if !cx.poi.exists(p, |k| test(k, prof)) {
            m.ai.mind.erase(mem);
        } else if block_in(cx, &CAN_SLEEP_ON, p) && bed_occupied(cx, p) && !sleeping(m) {
            m.ai.mind.erase(mem);
            let area = Aabb { min: [p[0] as f64, p[1] as f64, p[2] as f64], max: [p[0] as f64 + 1.0, p[1] as f64 + 1.0, p[2] as f64 + 1.0] };
            let villager_asleep = cx.scene.near(&area).any(|e| is_villager(e) && e.has(Ent::SLEEPING) && e.bb.intersects(&area));
            if !villager_asleep {
                cx.push(Action::ReleasePoi { dim, pos: p, test: |_, _| true, arg: 0 });
            }
        }
        true
    })
}

/// `AssignProfessionFromJobSite`: within two blocks of the job block it is heading for,
/// that becomes its job site; one without a profession takes the profession of the block.
fn assign_profession_from_job_site() -> Box<dyn Task> {
    one_shot(&[(Mem::PotentialJobSite, Present), (Mem::JobSite, Registered)], |m, cx| {
        let Some((dim, p)) = global(m, Mem::PotentialJobSite) else { return false };
        if !closer_to_center(p, m.pos, 2.0) {
            return false;
        }
        m.ai.mind.erase(Mem::PotentialJobSite);
        m.ai.mind.set(Mem::JobSite, Val::Global(dim.clone(), p));
        cx.push(Action::EntityEvent { id: m.id, event: 14 });
        if profession(m) != villager::NONE {
            return true;
        }
        // The kind is read in the block's own dimension; one in another is not known here.
        if let Some(prof) = here(cx, &dim).then(|| cx.poi.kind_at(p)).flatten().and_then(villager::profession_for) {
            villager::set_profession(m, prof);
            villager::refresh_brain_later(m);
        }
        true
    })
}

/// `ResetProfession`: without a job site, one that never traded loses its profession.
fn reset_profession() -> Box<dyn Task> {
    one_shot(&[(Mem::JobSite, Absent)], |m, _cx| {
        let d = villager::get(m);
        let can_be_fired = d.profession != villager::NONE && d.profession != villager::NITWIT;
        if can_be_fired && villager::xp(m) == 0 && d.level <= 1 {
            villager::set_profession(m, villager::NONE);
            villager::refresh_brain_later(m);
            return true;
        }
        false
    })
}

/// `GoToPotentialJobSite`: walk to the job block it claimed, for at most a minute, while
/// idle, working or playing. Ending, it gives the claim back.
struct GoToPotentialJobSite {
    speed: f32,
}

impl Run for GoToPotentialJobSite {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::PotentialJobSite, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (1200, 1200)
    }
    fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.ai.mind.activity().is_none_or(|a| matches!(a, Activity::Idle | Activity::Work | Activity::Play))
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        m.ai.mind.has(Mem::PotentialJobSite)
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if let Some((_, p)) = global(m, Mem::PotentialJobSite) {
            tasks::set_walk_and_look(m, Tracker::block(p), self.speed, 1);
        }
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some((dim, p)) = global(m, Mem::PotentialJobSite) {
            cx.push(Action::ReleasePoi { dim, pos: p, test: |_, _| true, arg: 0 });
        }
        m.ai.mind.erase(Mem::PotentialJobSite);
    }
}

/// `YieldJobSite`: one without a profession gives the job block it is heading for to a
/// villager nearby whose profession works there and who can get to it (or already works
/// there).
fn yield_job_site(speed: f32) -> Box<dyn Task> {
    let conds = [
        (Mem::PotentialJobSite, Present),
        (Mem::JobSite, Absent),
        (Mem::NearestLivingEntities, Present),
        (Mem::WalkTarget, Registered),
        (Mem::LookTarget, Registered),
    ];
    one_shot(&conds, move |m, cx| {
        if m.is_baby() || profession(m) != villager::NONE {
            return false;
        }
        let Some((dim, p)) = global(m, Mem::PotentialJobSite) else { return false };
        let Some(kind) = cx.poi.kind_at(p) else { return true };
        let near: Vec<i32> = m.ai.mind.entities(Mem::NearestLivingEntities).to_vec();
        let taker = near.into_iter().find(|&id| {
            let (Some(e), Some(v)) = (cx.scene.get(id), cx.scene.villager(id)) else { return false };
            if id == m.id || !e.alive() || v.potential_job_site || !villager::holds(kind, v.profession) {
                return false;
            }
            match &v.job_site {
                None => m.ai.nav.other_can_reach(m, cx, e, p, kind.valid_range()),
                Some((_, at)) => *at == p,
            }
        });
        if let Some(id) = taker {
            m.ai.mind.erase(Mem::WalkTarget);
            m.ai.mind.erase(Mem::LookTarget);
            m.ai.mind.erase(Mem::PotentialJobSite);
            if cx.scene.villager(id).is_some_and(|v| v.job_site.is_none()) {
                let t = Tracker::block(p);
                cx.push(Action::Remember { id, mem: Mem::LookTarget, val: Some(Val::Look(t)), ttl: None });
                cx.push(Action::Remember { id, mem: Mem::WalkTarget, val: Some(Val::Walk(WalkTarget::new(t, speed, 1))), ttl: None });
                cx.push(Action::Remember { id, mem: Mem::PotentialJobSite, val: Some(Val::Global(dim, p)), ttl: None });
            }
        }
        true
    })
}

/// `PoiCompetitorScan`: of villagers around holding the same job site, the one with more
/// experience keeps it. Vanilla goes one villager at a time and a tie goes to the other
/// one; here every villager sees the others as the tick began, so a tie goes to the one
/// that ticks later (the higher id), which is who keeps it in vanilla too.
fn poi_competitor_scan() -> Box<dyn Task> {
    one_shot(&[(Mem::JobSite, Present), (Mem::NearestLivingEntities, Present)], |m, cx| {
        let Some((dim, p)) = global(m, Mem::JobSite) else { return true };
        let Some(kind) = cx.poi.kind_at(p) else { return true };
        let near: Vec<i32> = m.ai.mind.entities(Mem::NearestLivingEntities).to_vec();
        let mut winner = (m.id, villager::xp(m));
        for id in near {
            let (Some(e), Some(v)) = (cx.scene.get(id), cx.scene.villager(id)) else { continue };
            let same = v.job_site.as_ref().is_some_and(|(d, at)| **d == *dim && *at == p);
            if id == m.id || !e.alive() || !same || !villager::holds(kind, v.profession) {
                continue;
            }
            let first_wins = winner.1 > v.xp || (winner.1 == v.xp && winner.0 > id);
            let loser = if first_wins { id } else { std::mem::replace(&mut winner, (id, v.xp)).0 };
            if loser == m.id {
                m.ai.mind.erase(Mem::JobSite);
            } else {
                cx.push(Action::Remember { id: loser, mem: Mem::JobSite, val: None, ttl: None });
            }
        }
        true
    })
}

// ----- panic -----

fn scared(m: &Mob) -> bool {
    m.ai.mind.has(Mem::HurtBy) || m.ai.mind.has(Mem::NearestHostile)
}

/// `VillagerPanicTrigger`: hurt or near a monster, it drops what it was doing and panics.
struct PanicTrigger;

impl Run for PanicTrigger {
    fn conds(&self) -> &[(Mem, Status)] {
        &[]
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if scared(m) {
            if !m.ai.mind.is_active(Activity::Panic) {
                for k in [Mem::Path, Mem::WalkTarget, Mem::LookTarget, Mem::BreedTarget, Mem::InteractionTarget] {
                    m.ai.mind.erase(k);
                }
            }
            m.ai.mind.set_activity_if_possible(Activity::Panic);
        }
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        scared(m)
    }
    /// Every five seconds of game time it calls for an iron golem (three villagers must
    /// want one).
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if cx.tick % 100 == 0 {
            cx.push(Action::SummonGolem { villager: m.id, needed: 3 });
        }
    }
}

/// `VillagerCalmDown`: no longer hurt, no monster near and its attacker 6 blocks away, it
/// forgets the attack and goes back to its schedule.
fn calm_down() -> Box<dyn Task> {
    one_shot(&[(Mem::HurtBy, Registered), (Mem::HurtByEntity, Registered), (Mem::NearestHostile, Registered)], |m, cx| {
        let attacker_near = m.ai.mind.entity(Mem::HurtByEntity).and_then(|id| cx.scene.get(id)).is_some_and(|e| e.dist_sqr(m.pos) <= 36.0);
        if !scared(m) && !attacker_near {
            m.ai.mind.erase(Mem::HurtBy);
            m.ai.mind.erase(Mem::HurtByEntity);
            villager::update_activity_from_schedule(m, cx);
        }
        true
    })
}

// ----- walking -----

/// `UpdateActivityFromSchedule`.
fn follow_schedule() -> Box<dyn Task> {
    one_shot(&[], |m, cx| {
        villager::update_activity_from_schedule(m, cx);
        true
    })
}

/// `Swim`: keep its head above water (and lava).
fn swim(chance: f32) -> Box<dyn Task> {
    struct Swim(f32);
    impl Run for Swim {
        fn conds(&self) -> &[(Mem, Status)] {
            &[]
        }
        fn can_start(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
            (m.in_water() && m.water.height > m.fluid_jump_threshold()) || m.in_lava()
        }
        fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
            self.can_start(m, cx)
        }
        fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
            if m.rng.float() < self.0 {
                m.ai.jump.jump();
            }
        }
    }
    timed(Swim(chance))
}

/// `SetWalkTargetFromBlockMemory.create`: walk to the remembered place, by way of spots
/// towards it when it is more than `too_far` blocks off. Unreachable for too long, out of
/// this dimension or nowhere to step towards it, the claim goes.
fn walk_to_block_memory(mem: Mem, speed: f32, close_enough: i32, too_far: i32, too_long: i64) -> Box<dyn Task> {
    one_shot(&[(Mem::CantReachWalkTargetSince, Registered), (Mem::WalkTarget, Absent), (mem, Present)], move |m, cx| {
        let Some((dim, p)) = global(m, mem) else { return false };
        let now = cx.tick as i64;
        let fresh = m.ai.mind.long(Mem::CantReachWalkTargetSince).is_none_or(|since| now - since <= too_long);
        if here(cx, &dim) && fresh {
            let at = m.block_pos();
            if manhattan(p, at) > too_far {
                let mut towards = None;
                for tries in 1..=1000 {
                    let step = pos::default_towards(m, cx, 15, 7, bottom_center(p), FRAC_PI_2);
                    if tries == 1000 {
                        villager::release_poi(m, cx, mem);
                        m.ai.mind.erase(mem);
                        m.ai.mind.set(Mem::CantReachWalkTargetSince, Val::Long(now));
                        return true;
                    }
                    if let Some(s) = step.filter(|s| manhattan(block_of(*s), at) <= too_far) {
                        towards = Some(s);
                        break;
                    }
                }
                if let Some(s) = towards {
                    m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::point(s, speed, close_enough)));
                }
            } else if manhattan(p, at) > close_enough {
                m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::block(p), speed, close_enough)));
            }
        } else {
            villager::release_poi(m, cx, mem);
            m.ai.mind.erase(mem);
            m.ai.mind.set(Mem::CantReachWalkTargetSince, Val::Long(now));
        }
        true
    })
}

/// `BehaviorUtils.findSectionClosestToVillage`: of the sections within `radius`, the one
/// nearest a village if nearer than this one (x first, then y, then z; the first of equals).
pub(crate) fn section_closest_to_village(cx: &Cx, center: [i32; 3], radius: i32) -> [i32; 3] {
    let here = cx.poi.sections_to_village(center);
    let mut best: Option<([i32; 3], i32)> = None;
    for z in -radius..=radius {
        for y in -radius..=radius {
            for x in -radius..=radius {
                let s = [center[0] + x, center[1] + y, center[2] + z];
                let d = cx.poi.sections_to_village(s);
                if d < here && best.is_none_or(|b| d < b.1) {
                    best = Some((s, d));
                }
            }
        }
    }
    best.map_or(center, |b| b.0)
}

/// `VillageBoundRandomStroll.create`: a random stroll that stays in the village, or heads
/// for it from outside.
fn village_bound_stroll(speed: f32, h: i32, v: i32) -> Box<dyn Task> {
    one_shot(&[(Mem::WalkTarget, Absent)], move |m, cx| {
        let at = m.block_pos();
        let to = if cx.poi.is_village(at) {
            pos::land_pos(m, cx, h, v)
        } else {
            let s = section(at);
            let best = section_closest_to_village(cx, s, 2);
            if best != s {
                let center = [best[0] * 16 + 8, best[1] * 16 + 8, best[2] * 16 + 8];
                pos::default_towards(m, cx, h, v, bottom_center(center), FRAC_PI_2)
            } else {
                pos::land_pos(m, cx, h, v)
            }
        };
        m.ai.mind.set_opt(Mem::WalkTarget, to.map(|p| Val::Walk(WalkTarget::point(p, speed, 0))));
        true
    })
}

/// `StrollToPoiList.create`: near its job site, now and then walk to one of the blocks of
/// the list memory (a farmer to its farmland).
fn stroll_to_poi_list(list: Mem, speed: f32, close_enough: i32, max_dist: i32, stay_close_to: Mem) -> Box<dyn Task> {
    let mut next_ok = 0i64;
    one_shot(&[(Mem::WalkTarget, Registered), (list, Present), (stay_close_to, Present)], move |m, cx| {
        let blocks = match m.ai.mind.get(list) {
            Some(Val::Blocks(b)) if !b.is_empty() => b.clone(),
            _ => return false,
        };
        let target = blocks[m.rng.int(blocks.len() as i32) as usize];
        let Some((_, keep)) = global(m, stay_close_to) else { return false };
        if !closer_to_center(keep, m.pos, max_dist as f64) {
            return false;
        }
        let now = cx.tick as i64;
        if now > next_ok {
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::block(target), speed, close_enough)));
            next_ok = now + 100;
        }
        true
    })
}

/// `WorkAtPoi`: at its job block, every 15 seconds or so, work there for a while (look at
/// it, make the work sound).
struct WorkAtPoi {
    last_check: i64,
    /// `WorkAtComposter` (farmers): bake bread and compost seeds at each visit.
    composter: bool,
}

fn at_job_site(m: &Mob, cx: &Cx) -> bool {
    global(m, Mem::JobSite).is_some_and(|(d, p)| here(cx, &d) && closer_to_center(p, m.pos, 1.73))
}

impl Run for WorkAtPoi {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::JobSite, Present), (Mem::LookTarget, Registered)]
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let now = cx.tick as i64;
        if now - self.last_check < 300 || m.rng.int(2) != 0 {
            return false;
        }
        self.last_check = now;
        at_job_site(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        // LAST_WORKED_AT_POI: no 26.4 villager behaviour asks for it, so vanilla never keeps it.
        m.ai.mind.set(Mem::LastWorkedAtPoi, Val::Long(cx.tick as i64));
        if let Some((_, p)) = global(m, Mem::JobSite) {
            m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::block(p)));
        }
        villager::play_work_sound(m, cx);
        if self.composter {
            use_composter(m, cx);
        }
        if villager::should_restock(m, cx) {
            villager::restock(m, cx);
        }
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        at_job_site(m, cx)
    }
}

// ----- trading -----

/// The player trading with the villager, if they are in this world.
fn trading_player<'a>(m: &Mob, cx: &'a Cx) -> Option<&'a Ent> {
    villager::trading(m).and_then(|id| cx.scene.get(id))
}

/// `LookAndFollowTradingPlayerSink`: while someone trades with it (within four blocks, and
/// it is not in water or just hurt), a villager looks at them and walks to two blocks off.
struct FollowTradingPlayer {
    speed: f32,
}

impl FollowTradingPlayer {
    fn ok(m: &Mob, cx: &Cx) -> bool {
        m.alive() && !m.in_water() && m.hurt_time == 0 && trading_player(m, cx).is_some_and(|p| m.dist_sqr(p.pos) <= 16.0)
    }
    fn follow(&self, m: &mut Mob, cx: &Cx) {
        let Some(p) = trading_player(m, cx) else { return };
        m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::entity(p, false), self.speed, 2)));
        m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::entity(p, true)));
    }
}

impl Run for FollowTradingPlayer {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::WalkTarget, Registered), (Mem::LookTarget, Registered)]
    }
    fn duration(&self) -> (i32, i32) {
        (i32::MAX, i32::MAX)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::ok(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::ok(m, cx)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.follow(m, cx);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.follow(m, cx);
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.erase(Mem::WalkTarget);
        m.ai.mind.erase(Mem::LookTarget);
    }
    fn times_out(&self) -> bool {
        false
    }
}

/// `ShowTradesToPlayer(400, 1600)`: a grown villager looks at the player it is interested
/// in and, when that player holds something one of its offers asks for, holds up what
/// those offers sell, a new one every two seconds (looking for up to 45 seconds; without
/// anything to show, two at most).
struct ShowTrades {
    /// The item the player held when last looked at (`isSameItem` compares items only).
    player_item: Option<u16>,
    display: Vec<ItemStack>,
    cycle: i32,
    index: usize,
    look_time: i32,
}

impl ShowTrades {
    fn target<'a>(m: &Mob, cx: &'a Cx) -> Option<&'a Ent> {
        m.ai.mind.entity(Mem::InteractionTarget).and_then(|id| cx.scene.get(id))
    }
    fn ok(m: &Mob, cx: &Cx) -> bool {
        Self::target(m, cx).is_some_and(|t| t.player && m.alive() && t.alive() && !m.is_baby() && m.dist_sqr(t.pos) <= 17.0)
    }
    /// `lookAtTarget`.
    fn look(m: &mut Mob, cx: &Cx) -> Option<u16> {
        let t = Self::target(m, cx)?;
        tasks::look_at_entity(m, t);
        Some(t.hands[0])
    }
    fn hold(m: &mut Mob, item: ItemStack, drop_chance: f32) {
        m.set_item(crate::game::mob::slot::MAINHAND, item);
        m.drop_chances[crate::game::mob::slot::MAINHAND] = drop_chance;
    }
}

impl Run for ShowTrades {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::InteractionTarget, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (400, 1600)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::ok(m, cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::ok(m, cx) && self.look_time > 0
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        Self::look(m, cx);
        self.cycle = 0;
        self.index = 0;
        self.look_time = 40;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let held = Self::look(m, cx).unwrap_or(0);
        // `findItemsToDisplay`: the player took something else in hand.
        if self.player_item != Some(held) {
            self.player_item = Some(held);
            self.display.clear();
            if held != 0 {
                for o in villager::offers(m) {
                    if !o.out_of_stock() && (o.cost_a().id == held || o.cost_b().id == held) {
                        self.display.push(o.sell.clone());
                    }
                }
                if let Some(first) = self.display.first().cloned() {
                    self.look_time = 900;
                    Self::hold(m, first, 0.0);
                }
            }
        }
        if self.display.is_empty() {
            Self::hold(m, ItemStack::EMPTY, 0.085);
            self.look_time = self.look_time.min(40);
        } else if self.display.len() >= 2 {
            self.cycle += 1;
            if self.cycle >= 40 {
                self.index = (self.index + 1) % self.display.len();
                self.cycle = 0;
                Self::hold(m, self.display[self.index].clone(), 0.0);
            }
        }
        self.look_time -= 1;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.erase(Mem::InteractionTarget);
        Self::hold(m, ItemStack::EMPTY, 0.085);
        self.player_item = None;
    }
}

fn show_trades() -> Box<dyn Task> {
    timed(ShowTrades { player_item: None, display: Vec::new(), cycle: 0, index: 0, look_time: 0 })
}

// ----- farming -----

static PLANTABLE: ItemTag = ItemTag::new("villager_plantable_seeds");

fn item_named(name: &str) -> ItemStack {
    crate::data::items::item_id(name).map_or(ItemStack::EMPTY, |id| ItemStack::new(id, 1))
}

fn count_item(inv: &[ItemStack], name: &str) -> i32 {
    inv.iter().filter(|i| !i.is_empty() && i.info().name == name).map(|i| i.count as i32).sum()
}

/// `SimpleContainer.removeItemType`: from the last slot back.
fn remove_item_type(inv: &mut [ItemStack], name: &str, mut n: i32) {
    for i in inv.iter_mut().rev() {
        if n <= 0 {
            return;
        }
        if !i.is_empty() && i.info().name == name {
            let k = n.min(i.count as i32);
            i.shrink(k as u8);
            n -= k;
        }
    }
}

/// `WorkAtComposter.useWorkstation`: at a composter, bake bread and compost seeds.
fn use_composter(m: &mut Mob, cx: &mut Cx) {
    let Some((dim, site)) = global(m, Mem::JobSite) else { return };
    if !here(cx, &dim) || registry().block_of(cx.view.block(site[0], site[1], site[2])).name != "composter" {
        return;
    }
    make_bread(m, cx);
    cx.push(Action::Compost { id: m.id, pos: site });
}

/// `WorkAtComposter.makeBread`: up to three bread from its wheat while it carries 36 or
/// fewer; bread that does not fit drops at its feet.
fn make_bread(m: &mut Mob, cx: &mut Cx) {
    let at = [m.pos[0], m.pos[1] + 0.5, m.pos[2]];
    let inv = &mut villager::st(m).inventory;
    if count_item(inv, "bread") > 36 {
        return;
    }
    let n = (count_item(inv, "wheat") / 3).min(3);
    if n == 0 {
        return;
    }
    remove_item_type(inv, "wheat", n * 3);
    let left = villager::add(inv, item_named("bread").with_count(n as u8));
    if !left.is_empty() {
        cx.push(Action::DropItem { pos: at, stack: left, vel: None });
    }
}

/// `CropBlock.isMaxAge` for crop blocks (wheat, carrots, potatoes, beetroots, torchflower
/// crops); None for anything else. A torchflower crop is never ripe (its last age is the
/// flower itself).
fn crop_ripe(state: u16) -> Option<bool> {
    let max = match crate::data::items::block_extra(registry().block_index(state)).class {
        "CropBlock" | "CarrotBlock" | "PotatoBlock" => 7,
        "BeetrootBlock" => 3,
        "TorchflowerCropBlock" => 2,
        _ => return None,
    };
    let age: i32 = registry().prop(state, "age").and_then(|a| a.parse().ok()).unwrap_or(0);
    Some(age >= max)
}

fn farmland(state: u16) -> bool {
    registry().block_of(state).name == "farmland"
}

/// `HarvestFarmland`: a farmer (where mobs may change blocks) with farmland to tend walks
/// to a block over farmland around it, breaks the crop there when ripe and plants seeds
/// from its inventory on bare farmland, then moves on to the next.
struct HarvestFarmland {
    target: Option<[i32; 3]>,
    next_ok_start: i64,
    worked: i32,
    around: Vec<[i32; 3]>,
}

impl HarvestFarmland {
    fn valid(cx: &Cx, p: [i32; 3]) -> bool {
        let s = cx.view.block(p[0], p[1], p[2]);
        crop_ripe(s) == Some(true) || (crate::data::behavior::air(s) && farmland(cx.view.block(p[0], p[1] - 1, p[2])))
    }
    fn pick(&mut self, m: &mut Mob) -> Option<[i32; 3]> {
        (!self.around.is_empty()).then(|| self.around[m.rng.int(self.around.len() as i32) as usize])
    }
    fn aim(m: &mut Mob, p: [i32; 3]) {
        m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::block(p)));
        m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::block(p), 0.5, 1)));
    }
    /// The planting part of `tick`: the first plantable seeds in its inventory.
    fn plant(m: &mut Mob, cx: &mut Cx, p: [i32; 3]) {
        let id = m.id;
        let inv = &mut villager::st(m).inventory;
        let Some(slot) = inv.iter().position(|i| !i.is_empty() && PLANTABLE.has(i.id) && i.info().class == "BlockItem") else { return };
        let state = inv[slot].info().block;
        inv[slot].shrink(1);
        cx.push(Action::Plant { by: id, pos: p, state });
    }
}

impl Run for HarvestFarmland {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::LookTarget, Absent), (Mem::WalkTarget, Absent), (Mem::SecondaryJobSite, Present)]
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !cx.mob_griefing || profession(m) != villager::FARMER {
            return false;
        }
        let at = m.block_pos();
        self.around.clear();
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let p = [at[0] + x, at[1] + y, at[2] + z];
                    if Self::valid(cx, p) {
                        self.around.push(p);
                    }
                }
            }
        }
        self.target = self.pick(m);
        self.target.is_some()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        if let Some(p) = self.target.filter(|_| cx.tick as i64 > self.next_ok_start) {
            Self::aim(m, p);
        }
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        self.worked < 200
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if self.target.is_some_and(|p| !closer_to_center(p, m.pos, 1.0)) {
            return;
        }
        let now = cx.tick as i64;
        if let Some(p) = self.target.filter(|_| now > self.next_ok_start) {
            let state = cx.view.block(p[0], p[1], p[2]);
            let ripe = crop_ripe(state);
            if ripe == Some(true) {
                cx.push(Action::DestroyBlock { pos: p, drop: true, by: m.id });
            }
            // The block as it was before any harvest this tick: bare farmland is planted
            // the tick after.
            let seeds = villager::state(m).is_some_and(|s| s.inventory.iter().any(|i| !i.is_empty() && PLANTABLE.has(i.id)));
            if crate::data::behavior::air(state) && farmland(cx.view.block(p[0], p[1] - 1, p[2])) && seeds {
                Self::plant(m, cx, p);
            }
            if ripe == Some(false) {
                self.around.retain(|&q| q != p);
                self.target = self.pick(m);
                if let Some(q) = self.target {
                    self.next_ok_start = now + 20;
                    Self::aim(m, q);
                }
            }
        }
        self.worked += 1;
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        m.ai.mind.erase(Mem::LookTarget);
        m.ai.mind.erase(Mem::WalkTarget);
        self.worked = 0;
        self.next_ok_start = cx.tick as i64 + 40;
    }
}

/// `UseBonemeal`: every half second, at least eight seconds after its last session, a
/// villager carrying bone meal picks a growing crop around it, holds bone meal and uses it
/// on the crop (and the next one, two seconds later) for up to 80 ticks at the crop.
struct UseBonemeal {
    next_cycle: i64,
    last_session: i64,
    worked: i32,
    crop: Option<[i32; 3]>,
}

impl UseBonemeal {
    /// `pickNextTarget`: one of the growing crops around it, each as likely (reservoir
    /// sampling with its own random).
    fn pick(m: &mut Mob, cx: &Cx) -> Option<[i32; 3]> {
        let at = m.block_pos();
        let mut found = None;
        let mut count = 0;
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let p = [at[0] + x, at[1] + y, at[2] + z];
                    if crop_ripe(cx.view.block(p[0], p[1], p[2])) == Some(false) {
                        count += 1;
                        if m.rng.int(count) == 0 {
                            found = Some(p);
                        }
                    }
                }
            }
        }
        found
    }
    fn aim(&self, m: &mut Mob) {
        if let Some(p) = self.crop {
            m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::block(p)));
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::block(p), 0.5, 1)));
        }
    }
}

impl Run for UseBonemeal {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::LookTarget, Absent), (Mem::WalkTarget, Absent)]
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let age = m.age as i64;
        if age % 10 != 0 || (self.last_session != 0 && self.last_session + 160 > age) {
            return false;
        }
        if villager::state(m).is_none_or(|s| count_item(&s.inventory, "bone_meal") <= 0) {
            return false;
        }
        self.crop = Self::pick(m, cx);
        self.crop.is_some()
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        self.worked < 80 && self.crop.is_some()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.aim(m);
        m.set_item(crate::game::mob::slot::MAINHAND, item_named("bone_meal"));
        self.next_cycle = cx.tick as i64;
        self.worked = 0;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(p) = self.crop else { return };
        let now = cx.tick as i64;
        if now < self.next_cycle || !closer_to_center(p, m.pos, 1.0) {
            return;
        }
        let inv = &mut villager::st(m).inventory;
        // `BoneMealItem.growCrop` takes the item whenever the crop can still grow.
        if let Some(i) = inv.iter().position(|i| !i.is_empty() && i.info().name == "bone_meal") {
            if crop_ripe(cx.view.block(p[0], p[1], p[2])) == Some(false) {
                inv[i].shrink(1);
                cx.push(Action::GrowCrop { pos: p });
                self.crop = Self::pick(m, cx);
                self.aim(m);
                self.next_cycle = now + 40;
            }
        }
        self.worked += 1;
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.set_item(crate::game::mob::slot::MAINHAND, ItemStack::EMPTY);
        self.last_session = m.age as i64;
    }
}

/// `InsideBrownianWalk`: indoors (no sky above), step to a block around it to stand on.
fn inside_brownian_walk(speed: f32) -> Box<dyn Task> {
    one_shot(&[(Mem::WalkTarget, Absent)], move |m, cx| {
        let at = m.block_pos();
        if nav::can_see_sky(cx.view, at) {
            return false;
        }
        let mut around = Vec::with_capacity(27);
        for z in -1..=1 {
            for y in -1..=1 {
                for x in -1..=1 {
                    around.push([at[0] + x, at[1] + y, at[2] + z]);
                }
            }
        }
        for i in (1..around.len()).rev() {
            let j = m.rng.int(i as i32 + 1) as usize;
            around.swap(i, j);
        }
        // Vanilla checks its own box, not the spot's, for room.
        let room = motion::is_free(m, cx.view, &m.bb());
        let target = around.into_iter().find(|&p| !nav::can_see_sky(cx.view, p) && cx.view.loaded(p[0], p[2]) && can_stand_on(cx, p) && room);
        if let Some(p) = target {
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::block(p), speed, 0)));
        }
        true
    })
}

/// `BlockState.entityCanStandOn`: a full top face to stand on.
fn can_stand_on(cx: &Cx, p: [i32; 3]) -> bool {
    let reg = registry();
    let state = cx.view.block(p[0], p[1], p[2]);
    reg.shapes[reg.info(state).shape as usize].iter().any(|b| b[4] >= 1.0 && b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[5] >= 1.0)
}

/// `GoToClosestVillage.create`: outside a village, head for a spot nearer one.
fn go_to_closest_village(speed: f32, close_enough: i32) -> Box<dyn Task> {
    one_shot(&[(Mem::WalkTarget, Absent)], move |m, cx| {
        let at = m.block_pos();
        if cx.poi.is_village(at) {
            return false;
        }
        let sections = cx.poi.sections_to_village(section(at));
        let mut target = None;
        for _ in 0..5 {
            let Some(p) = pos::land_pos_weighted(m, cx, 15, 7, |_, cx, p| -(cx.poi.sections_to_village(section(p)) as f64)) else { continue };
            let d = cx.poi.sections_to_village(section(block_of(p)));
            if d < sections {
                target = Some(p);
                break;
            }
            if d == sections {
                target = Some(p);
            }
        }
        if let Some(p) = target {
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::point(p, speed, close_enough)));
        }
        true
    })
}

/// `SetClosestHomeAsWalkTarget.create`: with no bed of its own, walk to the nearest bed it
/// can get to (beds it could not reach wait two seconds).
fn walk_to_closest_home(speed: f32) -> Box<dyn Task> {
    let mut last_update = 0i64;
    let mut cache: BTreeMap<[i32; 3], i64> = BTreeMap::new();
    one_shot(&[(Mem::WalkTarget, Absent), (Mem::Home, Absent)], move |m, cx| {
        let now = cx.tick as i64;
        if now - last_update < 20 {
            return false;
        }
        let at = m.block_pos();
        let is_home = |k: Kind| k == Kind::Home;
        match cx.poi.find_closest(is_home, |_| true, at, 48, Occupancy::Any) {
            Some(c) if dist_sqr(c, at) > 4 => {}
            _ => return false,
        }
        let mut tried = 0;
        last_update = now + m.rng.int(20) as i64;
        let mut pois = Vec::new();
        for r in cx.poi.in_range(is_home, at, 48, Occupancy::Any) {
            if cache.contains_key(&r.pos) {
                continue;
            }
            tried += 1;
            if tried >= 5 {
                continue;
            }
            cache.insert(r.pos, last_update + 40);
            pois.push((r.kind, r.pos));
        }
        match path_to_pois(m, cx, &pois) {
            Some(t) if cx.poi.kind_at(t).is_some() => {
                m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::block(t), speed, 1)));
            }
            Some(_) => {}
            None if tried < 5 => cache.retain(|_, v| *v >= last_update),
            None => {}
        }
        true
    })
}

/// `SocializeAtBell`: by the bell, now and then go and talk to a villager there.
fn socialize_at_bell() -> Box<dyn Task> {
    let conds = [
        (Mem::WalkTarget, Registered),
        (Mem::LookTarget, Registered),
        (Mem::MeetingPoint, Present),
        (Mem::NearestVisibleLivingEntities, Present),
        (Mem::InteractionTarget, Absent),
    ];
    one_shot(&conds, |m, cx| {
        if m.rng.int(100) != 0 {
            return false;
        }
        let Some((dim, p)) = global(m, Mem::MeetingPoint) else { return false };
        if !here(cx, &dim) || !closer_to_center(p, m.pos, 4.0) || sense::find_closest(m, cx, |_, e| is_villager(e)).is_none() {
            return false;
        }
        let found = sense::find_closest(m, cx, |m, e| is_villager(e) && m.dist_sqr(e.pos) <= 32.0);
        if let Some(e) = found.and_then(|id| cx.scene.get(id)) {
            m.ai.mind.set(Mem::InteractionTarget, Val::Entity(e.id));
            m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::entity(e, true)));
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::entity(e, false), 0.3, 1)));
        }
        true
    })
}

/// `JumpOnBed`: a baby bounces on the bed it knows of, three to six times.
struct JumpOnBed {
    speed: f32,
    bed: Option<[i32; 3]>,
    time_to_reach: i32,
    jumps: i32,
    cooldown: i32,
}

impl JumpOnBed {
    fn on_or_over_bed(m: &Mob, cx: &Cx) -> bool {
        let p = m.block_pos();
        block_in(cx, &CAN_JUMP_ON, p) || block_in(cx, &CAN_JUMP_ON, [p[0], p[1] - 1, p[2]])
    }
}

impl Run for JumpOnBed {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::NearestBed, Present), (Mem::WalkTarget, Absent)]
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        m.is_baby() && (Self::on_or_over_bed(m, cx) || m.ai.mind.pos(Mem::NearestBed).is_some())
    }
    fn times_out(&self) -> bool {
        false
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        if let Some(bed) = m.ai.mind.pos(Mem::NearestBed) {
            self.bed = Some(bed);
            self.time_to_reach = 100;
            self.jumps = 3 + m.rng.int(4);
            self.cooldown = 0;
            m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::block(bed), self.speed, 0)));
        }
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let on = Self::on_or_over_bed(m, cx);
        m.is_baby() && self.bed.is_some_and(|b| block_in(cx, &CAN_JUMP_ON, b)) && !(!on && self.time_to_reach <= 0) && !(on && self.jumps <= 0)
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if !Self::on_or_over_bed(m, cx) {
            self.time_to_reach -= 1;
        } else if self.cooldown > 0 {
            self.cooldown -= 1;
        } else if block_in(cx, &CAN_JUMP_ON, m.block_pos()) {
            m.ai.jump.jump();
            self.jumps -= 1;
            self.cooldown = 5;
        }
    }
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.bed = None;
        self.time_to_reach = 0;
        self.jumps = 0;
        self.cooldown = 0;
    }
}

fn jump_on_bed(speed: f32) -> Box<dyn Task> {
    timed(JumpOnBed { speed, bed: None, time_to_reach: 0, jumps: 0, cooldown: 0 })
}

/// `PlayTagWithOtherKids`: babies chase each other; one being chased runs off.
fn play_tag_with_other_kids() -> Box<dyn Task> {
    let conds = [(Mem::VisibleVillagerBabies, Present), (Mem::WalkTarget, Absent), (Mem::LookTarget, Registered), (Mem::InteractionTarget, Registered)];
    one_shot(&conds, |m, cx| {
        if m.rng.int(10) != 0 {
            return false;
        }
        let friends: Vec<i32> = m.ai.mind.entities(Mem::VisibleVillagerBabies).to_vec();
        let chasing = |id: i32| cx.scene.villager(id).and_then(|v| v.interaction_target);
        if !friends.iter().any(|&f| chasing(f) == Some(m.id)) {
            // How many chase each kid (vanilla counts in a hash map, then sorts by count;
            // here equal counts keep the order they were met in).
            let mut chased: Vec<(i32, i32)> = Vec::new();
            for &f in &friends {
                if let Some(t) = chasing(f) {
                    match chased.iter_mut().find(|c| c.0 == t) {
                        Some(c) => c.1 += 1,
                        None => chased.push((t, 1)),
                    }
                }
            }
            chased.sort_by_key(|c| c.1);
            let kid = chased.iter().find(|c| c.1 > 0 && c.1 <= 5).map(|c| c.0).or_else(|| friends.first().copied());
            if let Some(e) = kid.and_then(|id| cx.scene.get(id)) {
                m.ai.mind.set(Mem::InteractionTarget, Val::Entity(e.id));
                m.ai.mind.set(Mem::LookTarget, Val::Look(Tracker::entity(e, true)));
                m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::entity(e, false), 0.6, 1)));
            }
        } else {
            for _ in 0..10 {
                if let Some(p) = pos::land_pos(m, cx, 20, 8).filter(|p| cx.poi.is_village(block_of(*p))) {
                    m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::point(p, 0.6, 0)));
                    break;
                }
            }
        }
        true
    })
}

// ----- looking around -----

fn category_is(e: &Ent, c: Category) -> bool {
    !e.player && types::get(e.ty).category == c
}

/// `VillagerGoalPackages.getFullLookBehavior`.
fn full_look() -> (i32, Box<dyn Task>) {
    let look = |t: fn(&Ent) -> bool| tasks::look_at_entity_if(t, 8.0);
    (
        5,
        run_one(vec![
            (look(is_cat), 8),
            (look(is_villager), 2),
            (look(is_player), 2),
            (look(|e| category_is(e, Category::Creature)), 1),
            (look(|e| category_is(e, Category::WaterCreature)), 1),
            (look(|e| category_is(e, Category::Axolotls)), 1),
            (look(|e| category_is(e, Category::UndergroundWaterCreature)), 1),
            (look(|e| category_is(e, Category::WaterAmbient)), 1),
            (look(|e| category_is(e, Category::Monster)), 1),
            (do_nothing(30, 60), 2),
        ]),
    )
}

/// `VillagerGoalPackages.getMinimalLookBehavior`.
fn minimal_look() -> (i32, Box<dyn Task>) {
    (5, run_one(vec![(tasks::look_at_entity_if(is_villager, 8.0), 2), (tasks::look_at_entity_if(is_player, 8.0), 2), (do_nothing(30, 60), 8)]))
}

// ----- the packages -----

fn job_site_test(k: Kind, prof: i32) -> bool {
    villager::can_acquire(k, prof)
}

/// `SleepInBed`: by its own bed (within two blocks of it, in this dimension), when the bed
/// is free and it was not woken in the last five seconds, it shuts the doors it came
/// through and lies down. It sleeps while it rests and stays on the bed; getting up, it
/// waits two seconds before it lies down again.
struct SleepInBed {
    next_ok_start: i64,
}

impl Run for SleepInBed {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::Home, Present), (Mem::LastWoken, Registered), (Mem::LastSlept, Registered), (Mem::WalkTarget, Registered), (Mem::CantReachWalkTargetSince, Registered)]
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if m.vehicle.is_some() {
            return false;
        }
        let Some((dim, bed)) = global(m, Mem::Home) else { return false };
        if !here(cx, &dim) {
            return false;
        }
        if let Some(woken) = m.ai.mind.long(Mem::LastWoken) {
            let since = cx.tick as i64 - woken;
            if since > 0 && since < 100 {
                return false;
            }
        }
        closer_to_center(bed, m.pos, 2.0) && block_in(cx, &CAN_SLEEP_ON, bed) && !bed_occupied(cx, bed)
    }
    fn can_continue(&mut self, m: &mut Mob, _cx: &mut Cx) -> bool {
        let Some((_, bed)) = global(m, Mem::Home) else { return false };
        m.ai.mind.is_active(Activity::Rest) && m.pos[1] > bed[1] as f64 + 0.4 && closer_to_center(bed, m.pos, 1.14)
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let now = cx.tick as i64;
        if now <= self.next_ok_start {
            return;
        }
        if let Some((Val::Blocks(mut doors), _)) = m.ai.mind.take(Mem::DoorsToClose) {
            tasks::close_doors_passed(m, cx, None, None, &mut doors);
            m.ai.mind.set(Mem::DoorsToClose, Val::Blocks(doors));
        }
        if let Some((_, bed)) = global(m, Mem::Home) {
            cx.push(Action::StartSleeping { id: m.id, bed });
        }
        m.ai.mind.erase(Mem::WalkTarget);
        m.ai.mind.erase(Mem::CantReachWalkTargetSince);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        if sleeping(m) {
            sleep::wake(m, cx);
            self.next_ok_start = cx.tick as i64 + 40;
        }
    }
    fn times_out(&self) -> bool {
        false
    }
}

/// `WakeUp`: a sleeper that no longer rests gets up.
fn wake_up() -> Box<dyn Task> {
    one_shot(&[], |m, cx| {
        if !m.ai.mind.is_active(Activity::Rest) && sleeping(m) {
            sleep::wake(m, cx);
            true
        } else {
            false
        }
    })
}

/// `getCorePackage`. Not yet: bells in raids, raid status and following a trading
/// player.
pub fn core_package(speed: f32) -> Prio {
    vec![
        (0, swim(0.8)),
        (0, tasks::interact_with_door()),
        (0, tasks::look_at_target_sink(45, 90)),
        (0, timed(PanicTrigger)),
        (0, wake_up()),
        (0, react_to_bell()),
        (0, set_raid_status()),
        (0, validate_nearby_poi(villager::holds, Mem::JobSite)),
        (0, validate_nearby_poi(job_site_test, Mem::PotentialJobSite)),
        (1, tasks::move_to_target_sink()),
        (2, poi_competitor_scan()),
        (3, timed(FollowTradingPlayer { speed })),
        (5, tasks::go_to_wanted_item(|_| true, speed, false, 4)),
        (6, acquire_poi(job_site_test, Some(Mem::JobSite), Mem::PotentialJobSite, true, None, any_place)),
        (7, timed(GoToPotentialJobSite { speed })),
        (8, yield_job_site(speed)),
        (10, acquire_poi(|k, _| k == Kind::Home, None, Mem::Home, false, Some(14), bed_free)),
        (10, acquire_poi(|k, _| k == Kind::Meeting, None, Mem::MeetingPoint, true, Some(14), any_place)),
        (10, assign_profession_from_job_site()),
        (10, reset_profession()),
    ]
}

/// `getWorkPackage`.
pub fn work_package(farmer: bool, speed: f32) -> Prio {
    vec![
        minimal_look(),
        (
            5,
            run_one(vec![
                (timed(WorkAtPoi { last_check: 0, composter: farmer }), 7),
                (tasks::stroll_around_poi(Mem::JobSite, 0.4, 4), 2),
                (tasks::stroll_to_poi(Mem::JobSite, 0.4, 1, 10), 5),
                (stroll_to_poi_list(Mem::SecondaryJobSite, speed, 1, 6, Mem::JobSite), 5),
                (timed(HarvestFarmland { target: None, next_ok_start: 0, worked: 0, around: Vec::new() }), if farmer { 2 } else { 5 }),
                (timed(UseBonemeal { next_cycle: 0, last_session: 0, worked: 0, crop: None }), if farmer { 4 } else { 7 }),
            ]),
        ),
        (10, show_trades()),
        (10, tasks::set_look_and_interact(is_player, 4)),
        (2, walk_to_block_memory(Mem::JobSite, speed, 9, 100, 1200)),
        (3, give_gift_to_hero()),
        (99, follow_schedule()),
    ]
}

/// `getPlayPackage` (babies).
pub fn play_package(speed: f32) -> Prio {
    vec![
        (0, tasks::move_to_target_sink_for(80, 120)),
        full_look(),
        (5, play_tag_with_other_kids()),
        (
            5,
            run_one_if(
                &[(Mem::VisibleVillagerBabies, Absent)],
                vec![
                    (tasks::interact_with(is_villager, 8, Mem::InteractionTarget, speed, 2), 2),
                    (tasks::interact_with(is_cat, 8, Mem::InteractionTarget, speed, 2), 1),
                    (village_bound_stroll(speed, 10, 7), 1),
                    (tasks::walk_to_look_target_if(|_| true, |_| 0.5, 2), 1),
                    (jump_on_bed(speed), 2),
                    (do_nothing(20, 40), 2),
                ],
            ),
        ),
        (99, follow_schedule()),
    ]
}

/// `getRestPackage`.
pub fn rest_package(speed: f32) -> Prio {
    vec![
        (2, walk_to_block_memory(Mem::Home, speed, 1, 150, 1200)),
        (3, validate_nearby_poi(|k, _| k == Kind::Home, Mem::Home)),
        (3, timed(SleepInBed { next_ok_start: 0 })),
        (
            5,
            run_one_if(
                &[(Mem::Home, Absent)],
                vec![(walk_to_closest_home(speed), 1), (inside_brownian_walk(speed), 4), (go_to_closest_village(speed, 4), 2), (do_nothing(20, 40), 2)],
            ),
        ),
        minimal_look(),
        (99, follow_schedule()),
    ]
}

/// `getMeetPackage`.
pub fn meet_package(speed: f32) -> Prio {
    vec![
        (2, gate(&[], &[], true, true, vec![(tasks::stroll_around_poi(Mem::MeetingPoint, 0.4, 40), 2), (socialize_at_bell(), 2)])),
        (10, show_trades()),
        (10, tasks::set_look_and_interact(is_player, 4)),
        (2, walk_to_block_memory(Mem::MeetingPoint, speed, 6, 100, 200)),
        (3, give_gift_to_hero()),
        (3, validate_nearby_poi(|k, _| k == Kind::Meeting, Mem::MeetingPoint)),
        (3, trade_with_villager()),
        full_look(),
        (99, follow_schedule()),
    ]
}

/// `getIdlePackage`.
pub fn idle_package(speed: f32) -> Prio {
    vec![
        (
            2,
            run_one(vec![
                (tasks::interact_with(is_villager, 8, Mem::InteractionTarget, speed, 2), 2),
                (find_breed_partner(speed), 1),
                (tasks::interact_with(is_cat, 8, Mem::InteractionTarget, speed, 2), 1),
                (village_bound_stroll(speed, 10, 7), 1),
                (tasks::walk_to_look_target_if(|_| true, |_| 0.5, 2), 1),
                (jump_on_bed(speed), 1),
                (do_nothing(30, 60), 1),
            ]),
        ),
        (3, give_gift_to_hero()),
        (3, tasks::set_look_and_interact(is_player, 4)),
        (3, show_trades()),
        (3, trade_with_villager()),
        (3, make_love()),
        full_look(),
        (99, follow_schedule()),
    ]
}

/// The gate `TradeWithVillager` runs in (ordered, one at a time), which forgets the
/// INTERACTION_TARGET when it ends.
fn trade_with_villager() -> Box<dyn Task> {
    gate(&[], &[Mem::InteractionTarget], false, true, vec![(timed(TradeWithVillager { trades: false }), 1)])
}

/// `TradeWithVillager`: two villagers that met walk up to each other and, close enough,
/// gossip and hand over food (a farmer whenever it has plenty, others to a hungry one),
/// a farmer's spare wheat, and what the other's job asks for and its own does not.
struct TradeWithVillager {
    /// `figureOutWhatIAmWillingToTrade`: only farmers ask for anything, so this is "the
    /// other is a farmer and this one is not" (it gives seeds, wheat and bone meal).
    trades: bool,
}

impl TradeWithVillager {
    /// `BehaviorUtils.targetIsValid(INTERACTION_TARGET, VILLAGER)`: a living villager it
    /// sees.
    fn target(m: &mut Mob, cx: &Cx) -> Option<i32> {
        let t = m.ai.mind.entity(Mem::InteractionTarget)?;
        let ok = cx.scene.get(t).is_some_and(|e| e.ty == ty::VILLAGER && e.alive()) && tasks::can_see(m, cx, t);
        ok.then_some(t)
    }

    /// `throwHalfStack`: from the first stack that passes `test` and has more than half a
    /// stack (half of it) or more than 24 (the rest above 24), towards the other villager.
    fn throw_half_stack(m: &mut Mob, cx: &mut Cx, test: impl Fn(&ItemStack) -> bool, at: [f64; 3]) {
        let inv = &mut villager::st(m).inventory;
        let mut thrown = ItemStack::EMPTY;
        for s in inv.iter_mut() {
            if s.is_empty() || !test(s) {
                continue;
            }
            let n = if s.count > s.max_stack() / 2 {
                s.count / 2
            } else if s.count > 24 {
                s.count - 24
            } else {
                continue;
            };
            thrown = s.with_count(n);
            s.shrink(n);
            break;
        }
        tasks::throw_item(m, cx, thrown, at);
    }
}

impl Run for TradeWithVillager {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::InteractionTarget, Present), (Mem::NearestVisibleLivingEntities, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (60, 60)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::target(m, cx).is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::target(m, cx).is_some()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = Self::target(m, cx).and_then(|t| cx.scene.get(t)) else { return };
        tasks::lock_gaze_and_walk_to_each_other(m, cx, t, 0.5, 2);
        let theirs = cx.scene.villager(t.id).map_or(0, |v| v.profession);
        self.trades = theirs == villager::FARMER && villager::get(m).profession != villager::FARMER;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = Self::target(m, cx).and_then(|t| cx.scene.get(t)) else { return };
        if m.dist_sqr(t.pos) > 5.0 {
            return;
        }
        let (id, at) = (t.id, t.pos);
        tasks::lock_gaze_and_walk_to_each_other(m, cx, t, 0.5, 2);
        cx.push(Action::Gossip { id: m.id, with: id });
        let farmer = villager::get(m).profession == villager::FARMER;
        let hungry = cx.scene.villager(id).is_some_and(villager::wants_more_food);
        if villager::has_excess_food(m) && (farmer || hungry) {
            Self::throw_half_stack(m, cx, |s| villager::food_value(s).is_some(), at);
        }
        let wheat = crate::data::items::item_id("wheat").unwrap_or(0);
        if farmer && villager::st(m).inventory.iter().filter(|s| s.id == wheat).map(|s| s.count as i32).sum::<i32>() > 32 {
            Self::throw_half_stack(m, cx, |s| s.id == wheat, at);
        }
        if self.trades && villager::st(m).inventory.iter().any(|s| !s.is_empty() && villager::requested(villager::FARMER, s)) {
            Self::throw_half_stack(m, cx, |s| villager::requested(villager::FARMER, s), at);
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.erase(Mem::InteractionTarget);
    }
}

/// `GiveGiftToHero(100)`: a villager that sees a player with Hero of the Village walks
/// up to them and, within 5 blocks, a second after it set off, throws them a gift from its
/// job's loot table. The first gift comes after it has seen the hero for 30 seconds; the
/// next 30 seconds to 5.5 minutes after a gift (or a walk that came to nothing).
fn give_gift_to_hero() -> Box<dyn Task> {
    timed(GiveGiftToHero { time_until_next: 600, given: false, started: 0 })
}

struct GiveGiftToHero {
    time_until_next: i32,
    given: bool,
    started: i64,
}

impl GiveGiftToHero {
    /// `getNearestTargetableHero`: the nearest player it sees, if a hero.
    fn hero<'a>(m: &Mob, cx: &'a Cx) -> Option<&'a Ent> {
        let p = m.ai.mind.entity(Mem::NearestVisiblePlayer)?;
        cx.scene.get(p).filter(|e| e.has_effect(crate::game::effect::HERO_OF_THE_VILLAGE))
    }

    /// `getLootTableToThrow`.
    fn table(m: &Mob) -> String {
        let prof = profession(m);
        let name = if m.is_baby() {
            "baby"
        } else if prof == villager::NONE || prof == villager::NITWIT {
            "unemployed"
        } else {
            villager::PROFESSIONS[prof as usize]
        };
        format!("gameplay/hero_of_the_village/{name}_gift")
    }
}

impl Run for GiveGiftToHero {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::WalkTarget, Registered), (Mem::LookTarget, Registered), (Mem::InteractionTarget, Registered), (Mem::NearestVisiblePlayer, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (100, 100)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if Self::hero(m, cx).is_none() {
            return false;
        }
        if self.time_until_next > 0 {
            self.time_until_next -= 1;
            return false;
        }
        true
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::hero(m, cx).is_some() && !self.given
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.given = false;
        self.started = cx.tick as i64;
        let Some(hero) = Self::hero(m, cx) else { return };
        m.ai.mind.set(Mem::InteractionTarget, Val::Entity(hero.id));
        tasks::look_at_entity(m, hero);
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(hero) = Self::hero(m, cx) else { return };
        tasks::look_at_entity(m, hero);
        // `isWithinThrowingDistance`: block positions closer than 5.
        let (a, b) = (m.block_pos(), block_of(hero.pos));
        let d2 = (0..3).map(|i| ((a[i] - b[i]) as i64).pow(2)).sum::<i64>();
        if d2 < 25 {
            if cx.tick as i64 - self.started > 20 {
                // `dropFromGiftLootTable`: the gift loot context (origin and this villager).
                let this = crate::game::loot::This { on_fire: m.on_fire(), entity_type: Some(m.ty), ..Default::default() };
                let ctx = crate::game::loot::Ctx { origin: Some(m.pos), this: Some(&this), ..Default::default() };
                let target = hero.pos;
                for stack in crate::game::loot::roll(&Self::table(m), &ctx) {
                    tasks::throw_item(m, cx, stack, target);
                }
                self.given = true;
            }
        } else {
            tasks::set_walk_and_look(m, Tracker::entity(hero, true), 0.5, 5);
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.time_until_next = 600 + m.rng.int(6001);
        m.ai.mind.erase(Mem::InteractionTarget);
        m.ai.mind.erase(Mem::WalkTarget);
        m.ai.mind.erase(Mem::LookTarget);
    }
}

/// The gate `VillagerMakeLove` runs in, which forgets the BREED_TARGET when it ends.
fn make_love() -> Box<dyn Task> {
    gate(&[], &[Mem::BreedTarget], false, true, vec![(timed(VillagerMakeLove { birth: 0 }), 1)])
}

/// `InteractWith.of(VILLAGER, 8, canBreed, canBreed, BREED_TARGET, speed, 2)`: a villager
/// ready for a baby walks up to another one that is.
fn find_breed_partner(speed: f32) -> Box<dyn Task> {
    let ready = |cx: &Cx, e: &Ent| e.ty == ty::VILLAGER && cx.scene.villager(e.id).is_some_and(|v| v.can_breed);
    tasks::interact_with_if(ready, villager::can_breed, 8, Mem::BreedTarget, speed, 2)
}

/// `VillagerMakeLove`: two villagers ready for a baby walk up to each other, hearts
/// showing now and then, and after 14 to 16 seconds, if they are close, both eat and,
/// given a free bed within 48 blocks that a path reaches, have a baby. Without a bed both
/// look angry. The sim does the eating, claims the bed and makes the baby
/// (`Action::VillagerBirth`), as both villagers change.
struct VillagerMakeLove {
    birth: i64,
}

impl VillagerMakeLove {
    /// `isBreedingPossible`: the BREED_TARGET is a living villager it sees, and both can
    /// breed.
    fn partner(m: &mut Mob, cx: &Cx) -> Option<i32> {
        let t = m.ai.mind.entity(Mem::BreedTarget)?;
        let seen = cx.scene.get(t).is_some_and(|e| e.ty == ty::VILLAGER && e.alive()) && tasks::can_see(m, cx, t);
        (seen && villager::can_breed(m) && cx.scene.villager(t).is_some_and(|v| v.can_breed)).then_some(t)
    }

    /// `takeVacantBed`'s search: the first free bed within 48 blocks, in the store's
    /// order, that a path reaches.
    fn vacant_bed(m: &mut Mob, cx: &Cx) -> Option<[i32; 3]> {
        let beds: Vec<(Kind, [i32; 3])> = cx.poi.in_range(|k| k == Kind::Home, m.block_pos(), 48, Occupancy::HasSpace).map(|r| (r.kind, r.pos)).collect();
        let reaches = |m: &mut Mob, (kind, p): (Kind, [i32; 3])| goals::nav(m, |n, m| n.create_path_to_any(m, cx, &[p], kind.valid_range())).is_some_and(|path| path.reached);
        beds.into_iter().find(|&b| reaches(m, b)).map(|b| b.1)
    }
}

impl Run for VillagerMakeLove {
    fn conds(&self) -> &[(Mem, Status)] {
        &[(Mem::BreedTarget, Present), (Mem::NearestVisibleLivingEntities, Present)]
    }
    fn duration(&self) -> (i32, i32) {
        (350, 350)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        Self::partner(m, cx).is_some()
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        cx.tick as i64 <= self.birth && Self::partner(m, cx).is_some()
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = m.ai.mind.entity(Mem::BreedTarget).and_then(|t| cx.scene.get(t)) else { return };
        tasks::lock_gaze_and_walk_to_each_other(m, cx, t, 0.5, 2);
        cx.push(Action::EntityEvent { id: t.id, event: 18 });
        cx.push(Action::EntityEvent { id: m.id, event: 18 });
        self.birth = cx.tick as i64 + 275 + m.rng.int(50) as i64;
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        let Some(t) = m.ai.mind.entity(Mem::BreedTarget).and_then(|t| cx.scene.get(t)) else { return };
        if m.dist_sqr(t.pos) > 5.0 {
            return;
        }
        let id = t.id;
        let partner_type = cx.scene.villager(id).map_or(0, |v| v.villager_type);
        tasks::lock_gaze_and_walk_to_each_other(m, cx, t, 0.5, 2);
        if cx.tick as i64 >= self.birth {
            let bed = Self::vacant_bed(m, cx);
            let ty = if bed.is_some() { villager::offspring_type(m, cx, partner_type) } else { 0 };
            cx.push(Action::VillagerBirth { id: m.id, partner: id, bed, ty, pos: m.pos });
        } else if m.rng.int(35) == 0 {
            cx.push(Action::EntityEvent { id, event: 12 });
            cx.push(Action::EntityEvent { id: m.id, event: 12 });
        }
    }
    fn stop(&mut self, m: &mut Mob, _cx: &mut Cx) {
        m.ai.mind.erase(Mem::BreedTarget);
    }
}

/// `ReactToBell`: a villager that heard a bell hides (once there are raids: unless one is
/// going on there).
fn react_to_bell() -> Box<dyn Task> {
    one_shot(&[(Mem::HeardBellTime, Present)], |m, cx| {
        // In a raid the bell does not send villagers into hiding (they have the raid's).
        if cx.scene.raid_at(m.block_pos()).is_none() {
            m.ai.mind.set_activity_if_possible(Activity::Hide);
        }
        true
    })
}

// ----- raids -----

/// `SetRaidStatus` (core, 1 tick in 20): near a raid, the villager's activity, and the one
/// it falls back to, become RAID once a wave is in the village, PRE_RAID before the first
/// wave and between waves.
fn set_raid_status() -> Box<dyn Task> {
    one_shot(&[], |m, cx| {
        if m.rng.int(20) != 0 {
            return false;
        }
        if let Some(r) = cx.scene.raid_at(m.block_pos()) {
            let a = if r.has_first_wave_spawned() && !r.between_waves { Activity::Raid } else { Activity::PreRaid };
            m.ai.mind.set_default_activity(a);
            m.ai.mind.set_activity_if_possible(a);
        }
        true
    })
}

/// `ResetRaidStatus` (1 tick in 20): once the raid is gone, stopped or lost, back to the
/// day's schedule.
fn reset_raid_status() -> Box<dyn Task> {
    one_shot(&[], |m, cx| {
        if m.rng.int(20) != 0 {
            return false;
        }
        if cx.scene.raid_at(m.block_pos()).is_none_or(|r| r.is_stopped() || r.is_loss()) {
            m.ai.mind.set_default_activity(Activity::Idle);
            villager::update_activity_from_schedule(m, cx);
        }
        true
    })
}

/// `RingBell`: near the bell of its meeting point (within 3 blocks), 1 tick in 20 it
/// rings it.
fn ring_bell() -> Box<dyn Task> {
    one_shot(&[(Mem::MeetingPoint, Present)], |m, cx| {
        if m.rng.float() <= 0.95 {
            return false;
        }
        if let Some((_, p)) = global(m, Mem::MeetingPoint)
            && dist_sqr(p, m.block_pos()) < 9
        {
            cx.push(Action::RingBell { pos: p, by: m.id });
        }
        true
    })
}

/// `MoveToSkySeeingSpot.hasNoBlocksAbove`: the block sees the sky and nothing that stops
/// movement stands above the villager's feet there.
fn open_sky(m: &Mob, cx: &Cx, p: [i32; 3]) -> bool {
    nav::can_see_sky(cx.view, p) && cx.view.height(crate::game::mob::view::HM_MOTION_BLOCKING, p[0], p[2]) as f64 <= m.pos[1]
}

/// `MoveToSkySeeingSpot`: under a roof, walk to the first of 10 random blocks within 10
/// that has open sky above.
fn move_to_sky_seeing_spot(speed: f32) -> Box<dyn Task> {
    one_shot(&[(Mem::WalkTarget, Absent)], move |m, cx| {
        let at = m.block_pos();
        if nav::can_see_sky(cx.view, at) {
            return false;
        }
        for _ in 0..10 {
            let p = [at[0] + m.rng.int(20) - 10, at[1] + m.rng.int(6) - 3, at[2] + m.rng.int(20) - 10];
            if open_sky(m, cx, p) {
                m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::point(bottom_center(p), speed, 0)));
                break;
            }
        }
        true
    })
}

/// `raidExistsAndNotVictory` (which, despite its name, asks for a won raid).
fn raid_won(m: &Mob, cx: &Cx) -> bool {
    cx.scene.raid_at(m.block_pos()).is_some_and(|r| r.is_victory())
}

/// `raidExistsAndActive`: a raid going on.
fn raid_on(m: &Mob, cx: &Cx) -> bool {
    cx.scene.raid_at(m.block_pos()).is_some_and(|r| r.active && !r.is_victory() && !r.is_loss())
}

/// `CelebrateVillagersSurvivedRaid(600, 600)`: out under the sky after a won raid, for 30
/// seconds or until the raid is over, it cheers 1 tick in 100 and sets off a firework 1
/// tick in 200.
struct CelebrateSurvivedRaid {
    raid: Option<i32>,
}

/// `FireworkExplosion.DEFAULT_COLOR_TINTS`, in dye order.
const FIREWORK_TINTS: [i32; 16] =
    [15790320, 15435844, 12801229, 6719955, 14602026, 4312372, 14188952, 4408131, 11250603, 2651799, 8073150, 2437522, 5320730, 3887386, 11743532, 1973019];

impl Run for CelebrateSurvivedRaid {
    fn conds(&self) -> &[(Mem, Status)] {
        &[]
    }
    fn duration(&self) -> (i32, i32) {
        (600, 600)
    }
    fn can_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let at = m.block_pos();
        let raid = cx.scene.raid_at(at);
        self.raid = raid.map(|r| r.id);
        raid.is_some_and(|r| r.is_victory()) && open_sky(m, cx, at)
    }
    fn can_continue(&mut self, _m: &mut Mob, cx: &mut Cx) -> bool {
        self.raid.and_then(|id| cx.scene.raid(id)).is_some_and(|r| !r.is_stopped())
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        if m.rng.int(100) == 0 {
            // `playCelebrateSound`; Bedrock's villagers celebrate without a sound.
            let pitch = crate::game::mob::combat::voice_pitch(m);
            crate::game::mob::combat::mob_sound(m, cx, "entity.villager.celebrate", "", 1.0, pitch);
        }
        if m.rng.int(200) == 0 && open_sky(m, cx, m.block_pos()) {
            let color = FIREWORK_TINTS[m.rng.int(16) as usize];
            let flight = m.rng.int(3);
            let mut star = crate::nbt::Compound::new();
            star.insert("shape", crate::nbt::Tag::String("burst".into()));
            star.insert("colors", crate::nbt::Tag::IntArray(vec![color]));
            star.insert("fade_colors", crate::nbt::Tag::IntArray(Vec::new()));
            star.insert("has_trail", crate::nbt::Tag::Byte(0));
            star.insert("has_twinkle", crate::nbt::Tag::Byte(0));
            let mut fw = crate::nbt::Compound::new();
            fw.insert("flight_duration", crate::nbt::Tag::Byte(flight as i8));
            fw.insert("explosions", crate::nbt::Tag::List(10, vec![crate::nbt::Tag::Compound(star)]));
            let mut item = ItemStack::new(crate::data::items::item_id("firework_rocket").unwrap_or(0), 1);
            item.set_component("fireworks", crate::nbt::Tag::Compound(fw));
            let mut rocket = crate::game::mob::projectile::firework([m.pos[0], m.eye()[1], m.pos[2]], item);
            crate::game::mob::projectile::set_owner(&mut rocket, Some((m.id, m.uuid, false)));
            cx.push(Action::Spawn(crate::game::mob::Spawned(Box::new(rocket))));
        }
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.raid = None;
        villager::update_activity_from_schedule(m, cx);
    }
}

/// `getPreRaidPackage`: ring the bell, and hurry to the meeting point or about the village.
pub fn pre_raid_package(speed: f32) -> Prio {
    vec![
        (0, ring_bell()),
        (0, run_one(vec![(walk_to_block_memory(Mem::MeetingPoint, speed * 1.5, 2, 150, 200), 6), (village_bound_stroll(speed * 1.5, 10, 7), 2)])),
        minimal_look(),
        (99, reset_raid_status()),
    ]
}

/// `getRaidPackage`: hide in a bed's house while raiders are about; once the raid is won,
/// come out under the sky and celebrate.
pub fn raid_package(speed: f32) -> Prio {
    vec![
        (0, super::trigger_if_cx(raid_won, run_one(vec![(move_to_sky_seeing_spot(speed), 5), (village_bound_stroll(speed * 1.1, 10, 7), 2)]))),
        (0, timed(CelebrateSurvivedRaid { raid: None })),
        (2, super::trigger_if_cx(raid_on, locate_hiding_place(24, speed * 1.4, 1))),
        minimal_look(),
        (99, reset_raid_status()),
    ]
}

/// `getHidePackage`: run to a bed nearby and stay there for 15 seconds.
pub fn hide_package(speed: f32) -> Prio {
    vec![(0, set_hidden_state(15, 3)), (1, locate_hiding_place(32, speed * 1.25, 2)), minimal_look()]
}

/// `SetHiddenState(seconds, closeEnough)`: counts the ticks spent at the hiding place; after
/// `seconds` there, or 15 seconds after the bell however far it got, it forgets the bell
/// and the hiding place and goes back to the time of day's activity. (Vanilla keeps one
/// count for the task, which every villager has its own of here too.) Without a hiding
/// place it never comes out, as in vanilla.
fn set_hidden_state(seconds: i32, close_enough: i32) -> Box<dyn Task> {
    let stay = seconds * 20;
    let mut hidden = 0;
    one_shot(&[(Mem::HidingPlace, Present), (Mem::HeardBellTime, Present)], move |m, cx| {
        let heard = m.ai.mind.long(Mem::HeardBellTime).unwrap_or(0);
        let timed_out = heard + 300 <= cx.tick as i64;
        if hidden <= stay && !timed_out {
            if global(m, Mem::HidingPlace).is_some_and(|(_, p)| dist_sqr(p, m.block_pos()) < (close_enough * close_enough) as i64) {
                hidden += 1;
            }
        } else {
            m.ai.mind.erase(Mem::HeardBellTime);
            m.ai.mind.erase(Mem::HidingPlace);
            villager::activity_from_schedule(m, cx);
            hidden = 0;
        }
        true
    })
}

/// `LocateHidingPlace(radius, speed, closeEnough)`: a bed right here, else a random bed
/// within `radius` (taken or not), else its own; it forgets what it was doing and runs
/// there.
fn locate_hiding_place(radius: i32, speed: f32, close_enough: i32) -> Box<dyn Task> {
    let conds = [
        (Mem::WalkTarget, Absent),
        (Mem::Home, Registered),
        (Mem::HidingPlace, Registered),
        (Mem::Path, Registered),
        (Mem::LookTarget, Registered),
        (Mem::BreedTarget, Registered),
        (Mem::InteractionTarget, Registered),
    ];
    one_shot(&conds, move |m, cx| {
        let center = m.block_pos();
        let near = |p: [i32; 3], at: [f64; 3]| closer_to_center(p, at, close_enough as f64);
        let at = m.pos;
        let home = |k: Kind| k == Kind::Home;
        let found = cx
            .poi
            .in_range(home, center, close_enough + 1, Occupancy::Any)
            .map(|r| r.pos)
            .next()
            .filter(|&p| near(p, at))
            .or_else(|| cx.poi.random(home, |_| true, Occupancy::Any, center, radius, &mut m.rng))
            .or_else(|| global(m, Mem::Home).map(|g| g.1));
        if let Some(pos) = found {
            for mem in [Mem::Path, Mem::LookTarget, Mem::BreedTarget, Mem::InteractionTarget] {
                m.ai.mind.erase(mem);
            }
            m.ai.mind.set(Mem::HidingPlace, Val::Global(cx.dim.name.into(), pos));
            if !near(pos, at) {
                m.ai.mind.set(Mem::WalkTarget, Val::Walk(WalkTarget::new(Tracker::block(pos), speed, close_enough)));
            }
        }
        true
    })
}

/// `getPanicPackage`: run from the monster or the attacker.
pub fn panic_package(speed: f32) -> Prio {
    let run = speed * 1.5;
    vec![
        (0, calm_down()),
        (1, tasks::walk_away_from_entity(Mem::NearestHostile, run, 6, false)),
        (1, tasks::walk_away_from_entity(Mem::HurtByEntity, run, 6, false)),
        (3, village_bound_stroll(run, 2, 2)),
        minimal_look(),
    ]
}
