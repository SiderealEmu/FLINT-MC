//! Mob effects on players (vanilla `LivingEntity.addEffect`, `tickEffects` and the effect
//! classes' `applyEffectTick`), and what eating or drinking does beyond food (potions,
//! milk, suspicious stew, chorus fruit, ominous bottles; vanilla `ConsumeEffect`s).

use super::*;
use crate::game::collide::Who;
use crate::game::effect::{self, Consume, Effect};
use crate::plugin::HealCause;

impl Sim {
    fn effect_packet(p: &Player, e: &Effect, new: bool) {
        p.send(Event::EffectSet { effect: e.id, amplifier: e.amplifier, duration: e.duration, flags: e.java_flags(new), new });
    }

    /// Bad Omen turned into Raid Omen. Bedrock fills the screen with its picture, as nothing else
    /// that gives the effect does (BDS 1.26.71, bedrock_diff scripts `stirred`, `effects`, `trials`).
    pub(super) fn raid_omen(&mut self, id: i32, amplifier: u8) {
        self.add_effect(id, Effect::new(effect::RAID_OMEN, 600, amplifier));
        self.picture_of(id, effect::RAID_OMEN);
    }

    /// Fills a Bedrock player's screen with an effect's picture for a moment.
    pub(super) fn picture_of(&self, id: i32, effect: u8) {
        if let Some(p) = self.players.get(&id) {
            let picture = crate::game::command_out::ForBedrock::OnScreen(effect::bedrock_id(effect));
            p.send(Event::Cmd(Arc::new(crate::game::command_out::CmdEvent::ForBedrock(picture))));
        }
    }

    /// Add an effect, or merge it into the running one (vanilla `addEffect`). Returns
    /// whether anything changed.
    pub(super) fn add_effect(&mut self, id: i32, new: Effect) -> bool {
        self.add_effect_from(id, new, None)
    }

    /// `addEffect` with the entity that gives it. The dead take effects as well, on
    /// Bedrock for as long as their body lasts.
    pub(super) fn add_effect_from(&mut self, id: i32, new: Effect, source: Option<i32>) -> bool {
        if !self.plugin_effect(id, &new, source) {
            return false;
        }
        let Some(p) = self.players.get_mut(&id) else { return false };
        // (A Java player whose body is gone still gets effects, until it has a new one.)
        if p.dead && p.snap.edition == Edition::Bedrock {
            return false;
        }
        let mut changed = false;
        let mut added = false;
        match p.effects.iter().position(|e| e.id == new.id) {
            None => {
                Self::effect_packet(p, &new, true);
                p.effects.push(new.clone());
                changed = true;
                added = true;
            }
            Some(i) => {
                if p.effects[i].update(&new) {
                    Self::effect_packet(p, &p.effects[i], false);
                    changed = true;
                }
            }
        }
        if changed {
            (p.effects_dirty, p.effects_again) = (true, true);
            p.refresh_attrs();
            if !added {
                p.fit_health();
            }
            if added && new.id == effect::LEVITATION {
                self.adv_levitates(id, true);
            }
            self.adv_effects_changed(id, source);
        }
        let Some(p) = self.players.get_mut(&id) else { return changed };
        // onEffectStarted runs with the new effect's level, merged or not.
        if new.id == effect::ABSORPTION {
            let max = p.max_absorption();
            p.absorption = p.absorption.max(4.0 * (new.amplifier as f32 + 1.0)).min(max);
            p.health_dirty = true;
        }
        if added {
            if let Some((java, bedrock)) = heard_when_added(new.id) {
                let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
                self.broadcast_near(pos, 16.0, Event::Sound { java, bedrock: "", pos, volume: 1.0, pitch: 1.0 });
                if !bedrock.is_empty() {
                    let pos = [pos[0], pos[1] + 1.42, pos[2]];
                    self.broadcast_near(pos, 16.0, Event::PlayerSound { id, pos, name: bedrock, extra: -1 });
                }
            }
        }
        changed
    }

