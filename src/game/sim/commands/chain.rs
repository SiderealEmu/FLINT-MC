//! How commands run (vanilla `ExecutionContext` and its tasks): a queue of what is still to be
//! done, so that functions, `return`, `execute if function` and forks over several entities do
//! everything in vanilla's order, however deep they go, and `max_command_sequence_length` ends a
//! chain at the same command.
//!
//! A task may queue others: those come before all that waits. That is the rule; to go through the
//! queue for each command would be slow. So what would be taken from the queue next runs right
//! away: the next command of a function, and a function that is called, up to `NESTED` deep. As
//! soon as something has to come in between (`Chain::free`), each of those that are running queues
//! what is left of it, the innermost first, and the queue goes on with it.

use super::execute::{Store, StoreTarget};
use super::functions::{Body, Called, Commands, Line, Words};
use super::quick::Gates;
use super::share::{self, Keeper, Share, Stamps};
use super::*;
use rustc_hash::FxHashMap;
use smallvec::{SmallVec, smallvec};
use std::collections::VecDeque;

/// Who hears how a command or a function ended (`CommandResultCallback`).
#[derive(Clone, Debug)]
pub(in crate::game::sim) enum Told {
    /// `execute store`.
    Store(Arc<Store>),
    /// Who called the function reads what it returned.
    Caller(Arc<(Source, Arc<str>)>),
    /// `/function` of several: what they return is added up (`Chain::sums`).
    Sum(u32),
    /// `execute if function`: one of the sources waiting in `Chain::lists` may go on.
    Passes { want: bool, list: u32, source: u32 },
}

/// One after the other.
pub(in crate::game::sim) type Hearers = SmallVec<[Told; 1]>;

/// A function on its way, or the command everything began with (`Frame`).
pub(super) struct Frame {
    depth: u32,
    /// What `return` ends: all that waits at this depth or deeper.
    ends: u32,
    told: Hearers,
    /// Coming to the end without a `return` is a result too: it failed.
    falls: bool,
}

/// How a chain of `execute` parts runs (`ChainModifiers`).
#[derive(Clone, Copy, Default)]
struct Modes {
    /// Maybe for several: mistakes are not told.
    forked: bool,
    /// Under `return run`.
    returning: bool,
    /// The only source is still the one the command came with.
    fresh: bool,
}

/// The sources a condition lets through.
#[derive(Default)]
struct Sieve {
    passed: i64,
    /// As many as `max_command_forks`.
    over: bool,
}

/// What the functions of a tag returned.
#[derive(Default)]
struct Sum {
    so_far: Option<i32>,
    done: bool,
}

/// The sources that wait for what `execute if function` finds.
#[derive(Default)]
struct Waiting {
    all: Vec<Source>,
    /// Those that go on, in the order they were let through (which may be twice).
    passed: SmallVec<[u32; 6]>,
}

impl Waiting {
    fn go_on(mut self) -> Vec<Source> {
        if self.passed.is_sorted_by(|a, b| a < b) {
            if self.passed.len() < self.all.len() {
                let mut i = 0;
                self.all.retain(|_| {
                    i += 1;
                    self.passed.binary_search(&(i - 1)).is_ok()
                });
            }
            return self.all;
        }
        self.passed.iter().map(|&i| self.all[i as usize].clone()).collect()
    }
}

/// A command: which line of which function, and from which of its stages on.
#[derive(Clone)]
struct Place {
    body: Body,
    line: u32,
    stage: u32,
}

enum Task {
    /// The commands of a function from `at` on.
    Lines { body: Body, at: u32, src: Arc<Source> },
    /// A command for all its sources (`BuildContexts`).
    Go { at: Place, modes: Modes, original: Arc<Source>, sources: Vec<Source> },
    /// The same for the sources that will be in a list by then.
    GoList { at: Place, modes: Modes, original: Arc<Source>, list: u32 },
    /// The last stage of a command for its sources from `next` on (`ExecuteCommand`).
    Run { at: Place, sources: Vec<Source>, next: u32, forked: bool },
    /// `CallFunction`; `inner`: its `return` ends the frame it was called in as well.
    Call { body: Body, src: Arc<Source>, told: Hearers, inner: bool, traced: bool },
    /// One function whose `return` counts, and coming to its end too (`IsolatedCall` of one).
    Asked { body: Body, src: Arc<Source>, told: Hearers },
    /// Functions whose first `return` counts (`IsolatedCall`).
    Isolated { bodies: Called, src: Arc<Source>, told: Hearers },
    /// Nothing returned (`FallthroughTask`).
    Fall,
    /// The functions of a tag are done: their sum is the result.
    Total { sum: u32, told: Hearers },
    /// Something to say once all before it is done.
    Say(Box<(Source, Text)>),
}

