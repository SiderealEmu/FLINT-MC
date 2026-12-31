//! `/execute`: the modifiers that reshape the source (as, at, positioned, rotated, facing,
//! align, anchored, in, on, summon), the conditions (if/unless), and `store`.

use super::*;
use crate::command::args::ScoreHolder;
use crate::command::selector::in_range;
use crate::nbt::Tag;
use smallvec::smallvec;
use std::borrow::Cow;

/// Where `execute store` puts a result.
#[derive(Clone, Debug)]
pub(in crate::game::sim) enum StoreTarget {
    /// (The objective by its place and its number, `Scoreboard::still_at`.)
    Score { holders: Holders, at: usize, born: u32 },
    Bossbar { id: String, max: bool },
    Nbt { target: super::data::DataTarget, path: Arc<crate::command::args::NbtPath>, ty: &'static str, scale: f64 },
    /// The running command block counts its successes (`BaseCommandBlock.performCommand`).
    CommandBlock,
    /// A plugin wants to know whether it worked (`run_quietly`).
    Asked,
}

#[derive(Clone, Debug)]
pub(in crate::game::sim) struct Store {
    /// `success` (1 or 0) instead of the result.
    pub success: bool,
    pub target: StoreTarget,
}

/// The names of an `execute` stage's nodes, without `execute` itself.
fn exec_path<'a>(a: &Args<'a>) -> &'a [&'static str] {
    &a.path()[1..]
}