    /// `LivingEntity.addEffect` of a mob, with the sound of those that announce themselves.
    pub(super) fn mob_takes_effect(&mut self, id: i32, e: effect::Effect, source: Option<i32>) -> bool {
        if !self.plugin_mob_effect(id, &e, source) {
            return false;
        }
        let Some(m) = self.mob_mut(id) else { return false };
        let new = !m.has_effect(e.id);
        let which = e.id;
        if !super::super::mob::combat::add_effect(m, e) {
            return false;
        }
        if let Some((java, bedrock)) = heard_when_added(which).filter(|_| new && !m.silent) {
            let (pos, source, entity, baby) = (m.pos, m.b.sound_source(m), m.t.bedrock, m.is_baby());
            self.broadcast_near(pos, 16.0, Event::MobSound { java, bedrock, pos, volume: 1.0, pitch: 1.0, source, entity, baby, block: 0 });
        }
        true
    }

    pub(super) fn remove_effect(&mut self, id: i32, which: u8) -> bool {
        let Some(p) = self.players.get_mut(&id) else { return false };
        let Some(i) = p.effects.iter().position(|e| e.id == which) else { return false };
        p.effects.remove(i);
        p.send(Event::EffectRemoved { effect: which });
        (p.effects_dirty, p.effects_again) = (true, true);
        p.refresh_attrs();
        p.fit_health();
        self.effects_ended(id, which == effect::LEVITATION);
        self.plugin_effect_end(id, which);
        true
    }

    /// Milk and totems: every effect ends (vanilla `removeAllEffects`).
    pub(super) fn clear_effects(&mut self, id: i32) -> bool {
        let gone = self.take_effects(id);
        if gone.is_empty() {
            return false;
        }
        self.effects_ended(id, gone.iter().any(|e| e.id == effect::LEVITATION));
        for e in gone {
            self.plugin_effect_end(id, e.id);
        }
        true
    }

    /// Every effect is gone, without a word to advancements (a respawned player is a new one).
    pub(super) fn take_effects(&mut self, id: i32) -> Vec<Effect> {
        let Some(p) = self.players.get_mut(&id).filter(|p| !p.effects.is_empty()) else { return Vec::new() };
        let gone = std::mem::take(&mut p.effects);
        for e in &gone {
            p.send(Event::EffectRemoved { effect: e.id });
        }
        (p.effects_dirty, p.effects_again) = (true, true);
        p.refresh_attrs();
        p.fit_health();
        gone
    }

    /// What advancements learn of effects that ended (`onEffectsRemoved`).
    fn effects_ended(&mut self, id: i32, levitation: bool) {
        if levitation {
            self.adv_levitates(id, false);
        }
        self.adv_effects_changed(id, None);
    }

    /// `Player.turtleHelmetTick`: a turtle shell keeps the player breathing while their head
    /// is out of water.
    pub(super) fn turtle_helmet_tick(&mut self, id: i32) {
        if self.players.get(&id).is_some_and(|p| turtle_helmet_worn(p) && !self.player_eye_in_water(p)) {
            let mut w = Effect::new(effect::WATER_BREATHING, 200, 0);
            (w.particles, w.icon) = (false, true);
            self.add_effect(id, w);
        }
    }

