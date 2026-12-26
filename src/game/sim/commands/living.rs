//! Commands on living things: /damage, /enchant, /rotate, /spreadplayers and /spawnpoint
//! (the player's respawn config, saved like vanilla as `respawn` in the player data).

use super::entity::Tracker;
use super::super::shield::DamageFrom;
use super::super::travel::Trip;
use super::*;
use crate::game::enchant;
use crate::game::mob::{MobType, slot};

/// Vanilla `Level.isInSpawnableBounds`.
pub(super) fn spawnable(p: [i32; 3]) -> bool {
    let horizontal = -30_000_000..30_000_000;
    horizontal.contains(&p[0]) && horizontal.contains(&p[2]) && (-20_000_000..20_000_000).contains(&p[1])
}

impl Sim {
    pub(super) fn cmd_damage(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let target = self.arg_entity(a, "target", src)?;
        let amount = a.float("amount").unwrap_or(0.0);
        let kind = match a.str("damageType") {
            None => DamageKind::Generic,
            Some(id) => DamageKind::by_name(id).ok_or_else(|| CmdError::tr("argument.resource.not_found", vec![t(id), t("minecraft:damage_type")]))?,
        };
        // `by <entity>` deals it, `from <cause>` is behind it (`DamageSource.getEntity`).
        let entity = if a.has("entity") { Some(self.arg_entity(a, "entity", src)?) } else { None };
        let cause = if a.has("cause") { Some(self.arg_entity(a, "cause", src)?) } else { None };
        let attacker = cause.or(entity);
        let name = self.name_told(target, src);
        // Where it comes from: `at` a place, else whatever deals it.
        let pos = if a.has("location") { Some(self.arg_pos(a, "location", src)?) } else { entity.and_then(|e| self.entity_pos(e)) };
        // The target is hurt in its own level.
        self.enter_ent(target);
        if entity.or(cause).is_none() {
            self.note_nobody();
        }
        let hurt = if self.is_player(target) {
            self.eng.damage_from = pos.map(|pos| DamageFrom { shot: entity.filter(|&e| Some(e) != attacker), ..DamageFrom::at(pos, entity.filter(|&e| Some(e) == attacker)) });
            self.hurt(target, amount, kind, attacker, 0.0)
        } else if let Some(m) = self.mob(target) {
            // `generic_kill` is what `/kill` deals; dealt by hand it ends no life by itself,
            // it just gets through to anything, as `out_of_world` does.
            let by_hand = !m.t.has(mob::MobType::LIVING) || matches!(m.ty, mob::types_gen::id::ARMOR_STAND | mob::types_gen::id::ENDER_DRAGON);
            let kind = if kind == DamageKind::Kill && by_hand { DamageKind::Void } else { kind };
            self.hurt_mob_with(target, amount, crate::game::mob::Damage { kind, attacker, direct: entity, pos, breach: 0 })
        } else {
            // Items and experience orbs have 5 health and break when it runs out; falling
            // blocks and lit TNT take no damage.
            self.entity_hurt(target, kind, amount, None)
        };
        self.take_direct();
        self.enter(src.dim);
        if !hurt {
            return Err(CmdError::key("commands.damage.invulnerable"));
        }
        ok!(self, src, Text::tr("commands.damage.success", vec![jf(amount), name]), true);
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
            let held = match self.players.get(&id) {
                Some(p) => Some(p.inv.held().clone()),
                None => self.in_ent_level(id, |s| s.mobs.list.get(&id).filter(|m| m.t.has(MobType::LIVING)).map(|m| m.equipment[slot::MAINHAND].clone())),
            };
            let Some(item) = held.clone().filter(|i| !i.is_empty()) else {
                if single {
                    let why = if held.is_some() { "commands.enchant.failed.itemless" } else { "commands.enchant.failed.entity" };
                    return Err(CmdError::tr(why, vec![t(self.display_name(id).to_plain())]));
                }
                continue;
            };
            if e.fits(&item) && enchant::for_crafting(&item).iter().all(|&(o, _)| enchant::compatible(o, e.id)) {
                let mut stack = item;
                let comp = enchant::component_of(&stack);
                let mut list = enchant::read(&stack, comp);
                enchant::upgrade(&mut list, e.id, level);
                enchant::write(&mut stack, comp, &list);
                if let Some(p) = self.players.get_mut(&id) {
                    let slot = p.inv.selected;
                    p.inv.set(slot, stack);
                    p.refresh_attrs();
                } else {
                    self.in_ent_level(id, |s| {
                        if let Some(m) = s.mobs.list.get_mut(&id) {
                            m.set_item(slot::MAINHAND, stack);
                        }
                    });
                }
                tr.track(id, 1);
            } else if single {
                return Err(CmdError::tr("commands.enchant.failed.incompatible", vec![t(select::item_name(&item).to_plain())]));
            }
        }
        let full = e.full_name(level);
        let f2 = full.clone();
        self.respond(
            src,
            &tr,
            false,
            true,
            Some("commands.enchant.failed"),
            move |n, _| Text::tr("commands.enchant.success.single", vec![full.clone(), n]),
            move |c, _| Text::tr("commands.enchant.success.multiple", vec![f2.clone(), t(c)]),
        )
    }

    /// Vanilla `SpreadPlayersCommand`.
    pub(super) fn cmd_spreadplayers(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let center = self.arg_vec2(a, "center", src)?;
        let spread = a.float("spreadDistance").unwrap_or(0.0) as f64;
        let range = a.float("maxRange").unwrap_or(1.0) as f64;
        let max_height = a.int("maxHeight").unwrap_or(self.dim().max_y());
        let teams = a.bool("respectTeams").unwrap_or(false);
        let targets = self.arg_entities(a, "targets", src)?;
        if max_height < self.dim().min_y() {
            return Err(CmdError::tr("commands.spreadplayers.failed.invalid.height", vec![t(max_height), t(self.dim().min_y())]));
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
        // Whose square of the distance is above this is far enough away, however that is rounded.
        let far = spread * spread * (1.0 + 1e-9);
        while iteration < 10_000 && collisions {
            collisions = false;
            min_dist = f32::MAX as f64;
            for i in 0..pos.len() {
                let mut n = 0;
                let mut avg = [0.0f64; 2];
                // (All of them at once: most are far away, and roots take long.)
                let nearest = nearest_sqr(&pos[..i], pos[i]).min(nearest_sqr(&pos[i + 1..], pos[i]));
                min_dist = min_dist.min(nearest.sqrt());
                for j in 0..if nearest <= far { pos.len() } else { 0 } {
                    if i != j {
                        let d = dist(pos[i], pos[j]);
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
                // (All the land there at once, if it must be made.)
                let all: Vec<_> = pos.iter().map(|p| ChunkPos::of_block(p[0].floor() as i32, p[1].floor() as i32)).collect();
                self.world.ready(all);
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
            return Err(CmdError::tr(format!("commands.spreadplayers.failed.{kind}"), vec![t(pos.len()), jf(center[0] as f32), jf(center[1] as f32), t(crate::command::snbt::java_fixed(min_dist, 2))]));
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
            // `teleportTo` into the source's level: a passenger gets off first.
            let rot = self.ent_anywhere(id).map(|e| e.rot);
            self.teleport_to(id, &Trip::to(src.dim, [p[0].floor() + 0.5, y as f64, p[1].floor() + 0.5], rot));
            self.enter(src.dim);
            let closest = nearest_sqr(&pos[..i], p).min(nearest_sqr(&pos[i + 1..], p)).sqrt().min(f64::MAX);
            avg += closest;
        }
        let avg = if targets.len() < 2 { 0.0 } else { avg / targets.len() as f64 };
        ok!(self, src, Text::tr(&format!("commands.spreadplayers.success.{kind}"), vec![t(pos.len()), jf(center[0] as f32), jf(center[1] as f32), t(crate::command::snbt::java_fixed(avg, 2))]), true);
        Ok(pos.len() as i32)
    }

    /// Vanilla `Position.getSpawnY`: the top of the highest block with two air blocks above.
    fn spread_y(&self, p: [f64; 2], max_height: i32) -> i32 {
        let (x, z, dim) = (p[0].floor() as i32, p[1].floor() as i32, self.dim());
        let bottom = crate::world::min_y();
        self.world.read_chunk(ChunkPos::of_block(x, z), |c| {
            let air = |y: i32| !dim.contains_y(y) || crate::data::behavior::air(c.get(x & 15, y - bottom, z & 15));
            // (Above the highest section with something in it is only air.)
            let top = bottom + c.highest_non_empty_section().map_or(0, |s| (s as i32 + 1) * 16);
            let mut y = max_height.min(top);
            let mut air2 = air(y.wrapping_add(1));
            let mut air1 = air(y);
            while y > dim.min_y() {
                y -= 1;
                let cur = air(y);
                if !cur && air1 && air2 {
                    return y + 1;
                }
                air2 = air1;
                air1 = cur;
            }
            max_height.wrapping_add(1)
        })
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
            self.arg_spawnable_pos(a, "pos", src)?
        } else {
            [src.pos[0].floor() as i32, src.pos[1].floor() as i32, src.pos[2].floor() as i32]
        };
        let rot = if a.has("rotation") { self.arg_rot(a, "rotation", src).unwrap_or([0.0; 2]) } else { [0.0; 2] };
        let (yaw, pitch) = (wrap_degrees(rot[0]), rot[1].clamp(-90.0, 90.0));
        let spawn = super::super::bed::Spawn { dim: src.dim, pos, yaw, pitch, forced: true };
        let mut tr = Tracker::new();
        for &id in &targets {
            if self.players.contains_key(&id) {
                self.set_respawn(id, Some(spawn), false);
                tr.track(id, 1);
            }
        }
        // Vanilla's message still uses the old key, which has one slot fewer than its
        // arguments: the yaw lands in the brackets and the pitch where the dimension goes.
        let dim_key = src.dim.key();
        let args = move || vec![t(pos[0]), t(pos[1]), t(pos[2]), jf(yaw), jf(pitch), t(dim_key)];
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
}

/// The square of the distance to the nearest of `all`.
fn nearest_sqr(all: &[[f64; 2]], p: [f64; 2]) -> f64 {
    let sqr = |q: &[f64; 2]| {
        let (x, z) = (p[0] - q[0], p[1] - q[1]);
        x * x + z * z
    };
    let mut least = [f64::INFINITY; 4];
    let (fours, rest) = all.as_chunks::<4>();
    for four in fours {
        for k in 0..4 {
            let d = sqr(&four[k]);
            least[k] = if d < least[k] { d } else { least[k] };
        }
    }
    rest.iter().map(sqr).chain(least).fold(f64::INFINITY, |a, b| if b < a { b } else { a })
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
            self.enter_ent(id);
            let living = self.players.contains_key(&id) || self.mob(id).is_some_and(|m| m.t.has(crate::game::mob::MobType::LIVING));
            if living {
                tr.track(id, 1);
                let motion = arm::Motion { kind, ticks: duration };
                let begins = match self.is_player(id) {
                    true => self.arm_begins(id, motion),
                    false => self.mob_mut(id).is_some_and(|m| m.swings(motion)),
                };
                if !begins {
                    continue;
                }
                let swing = Event::Cmd(Arc::new(command_out::CmdEvent::SwingArm { id, hand, kind, duration }));
                if self.is_player(id) || self.mobs.seen.values().any(|s| s.binary_search(&id).is_ok()) {
                    self.broadcast(swing);
                } else {
                    self.mobs.at_sight.push(swing);
                }
            }
        }
        self.enter(src.dim);
        self.respond(
            src,
            &tr,
            false,
            true,
            Some("commands.swing.failed.notliving"),
            |name, _| Text::tr("commands.swing.success.single", vec![name]),
            |n, _| Text::tr("commands.swing.success.multiple", vec![t(n.to_string())]),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_of_many_is_the_same_as_one_by_one() {
        let mut rng = fastrand::Rng::with_seed(42);
        for n in 0..40 {
            let all: Vec<[f64; 2]> = (0..n).map(|_| [rng.f64() * 9.0 - 3.0e7, rng.f64() * 9.0 + 0.1]).collect();
            for (i, &p) in all.iter().enumerate() {
                let one_by_one = all.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, q)| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt());
                assert_eq!(nearest_sqr(&all[..i], p).min(nearest_sqr(&all[i + 1..], p)).sqrt(), one_by_one.fold(f64::INFINITY, f64::min));
            }
        }
    }
}