impl Sim {
    /// Apply a part of `execute` to a source: zero or more sources come of it.
    pub(super) fn modify(&mut self, st: &Stage, mut src: Source, out: &mut Vec<Source>) -> CResult<()> {
        // Conditions and selectors look at the source's dimension.
        self.enter(src.dim);
        let a = Args { st };
        let p = exec_path(&a);
        match p.first().copied().unwrap_or("") {
            "as" => {
                let ids = self.arg_entities_opt(&a, "targets", &src)?;
                out.extend(ids.into_iter().map(|id| Source { entity: Some(id), ..src.clone() }));
            }
            "at" => {
                // Vanilla `at` also takes the entity's level.
                let ids = self.arg_entities_opt(&a, "targets", &src)?;
                for id in ids {
                    if let Some((pos, rot)) = self.place_anywhere(id) {
                        out.push(Source { pos, rot, dim: self.ent_level(id).unwrap_or(src.dim), ..src.clone() });
                    }
                }
            }
            "positioned" => match p.get(1).copied() {
                Some("as") => {
                    let ids = self.arg_entities_opt(&a, "targets", &src)?;
                    out.extend(ids.into_iter().filter_map(|id| self.place_anywhere(id)).map(|(pos, _)| Source { pos, ..src.clone() }));
                }
                Some("over") => {
                    let Some(Arg::Enum(kind)) = a.get("heightmap") else { return Ok(()) };
                    let kind = crate::world::chunk::HM_NAMES.iter().position(|n| n.eq_ignore_ascii_case(kind)).unwrap_or(0);
                    let (x, z) = (src.pos[0].floor() as i32, src.pos[2].floor() as i32);
                    let chunk = crate::world::ChunkPos::of_block(x, z);
                    // (`/forceload` just before it is enough.)
                    let y = self.chunk_there(chunk).then(|| self.world.with_loaded_chunk(chunk, |c| c.top(kind, x, z))).flatten();
                    let y = y.ok_or_else(|| CmdError::key("argument.pos.unloaded"))?;
                    src.pos[1] = y as f64;
                    out.push(src);
                }
                _ => {
                    src.pos = self.arg_pos(&a, "pos", &src)?;
                    src.eyes = false;
                    out.push(src);
                }
            },
            "rotated" => match p.get(1).copied() {
                Some("as") => {
                    let ids = self.arg_entities_opt(&a, "targets", &src)?;
                    out.extend(ids.into_iter().filter_map(|id| self.place_anywhere(id)).map(|(_, rot)| Source { rot, ..src.clone() }));
                }
                _ => {
                    src.rot = self.arg_rot(&a, "rot", &src).unwrap_or(src.rot);
                    out.push(src);
                }
            },
            "facing" => {
                let from = self.anchor_pos(&src);
                if p.get(1) == Some(&"entity") {
                    let ids = self.arg_entities_opt(&a, "targets", &src)?;
                    let eyes = matches!(a.get("anchor"), Some(Arg::Anchor(true)));
                    out.extend(ids.into_iter().filter_map(|id| self.ent_anywhere(id)).map(|e| {
                        let to = [e.pos[0], e.pos[1] + if eyes { e.eye } else { 0.0 }, e.pos[2]];
                        Source { rot: entity::look_at(from, to), ..src.clone() }
                    }));
                } else {
                    let to = self.arg_pos(&a, "pos", &src)?;
                    src.rot = entity::look_at(from, to);
                    out.push(src);
                }
            }
            "align" => {
                if let Some(Arg::Swizzle(axes)) = a.get("axes") {
                    for (i, bit) in [1u8, 2, 4].iter().enumerate() {
                        if axes & bit != 0 {
                            src.pos[i] = src.pos[i].floor();
                        }
                    }
                }
                out.push(src);
            }
            "anchored" => {
                src.eyes = matches!(a.get("anchor"), Some(Arg::Anchor(true)));
                out.push(src);
            }
            "in" => {
                let name = a.str("dimension").unwrap_or("minecraft:overworld");
                let Some(dim) = crate::world::dim::Dim::from_key(name) else { return Err(CmdError::tr("argument.dimension.invalid", vec![t(name)])) };
                // `withLevel`: eight blocks of the overworld are one of the Nether.
                let scale = src.dim.coordinate_scale() / dim.coordinate_scale();
                if dim != src.dim {
                    (src.pos[0], src.pos[2], src.dim) = (src.pos[0] * scale, src.pos[2] * scale, dim);
                }
                out.push(src);
            }
            "on" => {
                // `createRelationOperations`: the source entity becomes each related entity
                // that is still there (position and rotation stay).
                let Some(me) = src.entity else { return Ok(()) };
                // In the source entity's own level (the relation and its entities are there).
                let ids = self.in_ent_level(me, |s| s.relation(me, p.get(1).copied().unwrap_or("")));
                out.extend(ids.into_iter().map(|id| Source { entity: Some(id), ..src.clone() }));
            }
            // `spawnEntityAndRedirect`: position and rotation stay the source's.
            "summon" => out.extend(self.summon_from(&a, &src)?.map(|id| Source { entity: Some(id), ..src })),
            "if" | "unless" => {
                if self.passes(st, &src)? {
                    out.push(src);
                }
            }
            "store" => {
                let store = self.store_target(&a, &p[1..], &src)?;
                src.told.push(chain::Told::Store(Arc::new(store)));
                out.push(src);
            }
            other => return Err(CmdError::new(Text::plain(format!("execute {other} is not available on Flint yet")))),
        }
        Ok(())
    }

    /// Whether a source goes on after an `if` or `unless`.
    pub(super) fn passes(&mut self, st: &Stage, src: &Source) -> CResult<bool> {
        // Conditions look at the source's dimension.
        self.enter(src.dim);
        if let Some(holds) = self.score_holds(st, src) {
            return Ok(holds);
        }
        let a = Args { st };
        let p = exec_path(&a);
        let is = match p[1] {
            "entity" => self.selects_any(&a, "entities", src)?,
            _ => self.condition(&a, &p[1..], src)?.is_some(),
        };
        Ok(is == (p[0] == "if"))
    }

    /// Where an entity in any level is, and its turn (yaw, pitch).
    fn place_anywhere(&mut self, id: i32) -> Option<([f64; 3], [f32; 2])> {
        if let Some(m) = self.mobs.list.get(&id) {
            return Some((m.pos, [m.yaw, m.pitch]));
        }
        self.ent_anywhere(id).map(|e| (e.pos, e.rot))
    }


    /// Not removed (`!isRemoved()`).
    fn present(&self, id: i32) -> bool {
        self.players.get(&id).is_some() || self.mobs.list.get(&id).is_some_and(|m| !m.removed) || self.entities.contains_key(&id)
    }

