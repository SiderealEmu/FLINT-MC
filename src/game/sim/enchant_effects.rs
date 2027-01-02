//! Enchantments that do something in the world: Thorns (`post_attack`), Frost Walker and
//! Soul Speed (`location_changed` and `tick`).

use super::*;
use crate::game::attribute as attr;
use crate::game::command_out::CmdEvent;
use crate::game::mob::Mob;
use crate::game::mob::kinds::sulfur_cube;
use crate::game::particle;

type P = [i32; 3];

/// What a player's boots last did.
#[derive(Default)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Boots {
    /// The block they were last looked at in (`lastPos`).
    at: Option<P>,
    /// Soul Speed runs at this level (0: it does not).
    pub soul_speed: u8,
}

impl Boots {
    /// Whether there is anything to them.
    pub fn runs(&self) -> bool {
        self.at.is_some() || self.soul_speed > 0
    }
}

fn block_of(pos: [f64; 3]) -> P {
    pos.map(|c| c.floor() as i32)
}

/// How far Frost Walker freezes water at a level (`radius` in its file).
fn frost_radius(level: u8) -> i32 {
    (2 + level as i32).min(16)
}

/// Kinds of damage after which vanilla runs `doPostAttackEffects`. (Thrown balls see to it
/// themselves: only those that do damage.)
#[allow(non_upper_case_globals)] // the kinds are named as vanilla names them
fn strikes(kind: DamageKind) -> bool {
    use crate::game::damage::kinds::*;
    matches!(kind, PlayerAttack | MaceSmash | Spear | MobAttack | MobAttackNoAggro | Sting | Arrow | Trident | MobProjectile | Spit | Fireball | WitherSkull | WindCharge)
}

/// The worn and held stacks of a mob that carry Thorns.
fn thorny(m: &Mob) -> impl Iterator<Item = (usize, u8)> + '_ {
    m.equipment.iter().enumerate().filter(|(_, s)| !s.is_empty()).map(|(i, s)| (i, s.enchantment("thorns"))).filter(|t| t.1 > 0)
}

/// The same for what flies and is no arrow or trident: nothing else happens between the hurt
/// and what data packs' enchantments do about it. (Blows see to it themselves.)
#[allow(non_upper_case_globals)] // the kinds are named as vanilla names them
fn thrown(kind: DamageKind) -> bool {
    use crate::game::damage::kinds::*;
    matches!(kind, MobProjectile | Spit | Fireball | UnattributedFireball | WitherSkull | WindCharge)
}

/// Whether a blow of this kind on a mob is worth an `Action::Struck`.
pub(crate) fn pricks(m: &Mob, d: &mob::Damage) -> bool {
    thrown(d.kind) && crate::game::enchant_fx::any() || d.attacker.is_some() && (strikes(d.kind) || d.direct == d.attacker) && thorny(m).next().is_some()
}

impl Sim {
    /// Whether an attacker holds something that says its blows are of this kind (the
    /// `damage_type` component), so that harm of the kind is taken for a blow.
    pub(super) fn weapon_says(&self, attacker: i32, kind: DamageKind) -> bool {
        let held = match self.players.get(&attacker) {
            Some(p) => p.inv.held(),
            None => match self.mobs.list.get(&attacker) {
                Some(m) => &m.equipment[mob::slot::MAINHAND],
                None => return false,
            },
        };
        held.component("damage_type").is_some() && held.blow_kind(None, DamageKind::Generic) == kind
    }

    /// Someone was hurt by a blow: Thorns on what they wear or hold strikes back.
    pub(super) fn struck(&mut self, victim: i32, d: &mob::Damage) {
        self.thorns(victim, d.attacker.filter(|a| strikes(d.kind) || self.weapon_says(*a, d.kind)));
        // (A wither skull's shooter gets health out of who it kills instead.)
        let gone = || self.players.get(&victim).map_or_else(|| self.mobs.list.get(&victim).is_none_or(|m| !m.alive()), |p| p.dead || p.health <= 0.0);
        if thrown(d.kind) && !(d.kind == DamageKind::WitherSkull && gone()) {
            self.post_attack(victim, d, None);
        }
    }

