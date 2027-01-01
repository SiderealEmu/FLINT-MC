//! `/test` and the GameTest framework (vanilla `net.minecraft.gametest.framework`): test
//! instances and test environments (registries from the vanilla data and the data packs),
//! test instance blocks (their block entity data, structures, barriers), the runner
//! (batches by environment and dimension, a grid of structures by the source, setup ticks,
//! time-outs, retries, summaries) and test blocks (start, log, fail, accept).
//!
//! Vanilla ticks the tests after the levels (`GameTestTicker` in `tickChildren`); so does
//! Flint (`gametest_tick`, from `run_tick`).

use super::super::update::P;
use super::*;
use crate::nbt::{Compound, Tag};
use crate::world::dim::Dim;
use crate::world::worldgen::feature::level::P as GP;
use crate::world::worldgen::structure::piece::{Mirror, Rotation};
use crate::world::worldgen::structure::template;
use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Instant;

// ---------------------------------------------------------------- registries

/// `GameTestInstance` with its `TestData`.
#[derive(Clone, Debug)]
pub(super) struct TestDef {
    id: String,
    /// `function` tests name a test function; `block_based` ones have none.
    function: Option<String>,
    env: EnvRef,
    dim: Dim,
    structure: String,
    max_ticks: i32,
    setup_ticks: i32,
    required: bool,
    rotation: Rotation,
    manual_only: bool,
    max_attempts: i32,
    required_successes: i32,
    sky_access: bool,
    padding: i32,
}

impl TestDef {
    /// `GameTestInstance.describe`: the test's type (and function), structure, batch and
    /// dimension, one row each, as the test instance block screen shows them.
    fn describe(&self) -> Text {
        let row = |key: &str, value: Text| Text::tr(key, vec![value.color("blue")]).append(Text::plain("\n"));
        let info = row("test_instance.description.structure", Text::plain(self.structure.clone()))
            .append(row("test_instance.description.batch", Text::plain(self.env.name())))
            .append(row("test_instance.description.dimension", Text::plain(self.dim.key())));
        match &self.function {
            Some(f) => row("test_instance.description.type", Text::key("test_instance.type.function")).append(row("test_instance.description.function", Text::plain(f.clone()))).append(info),
            None => row("test_instance.description.type", Text::key("test_instance.type.block_based")).append(info),
        }
    }
}

/// A `Holder<TestEnvironmentDefinition>`: a registered environment or one written inline.
#[derive(Clone, Debug, PartialEq)]
enum EnvRef {
    Named(String),
    Inline(Box<EnvDef>),
}

impl EnvRef {
    /// `Holder.getRegisteredName`.
    fn name(&self) -> String {
        match self {
            EnvRef::Named(id) => id.clone(),
            EnvRef::Inline(_) => "[unregistered]".into(),
        }
    }

    fn resolve(&self) -> EnvDef {
        match self {
            EnvRef::Named(id) => env_def(id).unwrap_or(EnvDef::AllOf(Vec::new())),
            EnvRef::Inline(d) => (**d).clone(),
        }
    }
}

/// `TestEnvironmentDefinition` (each type's fields).
#[derive(Clone, Debug, PartialEq)]
enum EnvDef {
    AllOf(Vec<EnvRef>),
    ClockTime(usize, i64),
    Difficulty(u8),
    Functions(Option<String>, Option<String>),
    GameRules(Vec<(String, i32)>),
    /// Timelines change environment attributes, which Flint does not model yet.
    Timelines,
    Weather(u8),
}

/// What an environment's `setup` saved for its `teardown`.
enum Saved {
    AllOf(Vec<(EnvDef, Saved)>),
    Clock(usize, i64),
    Difficulty(u8),
    Unit,
    GameRules(Vec<(String, i32)>),
    Weather(u8),
}

fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

fn bool_of(t: Option<&Tag>, default: bool) -> bool {
    match t {
        Some(Tag::Byte(b)) => *b != 0,
        Some(Tag::Int(i)) => *i != 0,
        _ => default,
    }
}

fn int_of(t: Option<&Tag>) -> Option<i32> {
    match t {
        Some(Tag::Int(i)) => Some(*i),
        Some(Tag::Byte(b)) => Some(*b as i32),
        Some(Tag::Short(s)) => Some(*s as i32),
        Some(Tag::Long(l)) => i32::try_from(*l).ok(),
        _ => None,
    }
}

fn rotation_of(s: &str) -> Option<Rotation> {
    Some(match s {
        "none" => Rotation::None,
        "clockwise_90" => Rotation::Cw90,
        "180" => Rotation::Cw180,
        "counterclockwise_90" => Rotation::Ccw90,
        _ => return None,
    })
}

fn rotation_name(r: Rotation) -> &'static str {
    match r {
        Rotation::None => "none",
        Rotation::Cw90 => "clockwise_90",
        Rotation::Cw180 => "180",
        Rotation::Ccw90 => "counterclockwise_90",
    }
}

fn dim_of(id: &str) -> Option<Dim> {
    Dim::all().find(|d| d.key() == full(id))
}

fn env_ref(t: &Tag) -> Result<EnvRef, String> {
    match t {
        Tag::String(s) => Ok(EnvRef::Named(full(s))),
        Tag::Compound(c) => Ok(EnvRef::Inline(Box::new(env_from(c)?))),
        _ => Err("Not a string or a map".into()),
    }
}

fn env_from(c: &Compound) -> Result<EnvDef, String> {
    let ty = c.str("type").ok_or("No key type")?;
    Ok(match ty.strip_prefix("minecraft:").unwrap_or(ty) {
        "all_of" => {
            let defs = match c.get("definitions") {
                Some(Tag::List(_, l)) => l.iter().map(env_ref).collect::<Result<Vec<_>, _>>()?,
                _ => return Err("No key definitions".into()),
            };
            EnvDef::AllOf(defs)
        }
        "clock_time" => {
            let clock = full(c.str("clock").ok_or("No key clock")?);
            let i = crate::game::envattr::clock_by_id(&clock).ok_or_else(|| format!("Unknown clock {clock}"))?;
            EnvDef::ClockTime(i, int_of(c.get("time")).ok_or("No key time")?.max(0) as i64)
        }
        "difficulty" => {
            let d = ["peaceful", "easy", "normal", "hard"].iter().position(|n| Some(*n) == c.str("difficulty")).ok_or("Unknown difficulty")?;
            EnvDef::Difficulty(d as u8)
        }
        "function" => EnvDef::Functions(c.str("setup").map(full), c.str("teardown").map(full)),
        "game_rules" => {
            let Some(Tag::Compound(rules)) = c.get("rules") else { return Err("No key rules".into()) };
            let mut out = Vec::new();
            for (k, v) in &rules.0 {
                let short = k.strip_prefix("minecraft:").unwrap_or(k).to_string();
                out.push((short, int_of(Some(v)).unwrap_or(0)));
            }
            EnvDef::GameRules(out)
        }
        "timeline_attributes" => EnvDef::Timelines,
        "weather" => {
            let w = ["clear", "rain", "thunder"].iter().position(|n| Some(*n) == c.str("weather")).ok_or("Unknown weather")?;
            EnvDef::Weather(w as u8)
        }
        other => return Err(format!("Unknown environment type {other}")),
    })
}

fn env_def(id: &str) -> Option<EnvDef> {
    let Tag::Compound(c) = crate::game::predicate::registry_entry("test_environment", id)? else { return None };
    match env_from(&c) {
        Ok(d) => Some(d),
        Err(e) => {
            log::error!("Couldn't read test environment {id}: {e}");
            None
        }
    }
}

/// A registered test instance, decoded (`GameTestInstance.DIRECT_CODEC`).
pub(super) fn test_def(id: &str) -> Option<TestDef> {
    let id = full(id);
    let Tag::Compound(c) = crate::game::predicate::registry_entry("test_instance", &id)? else { return None };
    let decode = || -> Result<TestDef, String> {
        let ty = c.str("type").ok_or("No key type")?;
        let function = match ty.strip_prefix("minecraft:").unwrap_or(ty) {
            "function" => Some(full(c.str("function").ok_or("No key function")?)),
            "block_based" => None,
            other => return Err(format!("Unknown test type {other}")),
        };
        Ok(TestDef {
            id: id.clone(),
            function,
            env: env_ref(c.get("environment").ok_or("No key environment")?)?,
            dim: match c.str("dimension") {
                Some(d) => dim_of(d).ok_or_else(|| format!("Unknown dimension {d}"))?,
                None => Dim::Overworld,
            },
            structure: full(c.str("structure").ok_or("No key structure")?),
            max_ticks: int_of(c.get("max_ticks")).filter(|&n| n > 0).ok_or("max_ticks")?,
            setup_ticks: int_of(c.get("setup_ticks")).unwrap_or(0).max(0),
            required: bool_of(c.get("required"), true),
            rotation: c.str("rotation").and_then(rotation_of).unwrap_or(Rotation::None),
            manual_only: bool_of(c.get("manual_only"), false),
            max_attempts: int_of(c.get("max_attempts")).unwrap_or(1).max(1),
            required_successes: int_of(c.get("required_successes")).unwrap_or(1).max(1),
            sky_access: bool_of(c.get("sky_access"), false),
            padding: int_of(c.get("padding")).unwrap_or(0).clamp(0, 128),
        })
    };
    match decode() {
        Ok(d) => Some(d),
        Err(e) => {
            log::error!("Couldn't read test instance {id}: {e}");
            None
        }
    }
}

/// Every test instance id, in registry order (sorted, as data packs load them).
pub(super) fn test_ids() -> Vec<String> {
    let mut ids: Vec<String> = crate::data::items::datapack_list("test_instance/")
        .filter_map(|p| p.strip_prefix("test_instance/").map(|n| format!("minecraft:{n}")))
        .collect();
    ids.extend(crate::game::predicate::pack_ids("test_instance"));
    ids.sort();
    ids.dedup();
    ids
}

/// `FilenameUtils.wildcardMatch` (case-sensitive `*` and `?`).
fn wildcard(text: &[u8], pat: &[u8]) -> bool {
    let (mut t, mut p, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while t < text.len() {
        if p < pat.len() && (pat[p] == b'?' || pat[p] == text[t]) {
            t += 1;
            p += 1;
        } else if p < pat.len() && pat[p] == b'*' {
            star = Some(p);
            mark = t;
            p += 1;
        } else if let Some(s) = star {
            p = s + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }
    while p < pat.len() && pat[p] == b'*' {
        p += 1;
    }
    p == pat.len()
}

// ---------------------------------------------------------------- test instance blocks

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Status {
    #[default]
    Cleared,
    Running,
    Finished,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Status::Cleared => "cleared",
            Status::Running => "running",
            Status::Finished => "finished",
        }
    }
}

/// `TestInstanceBlockEntity.Data` plus its error markers.
#[derive(Clone, Debug)]
struct Tib {
    test: Option<String>,
    size: [i32; 3],
    rotation: Rotation,
    ignore_entities: bool,
    status: Status,
    error: Option<Tag>,
    markers: Vec<(P, Tag)>,
}

/// What the test instance block screen sends with an action (`TestInstanceBlockEntity.Data`
/// in `ServerboundTestInstanceBlockActionPacket`).
#[derive(Clone, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct TibRequest {
    pub test: Option<String>,
    pub size: [i32; 3],
    /// 0 none, 1 clockwise 90, 2 180, 3 counterclockwise 90.
    pub rotation: u8,
    pub ignore_entities: bool,
    /// 0 cleared, 1 running, 2 finished.
    pub status: u8,
    /// A text component, as NBT.
    pub error: Option<Tag>,
}

impl Default for Tib {
    fn default() -> Tib {
        Tib { test: None, size: [0; 3], rotation: Rotation::None, ignore_entities: false, status: Status::Cleared, error: None, markers: Vec::new() }
    }
}

impl Tib {
    fn read(c: Option<&Compound>) -> Tib {
        let mut t = Tib::default();
        let Some(c) = c else { return t };
        if let Some(d) = c.compound("data") {
            let size = match d.get("size") {
                Some(Tag::IntArray(a)) if a.len() == 3 => Some([a[0], a[1], a[2]]),
                Some(Tag::List(_, l)) if l.len() == 3 => Some([int_of(l.first()).unwrap_or(0), int_of(l.get(1)).unwrap_or(0), int_of(l.get(2)).unwrap_or(0)]),
                _ => None,
            };
            let rotation = d.str("rotation").and_then(rotation_of);
            let status = match d.str("status") {
                Some("cleared") => Some(Status::Cleared),
                Some("running") => Some(Status::Running),
                Some("finished") => Some(Status::Finished),
                _ => None,
            };
            // The codec needs every field but the optional ones; a bad record keeps the default.
            if let (Some(size), Some(rotation), Some(status), Some(ignore)) = (size, rotation, status, d.get("ignore_entities")) {
                t.test = d.str("test").map(full);
                t.size = size;
                t.rotation = rotation;
                t.ignore_entities = bool_of(Some(ignore), false);
                t.status = status;
                t.error = d.get("error_message").cloned();
            }
        }
        if let Some(l) = c.list("errors") {
            for e in l {
                let Some(e) = e.as_compound() else { continue };
                let pos = match e.get("pos") {
                    Some(Tag::IntArray(a)) if a.len() == 3 => [a[0], a[1], a[2]],
                    _ => continue,
                };
                if let Some(text) = e.get("text") {
                    t.markers.push((pos, text.clone()));
                }
            }
        }
        t
    }