/// The chain of commands that is running.
#[derive(Default)]
pub(in crate::game::sim) struct Chain {
    running: bool,
    /// Something went wrong that ends all of it, as an exception does in vanilla.
    broken: bool,
    /// `return` was met: what is left of the function that runs is not to be done.
    ended: bool,
    /// Functions that run inside each other without the queue.
    nested: u32,
    queue: VecDeque<(Arc<Frame>, Task)>,
    /// What the running task queued, first to last.
    new: Vec<(Arc<Frame>, Task)>,
    /// Commands it may still run, and how many that were (`max_command_sequence_length`).
    quota: i64,
    limit: i64,
    /// `max_command_forks` as it was when the chain began.
    forks: i64,
    /// What its commands changed so far (`share`).
    stamps: Stamps,
    depth: u32,
    sums: Vec<Sum>,
    lists: Vec<Waiting>,
    /// Empty lists, used again and again.
    spare: Vec<Vec<Source>>,
    /// The items, orbs, falling blocks and lit TNT that its commands took out of the world:
    /// what they run as is still there for the commands that follow (`Sim::keep_gone`).
    gone: FxHashMap<i32, (Dim, Entity)>,
}

impl Chain {
    pub fn runs(&self) -> bool {
        self.running
    }

    /// How many commands the last chain could still have run.
    #[cfg(test)]
    pub fn left(&self) -> i64 {
        self.quota
    }

    /// The frame of a command or function that nothing called.
    fn top(&self) -> Arc<Frame> {
        let depth = if self.depth == 0 { 0 } else { self.depth + 1 };
        Arc::new(Frame { depth, ends: depth, told: Hearers::new(), falls: false })
    }

    /// `FrameControl.discard`.
    fn discard(&mut self, frame: &Frame) {
        self.ended = true;
        while self.queue.front().is_some_and(|(f, _)| f.depth >= frame.ends) {
            self.queue.pop_front();
        }
    }

    /// Whether the next command may run right away: nothing else was queued, and the chain is
    /// not at its end.
    fn free(&self) -> bool {
        self.new.is_empty() && self.quota > 0
    }

    fn list(&mut self, first: &Source) -> Vec<Source> {
        let mut l = self.spare.pop().unwrap_or_default();
        l.push(first.clone());
        l
    }

    fn copy(&mut self, of: &[Source]) -> Vec<Source> {
        let mut l = self.spare.pop().unwrap_or_default();
        l.extend_from_slice(of);
        l
    }

    fn done_with(&mut self, mut l: Vec<Source>) {
        if self.spare.len() < 8 {
            l.clear();
            self.spare.push(l);
        }
    }
}

/// How deep functions run inside each other before the queue takes over.
const NESTED: u32 = 16;

/// How many tasks may wait.
const MAX_QUEUE: usize = 10_000_000;

impl Line {
    /// One that is run once.
    pub fn new(text: &str, stages: Vec<Stage>) -> Line {
        Line::of(text.into(), stages.into_iter().map(Arc::new).collect())
    }

    pub fn of(text: Arc<str>, stages: Arc<[Arc<Stage>]>) -> Line {
        let of_plugin = stages.last().is_some_and(|s| s.own.is_some());
        let run = if of_plugin { Sim::cmd_of_plugin } else { stages.last().map_or(runner(""), |s| super::quick::runner(s).unwrap_or_else(|| runner(s.command()))) };
        let changes = stages.last().map_or(share::ALL, |s| share::changes(s));
        let gates = Gates::of(&stages);
        Line { text: Words::Own(text), stages, run, changes, gates }
    }
}

impl Sim {
    /// Run what `begin` queues, in the chain that is running or in one of its own
    /// (`Commands.executeCommandInContext`).
    fn in_chain(&mut self, begin: impl FnOnce(&mut Chain)) {
        // A command may be about anything.
        self.reach(None);
        if self.cmd.chain.running {
            // It waits for the running command to end.
            begin(&mut self.cmd.chain);
            return;
        }
        let limit = self.rules.int("max_command_sequence_length").max(1) as i64;
        let forks = self.rules.int("max_command_forks") as i64;
        let c = &mut self.cmd.chain;
        (c.running, c.quota, c.limit, c.forks, c.depth) = (true, limit, limit, forks, 0);
        begin(c);
        loop {
            let c = &mut self.cmd.chain;
            if c.broken {
                break;
            }
            if c.quota <= 0 {
                log::info!("Command execution stopped due to limit (executed {} commands)", c.limit);
                break;
            }
            // What was queued last comes first.
            while c.new.len() > 1 {
                c.queue.push_front(c.new.pop().expect("there are two"));
            }
            let Some((frame, task)) = c.new.pop().or_else(|| c.queue.pop_front()) else { break };
            if c.queue.len() > MAX_QUEUE {
                log::error!("Command execution stopped due to command queue overflow (max {MAX_QUEUE})");
                break;
            }
            c.depth = frame.depth;
            self.chain_task(frame, task);
        }
        let c = &mut self.cmd.chain;
        c.queue.clear();
        c.new.clear();
        c.sums.clear();
        c.lists.clear();
        if !c.gone.is_empty() {
            c.gone = Default::default();
        }
        (c.running, c.depth) = (false, 0);
        self.trace_end();
    }

