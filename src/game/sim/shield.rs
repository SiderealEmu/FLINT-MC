//! Shields and anything else that blocks attacks, ported from vanilla 26.4.1
//! `BlocksAttacks`, `LivingEntity.applyItemBlocking` / `getItemBlockingWith` and
//! `Player.blockUsingItem`.
//!
//! A player blocks with an item that has `blocks_attacks` once it has been in use for the
//! item's block delay (a quarter second for a shield). Damage from in front is reduced (a
//! shield takes it all), the item wears, the block sound plays instead of the hurt, and a
//! melee attacker with an axe puts the shield on cooldown. Bedrock players raise a shield by
//! sneaking with it in hand, as Geyser maps it.

use super::*;
use crate::nbt::Tag;

/// Where damage comes from, for the angle a shield must face (`DamageSource.getSourcePosition`).
/// Without one, the attacker's position is used.
#[derive(Clone, Copy, Debug)]
pub(super) struct DamageFrom {
    pub pos: [f64; 3],
    /// The entity dealing it is a living one (a melee hit, not a projectile or blast).
    pub direct_living: Option<i32>,
    /// What dealt it, if not the attacker: a projectile, lit TNT.
    pub shot: Option<i32>,
    /// An arrow with Piercing: shields don't stop those.
    pub piercing: bool,
    /// Breach on what shot it.
    pub breach: u8,
    /// Which way the hit throws, when not away from `pos`: a projectile's motion.
    pub along: Option<[f64; 2]>,
    /// The middle of a blast: shields turn towards it, but nobody is told of it.
    pub blast: bool,
}

impl DamageFrom {
    /// From a place, by whatever living thing is there.
    pub fn at(pos: [f64; 3], direct_living: Option<i32>) -> DamageFrom {
        DamageFrom { pos, direct_living, shot: None, piercing: false, breach: 0, along: None, blast: false }
    }
}

/// Who is behind a harm (`DamageSource.getEntity`): something that falls on somebody is its own
/// cause, and so is an arrow, a trident or a fireball that nobody shot.
pub(super) fn cause(kind: DamageKind, attacker: Option<i32>, direct: Option<i32>) -> Option<i32> {
    let alone = matches!(
        kind,
        DamageKind::FallingAnvil | DamageKind::FallingBlock | DamageKind::FallingStalactite | DamageKind::Arrow | DamageKind::Trident | DamageKind::UnattributedFireball
    );
    attacker.or(direct.filter(|_| alone))
}

/// What is told of a player's harm: who is behind it, what hit, or from which place it came
/// (a bed that blew up, `/damage ... at`).
pub(super) fn told(id: i32, kind: DamageKind, attacker: Option<i32>, from: Option<DamageFrom>, pos: Pos, deadly: bool) -> Event {
    let direct = from.and_then(|f| f.shot.or(f.direct_living)).or(attacker);
    let attacker = cause(kind, attacker, direct);
    let from = from.filter(|f| direct.is_none() && !f.blast).map(|f| f.pos);
    Event::Hurt { id, kind, attacker, direct, from, pos, deadly }
}

/// What a block took off a hit, and the sound it makes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Blocked {
    pub amount: f32,
    pub sound: Option<&'static str>,
    /// This blow broke it: that one is seen as any other blow, and nothing sounds like a shield.
    pub broke: bool,
    /// The ticks it rests now, if the blow put it down.
    pub rests: i32,
}

/// The sounds Flint can name for a blocking item.
fn static_sound(s: &str) -> Option<&'static str> {
    match s {
        "item.shield.block" => Some("item.shield.block"),
        "item.shield.break" => Some("item.shield.break"),
        _ => None,
    }
}

/// One line of `damage_reductions`.
#[derive(Clone, Debug)]
struct Reduction {
    angle: f32,
    types: Option<Vec<String>>,
    base: f32,
    factor: f32,
}