    fn write(&self) -> Compound {
        let mut d = Compound::new();
        if let Some(id) = &self.test {
            d.insert("test", Tag::String(id.clone()));
        }
        d.insert("size", Tag::IntArray(self.size.to_vec()));
        d.insert("rotation", Tag::String(rotation_name(self.rotation).into()));
        d.insert("ignore_entities", Tag::Byte(self.ignore_entities as i8));
        d.insert("status", Tag::String(self.status.name().into()));
        if let Some(e) = &self.error {
            d.insert("error_message", e.clone());
        }
        let mut c = Compound::new();
        c.insert("data", Tag::Compound(d));
        if !self.markers.is_empty() {
            let list = self
                .markers
                .iter()
                .map(|(p, text)| {
                    let mut m = Compound::new();
                    m.insert("pos", Tag::IntArray(p.to_vec()));
                    m.insert("text", text.clone());
                    Tag::Compound(m)
                })
                .collect();
            c.insert("errors", Tag::List(10, list));
        }
        // Vanilla's codec builds a `CompoundTag`: keys in Java `HashMap` order.
        let mut t = Tag::Compound(c);
        crate::nbt::java_map_order(&mut t);
        match t {
            Tag::Compound(c) => c,
            _ => unreachable!(),
        }
    }

    fn def(&self) -> Option<TestDef> {
        self.test.as_deref().and_then(test_def)
    }

    fn padding(&self) -> i32 {
        self.def().map_or(0, |d| d.padding)
    }

    /// `getRotation`: the test's own rotation turned by the block's.
    fn rot(&self) -> Rotation {
        self.def().map_or(Rotation::None, |d| d.rotation).then(self.rotation)
    }

    fn transformed_size(&self) -> [i32; 3] {
        let s = self.size;
        if matches!(self.rot(), Rotation::Cw90 | Rotation::Ccw90) { [s[2], s[1], s[0]] } else { s }
    }

    fn name(&self) -> Text {
        match &self.test {
            Some(id) => Text::plain(id.clone()),
            None => Text::key("test_instance_block.invalid_test"),
        }
    }
}

/// A block-aligned box, both corners inside.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bb {
    min: P,
    max: P,
}

impl Bb {
    fn corners(a: P, b: P) -> Bb {
        Bb { min: [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])], max: [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])] }
    }
    fn inflate(self, n: i32) -> Bb {
        Bb { min: [self.min[0] - n, self.min[1] - n, self.min[2] - n], max: [self.max[0] + n, self.max[1] + n, self.max[2] + n] }
    }
    fn contains(&self, p: P) -> bool {
        (0..3).all(|i| p[i] >= self.min[i] && p[i] <= self.max[i])
    }
    fn chunks(&self) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        for cz in self.min[2] >> 4..=self.max[2] >> 4 {
            for cx in self.min[0] >> 4..=self.max[0] >> 4 {
                out.push((cx, cz));
            }
        }
        out
    }
    /// The box as an AABB (`AABB.of`): the far corner is one block further.
    fn aabb(&self) -> ([f64; 3], [f64; 3]) {
        (
            [self.min[0] as f64, self.min[1] as f64, self.min[2] as f64],
            [self.max[0] as f64 + 1.0, self.max[1] as f64 + 1.0, self.max[2] as f64 + 1.0],
        )
    }
}

fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn gp(p: P) -> GP {
    GP::new(p[0], p[1], p[2])
}

fn ungp(p: GP) -> P {
    [p.x, p.y, p.z]
}

/// `TestInstanceBlockEntity.getStructurePos`.
fn structure_pos(pos: P, t: &Tib) -> P {
    let pad = t.padding();
    add(pos, [pad, pad + 1, pad + 1])
}

fn structure_bb(pos: P, t: &Tib) -> Bb {
    let a = structure_pos(pos, t);
    let s = t.transformed_size();
    Bb::corners(a, [a[0] + s[0] - 1, a[1] + s[1] - 1, a[2] + s[2] - 1])
}

fn test_bb(pos: P, t: &Tib) -> Bb {
    structure_bb(pos, t).inflate(t.padding())
}

/// `getStartCorner`: where the rotated template's origin lands.
fn start_corner(pos: P, t: &Tib) -> P {
    let s = t.size;
    let nw = structure_pos(pos, t);
    match t.rot() {
        Rotation::None => nw,
        Rotation::Cw90 => add(nw, [s[2] - 1, 0, 0]),
        Rotation::Cw180 => add(nw, [s[0] - 1, 0, s[2] - 1]),
        Rotation::Ccw90 => add(nw, [0, 0, s[0] - 1]),
    }
}

fn block_index(name: &str) -> u16 {
    let r = registry();
    r.block(name).map_or(u16::MAX, |b| r.block_index(b.base))
}

/// The block index of `test_block` (redstone and neighbour updates ask for it).
pub(in crate::game::sim) fn test_block_index() -> u16 {
    static I: OnceLock<u16> = OnceLock::new();
    *I.get_or_init(|| block_index("test_block"))
}

fn test_instance_index() -> u16 {
    static I: OnceLock<u16> = OnceLock::new();
    *I.get_or_init(|| block_index("test_instance_block"))
}

fn default_state(name: &str) -> u16 {
    registry().block(name).map_or(0, |b| b.default)
}

// ---------------------------------------------------------------- the runner

#[derive(Clone, Copy, Debug)]
struct Retry {
    tries: i32,
    halt: bool,
}

impl Retry {
    const NONE: Retry = Retry { tries: 1, halt: true };
    fn unlimited(self) -> bool {
        self.tries < 1
    }
    fn tries_left(self, attempts: i32, successes: i32) -> bool {
        let failures = attempts != successes;
        let more = self.unlimited() || attempts < self.tries;
        more && (!failures || !self.halt)
    }
    fn has_retries(self) -> bool {
        self.tries != 1
    }
}

/// A `GameTestException`: its description (assertions only: other errors show their
/// message), `getMessage`, the error it wraps and the position it marks.
#[derive(Clone, Debug)]
struct Failure {
    desc: Option<Text>,
    msg: String,
    cause: Option<Box<Failure>>,
    marker: Option<(P, Text)>,
}

impl Failure {
    /// `GameTestAssertException`: "<message> (at tick <n>)".
    fn assert(message: Text, tick: i32) -> Failure {
        let desc = Text::tr_raw("test.error.tick", vec![message.0, Tag::Int(tick)]);
        Failure { msg: desc.to_plain(), desc: Some(desc), cause: None, marker: None }
    }
    /// `GameTestAssertPosException`.
    fn at(message: Text, abs: P, rel: P, tick: i32) -> Failure {
        let mut args = vec![message.0.clone()];
        args.extend(abs.iter().chain(rel.iter()).map(|&v| Tag::Int(v)));
        args.push(Tag::Int(tick));
        let desc = Text::tr_raw("test.error.position", args);
        Failure { msg: desc.to_plain(), desc: Some(desc), cause: None, marker: Some((abs, message)) }
    }
    /// Any other `GameTestException` (time-outs, unknown errors) by its message.
    fn other(msg: String) -> Failure {
        Failure { desc: None, msg, cause: None, marker: None }
    }
    /// `Util.describeError`: the innermost error's message.
    fn describe(&self) -> String {
        match &self.cause {
            Some(c) => c.describe(),
            None => self.msg.clone(),
        }
    }
    /// What the test instance block shows (`reportFailure`).
    fn block_text(&self) -> Text {
        self.desc.clone().unwrap_or_else(|| Text::plain(self.describe()))
    }
    /// What chat says (`visualizeFailedTest`).
    fn chat(&self) -> String {
        match &self.cause {
            Some(c) => format!("{} cause: {}", self.msg, c.describe()),
            None => self.msg.clone(),
        }
    }
}

/// `GameTestInfo`.
struct Info {
    test: Arc<TestDef>,
    pos: Option<P>,
    dim: Dim,
    extra_rot: Rotation,
    retry: Retry,
    placed: bool,
    chunks_loaded: bool,
    tick: i32,
    started: bool,
    done: bool,
    error: Option<Failure>,
    /// `onEachTick` (block-based tests): the check runs on ticks from..until.
    each_tick: Option<(i32, i32)>,
    timer: Option<Instant>,
    run_ms: u128,
    /// Its `ReportGameListener` (shared with its reruns).
    report: usize,
    /// Followed by the command's summary (`MultipleTestTracker`).
    tracked: bool,
}

impl Info {
    fn new(test: Arc<TestDef>, extra_rot: Rotation, retry: Retry, report: usize) -> Info {
        Info {
            dim: test.dim,
            test,
            pos: None,
            extra_rot,
            retry,
            placed: false,
            chunks_loaded: false,
            tick: 0,
            started: false,
            done: false,
            error: None,
            each_tick: None,
            timer: None,
            run_ms: 0,
            report,
            tracked: false,
        }
    }

    fn rotation(&self) -> Rotation {
        self.test.rotation.then(self.extra_rot)
    }

    fn elapsed_ms(&self) -> u128 {
        match self.timer {
            Some(t) if !self.done => t.elapsed().as_millis(),
            _ => self.run_ms,
        }
    }

    fn finish(&mut self) {
        if !self.done {
            self.done = true;
            if let Some(t) = self.timer {
                self.run_ms = t.elapsed().as_millis();
            }
        }
    }

    fn fail(&mut self, f: Failure) {
        self.error = Some(f);
    }

    fn fail_msg(&mut self, message: Text) {
        let tick = self.tick;
        self.fail(Failure::assert(message, tick));
    }
}

struct Batch {
    index: usize,
    infos: Vec<usize>,
    env: EnvRef,
    dim: Dim,
}

/// `StructureGridSpawner` state for one dimension.
struct Grid {
    first: P,
    next: P,
    row_min: [f64; 3],
    row_max: [f64; 3],
    count: i32,
    last_batch: Vec<usize>,
}

/// `StructureGridSpawner`.
struct GridSpawner {
    per_row: i32,
    clear_on_batch: bool,
    /// Who asked: the first corner is by them (`createTestPositionAround`).
    src: Source,
    grids: Vec<(Dim, Grid)>,
}

/// `GameTestRunner` with its listeners: the command's summary, the batch messages and the
/// failed-test memory.
struct Runner {
    batches: Vec<Batch>,
    infos: Vec<Info>,
    reports: Vec<(i32, i32)>,
    rerun: Vec<usize>,
    stopped: bool,
    env: Option<(EnvDef, Saved, Dim)>,
    grid: Option<GridSpawner>,
    /// Existing structures go in place (`IN_PLACE`), or on the grid too (`/test verify`).
    existing_on_grid: bool,
    halt_on_error: bool,
    clear_between: bool,
    batch_size: usize,
    src: Source,
    /// The current batch and the tests it waits for.
    current: Option<(usize, Vec<usize>)>,
    dims: Vec<Dim>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum TickState {
    #[default]
    Idle,
    Running,
    Halting,
}

/// A test block's live state: `powered` (also saved) and `triggered` (not saved).
#[derive(Clone, Copy, Default)]
struct TestBlockLive {
    powered: bool,
    triggered: bool,
}

/// Where test instance blocks are, so `/test` finds them in chunks that are not loaded
/// (vanilla asks its point-of-interest storage, which Flint does not keep). Saved in
/// `data/flint/test_instances.dat`.
#[derive(Default)]
struct Known {
    blocks: std::collections::BTreeSet<(usize, P)>,
    path: Option<std::path::PathBuf>,
    dirty: bool,
}

impl Known {
    fn load(dir: &std::path::Path) -> Known {
        let path = dir.join("data/flint/test_instances.dat");
        let mut k = Known { blocks: Default::default(), path: Some(path.clone()), dirty: false };
        if let Ok(root) = crate::world::read_gzip_nbt(&path) {
            for e in root.list("blocks").unwrap_or(&[]) {
                if let Tag::IntArray(a) = e {
                    if a.len() == 4 && (0..3).contains(&a[0]) {
                        k.blocks.insert((a[0] as usize, [a[1], a[2], a[3]]));
                    }
                }
            }
        }
        k
    }

    fn set(&mut self, d: Dim, p: P, on: bool) {
        let changed = if on { self.blocks.insert((d.index(), p)) } else { self.blocks.remove(&(d.index(), p)) };
        self.dirty |= changed;
    }

    fn save(&mut self) {
        let Some(path) = self.path.as_ref().filter(|_| self.dirty) else { return };
        let mut root = Compound::new();
        root.insert("blocks", Tag::List(11, self.blocks.iter().map(|(d, p)| Tag::IntArray(vec![*d as i32, p[0], p[1], p[2]])).collect()));
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match crate::world::write_gzip_nbt(path, &root) {
            Ok(()) => self.dirty = false,
            Err(e) => log::warn!("could not save {}: {e}", path.display()),
        }
    }
}

/// `GameTestTicker` and `FailedTestTracker`.
#[derive(Default)]
pub(in crate::game::sim) struct GameTests {
    known: Known,
    runner: Option<Runner>,
    ticking: Vec<usize>,
    state: TickState,
    failed: Vec<String>,
    /// The test blocks that were triggered.
    blocks: HashSet<(Dim, P)>,
    /// Replies sent while ticking go to the log for the console (RCON's are lost).
    in_tick: bool,
    /// Test instance blocks whose data changed this tick, in order: like vanilla's chunk
    /// holders, each is sent once at the end of the tick, as it is then.
    changed: Vec<(Dim, P)>,
}

impl GameTests {
    pub(in crate::game::sim) fn load(dir: &std::path::Path) -> GameTests {
        GameTests { known: Known::load(dir), ..Default::default() }
    }

    pub(in crate::game::sim) fn save(&mut self) {
        self.known.save();
    }

