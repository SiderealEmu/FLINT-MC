//! Death messages (vanilla `CombatTracker` and `ServerPlayer.die`): what each hit on a
//! player is recorded as, the message made from them, and who is told. The message itself
//! is built in game/combat_log.rs.

use super::*;
use crate::data::items;
use crate::game::combat_log::{Entry, Who, usual_direct};
use crate::game::damage::DamageKind;
use crate::game::kind;

impl Sim {
    /// The entity dealing the next damage to a player when nothing is behind it (an arrow
    /// from a dispenser, a falling anvil): what its death message names.
    pub(in crate::game::sim) fn note_direct(&mut self, name: Text) {
        self.cmd.damage_direct = Some(name);
    }

    /// `note_direct` for an entity in the lists (a falling block, TNT that is still there).
    pub(in crate::game::sim) fn note_direct_of(&mut self, id: i32) {
        if self.ent(id).is_some() {
            let name = self.display_name(id);
            self.note_direct(name);
        }
    }

    /// The direct entity `note_direct` left, taken by `Sim::hurt` whether it hurts or not.
    pub(in crate::game::sim) fn take_direct(&mut self) -> Option<Text> {
        self.cmd.damage_direct.take()
    }

    /// `CombatTracker.recordDamage`: from `Sim::hurt` when the damage left after absorption
    /// isn't zero. `fell` is the fall that caused fall damage.
    pub(in crate::game::sim) fn record_damage(&mut self, id: i32, kind: DamageKind, damage: f32, attacker: Option<i32>, direct: Option<Text>, fell: f64) {
        let causing = attacker.filter(|&a| self.ent(a).is_some()).map(|a| Who { id: a, name: self.display_name(a), item: self.named_main_hand(a) });
        // `shouldEnterCombat`: something living is behind the damage.
        let living = causing.as_ref().is_some_and(|c| self.players.contains_key(&c.id) || self.mobs.list.get(&c.id).is_some_and(|m| m.t.has(mob::MobType::LIVING)));
        let direct = match causing {
            Some(_) => None,
            None => direct.or_else(|| usual_direct(kind).map(|t| Text::key(&format!("entity.minecraft.{t}")))),
        };
        let fell_from = self.fell_from(id);
        let Some(p) = self.players.get_mut(&id) else { return };
        let fall = if fell > 0.0 { fell } else { p.fall_distance };
        let now = p.age;
        if let Some(duration) = p.combat.recheck(now, true) {
            p.send(Event::CombatEnd { duration });
        }
        let entry = Entry { kind, damage, fell_from, fall_distance: fall as f32, causing, direct };
        if p.combat.record(entry, now, living) {
            p.send(Event::CombatEnter);
        }
    }

    /// The custom-named item in an entity's main hand (`getMainHandItem`, with
    /// `custom_name`), as its display name.
    fn named_main_hand(&self, id: i32) -> Option<Text> {
        let stack = match self.players.get(&id) {
            Some(p) => p.inv.held(),
            None => &self.mobs.list.get(&id)?.equipment[mob::slot::MAINHAND],
        };
        let named = !stack.is_empty() && stack.components.as_ref().is_some_and(|c| c.get("minecraft:custom_name").is_some());
        named.then(|| self.item_display(stack))
    }

