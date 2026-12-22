//! Testing loot predicates and evaluating number providers in the world (the tree comes
//! from game/predicate.rs): `execute if predicate`, `@e[predicate=...]` and `/compute`.

use super::*;
use crate::game::predicate::*;
use crate::nbt::{Compound, Tag};

/// What a loot context holds (vanilla `LootParams`): commands give the origin and maybe
/// the executing entity, `/compute block` a block and `/compute entity` a target.
#[derive(Clone, Debug, Default)]
pub(in crate::game::sim) struct LootCtx {
    pub this: Option<i32>,
    pub origin: Option<[f64; 3]>,
    /// The block state and where it is (its block entity is read from there).
    pub block: Option<(u16, [i32; 3])>,
    pub target: Option<i32>,
    /// The item used (`match_tool`): advancement locations, block drops.
    pub tool: Option<ItemStack>,
    /// What did the damage (`damage_source_properties`).
    pub damage: Option<crate::game::mob::Damage>,
    /// The enchantment's level (`ENCHANTMENT_LEVEL`; 0: none).
    pub level: i32,
    /// Whether its effect at this place already works (`ENCHANTMENT_ACTIVE`).
    pub active: Option<bool>,
}

/// Nested predicates and providers deeper than this are cut off (a registry entry that
/// names itself).
const MAX_DEPTH: u8 = 64;

/// Java's `ArithmeticException` messages.
fn overflow() -> String {
    "integer overflow".to_string()
}

/// `ContextIntProvider.longToIntSafe`.
fn long_to_int(v: i64) -> Result<i32, String> {
    i32::try_from(v).map_err(|_| format!("Value {v} can't be safely converted to int"))
}

/// `ContextIntProvider.floatToIntSafe`.
fn float_to_int(v: f32) -> Result<i32, String> {
    if !v.is_finite() {
        return Err(format!("Value {} can't be safely converted to int", crate::command::snbt::java_float(v as f64, true)));
    }
    long_to_int(v as i64)
}

/// `Mth.nextFloat`, `Mth.nextInt`.
fn next_float(min: f32, max: f32) -> f32 {
    if min >= max { min } else { fastrand::f32() * (max - min) + min }
}

fn next_int(min: i32, max: i32) -> i32 {
    if min >= max { min } else { min + fastrand::i64(0..=(max as i64 - min as i64)) as i32 }
}

fn pick<T>(l: &[(T, i32)]) -> Option<&T> {
    let total: i64 = l.iter().map(|(_, w)| *w as i64).sum();
    if total <= 0 {
        return None;
    }
    let mut r = fastrand::i64(0..total);
    for (v, w) in l {
        r -= *w as i64;
        if r < 0 {
            return Some(v);
        }
    }
    None
}

// ---------- conditions ----------
//
// `s` is None where nobody is at hand to ask about the world: a condition on an item alone
// (the wear of an item) gets by without.

pub(in crate::game::sim) fn test_cond(s: Option<&Sim>, c: &Cond, ctx: &LootCtx, depth: u8) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    let d = depth + 1;
    match c {
        Cond::AllOf(l) => l.iter().all(|x| test_cond(s, x, ctx, d)),
        Cond::AnyOf(l) => l.iter().any(|x| test_cond(s, x, ctx, d)),
        Cond::Inverted(x) => !test_cond(s, x, ctx, d),
        Cond::Ref(id) => match registry_entry("predicate", id).map(|t| condition(&t)) {
            Some(Ok(x)) => test_cond(s, &x, ctx, d),
            _ => false,
        },
        Cond::RandomChance(p) => fastrand::f32() < get_float(s, p, ctx, d),
        Cond::RandomChanceUnenchanted(chance) => fastrand::f32() < *chance,
        Cond::Entity { target, pred } => {
            let Some(pred) = pred else { return true };
            match (s, loot_entity(s, *target, ctx)) {
                (Some(s), Some(e)) => s.entity_matches(pred, ctx.origin, e, d),
                _ => false,
            }
        }
        Cond::Scores { target, scores } => {
            let (Some(sim), Some(e)) = (s, loot_entity(s, *target, ctx)) else { return false };
            let holder = sim.score_name(e);
            scores.iter().all(|(obj, range)| sim.cmd.scores.objective(obj).is_some() && sim.score_of(&holder, obj).is_some_and(|v| int_range_test(s, range, v, ctx, d)))
        }
        Cond::FloatCheck(p, range) => {
            let v = get_float(s, p, ctx, d);
            float_range_test(s, range, v, ctx, d)
        }
        Cond::IntCheck(p, range) => {
            let v = get_int(s, p, ctx, d);
            int_range_test(s, range, v, ctx, d)
        }
        Cond::MatchTool(p) => ctx.tool.as_ref().is_some_and(|t| p.as_ref().is_none_or(|p| item_pred_matches(p, t))),
        Cond::DamageSource(p) => match (&ctx.damage, ctx.origin) {
            (Some(dmg), Some(o)) => p.as_ref().is_none_or(|p| s.is_some_and(|s| s.damage_source_matches(p, o, dmg, d))),
            _ => false,
        },
        Cond::EnchantmentActive(want) => ctx.active == Some(*want),
        Cond::KilledByPlayer | Cond::EnvAttribute(_) => false,
        Cond::SurvivesExplosion => true,
        Cond::Location { pred, offset } => {
            let Some(o) = ctx.origin else { return false };
            match pred {
                None => true,
                Some(l) => s.is_some_and(|s| s.location_matches(l, [o[0] + offset[0] as f64, o[1] + offset[1] as f64, o[2] + offset[2] as f64])),
            }
        }
        Cond::MatchBlock(p) => match ctx.block {
            Some((state, pos)) => s.is_some_and(|s| s.block_state_matches(p, state) && s.block_entity_matches(p, pos)),
            None => false,
        },
        Cond::TableBonus(chances) => fastrand::f32() < chances[0],
        Cond::Time { clock, period, value } => {
            let Some(sim) = s else { return false };
            let i = crate::game::time::CLOCKS.iter().position(|c| c == clock);
            let mut t = i.map_or(0, |i| sim.clock_ticks(i));
            if let Some(p) = period {
                if *p != 0 {
                    t %= p;
                }
            }
            int_range_test(s, value, t as i32, ctx, d)
        }
        Cond::Weather { raining, thundering } => {
            let Some(s) = s else { return false };
            let (r, th) = (s.is_raining(), s.is_thundering());
            raining.is_none_or(|x| x == r) && thundering.is_none_or(|x| x == th)
        }
    }
}