    /// Tests are running: the game keeps ticking with nobody online.
    pub(in crate::game::sim) fn active(&self) -> bool {
        self.runner.as_ref().is_some_and(|r| !r.stopped) || !self.ticking.is_empty()
    }
}

/// Which tests a subcommand works on (`TestFinder`): instances or block positions.
enum Find {
    Tests(Vec<Arc<TestDef>>),
    Positions(Vec<(Dim, P)>),
}

impl Sim {
    // ---------- block entity data ----------

    fn tib_at(&self, p: P) -> Option<Tib> {
        if kind::block(self.bs(p)) != test_instance_index() {
            return None;
        }
        Some(Tib::read(self.world.block_entity(p[0], p[1], p[2]).as_ref()))
    }

    /// `TestInstanceBlockEntity.set` / `setChanged`: store and send the data.
    fn set_tib(&mut self, p: P, t: &Tib) {
        let state = self.bs(p);
        if kind::block(state) != test_instance_index() {
            return;
        }
        let c = t.write();
        let dim = self.world.dim();
        self.cmd.gametest.known.set(dim, p, true);
        self.world.set_block_entity(p[0], p[1], p[2], "test_instance_block", c);
        self.tib_changed(p);
    }

    /// `sendBlockUpdated`: the block and its data go out at the end of the tick.
    fn tib_changed(&mut self, p: P) {
        let at = (self.world.dim(), p);
        if !self.cmd.gametest.changed.contains(&at) {
            self.cmd.gametest.changed.push(at);
        }
    }

    /// Send the test instance blocks changed this tick (`ChunkHolder.broadcastChanges`):
    /// the block, then its data.
    pub(in crate::game::sim) fn send_tib_changes(&mut self) {
        if self.cmd.gametest.changed.is_empty() {
            return;
        }
        for (dim, p) in std::mem::take(&mut self.cmd.gametest.changed) {
            self.in_dim(dim, |s| {
                let state = s.bs(p);
                if kind::block(state) != test_instance_index() {
                    return;
                }
                let Some(c) = s.world.block_entity(p[0], p[1], p[2]) else { return };
                s.mark_changed(p);
                s.send_block_changes();
                s.broadcast(Event::BlockEntityData { x: p[0], y: p[1], z: p[2], state, ty: "test_instance_block", data: Arc::new(c) });
            });
        }
    }

    fn update_tib(&mut self, p: P, f: impl FnOnce(&mut Tib)) {
        if let Some(mut t) = self.tib_at(p) {
            f(&mut t);
            self.set_tib(p, &t);
        }
    }

    /// `StructureUtils.clearSpaceForStructure`: air (stone below the floor), no ticks,
    /// no block events, no entities but players.
    fn clear_space(&mut self, bb: Bb) {
        let ground = bb.min[1] - 1;
        let (air, stone) = (default_state("air"), default_state("stone"));
        for y in bb.min[1]..=bb.max[1] {
            for z in bb.min[2]..=bb.max[2] {
                for x in bb.min[0]..=bb.max[0] {
                    let p = [x, y, z];
                    let s = if y < ground { stone } else { air };
                    if registry().block_of(self.bs(p)).name != registry().block_of(s).name {
                        self.containers.remove(&p);
                    }
                    // `BlockInput.place(level, pos, 818)` then `updateNeighborsAt`.
                    self.set_block_flags(p, s, 818);
                    self.update_neighbors_at(p, kind::block(s));
                }
            }
        }
        self.world.here().ticks.lock().blocks.clear_area(bb.min, bb.max);
        self.eng.block_events.retain(|e| !bb.contains(e.0));
        let dim = self.world.dim();
        self.cmd.gametest.blocks.retain(|(d, p)| *d != dim || !bb.contains(*p));
        self.discard_entities_in(bb.aabb());
    }

    /// Discard every entity but players whose box meets an AABB.
    fn discard_entities_in(&mut self, (lo, hi): ([f64; 3], [f64; 3])) {
        let mut gone = Vec::new();
        for e in self.all_ents(false) {
            if self.is_player(e.id) {
                continue;
            }
            let half = e.width as f64 / 2.0;
            let (emin, emax) = ([e.pos[0] - half, e.pos[1], e.pos[2] - half], [e.pos[0] + half, e.pos[1] + e.height as f64, e.pos[2] + half]);
            if (0..3).all(|i| emin[i] < hi[i] && emax[i] > lo[i]) {
                gone.push(e.id);
            }
        }
        let mut removed = Vec::new();
        for id in gone {
            if let Some(m) = self.mobs.list.get_mut(&id) {
                m.removed = true;
            } else if self.remove_light(id).is_some() {
                removed.push(id);
            }
        }
        if !removed.is_empty() {
            self.broadcast(Event::EntitiesRemoved(removed));
        }
    }

    /// `TestInstanceBlockEntity.placeStructure`.
    fn place_tib_structure(&mut self, p: P) -> bool {
        let Some(t) = self.tib_at(p) else { return false };
        let Some(def) = t.def() else { return false };
        let Some(tpl) = template::find(&def.structure) else { return false };
        let corner = start_corner(p, &t);
        // forceLoadChunks
        for (cx, cz) in structure_bb(p, &t).chunks() {
            self.forced.set(cx, cz, true);
        }
        self.keep_forced_loaded();
        self.clear_space(test_bb(p, &t));
        let (lo, hi) = Bb::corners(structure_bb(p, &t).min, structure_bb(p, &t).max).inflate(t.padding()).aabb();
        self.discard_entities_in((lo, hi));
        let settings = template::Settings { rotation: t.rot(), ignore_entities: t.ignore_entities, known_shape: true, ..Default::default() };
        let bb = tpl.bounding_box_for(&settings, gp(corner));
        let (min, max) = ((bb.min_x >> 4, bb.min_z >> 4), (bb.max_x >> 4, bb.max_z >> 4));
        let (cx, cz) = ((min.0 + max.0).div_euclid(2), (min.1 + max.1).div_euclid(2));
        let r = (cx - min.0).max(max.0 - cx).max(cz - min.1).max(max.1 - cz) + 1;
        let mut rand = crate::world::worldgen::rand::Random::legacy(fastrand::i64(..));
        let at = gp(corner);
        self.with_gen_area(cx, cz, r, None, |l| tpl.place_in_world(l, at, at, &settings, &mut rand, 818));
        true
    }

    /// `processStructureBoundary`: the walls and floor around the structure, and its
    /// ceiling unless the test wants sky access.
    fn structure_boundary(&self, p: P, t: &Tib) -> Vec<P> {
        let bb = structure_bb(p, t);
        let ceiling = !t.def().is_some_and(|d| d.sky_access);
        let (low, high) = (add(bb.min, [-1, -1, -1]), add(bb.max, [1, 1, 1]));
        let mut out = Vec::new();
        for y in low[1]..=high[1] {
            for z in low[2]..=high[2] {
                for x in low[0]..=high[0] {
                    let edge = x == low[0] || x == high[0] || z == low[2] || z == high[2] || y == low[1];
                    if edge || (y == high[1] && ceiling) {
                        out.push([x, y, z]);
                    }
                }
            }
        }
        out
    }

    fn encase(&mut self, p: P) {
        let Some(t) = self.tib_at(p) else { return };
        let barrier = default_state("barrier");
        for q in self.structure_boundary(p, &t) {
            if kind::block(self.bs(q)) != test_instance_index() {
                self.set_and_update(q, barrier);
            }
        }
    }

    fn remove_barriers(&mut self, p: P) {
        let Some(t) = self.tib_at(p) else { return };
        let (barrier, air) = (block_index("barrier"), default_state("air"));
        for q in self.structure_boundary(p, &t) {
            if kind::block(self.bs(q)) == barrier {
                self.set_and_update(q, air);
            }
        }
    }

    /// `resetTest`.
    fn reset_tib(&mut self, p: P, src: &Source) {
        self.remove_barriers(p);
        self.update_tib(p, |t| t.markers.clear());
        if self.place_tib_structure(p) {
            let name = self.tib_at(p).map(|t| t.name()).unwrap_or_else(|| Text::plain(""));
            self.tell(src, Text::tr("test_instance_block.reset_success", vec![name]).color("green"));
        }
        self.update_tib(p, |t| {
            t.status = Status::Cleared;
            t.error = None;
        });
    }

    // ---------- the test block and test instance block screens ----------

    /// `handleSetTestBlock`: a game master's test block screen sets its mode and message.
    pub(in crate::game::sim) fn set_test_block(&mut self, id: i32, p: P, mode: u8, message: String) {
        let state = self.bs(p);
        if !self.game_master(id) || kind::block(state) != test_block_index() {
            return;
        }
        let Some(mut c) = self.world.block_entity(p[0], p[1], p[2]) else { return };
        for k in ["id", "x", "y", "z"] {
            c.remove(k);
        }
        let mode = ["start", "log", "fail", "accept"][mode as usize % 4];
        c.insert("mode", Tag::String(mode.into()));
        c.insert("message", Tag::String(message));
        c.insert("powered", Tag::Byte(self.test_block_live(p).powered as i8));
        let mut t = Tag::Compound(c);
        crate::nbt::java_map_order(&mut t);
        let Tag::Compound(c) = t else { return };
        // `setMode` sets the block's state (flags 2), then the data is saved and sent.
        self.set_block_flags(p, registry().with_prop(state, "mode", mode), super::super::update::fl::CLIENTS);
        let state = self.bs(p);
        if kind::block(state) != test_block_index() {
            return;
        }
        self.world.set_block_entity(p[0], p[1], p[2], "test_block", c.clone());
        self.send_block_changes();
        self.broadcast(Event::BlockEntityData { x: p[0], y: p[1], z: p[2], state, ty: "test_block", data: Arc::new(c) });
    }

    /// `handleTestInstanceBlockAction`: the test instance block screen. Query and init ask
    /// what the test is (query also its structure's size); the other actions store the
    /// screen's data first, then reset, save, export or run the test.
    pub(in crate::game::sim) fn test_instance_action(&mut self, id: i32, p: P, action: u8, req: TibRequest) {
        if !self.game_master(id) {
            return;
        }
        let Some(old) = self.tib_at(p) else { return };
        if action <= 1 {
            let def = req.test.as_deref().and_then(test_def);
            let status = match &def {
                Some(d) => d.describe(),
                None => Text::key("test_instance.description.no_test").color("red"),
            };
            let size = if action == 1 { def.as_ref().and_then(|d| template::find(&d.structure)).map(|tpl| [tpl.size.x, tpl.size.y, tpl.size.z]) } else { None };
            if let Some(pl) = self.players.get(&id) {
                pl.send(Event::Cmd(Arc::new(crate::game::command_out::CmdEvent::TestInstanceStatus { status, size })));
            }
            return;
        }
        let status = match req.status {
            1 => Status::Running,
            2 => Status::Finished,
            _ => Status::Cleared,
        };
        let tib = Tib { test: req.test.as_deref().map(full), size: req.size, rotation: Rotation::from_index(req.rotation as i32), ignore_entities: req.ignore_entities, status, error: req.error, markers: old.markers };
        self.set_tib(p, &tib);
        let Some(src) = self.player_source(id) else { return };
        match action {
            3 => self.reset_tib(p, &src),
            4 => {
                self.save_tib(p, &src);
            }
            // `exportTest`: a dedicated server has no test structure folder to export to.
            5 => {
                if self.save_tib(p, &src).is_some() {
                    self.tell(&src, Text::plain("Test structure exporting is disabled").color("red"));
                }
            }
            6 => self.run_tib(p, &src),
            _ => {}
        }
        // `sendBlockUpdated`.
        if self.tib_at(p).is_some() {
            self.tib_changed(p);
        }
    }

    /// `saveTest`: the structure box (air left out) becomes the test's structure, in memory
    /// and in the world's `generated` folder. None when the block names no test.
    fn save_tib(&mut self, p: P, src: &Source) -> Option<String> {
        let tib = self.tib_at(p)?;
        let Some(id) = tib.def().map(|d| d.structure).or_else(|| tib.test.clone()) else {
            self.tell(src, Text::tr("test_instance_block.error.unable_to_save", vec![t(p[0]), t(p[1]), t(p[2])]).color("red"));
            return None;
        };
        let tpl = self.template_from_world(structure_pos(p, &tib), tib.size, !tib.ignore_entities, "", block_index("air"));
        template::store(&id, tpl);
        let _ = template::save(&id);
        Some(id)
    }

    /// `runTest`: the block's own test, where it stands, with no retries; the reports go
    /// to the server's console like a command's.
    fn run_tib(&mut self, p: P, src: &Source) {
        let Some(tib) = self.tib_at(p) else { return };
        let Some(def) = tib.def() else {
            self.tell(src, Text::tr("test_instance_block.error.no_test", vec![t(p[0]), t(p[1]), t(p[2])]).color("red"));
            return;
        };
        if !self.place_tib_structure(p) {
            self.tell(src, Text::tr("test_instance_block.error.no_test_structure", vec![t(p[0]), t(p[1]), t(p[2])]).color("red"));
            return;
        }
        self.update_tib(p, |t| t.markers.clear());
        self.stop_tests();
        self.cmd.gametest.failed.clear();
        self.tell(src, Text::tr("test_instance_block.starting", vec![t(&def.id)]));
        let dim = self.world.dim();
        let mut info = Info::new(Arc::new(def), tib.rotation, Retry::NONE, 0);
        info.pos = Some(p);
        info.dim = dim;
        let console = Source { dim, ..self.server_source(Origin::Console) };
        self.start_runner(vec![info], vec![(0, 0)], None, false, false, false, 50, &console, None);
    }

    // ---------- finding tests ----------

