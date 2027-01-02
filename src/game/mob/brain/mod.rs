//! Brain AI (vanilla `net.minecraft.world.entity.ai.Brain`): memories, the sensors that
//! fill them and behaviours grouped into activities. Piglins, hoglins, zoglins, villagers
//! and most newer mobs think this way instead of with goals.
//!
//! A mob's brain is two things here. Its `Mind` (memories and the active activities) stays
//! on the mob, at `m.ai.mind`, so anything may read or change it. Its `Brain` (sensors and
//! behaviours, called tasks here because `Behavior` is the mob type trait) sits at
//! `m.ai.brain` and is taken out while it runs, so every task gets the whole mob.
//!
//! Where vanilla walks hash maps (activities of one priority), this goes by the order the
//! activities were added, so a brain does the same thing every run.

pub mod animal;
pub mod aquatic;
pub mod longjump;
pub mod ram;
pub mod memory;
pub mod sense;
pub mod spear;
pub mod tasks;
pub mod village;

use super::{Cx, Mob};
use memory::ActivityRules;
pub use memory::{Mem, Mind, Status, Tracker, Val, WalkTarget};
use sense::Sensor;
use std::sync::Arc;

/// Vanilla `Activity`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Activity {
    Core,
    #[default]
    Idle,
    Work,
    Play,
    Rest,
    Meet,
    Panic,
    Raid,
    PreRaid,
    Hide,
    Fight,
    Celebrate,
    AdmireItem,
    Avoid,
    Ride,
    PlayDead,
    LongJump,
    Ram,
    Tongue,
    Swim,
    LaySpawn,
    Sniff,
    Investigate,
    Roar,
    Emerge,
    Dig,
}

impl Activity {
    /// By vanilla's name, without `minecraft:`.
    pub fn by_name(name: &str) -> Activity {
        use Activity::*;
        const ALL: [Activity; 26] = [
            Core, Idle, Work, Play, Rest, Meet, Panic, Raid, PreRaid, Hide, Fight, Celebrate, AdmireItem, Avoid, Ride, PlayDead, LongJump, Ram, Tongue, Swim, LaySpawn, Sniff, Investigate, Roar,
            Emerge, Dig,
        ];
        crate::game::env_format::ACTIVITIES.iter().position(|a| *a == name).map_or(Idle, |i| ALL[i])
    }
}

/// A behaviour a brain can run (vanilla `BehaviorControl`).
pub trait Task: Send + Sync + CopyTask {
    /// `getStatus() == RUNNING`.
    fn running(&self) -> bool;
    /// `getRequiredMemories`: the memories the brain must have for this task.
    fn required(&self, out: &mut Vec<Mem>);
    fn try_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool;
    fn tick_or_stop(&mut self, m: &mut Mob, cx: &mut Cx);
    fn do_stop(&mut self, m: &mut Mob, cx: &mut Cx);
    /// `debugString`, asked of running tasks only.
    fn describe(&self) -> String {
        String::new()
    }
}

/// Tasks are copied with a mob that is thought ahead (`sim/ahead.rs`), as goals are.
pub trait CopyTask {
    fn copied(&self) -> Box<dyn Task>;
    /// The same into one that is there already, if that is of the same type: nothing has to be
    /// allocated then.
    fn copy_to(&self, to: &mut dyn Task) -> bool;
    fn any(&mut self) -> &mut dyn std::any::Any;
}

impl<T: Task + Clone + 'static> CopyTask for T {
    fn copied(&self) -> Box<dyn Task> {
        Box::new(self.clone())
    }
    fn copy_to(&self, to: &mut dyn Task) -> bool {
        to.any().downcast_mut::<T>().map(|to| to.clone_from(self)).is_some()
    }
    fn any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl Clone for Box<dyn Task> {
    fn clone(&self) -> Self {
        (**self).copied()
    }
    fn clone_from(&mut self, from: &Self) {
        if !(**from).copy_to(&mut **self) {
            *self = from.clone();
        }
    }
}

/// `Class.getSimpleName` of a type.
pub fn simple_name(path: &str) -> &str {
    let path = path.split('<').next().unwrap_or(path);
    path.rsplit("::").next().unwrap_or(path)
}

fn conds_met(m: &Mob, conds: &[(Mem, Status)]) -> bool {
    conds.iter().all(|&(k, s)| m.ai.mind.check(k, s))
}