/// The entity a condition names: commands know `this` and `/compute entity`'s target, the
/// conditions of enchantments who dealt the damage.
fn loot_entity(s: Option<&Sim>, t: Target, ctx: &LootCtx) -> Option<i32> {
    match t {
        Target::This => ctx.this,
        Target::TargetEntity => ctx.target,
        Target::Attacker => ctx.damage.as_ref().and_then(|d| d.attacker),
        Target::DirectAttacker => ctx.damage.as_ref().and_then(|d| d.direct),
        _ => None,
    }
    .filter(|id| s.is_some_and(|s| s.ent(*id).is_some()))
}

fn int_range_test(s: Option<&Sim>, r: &IntRange, v: i32, ctx: &LootCtx, d: u8) -> bool {
    match r {
        IntRange::Point(p) => get_int(s, p, ctx, d) == v,
        IntRange::Line(lo, hi) => lo.as_ref().is_none_or(|p| v >= get_int(s, p, ctx, d)) && hi.as_ref().is_none_or(|p| v <= get_int(s, p, ctx, d)),
    }
}

fn float_range_test(s: Option<&Sim>, r: &FloatRange, v: f32, ctx: &LootCtx, d: u8) -> bool {
    match r {
        FloatRange::Point(p) => get_float(s, p, ctx, d) == v,
        FloatRange::Line(lo, hi) => lo.as_ref().is_none_or(|p| v >= get_float(s, p, ctx, d)) && hi.as_ref().is_none_or(|p| v <= get_float(s, p, ctx, d)),
    }
}

// ---------- number providers ----------

/// `getFloat`: 0 for errors and values that are not finite.
pub(in crate::game::sim) fn get_float(s: Option<&Sim>, p: &FloatP, ctx: &LootCtx, d: u8) -> f32 {
    match eval_float(s, p, ctx, d) {
        Ok(v) if v.is_finite() => v,
        _ => 0.0,
    }
}

pub(in crate::game::sim) fn get_int(s: Option<&Sim>, p: &IntP, ctx: &LootCtx, d: u8) -> i32 {
    eval_int(s, p, ctx, d).unwrap_or(0)
}

/// `getFloatUnsafe`: errors carry the `ArithmeticException` message.
pub(in crate::game::sim) fn eval_float(s: Option<&Sim>, p: &FloatP, ctx: &LootCtx, depth: u8) -> Result<f32, String> {
    if depth > MAX_DEPTH {
        return Ok(0.0);
    }
    let d = depth + 1;
    let f = |x: &FloatP| eval_float(s, x, ctx, d);
    Ok(match p {
        FloatP::Const(v) => *v,
        FloatP::Ref(id) => match registry_entry("context_float_provider", id).map(|t| float_provider(&t)) {
            Some(Ok(x)) => get_float(s, &x, ctx, d),
            _ => 0.0,
        },
        FloatP::Uniform(a, b) => {
            let (lo, hi) = (f(a)?, f(b)?);
            next_float(lo, hi)
        }
        FloatP::Unary(op, x) => {
            let v = f(x)?;
            match op {
                Unary::Abs => v.abs(),
                Unary::Ceil => java_ceil(v) as f32,
                Unary::Floor => (v as f64).floor() as f32,
                Unary::Round => java_round(v) as f32,
                Unary::Trunc => {
                    if v > 0.0 {
                        (v as f64).floor() as f32
                    } else {
                        (v as f64).ceil() as f32
                    }
                }
                Unary::Negate => -v,
                Unary::Sqrt => (v as f64).sqrt() as f32,
                Unary::Sin => crate::world::worldgen::mth::sin(v as f64),
                Unary::Cos => crate::world::worldgen::mth::cos(v as f64),
            }
        }
        FloatP::Binary(op, a, b) => match op {
            Binary::Sub => f(a)? - f(b)?,
            Binary::Div => f(a)? / f(b)?,
            _ => {
                let r = f(b)?;
                if r == 0.0 { f32::NAN } else { f(a)? % r }
            }
        },
        FloatP::Aggregate(op, l) => {
            let mut vals = Vec::with_capacity(l.len());
            for x in l {
                vals.push(f(x)?);
            }
            match op {
                Aggregate::Sum => vals.iter().fold(0.0f32, |a, v| a + v),
                Aggregate::Product => vals.iter().fold(1.0f32, |a, v| a * v),
                Aggregate::Min => vals.iter().fold(f32::MAX, |a, v| java_min(a, *v)),
                Aggregate::Max => vals.iter().fold(-f32::MAX, |a, v| java_max(a, *v)),
                Aggregate::Avg => vals.iter().fold(0.0f32, |a, v| a + v) / vals.len() as f32,
                Aggregate::Length => (vals.iter().fold(0.0f32, |a, v| a + v * v) as f64).sqrt() as f32,
            }
        }
        FloatP::Pow(a, b) => {
            let (base, exp) = (f(a)?, f(b)?);
            if base == 0.0 && exp == 0.0 { f32::NAN } else { (base as f64).powf(exp as f64) as f32 }
        }
        FloatP::Conditional(c, t, e) => {
            if test_cond(s, c, ctx, d) {
                f(t)?
            } else {
                f(e)?
            }
        }
        FloatP::Dispatch(cases, default) => match cases.iter().find(|(c, _)| test_cond(s, c, ctx, d)) {
            Some((_, v)) => f(v)?,
            None => f(default)?,
        },
        FloatP::Weighted(l) => match pick(l) {
            Some(v) => f(v)?,
            None => 0.0,
        },
        FloatP::Storage(at, fallback) => match s.and_then(|x| x.stored_number(at)) {
            Some(t) => t.as_f64().unwrap_or(0.0) as f32,
            None => f(fallback)?,
        },
        FloatP::FromInt(i) => eval_int(s, i, ctx, d)? as f32,
        FloatP::EnchantmentLevel(amount) => amount.at(ctx.level),
        FloatP::EnvAttribute(_) => 0.0,
    })
}