    /// `StructureUtils.findTestBlocks`: test instance blocks within a radius (by squared
    /// distance), chunk by chunk.
    fn find_test_blocks(&mut self, center: P, radius: i32) -> Vec<P> {
        let r2 = radius as i64 * radius as i64;
        let cr = (radius >> 4) + 1;
        let (ccx, ccz) = (center[0] >> 4, center[2] >> 4);
        let dist = |p: &P| -> i64 { (0..3).map(|i| (p[i] - center[i]) as i64).map(|v| v * v).sum() };
        // Known blocks in chunks that are not loaded: load those chunks (they exist).
        let dim = self.world.dim();
        let known: Vec<P> = self.cmd.gametest.known.blocks.iter().filter(|(d, p)| *d == dim.index() && dist(p) <= r2).map(|(_, p)| *p).collect();
        for p in known {
            let cp = ChunkPos::of_block(p[0], p[2]);
            if !self.world.is_loaded(cp) {
                self.world.read_chunk(cp, |_| ());
            }
            if kind::block(self.bs(p)) != test_instance_index() {
                self.cmd.gametest.known.set(dim, p, false);
            }
        }
        let mut out = Vec::new();
        for cz in ccz - cr..=ccz + cr {
            for cx in ccx - cr..=ccx + cr {
                let found: Vec<P> = self
                    .world
                    .with_loaded_chunk(ChunkPos { x: cx, z: cz }, |c| {
                        let mut v: Vec<P> = c
                            .block_entities
                            .values()
                            .filter(|be| be.str("id") == Some("minecraft:test_instance_block"))
                            .filter_map(|be| Some([be.int("x")? as i32, be.int("y")? as i32, be.int("z")? as i32]))
                            .collect();
                        v.sort_by_key(|p| (p[1], p[2], p[0]));
                        v
                    })
                    .unwrap_or_default();
                for p in found {
                    if kind::block(self.bs(p)) != test_instance_index() {
                        continue;
                    }
                    let d: i64 = (0..3).map(|i| (p[i] - center[i]) as i64).map(|v| v * v).sum();
                    if d <= r2 {
                        out.push(p);
                    }
                }
            }
        }
        out
    }

    fn block_pos_of(src: &Source) -> P {
        [src.pos[0].floor() as i32, src.pos[1].floor() as i32, src.pos[2].floor() as i32]
    }

    /// `TestFinder.nearest`: the closest test block (Manhattan distance) within 15.
    fn nearest_test(&mut self, src: &Source) -> Vec<(Dim, P)> {
        let c = Self::block_pos_of(src);
        let dist = |p: &P| (p[0] - c[0]).abs() + (p[1] - c[1]).abs() + (p[2] - c[2]).abs();
        self.find_test_blocks(c, 15).into_iter().min_by_key(dist).map(|p| vec![(src.dim, p)]).unwrap_or_default()
    }

    fn nearby_tests(&mut self, src: &Source, radius: i32) -> Vec<(Dim, P)> {
        self.find_test_blocks(Self::block_pos_of(src), radius).into_iter().map(|p| (src.dim, p)).collect()
    }

    /// `StructureUtils.lookedAtTestPos`: the nearest test block whose structure the look
    /// line (250 blocks) passes through.
    fn looked_at_test(&mut self, src: &Source) -> CResult<Vec<(Dim, P)>> {
        // Vanilla looks from the source's entity; with none it fails with a null pointer
        // (the generic error).
        let Some(e) = src.entity.and_then(|id| self.ent_anywhere(id)) else { return Err(CmdError::key("command.failed")) };
        let eye = [e.pos[0], e.pos[1] + e.eye as f64, e.pos[2]];
        let (yaw, pitch) = (e.rot[0].to_radians() as f64, e.rot[1].to_radians() as f64);
        let look = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
        let end = [eye[0] + look[0] * 250.0, eye[1] + look[1] * 250.0, eye[2] + look[2] * 250.0];
        let c = Self::block_pos_of(src);
        let mut hits: Vec<P> = self
            .find_test_blocks(c, 250)
            .into_iter()
            .filter(|&p| self.tib_at(p).is_some_and(|t| clip_aabb(structure_bb(p, &t).aabb(), eye, end)))
            .collect();
        let d2 = |p: &P| (0..3).map(|i| (p[i] as f64 - c[i] as f64).powi(2)).sum::<f64>();
        hits.sort_by(|a, b| d2(a).total_cmp(&d2(b)));
        Ok(hits.into_iter().take(1).map(|p| (src.dim, p)).collect())
    }


    /// `ResourceSelectorArgument.getAndLookupSelectedResources`.
    fn selected_tests(&self, a: &Args) -> CResult<Vec<Arc<TestDef>>> {
        let raw = a.str("tests").unwrap_or("");
        let pattern = if raw.contains(':') { raw.to_string() } else { format!("minecraft:{raw}") };
        let found: Vec<Arc<TestDef>> = test_ids().into_iter().filter(|id| wildcard(id.as_bytes(), pattern.as_bytes())).filter_map(|id| test_def(&id)).map(Arc::new).collect();
        if found.is_empty() {
            return Err(CmdError::tr("argument.resource_selector.not_found", vec![t(&pattern), t("minecraft:test_instance")]));
        }
        Ok(found)
    }

    // ---------- the command ----------

    pub(super) fn cmd_test(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let path = a.path();
        let sub = path.get(1).copied().unwrap_or("");
        match sub {
            "create" => self.test_create(a, src),
            "pos" => self.test_pos(a.str("var").unwrap_or("pos"), src),
            "stop" => {
                self.stop_tests();
                Ok(1)
            }
            "locate" => {
                let tests = self.selected_tests(a)?;
                self.test_locate(tests, src)
            }
            "clearall" => {
                let radius = if a.has("radius") { (a.int("radius").unwrap_or(0) as i64).clamp(0, 1024) as i32 } else { 250 };
                let found = self.nearby_tests(src, radius);
                self.test_clear(found, src)
            }
            "clearthese" => {
                let found = self.nearby_tests(src, 250);
                self.test_clear(found, src)
            }
            "clearthat" => {
                // Vanilla stops the running tests before its finder fails (no entity).
                self.stop_tests();
                let found = self.looked_at_test(src)?;
                self.test_clear(found, src)
            }
            "resetclosest" | "resetthese" | "resetthat" => {
                let found = match sub {
                    "resetclosest" => self.nearest_test(src),
                    "resetthese" => self.nearby_tests(src, 250),
                    _ => {
                        self.stop_tests();
                        self.looked_at_test(src)?
                    }
                };
                self.test_reset(found, src)
            }
            "verify" => {
                let tests = self.selected_tests(a)?;
                self.test_verify(Find::Tests(tests), src)
            }
            _ => {
                let retry = if a.has("numberOfTimes") { Retry { tries: a.int("numberOfTimes").unwrap_or(1), halt: a.has("untilFailed") && a.get("untilFailed").is_some_and(|v| matches!(v, Arg::Bool(true))) } } else { Retry::NONE };
                let steps = a.int("rotationSteps").unwrap_or(0);
                let per_row = a.int("testsPerRow").unwrap_or(8);
                let find = match sub {
                    "run" => Find::Tests(self.selected_tests(a)?),
                    "runmultiple" => {
                        let tests = self.selected_tests(a)?;
                        let n = if a.has("amount") { a.int("amount").unwrap_or(1).max(0) as usize } else { 1 };
                        Find::Tests((0..n).flat_map(|_| tests.iter().cloned()).collect())
                    }
                    "runthese" => Find::Positions(self.nearby_tests(src, 250)),
                    "runclosest" => Find::Positions(self.nearest_test(src)),
                    "runthat" => {
                        self.stop_tests();
                        Find::Positions(self.looked_at_test(src)?)
                    }
                    "runfailed" => {
                        let only_required = a.get("onlyRequiredTests").is_some_and(|v| matches!(v, Arg::Bool(true)));
                        let ids = self.cmd.gametest.failed.clone();
                        Find::Tests(ids.iter().filter_map(|id| test_def(id)).filter(|d| !only_required || d.required).map(Arc::new).collect())
                    }
                    _ => return Err(CmdError::key("command.unknown.argument")),
                };
                let retry = if matches!(sub, "runmultiple") { Retry::NONE } else { retry };
                self.test_run(find, retry, steps, per_row, src)
            }
        }
    }

    /// `createNewStructure`.
    fn test_create(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let id = full(a.str("id").unwrap_or(""));
        let w = a.int("width").unwrap_or(5);
        let (x, y, z) = if a.has("width") { (w, a.int("height").unwrap_or(w), a.int("depth").unwrap_or(w)) } else { (5, 5, 5) };
        if x > 48 || y > 48 || z > 48 {
            return Err(CmdError::tr("commands.test.error.too_large", vec![t(48)]));
        }
        let pos = self.test_position_around(src, src.dim);
        // StructureUtils.createNewEmptyTest
        let mut tib = Tib { test: Some(id.clone()), size: [x, y, z], ..Default::default() };
        let bb = {
            let a0 = add(pos, [0, 1, 1]);
            Bb::corners(a0, add(a0, [x - 1, y - 1, z - 1]))
        };
        self.clear_space(bb);
        self.set_and_update(pos, default_state("test_instance_block"));
        tib.status = Status::Cleared;
        self.set_tib(pos, &tib);
        let low = structure_pos(pos, &tib);
        let bedrock = default_state("bedrock");
        for bz in 0..z {
            for bx in 0..x {
                self.set_and_update(add(low, [bx, 0, bz]), bedrock);
            }
        }
        ok!(self, src, Text::tr("commands.test.create.success", vec![tib.name()]), true);
        Ok(1)
    }

    /// `createTestPositionAround`: three blocks south of the player (or the source), on the
    /// surface.
    fn test_position_around(&mut self, src: &Source, dim: Dim) -> P {
        let (pos, _, surface) = self.player_and_surface(src, dim);
        [pos[0], surface, pos[2] + 3]
    }

    /// `playerAndTestInfo`: the player's (or source's) block position, the player if any,
    /// and the world surface there in `dim`.
    fn player_and_surface(&mut self, src: &Source, dim: Dim) -> (P, Option<i32>, i32) {
        let player = src.entity.filter(|&id| self.is_player(id));
        let p = match player.and_then(|id| self.ent(id)) {
            Some(e) => [e.pos[0].floor() as i32, e.pos[1].floor() as i32, e.pos[2].floor() as i32],
            None => Self::block_pos_of(src),
        };
        let here = self.world.dim();
        self.enter(dim);
        let surface = self.world.read_chunk(ChunkPos::of_block(p[0], p[2]), |c| c.top(crate::world::chunk::HM_WORLD_SURFACE, p[0], p[2]));
        self.enter(here);
        (p, player, surface)
    }