/// A task that does its thing in one go when its memory conditions hold (vanilla `OneShot`
/// built with `BehaviorBuilder`): it counts as running until the next tick.
pub struct OneShot<F> {
    conds: Arc<[(Mem, Status)]>,
    f: F,
    running: bool,
}

impl<F: Clone> Clone for OneShot<F> {
    fn clone(&self) -> Self {
        OneShot { conds: self.conds.clone(), f: self.f.clone(), running: self.running }
    }
    fn clone_from(&mut self, from: &Self) {
        self.conds.clone_from(&from.conds);
        self.f.clone_from(&from.f);
        self.running = from.running;
    }
}

impl<F: FnMut(&mut Mob, &mut Cx) -> bool + Send + Sync + Clone + 'static> Task for OneShot<F> {
    fn running(&self) -> bool {
        self.running
    }
    fn required(&self, out: &mut Vec<Mem>) {
        out.extend(self.conds.iter().map(|c| c.0));
    }
    fn try_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.running = conds_met(m, &self.conds) && (self.f)(m, cx);
        self.running
    }
    fn tick_or_stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.running = false;
    }
    fn do_stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.running = false;
    }
}

/// `BehaviorBuilder.create`: run `f` when every memory condition holds; `f` says whether
/// it did anything.
pub fn one_shot(conds: &[(Mem, Status)], f: impl FnMut(&mut Mob, &mut Cx) -> bool + Send + Sync + Clone + 'static) -> Box<dyn Task> {
    Box::new(OneShot { conds: conds.into(), f, running: false })
}

/// `BehaviorBuilder.triggerIf(predicate, behavior)`: a one-shot task that only triggers
/// while the test holds.
pub fn trigger_if(test: fn(&Mob) -> bool, task: Box<dyn Task>) -> Box<dyn Task> {
    Box::new(TriggerIf { test: Test::Mob(test), task, running: false })
}

/// `BehaviorBuilder.sequence(triggerIf(test), task)` with a test that reads the world.
pub fn trigger_if_cx(test: fn(&Mob, &Cx) -> bool, task: Box<dyn Task>) -> Box<dyn Task> {
    Box::new(TriggerIf { test: Test::Cx(test), task, running: false })
}

#[derive(Clone)]
enum Test {
    Mob(fn(&Mob) -> bool),
    Cx(fn(&Mob, &Cx) -> bool),
}

struct TriggerIf {
    test: Test,
    task: Box<dyn Task>,
    running: bool,
}

crate::clone_fields!(TriggerIf {
    test, task, running,
});

impl Task for TriggerIf {
    fn running(&self) -> bool {
        self.running
    }
    fn required(&self, out: &mut Vec<Mem>) {
        self.task.required(out);
    }
    fn try_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        let ok = match self.test {
            Test::Mob(f) => f(m),
            Test::Cx(f) => f(m, cx),
        };
        self.running = ok && self.task.try_start(m, cx);
        if self.running {
            // Only the inner trigger ran (vanilla calls `trigger`, not `tryStart`).
            self.task.do_stop(m, cx);
        }
        self.running
    }
    fn tick_or_stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.running = false;
    }
    fn do_stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.running = false;
    }
}

/// A behaviour that runs for a while (a vanilla `Behavior` subclass); wrap it in `Timed`.
pub trait Run: Send + Sync + Clone {
    /// `entryCondition`.
    fn conds(&self) -> &[(Mem, Status)];
    /// Shortest and longest run in ticks (vanilla's default is 60).
    fn duration(&self) -> (i32, i32) {
        (60, 60)
    }
    /// `checkExtraStartConditions`.
    fn can_start(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        true
    }
    fn start(&mut self, _m: &mut Mob, _cx: &mut Cx) {}
    /// `canStillUse`.
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        false
    }
    fn tick(&mut self, _m: &mut Mob, _cx: &mut Cx) {}
    fn stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {}
    /// `stop` for the behaviours that ask `timedOut` in it: whether the time was up.
    fn ended(&mut self, m: &mut Mob, cx: &mut Cx, _timed_out: bool) {
        self.stop(m, cx);
    }
    /// `timedOut`: a few behaviours never time out.
    fn times_out(&self) -> bool {
        true
    }
}

/// Vanilla `Behavior`: start when the conditions hold, run until the behaviour ends or
/// its time is up.
#[derive(Clone)]
pub struct Timed<R> {
    pub run: R,
    running: bool,
    end: u64,
}

