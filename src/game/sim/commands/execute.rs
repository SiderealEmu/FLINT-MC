//! `/execute`: the modifiers that reshape the source (as, at, positioned, rotated, facing,
//! align, anchored, in, on, summon), the conditions (if/unless), and `store`.

use super::*;
use crate::command::args::ScoreHolder;
use crate::command::selector::in_range;
use crate::nbt::Tag;

/// Where `execute store` puts a result.
#[derive(Clone, Debug)]
pub(in crate::game::sim) enum StoreTarget {
    Score { holders: Vec<String>, objective: String },
    Bossbar { id: String, max: bool },
    Nbt { target: super::data::DataTarget, path: crate::command::args::NbtPath, ty: &'static str, scale: f64 },
    /// The running command block counts its successes (`BaseCommandBlock.performCommand`).
    CommandBlock,
}

#[derive(Clone, Debug)]
pub(in crate::game::sim) struct Store {
    /// `success` (1 or 0) instead of the result.
    pub success: bool,
    pub target: StoreTarget,
}

/// A stage's node names, with `execute` first whether or not the stage began there.
fn exec_path<'a>(a: &Args<'a>) -> Vec<&'a str> {
    let mut p = a.path();
    if p.first() == Some(&"execute") {
        p.remove(0);
    }
    p
}

/// Whether a stage is one of vanilla's fork nodes (as, at, positioned as, rotated as, facing
/// entity, on, and conditions before the end): from there on, a failing branch is
/// silent, even when only one source is left.
pub(super) fn is_fork(tree: &Tree, st: &Stage) -> bool {
    if st.command(tree) != "execute" {
        return false;
    }
    let p = exec_path(&Args { st, tree });
    match p.first().copied().unwrap_or("") {
        "as" | "at" | "on" | "if" | "unless" => true,
        "positioned" | "rotated" => p.get(1) == Some(&"as"),
        "facing" => p.get(1) == Some(&"entity"),
        _ => false,
    }
}

/// What a stage before the last is to the runner of commands.
pub(super) enum Step {
    /// Nothing of its own: `run`, or another name for a command.
    Pass,
    /// `return run`.
    Return,
    /// `if function`, which runs commands itself.
    Functions,
    /// One that counts as a command run and is held to `max_command_forks`.
    Modifier,
}

pub(super) fn step(tree: &Tree, st: &Stage) -> Step {
    match st.command(tree) {
        "execute" => {}
        "return" => return Step::Return,
        _ => return Step::Pass,
    }
    let p = exec_path(&Args { st, tree });
    match (p.first().copied().unwrap_or("run"), p.get(1).copied()) {
        ("run", _) => Step::Pass,
        ("if" | "unless", Some("function")) => Step::Functions,
        _ => Step::Modifier,
    }
}