    /// `showPos`.
    fn test_pos(&mut self, var: &str, src: &Source) -> CResult<i32> {
        let id = self.source_player(src)?;
        let e = self.ent(id).ok_or_else(|| CmdError::key("permissions.requires.player"))?;
        let eye = [e.pos[0], e.pos[1] + e.eye as f64, e.pos[2]];
        let (yaw, pitch) = (e.rot[0].to_radians() as f64, e.rot[1].to_radians() as f64);
        let look = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
        let end = [eye[0] + look[0] * 10.0, eye[1] + look[1] * 10.0, eye[2] + look[2] * 10.0];
        let target = match super::super::projectile::clip_blocks(&self.world, eye, end) {
            Some(hit) => hit.block,
            None => [end[0].floor() as i32, end[1].floor() as i32, end[2].floor() as i32],
        };
        let contains = |s: &mut Sim, radius: i32| s.find_test_blocks(target, radius).into_iter().find(|&p| s.tib_at(p).is_some_and(|t| structure_bb(p, &t).contains(target)));
        let Some(tp) = contains(self, 15).or_else(|| contains(self, 250)) else {
            return Err(CmdError::tr("commands.test.error.no_test_containing_pos", vec![t(target[0]), t(target[1]), t(target[2])]));
        };
        let Some(tib) = self.tib_at(tp) else { return Err(CmdError::key("commands.test.error.test_instance_not_found")) };
        let sp = structure_pos(tp, &tib);
        let rel = [target[0] - sp[0], target[1] - sp[1], target[2] - sp[2]];
        let desc = format!("{}, {}, {}", rel[0], rel[1], rel[2]);
        let coords = Text::tr("commands.test.coordinates", vec![t(rel[0]), t(rel[1]), t(rel[2])])
            .bold()
            .color("green")
            .hover(Text::key("commands.test.coordinates.copy"))
            .copy_on_click(&format!("final BlockPos {var} = new BlockPos({desc});"));
        ok!(self, src, Text::tr("commands.test.relative_position", vec![Text::plain(tib.name().to_plain()), coords]), false);
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Cmd(Arc::new(crate::game::command_out::CmdEvent::TestHighlight { abs: target, rel })));
        }
        Ok(1)
    }

    /// `stopTests` (`GameTestTicker.clear`).
    pub(in crate::game::sim) fn stop_tests(&mut self) {
        let g = &mut self.cmd.gametest;
        if g.state != TickState::Idle {
            g.state = TickState::Halting;
            return;
        }
        g.ticking.clear();
        if g.runner.is_some() {
            self.runner_stop();
            self.cmd.gametest.runner = None;
        }
    }

    fn runner_stop(&mut self) {
        if let Some(r) = self.cmd.gametest.runner.as_mut() {
            r.stopped = true;
        }
        self.end_environment();
    }

    /// `/test clear*`.
    fn test_clear(&mut self, found: Vec<(Dim, P)>, src: &Source) -> CResult<i32> {
        self.stop_tests();
        let mut n = 0;
        for (dim, p) in found {
            if dim != self.world.dim() {
                continue;
            }
            let Some(t) = self.tib_at(p) else { continue };
            self.clear_space(test_bb(p, &t));
            self.remove_barriers(p);
            self.destroy_block_world(p, false, 512);
            n += 1;
        }
        if n == 0 {
            return Err(CmdError::key("commands.test.clear.error.no_tests"));
        }
        ok!(self, src, Text::tr("commands.test.clear.success", vec![t(n)]), true);
        Ok(n)
    }

    /// `/test reset*`.
    fn test_reset(&mut self, found: Vec<(Dim, P)>, src: &Source) -> CResult<i32> {
        self.stop_tests();
        let mut n = 0;
        for (dim, p) in found {
            if self.info_at(dim, p, Retry::NONE, src).is_some() {
                self.reset_tib(p, src);
                n += 1;
            }
        }
        if n == 0 {
            return Err(CmdError::key("commands.test.clear.error.no_tests"));
        }
        ok!(self, src, Text::tr("commands.test.reset.success", vec![t(n)]), true);
        Ok(n)
    }

    /// `/test locate`.
    fn test_locate(&mut self, tests: Vec<Arc<TestDef>>, src: &Source) -> CResult<i32> {
        self.tell(src, Text::key("commands.test.locate.started"));
        let c = Self::block_pos_of(src);
        let wanted: Vec<&str> = tests.iter().map(|d| d.id.as_str()).collect();
        let here = self.world.dim();
        let mut found: Vec<(Dim, P, Tib)> = Vec::new();
        for d in Dim::all() {
            if self.worlds.opened(d).is_none() {
                continue;
            }
            self.enter(d);
            for p in self.find_test_blocks(c, 250) {
                if let Some(t) = self.tib_at(p) {
                    if t.test.as_deref().is_some_and(|id| wanted.contains(&id)) {
                        found.push((d, p, t));
                    }
                }
            }
        }
        self.enter(here);
        let mut dims: Vec<Dim> = Vec::new();
        for (d, p, tib) in &found {
            if !dims.contains(d) {
                dims.push(*d);
            }
            let facing = tib.rot().rotate(crate::world::worldgen::feature::level::Dir::North);
            let (dx, dz) = match facing {
                crate::world::worldgen::feature::level::Dir::North => (0, -1),
                crate::world::worldgen::feature::level::Dir::South => (0, 1),
                crate::world::worldgen::feature::level::Dir::West => (-1, 0),
                _ => (1, 0),
            };
            let tp = [p[0] + dx * 3, p[1], p[2] + dz * 3];
            let yrot = match facing {
                crate::world::worldgen::feature::level::Dir::North => 0,
                crate::world::worldgen::feature::level::Dir::South => 180,
                crate::world::worldgen::feature::level::Dir::West => 270,
                _ => 90,
            };
            let yrot = (yrot + 180) % 360;
            let yrot = if yrot > 180 { yrot - 360 } else { yrot };
            let cmd = format!("/execute in {} run tp @s {} {} {} {} 0", d.key(), tp[0], tp[1], tp[2], yrot);
            let distance = if *d == src.dim {
                let (ddx, ddz) = ((c[0] - p[0]) as f32, (c[2] - p[2]) as f32);
                ((ddx * ddx + ddz * ddz).sqrt().floor() as i32).to_string()
            } else {
                "N/A".into()
            };
            let path = d.key().strip_prefix("minecraft:").unwrap_or(d.key()).to_string();
            let coords = Text::tr("chat.square_brackets", vec![Text::tr("chat.coordinates", vec![t(p[0]), t(p[1]), t(p[2])]).append(Text::plain(format!(" ->[{path}]")))])
                .color("green")
                .suggest(&cmd)
                .hover(Text::key("chat.coordinates.tooltip"));
            ok!(self, src, Text::tr("commands.test.locate.found", vec![coords, t(distance)]), false);
        }
        let n = found.len() as i32;
        if n == 0 {
            return Err(CmdError::key("commands.test.error.no_test_instances"));
        }
        self.output_player_coordinates(src, &dims);
        ok!(self, src, Text::tr("commands.test.locate.done", vec![t(n)]), true);
        Ok(n)
    }

    fn player_in_test_dim(&self, player: Option<i32>, dims: &[Dim]) -> bool {
        let Some(id) = player else { return false };
        let pd = self.players.get(&id).map(|p| p.snap.dim).unwrap_or(Dim::Overworld);
        dims.len() <= 1 && dims.contains(&pd) && dims.contains(&Dim::Overworld)
    }

    /// `outputPlayerCoordinates`.
    fn output_player_coordinates(&mut self, src: &Source, dims: &[Dim]) {
        let (p, player, _) = self.player_and_surface(src, src.dim);
        if self.player_in_test_dim(player, dims) {
            return;
        }
        let Some(id) = player else { return };
        let Some(e) = self.ent(id) else { return };
        let pd = self.players.get(&id).map(|p| p.snap.dim).unwrap_or(Dim::Overworld);
        let path = pd.key().strip_prefix("minecraft:").unwrap_or(pd.key()).to_string();
        let cmd = format!("/execute in {} run tp @s {} {} {} {} {}", pd.key(), p[0], p[1], p[2], e.rot[0].floor() as i32, e.rot[1].floor() as i32);
        let text = Text::tr("chat.square_brackets", vec![Text::tr("test.player.coordinates", vec![t(p[0]), t(p[1]), t(p[2]), t(path)])])
            .color("gold")
            .suggest(&cmd)
            .hover(Text::key("chat.coordinates.tooltip"));
        ok!(self, src, text, false);
    }

    /// `outputTestCoordinates`.
    fn output_test_coordinates(&mut self, src: &Source, dims: &[Dim]) {
        for &d in dims {
            let (tp, _, surface) = self.player_and_surface(src, d);
            let (_, player, _) = self.player_and_surface(src, src.dim);
            if self.player_in_test_dim(player, dims) {
                return;
            }
            let path = d.key().strip_prefix("minecraft:").unwrap_or(d.key()).to_string();
            let cmd = format!("/execute in {} run tp @s {} {} {} 0 0", d.key(), tp[0], surface, tp[2]);
            let text = Text::tr("chat.square_brackets", vec![Text::tr("test.run.coordinates", vec![t(tp[0]), t(surface), t(tp[2]), t(path)])])
                .color("yellow")
                .suggest(&cmd)
                .hover(Text::key("chat.coordinates.tooltip"));
            ok!(self, src, text, false);
        }
    }

    /// `createGameTestInfo` for a test block: its test, or a failure message.
    fn info_at(&mut self, dim: Dim, p: P, retry: Retry, src: &Source) -> Option<(Arc<TestDef>, Rotation)> {
        let here = self.world.dim();
        self.enter(dim);
        let tib = self.tib_at(p);
        self.enter(here);
        let Some(tib) = tib else {
            self.fail(src, Text::tr("commands.test.error.test_instance_not_found.position", vec![t(p[0]), t(p[1]), t(p[2])]));
            return None;
        };
        let _ = retry;
        let Some(def) = tib.def() else {
            self.fail(src, Text::tr("commands.test.error.non_existant_test", vec![tib.name()]));
            return None;
        };
        if !self.structure_exists(&def.structure, src) {
            return None;
        }
        Some((Arc::new(def), tib.rotation))
    }

    fn structure_exists(&mut self, id: &str, src: &Source) -> bool {
        if template::find(id).is_none() {
            self.fail(src, Text::tr("commands.test.error.structure_not_found", vec![t(id)]));
            return false;
        }
        true
    }

    /// The tests a finder gives, as infos: test blocks first, then instances
    /// (`toGameTestInfos` + `toGameTestInfo`).
    fn infos_for(&mut self, find: &Find, retry: Retry, steps: i32, src: &Source, reports: &mut Vec<(i32, i32)>) -> Vec<Info> {
        let mut out = Vec::new();
        match find {
            Find::Positions(ps) => {
                for &(d, p) in ps {
                    if let Some((def, rot)) = self.info_at(d, p, retry, src) {
                        reports.push((0, 0));
                        let mut i = Info::new(def, rot, retry, reports.len() - 1);
                        i.pos = Some(p);
                        i.dim = d;
                        out.push(i);
                    }
                }
            }
            Find::Tests(tests) => {
                for def in tests {
                    if !self.structure_exists(&def.structure, src) {
                        continue;
                    }
                    reports.push((0, 0));
                    out.push(Info::new(def.clone(), Rotation::from_index(steps), retry, reports.len() - 1));
                }
            }
        }
        out
    }

    /// `/test run*`.
    fn test_run(&mut self, find: Find, retry: Retry, steps: i32, per_row: i32, src: &Source) -> CResult<i32> {
        self.stop_tests();
        let mut reports = Vec::new();
        let infos = self.infos_for(&find, retry, steps, src, &mut reports);
        if infos.is_empty() {
            ok!(self, src, Text::key("commands.test.no_tests"), false);
            return Ok(0);
        }
        self.cmd.gametest.failed.clear();
        let any_auto = infos.iter().any(|i| !i.test.manual_only);
        let infos: Vec<Info> = infos.into_iter().filter(|i| i.test.manual_only != any_auto).collect();
        let n = infos.len();
        let grid = GridSpawner { per_row, clear_on_batch: false, src: src.clone(), grids: Vec::new() };
        self.start_runner(infos, reports, Some(grid), false, false, false, 50, src, Some(Text::tr("commands.test.run.running", vec![t(n)])));
        Ok(1)
    }

    /// `/test verify`: every test in each rotation, 100 copies each, halting on the first
    /// failure.
    fn test_verify(&mut self, find: Find, src: &Source) -> CResult<i32> {
        self.stop_tests();
        let mut reports = Vec::new();
        let base = self.infos_for(&find, Retry::NONE, 0, src, &mut reports);
        self.cmd.gametest.failed.clear();
        let mut infos = Vec::new();
        let mut groups: Vec<(EnvRef, Dim, usize, Vec<usize>)> = Vec::new();
        for b in &base {
            for (ri, rot) in crate::world::worldgen::structure::piece::ROTATIONS.into_iter().enumerate() {
                let mut ids = Vec::new();
                for _ in 0..100 {
                    reports.push((0, 0));
                    let mut i = Info::new(b.test.clone(), rot, Retry { tries: 1, halt: true }, reports.len() - 1);
                    i.pos = b.pos;
                    i.dim = b.dim;
                    ids.push(infos.len());
                    infos.push(i);
                }
                groups.push((b.test.env.clone(), b.dim, ri, ids));
            }
        }
        let grid = GridSpawner { per_row: 10, clear_on_batch: true, src: src.clone(), grids: Vec::new() };
        let batches = groups.into_iter().map(|(env, dim, index, infos)| Batch { index, infos, env, dim }).collect();
        self.start_runner_batches(infos, batches, reports, Some(grid), true, true, true, 100, src, None);
        Ok(1)
    }

    #[allow(clippy::too_many_arguments)]
    fn start_runner(&mut self, infos: Vec<Info>, reports: Vec<(i32, i32)>, grid: Option<GridSpawner>, existing_on_grid: bool, halt: bool, clear: bool, size: usize, src: &Source, first: Option<Text>) {
        let ids: Vec<usize> = (0..infos.len()).collect();
        let batches = make_batches(&infos, &ids, size);
        self.start_runner_batches(infos, batches, reports, grid, existing_on_grid, halt, clear, size, src, first);
    }

    /// `GameTestRunner` built and started (`trackAndStartRunner`).
    #[allow(clippy::too_many_arguments)]
    fn start_runner_batches(&mut self, mut infos: Vec<Info>, batches: Vec<Batch>, reports: Vec<(i32, i32)>, grid: Option<GridSpawner>, existing_on_grid: bool, halt: bool, clear: bool, size: usize, src: &Source, first: Option<Text>) {
        for i in infos.iter_mut() {
            i.tracked = true;
        }
        if let Some(msg) = first {
            ok!(self, src, msg, false);
        }
        self.cmd.gametest.runner = Some(Runner {
            batches,
            infos,
            reports,
            rerun: Vec::new(),
            stopped: false,
            env: None,
            grid,
            existing_on_grid,
            halt_on_error: halt,
            clear_between: clear,
            batch_size: size,
            src: src.clone(),
            current: None,
            dims: Vec::new(),
        });
        self.run_batch(0);
    }

    // ---------- batches ----------

    fn runner(&mut self) -> Option<&mut Runner> {
        self.cmd.gametest.runner.as_mut()
    }

    /// `GameTestRunner.runBatch`.
    fn run_batch(&mut self, index: usize) {
        let Some(r) = self.runner() else { return };
        if index >= r.batches.len() {
            self.end_environment();
            self.run_scheduled_reruns();
            return;
        }
        if index > 0 && r.clear_between {
            let prev: Vec<(Dim, Option<P>)> = r.batches[index - 1].infos.iter().map(|&i| (r.infos[i].dim, r.infos[i].pos)).collect();
            for (d, p) in prev {
                let Some(p) = p else { continue };
                self.in_dim(d, |s| {
                    if let Some(t) = s.tib_at(p) {
                        s.clear_space(test_bb(p, &t));
                        s.destroy_block_world(p, false, 512);
                    }
                });
            }
        }
        self.grid_batch_start();
        let Some(r) = self.runner() else { return };
        let (bindex, ids, env, dim) = {
            let b = &r.batches[index];
            (b.index, b.infos.clone(), b.env.clone(), b.dim)
        };
        let mut spawned = Vec::new();
        for id in ids {
            if self.spawn(id) {
                spawned.push(id);
            }
        }
        log::info!("Running test environment '{}' batch {} ({} tests)...", env.name(), bindex, spawned.len());
        self.end_environment();
        self.activate_environment(&env, dim);
        if let Some(src) = self.runner().map(|r| r.src.clone()) {
            self.gt_ok(&src, Text::tr("commands.test.batch.starting", vec![t(env.name()), t(bindex)]), true);
        }
        if let Some(r) = self.runner() {
            r.current = Some((index, spawned.clone()));
        }
        self.cmd.gametest.ticking.extend(spawned);
    }

    fn run_scheduled_reruns(&mut self) {
        let Some(r) = self.runner() else { return };
        if r.rerun.is_empty() {
            r.batches.clear();
            r.stopped = true;
            return;
        }
        let ids = std::mem::take(&mut r.rerun);
        log::info!("Starting re-run of tests: {}", ids.iter().map(|&i| r.infos[i].test.id.clone()).collect::<Vec<_>>().join(", "));
        r.batches = make_batches(&r.infos, &ids, r.batch_size);
        r.stopped = false;
        self.run_batch(0);
    }

    /// Place a test's structure: on the grid when it has no block yet, in place otherwise.
    fn spawn(&mut self, id: usize) -> bool {
        let Some(r) = self.runner() else { return false };
        let has_pos = r.infos[id].pos.is_some();
        if !has_pos || r.existing_on_grid {
            if r.grid.is_none() {
                return false;
            }
            return self.grid_spawn(id);
        }
        if self.prepare_structure(id) {
            self.start_execution(id, 1);
            true
        } else {
            false
        }
    }

    fn start_execution(&mut self, id: usize, delay: i32) {
        if let Some(r) = self.runner() {
            let i = &mut r.infos[id];
            i.tick = -(i.test.setup_ticks + delay + 1);
        }
    }

    fn grid_batch_start(&mut self) {
        let Some(r) = self.runner() else { return };
        let Some(g) = r.grid.as_mut() else { return };
        if !g.clear_on_batch {
            return;
        }
        let mut clear = Vec::new();
        for (_, grid) in g.grids.iter_mut() {
            clear.extend(std::mem::take(&mut grid.last_batch));
            grid.next = grid.first;
            grid.row_min = [grid.first[0] as f64, grid.first[1] as f64, grid.first[2] as f64];
            grid.row_max = grid.row_min;
            grid.count = 0;
        }
        let list: Vec<(Dim, Option<P>)> = clear.iter().map(|&i| (r.infos[i].dim, r.infos[i].pos)).collect();
        for (d, p) in list {
            let Some(p) = p else { continue };
            self.in_dim(d, |s| {
                if let Some(t) = s.tib_at(p) {
                    s.clear_space(test_bb(p, &t));
                }
            });
        }
    }

    /// `StructureGridSpawner.spawnStructure`.
    fn grid_spawn(&mut self, id: usize) -> bool {
        let Some(r) = self.runner() else { return false };
        let dim = r.infos[id].dim;
        let has = r.grid.as_ref().is_some_and(|g| g.grids.iter().any(|(d, _)| *d == dim));
        if !has {
            let src = r.grid.as_ref().map(|g| g.src.clone()).unwrap();
            let first = self.test_position_around(&src, dim);
            let start = [first[0] as f64, first[1] as f64, first[2] as f64];
            if let Some(g) = self.runner().and_then(|r| r.grid.as_mut()) {
                g.grids.push((dim, Grid { first, next: first, row_min: start, row_max: start, count: 0, last_batch: Vec::new() }));
            }
        }
        let Some(r) = self.runner() else { return false };
        let corner = r.grid.as_ref().and_then(|g| g.grids.iter().find(|(d, _)| *d == dim)).map(|(_, g)| g.next).unwrap();
        r.infos[id].pos = Some(corner);
        if !self.prepare_structure(id) {
            return false;
        }
        self.start_execution(id, 1);
        let tib = self.in_dim(dim, |s| s.tib_at(corner)).unwrap_or_default();
        let (lo, hi) = test_bb(corner, &tib).aabb();
        let Some(r) = self.runner() else { return false };
        let Some(g) = r.grid.as_mut() else { return false };
        let per_row = g.per_row;
        let Some((_, grid)) = g.grids.iter_mut().find(|(d, _)| *d == dim) else { return false };
        for i in 0..3 {
            grid.row_min[i] = grid.row_min[i].min(lo[i]);
            grid.row_max[i] = grid.row_max[i].max(hi[i]);
        }
        grid.next[0] += (hi[0] - lo[0]) as i32 + 5;
        grid.count += 1;
        if grid.count >= per_row {
            grid.count = 0;
            grid.next[2] += (grid.row_max[2] - grid.row_min[2]) as i32 + 6;
            grid.next[0] = grid.first[0];
            grid.row_min = [grid.next[0] as f64, grid.next[1] as f64, grid.next[2] as f64];
            grid.row_max = grid.row_min;
        }
        grid.last_batch.push(id);
        true
    }

    /// `GameTestInfo.prepareTestStructure`: a test instance block at the position, its
    /// data, then the structure.
    fn prepare_structure(&mut self, id: usize) -> bool {
        let Some(r) = self.runner() else { return false };
        let (dim, pos, test, rot) = {
            let i = &r.infos[id];
            (i.dim, i.pos.unwrap_or([0, 0, 0]), i.test.clone(), i.extra_rot)
        };
        let ok = self.in_dim(dim, |s| {
            s.set_and_update(pos, default_state("test_instance_block"));
            let size = template::find(&test.structure).map(|t| [t.size.x, t.size.y, t.size.z]).unwrap_or([1, 1, 1]);
            let tib = Tib { test: Some(test.id.clone()), size, rotation: rot, ..Default::default() };
            s.set_tib(pos, &tib);
            s.tib_at(pos).is_some()
        });
        if !ok {
            return false;
        }
        self.place_info_structure(id);
        true
    }

    /// `GameTestInfo.placeStructure`.
    fn place_info_structure(&mut self, id: usize) {
        let Some(r) = self.runner() else { return };
        if r.infos[id].placed {
            return;
        }
        let (dim, pos) = (r.infos[id].dim, r.infos[id].pos.unwrap_or([0, 0, 0]));
        let placed = self.in_dim(dim, |s| {
            let ok = s.place_tib_structure(pos);
            s.encase(pos);
            if let Some(t) = s.tib_at(pos) {
                let bb = test_bb(pos, &t);
                s.world.here().ticks.lock().blocks.clear_area(bb.min, bb.max);
                s.eng.block_events.retain(|e| !bb.contains(e.0));
            }
            ok
        });
        let name = self.in_dim(dim, |s| s.tib_at(pos)).map(|t| t.name().to_plain()).unwrap_or_default();
        let Some(r) = self.runner() else { return };
        let i = &mut r.infos[id];
        if !placed {
            i.fail_msg(Text::tr("test.error.structure.failure", vec![t(name)]));
        }
        i.placed = true;
        // testStructureLoaded: the report counts an attempt.
        let rep = i.report;
        r.reports[rep].0 += 1;
    }

    // ---------- environments ----------

    fn activate_environment(&mut self, env: &EnvRef, dim: Dim) {
        let def = env.resolve();
        let saved = self.in_dim(dim, |s| s.env_setup(&def));
        if let Some(r) = self.runner() {
            r.env = Some((def, saved, dim));
        }
    }

    fn end_environment(&mut self) {
        let Some((def, saved, dim)) = self.runner().and_then(|r| r.env.take()) else { return };
        self.in_dim(dim, |s| s.env_teardown(&def, saved));
    }

    fn env_setup(&mut self, def: &EnvDef) -> Saved {
        match def {
            EnvDef::AllOf(list) => Saved::AllOf(
                list.iter()
                    .map(|e| {
                        let d = e.resolve();
                        let s = self.env_setup(&d);
                        (d, s)
                    })
                    .collect(),
            ),
            EnvDef::ClockTime(clock, time) => {
                let before = self.clock_ticks(*clock);
                self.set_clock(*clock, *time);
                Saved::Clock(*clock, before)
            }
            EnvDef::Difficulty(d) => {
                let before = self.difficulty_of_all();
                self.set_difficulty(*d);
                Saved::Difficulty(before)
            }
            EnvDef::Functions(setup, _) => {
                if let Some(f) = setup {
                    self.env_function(f);
                }
                Saved::Unit
            }
            EnvDef::GameRules(rules) => {
                let before = rules.iter().map(|(k, _)| (k.clone(), self.rules.server(k))).collect();
                self.set_rules(rules);
                Saved::GameRules(before)
            }
            EnvDef::Timelines => Saved::Unit,
            EnvDef::Weather(w) => {
                let before = if self.time.is_thundering() {
                    2
                } else if self.time.is_raining() {
                    1
                } else {
                    0
                };
                self.apply_weather(*w);
                Saved::Weather(before)
            }
        }
    }

    fn env_teardown(&mut self, def: &EnvDef, saved: Saved) {
        match (def, saved) {
            (EnvDef::AllOf(_), Saved::AllOf(list)) => {
                for (d, s) in list.into_iter().rev() {
                    self.env_teardown(&d, s);
                }
            }
            (_, Saved::Clock(clock, total)) => self.set_clock(clock, total),
            (_, Saved::Difficulty(d)) => self.set_difficulty(d),
            (EnvDef::Functions(_, teardown), _) => {
                if let Some(f) = teardown {
                    self.env_function(f);
                }
            }
            (_, Saved::GameRules(rules)) => self.set_rules(&rules),
            (_, Saved::Weather(w)) => {
                self.time.reset_weather_cycle();
                self.apply_weather(w);
            }
            _ => {}
        }
    }

    fn set_difficulty(&mut self, d: u8) {
        if self.difficulty_of_all() != d {
            self.set_difficulty_of_all(d);
            self.tell_difficulty();
        }
    }

    fn set_rules(&mut self, rules: &[(String, i32)]) {
        for (k, v) in rules {
            if self.rules.server(k) != *v {
                self.rules.set(k, *v);
                self.apply_rules();
                self.rule_changed(k, *v);
            }
        }
    }

    /// `TestEnvironmentDefinition.Weather.Type.apply`.
    fn apply_weather(&mut self, w: u8) {
        match w {
            0 => self.set_weather(100000, 0, false, false),
            1 => self.set_weather(0, 100000, true, false),
            _ => self.set_weather(0, 100000, true, true),
        }
    }

    fn env_function(&mut self, id: &str) {
        if !self.cmd.fns.fns.contains_key(id) {
            log::error!("Test Batch failed for non-existent function {id}");
            return;
        }
        let mut src = self.server_source(Origin::Quiet);
        src.level = 2;
        src.silent = true;
        src.dim = self.world.dim();
        self.run_function_as(id, &src);
    }

    // ---------- ticking ----------

    pub(in crate::game::sim) fn in_dim<R>(&mut self, d: Dim, f: impl FnOnce(&mut Sim) -> R) -> R {
        let here = self.world.dim();
        if here == d {
            return f(self);
        }
        self.enter(d);
        let r = f(self);
        self.enter(here);
        r
    }

    /// Feedback from the runner: during a tick, the console's lines go to the log.
    fn gt_ok(&mut self, src: &Source, msg: Text, broadcast: bool) {
        ok!(self, src, msg, broadcast);
        self.gt_flush(src);
    }

    fn gt_fail(&mut self, src: &Source, msg: Text) {
        self.fail(src, msg);
        self.gt_flush(src);
    }

    fn gt_tell(&mut self, src: &Source, msg: Text) {
        self.tell(src, msg);
        self.gt_flush(src);
    }

    fn gt_flush(&mut self, src: &Source) {
        if self.cmd.gametest.in_tick {
            for line in std::mem::take(&mut self.cmd.out) {
                if src.origin == Origin::Console {
                    log::info!("{line}");
                }
            }
        }
    }

    /// `GameTestTicker.tick`, after the levels.
    pub(in crate::game::sim) fn gametest_tick(&mut self) {
        if self.cmd.gametest.runner.is_none() {
            return;
        }
        self.cmd.gametest.state = TickState::Running;
        self.cmd.gametest.in_tick = true;
        let list = self.cmd.gametest.ticking.clone();
        for id in list {
            self.tick_info(id);
        }
        let done: Vec<usize> = match self.cmd.gametest.runner.as_ref() {
            Some(r) => self.cmd.gametest.ticking.iter().copied().filter(|&i| r.infos.get(i).is_some_and(|x| x.done)).collect(),
            None => self.cmd.gametest.ticking.clone(),
        };
        self.cmd.gametest.ticking.retain(|i| !done.contains(i));
        let finishing = self.cmd.gametest.state;
        self.cmd.gametest.state = TickState::Idle;
        if finishing == TickState::Halting {
            self.stop_tests();
        }
        self.cmd.gametest.in_tick = false;
    }

    /// `GameTestInfo.tick`.
    fn tick_info(&mut self, id: usize) {
        let Some(r) = self.runner() else { return };
        let Some(i) = r.infos.get(id) else { return };
        if i.done {
            return;
        }
        let (dim, pos) = (i.dim, i.pos);
        let placed = i.placed;
        let tib = pos.and_then(|p| self.in_dim(dim, |s| s.tib_at(p)));
        let chunks_ok = match (&tib, pos) {
            (Some(t), Some(p)) => self.in_dim(dim, |s| structure_bb(p, t).chunks().iter().all(|&(x, z)| s.world.is_loaded(ChunkPos { x, z }))),
            _ => true,
        };
        let Some(r) = self.runner() else { return };
        let i = &mut r.infos[id];
        if !placed {
            i.fail_msg(Text::key("test.error.ticking_without_structure"));
        }
        if tib.is_none() {
            i.fail_msg(Text::key("test.error.missing_block_entity"));
        }
        if i.error.is_some() {
            i.finish();
        } else {
            if !i.chunks_loaded && !chunks_ok {
                return;
            }
            i.chunks_loaded = true;
        }
        self.tick_internal(id);
        let Some(r) = self.runner() else { return };
        let i = &r.infos[id];
        if i.done {
            if i.error.is_some() {
                self.on_failed(id);
            } else {
                self.on_passed(id);
            }
        }
    }

    /// `GameTestInfo.tickInternal`.
    fn tick_internal(&mut self, id: usize) {
        let Some(r) = self.runner() else { return };
        let i = &mut r.infos[id];
        i.tick += 1;
        if i.tick < 0 {
            return;
        }
        if !i.started {
            self.start_test(id);
        }
        let Some(r) = self.runner() else { return };
        let i = &mut r.infos[id];
        let tick = i.tick;
        let due = i.each_tick.is_some_and(|(from, until)| tick >= from && tick < until);
        if let Some((from, until)) = i.each_tick {
            // Each tick's entry runs once; later ones wait for their tick.
            if due {
                i.each_tick = Some((tick + 1, until));
            } else if from >= until {
                i.each_tick = None;
            }
        }
        if due {
            self.block_test_check(id);
        }
        let Some(r) = self.runner() else { return };
        let i = &mut r.infos[id];
        if i.tick > i.test.max_ticks {
            let max = i.test.max_ticks;
            i.fail(Failure::other(Text::tr("test.error.timeout.no_result", vec![t(max)]).to_plain()));
        }
    }

    /// `startTest`: the block shows it running, then the test runs.
    fn start_test(&mut self, id: usize) {
        let Some(r) = self.runner() else { return };
        let i = &mut r.infos[id];
        i.started = true;
        i.timer = Some(Instant::now());
        let (dim, pos, test) = (i.dim, i.pos, i.test.clone());
        if let Some(p) = pos {
            self.in_dim(dim, |s| {
                s.update_tib(p, |t| {
                    t.status = Status::Running;
                    t.error = None;
                })
            });
        }
        match &test.function {
            Some(f) if f == "minecraft:always_pass" => self.info_succeed(id),
            Some(f) => {
                let msg = format!("Trying to access missing test function: {f}");
                if let Some(r) = self.runner() {
                    // An `UnknownGameTestException` around the `IllegalStateException`.
                    r.infos[id].fail(Failure::other(msg));
                }
            }
            None => self.block_test_start(id),
        }
    }

    /// `GameTestInfo.succeed`: done, and the entities in the structure are discarded.
    fn info_succeed(&mut self, id: usize) {
        let Some(r) = self.runner() else { return };
        let i = &mut r.infos[id];
        if i.error.is_some() {
            return;
        }
        i.finish();
        let (dim, pos) = (i.dim, i.pos);
        if let Some(p) = pos {
            self.in_dim(dim, |s| {
                if let Some(t) = s.tib_at(p) {
                    let (lo, hi) = structure_bb(p, &t).aabb();
                    s.discard_entities_in(([lo[0] - 1.0, lo[1] - 1.0, lo[2] - 1.0], [hi[0] + 1.0, hi[1] + 1.0, hi[2] + 1.0]));
                }
            });
        }
    }

    // ---------- block-based tests ----------

    /// Relative positions of the structure (`forEveryBlockInStructure`) mapped to the
    /// world (`absolutePos`).
    fn test_block_positions(&mut self, id: usize, mode: &str) -> Vec<(P, P)> {
        let Some(r) = self.runner() else { return Vec::new() };
        let i = &r.infos[id];
        let (dim, Some(pos), rot) = (i.dim, i.pos, i.rotation()) else { return Vec::new() };
        let tb = test_block_index();
        self.in_dim(dim, |s| {
            let Some(t) = s.tib_at(pos) else { return Vec::new() };
            // `getRelativeBounds` contracted by one: the template's own frame.
            let origin = start_corner(pos, &t);
            let size = t.size;
            let mut out = Vec::new();
            for x in 0..size[0] {
                for y in 0..size[1] {
                    for z in 0..size[2] {
                        let rel = [x, y, z];
                        let abs = ungp(template::transform(gp(add(origin, rel)), Mirror::None, rot, gp(origin)));
                        let st = s.bs(abs);
                        if kind::block(st) == tb && registry().prop(st, "mode") == Some(mode) {
                            out.push((rel, abs));
                        }
                    }
                }
            }
            out
        })
    }

    fn block_test_start(&mut self, id: usize) {
        let starts = self.test_block_positions(id, "start");
        let tick = self.runner().map_or(0, |r| r.infos[id].tick);
        let mode_name = Text::key("test_block.mode.start");
        if starts.is_empty() {
            if let Some(r) = self.runner() {
                r.infos[id].fail_msg(Text::tr("test_block.error.missing", vec![mode_name]));
            }
            return;
        }
        if starts.len() != 1 {
            if let Some(r) = self.runner() {
                r.infos[id].fail_msg(Text::tr("test_block.error.too_many", vec![mode_name]));
            }
            return;
        }
        let (rel, abs) = starts[0];
        let Some(r) = self.runner() else { return };
        let dim = r.infos[id].dim;
        let ok = self.in_dim(dim, |s| s.world.block_entity(abs[0], abs[1], abs[2]).is_some() || kind::block(s.bs(abs)) == test_block_index());
        if !ok {
            if let Some(r) = self.runner() {
                r.infos[id].fail(Failure::at(Text::key("test.error.missing_block_entity"), abs, rel, tick));
            }
            return;
        }
        self.in_dim(dim, |s| s.test_block_trigger(abs));
        if let Some(r) = self.runner() {
            let i = &mut r.infos[id];
            i.each_tick = Some((i.tick, i.test.max_ticks));
        }
    }

    /// The check a block-based test runs every tick.
    fn block_test_check(&mut self, id: usize) {
        let Some(r) = self.runner() else { return };
        let dim = r.infos[id].dim;
        let tick = r.infos[id].tick;
        let accepts = self.test_block_positions(id, "accept");
        if accepts.is_empty() {
            if let Some(r) = self.runner() {
                r.infos[id].fail_msg(Text::tr("test_block.error.missing", vec![Text::key("test_block.mode.accept")]));
            }
            return;
        }
        let accepted = self.in_dim(dim, |s| accepts.iter().any(|(_, abs)| s.cmd.gametest.blocks.contains(&(dim, *abs))));
        if accepted {
            self.info_succeed(id);
            return;
        }
        for (rel, abs) in self.test_block_positions(id, "fail") {
            if self.cmd.gametest.blocks.contains(&(dim, abs)) {
                let msg = self.in_dim(dim, |s| s.world.block_entity(abs[0], abs[1], abs[2]).and_then(|c| c.str("message").map(str::to_string))).unwrap_or_default();
                let _ = rel;
                if let Some(r) = self.runner() {
                    r.infos[id].fail(Failure::assert(Text::plain(msg), tick));
                }
                return;
            }
        }
        for (_, abs) in self.test_block_positions(id, "log") {
            if self.cmd.gametest.blocks.contains(&(dim, abs)) {
                self.in_dim(dim, |s| {
                    s.test_block_trigger(abs);
                    s.test_block_reset(abs);
                });
            }
        }
    }

    fn test_block_live(&self, p: P) -> TestBlockLive {
        let dim = self.world.dim();
        TestBlockLive {
            powered: self.world.block_entity(p[0], p[1], p[2]).is_some_and(|c| bool_of(c.get("powered"), false)),
            triggered: self.cmd.gametest.blocks.contains(&(dim, p)),
        }
    }

    fn set_test_block_live(&mut self, p: P, b: TestBlockLive) {
        let dim = self.world.dim();
        if b.triggered {
            self.cmd.gametest.blocks.insert((dim, p));
        } else {
            self.cmd.gametest.blocks.remove(&(dim, p));
        }
        if self.test_block_live(p).powered != b.powered {
            let Some(mut c) = self.world.block_entity(p[0], p[1], p[2]) else { return };
            c.insert("powered", Tag::Byte(b.powered as i8));
            for k in ["id", "x", "y", "z"] {
                c.remove(k);
            }
            self.world.set_block_entity(p[0], p[1], p[2], "test_block", c);
        }
    }

    /// Another block stands where a test block was: that it was triggered is gone with it.
    pub(in crate::game::sim) fn test_block_gone(&mut self, p: P) {
        let dim = self.world.dim();
        self.cmd.gametest.blocks.remove(&(dim, p));
    }

    /// `TestBlockEntity.trigger`.
    fn test_block_trigger(&mut self, p: P) {
        let state = self.bs(p);
        let mode = registry().prop(state, "mode").unwrap_or("fail");
        let mut b = self.test_block_live(p);
        if mode == "start" {
            b.powered = true;
            self.set_test_block_live(p, b);
            self.update_neighbors_at(p, kind::block(state));
            self.test_block_log(p, mode);
        } else {
            if mode == "log" {
                self.test_block_log(p, mode);
            }
            b.triggered = true;
            self.set_test_block_live(p, b);
        }
    }

    /// `TestBlockEntity.reset`.
    fn test_block_reset(&mut self, p: P) {
        let state = self.bs(p);
        let mut b = self.test_block_live(p);
        b.triggered = false;
        if registry().prop(state, "mode") == Some("start") {
            b.powered = false;
            self.set_test_block_live(p, b);
            self.update_neighbors_at(p, kind::block(state));
        } else {
            self.set_test_block_live(p, b);
        }
    }

    fn test_block_log(&self, p: P, mode: &str) {
        let msg = self.world.block_entity(p[0], p[1], p[2]).and_then(|c| c.str("message").map(str::to_string)).unwrap_or_default();
        if !msg.trim().is_empty() {
            log::info!("Test {mode} (at BlockPos{{x={}, y={}, z={}}}): {msg}", p[0], p[1], p[2]);
        }
    }

    /// `TestBlock.ownSignal`: a powered start block gives 15 on every side.
    pub(in crate::game::sim) fn test_block_signal(&self, state: u16, p: P) -> i32 {
        if kind::block(state) != test_block_index() || registry().prop(state, "mode") != Some("start") || self.beyond_thought() {
            return 0;
        }
        if self.test_block_live(p).powered { 15 } else { 0 }
    }

    /// `TestBlock.neighborChanged`: log, fail and accept blocks trigger on a rising signal.
    pub(in crate::game::sim) fn test_block_neighbor_changed(&mut self, state: u16, p: P) {
        if kind::block(state) != test_block_index() || registry().prop(state, "mode") == Some("start") {
            return;
        }
        let should = self.has_neighbor_signal(p);
        let mut b = self.test_block_live(p);
        if should && !b.powered {
            b.powered = true;
            self.set_test_block_live(p, b);
            self.test_block_trigger(p);
        } else if !should && b.powered {
            b.powered = false;
            self.set_test_block_live(p, b);
        }
    }

    // ---------- listeners ----------

    /// Tell every player (`ReportGameListener.say`).
    fn say_all(&mut self, color: &str, text: String) {
        let msg = Arc::new(Text::plain(text).color(color));
        for p in self.players.all() {
            p.send(Event::Message { text: msg.clone(), overlay: false });
        }
    }

    fn report_passed(&mut self, id: usize, text: String) {
        let Some(r) = self.runner() else { return };
        let (dim, pos) = (r.infos[id].dim, r.infos[id].pos);
        if let Some(p) = pos {
            self.in_dim(dim, |s| {
                s.update_tib(p, |t| {
                    t.status = Status::Finished;
                    t.error = None;
                })
            });
        }
        self.say_all("green", text);
    }

    fn report_failure(&mut self, id: usize, f: &Failure) {
        let Some(r) = self.runner() else { return };
        let i = &r.infos[id];
        let (dim, pos, required, test_id) = (i.dim, i.pos, i.test.required, i.test.id.clone());
        if let Some(p) = pos {
            let desc = f.block_text().0;
            self.in_dim(dim, |s| {
                s.update_tib(p, |t| {
                    t.status = Status::Finished;
                    t.error = Some(desc);
                })
            });
        }
        let line = format!("{}{} failed! {}", if required { "" } else { "(optional) " }, test_id, f.chat());
        self.say_all(if required { "red" } else { "yellow" }, line);
        let mut root = f;
        while let Some(c) = &root.cause {
            root = c;
        }
        if let (Some(p), Some((abs, text))) = (pos, root.marker.clone()) {
            self.in_dim(dim, |s| s.update_tib(p, |t| t.markers.push((abs, text.0))));
        }
        // `LogTestReporter`.
        let Some(r) = self.runner() else { return };
        let i = &r.infos[id];
        let at = i.pos.map(|p| format!("{}, {}, {}", p[0], p[1], p[2])).unwrap_or_else(|| "null".into());
        let why = i.error.as_ref().map(|e| e.describe()).unwrap_or_default();
        if required {
            log::error!("{test_id} failed at {at}! {why}");
        } else {
            log::warn!("(optional) {test_id} failed at {at}. {why}");
        }
    }

    fn report_retry(&mut self, id: usize, passed: bool) {
        let Some(r) = self.runner() else { return };
        let i = &r.infos[id];
        let (attempts, successes) = r.reports[i.report];
        let mut report = format!("[Run: {attempts:4}, Ok: {successes:4}, Fail: {:4}", attempts - successes);
        if !i.retry.unlimited() {
            report += &format!(", Left: {:4}", i.retry.tries - attempts);
        }
        report += "]";
        let name = format!("{} {}! {}ms", i.test.id, if passed { "passed" } else { "failed" }, i.elapsed_ms());
        let text = format!("{report:<53}{name}");
        let again = i.retry.tries_left(attempts, successes);
        if passed {
            self.report_passed(id, text);
        } else {
            self.say_all("red", text);
        }
        if again {
            self.rerun(id);
        }
    }

    /// `GameTestRunner.rerunTest`: a fresh copy of the test, run after this batch list.
    fn rerun(&mut self, id: usize) {
        let Some(r) = self.runner() else { return };
        let i = &r.infos[id];
        let mut copy = Info::new(i.test.clone(), i.extra_rot, i.retry, i.report);
        copy.pos = i.pos;
        copy.dim = i.dim;
        copy.tracked = i.tracked;
        r.infos.push(copy);
        let n = r.infos.len() - 1;
        r.rerun.push(n);
        if r.stopped {
            self.run_scheduled_reruns();
        }
    }

    fn on_passed(&mut self, id: usize) {
        // ReportGameListener
        let Some(r) = self.runner() else { return };
        let i = &r.infos[id];
        r.reports[i.report].1 += 1;
        let (attempts, successes) = r.reports[i.report];
        if i.retry.has_retries() {
            self.report_retry(id, true);
        } else if i.test.max_attempts <= 1 {
            let text = format!("{} passed! ({}ms / {}gameticks)", i.test.id, i.elapsed_ms(), i.tick);
            self.report_passed(id, text);
        } else if successes >= i.test.required_successes {
            let text = format!("{} passed {} times of {} attempts.", i.test.id, successes, attempts);
            self.report_passed(id, text);
        } else {
            let text = format!("Flaky test {} succeeded, attempt: {} successes: {}", i.test.id, attempts, successes);
            self.say_all("green", text);
            self.rerun(id);
        }
        self.after_result(id, true);
    }

    fn on_failed(&mut self, id: usize) {
        let Some(r) = self.runner() else { return };
        let i = &r.infos[id];
        let f = i.error.clone().unwrap_or(Failure::other(String::new()));
        let (attempts, successes) = r.reports[i.report];
        if i.test.max_attempts <= 1 {
            let retries = i.retry.has_retries();
            self.report_failure(id, &f);
            if retries {
                self.report_retry(id, false);
            }
        } else {
            let test = i.test.clone();
            let mut text = format!("Flaky test {} failed, attempt: {}/{}", test.id, attempts, test.max_attempts);
            if test.required_successes > 1 {
                text += &format!(", successes: {} ({} required)", successes, test.required_successes);
            }
            self.say_all("yellow", text);
            if test.max_attempts - attempts + successes >= test.required_successes {
                self.rerun(id);
            } else {
                // `ExhaustedAttemptsException`, wrapping the last error.
                let msg = format!("Not enough successes: {successes} out of {attempts} attempts. Required successes: {}. max attempts: {}.", test.required_successes, test.max_attempts);
                self.report_failure(id, &Failure { desc: None, msg, cause: Some(Box::new(f)), marker: None });
            }
        }
        // FailedTestTracker
        let tid = self.runner().map(|r| r.infos[id].test.id.clone()).unwrap_or_default();
        if !self.cmd.gametest.failed.contains(&tid) {
            self.cmd.gametest.failed.push(tid);
        }
        self.after_result(id, false);
    }

    /// The command's summary, then the batch's own listener.
    fn after_result(&mut self, id: usize, passed: bool) {
        let Some(r) = self.runner() else { return };
        let dim = r.infos[id].test.dim;
        if r.infos[id].tracked {
            if !r.dims.contains(&dim) {
                r.dims.push(dim);
            }
            let tracked: Vec<&Info> = r.infos.iter().filter(|i| i.tracked).collect();
            if tracked.iter().all(|i| i.done) {
                let total = tracked.len();
                let failed_req = tracked.iter().filter(|i| i.error.is_some() && i.test.required).count();
                let failed_opt = tracked.iter().filter(|i| i.error.is_some() && !i.test.required).count();
                let src = r.src.clone();
                let dims = r.dims.clone();
                self.gt_ok(&src, Text::tr("commands.test.summary", vec![t(total)]).color("white"), true);
                if failed_req > 0 {
                    self.gt_fail(&src, Text::tr("commands.test.summary.failed", vec![t(failed_req)]));
                } else {
                    self.gt_ok(&src, Text::key("commands.test.summary.all_required_passed").color("green"), true);
                }
                if failed_opt > 0 {
                    self.gt_tell(&src, Text::tr("commands.test.summary.optional_failed", vec![t(failed_opt)]));
                }
                self.output_player_coordinates(&src, &dims);
                self.gt_flush(&src);
                self.output_test_coordinates(&src, &dims);
                self.gt_flush(&src);
            }
        }
        // The batch tracker.
        let Some(r) = self.runner() else { return };
        let Some((bi, ids)) = r.current.clone() else { return };
        if !ids.contains(&id) {
            return;
        }
        if passed {
            let (d, p) = (r.infos[id].dim, r.infos[id].pos);
            if let Some(p) = p {
                self.in_dim(d, |s| s.remove_barriers(p));
            }
        } else if self.runner().is_some_and(|r| r.halt_on_error) {
            self.end_environment();
            self.unforce_all();
            self.stop_tests();
            return;
        }
        let Some(r) = self.runner() else { return };
        if ids.iter().all(|&i| r.infos[i].done) {
            self.unforce_all();
            self.run_batch(bi + 1);
        }
    }

    /// A batch is over: vanilla lets go of every force-loaded chunk of the level.
    fn unforce_all(&mut self) {
        let all: Vec<(i32, i32)> = self.forced.chunks.iter().copied().collect();
        for (x, z) in all {
            self.forced.set(x, z, false);
        }
    }
}

