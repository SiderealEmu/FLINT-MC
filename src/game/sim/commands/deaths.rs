//! Death messages (vanilla `CombatTracker` and `ServerPlayer.die`): what each hit on a
//! player is recorded as, the message made from them, and who is told. The message itself
//! is built in game/combat_log.rs.

use super::*;
use crate::data::items;
use crate::game::combat_log::{Entry, Who, usual_direct};
use crate::game::damage::DamageKind;
use crate::game::mob::view::Region;
use crate::game::player::HurtBy;

impl Sim {
    /// The entity dealing the next damage to a player when nothing is behind it (an arrow
    /// from a dispenser, a falling anvil): what its death message names.
    pub(in crate::game::sim) fn note_direct(&mut self, name: Text) {
        self.cmd.damage_direct = Some(name);
    }

    /// `note_direct` for an entity in the lists (a falling block, TNT that is still there).
    pub(in crate::game::sim) fn note_direct_of(&mut self, id: i32) {
        if self.has_ent(id) {
            let name = self.display_name(id);
            self.note_direct(name);
        }
    }

    /// Nothing deals the next damage (`/damage` that names nobody): its death message has no
    /// arrow or TNT in it either, whatever the kind of damage.
    pub(in crate::game::sim) fn note_nobody(&mut self) {
        self.note_direct(Text::empty());
    }

    /// The direct entity `note_direct` left, taken by `Sim::hurt` whether it hurts or not.
    pub(in crate::game::sim) fn take_direct(&mut self) -> Option<Text> {
        self.cmd.damage_direct.take()
    }