    /// One tick of every running effect (vanilla `tickEffects` and `MobEffectInstance.tickServer`).
    pub(super) fn tick_effects(&mut self, id: i32) {
        // `BadOmenMobEffect`: in a village it becomes Raid Omen.
        let bad_omen_turns = self.players.get(&id).is_some_and(|p| p.alive() && p.effects.iter().any(|e| e.id == effect::BAD_OMEN)) && self.bad_omen_turns(id);
        // (Plugins are asked about healing once all effects had their turn.)
        let ask = self.plugins.wants(crate::plugin::Ev::Heal);
        let Some(mut p) = self.players.get_mut(&id) else { return };
        // (With the body its effects have gone. New ones run on without it.)
        if p.effects.is_empty() || p.dead && p.snap.edition == Edition::Bedrock {
            return;
        }
        let age = p.age as i32;
        let mut i = 0;
        let mut heals: Vec<(f32, HealCause)> = Vec::new();
        // Raid Omen to add (its level), a raid to start or extend (where, the omen's level).
        let (mut raid_omen, mut raid_at) = (None, None);
        while i < p.effects.len() {
            let e = &p.effects[i];
            let which = e.id;
            let mut harm: Option<(f32, DamageKind)> = None;
            let tick_count = if e.infinite() { age } else { e.duration };
            let mut keep = e.duration != 0;
            if keep && e.acts(tick_count) {
                let amp = e.amplifier;
                match e.id {
                    // (Nothing heals the dead.)
                    effect::REGENERATION | effect::INSTANT_HEALTH if p.dead => {}
                    effect::REGENERATION => {
                        let max = p.max_health();
                        if ask {
                            heals.push((1.0, HealCause::Regeneration));
                        } else if p.health > 0.0 && p.health < max {
                            p.health = (p.health + 1.0).min(max);
                            p.health_dirty = true;
                        }
                    }
                    effect::POISON => {
                        if p.health > 1.0 {
                            harm = Some((1.0, DamageKind::Magic));
                        }
                    }
                    effect::WITHER => harm = Some((1.0, DamageKind::Wither)),
                    effect::HUNGER => p.add_exhaustion(0.005 * (amp as f32 + 1.0)),
                    // `FreezingMobEffect.applyEffectTick`.
                    effect::FREEZING => super::environment::freeze_for(p, 1),
                    effect::SATURATION => {
                        if p.survival_like() || p.gamemode == 1 {
                            let n = amp as u32 + 1;
                            p.food = (p.food as u32 + n).min(20) as u8;
                            p.saturation = (p.saturation + n as f32 * 2.0).clamp(0.0, p.food as f32);
                            p.health_dirty = true;
                        }
                    }
                    effect::INSTANT_HEALTH if ask => heals.push((effect::heal_amount(amp).max(0) as f32, HealCause::Healing)),
                    effect::INSTANT_HEALTH if p.health > 0.0 => {
                        let max = p.max_health();
                        p.health = (p.health + effect::heal_amount(amp).max(0) as f32).min(max);
                        p.health_dirty = true;
                    }
                    effect::INSTANT_DAMAGE => harm = Some((effect::harm_amount(amp).max(0) as f32, DamageKind::Magic)),
                    effect::ABSORPTION => keep = p.absorption > 0.0,
                    effect::BAD_OMEN if bad_omen_turns => {
                        raid_omen = Some(amp);
                        keep = false;
                    }
                    // `RaidOmenMobEffect`: running out, it starts a raid where the omen began.
                    effect::RAID_OMEN if p.gamemode != 3 => {
                        if let Some(pos) = raid_omen_position(p) {
                            raid_at = Some((pos, amp));
                            p.extra.remove("raid_omen_position");
                            keep = false;
                        }
                    }
                    _ => {}
                }
            }
            // (It is still among the effects while it harms, and what the harm sets off may ask for it or change them:
            // vanilla stops there for this tick, a `ConcurrentModificationException`.)
            let mut others = false;
            if let Some((amount, kind)) = harm {
                let had: Vec<u8> = p.effects.iter().map(|e| e.id).collect();
                self.hurt(id, amount, kind, None, 0.0);
                match self.players.get_mut(&id) {
                    Some(again) => p = again,
                    None => return,
                }
                others = !p.effects.iter().map(|e| e.id).eq(had);
                match p.effects.iter().position(|e| e.id == which) {
                    Some(at) if !(p.dead && p.snap.edition == Edition::Bedrock) => i = at,
                    _ => return,
                }
            }
            if others {
                if keep {
                    p.effects[i].count_down();
                }
                break;
            }
            let (running, switched) = if keep { p.effects[i].count_down() } else { (false, false) };
            if !running {
                let gone = p.effects.remove(i);
                p.send(Event::EffectRemoved { effect: gone.id });
                (p.effects_dirty, p.effects_again) = (true, true);
                p.refresh_attrs();
                p.fit_health();
                self.effects_ended(id, gone.id == effect::LEVITATION);
                self.plugin_effect_end(id, gone.id);
            } else {
                i += 1;
                if switched {
                    (p.effects_dirty, p.effects_again) = (true, true);
                    p.refresh_attrs();
                    p.fit_health();
                } else if p.effects[i - 1].duration % 600 != 0 {
                    continue;
                }
                // (Vanilla sends running effects again every 30 seconds.)
                Self::effect_packet(p, &p.effects[i - 1], false);
                self.adv_effects_changed(id, None);
            }
            // (What an advancement runs may do anything to the player.)
            match self.players.get_mut(&id) {
                Some(again) => p = again,
                None => return,
            }
        }
        if let Some((pos, amp)) = raid_at {
            self.create_or_extend_raid(id, pos, amp);
        }
        if let Some(amp) = raid_omen {
            self.raid_omen(id, amp);
            if let Some(p) = self.players.get_mut(&id) {
                let bp = [p.snap.pos.x.floor() as i32, p.snap.pos.y.floor() as i32, p.snap.pos.z.floor() as i32];
                p.extra.insert("raid_omen_position", crate::nbt::Tag::IntArray(bp.to_vec()));
            }
        }
        for (amount, cause) in heals {
            self.heal_player(id, amount, cause);
        }
    }

