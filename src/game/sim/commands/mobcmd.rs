//! Commands on mobs (everything in the mob store, `Sim.mobs`, which the mob code in
//! src/game/sim/mobs.rs and src/game/mob/ owns): `/summon`, teleports, teams, effects.

use super::*;
use crate::game::effect;
use crate::game::mob::{self, MobType};
use crate::nbt::Tag;

impl Sim {
    // ---------------------------------------------------------------- summon

    pub(super) fn cmd_summon(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let name = match a.get("entity") {
            Some(Arg::Id(id)) => id.clone(),
            _ => return Err(CmdError::key("commands.summon.failed")),
        };
        let short = crate::command::reader::short_id(&name).to_string();
        let Some(ty) = mob::types::by_name(&short) else {
            return Err(CmdError::tr("argument.resource.not_found", vec![t(&name), t("minecraft:entity_type")]));
        };
        let info = mob::types::get(ty);
        if !info.has(MobType::SUMMON) {
            return Err(CmdError::tr("entity.not_summonable", vec![t(&name)]));
        }
        let pos = if a.has("pos") { self.arg_pos(a, "pos", src)? } else { src.pos };
        let bp = pos.map(|v| v.floor());
        if bp[1] < -20_000_000.0 || bp[1] >= 20_000_000.0 || [bp[0], bp[2]].iter().any(|&v| !(-30_000_000.0..30_000_000.0).contains(&v)) {
            return Err(CmdError::key("commands.summon.invalidPosition"));
        }
        if self.s.difficulty == 0 && !info.has(MobType::PEACEFUL) {
            return Err(CmdError::key("commands.summon.failed.peaceful"));
        }
        let nbt = match a.get("nbt") {
            Some(Arg::Compound(c)) => Some(c.clone()),
            _ => None,
        };
        let id = match short.as_str() {
            // Items and orbs live in the world's item store. An item with no `Item`
            // discards itself while loading, which vanilla reports as a UUID clash.
            "item" => {
                let stack = nbt.as_ref().and_then(|c| c.compound("Item")).map(ItemStack::from_nbt).unwrap_or_default();
                if stack.is_empty() {
                    return Err(CmdError::key("commands.summon.failed.uuid"));
                }
                self.spawn_entity(pos, [0.0; 3], Body::Item { stack, pickup_delay: 0 });
                self.last_entity_id()
            }
            // Lit TNT and falling blocks are world entities too (`new PrimedTnt(type, level)`:
            // 80 ticks of fuse and no hop; a falling block is sand unless told otherwise).
            "tnt" | "falling_block" => {
                let block = |n: &str| registry().block(n).map_or(0, |b| b.default);
                let body = if short == "tnt" {
                    Body::Tnt(Box::new(super::super::explosion::Tnt { fuse: 80, power: 4.0, owner: None, state: block("tnt") }))
                } else {
                    let f = super::super::falling::Falling { state: block("sand"), time: 0, drop_item: true, cancel_drop: false, hurt: None, fall_distance: 0.0, stuck: None };
                    Body::Falling(Box::new(f))
                };
                self.spawn_entity(pos, [0.0; 3], body);
                let id = self.last_entity_id();
                if let Some(c) = &nbt {
                    self.load_entity_nbt(id, c);
                    if let Some(e) = self.entities.get_mut(&id) {
                        e.pos = pos;
                    }
                }
                id
            }
            "experience_orb" => {
                let value = nbt.as_ref().and_then(|c| c.int("Value")).unwrap_or(0).clamp(0, u16::MAX as i64) as u16;
                let count = nbt.as_ref().and_then(|c| c.int("Count")).unwrap_or(1).clamp(1, u16::MAX as i64) as u16;
                self.spawn_entity(pos, [0.0; 3], Body::Xp { value, count });
                self.last_entity_id()
            }
            _ => {
                let data = nbt.clone().unwrap_or_default();
                // `tryAddFreshEntityWithPassengers` refuses a UUID already in the level.
                if let Some(Tag::IntArray(u)) = data.get("UUID") {
                    if super::select::ints_uuid(u).is_some_and(|u| self.ent_by_uuid(u).is_some()) {
                        return Err(CmdError::key("commands.summon.failed.uuid"));
                    }
                }
                match self.summon_nbt(&short, pos, &data) {
                    Some(id) => id,
                    None => return Err(CmdError::key("commands.summon.failed")),
                }
            }
        };
        if let Some(c) = &nbt {
            if let Some(Tag::List(_, l)) = c.get("Tags") {
                if self.entities.contains_key(&id) {
                    self.set_ent_tags(id, l.iter().filter_map(|t| t.as_str().map(str::to_string)).collect());
                }
            }
        }
        self.ok(src, Text::tr("commands.summon.success", vec![self.display_name(id)]), true);
        Ok(1)
    }