pub(in crate::game::sim) fn eval_int(s: Option<&Sim>, p: &IntP, ctx: &LootCtx, depth: u8) -> Result<i32, String> {
    if depth > MAX_DEPTH {
        return Ok(0);
    }
    let d = depth + 1;
    let f = |x: &IntP| eval_int(s, x, ctx, d);
    Ok(match p {
        IntP::Const(v) => *v,
        IntP::Ref(id) => match registry_entry("context_int_provider", id).map(|t| int_provider(&t)) {
            Some(Ok(x)) => get_int(s, &x, ctx, d),
            _ => 0,
        },
        IntP::Uniform(a, b) => {
            let (lo, hi) = (f(a)?, f(b)?);
            next_int(lo, hi)
        }
        IntP::Binomial(n, p) => {
            let n = f(n)?;
            let p = eval_float(s, p, ctx, d)?;
            if !p.is_finite() {
                return Err(format!("Invalid value: {}", crate::command::snbt::java_float(p as f64, true)));
            }
            (0..n.max(0)).filter(|_| fastrand::f32() < p).count() as i32
        }
        IntP::Unary(op, x) => {
            let v = f(x)?;
            match op {
                Unary::Abs => v.checked_abs().ok_or_else(|| "Overflow to represent absolute value of Integer.MIN_VALUE".to_string())?,
                _ => v.checked_neg().ok_or_else(overflow)?,
            }
        }
        IntP::Binary(op, a, b) => {
            let (l, r) = (f(a)?, f(b)?);
            if r == 0 && !matches!(op, Binary::Sub) {
                return Err("/ by zero".to_string());
            }
            match op {
                Binary::Sub => l.checked_sub(r).ok_or_else(overflow)?,
                Binary::Div => l.checked_div(r).ok_or_else(overflow)?,
                Binary::Mod => l.wrapping_rem(r),
                Binary::FloorDiv => {
                    let q = l.checked_div(r).ok_or_else(overflow)?;
                    if (l % r != 0) && ((l < 0) != (r < 0)) { q - 1 } else { q }
                }
                Binary::FloorMod => l.wrapping_rem(r).wrapping_add(r).wrapping_rem(r),
            }
        }
        IntP::Aggregate(op, l) => {
            let mut vals = Vec::with_capacity(l.len());
            for x in l {
                vals.push(f(x)? as i64);
            }
            match op {
                Aggregate::Sum => long_to_int(vals.iter().fold(0i64, |a, v| a.wrapping_add(*v)))?,
                Aggregate::Product => long_to_int(vals.iter().fold(1i64, |a, v| a.wrapping_mul(*v)))?,
                Aggregate::Min => vals.iter().copied().fold(i32::MAX as i64, i64::min) as i32,
                Aggregate::Max => vals.iter().copied().fold(i32::MIN as i64, i64::max) as i32,
                _ => {
                    let n = vals.len().max(1) as i64;
                    long_to_int(vals.iter().sum::<i64>() / n)?
                }
            }
        }
        IntP::Pow(a, b) => {
            let (base, exp) = (f(a)?, f(b)?);
            if base == 0 && exp == 0 {
                return Err("Result of 0 to the power of 0 is undefined".to_string());
            }
            if exp < 0 {
                return Err("negative exponent".to_string());
            }
            base.checked_pow(exp as u32).ok_or_else(overflow)?
        }
        IntP::Conditional(c, t, e) => {
            if test_cond(s, c, ctx, d) {
                f(t)?
            } else {
                f(e)?
            }
        }
        IntP::Dispatch(cases, default) => match cases.iter().find(|(c, _)| test_cond(s, c, ctx, d)) {
            Some((_, v)) => f(v)?,
            None => f(default)?,
        },
        IntP::Weighted(l) => match pick(l) {
            Some(v) => f(v)?,
            None => 0,
        },
        IntP::Storage(at, fallback) => match s.and_then(|x| x.stored_number(at)) {
            // `Number.intValue()`: integers wrap, decimals saturate.
            Some(Tag::Float(v)) => v as i32,
            Some(Tag::Double(v)) => v as i32,
            Some(t) => t.as_i64().unwrap_or(0) as i32,
            None => f(fallback)?,
        },
        IntP::Score(holder, obj, fallback) => {
            let Some(sim) = s else { return f(fallback) };
            let name = match holder {
                ScoreHolder::Fixed(n) => Some(n.clone()),
                ScoreHolder::Context(t) => loot_entity(s, *t, ctx).map(|e| sim.score_name(e)),
            };
            match name.filter(|_| sim.cmd.scores.objective(obj).is_some()).and_then(|n| sim.score_of(&n, obj)) {
                Some(v) => v,
                None => f(fallback)?,
            }
        }
        IntP::FromFloat(x) => float_to_int(eval_float(s, x, ctx, d)?)?,
        IntP::EnvAttribute(_) => 0,
    })
}