/// The `blocks_attacks` component.
#[derive(Clone, Debug)]
struct BlocksAttacks {
    delay_seconds: f32,
    disable_scale: f32,
    reductions: Vec<Reduction>,
    item_damage: (f32, f32, f32),
    bypassed_by: Option<Vec<String>>,
    block_sound: Option<String>,
    disabled_sound: Option<String>,
}

impl BlocksAttacks {
    /// The shield's (`Items.SHIELD`).
    fn shield() -> BlocksAttacks {
        BlocksAttacks {
            delay_seconds: 0.25,
            disable_scale: 1.0,
            reductions: vec![Reduction { angle: 90.0, types: None, base: 0.0, factor: 1.0 }],
            item_damage: (3.0, 1.0, 1.0),
            bypassed_by: Some(vec!["#minecraft:bypasses_shield".into()]),
            block_sound: Some("item.shield.block".into()),
            disabled_sound: Some("item.shield.break".into()),
        }
    }

    /// The component a stack carries, else the item's default (shields only).
    fn of(stack: &ItemStack) -> Option<BlocksAttacks> {
        match stack.component("blocks_attacks") {
            Some(Tag::Compound(c)) => Some(Self::parse(c)),
            _ => match crate::plugin::shields::of(stack) {
                Some(s) => Some(BlocksAttacks {
                    delay_seconds: s.delay as f32 / 20.0,
                    disable_scale: s.disable_scale(),
                    reductions: vec![Reduction { angle: s.half(), types: None, base: 0.0, factor: s.stops }],
                    ..Self::shield()
                }),
                None => stack.is_shield().then(Self::shield),
            },
        }
    }

    fn parse(c: &crate::nbt::Compound) -> BlocksAttacks {
        let f = |c: &crate::nbt::Compound, k: &str, d: f32| c.float(k).map_or(d, |v| v as f32);
        let reductions = match c.get("damage_reductions") {
            Some(Tag::List(_, l)) => l
                .iter()
                .filter_map(|t| t.as_compound())
                .map(|r| Reduction {
                    angle: f(r, "horizontal_blocking_angle", 90.0),
                    types: r.get("type").map(DamageKind::holder_set),
                    base: f(r, "base", 0.0),
                    factor: f(r, "factor", 0.0),
                })
                .collect(),
            _ => vec![Reduction { angle: 90.0, types: None, base: 0.0, factor: 1.0 }],
        };
        let item_damage = match c.compound("item_damage") {
            Some(d) => (f(d, "threshold", 0.0), f(d, "base", 0.0), f(d, "factor", 0.0)),
            None => (1.0, 0.0, 1.0),
        };
        let sound = |k: &str| match c.get(k) {
            Some(Tag::String(s)) => Some(s.trim_start_matches("minecraft:").to_string()),
            Some(Tag::Compound(s)) => s.str("sound_id").map(|s| s.trim_start_matches("minecraft:").to_string()),
            _ => None,
        };
        BlocksAttacks {
            delay_seconds: f(c, "block_delay_seconds", 0.0),
            disable_scale: f(c, "disable_cooldown_scale", 1.0),
            reductions,
            item_damage,
            bypassed_by: c.get("bypassed_by").map(DamageKind::holder_set),
            block_sound: sound("block_sound"),
            disabled_sound: sound("disabled_sound"),
        }
    }

    fn delay_ticks(&self) -> u64 {
        (self.delay_seconds * 20.0).round().max(0.0) as u64
    }

    /// `resolveBlockedDamage`: the sum over the reductions that face the source, at most
    /// the damage; None when nothing is blocked.
    fn resolve(&self, kind: DamageKind, dealt: f32, angle: f64) -> Option<f32> {
        let mut blocked = 0.0f32;
        for r in &self.reductions {
            if angle > ((std::f64::consts::PI / 180.0) as f32 * r.angle) as f64 {
                continue;
            }
            if r.types.as_ref().is_some_and(|t| !kind.is_in(t)) {
                continue;
            }
            blocked += (r.base + r.factor * dealt).clamp(0.0, dealt);
        }
        (blocked > 0.0).then(|| blocked.min(dealt))
    }