pub fn timed<R: Run + 'static>(run: R) -> Box<dyn Task> {
    Box::new(Timed { run, running: false, end: 0 })
}

impl<R: Run + 'static> Task for Timed<R> {
    fn running(&self) -> bool {
        self.running
    }
    fn required(&self, out: &mut Vec<Mem>) {
        out.extend(self.run.conds().iter().map(|c| c.0));
    }
    fn try_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !conds_met(m, self.run.conds()) || !self.run.can_start(m, cx) {
            return false;
        }
        self.running = true;
        let (min, max) = self.run.duration();
        // Java int arithmetic: a duration of Integer.MAX_VALUE draws nextInt(1).
        self.end = cx.tick + min.wrapping_add(m.rng.int(max.wrapping_add(1).wrapping_sub(min))) as u64;
        self.run.start(m, cx);
        true
    }
    fn tick_or_stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        let timed_out = self.run.times_out() && cx.tick > self.end;
        if !timed_out && self.run.can_continue(m, cx) { self.run.tick(m, cx) } else { self.do_stop(m, cx) }
    }
    fn do_stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.running = false;
        let timed_out = self.run.times_out() && cx.tick > self.end;
        self.run.ended(m, cx, timed_out);
    }
    fn describe(&self) -> String {
        simple_name(std::any::type_name::<R>()).to_string()
    }
}

/// Vanilla `DoNothing`: hold a slot for a random while.
#[derive(Clone)]
pub struct DoNothing {
    min: i32,
    max: i32,
    running: bool,
    end: u64,
}

pub fn do_nothing(min: i32, max: i32) -> Box<dyn Task> {
    Box::new(DoNothing { min, max, running: false, end: 0 })
}

impl Task for DoNothing {
    fn running(&self) -> bool {
        self.running
    }
    fn required(&self, _out: &mut Vec<Mem>) {}
    fn try_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.running = true;
        self.end = cx.tick + (self.min + m.rng.int(self.max + 1 - self.min)) as u64;
        true
    }
    fn tick_or_stop(&mut self, _m: &mut Mob, cx: &mut Cx) {
        if cx.tick > self.end {
            self.running = false;
        }
    }
    fn do_stop(&mut self, _m: &mut Mob, _cx: &mut Cx) {
        self.running = false;
    }
    fn describe(&self) -> String {
        "DoNothing".to_string()
    }
}

/// Vanilla `GateBehavior`: several tasks behind one gate, tried in order or in a weighted
/// random order, one of them or all.
pub struct Gate {
    conds: Arc<[(Mem, Status)]>,
    exit_erased: Arc<[Mem]>,
    shuffled: bool,
    run_one: bool,
    tasks: Vec<Weighed>,
    /// The order they are tried in (which of them, and what it was sorted by last). They stay
    /// where they are themselves, so that a copy of a mob finds each in its place.
    order: Vec<(u8, f64)>,
    running: bool,
}

crate::clone_fields!(Gate {
    conds, exit_erased, shuffled, run_one, tasks, order, running,
});

struct Weighed {
    task: Box<dyn Task>,
    weight: i32,
}

crate::clone_fields!(Weighed {
    task, weight,
});

/// `GateBehavior` with `OrderPolicy` (shuffled or not) and `RunningPolicy` (run one or
/// try all); `tasks` are (task, weight).
pub fn gate(conds: &[(Mem, Status)], exit_erased: &[Mem], shuffled: bool, run_one: bool, tasks: Vec<(Box<dyn Task>, i32)>) -> Box<dyn Task> {
    Box::new(Gate {
        conds: conds.into(),
        exit_erased: exit_erased.into(),
        shuffled,
        run_one,
        order: (0..tasks.len() as u8).map(|i| (i, 0.0)).collect(),
        tasks: tasks.into_iter().map(|(task, weight)| Weighed { task, weight }).collect(),
        running: false,
    })
}

/// Vanilla `RunOne`: one of the tasks, picked at random by weight.
pub fn run_one(tasks: Vec<(Box<dyn Task>, i32)>) -> Box<dyn Task> {
    gate(&[], &[], true, true, tasks)
}

/// `RunOne` with entry conditions.
pub fn run_one_if(conds: &[(Mem, Status)], tasks: Vec<(Box<dyn Task>, i32)>) -> Box<dyn Task> {
    gate(conds, &[], true, true, tasks)
}