impl Sim {
    pub(in crate::game::sim) fn test_cond(&self, c: &Cond, ctx: &LootCtx, depth: u8) -> bool {
        test_cond(Some(self), c, ctx, depth)
    }

    /// `getFloat`: 0 for errors and values that are not finite.
    pub(in crate::game::sim) fn get_float(&self, p: &FloatP, ctx: &LootCtx, d: u8) -> f32 {
        get_float(Some(self), p, ctx, d)
    }

    pub(in crate::game::sim) fn get_int(&self, p: &IntP, ctx: &LootCtx, d: u8) -> i32 {
        get_int(Some(self), p, ctx, d)
    }

    /// `getFloatUnsafe`: errors carry the `ArithmeticException` message.
    pub(in crate::game::sim) fn eval_float(&self, p: &FloatP, ctx: &LootCtx, d: u8) -> Result<f32, String> {
        eval_float(Some(self), p, ctx, d)
    }

    pub(in crate::game::sim) fn eval_int(&self, p: &IntP, ctx: &LootCtx, d: u8) -> Result<i32, String> {
        eval_int(Some(self), p, ctx, d)
    }

    /// `StoredNumberAccess.getNumericTag`: exactly one numeric tag at the path.
    fn stored_number(&self, s: &Stored) -> Option<Tag> {
        let root = Tag::Compound(self.cmd.storage.get(&s.storage));
        let found = super::data::path_get_checked(&s.path, &root).ok()?;
        match found.as_slice() {
            [t] if matches!(t, Tag::Byte(_) | Tag::Short(_) | Tag::Int(_) | Tag::Long(_) | Tag::Float(_) | Tag::Double(_)) => Some(t.clone()),
            _ => None,
        }
    }

    // ---------- entities ----------

    pub(in crate::game::sim) fn entity_matches(&self, p: &EntityPred, origin: Option<[f64; 3]>, id: i32, d: u8) -> bool {
        if d > MAX_DEPTH {
            return false;
        }
        let Some(e) = self.ent(id) else { return false };
        p.parts.iter().all(|part| self.entity_part(part, origin, &e, d))
    }

    fn entity_part(&self, part: &EPart, origin: Option<[f64; 3]>, e: &select::Ent, d: u8) -> bool {
        let player = self.players.get(&e.id);
        let mob = self.mobs.list.get(&e.id);
        let living = player.is_some() || mob.is_some_and(|m| m.t.has(crate::game::mob::types::MobType::LIVING));
        let other = |id: Option<i32>, p: &EntityPred| id.is_some_and(|i| self.entity_matches(p, origin, i, d + 1));
        match part {
            EPart::Type(h) => h.has(e.ty),
            EPart::Location(l) => self.location_matches(l, e.pos),
            EPart::SteppingOn(l) => {
                if !self.ent_on_ground(e.id) {
                    return false;
                }
                let on = [e.pos[0].floor(), (e.pos[1] - 0.2).floor(), e.pos[2].floor()];
                self.location_matches(l, [on[0] + 0.5, on[1] + 0.5, on[2] + 0.5])
            }
            EPart::MovementAffectedBy(l) => {
                let b = [e.pos[0].floor(), (e.pos[1] - 0.500001).floor(), e.pos[2].floor()];
                self.location_matches(l, [b[0] + 0.5, b[1] + 0.5, b[2] + 0.5])
            }
            EPart::Distance(dp) => origin.is_some_and(|o| distance_matches(dp, o, e.pos)),
            EPart::Movement(b) => {
                let v = mob.map_or([0.0; 3], |m| m.vel);
                let fall = player.map(|p| p.fall_distance).or(mob.map(|m| m.fall_distance)).unwrap_or(0.0);
                let h = (v[0] * v[0] + v[2] * v[2]).sqrt();
                let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                b[0].matches(v[0]) && b[1].matches(v[1]) && b[2].matches(v[2]) && b[3].matches(speed) && b[4].matches(h) && b[5].matches(v[1].abs()) && b[6].matches(fall)
            }
            EPart::Effects(list) => {
                let effects = match (player, mob) {
                    (Some(p), _) => &p.effects,
                    (_, Some(m)) if m.t.has(crate::game::mob::types::MobType::LIVING) => &m.effects,
                    _ => return false,
                };
                list.iter().all(|(id, ep)| {
                    let Some(n) = crate::game::effect::by_name(crate::command::reader::short_id(id)) else { return false };
                    let Some(x) = effects.iter().find(|x| x.id == n) else { return false };
                    ep.amplifier.matches(x.amplifier as f64) && ep.duration.matches(x.duration as f64) && ep.ambient.is_none_or(|a| a == x.ambient) && ep.visible.is_none_or(|v| v == x.particles)
                })
            }
            EPart::Nbt(c) => self.ent_compare_nbt(e.id).is_some_and(|n| select::nbt_matches(&Tag::Compound(c.clone()), &Tag::Compound(n))),
            EPart::Flags(flags) => flags.iter().all(|(f, want)| self.ent_flag(e.id, *f) == *want),
            EPart::Equipment(slots) => living && slots.iter().all(|(n, ip)| self.item_pred_matches(ip, &self.entity_slot(e.id, *n).unwrap_or_default())),
            EPart::Periodic(n) => {
                let age = player.map(|p| p.age).or(mob.map(|m| m.age)).or_else(|| self.entities.get(&e.id).map(|x| x.ticks)).unwrap_or(0);
                age % *n as u32 == 0
            }
            EPart::Vehicle(p) => other(mob.and_then(|m| m.vehicle), p),
            EPart::Passenger(p) => mob.is_some_and(|m| m.passengers.iter().any(|x| self.entity_matches(p, origin, *x, d + 1))),
            EPart::Targeted(p) => other(mob.and_then(|m| m.target), p),
            EPart::Team(t) => self.team_of(e.id).as_deref() == Some(t.as_str()),
            EPart::Slots(ranges) => ranges.iter().all(|(slots, ip)| slots.iter().any(|n| self.entity_slot(e.id, *n).is_some_and(|s| self.item_pred_matches(ip, &s)))),
            EPart::Components(c) => {
                let have = self.ent_components(e.id);
                c.0.iter().all(|(k, v)| have.iter().any(|(n, x)| n == crate::command::reader::short_id(k) && Some(x.as_str()) == v.as_str().map(crate::command::reader::short_id)))
            }
            EPart::PartialComponents(l) => l.is_empty(),
            EPart::Tags { any, all, none } => {
                let tags = self.ent_tags(e.id);
                any.as_ref().is_none_or(|l| l.iter().any(|t| tags.contains(t))) && none.as_ref().is_none_or(|l| !l.iter().any(|t| tags.contains(t))) && all.as_ref().is_none_or(|l| l.iter().all(|t| tags.contains(t)))
            }
            EPart::Player(pp) => player.is_some_and(|p| self.player_pred_matches(pp, e.id, p, d)),
            EPart::Sheep(sheared) => match mob {
                Some(m) if e.ty == "minecraft:sheep" => {
                    let mut t = crate::game::loot::This::default();
                    m.b.loot_this(m, &mut t);
                    sheared.is_none_or(|s| t.sheared == Some(s))
                }
                _ => false,
            },
            EPart::CubeMob(b) => match mob {
                Some(_) if matches!(e.ty, "minecraft:slime" | "minecraft:magma_cube") => {
                    let size = self.ent_nbt(e.id).and_then(|n| n.int("Size")).unwrap_or(0) + 1;
                    b.matches(size as f64)
                }
                _ => false,
            },
            EPart::Raider { has_raid, captain } => {
                matches!(e.ty, "minecraft:pillager" | "minecraft:vindicator" | "minecraft:evoker" | "minecraft:illusioner" | "minecraft:ravager" | "minecraft:witch") && !has_raid && !captain
            }
            EPart::Lightning { fire, struck } => match mob.and_then(|m| crate::game::mob::lightning::bolt(m)) {
                // `getHitEntities` lists the struck entities still alive.
                Some(b) => fire.matches(b.blocks_set_on_fire as f64) && struck.as_ref().is_none_or(|sp| b.hit.iter().any(|&h| self.ent(h).is_some_and(|x| x.alive) && self.entity_matches(sp, origin, h, d + 1))),
                None => false,
            },
            EPart::FishingHook(open) => mob.and_then(|m| crate::game::mob::projectile::hook(m)).is_some_and(|h| open.is_none_or(|o| o == h.open_water)),
        }
    }