    /// `ItemDamageFunction.apply`.
    fn item_damage(&self, dealt: f32) -> i32 {
        let (threshold, base, factor) = self.item_damage;
        if dealt < threshold { 0 } else { (base + factor * dealt).floor() as i32 }
    }
}

/// `Weapon.disableBlockingForSeconds` of a weapon: axes 5, others 0, unless it says.
pub(super) fn disable_seconds(weapon: &ItemStack) -> f32 {
    if let Some(Tag::Compound(w)) = weapon.component("weapon") {
        return w.float("disable_blocking_for_seconds").unwrap_or(0.0) as f32;
    }
    let name = items::item(weapon.acts_as()).name;
    if name.ends_with("_axe") && !name.ends_with("pickaxe") { 5.0 } else { 0.0 }
}

impl Sim {
    /// `getItemBlockingWith`: the hand and stack a player blocks with, once in use for the
    /// block delay.
    fn blocking_with(&self, id: i32) -> Option<(u8, ItemStack, BlocksAttacks)> {
        let p = self.players.get(&id)?;
        let u = p.using.as_ref()?;
        let stack = if u.hand == 0 { p.inv.held().clone() } else { p.inv.slots[inventory::OFFHAND].clone() };
        if stack.id != u.item {
            return None;
        }
        let ba = BlocksAttacks::of(&stack)?;
        (self.turns().saturating_sub(u.start) >= ba.delay_ticks()).then_some((u.hand, stack, ba))
    }

    /// Whether a player is blocking now (`isBlocking`).
    pub(super) fn is_blocking(&self, id: i32) -> bool {
        self.blocking_with(id).is_some()
    }

    /// `LivingEntity.applyItemBlocking` for a player about to take `amount`: how much the
    /// item in use blocks (None: nothing), wearing it and, for a melee hit, letting the
    /// attacker's axe disable it.
    pub(super) fn apply_item_blocking(&mut self, id: i32, amount: f32, kind: DamageKind, attacker: Option<i32>, from: Option<DamageFrom>) -> Option<Blocked> {
        let (hand, stack, ba) = self.blocking_with(id)?;
        if ba.bypassed_by.as_ref().is_some_and(|b| kind.is_in(b)) {
            return None;
        }
        if from.is_some_and(|f| f.piercing) {
            return None;
        }
        let from = from.or_else(|| {
            let a = attacker?;
            let pos = self.entity_pos(a)?;
            Some(DamageFrom::at(pos, Some(a)))
        });
        let p = self.players.get(&id)?;
        let me = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let angle = match from {
            Some(f) => {
                let view = crate::game::mob::motion::view_vector(0.0, p.snap.pos.yaw);
                let (dx, dz) = (f.pos[0] - me[0], f.pos[2] - me[2]);
                let len = (dx * dx + dz * dz).sqrt();
                let (nx, nz) = if len < 1.0e-4 { (0.0, 0.0) } else { (dx / len, dz / len) };
                (nx * view[0] + nz * view[2]).acos()
            }
            None => std::f32::consts::PI as f64,
        };
        let sound = ba.block_sound.as_deref().and_then(static_sound);
        // No damage (a snowball or egg, whose weapons knock players back even so): blocked
        // if the shield faces it, at no cost.
        if amount <= 0.0 {
            return ba.resolve(kind, 1.0, angle).map(|_| Blocked { amount: 0.0, sound, broke: false, rests: 0 });
        }
        let blocked = ba.resolve(kind, amount, angle);
        if blocked.is_some_and(|b| !self.plugin_shield_block(id, &stack, b, kind, attacker)) {
            return None;
        }
        // `hurtBlockingItem`: a blow counts as a use of the shield, even one that came from behind.
        self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
        let p = self.players.get(&id)?;
        let wear = ba.item_damage(blocked.unwrap_or(0.0));
        let mut broke = false;
        if wear > 0 {
            let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
            if let Some(p) = self.players.get_mut(&id) {
                damage_item(p, slot, wear.min(u16::MAX as i32) as u16);
                broke = p.inv.slots[slot].is_empty();
            }
        }
        let mut rests = 0;
        if let (Some(b), Some(attacker)) = (blocked, from.and_then(|f| f.direct_living)) {
            if !kind.is_projectile() {
                rests = self.block_using_item(id, attacker, &stack, &ba, b >= amount);
            }
        }
        blocked.map(|amount| Blocked { amount, sound, broke, rests })
    }