    /// `CombatTracker.recordDamage`: from `Sim::hurt` when the damage left after absorption
    /// isn't zero. `fell` is the fall that caused fall damage.
    pub(in crate::game::sim) fn record_damage(&mut self, id: i32, kind: DamageKind, damage: f32, attacker: Option<i32>, direct: Option<Text>, fell: f64) {
        let causing = attacker.filter(|&a| self.has_ent(a)).map(|a| Who { id: a, name: self.display_name(a), item: self.named_main_hand(a) });
        // `shouldEnterCombat`: something living is behind the damage.
        let living = causing.as_ref().is_some_and(|c| self.players.contains_key(&c.id) || self.mobs.list.get(&c.id).is_some_and(|m| m.t.has(mob::MobType::LIVING)));
        let direct = match causing {
            Some(_) => None,
            None => direct.or_else(|| usual_direct(kind).map(|t| Text::key(&format!("entity.minecraft.{t}")))).filter(|t| !t.is_empty()),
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
        let Some(p) = self.players.get_mut(&id) else { return };
        p.notes_climbing(&Region::new(&self.world));
        if p.age % 20 == 0
            && let Some(duration) = p.combat.recheck(p.age, true)
        {
            p.send(Event::CombatEnd { duration });
        }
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
        p.combat.death_message(victim, self.kill_credit(id).map(|a| self.display_name(a)))
    }

    /// Who a player's death is put down to, also when something else struck the last blow
    /// (`getKillCredit`): a player who hurt them in the last 100 ticks, before any mob that did.
    /// (A player in any dimension, but nobody whose body is gone.)
    pub(in crate::game::sim) fn kill_credit(&self, id: i32) -> Option<i32> {
        let p = self.players.get(&id)?;
        match (p.hurt_by_player, p.hurt_by) {
            (Some((by, _)), _) => self.body_by_uuid(by),
            (None, Some(by)) => self.body_by_uuid(by.uuid).or_else(|| self.mob(by.id).map(|m| m.id)),
            (None, None) => None,
        }
    }

    /// `LivingEntity.resolveMobResponsibleForDamage` and `resolvePlayerResponsibleForDamage`:
    /// whoever hurt a player is remembered (they themselves too), and so is the player among
    /// them or the owner of a tame wolf.
    pub(in crate::game::sim) fn note_attacker(&mut self, id: i32, attacker: i32, kind: DamageKind) {
        let player = self.uuid_and_name(attacker).map(|p| p.0);
        let mob = self.mobs.list.get(&attacker).filter(|m| m.t.has(crate::game::mob::MobType::LIVING));
        let wolf = mob.filter(|m| m.ty == crate::game::mob::types_gen::id::WOLF && m.tame());
        let (blamed, by) = (player.map(Some).or_else(|| wolf.map(|w| w.owner)), player.or(mob.map(|m| m.uuid)));
        let at = self.world.game_time();
        let Some(p) = self.players.get_mut(&id) else { return };
        if let Some(uuid) = by.filter(|_| !kind.no_anger()) {
            p.hurt_by = Some(HurtBy { id: attacker, uuid, at, ticks: 0 });
        }
        if let Some(who) = blamed {
            p.hurt_by_player = who.map(|u| (u, 100));
        }
    }

    /// `LivingEntity.baseTick`: that is forgotten 100 ticks later, or once the mob is dead. (One
    /// that is gone without dying is not found any more, and stays in the player's data.)
    pub(in crate::game::sim) fn forget_who_hurt(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        match &mut p.hurt_by_player {
            Some(by) if by.1 > 0 => by.1 -= 1,
            by => *by = None,
        }
        let Some(by) = &mut p.hurt_by else { return };
        by.ticks = by.ticks.wrapping_add(1);
        let by = *by;
        let lives = |id: i32| self.players.get_near(&id).map(|p| p.alive()).or_else(|| self.mobs.list.get(&id).map(|m| m.alive()));
        let found = match lives(by.id) {
            Some(alive) => Some((by.id, alive)),
            // (Not looked for in every tick: it may be gone for good.)
            None if by.ticks % 20 == 0 => self.ent_by_uuid(by.uuid).map(|i| (i, lives(i).unwrap_or(true))),
            None => None,
        };
        let Some(p) = self.players.get_mut(&id) else { return };
        p.hurt_by = match found {
            Some((id, true)) if by.ticks <= 100 => Some(HurtBy { id, ..by }),
            Some(_) => None,
            None => Some(HurtBy { id: 0, ..by }),
        };
    }

    /// The same of a mob: the player who hit it lately (whom it may have outlasted: then nobody),
    /// else the mob that did.
    pub(in crate::game::sim) fn mob_kill_credit(&self, m: &mob::Mob) -> Option<i32> {
        match m.last_hurt_by_player {
            Some((_, by)) => self.body_by_uuid(by),
            None => m.last_hurt_by_mob.filter(|&c| c != m.id && (self.mob(c).is_some() || self.players.get(&c).is_some_and(|p| !p.body_gone()))),
        }
    }

    /// Tell the server who died (`ServerPlayer.die`), as the team's death message
    /// visibility allows: everyone (logged), only the team, or everyone but the team.
    pub(in crate::game::sim) fn announce_death(&mut self, id: i32, message: &Text) {
        let name = self.score_name(id);
        let team = name.with(|n| self.teams().team_of(n)).map(|t| (t.death_messages.clone(), t.members.clone()));
        let Some((visibility, members)) = team.filter(|(v, _)| v != "always") else {
            self.broadcast_message(message.clone());
            return;
        };
        self.reach(None);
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

impl Sim {
    /// `recordDamage` for a mob, kept only for those whose death someone hears of: tamed
    /// animals (their owner) and named mobs (the console).
    pub(in crate::game::sim) fn record_mob_damage(&mut self, id: i32, damage: mob::Damage, amount: f32, fall: f32, in_water: bool) {
        let Some(m) = self.mobs.list.get(&id) else { return };
        if m.custom_name.is_none() && m.owner.is_none() {
            return;
        }
        let causing = damage.attacker.filter(|&a| self.has_ent(a)).map(|a| Who { id: a, name: self.display_name(a), item: self.named_main_hand(a) });
        let living = causing.as_ref().is_some_and(|c| self.players.contains_key(&c.id) || self.mobs.list.get(&c.id).is_some_and(|m| m.t.has(mob::MobType::LIVING)));
        let direct = match causing {
            Some(_) => None,
            None => match damage.direct.filter(|&d| self.has_ent(d)) {
                Some(d) => Some(self.display_name(d)),
                None if self.cmd.damage_direct.as_ref().is_some_and(Text::is_empty) => None,
                None => usual_direct(damage.kind).map(|t| Text::key(&format!("entity.minecraft.{t}"))),
            },
        };
        let now = self.world.game_time() as u32;
        let entry = Entry { kind: damage.kind, damage: amount, fell_from: in_water.then_some("water"), fall_distance: fall, causing, direct };
        // Fights of mobs that left without dying are forgotten once over.
        if self.cmd.mob_combat.len() > 256 {
            self.cmd.mob_combat.retain(|_, l| l.recheck(now, true).is_none() && l.taking_damage);
        }
        let log = self.cmd.mob_combat.entry(id).or_default();
        log.recheck(now, true);
        log.record(entry, now, living);
    }

    /// `TamableAnimal.die` and `LivingEntity.die`: the owner of a tamed animal hears of its
    /// death (show_death_messages), and a named mob's death goes to the console.
    pub(in crate::game::sim) fn mob_death_message(&mut self, id: i32) {
        // (As in `record_mob_damage`: there is no log of it either.)
        if self.mobs.list.get(&id).is_none_or(|m| m.custom_name.is_none() && m.owner.is_none()) {
            return;
        }
        let log = self.cmd.mob_combat.remove(&id);
        let show = self.s.show_death_messages;
        let owner = self.mobs.list.get(&id).and_then(|m| m.owner.filter(|_| m.t.is_a(mob::types_gen::base::TAMABLEANIMAL) && show));
        if let Some(u) = owner {
            self.reach_player(u);
        }
        let Some(m) = self.mobs.list.get(&id) else { return };
        let owner = owner.and_then(|u| self.body_by_uuid(u));
        if owner.is_none() && m.custom_name.is_none() {
            return;
        }
        let mut log = log.unwrap_or_default();
        let now = self.world.game_time() as u32;
        log.recheck(now, true);
        let credit = self.mob_kill_credit(m).map(|c| self.display_name(c));
        let message = log.death_message(self.display_name(id), credit);
        if let Some(o) = owner.and_then(|o| self.players.get(&o)) {
            o.send(Event::Message { text: Arc::new(message.clone()), overlay: false });
        }
        if m.custom_name.is_some() {
            let level = self.world.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            log::info!(
                "Named entity {}['{}'/{}, l='ServerLevel[{level}]', x={}, y={}, z={}] died: {}",
                m.t.class,
                self.ent_plain_name(id),
                id,
                crate::command::snbt::java_fixed(m.pos[0], 2),
                crate::command::snbt::java_fixed(m.pos[1], 2),
                crate::command::snbt::java_fixed(m.pos[2], 2),
                message.to_plain()
            );
        }
    }
}

impl Player {
    /// The climbable block they are in, forgotten on the ground.
    pub(in crate::game::sim) fn notes_climbing(&mut self, region: &Region) {
        if self.on_ground() {
            self.combat.last_climbable = None;
        }
        let at = [self.snap.pos.x, self.snap.pos.y, self.snap.pos.z].map(|v| v.floor() as i32);
        if self.gamemode != 3 && crate::game::mob::motion::climbs_at(region, at, self.fall_flying) {
            self.combat.last_climbable = Some(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::game::damage::DamageKind;
    use crate::game::mob::{SpawnReason, types_gen::id};
    use crate::game::sim::environment_tests::join;
    use crate::game::sim::redstone_tests::sim;
    use crate::game::Event;
    use crate::game::sim::Sim;

    fn spawn(s: &mut Sim, ty: u16, x: f64) -> i32 {
        s.spawn_mob(ty, [x, -60.0, 4.5], SpawnReason::Command, None)
    }

    /// `TamableAnimal.die`: the owner hears how a pet died (the hits before the last one
    /// too), unless show_death_messages is off; nobody hears of an untamed mob.
    #[test]
    fn owners_hear_how_their_pets_died() {
        let mut s = sim("pet-deaths");
        let (owner, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        let uuid = s.players[&owner].snap.uuid;
        let mut heard = |s: &mut Sim, ty: u16, owned: bool, hits: &[(f32, DamageKind, Option<i32>)]| {
            let pet = spawn(s, ty, 3.5);
            if owned {
                s.mobs.list.get_mut(&pet).unwrap().owner = Some(uuid);
            }
            for &(amount, kind, by) in hits {
                s.hurt_mob(pet, amount, kind, by);
            }
            assert!(s.cmd.mob_combat.is_empty(), "the dead pet's fight is forgotten");
            let mut said = Vec::new();
            while let Ok(e) = rx.try_recv() {
                if let Event::Message { text, overlay: false } = &*e {
                    said.push(text.to_plain());
                }
            }
            said
        };
        assert_eq!(heard(&mut s, id::WOLF, true, &[(100.0, DamageKind::Lava, None)]), ["Wolf tried to swim in lava"]);
        let zombie = spawn(&mut s, id::ZOMBIE, 6.5);
        assert_eq!(
            heard(&mut s, id::CAT, true, &[(2.0, DamageKind::MobAttack, Some(zombie)), (100.0, DamageKind::InFire, None)]),
            ["Cat walked into fire while fighting Zombie"]
        );
        assert_eq!(heard(&mut s, id::WOLF, false, &[(100.0, DamageKind::Lava, None)]), Vec::<String>::new());
        s.console_command("gamerule show_death_messages false", false);
        assert_eq!(heard(&mut s, id::WOLF, true, &[(100.0, DamageKind::Lava, None)]), Vec::<String>::new());
    }
}