    /// The entity data an `nbt` predicate compares and `/data get` shows (vanilla
    /// `NbtPredicate.getEntityTagToCompare`: players add `SelectedItem`).
    pub(super) fn ent_compare_nbt(&self, id: i32) -> Option<Compound> {
        let mut n = self.ent_nbt(id)?;
        // `saveWithoutId`: only riders carry their type.
        n.remove("id");
        if let Some(p) = self.players.get(&id) {
            let held = p.inv.held();
            if !held.is_empty() {
                n.insert("SelectedItem", Tag::Compound(held.to_nbt()));
            }
        }
        Some(n)
    }

    fn ent_on_ground(&self, id: i32) -> bool {
        if let Some(p) = self.players.get(&id) {
            return p.snap.pos.on_ground;
        }
        if let Some(m) = self.mobs.list.get(&id) {
            return m.on_ground;
        }
        self.entities.get(&id).is_some_and(|e| e.on_ground)
    }

    fn ent_flag(&self, id: i32, f: Flag) -> bool {
        if let Some(p) = self.players.get(&id) {
            return match f {
                Flag::OnGround => p.snap.pos.on_ground,
                Flag::OnFire => p.env.fire > 0,
                Flag::Sneaking => p.env.sneaking,
                Flag::Sprinting => p.sprinting,
                Flag::Flying => p.extra.compound("abilities").and_then(|a| a.int("flying")).unwrap_or(0) != 0,
                Flag::InWater => self.in_water_at(p.snap.pos.x, p.snap.pos.y, p.snap.pos.z),
                Flag::Swimming | Flag::Baby | Flag::FallFlying => false,
            };
        }
        if let Some(m) = self.mobs.list.get(&id) {
            return match f {
                Flag::OnGround => m.on_ground,
                Flag::OnFire => m.on_fire(),
                Flag::Sneaking => m.crouching,
                Flag::Sprinting => m.sprinting,
                Flag::Swimming => m.swimming,
                Flag::Baby => m.baby_age < 0,
                Flag::InWater => self.in_water_at(m.pos[0], m.pos[1], m.pos[2]),
                Flag::Flying | Flag::FallFlying => false,
            };
        }
        match (self.entities.get(&id), f) {
            (Some(e), Flag::OnGround) => e.on_ground,
            (Some(e), Flag::InWater) => self.in_water_at(e.pos[0], e.pos[1], e.pos[2]),
            _ => false,
        }
    }

    fn in_water_at(&self, x: f64, y: f64, z: f64) -> bool {
        let s = self.world.get_block(x.floor() as i32, y.floor() as i32, z.floor() as i32);
        let r = registry();
        r.block_of(s).name == "water" || r.prop(s, "waterlogged") == Some("true") || matches!(r.block_of(s).name, "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass" | "bubble_column")
    }