    /// The id `spawn_entity` just gave out (the highest item or orb id).
    fn last_entity_id(&self) -> i32 {
        self.entities.keys().copied().max().unwrap_or(0)
    }

    // ---------------------------------------------------------------- movement

    /// Vanilla `TeleportCommand.performTeleport` for a mob in the same level.
    pub(in crate::game::sim) fn teleport_mob(&mut self, id: i32, pos: [f64; 3], rot: Option<[f32; 2]>) {
        let Some(m) = self.mob_mut(id) else { return };
        m.pos = pos;
        m.old_pos = pos;
        if mob::decor::hang(m).is_some() {
            // `BlockAttachedEntity.setPos`: it hangs in the block that holds the spot.
            mob::decor::moved_to(m);
            return;
        }
        if let Some([yaw, pitch]) = rot {
            m.yaw = mob::wrap_degrees(yaw);
            m.pitch = mob::wrap_degrees(pitch).clamp(-90.0, 90.0);
            m.old_yaw = m.yaw;
            m.head_yaw = m.yaw;
        }
        m.fall_distance = 0.0;
        m.vel[1] = 0.0;
        m.on_ground = true;
        m.ai.nav.stop();
        m.tracker.force = true;
    }

    // ---------------------------------------------------------------- teams

    /// Keep a mob's team (used by its AI for allies) in step with the scoreboard after
    /// its UUID joins or leaves a team.
    pub(in crate::game::sim) fn sync_mob_team(&mut self, holder: &str) {
        let Ok(u) = Uuid::parse_str(holder) else { return };
        let team: Option<Arc<str>> = self.cmd.scores.team_of(holder).map(|t| Arc::from(t.name.as_str()));
        if let Some(m) = self.mobs.list.values_mut().find(|m| m.uuid == u) {
            m.team = team;
        }
    }

    // ---------------------------------------------------------------- effects

    /// `LivingEntity.addEffect` from a command. Instant effects need the mob code's
    /// context, so they count as not applied until it offers one.
    pub(in crate::game::sim) fn mob_add_effect(&mut self, id: i32, e: effect::Effect) -> bool {
        let Some(m) = self.mob_mut(id) else { return false };
        if !m.t.has(MobType::LIVING) || effect::is_instant(e.id) || !mob::combat::can_be_affected(m, &e) {
            return false;
        }
        let changed = match m.effects.iter().position(|x| x.id == e.id) {
            None => {
                m.effects.push(e);
                true
            }
            Some(i) => m.effects[i].update(&e),
        };
        if changed {
            m.effects_dirty = true;
            mob::combat::refresh_effect_attrs(m);
            m.refresh_look();
        }
        changed
    }

    pub(in crate::game::sim) fn mob_remove_effect(&mut self, id: i32, which: u8) -> bool {
        match self.mob_mut(id) {
            Some(m) => mob::combat::remove_effect(m, which),
            None => false,
        }
    }

    pub(in crate::game::sim) fn mob_clear_effects(&mut self, id: i32) -> bool {
        let Some(m) = self.mob_mut(id) else { return false };
        let ids: Vec<u8> = m.effects.iter().map(|e| e.id).collect();
        for e in &ids {
            mob::combat::remove_effect(m, *e);
        }
        !ids.is_empty()
    }
}
