//! Commands on living things: /damage, /enchant, /rotate, /spreadplayers and /spawnpoint
//! (the player's respawn config, saved like vanilla as `respawn` in the player data).

use super::entity::{Tracker, look_at};
use super::*;
use crate::game::enchant;
use crate::nbt::{Compound, Tag};

/// Vanilla `Level.isInSpawnableBounds`.
fn spawnable(p: [i32; 3]) -> bool {
    p[0].abs() < 30_000_000 && p[2].abs() < 30_000_000 && (-20_000_000..20_000_000).contains(&p[1])
}

impl Sim {
    pub(super) fn cmd_damage(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let target = self.arg_entity(a, "target", src)?;
        let amount = a.float("amount").unwrap_or(0.0);
        let kind = match a.str("damageType") {
            None => DamageKind::Generic,
            Some(id) => {
                let short = id.strip_prefix("minecraft:").unwrap_or(id);
                DamageKind::ALL
                    .iter()
                    .copied()
                    .find(|k| k.name() == short)
                    .ok_or_else(|| CmdError::tr("argument.resource.not_found", vec![t(id), t("minecraft:damage_type")]))?
            }
        };
        let attacker = if a.has("entity") { Some(self.arg_entity(a, "entity", src)?) } else { None };
        if a.has("cause") {
            self.arg_entity(a, "cause", src)?;
        }
        let name = self.display_name(target);
        let hurt = if self.is_player(target) {
            self.hurt(target, amount, kind, attacker, 0.0)
        } else if self.mob(target).is_some() {
            self.hurt_mob(target, amount, kind, attacker)
        } else if self.entities.contains_key(&target) {
            // Items and experience orbs have 5 health and break when it runs out.
            if amount >= 5.0 {
                self.entities.remove(&target);
                self.cmd.entity_tags.remove(&target);
                self.broadcast(Event::EntitiesRemoved(vec![target]));
            }
            true
        } else {
            false
        };
        if !hurt {
            return Err(CmdError::key("commands.damage.invulnerable"));
        }
        self.ok(src, Text::tr("commands.damage.success", vec![jf(amount), name]), true);
        Ok(1)
    }

    pub(super) fn cmd_enchant(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = self.arg_entities(a, "targets", src)?;
        let id = a.str("enchantment").unwrap_or("");
        let short = id.strip_prefix("minecraft:").unwrap_or(id);
        let e = enchant::by_key(short).ok_or_else(|| CmdError::tr("argument.resource.not_found", vec![t(id), t("minecraft:enchantment")]))?;
        let level = a.int("level").unwrap_or(1);
        if level > e.max_level as i32 {
            return Err(CmdError::tr("commands.enchant.failed.level", vec![t(level), t(e.max_level)]));
        }
        let single = targets.len() == 1;
        let mut tr = Tracker::new();
        for &id in &targets {
            if !self.is_player(id) {
                if single {
                    return Err(CmdError::tr("commands.enchant.failed.entity", vec![t(self.display_name(id).to_plain())]));
                }
                continue;
            }
            let p = self.players.get_mut(&id).expect("player");
            let item = p.inv.held().clone();
            if item.is_empty() {
                if single {
                    let name = self.display_name(id).to_plain();
                    return Err(CmdError::tr("commands.enchant.failed.itemless", vec![t(name)]));
                }
                continue;
            }
            if e.supports(item.id) && enchant::for_crafting(&item).iter().all(|&(o, _)| enchant::compatible(o, e.id)) {
                let mut stack = item;
                let comp = enchant::component_of(&stack);
                let mut list = enchant::read(&stack, comp);
                enchant::upgrade(&mut list, e.id, level);
                enchant::write(&mut stack, comp, &list);
                let slot = p.inv.selected;
                p.inv.set(slot, stack);
                p.refresh_attrs();
                tr.track(id, 1);
            } else if single {
                return Err(CmdError::tr("commands.enchant.failed.incompatible", vec![t(select::item_name(&item).to_plain())]));
            }
        }
        let full = enchant_name(e, level);
        let f2 = full.clone();
        self.respond(
            src,
            &tr,
            false,
            true,
            Some(CmdError::key("commands.enchant.failed")),
            move |n, _| Text::tr("commands.enchant.success.single", vec![full.clone(), n]),
            move |c, _| Text::tr("commands.enchant.success.multiple", vec![f2.clone(), t(c)]),
        )
    }