impl Task for Gate {
    fn running(&self) -> bool {
        self.running
    }
    fn required(&self, out: &mut Vec<Mem>) {
        out.extend(self.conds.iter().map(|c| c.0));
        for t in &self.tasks {
            t.task.required(out);
        }
    }
    fn try_start(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        if !conds_met(m, &self.conds) {
            return false;
        }
        self.running = true;
        if self.shuffled {
            // `ShufflingList.shuffle` (with the mob's own random numbers).
            for (i, key) in &mut self.order {
                *key = -(m.rng.float() as f64).powf((1.0f32 / self.tasks[*i as usize].weight as f32) as f64);
            }
            self.order.sort_by(|a, b| a.1.total_cmp(&b.1));
        }
        for &(i, _) in &self.order {
            let t = &mut self.tasks[i as usize].task;
            if !t.running() && t.try_start(m, cx) && self.run_one {
                break;
            }
        }
        true
    }
    fn tick_or_stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        for &(i, _) in &self.order {
            let t = &mut self.tasks[i as usize].task;
            if t.running() {
                t.tick_or_stop(m, cx);
            }
        }
        if !self.tasks.iter().any(|t| t.task.running()) {
            self.do_stop(m, cx);
        }
    }
    fn do_stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.running = false;
        for &(i, _) in &self.order {
            let t = &mut self.tasks[i as usize].task;
            if t.running() {
                t.do_stop(m, cx);
            }
        }
        for &k in &*self.exit_erased {
            m.ai.mind.erase(k);
        }
    }
    fn describe(&self) -> String {
        let inside: Vec<String> = self.order.iter().map(|o| &self.tasks[o.0 as usize].task).filter(|t| t.running()).map(|t| t.describe()).collect();
        format!("({}): [{}]", if self.run_one && self.shuffled { "RunOne" } else { "GateBehavior" }, inside.join(", "))
    }
}

struct Entry {
    prio: i32,
    activity: Activity,
    /// Shared by all that have it in the same state: the copies of a mob, and mobs with the same
    /// brain. Who has it do something takes one of its own (`own`).
    task: Arc<dyn Task>,
    /// It did something in the last tick (or its activity is on, and it was asked to).
    used: bool,
}

impl Entry {
    /// The task, to do something: nobody else has it then.
    fn own(&mut self) -> &mut dyn Task {
        if Arc::get_mut(&mut self.task).is_none() {
            self.task = Arc::from(self.task.copied());
        }
        Arc::get_mut(&mut self.task).expect("it is not shared")
    }
}

/// (Nine of a villager's ten activities are off, and their tasks stay as they are for minutes.
/// Only those in use are copied with a mob, into the memory of the copy before.)
impl Clone for Entry {
    fn clone(&self) -> Self {
        let task = if self.used { Arc::from(self.task.copied()) } else { self.task.clone() };
        Entry { prio: self.prio, activity: self.activity, task, used: self.used }
    }
    fn clone_from(&mut self, from: &Self) {
        (self.prio, self.activity, self.used) = (from.prio, from.activity, from.used);
        if Arc::ptr_eq(&self.task, &from.task) {
            return;
        }
        let same = from.used && Arc::get_mut(&mut self.task).is_some_and(|to| from.task.copy_to(to));
        if !same {
            self.task = if from.used { Arc::from(from.task.copied()) } else { from.task.clone() };
        }
    }
}

/// The sensors and tasks of a mob's brain. Build one, then `install` it on the mob.
#[derive(Default)]
pub struct Brain {
    sensors: Vec<Sensor>,
    /// Tasks by priority, then by the order their activities and they were added.
    tasks: Vec<Entry>,
    rules: Vec<ActivityRules>,
    /// Memories the type registers itself (vanilla's `Brain.provider(memoryTypes, ..)`).
    extra: Vec<Mem>,
}

crate::clone_fields!(Brain {
    sensors, tasks, rules, extra,
});

impl Brain {
    pub fn new() -> Brain {
        Brain::default()
    }

    pub fn sensor(&mut self, s: impl sense::Sense + 'static) -> &mut Brain {
        self.sensors.push(Sensor::new(Box::new(s)));
        self
    }

    /// How many of its tasks others have, too, and how many are its own.
    #[cfg(test)]
    pub fn shared(&self) -> (usize, usize) {
        let shared = self.tasks.iter().filter(|e| Arc::strong_count(&e.task) > 1).count();
        (shared, self.tasks.len() - shared)
    }