    /// An item, orb, falling block or lit TNT was taken out of the world, maybe by a command
    /// that ran as it. Vanilla's commands hold the entity itself, so those that come after in
    /// the same function still find it, with its data, tags and place; nobody else does.
    pub(in crate::game::sim) fn keep_gone(&mut self, id: i32, mut e: Entity) {
        if self.knows().is_none() && self.cmd.chain.running {
            e.listed.id = id;
            let d = self.dim();
            self.cmd.chain.gone.insert(id, (d, e));
        }
    }

    /// An item, orb, falling block or lit TNT of this level, or one that the running commands
    /// took out of the world.
    pub(in crate::game::sim) fn light_ent(&self, id: i32) -> Option<&Entity> {
        self.entities.get(&id).or_else(|| self.light_gone(id))
    }

    /// The same, for who asks for what goes on by itself in one that is at rest: its age, its speed.
    pub(in crate::game::sim) fn light_now(&self, id: i32) -> Option<std::borrow::Cow<'_, Entity>> {
        self.entities.as_now(id).or_else(|| self.light_gone(id).map(std::borrow::Cow::Borrowed))
    }

    pub(in crate::game::sim) fn light_ent_mut(&mut self, id: i32) -> Option<&mut Entity> {
        if self.entities.contains_key(&id) { self.entities.get_mut(&id) } else { self.light_gone_mut(id) }
    }

    /// Only one that is out of the world.
    pub(in crate::game::sim) fn light_gone(&self, id: i32) -> Option<&Entity> {
        // (With levels side by side no command runs.)
        if self.knows().is_some() {
            return None;
        }
        self.cmd.chain.gone.get(&id).map(|g| &g.1)
    }

    pub(in crate::game::sim) fn light_gone_mut(&mut self, id: i32) -> Option<&mut Entity> {
        if self.knows().is_some() {
            return None;
        }
        self.cmd.chain.gone.get_mut(&id).map(|g| &mut g.1)
    }

    /// The level it was in.
    pub(in crate::game::sim) fn light_went_from(&self, id: i32) -> Option<Dim> {
        self.cmd.chain.gone.get(&id).map(|g| g.0)
    }

    /// Run something in a chain of its own, also while another is running: for who needs to
    /// know at once what came of it (plugins, command blocks).
    pub(in crate::game::sim) fn own_chain<T>(&mut self, f: impl FnOnce(&mut Sim) -> T) -> T {
        if !self.cmd.chain.running {
            return f(self);
        }
        let outer = (std::mem::take(&mut self.cmd.chain), self.cmd.trace.take());
        let r = f(self);
        (self.cmd.chain, self.cmd.trace) = outer;
        r
    }

    /// Run a parsed command (`queueInitialCommandExecution`).
    pub(super) fn chain_command(&mut self, line: Line, src: Source) {
        let told = src.clone();
        self.in_chain(|c| {
            let (sources, frame) = (c.list(&src), c.top());
            let at = Place { body: Arc::new(Commands::new("".into(), vec![line], None)), line: 0, stage: 0 };
            c.new.push((frame, Task::Go { at, modes: Modes::default(), original: Arc::new(src), sources }));
        });
        if !self.cmd.chain.running && std::mem::take(&mut self.cmd.chain.broken) {
            self.fail(&told, Text::key("command.failed"));
        }
    }

    /// End the chain that runs with all that waits in it.
    pub(super) fn break_chain(&mut self, why: &str) {
        if !self.cmd.chain.running {
            return;
        }
        log::warn!("A command failed: {why}");
        // (A quota of nothing keeps what runs in place from going on.)
        (self.cmd.chain.broken, self.cmd.chain.quota) = (true, 0);
    }

    /// Run a function (`queueInitialFunctionCall`).
    pub(super) fn chain_function(&mut self, body: Body, src: &Source) {
        self.in_chain(|c| {
            let task = Task::Call { body, src: Arc::new(src.clone()), told: src.told.clone(), inner: false, traced: false };
            c.new.push((c.top(), task));
        });
        if !self.cmd.chain.running {
            self.cmd.chain.broken = false;
        }
    }

    fn chain_task(&mut self, frame: Arc<Frame>, task: Task) {
        match task {
            Task::Lines { body, at, src } => self.chain_lines(frame, body, at, src, false),
            Task::Go { at, modes, original, sources } => {
                let rest = self.chain_go(&frame, &at.body, at.line, at.stage, modes, &original, sources, None);
                self.chain_rest(frame, rest);
            }
            Task::GoList { at, modes, original, list } => {
                let sources = std::mem::take(&mut self.cmd.chain.lists[list as usize]).go_on();
                // (Those made after it are done with.)
                self.cmd.chain.lists.truncate(list as usize);
                let rest = self.chain_go(&frame, &at.body, at.line, at.stage, modes, &original, sources, None);
                self.chain_rest(frame, rest);
            }
            Task::Run { at, sources, next, forked } => {
                let rest = self.chain_run(&frame, &at.body, at.line, sources, next, forked);
                self.chain_rest(frame, rest);
            }
            Task::Call { body, src, told, inner, traced } => {
                if let (true, Some(tr)) = (traced, self.cmd.trace.as_mut()) {
                    tr.out.push_str(&body.id);
                    tr.out.push('\n');
                }
                let depth = frame.depth + 1;
                self.chain_call(Frame { depth, ends: if inner { frame.ends } else { depth }, told, falls: false }, body, src, false);
            }
            Task::Asked { body, src, told } => {
                let depth = frame.depth + 1;
                self.chain_call(Frame { depth: depth + 1, ends: depth, told, falls: true }, body, src, false);
            }
            Task::Isolated { bodies, src, told } => {
                let depth = frame.depth + 1;
                let frame = Arc::new(Frame { depth, ends: depth, told, falls: false });
                for body in &bodies {
                    let call = Task::Call { body: body.clone(), src: src.clone(), told: frame.told.clone(), inner: true, traced: false };
                    self.cmd.chain.new.push((frame.clone(), call));
                }
                self.cmd.chain.new.push((frame, Task::Fall));
            }
            Task::Fall => self.chain_fall(&frame),
            Task::Total { sum, told } => {
                let sums = &mut self.cmd.chain.sums;
                let n = sums[sum as usize].so_far;
                sums[sum as usize].done = true;
                // (One command may have made several, for one source each.)
                while sums.last().is_some_and(|s| s.done) {
                    sums.pop();
                }
                if let Some(n) = n {
                    self.tell_result(&told, true, n);
                }
            }
            Task::Say(what) => self.ok(&what.0, what.1, true),
        }
    }

    /// What is left of a command goes on after all that was queued.
    fn chain_rest(&mut self, frame: Arc<Frame>, rest: Option<Task>) {
        if let Some(t) = rest {
            self.cmd.chain.queue.push_front((frame, t));
        }
    }

    /// `FallthroughTask`: nothing returned.
    fn chain_fall(&mut self, frame: &Frame) {
        self.tell_result(&frame.told, false, 0);
        self.cmd.chain.discard(frame);
    }

    /// Call a function right away, if the call would be the next to come from the queue.
    fn chain_nested(&mut self, frame: &Frame, called: Frame, body: Body, src: Arc<Source>) {
        self.cmd.chain.nested += 1;
        self.chain_call(called, body, src, true);
        self.cmd.chain.nested -= 1;
        self.cmd.chain.depth = frame.depth;
    }

    /// `CallFunction.execute`.
    fn chain_call(&mut self, frame: Frame, body: Body, src: Arc<Source>, nested: bool) {
        self.cmd.chain.quota -= 1;
        if let Some(tr) = self.cmd.trace.as_mut() {
            let depth = frame.depth as i32 - 1;
            match body.made {
                Some(n) => tr.on_call(depth, &format!("{}/{n}", body.id), body.len()),
                None => tr.on_call(depth, &body.id, body.len()),
            }
        }
        if self.cmd.chain.quota > 0 {
            self.cmd.chain.depth = frame.depth;
            self.chain_lines(Arc::new(frame), body, 0, src, nested);
        }
    }

    /// The commands of a function, as far as nothing comes between them. (Running inside
    /// another function, what is left goes to the end of what is new: the other's comes next.)
    fn chain_lines(&mut self, frame: Arc<Frame>, body: Body, mut at: u32, src: Arc<Source>, nested: bool) {
        // What the lines so far have in common with those below them.
        let mut keeper = Keeper::default();
        while let Some(line) = body.get(at as usize) {
            if let Some(tr) = self.cmd.trace.as_mut() {
                tr.on_command(frame.depth as i32, &line.text.read());
            }
            self.cmd.chain.ended = false;
            // (`/debug function` writes down each command from its beginning.)
            let share = body.share(at).filter(|_| self.cmd.trace.is_none());
            if share.is_none() {
                keeper.empty(|l| self.cmd.chain.done_with(l));
            }
            let rest = match &line.stages[..] {
                [only] if only.custom.is_none() => {
                    self.chain_one(&frame, line, only, &src, false);
                    None
                }
                [only] => {
                    self.chain_custom(&frame, only, &src, Some(&src), true, Modes::default());
                    None
                }
                _ if self.cmd.chain.forks > 1
                    && match line.gates {
                        Gates::Not => false,
                        Gates::Any => share.is_none(),
                        // (Unless it is known already that nobody passes.)
                        Gates::Scores => share.is_none_or(|s| {
                            let c = &mut self.cmd.chain;
                            let now = c.stamps;
                            keeper.find(s, &now, |l| c.done_with(l)).is_none()
                        }),
                    } =>
                {
                    self.chain_gated(&frame, &body, at, &src, &mut keeper, share)
                }
                _ => {
                    let modes = Modes { fresh: true, ..Modes::default() };
                    if let Some(share) = share {
                        self.chain_shared(&frame, &body, at, modes, &src, &mut keeper, share)
                    } else {
                        let sources = self.cmd.chain.list(&src);
                        self.chain_go(&frame, &body, at, 0, modes, &src, sources, None)
                    }
                }
            };
            at += 1;
            let c = &mut self.cmd.chain;
            // Nobody left after a beginning: the lines that share it have nothing to do.
            if let (Some(n), None, false) = (keeper.nobody(), &rest, c.ended) {
                while c.free()
                    && let Some(s) = body.share(at)
                    && s.same >= n
                    && s.idle != share::NEVER
                {
                    c.quota -= s.idle as i64;
                    at += 1;
                }
            }
            if rest.is_none() && !c.ended && c.free() {
                continue;
            }
            // Something else comes first; a `return` takes what is left of the function.
            let more = !c.ended && (at < body.len() as u32 || frame.falls);
            let rest = rest.map(|t| (frame.clone(), t));
            let more = more.then(|| (frame, Task::Lines { body, at, src }));
            if nested {
                c.new.extend(rest);
                c.new.extend(more);
            } else {
                more.into_iter().chain(rest).for_each(|t| c.queue.push_front(t));
            }
            keeper.empty(|l| c.done_with(l));
            return;
        }
        keeper.empty(|l| self.cmd.chain.done_with(l));
        if frame.falls {
            self.tell_result(&frame.told, false, 0);
        }
    }

    /// A line whose beginning only decides whether its command runs: nobody else comes to run it,
    /// so there is no need of a list of sources. What is left when something else has to come
    /// first.
    fn chain_gated(&mut self, frame: &Arc<Frame>, body: &Body, line: u32, src: &Arc<Source>, keeper: &mut Keeper, share: Option<Share>) -> Option<Task> {
        let l = &body[line as usize];
        let (last, gates) = l.stages.split_last().expect("a parse has a stage");
        let mut modes = Modes::default();
        for (i, st) in gates.iter().enumerate().filter(|(_, s)| s.step == Step::Modifier) {
            self.cmd.chain.quota -= 1;
            modes.forked |= st.fork;
            // (A mistake is a no: conditions fork.)
            if self.passes(st, src).unwrap_or(false) {
                continue;
            }
            // What comes after it counts all the same, and so does what other lines share.
            self.cmd.chain.quota -= gates[i + 1..].iter().filter(|s| s.step == Step::Modifier).count() as i64;
            if let Some(share) = share
                && let Some(n) = (i as u32 + 1..=gates.len() as u32).find(|&n| keeper.wants(share, n))
            {
                modes.forked |= gates[..n as usize].iter().any(|s| s.fork);
                self.chain_keep(keeper, body, line, n, modes, &[]);
            }
            return None;
        }
        if last.custom.is_some() {
            self.chain_custom(frame, last, src, Some(src), true, modes);
        } else if self.cmd.chain.free() {
            self.chain_one(frame, l, last, src, modes.forked);
        } else {
            let at = Place { body: body.clone(), line, stage: 0 };
            return Some(Task::Run { at, sources: self.cmd.chain.list(src), next: 0, forked: modes.forked });
        }
        None
    }

    /// A line of a function that begins like those around it.
    #[allow(clippy::too_many_arguments)]
    fn chain_shared(&mut self, frame: &Arc<Frame>, body: &Body, line: u32, mut modes: Modes, original: &Arc<Source>, keeper: &mut Keeper, share: Share) -> Option<Task> {
        let c = &mut self.cmd.chain;
        let now = c.stamps;
        let Some(kept) = keeper.find(share, &now, |l| c.done_with(l)) else {
            let sources = c.list(original);
            return self.chain_go(frame, body, line, 0, modes, original, sources, Some((keeper, share)));
        };
        let at = kept.stages as u32;
        c.quota -= kept.cost as i64;
        (modes.fresh, modes.forked) = (false, kept.forked);
        if share.keep >> at & 1 == 0 {
            // The last one that needs it.
            let sources = keeper.take().map(|k| k.sources).unwrap_or_default();
            return self.chain_go(frame, body, line, at, modes, original, sources, Some((keeper, share)));
        }
        let l = &body[line as usize];
        let st = &l.stages[at as usize];
        if at as usize == l.stages.len() - 1 && st.custom.is_none() {
            // Only the command itself is its own.
            let next = self.chain_each(frame, l, &kept.sources, 0, modes.forked)?;
            let at = Place { body: body.clone(), line, stage: 0 };
            let sources = self.cmd.chain.copy(&kept.sources);
            return Some(Task::Run { at, sources, next, forked: modes.forked });
        }
        if !st.is_condition() {
            let sources = c.copy(&kept.sources);
            return self.chain_go(frame, body, line, at, modes, original, sources, Some((keeper, share)));
        }
        // Only those who pass are copied.
        modes.forked |= st.fork;
        c.quota -= 1;
        let mut next = c.spare.pop().unwrap_or_default();
        let mut sieve = Sieve::default();
        for s in &kept.sources {
            if self.chain_passes(st, s, &mut sieve) {
                next.push(s.clone());
            }
        }
        if sieve.over {
            return self.chain_too_many(original, modes);
        }
        if keeper.wants(share, at + 1) {
            self.chain_keep(keeper, body, line, at + 1, modes, &next);
        }
        self.chain_go(frame, body, line, at + 1, modes, original, next, Some((keeper, share)))
    }

    /// Keep what the first stages of a line came to for the lines below it.
    fn chain_keep(&mut self, keeper: &mut Keeper, body: &Body, line: u32, stages: u32, modes: Modes, sources: &[Source]) {
        let l = &body[line as usize];
        let (first, rest) = l.stages.split_at(stages as usize);
        let needs = share::all_needs(first);
        // (Not where the command that comes now is sure to spoil it.)
        if l.changes & needs != 0 && !sources.is_empty() && rest[..rest.len() - 1].iter().all(|s| s.step == Step::Pass) {
            return;
        }
        let c = &mut self.cmd.chain;
        let sources = c.copy(sources);
        keeper.put(first, needs, modes.forked, c.stamps, sources);
    }

    /// Whether a source goes on after a condition (a mistake is a no: conditions fork).
    #[inline]
    fn chain_passes(&mut self, st: &Stage, s: &Source, sieve: &mut Sieve) -> bool {
        if sieve.over {
            return false;
        }
        let Ok(pass) = self.passes(st, s) else { return false };
        sieve.passed += pass as i64;
        sieve.over = sieve.passed >= self.cmd.chain.forks;
        pass
    }

    fn chain_too_many(&mut self, original: &Source, modes: Modes) -> Option<Task> {
        let limit = self.cmd.chain.forks;
        self.chain_error(original, CmdError::tr("command.forkLimit", vec![t(limit)]), modes.forked);
        None
    }

    /// `BuildContexts.execute`: the parts of `execute` make sources of sources, then the last
    /// stage runs for each. What is left of that when something else has to come first.
    #[allow(clippy::too_many_arguments)]
    fn chain_go(&mut self, frame: &Arc<Frame>, body: &Body, line: u32, mut at: u32, mut modes: Modes, original: &Arc<Source>, mut sources: Vec<Source>, mut keep: Option<(&mut Keeper, Share)>) -> Option<Task> {
        let stages = &body[line as usize].stages;
        let last = stages.len() - 1;
        while (at as usize) < last {
            let st = &stages[at as usize];
            modes.forked |= st.fork;
            at += 1;
            match st.step {
                Step::Pass => {}
                // The function ends here; what the rest of the command gives is its result.
                Step::Return if sources.is_empty() => {
                    if modes.returning {
                        self.cmd.chain.new.push((frame.clone(), Task::Fall));
                    }
                    return None;
                }
                Step::Return => {
                    self.cmd.chain.discard(frame);
                    modes.returning = true;
                    if !self.cmd.chain.free() {
                        let at = Place { body: body.clone(), line, stage: at };
                        self.cmd.chain.new.push((frame.clone(), Task::Go { at, modes, original: original.clone(), sources }));
                        return None;
                    }
                }
                Step::Functions => {
                    let place = Place { body: body.clone(), line, stage: at };
                    sources = self.chain_if_function(frame, place, st, modes, original, sources)?;
                }
                Step::Modifier if st.is_condition() => {
                    self.cmd.chain.quota -= 1;
                    modes.fresh = false;
                    let mut sieve = Sieve::default();
                    sources.retain(|s| self.chain_passes(st, s, &mut sieve));
                    if sieve.over {
                        return self.chain_too_many(original, modes);
                    }
                }
                Step::Modifier => {
                    self.cmd.chain.quota -= 1;
                    modes.fresh = false;
                    let mut next = self.cmd.chain.spare.pop().unwrap_or_default();
                    for s in sources.drain(..) {
                        let (origin, silent) = (s.origin, s.silent);
                        match self.modify(st, s, &mut next) {
                            Ok(()) => {
                                if next.len() as i64 >= self.cmd.chain.forks {
                                    return self.chain_too_many(original, modes);
                                }
                            }
                            Err(_) if modes.forked => {}
                            Err(e) => {
                                if self.cmd.trace.is_some() {
                                    self.trace_error(&e.msg());
                                }
                                if !silent {
                                    self.send_to(origin, Text::empty().append(e.into_msg()).color("red"));
                                }
                                return None;
                            }
                        }
                    }
                    self.cmd.chain.done_with(std::mem::replace(&mut sources, next));
                }
            }
            if let Some((keeper, share)) = &mut keep
                && keeper.wants(*share, at)
            {
                self.chain_keep(keeper, body, line, at, modes, &sources);
            }
        }
        if sources.is_empty() {
            if modes.returning {
                self.cmd.chain.new.push((frame.clone(), Task::Fall));
            }
            self.cmd.chain.done_with(sources);
            return None;
        }
        let st = &stages[last];
        if st.custom.is_some() {
            let alone = sources.len() == 1;
            for s in &sources {
                self.chain_custom(frame, st, s, modes.fresh.then_some(original), alone, modes);
            }
            self.cmd.chain.done_with(sources);
            return None;
        }
        if modes.returning {
            // The first one's result ends the function.
            sources.truncate(1);
            sources[0].told.extend(frame.told.iter().cloned());
        }
        self.chain_run(frame, body, line, sources, 0, modes.forked)
    }

    /// The last stage of a command for each source from `next` on; what is left when something
    /// else has to come first.
    fn chain_run(&mut self, frame: &Arc<Frame>, body: &Body, line: u32, sources: Vec<Source>, next: u32, forked: bool) -> Option<Task> {
        if let Some(next) = self.chain_each(frame, &body[line as usize], &sources, next, forked) {
            let at = Place { body: body.clone(), line, stage: 0 };
            return Some(Task::Run { at, sources, next, forked });
        }
        self.cmd.chain.done_with(sources);
        None
    }

    /// The same for sources that stay where they are: the one to go on with later, if any.
    fn chain_each(&mut self, frame: &Frame, l: &Line, sources: &[Source], next: u32, forked: bool) -> Option<u32> {
        let last = l.stages.last().expect("a parse has a stage");
        for (i, s) in sources.iter().enumerate().skip(next as usize) {
            if !self.cmd.chain.free() {
                return Some(i as u32);
            }
            self.chain_one(frame, l, last, s, forked);
        }
        None
    }

    /// One command for one source (`ContextChain.runExecutable`).
    fn chain_one(&mut self, frame: &Frame, line: &Line, st: &Stage, src: &Source, forked: bool) {
        self.cmd.chain.quota -= 1;
        // The command acts on the source's dimension.
        self.enter(src.dim);
        let result = (line.run)(self, &Args { st }, src);
        share::stamp(&mut self.cmd.chain.stamps, line.changes);
        let given = match result {
            Ok(n) => {
                self.tell_result(&src.told, true, n);
                if forked { 1 } else { n }
            }
            Err(e) => {
                self.tell_result(&src.told, false, 0);
                if !forked {
                    return self.chain_error(src, e, false);
                }
                if self.asked_by(src) {
                    self.chain_error(src, e, true);
                }
                0
            }
        };
        if let Some(tr) = self.cmd.trace.as_mut() {
            tr.on_return(frame.depth as i32, &line.text.read(), given);
        }
    }

    /// `/function`, `/return` and `/debug function`.
    /// `shared` is the source itself where others hold it already; `alone`: there is no other
    /// that the command runs for.
    fn chain_custom(&mut self, frame: &Arc<Frame>, st: &Stage, src: &Source, shared: Option<&Arc<Source>>, alone: bool, modes: Modes) {
        self.enter(src.dim);
        let a = Args { st };
        let done = match st.custom {
            Some(Custom::Return(value)) => {
                self.tell_result(&src.told, value.is_some(), value.unwrap_or(0));
                self.tell_result(&frame.told, value.is_some(), value.unwrap_or(0));
                return self.cmd.chain.discard(frame);
            }
            Some(Custom::Debug) => self.debug_function(frame, &a, src, modes.returning),
            _ => self.cmd_function(frame, &a, src, shared, alone, modes.returning),
        };
        if let Err(e) = done {
            self.chain_error(src, e, modes.forked);
            self.tell_result(&src.told, false, 0);
        }
    }

    /// `FunctionCommand.queueFunctions`.
    pub(super) fn chain_functions(&mut self, frame: &Arc<Frame>, list: &[Arc<functions::Function>], args: Option<&crate::nbt::Compound>, src: &Source, shared: Option<&Arc<Source>>, alone: bool, returning: bool) -> CResult<()> {
        let by = Self::function_source(src, shared);
        let mut told = src.told.clone();
        let mut sum = None;
        if returning {
            // The first function that returns ends the one that calls, too.
            told.extend(frame.told.iter().cloned());
        } else if list.len() > 1 && !told.is_empty() {
            let i = self.cmd.chain.sums.len() as u32;
            self.cmd.chain.sums.push(Sum::default());
            sum = Some((i, std::mem::replace(&mut told, smallvec![Told::Sum(i)])));
        }
        for f in list {
            let body = self.instantiate(f, args).map_err(|e| CmdError::tr("commands.function.instantiationFailure", vec![t(&f.id), e]))?;
            let mut told = told.clone();
            if !src.silent {
                let caller = Source { told: Hearers::new(), ..src.clone() };
                told.insert(0, Told::Caller(Arc::new((caller, f.id.clone()))));
            }
            let c = &mut self.cmd.chain;
            if alone && list.len() == 1 && c.nested < NESTED && c.free() {
                c.ended = false;
                let depth = frame.depth + 1;
                self.chain_nested(frame, Frame { depth, ends: if returning { frame.ends } else { depth }, told, falls: false }, body, by);
                let c = &mut self.cmd.chain;
                if !returning {
                    c.ended = false;
                } else if c.free() && !c.ended {
                    self.chain_fall(frame);
                } else if !c.ended {
                    c.new.push((frame.clone(), Task::Fall));
                    c.ended = true;
                }
                return Ok(());
            }
            let call = Task::Call { body, src: by.clone(), told, inner: returning, traced: false };
            self.cmd.chain.new.push((frame.clone(), call));
        }
        if returning {
            self.cmd.chain.new.push((frame.clone(), Task::Fall));
        } else if let Some((sum, told)) = sum {
            self.cmd.chain.new.push((frame.clone(), Task::Total { sum, told }));
        }
        Ok(())
    }

    /// `/debug function`: the functions are called one after the other and written down.
    pub(super) fn chain_traced(&mut self, frame: &Arc<Frame>, bodies: Called, src: Source, then: (Source, Text)) {
        let src = Arc::new(src);
        for body in bodies {
            let call = Task::Call { body, src: src.clone(), told: Hearers::new(), inner: false, traced: true };
            self.cmd.chain.new.push((frame.clone(), call));
        }
        self.cmd.chain.new.push((frame.clone(), Task::Say(Box::new(then))));
    }

    /// `execute if|unless function` (`scheduleFunctionConditionsAndTest`): for each source the
    /// first function that returns decides, nothing returned is 0; then those that passed go on.
    /// Those are returned where all is done already.
    fn chain_if_function(&mut self, frame: &Arc<Frame>, at: Place, st: &Stage, modes: Modes, original: &Arc<Source>, sources: Vec<Source>) -> Option<Vec<Source>> {
        let functions = match self.function_arg(&Args { st }, "name") {
            Ok((_, list)) => list,
            Err(e) => {
                self.chain_error(original, e, modes.forked);
                return None;
            }
        };
        // (Of an empty tag nothing comes, for `unless` neither.)
        if functions.is_empty() {
            return None;
        }
        let mut bodies = Called::with_capacity(functions.len());
        for f in &functions {
            match self.instantiate(f, None) {
                Ok(body) => bodies.push(body),
                // Those after it are left out.
                Err(e) => {
                    self.chain_error(original, CmdError::tr("commands.execute.function.instantiationFailure", vec![t(&f.id), e]), modes.forked);
                    break;
                }
            }
        }
        let want = st.words.get(1) == Some(&"if");
        let c = &mut self.cmd.chain;
        let list = c.lists.len() as u32;
        let shared = modes.fresh.then_some(original);
        if let ([source], [_], true) = (&sources[..], &bodies[..], c.nested < NESTED && c.free()) {
            let (src, body) = (Self::function_source(source, shared), bodies.swap_remove(0));
            let told = smallvec![Told::Passes { want, list, source: 0 }];
            c.lists.push(Waiting { all: sources, passed: SmallVec::new() });
            let depth = frame.depth + 1;
            let ended = std::mem::take(&mut c.ended);
            self.chain_nested(frame, Frame { depth: depth + 1, ends: depth, told, falls: true }, body, src);
            let c = &mut self.cmd.chain;
            c.ended = ended;
            if c.free() {
                c.lists.truncate(list as usize + 1);
                return c.lists.pop().map(Waiting::go_on);
            }
            c.new.push((frame.clone(), Task::GoList { at, modes, original: original.clone(), list }));
            return None;
        }
        for (i, source) in sources.iter().enumerate() {
            let src = Self::function_source(source, shared);
            let told = smallvec![Told::Passes { want, list, source: i as u32 }];
            c.new.push((frame.clone(), match &bodies[..] {
                [body] => Task::Asked { body: body.clone(), src, told },
                _ => Task::Isolated { bodies: bodies.clone(), src, told },
            }));
        }
        c.lists.push(Waiting { all: sources, passed: SmallVec::new() });
        c.new.push((frame.clone(), Task::GoList { at, modes, original: original.clone(), list }));
        None
    }

    /// `ExecutionCommandSource.handleError`.
    fn chain_error(&mut self, src: &Source, e: CmdError, forked: bool) {
        // (What breaks the whole chain is told at its end.)
        // (A plugin that asks how a command went is told also what the game keeps to itself.)
        let forked = forked && !self.asked_by(src);
        if self.cmd.chain.broken || self.unheard(src) || forked && self.cmd.trace.is_none() {
            return;
        }
        let msg = e.into_msg();
        self.trace_error(&msg);
        if !forked {
            self.fail(src, msg);
        }
    }

    /// Whether a plugin runs this quietly, and wants to know how it goes.
    fn asked_by(&self, src: &Source) -> bool {
        self.cmd.asked.is_some() && src.origin == Origin::Console
    }

    /// How a command or a function ended.
    fn tell_result(&mut self, told: &[Told], ok: bool, n: i32) {
        for t in told {
            // (The one before may just have ended it all.)
            if self.cmd.chain.broken {
                return;
            }
            match t {
                Told::Store(s) => {
                    self.store_result(s, ok, n);
                    share::stamp(&mut self.cmd.chain.stamps, s.target.changes());
                }
                Told::Caller(by) => self.ok(&by.0, Text::tr("commands.function.result", vec![super::t(&by.1), super::t(n)]), true),
                Told::Sum(i) => {
                    let s = &mut self.cmd.chain.sums[*i as usize];
                    s.so_far = Some(s.so_far.unwrap_or(0).wrapping_add(n));
                }
                Told::Passes { want, list, source } => {
                    if (n != 0) == *want {
                        self.cmd.chain.lists[*list as usize].passed.push(*source);
                    }
                }
            }
        }
    }
}

/// A plugin that runs a command quietly is told whether it worked.
pub(super) fn asked() -> Hearers {
    smallvec![Told::Store(Arc::new(Store { success: true, target: StoreTarget::Asked }))]
}

/// A running command block counts the commands that succeed.
pub(super) fn counted() -> Hearers {
    smallvec![Told::Store(Arc::new(Store { success: true, target: StoreTarget::CommandBlock }))]
}
