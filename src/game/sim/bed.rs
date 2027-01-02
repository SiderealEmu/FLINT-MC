//! Beds, straw beds and respawn anchors, ported from vanilla 26.4.1: using a bed
//! (`AbstractBedBlock`, `BedBlock`, `StrawBedBlock`), lying down and getting up (the
//! sleeping parts of `LivingEntity`, `Player` and `ServerPlayer`), skipping the night
//! (`SleepStatus`, `ServerLevel.tick`), spawn points (`ServerPlayer.RespawnConfig`,
//! `findRespawnAndUseSpawnBlock`, `DismountHelper`) and respawn anchors
//! (`RespawnAnchorBlock`).
//!
//! What a bed does comes from each dimension's `dimension_type` attributes
//! (`gameplay/bed_rule`, `gameplay/straw_bed_rule`, `gameplay/respawn_anchor_works`), as in
//! vanilla: beds explode in the Nether and the End, and anchors only work in the Nether.
//!
//! Flint keeps no list of sleepers: a level's sleep status is two counters, counted again
//! when someone lies down or gets up and at the start of each level tick (which also catches
//! players arriving, leaving and changing game mode, where vanilla counts from each of those
//! places). Players only hear about it when the counts change, as in vanilla.

use super::explosion::{Interaction, Special};
use super::interact::Use;
use super::update::*;
use super::*;
use crate::game::mob::view::{self, BlockView};
use crate::nbt::{Compound, Tag};
use crate::text::Text;
use crate::world::dim::Dim;
use crate::world::dimtype;

/// `BedRule.Rule`: when a bed lets players sleep, or set their spawn point.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum When {
    Always,
    Dark,
    Never,
}

impl When {
    fn read(word: Option<&str>) -> When {
        match word {
            Some("always") => When::Always,
            Some("when_dark") => When::Dark,
            _ => When::Never,
        }
    }
}

/// `BedRule`: what beds (or straw beds) do in a dimension.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct BedRule {
    pub can_sleep: When,
    pub can_set_spawn: When,
    pub destroy_on_use: bool,
    pub destroy_on_leave: bool,
    /// What the player is told when the bed can't be slept in.
    pub error: Option<Text>,
}

impl BedRule {
    /// A rule as the attributes `gameplay/bed_rule` and `gameplay/straw_bed_rule` have it.
    pub(super) fn read(rule: &Val) -> BedRule {
        static NOTHING: Compound = Compound::new();
        let c = if let Val::Data(t) = rule { t.as_compound() } else { None }.unwrap_or(&NOTHING);
        let flag = |k: &str| c.flag(k);
        BedRule {
            can_sleep: When::read(c.str("can_sleep")),
            can_set_spawn: When::read(c.str("can_set_spawn")),
            destroy_on_use: flag("destroy_on_use"),
            destroy_on_leave: flag("destroy_on_leave"),
            error: c.get("error_message").cloned().map(Text),
        }
    }
}

/// A level's sleep status (vanilla `SleepStatus`): players who are not spectating, and how
/// many of them are asleep, as last counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct SleepCount {
    pub active: u32,
    pub sleeping: u32,
}

impl SleepCount {
    /// `SleepStatus.sleepersNeeded`.
    pub fn needed(&self, percentage: i32) -> u32 {
        (((self.active as i64 * percentage as i64) as f32 / 100.0).ceil() as i64).max(1) as u32
    }
}

/// A spawn point (vanilla `ServerPlayer.RespawnConfig`), kept in the player's "respawn".
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Spawn {
    pub dim: Dim,
    pub pos: P,
    pub yaw: f32,
    pub pitch: f32,
    /// Set by `/spawnpoint`: works without a bed or anchor.
    pub forced: bool,
}

impl Spawn {
    /// A player's spawn point; None when there is none, or it is in a dimension this server
    /// does not have (vanilla: the world spawn).
    pub(super) fn of(p: &Player) -> Option<Spawn> {
        let c = p.extra.compound("respawn")?;
        let Some(Tag::IntArray(v)) = c.get("pos") else { return None };
        let dim = c.str("dimension").map_or(Some(Dim::Overworld), Dim::from_key)?;
        (v.len() == 3).then(|| Spawn {
            dim,
            pos: [v[0], v[1], v[2]],
            yaw: c.float("yaw").unwrap_or(0.0) as f32,
            pitch: c.float("pitch").unwrap_or(0.0) as f32,
            forced: c.flag("forced"),
        })
    }

    fn write(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("dimension", Tag::String(self.dim.key().into()));
        c.insert("pos", Tag::IntArray(self.pos.to_vec()));
        c.insert("yaw", Tag::Float(self.yaw));
        c.insert("pitch", Tag::Float(self.pitch));
        if self.forced {
            c.insert("forced", Tag::Byte(1));
        }
        c
    }

    /// `RespawnConfig.isSamePosition`.
    fn same_place(&self, o: &Spawn) -> bool {
        self.dim == o.dim && self.pos == o.pos
    }
}

/// Where a player's spawn point puts them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Respawn {
    /// No spawn point: the world spawn.
    World,
    /// The spawn point works: there, looking that way.
    At(Dim, [f64; 3], f32, f32),
    /// The bed or anchor is gone or blocked in (vanilla `missingRespawnBlock`).
    Missing,
}

fn class(state: u16) -> &'static str {
    items::block_extra(registry().block_index(state)).class
}

pub(super) fn is_bed(state: u16) -> bool {
    matches!(class(state), "BedBlock" | "StrawBedBlock")
}

fn in_tag(tag: &str, state: u16) -> bool {
    tags().block(tag).is_some_and(|t| t.contains(registry().block_index(state)))
}

/// A block's collision boxes.
fn boxes(state: u16) -> &'static [[f32; 6]] {
    let reg = registry();
    &reg.shapes[reg.info(state).shape as usize]
}