    /// `getRunningBehaviors`, by name.
    pub fn running(&self) -> Vec<String> {
        self.tasks.iter().filter(|e| e.task.running()).map(|e| e.task.describe()).collect()
    }

    pub fn memories(&mut self, list: &[Mem]) -> &mut Brain {
        self.extra.extend_from_slice(list);
        self
    }

    /// `ActivityData.create(activity, priorityOfFirst, behaviors)`: each task gets the
    /// next priority.
    pub fn activity(&mut self, a: Activity, first_prio: i32, tasks: Vec<Box<dyn Task>>) -> &mut Brain {
        let pairs = tasks.into_iter().enumerate().map(|(i, t)| (first_prio + i as i32, t)).collect();
        self.activity_with(a, pairs, &[], &[])
    }

    /// `ActivityData.create(activity, priorityOfFirst, behaviors, memory)`: the activity
    /// needs that memory and erases it when it stops.
    pub fn activity_needing(&mut self, a: Activity, first_prio: i32, tasks: Vec<Box<dyn Task>>, needs: Mem) -> &mut Brain {
        let pairs = tasks.into_iter().enumerate().map(|(i, t)| (first_prio + i as i32, t)).collect();
        self.activity_with(a, pairs, &[(needs, Status::Present)], &[needs])
    }

    /// `ActivityData.create(activity, priorityOfFirst, behaviors, conditions)`.
    pub fn activity_if(&mut self, a: Activity, first_prio: i32, tasks: Vec<Box<dyn Task>>, conds: &[(Mem, Status)]) -> &mut Brain {
        let pairs = tasks.into_iter().enumerate().map(|(i, t)| (first_prio + i as i32, t)).collect();
        self.activity_with(a, pairs, conds, &[])
    }

    /// `Brain.addActivity`: tasks with their priorities, the activity's memory conditions
    /// and the memories to erase when it stops.
    pub fn activity_with(&mut self, a: Activity, tasks: Vec<(i32, Box<dyn Task>)>, conds: &[(Mem, Status)], erase: &[Mem]) -> &mut Brain {
        self.rules.retain(|r| r.activity != a);
        self.rules.push(ActivityRules { activity: a, requires: conds.to_vec(), erase: erase.to_vec() });
        for (prio, task) in tasks {
            self.tasks.push(Entry { prio, activity: a, task: Arc::from(task), used: false });
        }
        self
    }

    /// Give the mob this brain (vanilla `makeBrain`): its memories are registered and
    /// emptied, its sensors start at random offsets and it is idle.
    pub fn install(mut self, m: &mut Mob) {
        let mut mind = Mind::default();
        let mut need = std::mem::take(&mut self.extra);
        for s in &mut self.sensors {
            s.delay_start(&mut m.rng);
            need.extend_from_slice(s.requires());
        }
        // A stable sort keeps the order of adding within a priority; activities keep the
        // order they were added in.
        let order: Vec<Activity> = self.rules.iter().map(|r| r.activity).collect();
        let rank = |a: Activity| order.iter().position(|&o| o == a).unwrap_or(usize::MAX);
        self.tasks.sort_by_key(|e| (e.prio, rank(e.activity)));
        for e in &self.tasks {
            e.task.required(&mut need);
        }
        for k in need {
            mind.register(k);
        }
        mind.rules = std::mem::take(&mut self.rules).into();
        mind.use_default_activity();
        m.ai.mind = mind;
        m.ai.brain = Some(Box::new(self));
    }
}

/// `Brain.tick`: forget what has expired, sense, start what can start, run what runs. It rests
/// while the mob fights for a plugin, whose orders move it then (`duty`).
pub fn tick(m: &mut Mob, cx: &mut Cx) {
    if super::duty::strikes(m) {
        return;
    }
    let Some(mut brain) = m.ai.brain.take() else { return };
    m.ai.mind.forget_outdated();
    for s in &mut brain.sensors {
        s.tick(m, cx);
    }
    for e in &mut brain.tasks {
        e.used = m.ai.mind.is_active(e.activity) || e.task.running();
        if e.used && !e.task.running() {
            e.own().try_start(m, cx);
        }
    }
    for e in &mut brain.tasks {
        if e.task.running() {
            e.used = true;
            e.own().tick_or_stop(m, cx);
        }
    }
    m.ai.brain = Some(brain);
}