    /// The data components a mob shows predicates (`sheep/color`, variants), without
    /// namespaces on either side.
    fn ent_components(&self, id: i32) -> Vec<(String, String)> {
        let Some(m) = self.mobs.list.get(&id) else { return Vec::new() };
        let mut t = crate::game::loot::This::default();
        m.b.loot_this(m, &mut t);
        t.components
    }

    fn player_pred_matches(&self, pp: &PlayerPred, id: i32, p: &crate::game::player::Player, d: u8) -> bool {
        if !pp.level.matches(p.xp_level as f64) || !pp.food.matches(p.food as f64) || !pp.saturation.matches(p.saturation as f64) {
            return false;
        }
        if pp.gamemodes.as_ref().is_some_and(|g| !g.contains(&p.gamemode)) {
            return false;
        }
        if pp.stats > 0 || !pp.input.is_empty() {
            return false;
        }
        let rs = crate::game::recipe::recipes();
        let knows = |id: &str| {
            let short = id.strip_prefix("minecraft:").unwrap_or(id);
            rs.by_key.get(id).or_else(|| rs.by_key.get(short)).is_some_and(|i| p.book.known.contains(i))
        };
        if !pp.recipes.iter().all(|(r, want)| knows(r) == *want) {
            return false;
        }
        let adv = &self.cmd.adv;
        let advancements_ok = pp.advancements.iter().all(|(a, check)| {
            let Some(i) = adv.tree.get(a) else { return false };
            match check {
                AdvCheck::Done(done) => adv.is_done(id, i) == *done,
                AdvCheck::Criteria(c) => c.iter().all(|(name, done)| adv.crit_state(id, i, name).unwrap_or(false) == *done),
            }
        });
        let _ = d;
        advancements_ok && pp.looking_at.is_none()
    }

    // ---------- locations and blocks ----------

    pub(in crate::game::sim) fn location_matches(&self, l: &LocPred, pos: [f64; 3]) -> bool {
        if !(l.x.matches(pos[0]) && l.y.matches(pos[1]) && l.z.matches(pos[2])) {
            return false;
        }
        if l.dimension.as_ref().is_some_and(|dim| dim != self.dim().key()) {
            return false;
        }
        let b = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
        let cp = crate::world::ChunkPos::of_block(b[0], b[2]);
        let in_height = self.dim().contains_y(b[1]);
        let loaded = self.world.with_loaded_chunk(cp, |_| ()).is_some();
        if let Some(biomes) = &l.biomes {
            let biome = self.world.with_loaded_chunk(cp, |c| c.biome(b[0], b[1], b[2]));
            let hit = biome.is_some_and(|id| biomes.has(registry().biomes[id as usize].0));
            if !hit {
                return false;
            }
        }
        if let Some(h) = &l.structures {
            if !loaded || !self.structure_piece_at(b, h) {
                return false;
            }
        }
        if let Some(smokey) = l.smokey {
            if !loaded || smokey != self.smokey_pos(b) {
                return false;
            }
        }
        if let Some(light) = &l.light {
            if !loaded || !light.matches(self.max_local_raw_brightness(b) as f64) {
                return false;
            }
        }
        if let Some(bp) = &l.block {
            if !loaded || !in_height {
                return false;
            }
            let state = self.world.get_block(b[0], b[1], b[2]);
            if !self.block_state_matches(bp, state) || !self.block_entity_matches(bp, b) {
                return false;
            }
        }
        if let Some(fp) = &l.fluid {
            if !loaded || !self.fluid_matches(fp, b) {
                return false;
            }
        }
        if let Some(sky) = l.can_see_sky {
            if sky != (self.world.sky_light(b[0], b[1], b[2]) >= 15) {
                return false;
            }
        }
        true
    }