fn center(p: P) -> [f64; 3] {
    [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5]
}

/// `EntityType.isBlockDangerous` for players: burning blocks (`NodeEvaluator.isBurningBlock`)
/// and the ones that hurt.
fn dangerous(state: u16) -> bool {
    let name = registry().block_of(state).name;
    matches!(name, "lava" | "magma_block" | "lava_cauldron" | "wither_rose" | "sweet_berry_bush" | "cactus" | "powder_snow")
        || in_tag("fire", state)
        || (in_tag("campfires", state) && kind::get_bool(state, "lit"))
}

/// `DismountHelper.nonClimbableShape`.
fn non_climbable(state: u16) -> &'static [[f32; 6]] {
    if in_tag("climbable", state) || (class(state).contains("TrapDoor") && kind::get_bool(state, "open")) { &[] } else { boxes(state) }
}

fn top(b: &[[f32; 6]]) -> f64 {
    b.iter().map(|b| b[4] as f64).fold(f64::NEG_INFINITY, f64::max)
}

/// `Mth.wrapDegrees`.
fn wrap(d: f64) -> f64 {
    let d = d % 360.0;
    if d >= 180.0 {
        d - 360.0
    } else if d < -180.0 {
        d + 360.0
    } else {
        d
    }
}

/// The yaw from `from` toward the bottom middle of block `at` (`RespawnPosAngle.of` and
/// `LivingEntity.stopSleeping`).
fn yaw_toward(from: [f64; 3], at: P) -> f32 {
    let (dx, dy, dz) = (at[0] as f64 + 0.5 - from[0], at[1] as f64 - from[1], at[2] as f64 + 0.5 - from[2]);
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    // `Vec3.normalize` gives zero for (nearly) no length.
    let (x, z) = if len < 1.0e-5 { (0.0, 0.0) } else { (dx / len, dz / len) };
    wrap(crate::game::mob::atan2(z, x) * (180.0 / std::f32::consts::PI) as f64 - 90.0) as f32
}

/// Blocks of one world, loading chunks if need be (a spawn point can be far from anyone).
pub(super) struct Live<'a>(pub(super) &'a World, pub(super) &'a Near);

impl BlockView for Live<'_> {
    fn lids(&self, f: &mut dyn FnMut(Aabb)) {
        self.0.each_lid(|min, max| f(Aabb { min, max }));
    }
    fn movers(&self, area: &Aabb, f: &mut dyn FnMut([i32; 3], Aabb)) {
        self.0.moved_near(area.min, area.max, |p, min, max| f(p, Aabb { min, max }));
    }
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        self.0.block_near(self.1, x, y, z)
    }
    fn loaded(&self, _x: i32, _z: i32) -> bool {
        true
    }
    fn light(&self, _x: i32, _y: i32, _z: i32) -> (u8, u8) {
        (15, 0)
    }
    fn height(&self, _kind: usize, _x: i32, _z: i32) -> i32 {
        0
    }
    fn border(&self) -> crate::world::border::Edges {
        self.0.border()
    }
}

/// Who gets up: half their width, their height, and whether they are a player (only
/// players avoid `invalid_spawn_inside` blocks).
#[derive(Clone, Copy)]
struct Body {
    half: f64,
    height: f64,
    player: bool,
}

const PLAYER: Body = Body { half: 0.3, height: 1.8, player: true };

/// `DismountHelper.findSafeDismountLocation` for someone standing in block `p`.
fn safe_spot(v: &Live, p: P, careful: bool, body: Body) -> Option<[f64; 3]> {
    let here = v.block(p[0], p[1], p[2]);
    if careful && dangerous(here) {
        return None;
    }
    let below = v.block(p[0], p[1] - 1, p[2]);
    // `BlockGetter.getBlockFloorHeight`.
    let (shape, under) = (non_climbable(here), non_climbable(below));
    let floor = if !shape.is_empty() {
        top(shape)
    } else if !under.is_empty() && top(under) >= 1.0 {
        top(under) - 1.0
    } else {
        f64::NEG_INFINITY
    };
    if !floor.is_finite() || floor >= 1.0 {
        return None;
    }
    if careful && floor <= 0.0 && dangerous(below) {
        return None;
    }
    let pos = [p[0] as f64 + 0.5, p[1] as f64 + floor, p[2] as f64 + 0.5];
    let bb = Aabb { min: [pos[0] - body.half, pos[1], pos[2] - body.half], max: [pos[0] + body.half, pos[1] + body.height, pos[2] + body.half] };
    if view::has_collision(v, &bb) {
        return None;
    }
    if body.player && (in_tag("invalid_spawn_inside", here) || in_tag("invalid_spawn_inside", v.block(p[0], p[1] + 1, p[2]))) {
        return None;
    }
    v.border().contains_box(&bb).then_some(pos)
}

/// `Direction.isFacingAngle`.
fn facing_angle(d: u8, yaw: f32) -> bool {
    let r = yaw.to_radians();
    let (dx, _, dz) = place::DIRS[d as usize];
    dx as f32 * -r.sin() + dz as f32 * r.cos() > 0.0
}