/// `Brain.stopAll`.
pub fn stop_all(m: &mut Mob, cx: &mut Cx) {
    let Some(mut brain) = m.ai.brain.take() else { return };
    for e in &mut brain.tasks {
        if e.task.running() {
            e.used = true;
            e.own().do_stop(m, cx);
        }
    }
    m.ai.brain = Some(brain);
}

/// `Mob.getTargetFromBrain`: brain mobs attack what their ATTACK_TARGET memory holds, if it may
/// be attacked. Keeps `m.target` (what the rest of the server reads) in step with it.
pub fn sync_target(m: &mut Mob, cx: &Cx) {
    let target = m.ai.mind.entity(Mem::AttackTarget).filter(|&t| cx.scene.get(t).is_some_and(|t| super::goals::can_attack(m, cx, t)));
    m.set_target(target);
}

#[cfg(test)]
mod tests {
    use super::memory::ActivityRules;
    use super::*;

    fn mind(mems: &[Mem]) -> Mind {
        let mut m = Mind::default();
        for &k in mems {
            m.register(k);
        }
        m
    }

    #[test]
    fn memories_last_as_long_as_they_were_given() {
        let mut m = mind(&[Mem::AttackTarget, Mem::AttackCoolingDown, Mem::NearestPlayers]);
        // A memory the brain does not have is never set, present or absent.
        m.set(Mem::WalkTarget, Val::Unit);
        assert!(!m.has(Mem::WalkTarget) && !m.check(Mem::WalkTarget, Status::Absent) && !m.check(Mem::WalkTarget, Status::Registered));
        assert!(m.check(Mem::AttackTarget, Status::Absent) && m.check(Mem::AttackTarget, Status::Registered));
        m.set(Mem::AttackTarget, Val::Entity(7));
        m.set_for(Mem::AttackCoolingDown, Val::Bool(true), 2);
        assert_eq!(m.entity(Mem::AttackTarget), Some(7));
        // Vanilla's slot: a time to live of n lasts n + 1 ticks of forgetting.
        m.forget_outdated();
        m.forget_outdated();
        assert!(m.has(Mem::AttackCoolingDown));
        m.forget_outdated();
        assert!(!m.has(Mem::AttackCoolingDown), "it ran out");
        assert_eq!(m.entity(Mem::AttackTarget), Some(7), "one without a time stays");
        // An empty list is no memory.
        m.set(Mem::NearestPlayers, Val::Entities(vec![1]));
        assert!(m.has(Mem::NearestPlayers));
        m.set(Mem::NearestPlayers, Val::Entities(Vec::new()));
        assert!(!m.has(Mem::NearestPlayers));
    }

    #[test]
    fn an_activity_needs_its_memories_and_takes_them_along_when_it_ends() {
        let mut m = mind(&[Mem::AttackTarget, Mem::WalkTarget]);
        m.rules = vec![
            ActivityRules { activity: Activity::Core, requires: Vec::new(), erase: Vec::new() },
            ActivityRules { activity: Activity::Idle, requires: Vec::new(), erase: Vec::new() },
            ActivityRules { activity: Activity::Fight, requires: vec![(Mem::AttackTarget, Status::Present)], erase: vec![Mem::AttackTarget] },
        ]
        .into();
        m.use_default_activity();
        assert_eq!(m.activity(), Some(Activity::Idle));
        assert!(m.is_active(Activity::Core));
        m.set_activity_to_first_valid(&[Activity::Fight, Activity::Idle]);
        assert_eq!(m.activity(), Some(Activity::Idle), "nothing to fight");
        m.set(Mem::AttackTarget, Val::Entity(3));
        m.set(Mem::WalkTarget, Val::Unit);
        m.set_activity_to_first_valid(&[Activity::Fight, Activity::Idle]);
        assert_eq!(m.activity(), Some(Activity::Fight));
        // An activity nobody defined is never valid; asking for it falls back to idling,
        // which ends the fight and erases what the fight was about.
        m.set_activity_if_possible(Activity::Celebrate);
        assert_eq!(m.activity(), Some(Activity::Idle));
        assert!(!m.has(Mem::AttackTarget), "the fight's memory went with it");
        assert!(m.has(Mem::WalkTarget), "others stay");
    }