    /// `Guardian.hurtServer` begins with this: its spines prick whoever strikes it, before it is
    /// harmed itself (what functions run by that harm find).
    pub(super) fn spines(&mut self, id: i32, blow: &mob::Damage) {
        let Some(m) = self.mobs.list.get(&id).filter(|m| !m.removed && mob::kinds::guardian::pricks(m, blow.kind)) else { return };
        let (Some(by), pos) = (blow.direct, m.pos) else { return };
        if self.players.contains_key(&by) {
            self.eng.damage_from = Some(super::shield::DamageFrom::at(pos, Some(id)));
            self.hurt(by, 2.0, DamageKind::Thorns, Some(id), 0.0);
        } else if self.mobs.list.get(&by).is_some_and(|m| m.t.has(mob::types::MobType::LIVING)) {
            self.hurt_mob(by, 2.0, DamageKind::Thorns, Some(id));
        }
    }

    pub(super) fn thorns(&mut self, victim: i32, attacker: Option<i32>) {
        let Some(attacker) = attacker else { return };
        let list: Vec<(usize, u8)> = if let Some(p) = self.players.get(&victim) {
            [p.inv.selected, inventory::OFFHAND, inventory::FEET, inventory::LEGS, inventory::CHEST, inventory::HEAD]
                .into_iter()
                .map(|s| (s, p.inv.slots[s].enchantment("thorns")))
                .filter(|t| t.1 > 0)
                .collect()
        } else {
            self.mobs.list.get(&victim).map_or(Vec::new(), |m| thorny(m).collect())
        };
        for (slot, level) in list {
            if fastrand::f32() >= 0.15 * level as f32 {
                continue;
            }
            let amount = 1.0 + fastrand::f32() * 4.0;
            let hurt = if self.players.contains_key(&attacker) {
                self.hurt(attacker, amount, DamageKind::Thorns, Some(victim), 0.0)
            } else {
                self.hurt_mob(attacker, amount, DamageKind::Thorns, Some(victim))
            };
            let at = self.players.get(&attacker).map(|p| [p.snap.pos.x, p.snap.pos.y + 0.9, p.snap.pos.z]);
            if let Some(pos) = at.filter(|_| hurt) {
                // Java's clients make a hurt player's sound themselves.
                self.broadcast_near(pos, 16.0, Event::LevelSound { pos, name: "thorns", extra: -1, state: 0, entity: "" });
            }
            if let Some(p) = self.players.get_mut(&victim) {
                if p.survival_like() {
                    damage_item(p, slot, 2);
                }
            } else {
                self.wear_mob_item(victim, slot, 2);
            }
        }
    }

    /// Each tick of a player: the boots' enchantments when it got to another block, and what
    /// Soul Speed shows.
    pub(super) fn boots_tick(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        let boots = &p.inv.slots[inventory::FEET];
        let (frost, soul) = (boots.enchantment("frost_walker"), boots.enchantment("soul_speed"));
        let was = p.boots.soul_speed;
        if frost == 0 && soul == 0 || p.dead || p.gamemode == 3 {
            p.boots = Boots::default();
            if was > 0 {
                p.refresh_attrs();
            }
            return;
        }
        let pos = [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z];
        let here = block_of(pos);
        let moved = p.boots.at.replace(here) != Some(here);
        let (on_ground, riding) = (p.on_ground(), p.vehicle.is_some());
        let flying = p.is_flying() || p.fall_flying;
        if moved && frost > 0 && on_ground && !riding {
            self.freeze_disk(id, pos, frost_radius(frost));
        }
        if soul == 0 {
            return;
        }
        let on_soul = self.on_soul_blocks(pos);
        let Some(p) = self.players.get_mut(&id) else { return };
        if moved {
            let on = !riding && !flying && (on_soul || was > 0 && !on_ground);
            p.boots.soul_speed = if on { soul } else { 0 };
            if on_ground && on_soul && p.survival_like() && fastrand::f32() < 0.04 {
                damage_item(p, inventory::FEET, 1);
            }
        } else if was > 0 {
            p.boots.soul_speed = soul;
        }
        if p.boots.soul_speed != was {
            p.refresh_attrs();
        }
        let width = p.width();
        let v = if self.tick.saturating_sub(p.melee.known_tick) <= 1 { p.melee.known } else { [0.0; 3] };
        if p.age % 5 == 0 && on_ground && !flying && on_soul && v[0] * v[0] + v[2] * v[2] > 0.0 {
            let from = [pos[0] + (fastrand::f64() - 0.5) * width, pos[1] + 0.1, pos[2] + (fastrand::f64() - 0.5) * width];
            self.soul_puff(from, v);
        }
    }