/// `AbstractBedBlock.findStandUpPosition`: where someone getting out of (or respawning at)
/// the bed at `bed` stands, trying the side they look away from first.
fn bed_stand_up(w: &World, bed: P, forward: u8, yaw: f32, body: Body) -> Option<[f64; 3]> {
    let right = clockwise(forward);
    let side = if facing_angle(right, yaw) { opposite(right) } else { right };
    let ((fx, _, fz), (sx, _, sz)) = (place::DIRS[forward as usize], place::DIRS[side as usize]);
    let around = [
        (sx, sz),
        (sx - fx, sz - fz),
        (sx - 2 * fx, sz - 2 * fz),
        (-2 * fx, -2 * fz),
        (-sx - 2 * fx, -sz - 2 * fz),
        (-sx - fx, -sz - fz),
        (-sx, -sz),
        (-sx + fx, -sz + fz),
        (fx, fz),
        (sx + fx, sz + fz),
    ];
    let above = [(0, 0), (-fx, -fz)];
    let near = Near::default();
    let v = Live(w, &near);
    let find =
        |base: P, offsets: &[(i32, i32)], careful: bool| offsets.iter().find_map(|&(dx, dz)| safe_spot(&v, [base[0] + dx, base[1], base[2] + dz], careful, body));
    let below = rel(bed, DOWN);
    if is_bed(w.get_block(below[0], below[1], below[2])) {
        // A bunk bed: around this bed, around the one below, then on top.
        return find(bed, &around, true)
            .or_else(|| find(below, &around, true))
            .or_else(|| find(bed, &above, true))
            .or_else(|| find(bed, &around, false))
            .or_else(|| find(below, &around, false))
            .or_else(|| find(bed, &above, false));
    }
    let all: Vec<(i32, i32)> = around.iter().chain(above.iter()).copied().collect();
    find(bed, &all, true).or_else(|| find(bed, &all, false))
}

/// `RespawnAnchorBlock.RESPAWN_HORIZONTAL_OFFSETS`.
const ANCHOR_AROUND: [(i32, i32); 8] = [(0, -1), (-1, 0), (0, 1), (1, 0), (-1, -1), (1, -1), (-1, 1), (1, 1)];

/// `RespawnAnchorBlock.findStandUpPosition`: around the anchor, then a block lower, then a
/// block higher, then on top.
fn anchor_stand_up(w: &World, at: P) -> Option<[f64; 3]> {
    let near = Near::default();
    let v = Live(w, &near);
    let mut offsets: Vec<P> = Vec::with_capacity(25);
    for dy in [0, -1, 1] {
        offsets.extend(ANCHOR_AROUND.iter().map(|&(dx, dz)| [dx, dy, dz]));
    }
    offsets.push([0, 1, 0]);
    let find = |careful: bool| offsets.iter().find_map(|o| safe_spot(&v, [at[0] + o[0], at[1] + o[1], at[2] + o[2]], careful, PLAYER));
    find(true).or_else(|| find(false))
}

impl Sim {
    // ---------- rules ----------

    /// `AbstractBedBlock.getBedRule` for a bed block in the active level.
    pub(super) fn bed_rule(&self, state: u16, p: P) -> BedRule {
        self.bed_rule_in(self.dim(), state, p)
    }

    fn bed_rule_in(&self, d: Dim, state: u16, p: P) -> BedRule {
        BedRule::read(&self.env_in(d, if class(state) == "StrawBedBlock" { Attr::STRAW_BED_RULE } else { Attr::BED_RULE }, p))
    }

    /// `BedRule.Rule.test`.
    fn allows(&self, w: When, d: Dim) -> bool {
        match w {
            When::Always => true,
            // `Level.isDarkOutside`.
            When::Dark => !dimtype::get(d).fixed_time && self.sky_darken_in(d) >= 4,
            When::Never => false,
        }
    }

    pub(super) fn overlay(&self, id: i32, text: Text) {
        if let Some(p) = self.players.get(&id) {
            p.send(Event::Message { text: Arc::new(text), overlay: true });
        }
    }

    // ---------- using beds and anchors ----------

    /// Right-click on a bed or respawn anchor (vanilla `useItemOn`, then `useWithoutItem`
    /// with the main hand). None: not one of these blocks; Some(true): done; Some(false):
    /// the block passed and the item in hand is used instead.
    pub(super) fn respawn_block_use(&mut self, id: i32, hand: u8, slot: usize, at: P, state: u16) -> Option<Use> {
        match class(state) {
            "BedBlock" | "StrawBedBlock" => Some(if hand == 0 && self.bed_use(id, at, state) { Use::Bare } else { Use::Pass }),
            "RespawnAnchorBlock" => Some(self.anchor_use(id, hand, slot, at, state)),
            _ => None,
        }
    }

    /// `AbstractBedBlock.useWithoutItem`.
    fn bed_use(&mut self, id: i32, at: P, state: u16) -> bool {
        let Some(facing) = kind::get_dir(state, "facing") else { return true };
        let foot = kind::value(state, "part") != Some("head");
        let other = self.bs(rel(at, if foot { facing } else { opposite(facing) }));
        if kind::block(other) != kind::block(state) || kind::value(other, "part") == kind::value(state, "part") {
            return true;
        }
        // Everything happens at the head.
        let (pos, state) = if foot { (rel(at, facing), other) } else { (at, state) };
        let rule = self.bed_rule(state, pos);
        if rule.destroy_on_use {
            if let Some(e) = rule.error {
                self.overlay(id, e);
            }
            self.bed_destroy_on_use(pos, state);
        } else if kind::get_bool(state, "occupied") {
            if !self.kick_villager_out_of_bed(pos) {
                self.overlay(id, Text::key("block.minecraft.bed.occupied"));
            }
        } else if let Err(Some(msg)) = self.start_sleep_in_bed(id, pos, state, &rule) {
            self.overlay(id, msg);
        }
        self.swing_server(id);
        true
    }

    /// `BedBlock.destroyOnUse` (it explodes) and `StrawBedBlock.destroyBed` (it falls apart).
    fn bed_destroy_on_use(&mut self, pos: P, state: u16) {
        if class(state) == "StrawBedBlock" {
            self.straw_bed_destroy(pos);
            return;
        }
        self.remove_block(pos, false);
        if let Some(f) = kind::get_dir(state, "facing") {
            let foot = rel(pos, opposite(f));
            if kind::block(self.bs(foot)) == kind::block(state) {
                self.remove_block(foot, false);
            }
        }
        let special = Special { damage: Some(DamageKind::BadRespawnPoint), water_at: None, ..Default::default() };
        self.explode_ext(center(pos), 5.0, true, Interaction::Block, None, None, special);
    }