impl Sim {
    /// Apply one non-final stage to a source: an alias passes it through; an `execute` part
    /// turns it into zero or more sources.
    pub(super) fn modify(&mut self, tree: &Tree, st: &Stage, src: Source) -> CResult<Vec<Source>> {
        // Conditions and selectors look at the source's dimension.
        self.enter(src.dim);
        match st.command(tree) {
            "execute" => {}
            // `return run ...`: the rest of the chain hands its result to the function.
            "return" => return Ok(vec![Source { returning: true, ..src }]),
            _ => return Ok(vec![src]),
        }
        let a = Args { st, tree };
        let p = exec_path(&a);
        match p.first().copied().unwrap_or("") {
            "run" => Ok(vec![src]),
            "as" => {
                let ids = self.arg_entities_opt(&a, "targets", &src)?;
                Ok(ids.into_iter().map(|id| Source { entity: Some(id), ..src.clone() }).collect())
            }
            "at" => {
                // Vanilla `at` also takes the entity's level.
                let ids = self.arg_entities_opt(&a, "targets", &src)?;
                Ok(ids
                    .into_iter()
                    .filter_map(|id| {
                        let e = self.ent_anywhere(id)?;
                        Some(Source { pos: e.pos, rot: e.rot, dim: self.ent_level(id).unwrap_or(src.dim), ..src.clone() })
                    })
                    .collect())
            }
            "positioned" => match p.get(1).copied() {
                Some("as") => {
                    let ids = self.arg_entities_opt(&a, "targets", &src)?;
                    Ok(ids.into_iter().filter_map(|id| self.ent_anywhere(id)).map(|e| Source { pos: e.pos, ..src.clone() }).collect())
                }
                Some("over") => {
                    let Some(Arg::Enum(kind)) = a.get("heightmap") else { return Ok(Vec::new()) };
                    let kind = crate::world::chunk::HM_NAMES.iter().position(|n| n.eq_ignore_ascii_case(kind)).unwrap_or(0);
                    let (x, z) = (src.pos[0].floor() as i32, src.pos[2].floor() as i32);
                    let y = self.world.with_loaded_chunk(crate::world::ChunkPos::of_block(x, z), |c| c.top(kind, x, z)).ok_or_else(|| CmdError::key("argument.pos.unloaded"))?;
                    Ok(vec![Source { pos: [src.pos[0], y as f64, src.pos[2]], ..src }])
                }
                _ => {
                    let pos = self.arg_pos(&a, "pos", &src)?;
                    Ok(vec![Source { pos, eyes: false, ..src }])
                }
            },
            "rotated" => match p.get(1).copied() {
                Some("as") => {
                    let ids = self.arg_entities_opt(&a, "targets", &src)?;
                    Ok(ids.into_iter().filter_map(|id| self.ent_anywhere(id)).map(|e| Source { rot: e.rot, ..src.clone() }).collect())
                }
                _ => {
                    let rot = self.arg_rot(&a, "rot", &src).unwrap_or(src.rot);
                    Ok(vec![Source { rot, ..src }])
                }
            },
            "facing" => {
                let from = self.anchor_pos(&src);
                if p.get(1) == Some(&"entity") {
                    let ids = self.arg_entities_opt(&a, "targets", &src)?;
                    let eyes = matches!(a.get("anchor"), Some(Arg::Anchor(true)));
                    Ok(ids
                        .into_iter()
                        .filter_map(|id| self.ent_anywhere(id))
                        .map(|e| {
                            let to = [e.pos[0], e.pos[1] + if eyes { e.eye } else { 0.0 }, e.pos[2]];
                            Source { rot: entity::look_at(from, to), ..src.clone() }
                        })
                        .collect())
                } else {
                    let to = self.arg_pos(&a, "pos", &src)?;
                    Ok(vec![Source { rot: entity::look_at(from, to), ..src }])
                }
            }
            "align" => {
                let Some(Arg::Swizzle(axes)) = a.get("axes") else { return Ok(vec![src]) };
                let mut pos = src.pos;
                for (i, bit) in [1u8, 2, 4].iter().enumerate() {
                    if axes & bit != 0 {
                        pos[i] = pos[i].floor();
                    }
                }
                Ok(vec![Source { pos, ..src }])
            }
            "anchored" => {
                let eyes = matches!(a.get("anchor"), Some(Arg::Anchor(true)));
                Ok(vec![Source { eyes, ..src }])
            }
            "in" => {
                let name = a.str("dimension").unwrap_or("minecraft:overworld");
                let Some(dim) = crate::world::dim::Dim::from_key(name) else { return Err(CmdError::tr("argument.dimension.invalid", vec![t(name)])) };
                // `withLevel`: eight blocks of the overworld are one of the Nether.
                let scale = src.dim.coordinate_scale() / dim.coordinate_scale();
                let pos = if dim == src.dim { src.pos } else { [src.pos[0] * scale, src.pos[1], src.pos[2] * scale] };
                Ok(vec![Source { dim, pos, ..src }])
            }
            "on" => {
                // `createRelationOperations`: the source entity becomes each related entity
                // that is still there (position and rotation stay).
                let Some(me) = src.entity else { return Ok(Vec::new()) };
                // In the source entity's own level (the relation and its entities are there).
                let ids = self.in_ent_level(me, |s| {
                    let ids = s.relation(me, p.get(1).copied().unwrap_or(""));
                    ids.into_iter().filter(|&id| s.present(id)).collect::<Vec<i32>>()
                });
                Ok(ids.into_iter().map(|id| Source { entity: Some(id), ..src.clone() }).collect())
            }
            // `spawnEntityAndRedirect`: position and rotation stay the source's.
            "summon" => Ok(self.summon_from(&a, &src)?.map(|id| Source { entity: Some(id), ..src }).into_iter().collect()),
            "if" | "unless" => {
                let want = p[0] == "if";
                let n = self.condition(&a, &p[1..], &src)?;
                Ok(if (n > 0) == want { vec![src] } else { Vec::new() })
            }
            "store" => {
                let store = self.store_target(&a, &p[1..], &src)?;
                let mut s = src;
                s.stores.push(store);
                Ok(vec![s])
            }
            other => Err(CmdError::new(Text::plain(format!("execute {other} is not available on Flint yet")))),
        }
    }

    /// Not removed (`!isRemoved()`).
    fn present(&self, id: i32) -> bool {
        self.players.get(&id).is_some() || self.mobs.list.get(&id).is_some_and(|m| !m.removed) || self.entities.contains_key(&id)
    }