    #[test]
    fn saved_memories_come_back() {
        let mut m = mind(&[Mem::AngryAt, Mem::AdmiringDisabled, Mem::AttackTarget, Mem::HuntedRecently]);
        let who = uuid::Uuid::from_u128(0x1234_5678_9abc_def0_1122_3344_5566_7788);
        m.set(Mem::AngryAt, Val::Uuid(who));
        m.set_for(Mem::AdmiringDisabled, Val::Bool(true), 55);
        m.set(Mem::AttackTarget, Val::Entity(9));
        let saved = m.save();
        let mut back = mind(&[Mem::AngryAt, Mem::AdmiringDisabled, Mem::AttackTarget]);
        back.load(&saved);
        assert_eq!(back.uuid(Mem::AngryAt), Some(who));
        assert_eq!(back.bool(Mem::AdmiringDisabled), Some(true));
        assert_eq!(back.ttl(Mem::AdmiringDisabled), 55);
        assert_eq!(back.ttl(Mem::AngryAt), memory::NEVER);
        assert!(!back.has(Mem::AttackTarget), "entities are not saved");
    }

    /// Typed data (`/summon allay ~ ~ ~ {Brain:..}`): names without a namespace, any kind of number,
    /// and what is not what a memory holds is left out.
    #[test]
    fn typed_memories_are_read_like_vanilla_does() {
        let all = [Mem::LikedPlayer, Mem::LikedNoteblock, Mem::LikedNoteblockCooldownTicks, Mem::LastSlept, Mem::IsPanicking, Mem::HuntedRecently, Mem::IsPregnant, Mem::SnifferExploredPositions, Mem::RamCooldownTicks];
        let mut m = mind(&all);
        let typed = "{memories:{liked_player:{value:[1,2,3.0,4]},liked_noteblock:{value:{dimension:overworld,pos:[I;1,2,3]},ttl:12.9},liked_noteblock_cooldown_ticks:{value:600.7d},last_slept:{value:5},\
            is_panicking:{value:256},hunted_recently:{value:3b,ttl:no},is_pregnant:{value:1},sniffer_explored_positions:{value:[{dimension:the_end,pos:[1,2,3]},7]},'minecraft:ram_cooldown_ticks':{value:'x'}}}";
        let Ok(crate::nbt::Tag::Compound(c)) = crate::command::snbt::parse_str(typed) else { panic!("{typed}") };
        m.load(&c);
        assert_eq!(m.uuid(Mem::LikedPlayer), Some(uuid::Uuid::from_u128(1 << 96 | 2 << 64 | 3 << 32 | 4)));
        assert_eq!(m.global(Mem::LikedNoteblock).map(|(d, p)| (d.to_string(), p)), Some(("minecraft:overworld".to_string(), [1, 2, 3])));
        assert_eq!((m.ttl(Mem::LikedNoteblock), m.ttl(Mem::HuntedRecently)), (12, memory::NEVER));
        assert_eq!((m.int(Mem::LikedNoteblockCooldownTicks), m.long(Mem::LastSlept)), (Some(600), Some(5)));
        assert_eq!((m.bool(Mem::IsPanicking), m.bool(Mem::HuntedRecently)), (Some(true), Some(true)));
        assert!(!m.has(Mem::IsPregnant) && !m.has(Mem::RamCooldownTicks) && m.has(Mem::SnifferExploredPositions));
        // Any number but nothing is a yes, and a set holds each place once.
        let mut m = mind(&[Mem::IsPanicking, Mem::HuntedRecently, Mem::VisitedBlockPositions, Mem::SnifferExploredPositions]);
        let places = "{value:[{dimension:overworld,pos:[1,2,3]},{dimension:overworld,pos:[4,5,6]},{dimension:overworld,pos:[1,2,3]}]}";
        let typed = format!("{{memories:{{is_panicking:{{value:0.5}},hunted_recently:{{value:0d}},visited_block_positions:{places},sniffer_explored_positions:{places}}}}}");
        let Ok(crate::nbt::Tag::Compound(c)) = crate::command::snbt::parse_str(&typed) else { panic!("{typed}") };
        m.load(&c);
        assert_eq!((m.bool(Mem::IsPanicking), m.bool(Mem::HuntedRecently)), (Some(true), Some(false)));
        assert_eq!((m.globals(Mem::VisitedBlockPositions).len(), m.globals(Mem::SnifferExploredPositions).len()), (2, 3));
    }
}