    /// `FellFromLocation.getCurrentFellFromLocation`: what the player last climbed (by the
    /// block there now), else water when in it.
    fn fell_from(&self, id: i32) -> Option<&'static str> {
        let p = self.players.get(&id)?;
        let Some([x, y, z]) = p.combat.last_climbable else {
            return p.env.in_water.then_some("water");
        };
        let state = self.world.get_block(x, y, z);
        let block = registry().block_of(state).name;
        Some(match block {
            "ladder" => "ladder",
            "vine" => "vines",
            "weeping_vines" | "weeping_vines_plant" => "weeping_vines",
            "twisting_vines" | "twisting_vines_plant" => "twisting_vines",
            "scaffolding" => "scaffolding",
            _ if items::block_extra(registry().block_index(state)).class == "TrapDoorBlock" => "ladder",
            _ => "other_climbable",
        })
    }

    /// Each tick (`LivingEntity.onClimbable` and `checkFallDamage`): the climbable block the
    /// player is in, forgotten on the ground; every 20 ticks the fight may end.
    pub(in crate::game::sim) fn combat_tick(&mut self, id: i32) {
        let Some(p) = self.players.get(&id) else { return };
        if p.dead {
            return;
        }
        let at = [p.snap.pos.x.floor() as i32, p.snap.pos.y.floor() as i32, p.snap.pos.z.floor() as i32];
        let (ground, spectator, gliding) = (p.snap.pos.on_ground, p.gamemode == 3, p.fall_flying);
        let climbing = !spectator && self.climbable_at(at, gliding);
        let Some(p) = self.players.get_mut(&id) else { return };
        if ground {
            p.combat.last_climbable = None;
        }
        if climbing {
            p.combat.last_climbable = Some(at);
        }
        if p.age % 20 == 0
            && let Some(duration) = p.combat.recheck(p.age, true)
        {
            p.send(Event::CombatEnd { duration });
        }
    }

    /// `onClimbable` at a block: the climbable tag, or an open trapdoor over a ladder that
    /// faces the same way (not while gliding through blocks gliders pass).
    fn climbable_at(&self, [x, y, z]: [i32; 3], gliding: bool) -> bool {
        let state = self.world.get_block(x, y, z);
        let index = registry().block_index(state);
        let tagged = |tag: &str| items::tags().block(tag).is_some_and(|t| t.contains(index));
        if gliding && tagged("can_glide_through") {
            return false;
        }
        if tagged("climbable") {
            return true;
        }
        if items::block_extra(index).class != "TrapDoorBlock" || !kind::get_bool(state, "open") {
            return false;
        }
        let below = self.world.get_block(x, y - 1, z);
        registry().block_of(below).name == "ladder" && kind::value(below, "facing") == kind::value(state, "facing")
    }

    /// The fight ends at death (`recheckStatus` once dead).
    pub(in crate::game::sim) fn combat_recheck(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let (now, alive) = (p.age, !p.dead);
        if let Some(duration) = p.combat.recheck(now, alive) {
            p.send(Event::CombatEnd { duration });
        }
    }

    /// `CombatTracker.getDeathMessage` for a player.
    pub(in crate::game::sim) fn death_message(&self, id: i32) -> Text {
        let Some(p) = self.players.get(&id) else { return Text::empty() };
        let victim = self.display_name(id);
        // `getKillCredit`: whoever hurt the player in the last 100 ticks, if still there.
        let now = self.world.game_time();
        let credit = p
            .hurt_by
            .filter(|&(_, t)| now.saturating_sub(t) <= 100)
            .map(|(a, _)| a)
            .filter(|&a| a != id && self.ent(a).is_some_and(|e| e.alive))
            .map(|a| self.display_name(a));
        p.combat.death_message(victim, credit)
    }

    /// Tell the server who died (`ServerPlayer.die`), as the team's death message
    /// visibility allows: everyone (logged), only the team, or everyone but the team.
    pub(in crate::game::sim) fn announce_death(&mut self, id: i32, message: &Text) {
        let name = self.score_name(id);
        let team = self.cmd.scores.team_of(&name).map(|t| (t.death_messages.clone(), t.members.clone()));
        let Some((visibility, members)) = team.filter(|(v, _)| v != "always") else {
            self.broadcast_message(message.clone());
            return;
        };
        let mut to: Vec<i32> = match visibility.as_str() {
            "hideForOtherTeams" => self.players.all().filter(|o| o.snap.id != id && members.iter().any(|m| **m == *o.snap.name)).map(|o| o.snap.id).collect(),
            "hideForOwnTeam" => self.players.all().filter(|o| !members.iter().any(|m| **m == *o.snap.name)).map(|o| o.snap.id).collect(),
            _ => Vec::new(),
        };
        to.sort_unstable();
        let text = Arc::new(message.clone());
        for o in to {
            if let Some(p) = self.players.get(&o) {
                p.send(Event::Message { text: text.clone(), overlay: false });
            }
        }
    }
}
