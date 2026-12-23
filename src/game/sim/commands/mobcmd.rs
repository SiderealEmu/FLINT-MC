//! Commands on mobs (everything in the mob store, `Sim.mobs`, which the mob code in
//! src/game/sim/mobs.rs and src/game/mob/ owns): `/summon`, teleports, teams, effects.

use super::*;
use crate::game::effect;
use crate::game::mob::{self, MobType};
use crate::nbt::Tag;

impl Sim {
    // ---------------------------------------------------------------- summon

    pub(super) fn cmd_summon(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let summoned = self.summon_from(a, src)?;
        if src.silent {
            return Ok(1);
        }
        let name = match summoned {
            Some(id) => self.display_name(id),
            // Vanilla says it is there, though it discarded itself while loading.
            None => {
                let (own, uuid) = match a.get("nbt") {
                    Some(Arg::Compound(c)) => (c.get("CustomName").map(|n| Text(n.clone())), c.get("UUID").and_then(mob::save::uuid_of)),
                    _ => (None, None),
                };
                let (name, uuid) = (own.unwrap_or_else(|| Text::key("block.minecraft.air")), uuid.unwrap_or_else(crate::game::ids::new_uuid));
                select::names_entity(name.clone(), name, "minecraft:item", uuid).insertion(&uuid.to_string())
            }
        };
        self.ok(src, Text::tr("commands.summon.success", vec![name]), true);
        Ok(1)
    }

    /// `SummonCommand.createEntity`, for `/summon` and `/execute summon`: the new entity's
    /// id, or `None` for one that is gone again at once (an empty item, say).
    pub(super) fn summon_from(&mut self, a: &Args, src: &Source) -> CResult<Option<i32>> {
        let name = match a.get("entity") {
            Some(Arg::Id(id)) => id.clone(),
            _ => return Err(CmdError::key("commands.summon.failed")),
        };
        let short = crate::command::reader::short_id(&name).to_string();
        let Some(ty) = mob::own::type_named(&short) else {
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
        let mut data = match a.get("nbt") {
            Some(Arg::Compound(c)) => c.clone(),
            _ => crate::nbt::Compound::new(),
        };
        crate::game::container::settle_entity(&mut data);
        // `tryAddFreshEntityWithPassengers` refuses a UUID already in the level.
        if let Some(Tag::IntArray(u)) = data.get("UUID")
            && super::select::ints_uuid(u).is_some_and(|u| self.ent_by_uuid(u).is_some())
        {
            return Err(CmdError::key("commands.summon.failed.uuid"));
        }
        match short.as_str() {
            // Items, orbs, lit TNT and falling blocks are world entities (sim/entity_save.rs).
            "item" | "experience_orb" | "tnt" | "falling_block" => Ok(self.summon_simple(&short, pos, &data)),
            _ => self.summon_nbt(&short, pos, &data).map(Some).ok_or_else(|| CmdError::key("commands.summon.failed")),
        }
    }

    /// `EntityType.spawn` with `EntitySpawnReason.TRIGGERED`: anything but a player, by its
    /// name without `minecraft:`.
    pub(in crate::game::sim) fn fx_spawn(&mut self, name: &str, pos: [f64; 3]) -> Option<i32> {
        if matches!(name, "item" | "experience_orb" | "tnt" | "falling_block") {
            return self.summon_simple(name, pos, &crate::nbt::Compound::new());
        }
        let (ty, own) = mob::own::named(name).filter(|(ty, _)| mob::types::get(*ty).has(MobType::SUMMON))?;
        Some(self.spawn_mob_of(ty, own, pos, mob::SpawnReason::Triggered, Some(fastrand::f32() * 360.0)))
    }

    // ---------------------------------------------------------------- movement

    /// `Entity.teleportTo` without a level, for a mob: moved on the spot, its passengers
    /// with it.
    pub(in crate::game::sim) fn shift_mob(&mut self, id: i32, pos: [f64; 3]) {
        let Some(m) = self.mob_mut(id) else { return };
        m.pos = pos;
        m.old_pos = pos;
        mob::kinds::shulker::placed(m);
        // `BlockAttachedEntity.setPos`: it hangs in the block that holds the spot.
        mob::decor::moved_to(m);
        m.mark_moved();
        self.reseat_riders_of(id);
    }

    /// `Entity.forceSetRotation` for anything but a player, in degrees.
    pub(super) fn turn_ent(&mut self, id: i32, [yaw, pitch]: [f32; 2]) {
        if let Some(e) = self.entities.get_mut(&id) {
            e.rot = [yaw, pitch];
        }
        let Some(m) = self.mob_mut(id) else { return };
        (m.yaw, m.old_yaw, m.head_yaw, m.pitch) = (yaw, yaw, yaw, pitch);
        m.mark_moved();
    }

    // ---------------------------------------------------------------- teams

    /// The team a player who joins the game is on. (Their client hears of it with the rest of
    /// the scoreboard.)
    pub(in crate::game::sim) fn join_with_team(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        p.team = self.cmd.scores.team_of(&p.snap.name).map(|t| Arc::from(t.name.as_str()));
    }

    /// Keep the team of a player or a mob (allies, pushes) in step with the scoreboard after
    /// its name or UUID joins or leaves a team.
    pub(in crate::game::sim) fn sync_team(&mut self, holder: &str) {
        let team: Option<Arc<str>> = self.cmd.scores.team_of(holder).map(|t| Arc::from(t.name.as_str()));
        if let Some(p) = self.players.all_mut().find(|p| &*p.snap.name == holder) {
            if p.team != team {
                p.team = team;
                self.tags_follow_teams(&[holder.to_string()]);
            }
            return;
        }
        let Ok(u) = Uuid::parse_str(holder) else { return };
        if let Some(id) = self.mobs.list.by_uuid(u)
            && let Some(m) = self.mobs.list.get_mut(&id)
        {
            m.team = team;
        }
    }

    // ---------------------------------------------------------------- effects

    /// `LivingEntity.addEffect` from a command. Instant effects need the mob code's
    /// context, so they count as not applied until it offers one.
    pub(in crate::game::sim) fn mob_add_effect(&mut self, id: i32, e: effect::Effect) -> bool {
        self.mob_mut(id).is_some_and(|m| m.t.has(MobType::LIVING) && mob::combat::add_effect(m, e))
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