    /// What is in a consumed item, its food last (vanilla `Consumable.onConsume`: the stack's
    /// `ConsumableListener`s, its own components before those of its kind), then its `on_consume_effects`.
    pub(super) fn consume_effects(&mut self, id: i32, stack: &ItemStack) {
        // Potions: instant effects act at once, the rest are added.
        if let Some(contents) = stack.component("potion_contents") {
            let scale = stack.component("potion_duration_scale").and_then(crate::nbt::Tag::as_f64).unwrap_or(1.0) as f32;
            for e in effect::potion_effects(Some(contents), scale) {
                self.apply_now_or_add(id, e);
            }
        }
        if let Some(crate::nbt::Tag::List(_, l)) = stack.component("suspicious_stew_effects") {
            for t in l {
                let Some(c) = t.as_compound() else { continue };
                let Some(eid) = c.str("id").and_then(effect::by_name) else { continue };
                let d = c.int("duration").unwrap_or(160) as i32;
                self.add_effect(id, Effect::new(eid, d, 0));
            }
        }
        // `OminousBottleAmplifier`: any item can carry it.
        if let Some(amp) = stack.whole("ominous_bottle_amplifier") {
            let mut e = Effect::new(effect::BAD_OMEN, 120000, amp.as_i64().unwrap_or(0).clamp(0, 4) as u8);
            (e.ambient, e.particles, e.icon) = (false, false, true);
            self.add_effect(id, e);
        }
        if let Some(f) = stack.food()
            && let Some(p) = self.players.get_mut(&id)
        {
            p.food = (p.food as u32 + f.nutrition as u32).min(20) as u8;
            p.saturation = (p.saturation + f.saturation).clamp(0.0, p.food as f32);
            p.health_dirty = true;
        }
        self.run_consume(id, &stack.on_consume());
    }