    /// `Player.blockUsingItem`: a hit that got through pushes the defender (as vanilla's
    /// `blockedByItem` does), and an axe puts the shield on cooldown and lowers it:
    /// for how many ticks.
    fn block_using_item(&mut self, id: i32, attacker: i32, stack: &ItemStack, ba: &BlocksAttacks, fully: bool) -> i32 {
        let Some(apos) = self.entity_pos(attacker) else { return 0 };
        let Some(p) = self.players.get(&id) else { return 0 };
        let me = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        // `Hoglin.blockedByItem`, `Zoglin.blockedByItem`: a grown one tosses the defender
        // instead, shield or not; a baby does nothing.
        let hog = self.mobs.list.get(&attacker).filter(|m| m.t.is_a(crate::game::mob::types_gen::base::HOGLINBASE)).map(|m| (m.is_baby(), m.attr(crate::game::mob::types_gen::attr::ATTACK_KNOCKBACK)));
        let ravager = self.mobs.list.get(&attacker).is_some_and(|m| m.ty == crate::game::mob::types_gen::id::RAVAGER);
        match hog {
            // `Ravager.blockedByItem`: it may be stunned; the defender is nudged or flung.
            _ if ravager => {
                if let Some(v) = self.with_mob(attacker, |m, cx| crate::game::mob::kinds::ravager::blocked_by_shield(m, me, cx)).flatten() {
                    self.push_entity(id, v, true);
                }
            }
            Some((true, _)) => {}
            Some((false, power)) => {
                let t = crate::game::mob::Throw { power, from: [apos[0], apos[2]], angle: (fastrand::i32(0..21) - 10) as f32, h: fastrand::f32(), v: fastrand::f32() };
                self.throw_target(id, t);
            }
            None if !fully => self.knock_player(id, 0.5, me[0] - apos[0], me[2] - apos[2]),
            None => {}
        }
        let weapon = if let Some(a) = self.players.get(&attacker) {
            a.inv.held().clone()
        } else if let Some(m) = self.mobs.list.get(&attacker) {
            m.equipment[crate::game::mob::slot::MAINHAND].clone()
        } else {
            ItemStack::EMPTY
        };
        // `getSecondsToDisableBlocking`: a warden breaks through with its bare hands.
        let own = self.mobs.list.get(&attacker).map_or(0.0, |m| m.b.disables_blocking());
        let seconds = if own > 0.0 { own } else { disable_seconds(&weapon) } * ba.disable_scale;
        let ticks = if seconds > 0.0 { (seconds * 20.0).round() as i32 } else { 0 };
        if ticks <= 0 {
            return 0;
        }
        self.start_cooldown(id, &stack, ticks);
        self.cease_using(id);
        if let Some(s) = ba.disabled_sound.as_deref() {
            self.shield_sound(id, me, s, 0.8);
        }
        ticks
    }

    /// `BlocksAttacks.onBlocked`: the block sound in place of the hurt.
    pub(super) fn on_blocked(&mut self, id: i32, b: Blocked) {
        self.eng.last_block = Some((id, self.tick));
        let Some(p) = self.players.get(&id) else { return };
        let me = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        if let Some(s) = b.sound {
            self.shield_sound(id, me, s, 1.0);
        }
        self.broadcast(Event::Guarded { id, rests: b.rests.clamp(0, u16::MAX as i32) as u16 });
    }