    pub(super) fn cmd_rotate(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let id = self.arg_entity(a, "target", src)?;
        let e = self.ent(id).ok_or_else(|| CmdError::key("argument.entity.notfound.entity"))?;
        let rot = if a.has("rotation") {
            // Relative rotations count from the source's rotation, like vanilla.
            self.arg_rot(a, "rotation", src).unwrap_or(e.rot)
        } else {
            let target = if a.has("facingEntity") {
                let f = self.arg_entity(a, "facingEntity", src)?;
                let fe = self.ent(f).ok_or_else(|| CmdError::key("argument.entity.notfound.entity"))?;
                let eyes = matches!(a.get("facingAnchor"), Some(Arg::Anchor(true)));
                [fe.pos[0], fe.pos[1] + if eyes { fe.eye } else { 0.0 }, fe.pos[2]]
            } else {
                self.arg_pos(a, "facingLocation", src)?
            };
            look_at([e.pos[0], e.pos[1] + e.eye, e.pos[2]], target)
        };
        self.teleport_ent(id, e.pos, Some([wrap_degrees(rot[0]), rot[1]]));
        let name = self.display_name(id);
        self.ok(src, Text::tr("commands.rotate.success", vec![name]), true);
        Ok(1)
    }

    /// Vanilla `SpreadPlayersCommand`.
    pub(super) fn cmd_spreadplayers(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let center = self.arg_vec2(a, "center", src)?;
        let spread = a.float("spreadDistance").unwrap_or(0.0) as f64;
        let range = a.float("maxRange").unwrap_or(1.0) as f64;
        let max_height = a.int("maxHeight").unwrap_or(MIN_Y + crate::world::HEIGHT);
        let teams = a.bool("respectTeams").unwrap_or(false);
        let targets = self.arg_entities(a, "targets", src)?;
        if max_height < MIN_Y {
            return Err(CmdError::tr("commands.spreadplayers.failed.invalid.height", vec![t(max_height), t(MIN_Y)]));
        }
        let (min_x, min_z, max_x, max_z) = (center[0] - range, center[1] - range, center[0] + range, center[1] + range);
        // Players on the same team share a spot; everything else counts as one "no team".
        let team_keys: Vec<Option<String>> = targets.iter().map(|&id| if self.is_player(id) { self.team_of(id) } else { None }).collect();
        let count = if teams {
            let mut seen: Vec<&Option<String>> = Vec::new();
            for k in &team_keys {
                if !seen.contains(&k) {
                    seen.push(k);
                }
            }
            seen.len()
        } else {
            targets.len()
        };
        let rnd = |lo: f64, hi: f64| if lo >= hi { lo } else { lo + fastrand::f64() * (hi - lo) };
        let mut pos: Vec<[f64; 2]> = (0..count).map(|_| [rnd(min_x, max_x), rnd(min_z, max_z)]).collect();
        let dist = |a: [f64; 2], b: [f64; 2]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();

        let mut collisions = true;
        let mut min_dist = f32::MAX as f64;
        let mut iteration = 0;
        while iteration < 10_000 && collisions {
            collisions = false;
            min_dist = f32::MAX as f64;
            for i in 0..pos.len() {
                let mut n = 0;
                let mut avg = [0.0f64; 2];
                for j in 0..pos.len() {
                    if i != j {
                        let d = dist(pos[i], pos[j]);
                        min_dist = min_dist.min(d);
                        if d < spread {
                            n += 1;
                            avg[0] += pos[j][0] - pos[i][0];
                            avg[1] += pos[j][1] - pos[i][1];
                        }
                    }
                }
                if n > 0 {
                    avg[0] /= n as f64;
                    avg[1] /= n as f64;
                    let len = (avg[0] * avg[0] + avg[1] * avg[1]).sqrt();
                    if len > 0.0 {
                        pos[i][0] -= avg[0] / len;
                        pos[i][1] -= avg[1] / len;
                    } else {
                        pos[i] = [rnd(min_x, max_x), rnd(min_z, max_z)];
                    }
                    collisions = true;
                }
                let p = &mut pos[i];
                let mut changed = false;
                if p[0] < min_x {
                    p[0] = min_x;
                    changed = true;
                } else if p[0] > max_x {
                    p[0] = max_x;
                    changed = true;
                }
                if p[1] < min_z {
                    p[1] = min_z;
                    changed = true;
                } else if p[1] > max_z {
                    p[1] = max_z;
                    changed = true;
                }
                collisions |= changed;
            }
            if !collisions {
                for p in pos.iter_mut() {
                    if !self.spread_safe(*p, max_height) {
                        *p = [rnd(min_x, max_x), rnd(min_z, max_z)];
                        collisions = true;
                    }
                }
            }
            iteration += 1;
        }
        if min_dist == f32::MAX as f64 {
            min_dist = 0.0;
        }
        let kind = if teams { "teams" } else { "entities" };
        if iteration >= 10_000 {
            return Err(CmdError::tr(&format!("commands.spreadplayers.failed.{kind}"), vec![t(pos.len()), jf(center[0] as f32), jf(center[1] as f32), t(format!("{min_dist:.2}"))]));
        }

        let mut avg = 0.0;
        let mut next = 0;
        let mut team_spot: Vec<(Option<String>, usize)> = Vec::new();
        for (k, &id) in targets.iter().enumerate() {
            let i = if teams {
                match team_spot.iter().find(|(t, _)| *t == team_keys[k]) {
                    Some(&(_, i)) => i,
                    None => {
                        team_spot.push((team_keys[k].clone(), next));
                        next += 1;
                        next - 1
                    }
                }
            } else {
                next += 1;
                next - 1
            };
            let p = pos[i];
            let y = self.spread_y(p, max_height);
            self.teleport_ent(id, [p[0].floor() + 0.5, y as f64, p[1].floor() + 0.5], None);
            let closest = pos.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, &q)| dist(p, q)).fold(f64::MAX, f64::min);
            avg += closest;
        }
        let avg = if targets.len() < 2 { 0.0 } else { avg / targets.len() as f64 };
        self.ok(src, Text::tr(&format!("commands.spreadplayers.success.{kind}"), vec![t(pos.len()), jf(center[0] as f32), jf(center[1] as f32), t(format!("{avg:.2}"))]), true);
        Ok(pos.len() as i32)
    }

    /// Vanilla `Position.getSpawnY`: the top of the highest block with two air blocks above.
    fn spread_y(&self, p: [f64; 2], max_height: i32) -> i32 {
        let (x, z) = (p[0].floor() as i32, p[1].floor() as i32);
        let air = |y: i32| crate::data::behavior::air(self.world.get_block(x, y, z));
        let mut y = max_height + 1;
        let mut air2 = air(y);
        y -= 1;
        let mut air1 = air(y);
        while y > MIN_Y {
            y -= 1;
            let cur = air(y);
            if !cur && air1 && air2 {
                return y + 1;
            }
            air2 = air1;
            air1 = cur;
        }
        max_height + 1
    }

    /// Vanilla `Position.isSafe`.
    fn spread_safe(&self, p: [f64; 2], max_height: i32) -> bool {
        let y = self.spread_y(p, max_height) - 1;
        let state = self.world.get_block(p[0].floor() as i32, y, p[1].floor() as i32);
        let block = registry().block_index(state);
        let ok = match tags().block("entities_can_teleport_to") {
            Some(tag) => tag.contains(block),
            None => !tags().block("fire").is_some_and(|t| t.contains(block)),
        };
        y < max_height && !crate::data::behavior::liquid(state) && ok
    }

    pub(super) fn cmd_spawnpoint(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = if a.has("targets") { self.arg_players(a, "targets", src)? } else { vec![self.source_player(src)?] };
        let pos = if a.has("pos") {
            let p = self.arg_pos(a, "pos", src)?;
            let b = [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
            if !spawnable(b) {
                return Err(CmdError::key("argument.pos.outofbounds"));
            }
            b
        } else {
            [src.pos[0].floor() as i32, src.pos[1].floor() as i32, src.pos[2].floor() as i32]
        };
        let rot = if a.has("rotation") { self.arg_rot(a, "rotation", src).unwrap_or([0.0; 2]) } else { [0.0; 2] };
        let (yaw, pitch) = (wrap_degrees(rot[0]), rot[1].clamp(-90.0, 90.0));
        let mut cfg = Compound::new();
        cfg.insert("dimension", Tag::String(src.dim.key().into()));
        cfg.insert("pos", Tag::IntArray(pos.to_vec()));
        cfg.insert("yaw", Tag::Float(yaw));
        cfg.insert("pitch", Tag::Float(pitch));
        cfg.insert("forced", Tag::Byte(1));
        let mut tr = Tracker::new();
        for &id in &targets {
            if let Some(p) = self.players.get_mut(&id) {
                p.extra.insert("respawn", Tag::Compound(cfg.clone()));
                tr.track(id, 1);
            }
        }
        // Vanilla's message still uses the old key, which has one slot fewer than its
        // arguments: the yaw lands in the brackets and the pitch where the dimension goes.
        let dim_key = src.dim.key();
        let args = move || vec![t(pos[0]), t(pos[1]), t(pos[2]), jf(yaw), jf(pitch), Text::key(dim_key)];
        let args2 = args.clone();
        self.respond(
            src,
            &tr,
            false,
            true,
            None,
            move |n, _| {
                let mut v = args();
                v.push(n);
                Text::tr("commands.spawnpoint.success.single", v)
            },
            move |c, _| {
                let mut v = args2();
                v.push(t(c));
                Text::tr("commands.spawnpoint.success.multiple", v)
            },
        )
    }

    /// Where a player respawns: `Ok(None)` for the world spawn, `Ok(Some(..))` for their
    /// spawn point (position, yaw, pitch), `Err(())` when the spawn point is blocked (vanilla
    /// tells the player and uses the world spawn).
    pub(in crate::game::sim) fn respawn_point(&self, id: i32) -> Result<Option<(crate::world::dim::Dim, [f64; 3], f32, f32)>, ()> {
        let Some(p) = self.players.get(&id) else { return Ok(None) };
        let Some(cfg) = p.extra.compound("respawn") else { return Ok(None) };
        let Some(Tag::IntArray(v)) = cfg.get("pos") else { return Ok(None) };
        // A dimension this server doesn't have means the world spawn (vanilla: no level).
        let dim = cfg.str("dimension").map_or(Some(crate::world::dim::Dim::Overworld), crate::world::dim::Dim::from_key);
        let Some(dim) = dim.filter(|_| v.len() == 3) else { return Ok(None) };
        let world = self.worlds.get(dim);
        let free = |y: i32| {
            let s = world.get_block(v[0], y, v[2]);
            !crate::data::behavior::solid(s) && !crate::data::behavior::liquid(s)
        };
        // Beds and respawn anchors are not in Flint yet, so only forced spawn points count.
        if cfg.int("forced").unwrap_or(0) == 0 || !free(v[1]) || !free(v[1] + 1) {
            return Err(());
        }
        let yaw = cfg.float("yaw").unwrap_or(0.0) as f32;
        let pitch = cfg.float("pitch").unwrap_or(0.0) as f32;
        Ok(Some((dim, [v[0] as f64 + 0.5, v[1] as f64 + 0.1, v[2] as f64 + 0.5], yaw, pitch)))
    }
}