    /// `StructureManager.getStructureWithPieceAt(pos, structures).isValid()`: a piece of
    /// one of these structures holds the block (the chunk's references lead to the starts).
    fn structure_piece_at(&self, b: [i32; 3], h: &Holders) -> bool {
        let cp = crate::world::ChunkPos::of_block(b[0], b[2]);
        let refs: Vec<(String, Vec<i64>)> = self
            .world
            .with_loaded_chunk(cp, |c| {
                let Some(r) = c.extra.compound("structures").and_then(|s| s.compound("References")) else { return Vec::new() };
                r.0.iter()
                    .filter(|(k, _)| h.has(k))
                    .filter_map(|(k, v)| match v {
                        Tag::LongArray(l) => Some((k.clone(), l.clone())),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (key, chunks) in refs {
            for packed in chunks {
                let at = crate::world::ChunkPos { x: packed as i32, z: (packed >> 32) as i32 };
                let hit = self.world.with_existing_chunk(at, |c| {
                    let Some(start) = c.extra.compound("structures").and_then(|s| s.compound("starts")).and_then(|s| s.compound(&key)) else { return false };
                    let Some(Tag::List(_, pieces)) = start.get("Children") else { return false };
                    pieces.iter().any(|piece| match piece {
                        Tag::Compound(p) => match p.get("BB") {
                            Some(Tag::IntArray(bb)) => bb.len() == 6 && (bb[0]..=bb[3]).contains(&b[0]) && (bb[1]..=bb[4]).contains(&b[1]) && (bb[2]..=bb[5]).contains(&b[2]),
                            _ => false,
                        },
                        _ => false,
                    })
                });
                if hit == Some(true) {
                    return true;
                }
            }
        }
        false
    }

    /// `DamageSourcePredicate.matches`: the damage type's tags, then the direct entity
    /// (the arrow), the source entity (who shot it) and whether they are the same.
    pub(in crate::game::sim) fn damage_source_matches(&self, p: &DmgSrcPred, origin: [f64; 3], dmg: &crate::game::mob::Damage, d: u8) -> bool {
        let ty = format!("minecraft:{}", dmg.kind.name());
        if !p.tags.iter().all(|(h, expected)| h.has(&ty) == *expected) {
            return false;
        }
        let ent = |pred: &Option<EntityPred>, id: Option<i32>| pred.as_ref().is_none_or(|pr| id.is_some_and(|i| self.entity_matches(pr, Some(origin), i, d + 1)));
        ent(&p.direct, dmg.direct) && ent(&p.source, dmg.attacker) && p.is_direct.is_none_or(|x| x == (dmg.attacker == dmg.direct))
    }

    /// `CampfireBlock.isSmokeyPos`: a lit campfire up to 5 blocks below, with nothing
    /// solid between.
    pub(in crate::game::sim) fn smokey_pos(&self, b: [i32; 3]) -> bool {
        let r = registry();
        for i in 1..=5 {
            let s = self.world.get_block(b[0], b[1] - i, b[2]);
            let name = r.block_of(s).name;
            if matches!(name, "campfire" | "soul_campfire") {
                return r.prop(s, "lit") == Some("true");
            }
            if !crate::data::behavior::air(s) && crate::data::behavior::solid(s) {
                return false;
            }
        }
        false
    }

    /// `BlockPredicate.matches` for the block at `pos`.
    pub(in crate::game::sim) fn block_pred_at(&self, p: &BlockPred, pos: [i32; 3]) -> bool {
        self.block_state_matches(p, self.world.get_block(pos[0], pos[1], pos[2])) && self.block_entity_matches(p, pos)
    }

    fn block_state_matches(&self, p: &BlockPred, state: u16) -> bool {
        let r = registry();
        let name = r.block_of(state).name;
        if p.blocks.as_ref().is_some_and(|h| !h.has(name)) {
            return false;
        }
        p.state.iter().all(|(k, m)| match r.prop(state, k) {
            None => false,
            Some(v) => state_value_matches(r, state, k, v, m),
        })
    }

    fn block_entity_matches(&self, p: &BlockPred, pos: [i32; 3]) -> bool {
        if p.nbt.is_none() && p.components.is_none() && p.partial.is_empty() {
            return true;
        }
        let Some(be) = self.world.block_entity(pos[0], pos[1], pos[2]) else { return false };
        if let Some(n) = &p.nbt {
            if !select::nbt_matches(&Tag::Compound(n.clone()), &Tag::Compound(be.clone())) {
                return false;
            }
        }
        let comps = be.compound("components").cloned().unwrap_or_default();
        if let Some(c) = &p.components {
            if !c.0.iter().all(|(k, v)| comps.get(&full_key(k)) == Some(v)) {
                return false;
            }
        }
        p.partial.iter().all(|cp| comps.get(&full_key(&cp.ty)).is_some_and(|have| comp_pred_matches(cp, have, None)))
    }

    fn fluid_matches(&self, fp: &FluidPred, b: [i32; 3]) -> bool {
        let r = registry();
        let s = self.world.get_block(b[0], b[1], b[2]);
        let name = r.block_of(s).name;
        let waterlogged = r.prop(s, "waterlogged") == Some("true");
        let level = r.prop(s, "level").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
        let (fluid, amount, falling) = match name {
            "water" | "bubble_column" | "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass" => (if level == 0 { "water" } else { "flowing_water" }, if level == 0 || level >= 8 { 8 } else { 8 - level }, level >= 8),
            "lava" => (if level == 0 { "lava" } else { "flowing_lava" }, if level == 0 || level >= 8 { 8 } else { 8 - level }, level >= 8),
            _ if waterlogged => ("water", 8, false),
            _ => ("empty", 0, false),
        };
        if fp.fluids.as_ref().is_some_and(|h| !h.has(fluid)) {
            return false;
        }
        fp.state.iter().all(|(k, m)| {
            let v = match (k.as_str(), fluid) {
                ("falling", "flowing_water" | "flowing_lava" | "water" | "lava") => falling.to_string(),
                ("level", "flowing_water" | "flowing_lava") => amount.to_string(),
                _ => return false,
            };
            match m {
                StateMatch::Exact(x) => *x == v,
                StateMatch::Range(lo, hi) => {
                    let n: i64 = v.parse().unwrap_or(0);
                    lo.as_ref().is_none_or(|x| x.parse::<i64>().is_ok_and(|l| n >= l)) && hi.as_ref().is_none_or(|x| x.parse::<i64>().is_ok_and(|h| n <= h))
                }
            }
        })
    }

    // ---------- items ----------

    pub(in crate::game::sim) fn item_pred_matches(&self, p: &ItemPred, s: &ItemStack) -> bool {
        item_pred_matches(p, s)
    }
}

pub(in crate::game::sim) fn item_pred_matches(p: &ItemPred, s: &ItemStack) -> bool {
    let (name, count) = if s.is_empty() { ("air", 0) } else { (s.info().name, s.count as i32) };
    if p.items.as_ref().is_some_and(|h| !h.has(name)) {
        return false;
    }
    if !p.count.matches(count as f64) {
        return false;
    }
    if let Some(c) = &p.components {
        for (k, v) in c.0.iter() {
            let key = full_key(k);
            let have = s.components.as_ref().and_then(|x| x.get(&key));
            if have != Some(v) {
                return false;
            }
        }
    }
    p.partial.iter().all(|cp| {
        let have = s.components.as_ref().and_then(|x| x.get(&full_key(&cp.ty)));
        match cp.ty.as_str() {
            "damage" => s.max_damage() > 0 && comp_pred_matches(cp, &Tag::Int(s.damage() as i32), Some(s)),
            _ => have.is_some_and(|h| comp_pred_matches(cp, h, Some(s))),
        }
    })
}

fn full_key(k: &str) -> String {
    if k.contains(':') { k.to_string() } else { format!("minecraft:{k}") }
}

/// A data component predicate against the component's value.
fn comp_pred_matches(cp: &CompPred, have: &Tag, stack: Option<&ItemStack>) -> bool {
    let want = &cp.value;
    let wb = |k: &str| want.as_compound().and_then(|c| c.get(k)).and_then(|t| crate::game::predicate::bounds(t).ok()).unwrap_or_default();
    match cp.ty.as_str() {
        "damage" => {
            let damage = have.as_i64().unwrap_or(0) as f64;
            let max = stack.map_or(0, |s| s.max_damage()) as f64;
            wb("damage").matches(damage) && wb("durability").matches(max - damage)
        }
        "enchantments" | "stored_enchantments" => {
            let Some(l) = want.as_list() else { return false };
            let ench = have.as_compound().cloned().unwrap_or_default();
            l.iter().all(|e| {
                let Some(c) = e.as_compound() else { return false };
                let levels = c.get("levels").and_then(|t| crate::game::predicate::bounds(t).ok()).unwrap_or_default();
                let names: Option<Vec<String>> = c.get("enchantments").map(|t| match t {
                    Tag::String(s) if s.starts_with('#') => crate::game::predicate::tag_members("enchantment", &full_key(&s[1..])).unwrap_or_default(),
                    Tag::String(s) => vec![full_key(s)],
                    Tag::List(_, l) => l.iter().filter_map(|x| x.as_str()).map(full_key).collect(),
                    _ => Vec::new(),
                });
                match names {
                    Some(n) => n.iter().any(|id| ench.get(id).and_then(|v| v.as_i64()).is_some_and(|lvl| levels.matches(lvl as f64))),
                    None => {
                        if levels.any() {
                            !ench.0.is_empty()
                        } else {
                            ench.0.iter().any(|(_, v)| v.as_i64().is_some_and(|lvl| levels.matches(lvl as f64)))
                        }
                    }
                }
            })
        }
        "custom_data" => match want {
            Tag::Compound(_) => select::nbt_matches(want, have),
            Tag::String(s) => crate::command::snbt::parse_str(s).is_ok_and(|w| select::nbt_matches(&w, have)),
            _ => false,
        },
        "potion_contents" => {
            let potion = have.as_compound().and_then(|c| c.str("potion")).map(full_key).or_else(|| have.as_str().map(full_key));
            let Some(p) = potion else { return false };
            match want {
                Tag::String(s) if s.starts_with('#') => crate::game::predicate::tag_members("potion", &full_key(&s[1..])).is_some_and(|m| m.contains(&p)),
                Tag::String(s) => full_key(s) == p,
                Tag::List(_, l) => l.iter().filter_map(|x| x.as_str()).any(|x| full_key(x) == p),
                _ => false,
            }
        }
        "jukebox_playable" => match want.as_compound().and_then(|c| c.get("song")) {
            None => true,
            Some(Tag::String(s)) => have.as_str().map(full_key) == Some(full_key(s)) || have.as_compound().and_then(|c| c.str("song")).map(full_key) == Some(full_key(s)),
            Some(Tag::List(_, l)) => l.iter().filter_map(|x| x.as_str()).any(|x| have.as_str().map(full_key) == Some(full_key(x))),
            _ => false,
        },
        "trim" => {
            let w = want.as_compound().cloned().unwrap_or_default();
            let h = have.as_compound().cloned().unwrap_or_default();
            ["material", "pattern"].iter().all(|k| match w.get(k) {
                None => true,
                Some(Tag::String(s)) => h.str(k).map(full_key) == Some(full_key(s)),
                Some(Tag::List(_, l)) => l.iter().filter_map(|x| x.as_str()).any(|x| h.str(k).map(full_key) == Some(full_key(x))),
                _ => false,
            })
        }
        _ => true,
    }
}

/// `StatePropertiesPredicate` value matchers: exact (the value as written) or a range
/// (bounds compared as the property's values: integers numerically, others by order).
fn state_value_matches(r: &crate::data::blocks::Registry, state: u16, prop: &str, value: &str, m: &StateMatch) -> bool {
    let _ = (r, state, prop);
    match m {
        StateMatch::Exact(x) => x == value,
        StateMatch::Range(lo, hi) => match value.parse::<i64>() {
            Ok(n) => lo.as_ref().is_none_or(|x| x.parse::<i64>().is_ok_and(|l| n >= l)) && hi.as_ref().is_none_or(|x| x.parse::<i64>().is_ok_and(|h| n <= h)),
            Err(_) => lo.as_ref().is_none_or(|x| x.as_str() <= value) && hi.as_ref().is_none_or(|x| value <= x.as_str()),
        },
    }
}

pub(super) fn distance_matches(d: &Distance, o: [f64; 3], p: [f64; 3]) -> bool {
    let (xd, yd, zd) = ((o[0] - p[0]) as f32, (o[1] - p[1]) as f32, (o[2] - p[2]) as f32);
    d.x.matches(xd.abs() as f64)
        && d.y.matches(yd.abs() as f64)
        && d.z.matches(zd.abs() as f64)
        && d.horizontal.matches_sqr((xd * xd + zd * zd) as f64)
        && d.absolute.matches_sqr((xd * xd + yd * yd + zd * zd) as f64)
}

/// `Mth.ceil(float)`.
fn java_ceil(v: f32) -> i32 {
    let i = v as i32;
    if v > i as f32 { i + 1 } else { i }
}

/// `Math.round(float)`.
fn java_round(v: f32) -> i32 {
    if v.is_nan() { 0 } else { (v as f64 + 0.5).floor() as i32 }
}

/// `Math.min`/`Math.max` on floats (NaN wins).
fn java_min(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() { f32::NAN } else { a.min(b) }
}

fn java_max(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() { f32::NAN } else { a.max(b) }
}