    /// An entity's relation for `execute on`.
    fn relation(&self, me: i32, rel: &str) -> Vec<i32> {
        use crate::game::mob::{Leash, kinds::Kind};
        let mob = self.mobs.list.get(&me);
        let one = |v: Option<i32>| v.into_iter().collect::<Vec<i32>>();
        match rel {
            "vehicle" => one(self.vehicle_of(me)),
            "passengers" => self.passengers_of(me),
            // `getControllingPassenger`.
            "controller" => one(mob.and_then(|m| m.controller)),
            // `Targeting.getTarget` (mobs).
            "target" => one(mob.and_then(|m| m.target).or_else(|| self.interaction_player(me, false))),
            // `OwnableEntity.getOwner` (tamed animals, horses).
            "owner" => one(mob.and_then(|m| m.owner).and_then(|u| self.ent_by_uuid(u))),
            // `Leashable.getLeashHolder`: a player, a mob or the knot on a fence.
            "leasher" => one(match mob.and_then(|m| m.leash.as_ref()) {
                Some(Leash::Entity(id, _) | Leash::Tied(id, _)) => Some(*id),
                Some(Leash::Uuid(u)) => self.ent_by_uuid(*u),
                _ => None,
            }),
            // `Attackable.getLastAttacker` = `getLastHurtByMob` (kept 100 ticks).
            "attacker" => {
                if let Some(p) = self.players.get(&me) {
                    let now = self.world.game_time();
                    one(p.hurt_by.filter(|&(_, t)| now.saturating_sub(t) <= 100).map(|(id, _)| id))
                } else {
                    one(mob.and_then(|m| m.last_hurt_by_mob).or_else(|| self.interaction_player(me, true)))
                }
            }
            // `TraceableEntity.getOwner`: projectiles, area effect clouds, lit TNT.
            "origin" => one(match mob.map(|m| &m.kind) {
                Some(Kind::Projectile(pr)) => pr.owner.and_then(|u| self.ent_by_uuid(u)),
                Some(Kind::Cloud(c)) => c.owner.and_then(|u| self.ent_by_uuid(u)),
                _ => self.tnt_owner(me),
            }),
            _ => Vec::new(),
        }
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
        let pass = (n > 0) == want;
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
            self.ok(src, Text::tr("commands.execute.conditional.pass_count", vec![t(n)]), false);
            Ok(n)
        } else {
            self.ok(src, Text::key("commands.execute.conditional.pass"), false);
            Ok(1)
        }
    }

    /// Evaluate an `if` condition: how many things matched (0 = false).
    fn condition(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<i32> {
        match p.first().copied().unwrap_or("") {
            "block" => {
                let pos = self.arg_loaded_pos(a, "pos", src)?;
                let Some(Arg::BlockPred(pred)) = a.get("block") else { return Ok(0) };
                Ok(self.block_matches(pred, pos) as i32)
            }
            "blocks" => {
                let start = self.arg_loaded_pos(a, "start", src)?;
                let end = self.arg_loaded_pos(a, "end", src)?;
                let dest = self.arg_loaded_pos(a, "destination", src)?;
                let masked = p.contains(&"masked");
                let lo = [start[0].min(end[0]), start[1].min(end[1]), start[2].min(end[2])];
                let hi = [start[0].max(end[0]), start[1].max(end[1]), start[2].max(end[2])];
                let vol: i64 = (0..3).map(|i| (hi[i] - lo[i] + 1) as i64).product();
                if vol > 32768 {
                    return Err(CmdError::tr("commands.execute.blocks.toobig", vec![t(32768), t(vol)]));
                }
                let mut count = 0;
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        for x in lo[0]..=hi[0] {
                            let a1 = self.world.get_block(x, y, z);
                            if masked && registry().info(a1).has(flag::AIR) {
                                continue;
                            }
                            let (dx, dy, dz) = (dest[0] + x - lo[0], dest[1] + y - lo[1], dest[2] + z - lo[2]);
                            let b1 = self.world.get_block(dx, dy, dz);
                            if a1 != b1 || self.world.block_entity(x, y, z).map(strip_pos) != self.world.block_entity(dx, dy, dz).map(strip_pos) {
                                return Ok(0);
                            }
                            count += 1;
                        }
                    }
                }
                Ok(count)
            }
            "entity" => Ok(self.arg_entities_opt(a, "entities", src)?.len() as i32),
            "function" => self.function_condition(a, src),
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
                let tobj = a.str("targetObjective").unwrap_or("").to_string();
                self.objective_exists(&tobj)?;
                let Some(tv) = self.score_of(&target, &tobj) else { return Ok(0) };
                if p.get(3) == Some(&"matches") || p.contains(&"matches") {
                    let Some(Arg::IntRange(r)) = a.get("range") else { return Ok(0) };
                    return Ok(in_range(r, tv as i64) as i32);
                }
                let source = self.score_holder_one(a, "source", src)?;
                let sobj = a.str("sourceObjective").unwrap_or("").to_string();
                self.objective_exists(&sobj)?;
                let Some(sv) = self.score_of(&source, &sobj) else { return Ok(0) };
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
                let root = self.data_get_root(&target)?;
                Ok(super::data::path_get(path, &Tag::Compound(root)).len() as i32)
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
                    Some(Arg::Inline(crate::command::args::IdOrInline::Id(id))) => crate::game::predicate::Cond::Ref(id.clone()),
                    Some(Arg::Inline(crate::command::args::IdOrInline::Inline(t))) => match crate::game::predicate::direct_condition(&crate::game::predicate::plain(t)) {
                        Ok(c) => c,
                        Err(e) => return Err(CmdError::tr("argument.resource_or_id.failed_to_parse", vec![Text::plain(e)])),
                    },
                    _ => return Ok(0),
                };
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
        match &self.entities.get(&id)?.body {
            Body::Item { stack, .. } if slot == 0 => Some(stack.clone()),
            _ => None,
        }
    }

    /// Where local coordinates and `facing` start: the eyes when anchored there.
    fn anchor_pos(&self, src: &Source) -> [f64; 3] {
        if src.eyes {
            let h = src.entity.and_then(|id| self.ent(id)).map(|e| e.eye).unwrap_or(0.0);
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
    pub(in crate::game::sim) fn score_holder_one(&mut self, a: &Args, name: &str, src: &Source) -> CResult<String> {
        let list = self.score_holders(a, name, src)?;
        // (`*` is for commands that take several.)
        if list.len() > 1 || matches!(a.get(name), Some(Arg::ScoreHolder(ScoreHolder::All))) {
            return Err(CmdError::key("argument.scoreHolder.empty"));
        }
        list.into_iter().next().ok_or_else(|| CmdError::key("argument.scoreHolder.empty"))
    }

    /// Score holders (`*` is everyone with a score).
    pub(in crate::game::sim) fn score_holders(&mut self, a: &Args, name: &str, src: &Source) -> CResult<Vec<String>> {
        match a.get(name) {
            Some(Arg::ScoreHolder(ScoreHolder::All)) if self.cmd.scores.scores.is_empty() => Err(CmdError::key("argument.scoreHolder.empty")),
            Some(Arg::ScoreHolder(ScoreHolder::All)) => Ok(self.cmd.scores.holders_listed()),
            // (A player's name in whatever case.)
            Some(Arg::ScoreHolder(ScoreHolder::Name(n))) => {
                let player = self.player_by_name(n).filter(|_| !n.starts_with('#'));
                Ok(vec![player.and_then(|id| self.players.get(&id)).map_or_else(|| n.clone(), |p| p.snap.name.to_string())])
            }
            // A UUID names its entity while there is one, and stays a plain name after.
            Some(Arg::ScoreHolder(ScoreHolder::Uuid(u, text))) => {
                let ids = self.select(&crate::command::selector::Selector::uuid(*u), src).unwrap_or_default();
                Ok(vec![ids.first().map_or_else(|| text.clone(), |&id| self.in_ent_level(id, |s| s.score_name(id)))])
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

    pub(in crate::game::sim) fn objective_exists(&self, name: &str) -> CResult<()> {
        if self.cmd.scores.objective(name).is_none() {
            return Err(CmdError::tr("arguments.objective.notFound", vec![t(name)]));
        }
        Ok(())
    }

    fn store_target(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<Store> {
        let success = p.first() == Some(&"success");
        let target = match p.get(1).copied().unwrap_or("") {
            "score" => {
                let holders = self.score_holders(a, "targets", src)?;
                let objective = a.str("objective").unwrap_or("").to_string();
                self.objective_exists(&objective)?;
                StoreTarget::Score { holders, objective }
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

    /// After a command ran for a source: hand its result to every `execute store`.
    pub(super) fn apply_stores(&mut self, src: &Source, ok: bool, value: i32) {
        for s in &src.stores {
            let v = if s.success { ok as i32 } else if ok { value } else { 0 };
            match &s.target {
                StoreTarget::Score { holders, objective } => {
                    for h in holders {
                        self.set_score(h, objective, v);
                    }
                }
                StoreTarget::Bossbar { id, max } => self.store_bossbar(id, *max, v),
                StoreTarget::CommandBlock => {
                    if ok {
                        self.cb_success();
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