    /// Whom an `EntityReference` finds, in whichever level: no player whose body is gone.
    fn referred(&mut self, u: Uuid) -> Option<i32> {
        if self.online_by_uuid(u).is_some() {
            return self.body_by_uuid(u);
        }
        self.ent_by_uuid_anywhere(u).filter(|&id| self.mob_anywhere(id).is_none_or(|m| !m.removed))
    }

    /// An entity's relation for `execute on`: those of them that are still there.
    fn relation(&mut self, me: i32, rel: &str) -> Vec<i32> {
        use crate::game::mob::{Leash, kinds::Kind};
        let mob = self.mobs.list.get(&me);
        let one = |v: Option<i32>| v.into_iter().collect::<Vec<i32>>();
        // Some relations are kept as a UUID, by which players and mobs in other levels are found, too.
        let by_uuid = match rel {
            // `OwnableEntity.getOwner` (tamed animals, horses).
            "owner" => Some(mob.and_then(|m| m.owner)),
            // `Attackable.getLastAttacker` = `getLastHurtByMob` (kept 100 ticks).
            "attacker" => match self.players.get(&me) {
                Some(p) => Some(p.hurt_by.map(|by| by.uuid)),
                None => mob.and_then(|m| m.last_hurt_by_uuid).map(Some),
            },
            // `TraceableEntity.getOwner`: projectiles, area effect clouds, lit TNT.
            "origin" => match mob.map(|m| &m.kind) {
                Some(Kind::Projectile(pr)) => Some(pr.owner),
                Some(Kind::Cloud(c)) => Some(c.owner),
                _ => None,
            },
            _ => None,
        };
        if let Some(u) = by_uuid {
            return one(u.and_then(|u| self.referred(u)));
        }
        let mut ids = match rel {
            "vehicle" => one(self.vehicle_of(me)),
            "passengers" => self.passengers_of(me),
            // `getControllingPassenger`.
            "controller" => one(mob.and_then(|m| m.controller)),
            // `Targeting.getTarget` (mobs).
            "target" => one(mob.and_then(|m| m.target).or_else(|| self.interaction_player(me, false))),
            // `Leashable.getLeashHolder`: a player, a mob or the knot on a fence.
            "leasher" => one(match mob.and_then(|m| m.leash.as_ref()) {
                Some(Leash::Entity(id, _) | Leash::Tied(id, _)) => Some(*id),
                Some(Leash::Uuid(u)) => self.ent_by_uuid(*u),
                _ => None,
            }),
            "attacker" => one(mob.and_then(|m| m.last_hurt_by_mob).or_else(|| self.interaction_player(me, true))),
            "origin" => one(self.tnt_owner(me)),
            _ => Vec::new(),
        };
        ids.retain(|&id| self.present(id));
        ids
    }

    /// The final stage when it is `execute` itself: a condition at the end of the chain.
    pub(super) fn execute_final(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = exec_path(a);
        let want = match p.first().copied() {
            Some("if") => true,
            Some("unless") => false,
            _ => return Err(CmdError::key("command.unknown.command")),
        };
        let n = self.condition(a, &p[1..], src)?;
        let (pass, n) = (n.is_some() == want, n.unwrap_or(0));
        // Counting conditions report the count: `if` when it passes, `unless` when it fails.
        let counts = matches!(p.get(1).copied(), Some("entity") | Some("blocks") | Some("data") | Some("items") | Some("slots"));
        if !pass {
            return Err(if counts && !want {
                CmdError::tr("commands.execute.conditional.fail_count", vec![t(n)])
            } else {
                CmdError::key("commands.execute.conditional.fail")
            });
        }
        if counts && want {
            ok!(self, src, Text::tr("commands.execute.conditional.pass_count", vec![t(n)]), false);
            Ok(n)
        } else {
            ok!(self, src, Text::key("commands.execute.conditional.pass"), false);
            Ok(1)
        }
    }