    /// Run consume (or death protection) effects.
    pub(super) fn run_consume(&mut self, id: i32, list: &[Consume]) {
        for c in list {
            match c {
                Consume::Apply { effects, probability } => {
                    if fastrand::f32() < *probability {
                        for e in effects {
                            self.add_effect(id, e.clone());
                        }
                    }
                }
                Consume::Remove(ids) => {
                    for &e in ids {
                        self.remove_effect(id, e);
                    }
                }
                Consume::ClearAll => {
                    self.clear_effects(id);
                }
                Consume::Teleport { diameter, directional } => self.teleport_randomly(id, *diameter as f64, *directional),
                Consume::Sound(s) => {
                    // `PlaySoundConsumeEffect`: at the middle of the block it stands in.
                    let Some(p) = self.players.get(&id) else { continue };
                    let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z].map(|c| c.floor() + 0.5);
                    self.sound_as(PLAYERS, None, pos, s, 1.0, 1.0);
                }
            }
        }
    }

    /// Potion effects: instant ones act right away (`applyInstantenousEffect`), the rest
    /// are added.
    pub(super) fn apply_now_or_add(&mut self, id: i32, e: Effect) {
        match e.id {
            effect::INSTANT_HEALTH => {
                self.heal_player(id, effect::heal_amount(e.amplifier) as f32, HealCause::Healing);
            }
            effect::INSTANT_DAMAGE => {
                // (`indirectMagic(player, player)`: whoever drinks it hurts themselves.)
                self.hurt(id, effect::harm_amount(e.amplifier).max(0) as f32, DamageKind::IndirectMagic, Some(id), 0.0);
            }
            effect::SATURATION => {
                if let Some(p) = self.players.get_mut(&id) {
                    let n = e.amplifier as u32 + 1;
                    p.food = (p.food as u32 + n).min(20) as u8;
                    p.saturation = (p.saturation + n as f32 * 2.0).clamp(0.0, p.food as f32);
                    p.health_dirty = true;
                }
            }
            _ => {
                self.add_effect(id, e);
            }
        }
    }

    /// Chorus fruit (vanilla `TeleportRandomlyConsumeEffect` and `randomTeleport`): up to 16
    /// tries at a random spot within `diameter`, dropping down onto a block things may teleport
    /// to. Whoever rides gets off for it.
    fn teleport_randomly(&mut self, id: i32, diameter: f64, directional: bool) {
        use crate::data::items::tags;
        if self.players.get(&id).is_some_and(|p| p.vehicle.is_some()) {
            self.stop_riding(id);
        }
        let Some(p) = self.players.get(&id) else { return };
        let (from, width, height) = (p.snap.pos, p.width(), p.height());
        let r = registry();
        let tagged = |tag: &str, s: u16| tags().block(tag).is_some_and(|t| t.contains(r.block_index(s)));
        // (`TeleportRandomlyConsumeEffect.apply`: no higher than the dimension's logical height.)
        let low = self.dim().min_y();
        let high = low + self.dim().logical_height() - 1;
        for _ in 0..16 {
            let x = from.x + (fastrand::f64() - 0.5) * diameter;
            // (A dimension type may have the logical height 0, so `clamp` won't do.)
            let mut y = (from.y + (fastrand::f64() - 0.5) * diameter).min(high as f64).max(low as f64);
            let z = from.z + (fastrand::f64() - 0.5) * diameter;
            let (x, z) = self.world.border().clamp(x, z);
            let (bx, bz) = (x.floor() as i32, z.floor() as i32);
            if !self.world.is_loaded(ChunkPos::of_block(bx, bz)) {
                continue;
            }
            let mut by = y.floor() as i32;
            let mut ground = None;
            while ground.is_none() && by > low {
                by -= 1;
                let below = self.world.get_block(bx, by, bz);
                if tagged("entities_can_teleport_to", below) {
                    ground = Some(below);
                } else {
                    y -= 1.0;
                }
            }
            // (No block of vanilla's is in this tag; a data pack can add some.)
            let refused = |s: u16| tagged("consumable_does_not_teleport_to", s);
            if ground.is_none_or(refused) {
                continue;
            }
            let body = Aabb::at([x, y, z], width, height);
            if self.any_block(&body, refused) {
                continue;
            }
            if !physics::block_boxes_for(&self.world, &Who::thing(y), &body).iter().any(|b| b.intersects(&body)) && !self.any_liquid(&body) {
                let pos = Pos { x, y, z, yaw: from.yaw, pitch: from.pitch, on_ground: true };
                if !self.plugin_teleport(id, self.dim(), [x, y, z], crate::plugin::TeleportCause::ChorusFruit) {
                    return;
                }
                let known = self.known_motion(id);
                let Some(p) = self.players.get_mut(&id) else { return };
                p.snap.pos = pos;
                p.melee.server_vel = known;
                p.end_fall();
                (p.impulse_at, p.impulse_grace) = (None, 0);
                p.moved = true;
                self.any_moved = true;
                p.send(Event::TeleportBy { pos, by: Pos { yaw: 0.0, pitch: 0.0, ..pos }, rel: super::commands::KEEP_MOTION });
                self.broadcast(Event::Teleported { id });
                self.game_event(GameEvent::Teleport, [from.x, from.y, from.z], GameCtx::by(id));
                let at = [x, y, z];
                self.broadcast_near(at, 16.0, Event::Sound { java: "item.chorus_fruit.teleport", bedrock: "", pos: at, volume: 1.0, pitch: 1.0 });
                // Mojang's Bedrock server has it heard at both ends.
                for at in [[from.x, from.y, from.z], at] {
                    self.broadcast_near(at, 16.0, Event::PlayerSound { id, pos: [at[0], at[1] + 1.62, at[2]], name: "teleport", extra: -1 });
                }
                if directional {
                    let block = |v: [f64; 3]| v.map(|c| c.floor() as i32);
                    let origin = block([from.x, from.y, from.z]);
                    let data = effect::pack_difference(origin, block(at));
                    self.broadcast_near([from.x, from.y, from.z], 64.0, Event::LevelEvent { x: origin[0], y: origin[1], z: origin[2], java: 2017, bedrock: 0, data });
                }
                return;
            }
        }
    }

    fn any_liquid(&self, b: &Aabb) -> bool {
        let r = registry();
        self.any_block(b, |s| r.info(s).has(flag::LIQUID) || r.info(s).has(flag::HAS_FLUID))
    }

    /// Whether some block a box reaches into is one that `is` says.
    fn any_block(&self, b: &Aabb, is: impl Fn(u16) -> bool) -> bool {
        let r = |a: usize| b.min[a].floor() as i32..b.max[a].ceil() as i32;
        r(0).any(|x| r(1).any(|y| r(2).any(|z| is(self.world.get_block(x, y, z)))))
    }

    /// A totem of undying in either hand saves a dying player (vanilla
    /// `checkTotemDeathProtection`). Returns whether it did.
    pub(super) fn use_totem(&mut self, id: i32, kind: DamageKind) -> bool {
        if kind.bypasses_invulnerability() {
            return false; // bypasses_invulnerability damage can't be cheated
        }
        let Some(p) = self.players.get_mut(&id) else { return false };
        let Some(slot) = totem(p) else { return false };
        let Some(list) = effect::death_protection(&p.inv.slots[slot]) else { return false };
        let totem = p.inv.slots[slot].clone();
        let mut s = totem.clone();
        s.shrink(1);
        p.inv.set(slot, s);
        self.award_item_stat(id, crate::game::stats::USED, totem.id, 1);
        self.adv_item(id, super::commands::triggers::kind::USED_TOTEM, &totem);
        let Some(p) = self.players.get_mut(&id) else { return false };
        p.health = 1.0;
        p.health_dirty = true;
        if totem.vibrates() {
            self.entity_game_event(crate::game::gameevent::GameEvent::ItemInteractFinish, id);
        }
        self.run_consume(id, &list);
        self.broadcast(Event::Totem { id });
        true
    }
}

