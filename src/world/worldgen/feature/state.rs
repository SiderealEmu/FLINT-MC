//! Block state providers (`BlockStateProvider`).

use super::super::noise::{NoiseStack, NormalNoise};
use super::super::providers::{IntP, Whole};
use super::super::rand::Random;
use super::level::*;
use super::predicate::*;
use super::survive::View;
use crate::data::reloaded::Reloaded;
use crate::data::blocks::registry;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub enum StateP {
    Simple(u16),
    Weighted(Vec<(u16, i32)>, i32),
    RandomBlock(BlockSet, Reloaded<Vec<u16>>),
    Rotated(Arc<StateP>, Option<Dir>),
    RandomizedInt(Arc<StateP>, String, IntP),
    Noise { noise: NoiseStack, scale: f32, states: Vec<u16> },
    Threshold { noise: NoiseStack, scale: f32, threshold: f32, high_chance: f32, default: u16, low: Vec<u16>, high: Vec<u16> },
    Dual { variety: (i32, i32), slow: NoiseStack, slow_scale: f32, noise: NoiseStack, scale: f32, states: Vec<u16> },
    RuleBased(Option<Arc<StateP>>, Vec<(BlockPred, Arc<StateP>)>),
    Copy(Arc<StateP>),
}

fn states(v: &Value) -> R<Vec<u16>> {
    v.as_array().ok_or("state list")?.iter().map(parse_state).collect()
}

/// `InclusiveRange.INT`: a number, a list of two or an object.
fn range(v: &Value) -> R<(i32, i32)> {
    let whole = |v: &Value| v.as_f64().map(|n| n as i32).ok_or_else(|| format!("Not a number: {v}"));
    let (min, max) = match v {
        Value::Number(_) => (whole(v)?, whole(v)?),
        Value::Array(a) if a.len() == 2 => (whole(&a[0])?, whole(&a[1])?),
        Value::Array(a) => return Err(format!("Input is not a list of 2 elements: {} given", a.len())),
        _ => (int(v, "min_inclusive")?, int(v, "max_inclusive")?),
    };
    if min > max { Err("min_inclusive must be less than or equal to max_inclusive".into()) } else { Ok((min, max)) }
}

fn noise_of(v: &Value, k: &str, seed: i64) -> R<NoiseStack> {
    let params = NormalNoise::from_json(field(v, k)?).ok_or("bad noise")?;
    Ok(params.create(&mut Random::legacy(seed)))
}

/// A provider from the data: a reference to a `block_state_provider` file, a block state
/// object, or a typed provider.
pub fn provider(v: &Value) -> R<Arc<StateP>> {
    if let Some(id) = v.as_str() {
        return provider_ref(id);
    }
    if v.get("type").is_none() {
        return Ok(Arc::new(StateP::Simple(parse_state(v)?)));
    }
    let seed = || v.get("seed").and_then(|x| x.whole()).unwrap_or(0);
    Ok(Arc::new(match ty(v) {
        "simple" => StateP::Simple(parse_state(field(v, "state")?)?),
        "weighted" => {
            let mut list = Vec::new();
            for e in field(v, "entries")?.as_array().ok_or("entries")? {
                list.push((parse_state(field(e, "data")?)?, int(e, "weight")?));
            }
            let total = list.iter().map(|(_, w)| w).sum();
            StateP::Weighted(list, total)
        }
        "random_block" => StateP::RandomBlock(BlockSet::parse(field(v, "blocks")?)?, Reloaded::new()),
        "rotated" => StateP::Rotated(provider(field(v, "state")?)?, v.get("direction").and_then(|d| d.as_str()).and_then(Dir::from_name)),
        "randomized_int" => StateP::RandomizedInt(provider(field(v, "source")?)?, str_of(v, "property")?.to_string(), IntP::parse(field(v, "values")?)?),
        "noise" => StateP::Noise { noise: noise_of(v, "noise", seed())?, scale: float(v, "scale")?, states: states(field(v, "states")?)? },
        "noise_threshold" => StateP::Threshold {
            noise: noise_of(v, "noise", seed())?,
            scale: float(v, "scale")?,
            threshold: float(v, "threshold")?,
            high_chance: float(v, "high_chance")?,
            default: parse_state(field(v, "default_state")?)?,
            low: states(field(v, "low_states")?)?,
            high: states(field(v, "high_states")?)?,
        },
        "dual_noise" => {
            let variety = range(field(v, "variety")?)?;
            StateP::Dual {
                variety,
                slow: noise_of(v, "slow_noise", seed())?,
                slow_scale: float(v, "slow_scale")?,
                noise: noise_of(v, "noise", seed())?,
                scale: float(v, "scale")?,
                states: states(field(v, "states")?)?,
            }
        }
        "rule_based" => {
            let fallback = match v.get("fallback") {
                Some(f) => Some(provider(f)?),
                None => None,
            };
            let mut rules = Vec::new();
            for r in field(v, "rules")?.as_array().ok_or("rules")? {
                rules.push((BlockPred::parse(field(r, "if_true")?)?, provider(field(r, "then")?)?));
            }
            StateP::RuleBased(fallback, rules)
        }
        "copy_properties" => StateP::Copy(provider(field(v, "source")?)?),
        t => return Err(format!("Unknown registry key in ResourceKey[minecraft:root / minecraft:worldgen/block_state_provider_type]: minecraft:{t}")),
    }))
}

