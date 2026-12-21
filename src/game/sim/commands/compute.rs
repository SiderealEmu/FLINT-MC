//! `/compute` (vanilla `ComputeCommand`, 26.x): evaluate a number provider in a loot
//! context made from the command source, a block or an entity.

use super::predicate::LootCtx;
use super::*;
use crate::command::args::IdOrInline;
use crate::game::predicate::{self as pred, FloatP, IntP};

impl Sim {
    pub(super) fn cmd_compute(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        let float = p.contains(&"float");
        let named = match a.get("provider") {
            Some(Arg::Inline(IdOrInline::Id(id))) => Some(if id.contains(':') { id.clone() } else { format!("minecraft:{id}") }),
            _ => None,
        };
        let tag = match a.get("provider") {
            Some(Arg::Inline(IdOrInline::Inline(t))) => Some(t.clone()),
            _ => None,
        };
        // Vanilla validates the provider before making the context for floats, after it
        // for integers.
        if float {
            let provider = self.float_provider_arg(named.as_deref(), tag.as_ref())?;
            let ctx = self.compute_ctx(a, &p, src)?;
            let scale = match a.get("scale") {
                Some(Arg::Float(s)) => *s,
                _ => 1.0,
            };
            let original = self.eval_float(&provider, &ctx, 0).map_err(|e| invalid(named.as_deref(), &e))?;
            if !original.is_finite() {
                return Err(invalid(named.as_deref(), &crate::command::snbt::java_float(original as f64, true)));
            }
            let result = mth_floor(original * scale);
            let shown = crate::command::reader::jf(original);
            let msg = if result as f32 == original { exact(named.as_deref(), result) } else { rounded(named.as_deref(), result, shown) };
            self.ok(src, msg, false);
            Ok(result)
        } else {
            let ctx = self.compute_ctx(a, &p, src)?;
            let provider = self.int_provider_arg(named.as_deref(), tag.as_ref())?;
            let result = self.eval_int(&provider, &ctx, 0).map_err(|e| invalid(named.as_deref(), &e))?;
            self.ok(src, exact(named.as_deref(), result), false);
            Ok(result)
        }
    }

    fn compute_ctx(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<LootCtx> {
        let mut ctx = LootCtx { this: src.entity, origin: Some(src.pos), ..Default::default() };
        if p.contains(&"block") {
            let pos = self.arg_loaded_pos(a, "computePos", src)?;
            ctx.block = Some((self.world.get_block(pos[0], pos[1], pos[2]), pos));
        } else if p.contains(&"entity") {
            ctx.target = Some(self.arg_entity(a, "computeTarget", src)?);
        }
        Ok(ctx)
    }

    fn float_provider_arg(&self, named: Option<&str>, tag: Option<&crate::nbt::Tag>) -> CResult<FloatP> {
        let provider = match (named, tag) {
            (Some(id), _) => pred::registry_entry("context_float_provider", id).map(|t| pred::float_provider(&t)),
            (_, Some(t)) => Some(pred::direct_float(t)),
            _ => None,
        };
        match provider {
            Some(Ok(f)) if !f.needs_enchantment_level() => Ok(f),
            _ => Err(CmdError::key("argument.resource.validation_failed")),
        }
    }

    fn int_provider_arg(&self, named: Option<&str>, tag: Option<&crate::nbt::Tag>) -> CResult<IntP> {
        let provider = match (named, tag) {
            (Some(id), _) => pred::registry_entry("context_int_provider", id).map(|t| pred::int_provider(&t)),
            (_, Some(t)) => Some(pred::direct_int(t)),
            _ => None,
        };
        match provider {
            Some(Ok(f)) if !f.needs_enchantment_level() => Ok(f),
            _ => Err(CmdError::key("argument.resource.validation_failed")),
        }
    }
}

/// `Mth.floor(float)`.
fn mth_floor(v: f32) -> i32 {
    let i = v as i32;
    if v < i as f32 { i - 1 } else { i }
}

fn exact(named: Option<&str>, v: i32) -> Text {
    match named {
        Some(id) => Text::tr("commands.compute.result.named.exact", vec![Text::plain(id), Text::plain(v.to_string())]),
        None => Text::tr("commands.compute.result.unnamed.exact", vec![Text::plain(v.to_string())]),
    }
}

fn rounded(named: Option<&str>, v: i32, original: Text) -> Text {
    match named {
        Some(id) => Text::tr("commands.compute.result.named.rounded", vec![Text::plain(id), original, Text::plain(v.to_string())]),
        None => Text::tr("commands.compute.result.unnamed.rounded", vec![original, Text::plain(v.to_string())]),
    }
}

fn invalid(named: Option<&str>, why: &str) -> CmdError {
    match named {
        Some(id) => CmdError::tr("commands.compute.result.named.invalid", vec![Text::plain(id), Text::plain(why)]),
        None => CmdError::tr("commands.compute.result.unnamed.invalid", vec![Text::plain(why)]),
    }
}