    fn shield_sound(&self, id: i32, pos: [f64; 3], java: &str, volume: f32) {
        let Some(java) = static_sound(java) else { return };
        let pitch = 0.8 + fastrand::f32() * 0.4;
        self.broadcast_near(pos, 16.0, Event::Sound { java, bedrock: "", pos, volume, pitch });
        // BDS 1.26.71 (bedrock_diff script `rest`): the block sounds from the eyes, by nobody; a
        // shield put down breaks as the player's own sound.
        self.broadcast_near(pos, 16.0, match java {
            "item.shield.block" => Event::LevelSound { pos: [pos[0], pos[1] + 1.62, pos[2]], name: "item.shield.block", extra: -1, state: 0, entity: "" },
            _ => Event::PlayerSound { id, pos: [pos[0], pos[1] + 0.75, pos[2]], name: "break", extra: -1 },
        });
    }

    /// Where a player or mob stands.
    pub(super) fn entity_pos(&self, id: i32) -> Option<[f64; 3]> {
        if let Some(p) = self.players.get(&id) {
            return Some([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z]);
        }
        self.mobs.list.get(&id).map(|m| m.pos)
    }

    /// Bedrock players raise a shield by sneaking with it in either hand (main hand first)
    /// and lower it when they stand up, as Geyser turns it into Java's use and release. One
    /// who sits on something holds it up all the time (Mojang's Bedrock server, the
    /// `seatshield` script of tools/bedrock_diff).
    pub(super) fn bedrock_shield_sneak(&mut self, id: i32, sneaking: bool) {
        let Some(p) = self.players.get(&id) else { return };
        if !matches!(p.snap.edition, Edition::Bedrock) || p.dead || p.gamemode == 3 {
            return;
        }
        if sneaking || p.vehicle.is_some() {
            if p.using.is_some() || p.swinging.is_some_and(|(since, ticks)| self.tick < since + ticks.max(0) as u64) {
                return;
            }
            let main = p.inv.held();
            let off = &p.inv.slots[inventory::OFFHAND];
            let hand = if BlocksAttacks::of(main).is_some() && !self.on_cooldown(id, main) {
                0
            } else if BlocksAttacks::of(off).is_some() && !self.on_cooldown(id, off) {
                1
            } else {
                return;
            };
            let item = if hand == 0 { main.id } else { off.id };
            let tick = self.tick;
            let p = self.players.get_mut(&id).unwrap();
            p.using = Some(Using { hand, start: tick, item });
            self.broadcast(Event::Using { id, hand: Some(hand) });
        } else if self.shield_by_sneaking(id) {
            self.stop_using(id);
        }
    }

    /// Whether a Bedrock player holds a shield up.
    pub(super) fn shield_by_sneaking(&self, id: i32) -> bool {
        self.players.get(&id).filter(|p| p.snap.edition == Edition::Bedrock).is_some_and(|p| {
            p.using.as_ref().is_some_and(|u| {
                let s = if u.hand == 0 { p.inv.held() } else { &p.inv.slots[inventory::OFFHAND] };
                s.id == u.item && BlocksAttacks::of(s).is_some()
            })
        })
    }

    /// A Bedrock player's shield is down while an arm swings, and has to be raised anew (BDS
    /// 1.26.71, bedrock_diff script `lowered`): whoever hits or digs is open to blows.
    pub(super) fn swing_lowers_shield(&mut self, id: i32) {
        let now = self.tick;
        let Some(p) = self.players.get_mut(&id).filter(|p| p.snap.edition == Edition::Bedrock && !p.dead) else { return };
        // (A swing goes on through its first half, whatever comes.)
        if p.swinging.is_some_and(|(since, ticks)| (now - since) as i64 <= ticks as i64 / 2) {
            return;
        }
        let dig = p.effect_level(effect::HASTE).max(p.effect_level(effect::CONDUIT_POWER)) as i32;
        let ticks = super::arm::Motion::default().lasting(dig, p.effect_level(effect::MINING_FATIGUE) as i32).max(1);
        p.swinging = Some((now, ticks));
        if self.shield_by_sneaking(id) {
            self.stop_using(id);
        }
        self.broadcast(Event::ShieldDown { id, ticks: ticks as u16 });
    }
}