/// A named provider (`worldgen/block_state_provider/<id>`), parsed once.
pub fn provider_ref(id: &str) -> R<Arc<StateP>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<StateP>>>> = OnceLock::new();
    let id = strip(id).to_string();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(p) = cache.lock().unwrap().get(&id) {
        return Ok(p.clone());
    }
    let j = crate::data::items::datapack_json(&format!("worldgen/block_state_provider/{id}")).ok_or_else(|| format!("unknown block state provider {id}"))?;
    let p = provider(&j)?;
    cache.lock().unwrap().insert(id, p.clone());
    Ok(p)
}

/// `NoiseProvider.getRandomState`.
fn pick_by_noise(states: &[u16], value: f32) -> u16 {
    let placement = ((1.0 + value) / 2.0).clamp(0.0, 0.9999);
    states[(placement * states.len() as f32) as usize]
}

#[inline]
fn noise_at(n: &NoiseStack, p: P, scale: f64) -> f32 {
    n.get(p.x as f64 * scale, p.y as f64 * scale, p.z as f64 * scale)
}

/// `trySetValue`: sets a property if the state has it with that value.
pub fn try_set(s: u16, name: &str, value: &str) -> u16 {
    let r = registry();
    let b = r.block_of(s);
    match b.props.iter().find(|p| p.name == name) {
        Some(p) if p.values.contains(&value) => r.with_prop(s, name, value),
        _ => s,
    }
}

/// `withPropertiesOf`: copies the properties both states have. (Those with the same values: the `facing` of
/// a barrel, which can look up, is another one than that of stairs.)
pub fn with_properties_of(s: u16, from: u16) -> u16 {
    let r = registry();
    let (of, to) = (&r.block_of(from).props, &r.block_of(s).props);
    let same = |k: &str| to.iter().any(|p| p.name == k && of.iter().any(|q| q.name == k && q.values == p.values));
    r.props(from).fold(s, |out, (k, v)| if same(k) { r.with_prop(out, k, v) } else { out })
}

impl StateP {
    pub fn get(&self, l: &impl View, r: &mut Random, p: P) -> u16 {
        match self {
            StateP::RandomBlock(blocks, now) => {
                let blocks = now.get_or_init(|| blocks.ordered());
                if blocks.is_empty() {
                    l.get(p)
                } else {
                    registry().blocks[blocks[r.next_int_bound(blocks.len() as i32) as usize] as usize].default
                }
            }
            StateP::RuleBased(..) => self.get_optional(l, r, p).unwrap_or_else(|| l.get(p)),
            _ => self.get_optional(l, r, p).unwrap(),
        }
    }

    pub fn get_optional(&self, l: &impl View, r: &mut Random, p: P) -> Option<u16> {
        Some(match self {
            StateP::Simple(s) => *s,
            StateP::Weighted(list, total) => {
                let mut sel = r.next_int_bound(*total);
                let mut out = list[0].0;
                for (s, w) in list {
                    sel -= w;
                    if sel < 0 {
                        out = *s;
                        break;
                    }
                }
                out
            }
            StateP::RandomBlock(blocks, now) => {
                let blocks = now.get_or_init(|| blocks.ordered());
                if blocks.is_empty() {
                    return None;
                }
                registry().blocks[blocks[r.next_int_bound(blocks.len() as i32) as usize] as usize].default
            }
            StateP::Rotated(inner, d) => {
                let d = d.unwrap_or_else(|| Dir::random(r));
                let s = inner.get(l, r, p);
                let s = try_set(s, "axis", ["x", "y", "z"][d.axis() as usize]);
                // FACING (six directions) and, for horizontal directions, HORIZONTAL_FACING.
                try_set(s, "facing", d.name())
            }
            StateP::RandomizedInt(src, prop, values) => {
                let s = src.get(l, r, p);
                let reg = registry();
                let b = reg.block_of(s);
                let Some(pr) = b.props.iter().find(|x| x.name == prop) else { return Some(s) };
                for i in values.min_inclusive()..=values.max_inclusive() {
                    if !pr.values.contains(&i.to_string().as_str()) {
                        return Some(s);
                    }
                }
                reg.with_prop(s, prop, &values.sample(r).to_string())
            }
            StateP::Noise { noise, scale, states } => pick_by_noise(states, noise_at(noise, p, *scale as f64)),
            StateP::Threshold { noise, scale, threshold, high_chance, default, low, high } => {
                let v = noise_at(noise, p, *scale as f64) as f64;
                if v < *threshold as f64 {
                    low[r.next_int_bound(low.len() as i32) as usize]
                } else if r.next_float() < *high_chance {
                    high[r.next_int_bound(high.len() as i32) as usize]
                } else {
                    *default
                }
            }
            StateP::Dual { variety, slow, slow_scale, noise, scale, states } => {
                let slow_at = |q: P| slow.get(q.x as f64 * *slow_scale as f64, q.y as f64 * *slow_scale as f64, q.z as f64 * *slow_scale as f64);
                let v = slow_at(p) as f64;
                let n = (super::super::mth::clamped_map(v, -1.0, 1.0, variety.0 as f64, (variety.1 + 1) as f64)) as i32;
                let mut possible = Vec::with_capacity(n.max(0) as usize);
                for i in 0..n {
                    possible.push(pick_by_noise(states, slow_at(p.offset(i * 54545, 0, i * 34234))));
                }
                pick_by_noise(&possible, noise_at(noise, p, *scale as f64))
            }
            StateP::RuleBased(fallback, rules) => {
                for (cond, then) in rules {
                    if cond.test(l, p) {
                        if let Some(s) = then.get_optional(l, r, p) {
                            return Some(s);
                        }
                    }
                }
                return fallback.as_ref().and_then(|f| f.get_optional(l, r, p));
            }
            StateP::Copy(src) => with_properties_of(src.get(l, r, p), l.get(p)),
        })
    }
}