    /// `StrawBedBlock.destroyBed`: the other half goes with it (its shape update).
    fn straw_bed_destroy(&mut self, pos: P) {
        self.sound_at(center(pos), "block.straw_bed.break_leave", "straw_bed.break_leave", 1.0, 1.0);
        self.set_and_update(pos, ids::AIR);
    }

    /// `RespawnAnchorBlock.useItemOn` and `useWithoutItem`.
    fn anchor_use(&mut self, id: i32, hand: u8, slot: usize, at: P, state: u16) -> Use {
        let Some(p) = self.players.get_mut(&id) else { return Use::Pass };
        let charges = kind::get_int(state, "charges");
        let glowstone = |s: &ItemStack| !s.is_empty() && s.info().name == "glowstone";
        if glowstone(&p.inv.slots[slot]) && charges < 4 {
            if p.gamemode != 1 {
                let mut s = p.inv.slots[slot].clone();
                s.shrink(1);
                p.inv.set(slot, s);
            }
            self.anchor_charge(at, state, Some(id));
            self.swing(id);
            return Use::Done;
        }
        // Glowstone in the offhand: the main hand's item first, then the offhand charges it.
        if hand == 0 && glowstone(&p.inv.slots[inventory::OFFHAND]) && charges < 4 {
            return Use::Pass;
        }
        if hand != 0 || charges == 0 {
            return Use::Pass;
        }
        let dim = self.dim();
        if !self.env(Attr::RESPAWN_ANCHOR_WORKS, at).as_bool() {
            self.anchor_explode(at);
            self.swing_server(id);
            return Use::Bare;
        }
        let spawn = Spawn { dim, pos: at, yaw: 0.0, pitch: 0.0, forced: false };
        let old = self.players.get(&id).and_then(Spawn::of);
        if old.is_none_or(|o| !o.same_place(&spawn)) && self.plugin_set_spawn(id, at) {
            self.set_respawn(id, Some(spawn), true);
            self.sound_at(center(at), "block.respawn_anchor.set_spawn", "respawn_anchor.set_spawn", 1.0, 1.0);
            self.swing_server(id);
        }
        Use::Bare
    }

    /// `RespawnAnchorBlock.charge`.
    pub(super) fn anchor_charge(&mut self, at: P, state: u16, by: Option<i32>) {
        let charged = kind::set_int(state, "charges", kind::get_int(state, "charges") + 1);
        self.set_and_update(at, charged);
        self.game_event_at(GameEvent::BlockChange, at, GameCtx::by_block(by, charged));
        self.sound_at(center(at), "block.respawn_anchor.charge", "respawn_anchor.charge", 1.0, 1.0);
    }

    /// `RespawnAnchorBlock.explode`: next to water that would flow in (or under water), the
    /// anchor's own spot resists the blast like water, which shields what is behind it.
    fn anchor_explode(&mut self, at: P) {
        use crate::data::behavior::WATER;
        self.remove_block(at, false);
        let water = |s: &Sim, p: P| super::super::fluid::of(s.bs(p));
        let would_flow = |s: &Sim, p: P| {
            let f = water(s, p);
            f.kind == WATER && (f.source || (f.amount >= 2 && water(s, rel(p, DOWN)).kind != WATER))
        };
        let in_water = HORIZONTAL.iter().any(|&d| would_flow(self, rel(at, d))) || water(self, rel(at, UP)).kind == WATER;
        let special = Special { damage: Some(DamageKind::BadRespawnPoint), water_at: in_water.then_some(at), ..Default::default() };
        self.explode_ext(center(at), 5.0, true, Interaction::Block, None, None, special);
    }

    // ---------- lying down and getting up ----------

    /// `ServerPlayer.startSleepInBed` for the bed head at `pos`. The error is the message for
    /// the player, if there is one.
    fn start_sleep_in_bed(&mut self, id: i32, pos: P, state: u16, rule: &BedRule) -> Result<(), Option<Text>> {
        let Some(p) = self.players.get(&id) else { return Err(None) };
        if p.sleep.bed.is_some() || p.dead {
            return Err(None);
        }
        let dim = self.dim();
        let facing = kind::get_dir(state, "facing").unwrap_or(NORTH);
        let (can_sleep, can_set_spawn) = (self.allows(rule.can_sleep, dim), self.allows(rule.can_set_spawn, dim));
        let at = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let reach = |b: P| (at[0] - (b[0] as f64 + 0.5)).abs() <= 3.0 && (at[1] - b[1] as f64).abs() <= 2.0 && (at[2] - (b[2] as f64 + 0.5)).abs() <= 3.0;
        if !reach(pos) && !reach(rel(pos, opposite(facing))) {
            return Err(Some(Text::key("block.minecraft.bed.too_far_away")));
        }
        let above = rel(pos, UP);
        if [above, rel(above, opposite(facing))].into_iter().any(|p| crate::data::reloaded::suffocates(self.bs(p))) {
            return Err(Some(Text::key("block.minecraft.bed.obstructed")));
        }
        let (yaw, pitch, creative, uuid) = (p.snap.pos.yaw, p.snap.pos.pitch, p.gamemode == 1, p.snap.uuid);
        let spawn = Spawn { dim, pos, yaw, pitch, forced: false };
        if can_set_spawn && (Spawn::of(p).is_some_and(|o| o.same_place(&spawn)) || self.plugin_set_spawn(id, pos)) {
            self.set_respawn(id, Some(spawn), true);
        }
        if !can_sleep {
            return Err(rule.error.clone());
        }
        if !creative && self.monster_prevents_rest(pos, uuid) {
            return Err(Some(Text::key("block.minecraft.bed.not_safe")));
        }
        if !self.plugin_sleep(id, pos) {
            return Err(None);
        }
        let slept = self.start_sleeping(id, pos);
        if slept {
            // `ServerPlayer.startSleeping` and `startSleepInBed`: rested, and one more night in a bed.
            use crate::game::stats::{custom, Stat};
            self.reset_stat(id, Stat::custom(custom::TIME_SINCE_REST));
            self.award_custom(id, if class(state) == "StrawBedBlock" { custom::SLEEP_IN_STRAW_BED } else { custom::SLEEP_IN_BED }, 1);
            if let Some(p) = self.players.get_mut(&id) {
                p.sleep.counter = 0;
            }
            if can_set_spawn {
                self.adv_player(id, super::commands::triggers::kind::SLEPT_IN_BED);
            }
        }
        if self.rules.int("players_sleeping_percentage") > 100 {
            self.overlay(id, Text::key("sleep.not_possible"));
        }
        self.update_sleeping_list();
        if slept { Ok(()) } else { Err(None) }
    }