/// `GameTestBatchFactory.fromGameTestInfo`: tests grouped by environment and dimension, at
/// most `size` to a batch.
fn make_batches(infos: &[Info], ids: &[usize], size: usize) -> Vec<Batch> {
    let mut groups: Vec<(EnvRef, Dim, Vec<usize>)> = Vec::new();
    for &id in ids {
        let i = &infos[id];
        match groups.iter_mut().find(|(e, d, _)| *e == i.test.env && *d == i.test.dim) {
            Some(g) => g.2.push(id),
            None => groups.push((i.test.env.clone(), i.test.dim, vec![id])),
        }
    }
    let mut out = Vec::new();
    for (env, dim, list) in groups {
        for (index, chunk) in list.chunks(size.max(1)).enumerate() {
            out.push(Batch { index, infos: chunk.to_vec(), env: env.clone(), dim });
        }
    }
    out
}

/// `AABB.clip`: whether a segment passes through a box.
fn clip_aabb((lo, hi): ([f64; 3], [f64; 3]), from: [f64; 3], to: [f64; 3]) -> bool {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for i in 0..3 {
        let d = to[i] - from[i];
        if d.abs() < 1e-12 {
            if from[i] < lo[i] || from[i] > hi[i] {
                return false;
            }
            continue;
        }
        let (mut a, mut b) = ((lo[i] - from[i]) / d, (hi[i] - from[i]) / d);
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::super::super::environment_tests::join;
    use super::super::super::redstone_tests::sim;
    use super::*;

    #[test]
    fn wildcards() {
        assert!(wildcard(b"minecraft:always_pass", b"minecraft:*"));
        assert!(wildcard(b"minecraft:always_pass", b"*:always?pass"));
        assert!(!wildcard(b"minecraft:always_pass", b"minecraft:always"));
        assert!(wildcard(b"a:b", b"*"));
    }

    #[test]
    fn vanilla_test_instance() {
        let d = test_def("always_pass").expect("always_pass");
        assert_eq!(d.function.as_deref(), Some("minecraft:always_pass"));
        assert_eq!(d.env, EnvRef::Named("minecraft:default".into()));
        assert_eq!((d.max_ticks, d.setup_ticks, d.required), (1, 1, false));
        assert_eq!(d.structure, "minecraft:empty");
        assert_eq!(env_def("minecraft:default"), Some(EnvDef::AllOf(Vec::new())));
        assert!(test_ids().contains(&"minecraft:always_pass".to_string()));
    }

    #[test]
    fn block_entity_data_round_trip() {
        let t = Tib { test: Some("minecraft:always_pass".into()), size: [3, 4, 5], rotation: Rotation::Cw90, ignore_entities: true, status: Status::Finished, error: Some(Tag::String("x".into())), markers: vec![([1, 2, 3], Tag::String("m".into()))] };
        let back = Tib::read(Some(&t.write()));
        assert_eq!(back.test, t.test);
        assert_eq!(back.size, t.size);
        assert_eq!(back.rotation, t.rotation);
        assert_eq!(back.status, t.status);
        assert!(back.ignore_entities);
        assert_eq!(back.markers.len(), 1);
    }

    fn master(s: &mut Sim, id: i32) {
        s.players.get_mut(&id).unwrap().gamemode = 1;
        let name = s.players[&id].snap.name.to_string();
        s.console_command(&format!("op {name}"), false);
    }

    fn request(test: Option<&str>, size: [i32; 3]) -> TibRequest {
        TibRequest { test: test.map(Into::into), size, rotation: 0, ignore_entities: true, status: 0, error: None }
    }

    /// `handleSetTestBlock`: only a game master changes a test block's mode and message,
    /// and the block's state follows the mode.
    #[test]
    fn the_test_block_screen_sets_mode_and_message() {
        let mut s = sim("testblock-screen");
        let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.console_command("setblock 4 -60 4 test_block", false);
        let mode = |s: &Sim| registry().prop(s.bs([4, -60, 4]), "mode").map(str::to_string);
        let field = |s: &Sim, k: &str| s.world.block_entity(4, -60, 4).and_then(|c| c.str(k).map(str::to_string));
        s.set_test_block(id, [4, -60, 4], 2, "nope".into());
        assert_eq!(mode(&s).as_deref(), Some("start"), "a player who is no game master changes nothing");
        assert_ne!(field(&s, "message").as_deref(), Some("nope"));
        master(&mut s, id);
        s.set_test_block(id, [4, -60, 4], 2, "it broke".into());
        assert_eq!((mode(&s).as_deref(), field(&s, "mode").as_deref(), field(&s, "message").as_deref()), (Some("fail"), Some("fail"), Some("it broke")));
        s.set_test_block(id, [4, -60, 4], 3, String::new());
        assert_eq!((mode(&s).as_deref(), field(&s, "mode").as_deref()), (Some("accept"), Some("accept")));
        // Whether it is powered is part of its data, and nothing of it is left for the next one.
        let powered = |s: &Sim| s.world.block_entity(4, -60, 4).and_then(|c| c.get("powered").map(|t| bool_of(Some(t), false)));
        s.console_command("setblock 4 -59 4 redstone_block", false);
        assert_eq!((powered(&s), s.test_block_live([4, -60, 4]).triggered), (Some(true), true));
        s.console_command("setblock 4 -59 4 air", false);
        assert_eq!((powered(&s), s.test_block_live([4, -60, 4]).triggered), (Some(false), true));
        s.console_command("setblock 4 -60 4 air", false);
        s.console_command("setblock 4 -60 4 test_block[mode=accept]", false);
        assert!(!s.test_block_live([4, -60, 4]).triggered);
        // Not a test block: nothing happens.
        s.set_test_block(id, [5, -60, 4], 1, "x".into());
        assert_eq!(registry().block_of(s.bs([5, -60, 4])).name, "air");
    }

    /// `handleTestInstanceBlockAction`: query answers with the test's description and its
    /// structure's size, set stores the screen's fields, save keeps the structure box.
    #[test]
    fn the_test_instance_screen_queries_sets_and_saves() {
        let mut s = sim("testinstance-screen");
        let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        master(&mut s, id);
        s.console_command("setblock 2 -60 2 test_instance_block", false);
        while rx.try_recv().is_ok() {}
        let status = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>| {
            let mut out = Vec::new();
            while let Ok(e) = rx.try_recv() {
                if let Event::Cmd(c) = &*e {
                    if let crate::game::command_out::CmdEvent::TestInstanceStatus { status, size } = &**c {
                        out.push((status.to_plain(), *size));
                    }
                }
            }
            out
        };
        s.test_instance_action(id, [2, -60, 2], 1, request(Some("minecraft:always_pass"), [0, 0, 0]));
        let got = status(&mut rx);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].0.contains("minecraft:always_pass"), "the description names the function: {got:?}");
        assert_eq!(got[0].1, Some([1, 1, 1]), "query gives the structure's size");
        s.test_instance_action(id, [2, -60, 2], 0, request(Some("minecraft:always_pass"), [0, 0, 0]));
        assert_eq!(status(&mut rx)[0].1, None, "init gives no size");
        s.test_instance_action(id, [2, -60, 2], 0, request(None, [0, 0, 0]));
        assert_eq!(status(&mut rx)[0].0, "No such test");
        // Set: the block keeps the screen's fields.
        s.test_instance_action(id, [2, -60, 2], 2, request(Some("flint:saved"), [2, 1, 2]));
        let t = s.tib_at([2, -60, 2]).expect("the block");
        assert_eq!((t.test.as_deref(), t.size), (Some("flint:saved"), [2, 1, 2]));
        // Save: the box beside the block (air left out) becomes the template.
        s.console_command("setblock 2 -59 3 gold_block", false);
        s.test_instance_action(id, [2, -60, 2], 4, request(Some("flint:saved"), [2, 1, 2]));
        let tpl = template::find("flint:saved").expect("the template is kept");
        assert_eq!(([tpl.size.x, tpl.size.y, tpl.size.z], tpl.palettes[0].len()), ([2, 1, 2], 1));
        template::forget("flint:saved");
        let _ = template::generated_path("flint:saved").map(std::fs::remove_file);
        // A player who is no game master gets no answer.
        s.console_command("gamemode survival @a", false);
        s.test_instance_action(id, [2, -60, 2], 1, request(Some("minecraft:always_pass"), [0, 0, 0]));
        assert!(status(&mut rx).is_empty());
    }
}