/// Vanilla `Enchantment.getFullname`.
pub(in crate::game::sim) fn enchant_name(e: &enchant::Ench, level: i32) -> Text {
    let color = if enchant::is_curse(e.id) { "red" } else { "gray" };
    let mut name = Text::key(&format!("enchantment.minecraft.{}", e.key));
    if level != 1 || e.max_level != 1 {
        name = name.append(Text::plain(" ")).append(Text::key(&format!("enchantment.level.{level}")));
    }
    Text::empty().append(name).color(color)
}

impl Sim {
    /// `/swing` (vanilla `SwingCommand`): living targets swing an arm, seen by everyone
    /// tracking them and by themselves.
    pub(super) fn cmd_swing(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let targets = if a.has("targets") { self.arg_entities(a, "targets", src)? } else { vec![self.source_entity(src)?] };
        let hand = u8::from(a.path().get(2) == Some(&"offhand"));
        // `SwingAnimationType` ids; the default animation is WHACK for 6 ticks.
        let kind = match a.get("animation") {
            Some(Arg::Enum("none")) => 0,
            Some(Arg::Enum("stab")) => 2,
            _ => 1,
        };
        let duration = a.int("duration").unwrap_or(6);
        let mut tr = Tracker::new();
        for id in targets {
            let living = self.players.contains_key(&id) || self.mob(id).is_some_and(|m| m.t.has(crate::game::mob::MobType::LIVING));
            if living {
                self.broadcast(Event::Cmd(Arc::new(command_out::CmdEvent::SwingArm { id, hand, kind, duration })));
                tr.track(id, 1);
            }
        }
        self.respond(
            src,
            &tr,
            false,
            true,
            Some(CmdError::key("commands.swing.failed.notliving")),
            |name, _| Text::tr("commands.swing.success.single", vec![name]),
            |n, _| Text::tr("commands.swing.success.multiple", vec![t(n.to_string())]),
        )
    }
}