    /// `Monster.isPreventingPlayerRest` for any monster within 8 blocks (5 up or down) of
    /// the bed; zombified piglins only count when angry at the player.
    fn monster_prevents_rest(&self, pos: P, player: uuid::Uuid) -> bool {
        use crate::game::mob::types_gen::{base, id};
        let c = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
        let area = Aabb { min: [c[0] - 8.0, c[1] - 5.0, c[2] - 8.0], max: [c[0] + 8.0, c[1] + 5.0, c[2] + 8.0] };
        let now = self.world.game_time() as i64;
        self.mobs.list.any_near(&area, |m| {
            if !m.t.is_a(base::MONSTER) {
                return false;
            }
            if m.ty != id::ZOMBIFIED_PIGLIN {
                return true;
            }
            let angry = m.anger_end > 0 && m.anger_end - now > 0;
            angry && (m.angry_at == Some(player) || (m.angry_at.is_none() && self.rules.bool("universal_anger")))
        })
    }

    /// `AbstractBedBlock.getSleepHeight` (mob/sleep.rs).
    fn sleep_height(&self, bed: P, _state: u16) -> Option<f64> {
        mob::sleep::sleep_height(&Live(&self.world, &Near::default()), bed)
    }

    /// `LivingEntity.startSleeping` and `ServerPlayer`'s: on the bed, which is now occupied.
    fn start_sleeping(&mut self, id: i32, bed: P) -> bool {
        let state = self.bs(bed);
        if !is_bed(state) {
            return false;
        }
        let Some(height) = self.sleep_height(bed, state) else { return false };
        if self.players.get(&id).is_some_and(|p| p.vehicle.is_some()) {
            self.stop_riding(id);
        }
        let Some(p) = self.players.get_mut(&id) else { return false };
        let mut np = p.snap.pos;
        (np.x, np.y, np.z) = (bed[0] as f64 + 0.5, bed[1] as f64 + height + 0.125, bed[2] as f64 + 0.5);
        p.snap.pos = np;
        p.sleep.bed = Some(bed);
        p.stance.pose = crate::game::stance::pose::SLEEPING;
        p.melee.server_vel = [0.0; 3];
        p.tracker.force = true;
        p.moved = true;
        p.send(Event::Teleport(np));
        self.any_moved = true;
        self.set_and_update(bed, kind::set_bool(state, "occupied", true));
        self.broadcast(Event::Sleeping { id, bed: Some(bed) });
        true
    }

    /// `ServerPlayer.stopSleepInBed`: get up beside the bed. `forceful`: woken by something
    /// (hurt, teleported, leaving), not by the morning or by choice; `update`: count the
    /// level's sleepers again.
    pub(super) fn stop_sleep_in_bed(&mut self, id: i32, forceful: bool, update: bool) {
        let Some((dim, Some(bed))) = self.players.get(&id).map(|p| (p.snap.dim, p.sleep.bed)) else { return };
        let back = self.dim();
        self.enter(dim);
        self.broadcast(Event::Sleeping { id, bed: None });
        self.stop_sleeping(id, bed);
        if update {
            self.update_sleeping_list();
        }
        if let Some(p) = self.players.get_mut(&id) {
            p.sleep.counter = if forceful { 0 } else { 100 };
            p.melee.server_vel = [0.0; 3];
            p.send(Event::Teleport(p.snap.pos));
        }
        self.plugin_wake(id, bed);
        self.enter(back);
    }

    /// `LivingEntity.stopSleeping`: the bed is free again (a straw bed falls apart) and the
    /// sleeper stands beside it, facing it.
    fn stop_sleeping(&mut self, id: i32, bed: P) {
        let loaded = self.world.chunk_if_loaded(ChunkPos::of_block(bed[0], bed[2])).is_some();
        let state = self.bs(bed);
        if loaded && is_bed(state) {
            let facing = kind::get_dir(state, "facing").unwrap_or(NORTH);
            self.set_and_update(bed, kind::set_bool(state, "occupied", false));
            // `onStopSleeping`.
            if self.bed_rule(state, bed).destroy_on_leave && class(state) == "StrawBedBlock" {
                self.straw_bed_destroy(bed);
            }
            let yaw = self.players.get(&id).map_or(0.0, |p| p.snap.pos.yaw);
            let world = self.world.clone();
            let stand = bed_stand_up(&world, bed, facing, yaw, PLAYER).unwrap_or([bed[0] as f64 + 0.5, bed[1] as f64 + 1.1, bed[2] as f64 + 0.5]);
            if let Some(p) = self.players.get_mut(&id) {
                let mut np = p.snap.pos;
                (np.x, np.y, np.z) = (stand[0], stand[1], stand[2]);
                np.yaw = yaw_toward(stand, bed);
                np.pitch = 0.0;
                p.snap.pos = np;
            }
        }
        if let Some(p) = self.players.get_mut(&id) {
            p.sleep.bed = None;
            // (At once: the head is up before the water around the bed is asked.)
            p.stance.pose = crate::game::stance::pose::STANDING;
            p.moved = true;
        }
        self.any_moved = true;
    }