    /// `spawn_particles` and `play_sound` of Soul Speed. Bedrock's game shows its own.
    fn soul_puff(&self, from: [f64; 3], v: [f64; 3]) {
        if let Some(soul) = particle::by_name("minecraft:soul").and_then(|ty| particle::parse(ty, None).ok()) {
            let ev = Arc::new(Event::Cmd(Arc::new(CmdEvent::Particle { particle: soul, force: false, pos: from, delta: [(v[0] * -0.2) as f32, 0.1, (v[2] * -0.2) as f32], speed: 1.0, count: 0 })));
            self.players.overhear(&ev);
            for o in self.players.values() {
                let q = o.snap.pos;
                if o.snap.edition == Edition::Java && (q.x - from[0]).powi(2) + (q.y - from[1]).powi(2) + (q.z - from[2]).powi(2) < 32.0 * 32.0 {
                    let _ = o.tx.send(ev.clone());
                }
            }
        }
        if fastrand::f32() < 0.35 {
            self.broadcast_near(from, 16.0, Event::Sound { java: "particle.soul_escape", bedrock: "", pos: from, volume: 0.6, pitch: 0.6 + fastrand::f32() * 0.4 });
        }
    }

    /// `movement_affected_by`: the block half a block under the feet is a soul block.
    fn on_soul_blocks(&self, pos: [f64; 3]) -> bool {
        let s = self.bs(block_of([pos[0], pos[1] - 0.500001f32 as f64, pos[2]]));
        tags().block("soul_speed_blocks").is_some_and(|t| t.contains(kind::block(s)))
    }

    /// The same for the boots of mobs, and for sulfur cubes with blue ice inside: a mob is on
    /// another block than in its last tick, and has not moved yet in this one (`baseTick`).
    pub(super) fn mob_boots(&mut self, id: i32) {
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        let boots = &m.equipment[mob::slot::FEET];
        let (frost, soul) = (boots.enchantment("frost_walker"), boots.enchantment("soul_speed"));
        let cold = sulfur_cube::freezes_water(m);
        m.boots_at = Some(block_of(m.pos));
        let (pos, afoot) = (m.pos, m.on_ground && m.vehicle.is_none());
        if afoot && (cold.is_some() || frost > 0) && self.rules.bool("mob_griefing") {
            for r in cold.into_iter().chain((frost > 0).then(|| frost_radius(frost))) {
                self.freeze_disk(id, pos, r);
            }
        }
        self.fx_cube(id);
        if soul <= 0 {
            return;
        }
        const ID: &str = "minecraft:enchantment.soul_speed/feet";
        let on_soul = self.on_soul_blocks(pos);
        let Some(m) = self.mobs.list.get_mut(&id) else { return };
        let was = m.attrs.modifier(attr::MOVEMENT_SPEED, ID).is_some();
        if m.vehicle.is_none() && (on_soul || was && !m.on_ground) {
            for (a, amount) in attr::soul_speed(soul) {
                m.attrs.set_equipment_modifier(a, ID, amount, 0);
            }
        } else if was {
            for (a, _) in attr::soul_speed(soul) {
                m.attrs.remove_modifier(a, ID);
            }
        }
        if on_soul && m.on_ground && m.rng.float() < 0.04 {
            self.wear_mob_item(id, mob::slot::FEET, 1);
        }
    }

    /// Wear on something a mob holds or wears.
    pub(super) fn wear_mob_item(&mut self, id: i32, slot: usize, amount: i32) {
        let env = self.mob_env();
        let scene = self.scene_now();
        let world = self.world.clone();
        let region = mob::view::Region::new(&world);
        let mut out = Vec::new();
        if let Some(m) = self.mobs.list.get_mut(&id) {
            let mut cx = env.cx(&region, &scene, &mut out);
            mob::combat::damage_item(m, &mut cx, slot, amount);
        }
        drop(scene);
        self.run_mob_actions(&env, &region, out);
    }
}