/// The slot in a hand with a totem of undying (or whatever else has `death_protection`).
pub(super) fn totem(p: &Player) -> Option<usize> {
    [p.inv.selected, inventory::OFFHAND].into_iter().find(|&s| effect::death_protection(&p.inv.slots[s]).is_some())
}

/// `Player.isEquipped(TURTLE_HELMET)`: one is worn where its own `equippable` says it goes.
fn turtle_helmet_worn(p: &Player) -> bool {
    let s = &p.inv.slots[inventory::HEAD];
    s.info().name == "turtle_helmet"
        && match s.own_equippable() {
            Ok(c) => c.str("slot").is_some_and(|s| s == "head"),
            Err(usual) => usual,
        }
}

/// `ServerPlayer.getRaidOmenPosition` (saved as "raid_omen_position").
fn raid_omen_position(p: &Player) -> Option<[i32; 3]> {
    p.extra.ints("raid_omen_position")
}

/// Effects that announce themselves (`MobEffect.withSoundOnAdded`): Java's sound and Bedrock's.
fn heard_when_added(which: u8) -> Option<(&'static str, &'static str)> {
    Some(match which {
        effect::BAD_OMEN => ("event.mob_effect.bad_omen", "apply_effect.bad_omen"),
        effect::TRIAL_OMEN => ("event.mob_effect.trial_omen", "apply_effect.trial_omen"),
        effect::RAID_OMEN => ("event.mob_effect.raid_omen", "apply_effect.raid_omen"),
        effect::FREEZING => ("event.mob_effect.freezing", ""),
        _ => return None,
    })
}