    /// `LivingEntity.startSleeping` for a mob (a villager's `SleepInBed`): it gets off what
    /// it rides and lies on the bed, which is now occupied, and remembers the time in
    /// `LAST_SLEPT`. False when the bed is gone or someone lies in it already.
    pub(super) fn mob_start_sleeping(&mut self, id: i32, bed: P) -> bool {
        let state = self.bs(bed);
        if !is_bed(state) || kind::get_bool(state, "occupied") {
            return false;
        }
        let Some(height) = self.sleep_height(bed, state) else { return false };
        let Some(m) = self.mobs.list.get(&id) else { return false };
        if m.removed || !m.alive() || mob::sleep::sleeping(m) {
            return false;
        }
        if m.vehicle.is_some() {
            self.stop_riding(id);
        }
        let now = self.world.game_time() as i64;
        let Some(m) = self.mobs.list.get_mut(&id) else { return false };
        m.pos = [bed[0] as f64 + 0.5, bed[1] as f64 + height + 0.125, bed[2] as f64 + 0.5];
        mob::sleep::lie_down(m, bed, kind::get_dir(state, "facing"));
        m.vel = [0.0; 3];
        m.ai.mind.set(mob::brain::Mem::LastSlept, mob::brain::Val::Long(now));
        self.set_and_update(bed, kind::set_bool(state, "occupied", true));
        true
    }

    /// `LivingEntity.stopSleeping` for a mob: the bed (when loaded) is free again, a straw
    /// bed falls apart, and the sleeper stands beside it facing it; `Villager.stopSleeping`
    /// remembers the time in `LAST_WOKEN`.
    pub(super) fn mob_stop_sleeping(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get(&id) else { return };
        let Some(bed) = mob::sleep::bed(m) else { return };
        let (yaw, body) = (m.yaw, Body { half: m.t.width as f64 / 2.0, height: m.t.height as f64, player: false });
        let loaded = self.world.chunk_if_loaded(ChunkPos::of_block(bed[0], bed[2])).is_some();
        let state = self.bs(bed);
        let mut stand = None;
        if loaded && is_bed(state) {
            let facing = kind::get_dir(state, "facing").unwrap_or(NORTH);
            self.set_and_update(bed, kind::set_bool(state, "occupied", false));
            if self.bed_rule(state, bed).destroy_on_leave && class(state) == "StrawBedBlock" {
                self.straw_bed_destroy(bed);
            }
            let world = self.world.clone();
            let at = bed_stand_up(&world, bed, facing, yaw, body).unwrap_or([bed[0] as f64 + 0.5, bed[1] as f64 + 1.1, bed[2] as f64 + 0.5]);
            stand = Some((at, yaw_toward(at, bed)));
        }
        let now = self.world.game_time() as i64;
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        if let Some((at, yaw)) = stand {
            m.pos = at;
            m.yaw = yaw;
            m.pitch = 0.0;
        }
        mob::sleep::get_up(m);
        m.ai.mind.set(mob::brain::Mem::LastWoken, mob::brain::Val::Long(now));
    }

    /// A mob that is there already has read that it sleeps (`/data merge`): it lies where its bed is, or gets up
    /// if there is none.
    pub(super) fn sleeper_read(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        let Some(bed) = mob::sleep::bed(m) else { return };
        let view = mob::view::Region::new(&self.world);
        if let Some(h) = mob::sleep::sleep_height(&view, bed) {
            mob::sleep::face(m, &view);
            m.pos = [bed[0] as f64 + 0.5, bed[1] as f64 + h + 0.125, bed[2] as f64 + 0.5];
            return;
        }
        // (Its memories are read after that.)
        let woken = m.ai.mind.get(mob::brain::Mem::LastWoken).cloned();
        self.mob_stop_sleeping(id);
        if let Some(m) = self.mobs.list.get_mut(&id) {
            m.ai.mind.set_opt(mob::brain::Mem::LastWoken, woken);
        }
    }

    /// `AbstractBedBlock.kickVillagerOutOfBed`: a villager sleeping in the bed at `pos`
    /// (the first vanilla would find) gets up. False when none sleeps there.
    fn kick_villager_out_of_bed(&mut self, pos: P) -> bool {
        let area = Aabb { min: [pos[0] as f64, pos[1] as f64, pos[2] as f64], max: [pos[0] as f64 + 1.0, pos[1] as f64 + 1.0, pos[2] as f64 + 1.0] };
        let sleeper = self.mobs.list.near(&area).into_iter().find(|m| m.ty == mob::types_gen::id::VILLAGER && mob::sleep::sleeping(m)).map(|m| m.id);
        match sleeper {
            Some(id) => {
                self.mob_stop_sleeping(id);
                true
            }
            None => false,
        }
    }

    /// Wake a sleeping player because something happened to them (hurt, died, teleported:
    /// vanilla `Player.stopSleeping`).
    pub(super) fn wake_up(&mut self, id: i32) {
        if self.players.get(&id).is_some_and(|p| p.sleep.bed.is_some()) {
            self.stop_sleep_in_bed(id, true, true);
        }
    }

    /// "Leave Bed" (vanilla's `STOP_SLEEPING` player command).
    pub(super) fn leave_bed(&mut self, id: i32) {
        if self.players.get(&id).is_some_and(|p| p.sleep.bed.is_some()) {
            self.stop_sleep_in_bed(id, false, true);
        }
    }

    /// Disconnecting (`ServerPlayer.disconnect`): the level counts again once they are gone.
    pub(super) fn leave_bed_on_quit(&mut self, id: i32) {
        if self.players.get(&id).is_some_and(|p| p.sleep.bed.is_some()) {
            self.stop_sleep_in_bed(id, true, false);
        }
    }