    /// Evaluate an `if` condition: how many things matched, if it holds.
    pub(super) fn condition(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<Option<i32>> {
        if p.first() == Some(&"blocks") {
            return self.same_blocks(a, p.contains(&"masked"), src);
        }
        let n = self.matching(a, p, src)?;
        Ok((n > 0).then_some(n))
    }

    /// `if blocks`: how many blocks were compared, if all of them are the same there. (With
    /// `masked` that may be none: a region of air is like any other. Only plain air is left out.)
    fn same_blocks(&mut self, a: &Args, masked: bool, src: &Source) -> CResult<Option<i32>> {
        let start = self.arg_loaded_pos(a, "start", src)?;
        let end = self.arg_loaded_pos(a, "end", src)?;
        let dest = self.arg_loaded_pos(a, "destination", src)?;
        let lo = [start[0].min(end[0]), start[1].min(end[1]), start[2].min(end[2])];
        let hi = [start[0].max(end[0]), start[1].max(end[1]), start[2].max(end[2])];
        let vol: i64 = (0..3).map(|i| (hi[i] - lo[i] + 1) as i64).product();
        if vol > 32768 {
            return Err(CmdError::tr("commands.execute.blocks.toobig", vec![t(32768), t(vol)]));
        }
        let void = registry().block("void_air").map_or(ids::AIR, |b| b.default);
        let mut count = 0;
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                for x in lo[0]..=hi[0] {
                    let a1 = self.bs([x, y, z]);
                    if masked && a1 == ids::AIR {
                        continue;
                    }
                    let (dx, dy, dz) = (dest[0] + x - lo[0], dest[1] + y - lo[1], dest[2] + z - lo[2]);
                    let b1 = if self.world.dim.contains_y(dy) { self.bs([dx, dy, dz]) } else { void };
                    if a1 != b1 {
                        return Ok(None);
                    }
                    // (Chests at work and the like hold more than was last written down.)
                    if registry().info(a1).has(flag::BLOCK_ENTITY)
                        && self.block_entity_data([x, y, z]).map(strip_pos) != self.block_entity_data([dx, dy, dz]).map(strip_pos)
                    {
                        return Ok(None);
                    }
                    count += 1;
                }
            }
        }
        Ok(Some(count))
    }

    /// The other conditions: how many things matched.
    fn matching(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<i32> {
        match p.first().copied().unwrap_or("") {
            "block" => {
                let pos = self.arg_loaded_pos(a, "pos", src)?;
                let Some(Arg::BlockPred(pred)) = a.get("block") else { return Ok(0) };
                Ok(self.block_matches(pred, pos) as i32)
            }
            "entity" => Ok(self.arg_entities_opt(a, "entities", src)?.len() as i32),
            "loaded" => {
                let pos = self.arg_block_pos(a, "pos", src)?;
                Ok(self.chunk_running(ChunkPos::of_block(pos[0], pos[2])) as i32)
            }
            "dimension" => Ok((a.str("dimension").and_then(crate::world::dim::Dim::from_key) == Some(src.dim)) as i32),
            "biome" => {
                let pos = self.arg_loaded_pos(a, "pos", src)?;
                let biome = self.biome_name_at(pos);
                Ok(match a.get("biome") {
                    Some(Arg::Id(id)) => crate::command::reader::short_id(id) == biome,
                    Some(Arg::TagId(tag)) => biome_in_tag(tag, &biome, 0),
                    _ => false,
                } as i32)
            }
            "score" => {
                let target = self.score_holder_one(a, "target", src)?;
                let at = self.objective_at(a, "targetObjective")?;
                let first = self.cmd.scores.objectives[at].scores.get(&target).map(|s| s.value);
                if p.get(3) == Some(&"matches") || p.contains(&"matches") {
                    let (Some(tv), Some(Arg::IntRange(r))) = (first, a.get("range")) else { return Ok(0) };
                    return Ok(in_range(r, tv as i64) as i32);
                }
                // (Nobody to compare with is a mistake, also when the first has no score.)
                let source = self.score_holder_one(a, "source", src)?;
                let at = self.objective_at(a, "sourceObjective")?;
                let second = self.cmd.scores.objectives[at].scores.get(&source).map(|s| s.value);
                let (Some(tv), Some(sv)) = (first, second) else { return Ok(0) };
                let op = p.iter().find(|s| matches!(**s, "=" | "<" | "<=" | ">" | ">=")).copied().unwrap_or("=");
                Ok(match op {
                    "<" => tv < sv,
                    "<=" => tv <= sv,
                    ">" => tv > sv,
                    ">=" => tv >= sv,
                    _ => tv == sv,
                } as i32)
            }
            "data" => {
                let target = self.data_target(a, p.get(1).copied().unwrap_or("storage"), "source", src)?;
                let Some(Arg::Path(path)) = a.get("path") else { return Ok(0) };
                self.with_data(&target, Some(path), |root| Ok(super::data::path_get(path, root).len() as i32))
            }
            "items" | "slots" => {
                let (stacks, size) = self.exec_slots(a, p.get(1).copied().unwrap_or("entity"), src)?;
                if p[0] == "slots" {
                    return Ok(size);
                }
                let Some(Arg::ItemPred(pred)) = a.get("item_predicate") else { return Ok(0) };
                Ok(stacks.iter().filter(|s| entity::item_matches(pred, s)).map(|s| s.count as i32).sum())
            }
            "predicate" => {
                let cond = match a.get("predicate") {
                    Some(Arg::Inline(crate::command::args::IdOrInline::Id(id))) => Arc::new(crate::game::predicate::Cond::Ref(id.clone())),
                    Some(Arg::Test(test)) => test.cond().map_err(|e| CmdError::tr("argument.resource_or_id.failed_to_parse", vec![Text::plain(e)]))?,
                    _ => return Ok(0),
                };
                // (Of the area that has the place: what is known about its chunks is there.)
                let at = [src.pos[0], src.pos[2]];
                if self.looks_over() && !(self.goes_between(src.dim, at, at) && self.dim() == src.dim) {
                    self.stay_in(None);
                    self.enter(src.dim);
                }
                let ctx = super::predicate::LootCtx { this: src.entity, origin: Some(src.pos), ..Default::default() };
                Ok(self.test_cond(&cond, &ctx, 0) as i32)
            }
            "stopwatch" => {
                let id = stopwatch::full_id(a.str("id").unwrap_or(""));
                let secs = self.cmd.stopwatches.elapsed_secs(&id)?;
                let Some(Arg::FloatRange((lo, hi))) = a.get("range") else { return Ok(0) };
                Ok((lo.is_none_or(|l| secs >= l) && hi.is_none_or(|h| secs <= h)) as i32)
            }
            _ => Err(CmdError::key("command.unknown.argument")),
        }
    }

    /// What is in an entity's slot (vanilla `SlotAccess` numbering).
    pub(in crate::game::sim) fn entity_slot(&self, id: i32, slot: i32) -> Option<ItemStack> {
        if let Some(p) = self.players.get(&id) {
            return match slot {
                0..=35 => p.inv.slots.get(crate::game::inventory::from_java(if slot < 9 { slot as i16 + 36 } else { slot as i16 })?).cloned(),
                98 => Some(p.inv.held().clone()),
                99 => p.inv.slots.get(crate::game::inventory::OFFHAND).cloned(),
                100..=103 => p.inv.slots.get(crate::game::inventory::from_java((8 - (slot - 100)) as i16)?).cloned(),
                105 | 106 => p.inv.tack.get(slot as usize - 105).cloned(),
                200..=226 => p.ender.get((slot - 200) as usize).cloned(),
                499 => Some(p.inv.cursor.clone()),
                500..=503 => p.inv.slots.get(crate::game::inventory::CRAFT + (slot - 500) as usize).cloned(),
                _ => None,
            };
        }
        if let Some(m) = self.mob(id) {
            use crate::game::mob::slot as ms;
            if let Some(s) = super::mobslots::get(m, slot) {
                return Some(s);
            }
            if !m.t.has(crate::game::mob::MobType::LIVING) {
                // `ItemDisplay.getSlot(0)` and `ItemFrame.getSlot(0)`: what they show.
                if slot == 0 && m.ty == crate::game::mob::types_gen::id::ITEM_DISPLAY {
                    return Some(crate::game::mob::decor::display::item(m).clone());
                }
                if slot == 0 && crate::game::mob::decor::is_frame(m.ty) {
                    return Some(crate::game::mob::decor::item(m).clone());
                }
                return None;
            }
            let e = match slot {
                98 => ms::MAINHAND,
                99 => ms::OFFHAND,
                100 => ms::FEET,
                101 => ms::LEGS,
                102 => ms::CHEST,
                103 => ms::HEAD,
                105 => ms::BODY,
                106 => ms::SADDLE,
                _ => return None,
            };
            return Some(m.equipment[e].clone());
        }
        match &self.light_ent(id)?.body {
            Body::Item { stack, .. } if slot == 0 => Some(stack.clone()),
            _ => None,
        }
    }

    /// Where local coordinates and `facing` start: the eyes when anchored there.
    fn anchor_pos(&self, src: &Source) -> [f64; 3] {
        if src.eyes {
            let h = src.entity.and_then(|id| self.ent_anywhere(id)).map(|e| e.eye).unwrap_or(0.0);
            [src.pos[0], src.pos[1] + h, src.pos[2]]
        } else {
            src.pos
        }
    }

    pub(in crate::game::sim) fn biome_name_at(&self, pos: [i32; 3]) -> String {
        let [x, y, z] = pos;
        let y = y.clamp(self.dim().min_y(), self.dim().max_y() - 1);
        let id = self.world.read_chunk(crate::world::ChunkPos::of_block(x, z), |c| c.biome(x, y, z));
        registry().biomes.get(id as usize).map_or("plains", |b| b.0).to_string()
    }

    /// One score holder (`ScoreHolderArgument.getName`).
    pub(in crate::game::sim) fn score_holder_one(&mut self, a: &Args, name: &str, src: &Source) -> CResult<Holder> {
        if let Some(h) = self.sure_holder(a, name, src) {
            return Ok(h);
        }
        let list = self.score_holders(a, name, src)?;
        // (`*` is for commands that take several.)
        if list.len() > 1 || matches!(a.get(name), Some(Arg::ScoreHolder(ScoreHolder::All))) {
            return Err(CmdError::key("argument.scoreHolder.empty"));
        }
        list.into_iter().next().ok_or_else(|| CmdError::key("argument.scoreHolder.empty"))
    }

    /// The one an argument means by name or as `@s`.
    fn sure_holder(&self, a: &Args, name: &str, src: &Source) -> Option<Holder> {
        let Arg::ScoreHolder(who) = a.get(name)? else { return None };
        self.sure(who, src).map(Cow::into_owned)
    }

    /// The same without a copy where that can be.
    #[inline]
    pub(super) fn sure<'a>(&self, who: &'a ScoreHolder, src: &Source) -> Option<Cow<'a, Holder>> {
        match who {
            // (A player's name in whatever case.)
            ScoreHolder::Name(h @ Holder::Name(n)) => Some(match self.players.named(n) {
                Some(p) if p.snap.name != *n => Cow::Owned(Holder::Name(p.snap.name.clone())),
                _ => Cow::Borrowed(h),
            }),
            ScoreHolder::Selector(s) if s.is_source() => src.entity.and_then(|id| self.holder_here(id)).map(Cow::Owned),
            _ => None,
        }
    }

    /// Score holders (`*` is everyone with a score).
    pub(in crate::game::sim) fn score_holders(&mut self, a: &Args, name: &str, src: &Source) -> CResult<Holders> {
        if let Some(h) = self.sure_holder(a, name, src) {
            return Ok(smallvec![h]);
        }
        match a.get(name) {
            Some(Arg::ScoreHolder(ScoreHolder::All)) if self.cmd.scores.no_holders() => Err(CmdError::key("argument.scoreHolder.empty")),
            Some(Arg::ScoreHolder(ScoreHolder::All)) => Ok(self.cmd.scores.holders_listed().into()),
            // A UUID names its entity while there is one, and stays a plain name after.
            Some(Arg::ScoreHolder(ScoreHolder::Uuid(u, text))) => {
                let ids = self.select(&crate::command::selector::Selector::uuid(*u), src).unwrap_or_default();
                Ok(smallvec![ids.first().map_or_else(|| Holder::of(text), |&id| self.in_ent_level(id, |s| s.score_name(id)))])
            }
            Some(Arg::ScoreHolder(ScoreHolder::Selector(s))) => {
                let ids = self.select(s, src)?;
                if ids.is_empty() {
                    return Err(CmdError::key("argument.entity.notfound.entity"));
                }
                Ok(ids.into_iter().map(|id| self.in_ent_level(id, |s| s.score_name(id))).collect())
            }
            _ => Err(CmdError::key("argument.scoreHolder.empty")),
        }
    }

    fn store_target(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<Store> {
        let success = p.first() == Some(&"success");
        let target = match p.get(1).copied().unwrap_or("") {
            "score" => {
                let holders = self.score_holders(a, "targets", src)?;
                let at = self.objective_at(a, "objective")?;
                StoreTarget::Score { holders, at, born: self.cmd.scores.objectives[at].born }
            }
            "bossbar" => {
                self.bar_arg(a)?;
                StoreTarget::Bossbar { id: a.str("id").unwrap_or("").to_string(), max: p.contains(&"max") }
            }
            kind @ ("block" | "entity" | "storage") => {
                let target = self.data_target(a, kind, "target", src)?;
                let Some(Arg::Path(path)) = a.get("path") else { return Err(CmdError::key("arguments.nbtpath.node.invalid")) };
                let ty = ["int", "float", "short", "long", "double", "byte"].into_iter().find(|k| p.contains(k)).unwrap_or("int");
                StoreTarget::Nbt { target, path: path.clone(), ty, scale: a.double("scale").unwrap_or(1.0) }
            }
            _ => return Err(CmdError::key("command.unknown.argument")),
        };
        Ok(Store { success, target })
    }

    /// A command ended: `execute store` puts its result where it belongs.
    pub(super) fn store_result(&mut self, s: &Store, ok: bool, value: i32) {
        let v = if s.success { ok as i32 } else if ok { value } else { 0 };
        match &s.target {
            StoreTarget::Score { holders, at, born } => match self.cmd.scores.still_at(*at, *born) {
                // (Vanilla throws once it has made the first of them.)
                Some(at) if self.cmd.scores.objectives[at].read_only => {
                    holders.first().into_iter().for_each(|h| self.cmd.scores.score_in(at, h, |_, _| ()));
                    self.break_chain(super::scores::READ_ONLY_SCORE);
                }
                Some(at) => holders.iter().for_each(|h| _ = self.change_score(at, h, |_| v)),
                None => {}
            },
            StoreTarget::Bossbar { id, max } => self.store_bossbar(id, *max, v),
            StoreTarget::CommandBlock => {
                if ok {
                    self.cb_success();
                }
            }
            StoreTarget::Asked => {
                if let Some(worked) = self.cmd.asked.as_mut() {
                    *worked |= ok;
                }
            }
            StoreTarget::Nbt { target, path, ty, scale } => {
                let x = v as f64 * scale;
                let tag = match *ty {
                    // (As Java narrows them: to an int first, then to its last bits.)
                    "byte" => Tag::Byte(x as i32 as i8),
                    "short" => Tag::Short(x as i32 as i16),
                    "long" => Tag::Long(x as i64),
                    "float" => Tag::Float(x as f32),
                    "double" => Tag::Double(x),
                    _ => Tag::Int(x as i32),
                };
                let _ = self.data_set_path(target, path, tag);
            }
        }
    }
}

fn strip_pos(mut c: crate::nbt::Compound) -> crate::nbt::Compound {
    for k in ["x", "y", "z"] {
        c.remove(k);
    }
    c
}

fn biome_in_tag(tag: &str, biome: &str, depth: u8) -> bool {
    let path = crate::command::reader::short_id(tag);
    let Some(j) = crate::data::items::datapack_json(&format!("tags/worldgen/biome/{path}")) else { return false };
    let Some(values) = j.get("values").and_then(|v| v.as_array()) else { return false };
    values.iter().any(|v| {
        let s = v.as_str().or_else(|| v.get("id").and_then(|i| i.as_str())).unwrap_or("");
        match s.strip_prefix('#') {
            Some(inner) => depth < 8 && biome_in_tag(inner, biome, depth + 1),
            None => crate::command::reader::short_id(s) == biome,
        }
    })
}