    /// The sleeping parts of `Player.tick` and `LivingEntity.baseTick`: asleep, the counter
    /// runs to 100 and the morning (or a bed rule that no longer allows sleep) wakes the
    /// player; dying, spectating or losing the bed wakes them too.
    pub(super) fn sleep_tick(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let Some(bed) = p.sleep.bed else {
            if p.sleep.counter > 0 {
                p.sleep.counter += 1;
                if p.sleep.counter >= 110 {
                    p.sleep.counter = 0;
                }
            }
            return;
        };
        p.sleep.counter = (p.sleep.counter + 1).min(100);
        let at = [p.snap.pos.x.floor() as i32, p.snap.pos.y.floor() as i32, p.snap.pos.z.floor() as i32];
        let inside = self.bs(at);
        if is_bed(inside) && !self.allows(self.bed_rule(inside, at).can_sleep, self.dim()) {
            self.stop_sleep_in_bed(id, false, true);
            return;
        }
        let Some(p) = self.players.get(&id) else { return };
        let state = self.bs(bed);
        if p.dead || p.gamemode == 3 || !is_bed(state) || self.sleep_height(bed, state).is_none() {
            self.stop_sleep_in_bed(id, true, true);
        } else if p.snap.pos.pitch != 0.0 {
            // `LivingEntity.tick`: the head lies straight.
            let Some(p) = self.players.get_mut(&id) else { return };
            p.snap.pos.pitch = 0.0;
            p.moved = true;
            self.any_moved = true;
        }
    }

    // ---------- skipping the night ----------

    /// `ServerLevel.updateSleepingPlayerList`: count the active level's sleepers again and
    /// tell its players when that changed.
    pub(super) fn update_sleeping_list(&mut self) {
        if self.apart.as_ref().is_some_and(|a| a.in_areas()) {
            // (Only some of them are here: all are counted as the next tick begins.)
            return;
        }
        let d = self.dim();
        if self.apart.is_none() && self.areas.get(d.index()).is_some_and(Option::is_some) {
            let back = self.place();
            self.in_all_areas(d, |s| s.count_sleepers());
            return self.go_back(back);
        }
        self.count_sleepers();
    }

    fn count_sleepers(&mut self) {
        let beside = self.s.seat.as_ref().map_or([0; 3], |s| s.sleep_elsewhere(self.dim()));
        if self.players.is_empty() && beside[0] == 0 {
            let d = self.dim().index();
            self.players.sleep[d] = SleepCount::default();
            return;
        }
        let mut now = SleepCount::default();
        for p in self.players.values().filter(|p| p.gamemode != 3 && !p.unnoticed_by.contains(crate::plugin::Onlookers::SLEEPERS)) {
            now.active += 1;
            now.sleeping += p.sleep.bed.is_some() as u32;
        }
        now.active += beside[0];
        now.sleeping += beside[1];
        let d = self.dim().index();
        let old = std::mem::replace(&mut self.players.sleep[d], now);
        if old != now {
            // (As Mojang's Bedrock server: also when somebody comes, goes, or sleeps in vain.)
            let pct = self.rules.int("players_sleeping_percentage");
            for p in self.players.values().filter(|p| p.snap.edition == Edition::Bedrock) {
                p.send(Event::BedrockSleepers { able: pct <= 100, needed: now.needed(pct), sleeping: now.sleeping });
            }
        }
        if (old.sleeping > 0 || now.sleeping > 0) && old != now {
            self.announce_sleep_status();
        }
    }

    /// `ServerLevel.announceSleepStatus`.
    fn announce_sleep_status(&self) {
        let pct = self.rules.int("players_sleeping_percentage");
        if pct > 100 {
            return;
        }
        let st = self.players.sleep[self.dim().index()];
        let needed = st.needed(pct);
        let text = if st.sleeping >= needed {
            Text::key("sleep.skipping_night")
        } else {
            Text::tr("sleep.players_sleeping", vec![Text::plain(st.sleeping.to_string()), Text::plain(needed.to_string())])
        };
        let ev = Arc::new(Event::Message { text: Arc::new(text), overlay: true });
        for p in self.players.values() {
            let _ = p.tx.send(ev.clone());
        }
    }

    /// The start of `ServerLevel.tick`: when enough players have slept long enough, morning
    /// comes, they get up, and a storm ends.
    pub(super) fn sleep_level_tick(&mut self) {
        self.count_sleepers();
        if self.scattered(self.dim()) && self.players.sleep[self.dim().index()].sleeping > 0 {
            // (What a night slept through does goes for all of a level.)
            self.enter(self.dim());
        }
        let pct = self.rules.int("players_sleeping_percentage");
        let d = self.dim();
        let needed = self.players.sleep[d.index()].needed(pct);
        if self.players.sleep[d.index()].sleeping < needed {
            return;
        }
        let beside = self.s.seat.as_ref().map_or(0, |s| s.sleep_elsewhere(d)[2]);
        if self.helps() {
            // (The lead has the night end, and then everybody gets up: `Shared`.)
            return;
        }
        let deep = self.players.values().filter(|p| p.sleeps_deeply()).count() as u32 + beside;
        if deep < needed || !self.plugin_night_skip() {
            return;
        }
        if self.rules.bool("advance_time") {
            if self.time.own_clock(d).is_some() {
                self.time.move_own_to_marker(d, "wake_up_from_sleep");
                self.tell_time_in(d);
            } else if let Some(clock) = dimtype::get(d).clock {
                self.move_clock_to(clock, "wake_up_from_sleep");
            }
        }
        if let Some(s) = &self.s.seat {
            s.slept(d);
        }
        self.wake_all();
        // (Weather that plugins say there is stays as they have it.)
        if self.rules.bool("advance_weather") && self.is_raining() && self.time.skies.of(d).is_none() {
            let was = self.time.weather;
            self.time.reset_weather_cycle();
            self.plugin_weather(was);
        }
    }

    /// `wakeUpAllPlayers`.
    pub(super) fn wake_all(&mut self) {
        let d = self.dim();
        self.players.sleep[d.index()].sleeping = 0;
        let sleepers: Vec<i32> = self.players.values().filter(|p| p.sleep.bed.is_some()).map(|p| p.snap.id).collect();
        for id in sleepers {
            self.stop_sleep_in_bed(id, false, false);
        }
    }

    /// Who sleeps here, for the other machines.
    pub(super) fn sleepers(&self) -> Vec<crate::cluster::Sleepers> {
        let mut all = Vec::new();
        for p in self.players.all().filter(|p| p.gamemode != 3 && !p.unnoticed_by.contains(crate::plugin::Onlookers::SLEEPERS)) {
            let d = p.snap.dim.index();
            if all.len() <= d {
                all.resize(d + 1, [0; 3]);
            }
            all[d][0] += 1;
            all[d][1] += p.sleep.bed.is_some() as u32;
            all[d][2] += p.sleeps_deeply() as u32;
        }
        all
    }

    // ---------- spawn points ----------

    /// `ServerPlayer.setRespawnPosition`: "Respawn point set" when it moved.
    pub(super) fn set_respawn(&mut self, id: i32, spawn: Option<Spawn>, message: bool) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let Some(s) = spawn else {
            p.extra.remove("respawn");
            return;
        };
        if message && Spawn::of(p).is_none_or(|o| !o.same_place(&s)) {
            let said = Text::key("block.minecraft.set_spawn");
            // (Mojang's Bedrock server says it in grey.)
            let said = if p.snap.edition == Edition::Bedrock { said.color("gray") } else { said };
            p.send(Event::Message { text: Arc::new(said), overlay: false });
        }
        p.extra.insert("respawn", Tag::Compound(s.write()));
        p.send(Event::SpawnPoint { dim: s.dim, pos: s.pos });
    }

    /// `ServerPlayer.findRespawnAndUseSpawnBlock`: where the spawn point puts the player,
    /// using up one of an anchor's charges when `consume`.
    pub(super) fn find_respawn(&mut self, id: i32, consume: bool) -> Respawn {
        let Some(s) = self.players.get(&id).and_then(Spawn::of) else { return Respawn::World };
        let world = self.worlds.get(s.dim).clone();
        let state = world.get_block(s.pos[0], s.pos[1], s.pos[2]);
        let charges = kind::get_int(state, "charges");
        match class(state) {
            "RespawnAnchorBlock" if (s.forced || charges > 0) && self.env_in(s.dim, Attr::RESPAWN_ANCHOR_WORKS, s.pos).as_bool() => {
                let Some(stand) = anchor_stand_up(&world, s.pos) else { return Respawn::Missing };
                if !s.forced && consume {
                    let back = self.dim();
                    self.enter(s.dim);
                    self.set_and_update(s.pos, kind::set_int(state, "charges", charges - 1));
                    self.enter(back);
                }
                Respawn::At(s.dim, stand, yaw_toward(stand, s.pos), 0.0)
            }
            "BedBlock" | "StrawBedBlock" if self.allows(self.bed_rule_in(s.dim, state, s.pos).can_set_spawn, s.dim) => {
                let facing = kind::get_dir(state, "facing").unwrap_or(NORTH);
                match bed_stand_up(&world, s.pos, facing, s.yaw, PLAYER) {
                    Some(stand) => Respawn::At(s.dim, stand, yaw_toward(stand, s.pos), 0.0),
                    None => Respawn::Missing,
                }
            }
            _ if !s.forced => Respawn::Missing,
            _ => {
                // `Block.isPossibleToRespawnInThis`.
                let free = |y: i32| {
                    let b = world.get_block(s.pos[0], y, s.pos[2]);
                    // (Signs, banners and pressure plates have rules of their own.)
                    let thin = || matches!(class(b), "StandingSignBlock" | "WallSignBlock" | "CeilingHangingSignBlock" | "WallHangingSignBlock" | "BannerBlock" | "WallBannerBlock" | "PressurePlateBlock" | "WeightedPressurePlateBlock");
                    !crate::data::behavior::solid(b) && !crate::data::behavior::liquid(b) || thin()
                };
                if free(s.pos[1]) && free(s.pos[1] + 1) {
                    // Mojang's Bedrock server puts the player right on the ground (from above
                    // it, the others would hear every respawn as a landing).
                    let bedrock = self.players.get(&id).is_some_and(|p| p.snap.edition == Edition::Bedrock);
                    let up = if bedrock { 0.0 } else { 0.1 };
                    Respawn::At(s.dim, [s.pos[0] as f64 + 0.5, s.pos[1] as f64 + up, s.pos[2] as f64 + 0.5], s.yaw, s.pitch)
                } else {
                    Respawn::Missing
                }
            }
        }
    }

    /// After dying and respawning by a respawn anchor (vanilla `PlayerList.respawn`): its
    /// sound, for the player alone.
    pub(super) fn respawn_anchor_sound(&self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        let Some(s) = Spawn::of(p) else { return };
        if registry().block_of(self.worlds.get(s.dim).get_block(s.pos[0], s.pos[1], s.pos[2])).name != "respawn_anchor" {
            return;
        }
        let at = [s.pos[0] as f64, s.pos[1] as f64, s.pos[2] as f64];
        p.send(Event::Sound { java: "block.respawn_anchor.deplete", bedrock: "", pos: at, volume: 1.0, pitch: 1.0 });
        p.send(Event::LevelSound { pos: center(s.pos), name: "respawn_anchor.deplete", extra: -1, state: 0, entity: "" });
    }
}
