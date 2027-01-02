//! Explosions and primed TNT, ported from vanilla 26.4.1 `ServerExplosion`,
//! `ServerLevel.explode`, `ExplosionDamageCalculator`, `PrimedTnt` and `TntBlock`.
//!
//! `Sim::explode` is the shared entry point: TNT, creepers (the mob framework's
//! `Action::Explode`), beds and respawn anchors all go through it. Rays (16×16×16 grid on the
//! cube's faces) pick the blocks, entities are hurt by how much of them the blast can see (both
//! in blast.rs), and the blocks break with explosion loot.

use super::blast::{self, Reached, Sight, rays, seen_percent, toll};
use super::item_motion::{AIR_DRAG, Room};
use super::update::*;
use super::*;
use crate::game::collide::Who;
use crate::game::mob::Damage;
use crate::game::mob::types::MobType;
use crate::game::mob::types_gen::{base, id as ty};
use crate::game::mob::view::{self, BlockView};

/// Primed TNT's width and height.
/// Primed TNT is 0.98 wide and high; vanilla holds that as a float, so the box and the
/// blast centre built from it carry the float's rounding.
pub(super) const TNT_SIZE: f64 = 0.98f32 as f64;

/// What a primed TNT entity carries (vanilla `PrimedTnt`).
#[derive(Clone)]
pub(super) struct Tnt {
    pub fuse: i32,
    pub power: f32,
    /// Who lit it (its explosion is theirs).
    pub owner: Option<Uuid>,
    /// The block it shows.
    pub state: u16,
    /// It came through a portal: its blast leaves nether portals alone.
    pub used_portal: bool,
}

/// `Level.ExplosionInteraction`: what the explosion may do to blocks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::game) enum Interaction {
    None,
    Block,
    Mob,
    Tnt,
    Trigger,
}

pub(in crate::game) use crate::game::Blast;

/// `Explosion.BlockInteraction`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Keep,
    Destroy,
    DestroyWithDecay,
    TriggerBlock,
}

/// A cube of places around the middle of a blast, with something about each of them. Everything a
/// blast looks at lies close by, and most of it is looked at many times.
struct Cube<T> {
    lo: P,
    side: i32,
    cells: Vec<T>,
}

impl<T: Copy + Default> Cube<T> {
    /// `reach` blocks to every side, and no more than makes sense for a blast of the usual
    /// kinds: what lies outside is looked up every time.
    fn new(center: [f64; 3], reach: f64) -> Cube<T> {
        let reach = (reach.ceil() as i32).clamp(1, 24);
        let side = 2 * reach + 1;
        Cube { lo: center.map(|c| (c.floor() as i32).saturating_sub(reach)), side, cells: vec![T::default(); (side * side * side) as usize] }
    }

    /// The number of a place, if it lies in the cube.
    #[inline(always)]
    fn at(&self, p: P) -> Option<usize> {
        let (x, y, z) = (p[0].wrapping_sub(self.lo[0]) as u32, p[1].wrapping_sub(self.lo[1]) as u32, p[2].wrapping_sub(self.lo[2]) as u32);
        let n = self.side as u32;
        (x < n && y < n && z < n).then(|| ((y * n + z) * n + x) as usize)
    }
}

/// The world as the blast sees it, read once per block.
struct Cache<'w> {
    view: view::Region<'w>,
    /// The state of a block and one more; none are the ones not read yet.
    seen: std::cell::RefCell<Cube<u16>>,
}

impl<'w> Cache<'w> {
    fn new(world: &'w World, center: [f64; 3], power: f32) -> Cache<'w> {
        Cache { view: view::Region::new(world), seen: std::cell::RefCell::new(Cube::new(center, power as f64 * 2.0 + 3.0)) }
    }
}

impl BlockView for Cache<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u16 {
        let mut seen = self.seen.borrow_mut();
        let Some(i) = seen.at([x, y, z]) else { return self.view.block(x, y, z) };
        match seen.cells[i] {
            0 => {
                let state = self.view.block(x, y, z);
                seen.cells[i] = state.wrapping_add(1);
                state
            }
            known => known - 1,
        }
    }
    fn loaded(&self, x: i32, z: i32) -> bool {
        self.view.loaded(x, z)
    }
    fn light(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        self.view.light(x, y, z)
    }
    fn height(&self, kind: usize, x: i32, z: i32) -> i32 {
        self.view.height(kind, x, z)
    }
    fn border(&self) -> crate::world::border::Edges {
        self.view.border()
    }
}

/// What sets an explosion apart from a plain one (`explode_ext`).
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::game) struct Special {
    /// The damage type instead of (player) explosion.
    pub damage: Option<DamageKind>,
    /// A block that resists like water (a respawn anchor's spot when water is next to it).
    pub water_at: Option<P>,
    /// The damage calculator, particles and sound (wind charges').
    pub blast: Blast,
    /// A blue wither skull's blast: blocks a wither can break resist at most 0.8
    /// (`WitherSkull.getBlockExplosionResistance`).
    pub wither: bool,
    /// A primed TNT minecart's blast: rails and the blocks they lie on stay, and take
    /// nothing from the blast (`MinecartTNT.getBlockExplosionResistance`,
    /// `shouldBlockExplode`).
    pub rails_safe: bool,
    /// TNT that came through a portal: nether portal blocks stay and take nothing from the
    /// blast (`PrimedTnt.USED_PORTAL_DAMAGE_CALCULATOR`).
    pub portals_safe: bool,
    /// The exploding entity stood in water (asked of a source that is gone by the time it
    /// goes off, like primed TNT): what hangs on walls sits the blast out.
    pub source_in_water: bool,
    /// The exploding entity makes no sounds (asked of a source that is out of the lists).
    pub silent: bool,
}

impl Special {
    /// Whether all that is around counts as what it is, as for nearly every blast.
    fn is_plain(&self) -> bool {
        self.water_at.is_none() && !self.wither && !self.rails_safe && !self.portals_safe && self.blast.immune().is_none()
    }
}

/// An entity the blast can reach.
enum Target {
    Player(i32),
    Mob(i32),
    Simple(i32),
}

impl Target {
}

/// `ExplosionDamageCalculator.getBlockExplosionResistance`: none for air without fluid.
pub(super) fn resistance(state: u16) -> Option<f32> {
    let info = registry().info(state);
    let fl = crate::game::fluid::of(state);
    if info.has(flag::AIR) && fl.is_empty() {
        return None;
    }
    let block = crate::data::items::block_extra(kind::block(state)).blast_resistance;
    Some(if fl.is_empty() { block } else { block.max(100.0) })
}

fn in_world(dim: crate::world::dim::Dim, p: P) -> bool {
    dim.contains_y(p[1]) && p[0].abs() < 30_000_000 && p[2].abs() < 30_000_000
}

/// The damage source of an explosion: its own, or the usual one (`damageSources.explosion`),
/// blamed on whoever caused it.
fn blast_damage(own: Option<DamageKind>, by: Option<i32>) -> Damage {
    let usual = if by.is_some() { DamageKind::PlayerExplosion } else { DamageKind::Explosion };
    Damage { attacker: by, ..Damage::of(own.unwrap_or(usual)) }
}

/// `PrimedTnt.getRandomShortFuse`.
fn short_fuse(fuse: i32) -> i32 {
    fastrand::i32(0..(fuse / 4).max(1)) + fuse / 8
}

impl Sim {
    /// `Level.explode`: an explosion of `power` at `center`. `source` is the exploding entity
    /// (kept out of the blast), `by` the one who caused it (the damage is theirs).
    pub(in crate::game) fn explode(&mut self, center: [f64; 3], power: f32, fire: bool, interaction: Interaction, source: Option<i32>, by: Option<i32>) {
        self.explode_ext(center, power, fire, interaction, source, by, Special::default());
    }

    /// `Level.explode` with a damage calculator, particles and sound other than the default
    /// (wind charges).
    #[allow(clippy::too_many_arguments)]
    pub(in crate::game) fn explode_as(&mut self, center: [f64; 3], power: f32, fire: bool, interaction: Interaction, source: Option<i32>, by: Option<i32>, blast: Blast) {
        self.explode_ext(center, power, fire, interaction, source, by, Special { blast, ..Special::default() });
    }

    /// `Level.explode` with a damage source of its own (beds and respawn anchors: "bad
    /// respawn point") and, for a respawn anchor next to water, water's blast resistance at
    /// one block (the anchor's `ExplosionDamageCalculator`), or a blast of another kind.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::game) fn explode_ext(&mut self, center: [f64; 3], power: f32, fire: bool, interaction: Interaction, source: Option<i32>, by: Option<i32>, special: Special) {
        let behind = self.plugins.behind;
        if let Some(who) = by.or(source) {
            self.plugins.behind = crate::plugin::Behind::who(who);
        }
        self.plugins_may_look(|s| s.explode_now(center, power, fire, interaction, source, by, special));
        self.plugins.behind = behind;
    }

    #[allow(clippy::too_many_arguments)]
    fn explode_now(&mut self, center: [f64; 3], power: f32, fire: bool, interaction: Interaction, source: Option<i32>, by: Option<i32>, special: Special) {
        // Plugins may stop the explosion, or keep it from breaking blocks.
        let Some((interaction, fire)) = self.plugin_explode(center, power, source, interaction, fire) else { return };
        self.reach_doer(by);
        let noted = self.blast_noted(source, by, interaction == Interaction::Tnt);
        // `ServerExplosion.explode`: the blast is heard first.
        self.game_event(GameEvent::Explode, center, GameCtx::maybe(source));
        let blast = special.blast;
        let decay = |rule: &str| if self.rules.bool(rule) { Mode::DestroyWithDecay } else { Mode::Destroy };
        let mode = match interaction {
            Interaction::None => Mode::Keep,
            Interaction::Block => decay("block_explosion_drop_decay"),
            Interaction::Mob if self.rules.bool("mob_griefing") => decay("mob_explosion_drop_decay"),
            Interaction::Mob => Mode::Keep,
            Interaction::Tnt => decay("tnt_explosion_drop_decay"),
            Interaction::Trigger => Mode::TriggerBlock,
        };
        // `BeehiveBlock.getDrops`: TNT, creepers and withers (and their skulls) drive the bees
        // out of a hive they blow up.
        let drives_bees_out = match interaction {
            Interaction::Tnt => true,
            Interaction::Mob => source.and_then(|id| self.mobs.list.get(&id)).is_some_and(|m| matches!(m.ty, ty::CREEPER | ty::WITHER | ty::WITHER_SKULL)),
            _ => false,
        };
        let world = self.world.clone();
        let cache = Cache::new(&world, center, power);
        // An enchantment's blast that is to leave blocks alone finds none, not even to set
        // on fire (`SimpleExplosionDamageCalculator.shouldBlockExplode`).
        let sight = Sight::around(&world, center, power).map(Arc::new);
        let changes = world.block_changes();
        let none = matches!(blast, Blast::Own(..)) && interaction == Interaction::None;
        let mut dice = fastrand::Rng::new();
        // (Where there is one after the other, other cores walk the rays meanwhile.)
        let rays = sight.as_ref().filter(|_| !none && special.is_plain()).and_then(|s| self.eng.blasts.begin(&world, s, center, power, &mut dice));
        let reached = if none || rays.is_some() { Reached::default() } else { places_reached(&cache, sight.as_deref(), center, power, &special, &mut dice) };
        self.explosion_hurt_entities(&cache, sight, center, power, mode, source, by, special.damage, blast, special.source_in_water);
        let reached = rays.map_or(reached, |r| r.finish());
        drop(cache);
        if mode == Mode::TriggerBlock {
            // `canTriggerBlocks`: a breeze's charges need mob griefing.
            if blast != Blast::BreezeWindCharge || self.rules.bool("mob_griefing") {
                let mut order = reached.all();
                fastrand::shuffle(&mut order);
                for p in order {
                    self.trigger_block(p);
                }
            }
        } else if mode != Mode::Keep {
            self.explosion_break_blocks(&reached, changes, power, mode, source, by, special.damage, drives_bees_out);
        }
        if fire {
            for p in reached.all() {
                if fastrand::i32(0..3) == 0 && registry().info(self.bs(p)).has(flag::AIR) && crate::data::behavior::solid_render(self.bs(rel(p, DOWN))) {
                    let s = self.fire_state_at(p);
                    self.set_and_update(p, s);
                }
            }
        }
        // (The blocks go out with all others that change in this tick, as vanilla's do: of a thousand TNT
        // a hundred blow up in one tick, and each told of its own would be told of the same rock again.)
        let small = power < 2.0 || mode == Mode::Keep;
        // (`Level.explode`: a silent source's blast makes no sound.)
        let silent = special.silent || source.is_some_and(|id| self.is_silent(id));
        let ev = Event::Explosion { center, radius: power, blocks: reached.many as i32, small, blast, silent };
        // (To the level's players: whose body is gone is none of them.)
        let ev = Arc::new(ev);
        self.players.overhear(&ev);
        // (Who has their sounds shaped is told of the bang by itself, for plugins to hear of it.)
        let bang = (!silent && self.players.values().any(|p| p.tx.is_sifted())).then(|| plugin_sounds::bang(center, blast)).flatten();
        let apart = bang.map(|sound| (Arc::new(Event::Explosion { center, radius: power, blocks: reached.many as i32, small, blast, silent: true }), Arc::new(sound)));
        for p in self.players.values().filter(|p| !p.body_gone()) {
            let d = [p.snap.pos.x - center[0], p.snap.pos.y - center[1], p.snap.pos.z - center[2]];
            // (Mojang's server tells everybody who has the land: pillars of the End from 72 blocks.)
            let far = if p.snap.edition == Edition::Bedrock { 256.0 * 256.0 } else { 4096.0 };
            if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < far {
                let _ = match apart.as_ref().filter(|_| p.tx.is_sifted()) {
                    None => p.tx.send(ev.clone()),
                    Some((blast, sound)) => p.tx.send(blast.clone()).and_then(|()| p.tx.send(sound.clone())),
                };
            }
        }
        self.noted_back(noted);
    }

    /// `Entity.isSilent`.
    fn is_silent(&self, id: i32) -> bool {
        let light = || self.entities.get(&id).and_then(|e| e.more.as_ref()).is_some_and(|m| m.look.silent);
        self.mobs.list.get(&id).map_or_else(light, |m| m.silent)
    }

    /// `ServerExplosion.hurtEntities`.
    #[allow(clippy::too_many_arguments)]
    fn explosion_hurt_entities(&mut self, cache: &Cache, sight: Option<Arc<Sight>>, center: [f64; 3], power: f32, mode: Mode, source: Option<i32>, by: Option<i32>, damage: Option<DamageKind>, blast: Blast, source_in_water: bool) {
        if power < 1e-5 {
            return;
        }
        let griefing = self.rules.bool("mob_griefing");
        // `shouldAffectBlocklikeEntities`: items, orbs... sit out blasts that keep blocks
        // when mobs may not grief.
        // Wind charges never touch them.
        let blocklike = (griefing || matches!(mode, Mode::Destroy | Mode::DestroyWithDecay)) && !matches!(blast, Blast::WindCharge | Blast::BreezeWindCharge);
        // `ItemEntity.hurtServer`, `VehicleEntity.ignoreExplosion`: what mobs blow up leaves
        // items, boats and minecarts alone without griefing.
        let spares_things = !griefing && by.and_then(|b| self.mobs.list.get(&b)).is_some_and(|m| m.t.is_a(base::MOB));
        // `Entity.doTeamsAllowDamage`: the team what blew up is on, if it spares its own.
        let sparing_team = source.and_then(|s| self.entity_team(s)).filter(|t| !t.friendly_fire).map(|t| t.name.clone());
        let r2 = power as f64 * 2.0;
        let area = physics::Aabb { min: [(center[0] - r2 - 1.0).floor(), (center[1] - r2 - 1.0).floor(), (center[2] - r2 - 1.0).floor()], max: [(center[0] + r2 + 1.0).floor(), (center[1] + r2 + 1.0).floor(), (center[2] + r2 + 1.0).floor()] };
        let mut found: Vec<Target> = Vec::new();
        // Around all of them.
        let mut bodies = physics::Aabb { min: center, max: center };
        let mut holds = |b: physics::Aabb| (0..3).for_each(|a| (bodies.min[a], bodies.max[a]) = (bodies.min[a].min(b.min[a]), bodies.max[a].max(b.max[a])));
        // `BlockAttachedEntity.ignoreExplosion`: item frames, paintings and leash knots sit out
        // blasts that leave block-like things alone and blasts whose source is in water.
        let spares_hanging = !blocklike || source_in_water || source.is_some_and(|s| self.entity_in_water(s));
        for id in self.ents_in_blast(&area, center, r2) {
            if Some(id) == source {
                continue;
            }
            if let Some(p) = self.players.get(&id) {
                if p.gamemode != 3 && !p.body_gone() {
                    found.push(Target::Player(id));
                    holds(p.bb());
                }
                continue;
            }
            if let Some(e) = self.entities.get(&id) {
                if blocklike || !matches!(e.body, Body::Item { .. }) {
                    found.push(Target::Simple(id));
                    holds(e.bb());
                }
                continue;
            }
            let Some(m) = self.mobs.list.get(&id) else { continue };
            if m.b.ignores_explosions(m) || spares_hanging && m.t.is_a(base::BLOCKATTACHEDENTITY) || spares_things && m.t.is_a(base::VEHICLEENTITY) {
                continue;
            }
            // `ArmorStand.ignoreExplosion`: an invisible stand sits out every blast, and any
            // stand the blasts that leave block-like things alone.
            if m.ty == mob::types_gen::id::ARMOR_STAND && (!blocklike || mob::decor::stand::is_invisible(m)) {
                continue;
            }
            found.push(Target::Mob(id));
            holds(m.bb());
        }
        if found.is_empty() {
            return;
        }
        let sight = sight.unwrap_or_else(|| Arc::new(Sight::new(cache.view.world(), center, &bodies)));
        let kind = blast_damage(damage, by).kind;
        for t in found {
            // Where it is by now: a boat that broke has let go of who sat in it. (Feet, box, and
            // the point it is pushed from: lit TNT's feet, the eyes of all others.)
            let there = match t {
                Target::Player(id) => self.players.get(&id).map(|p| (p.feet(), p.bb(), p.eye())),
                Target::Simple(id) => self.entities.get(&id).map(|e| {
                    let from = if matches!(e.body, Body::Tnt(_)) { e.pos } else { [e.pos[0], e.pos[1] + e.eye_height(), e.pos[2]] };
                    (e.pos, e.bb(), from)
                }),
                Target::Mob(id) => self.mobs.list.get(&id).map(|m| (m.pos, m.bb(), [m.pos[0], m.pos[1] + m.eye_height(), m.pos[2]])),
            };
            let Some((pos, bb, from)) = there else { continue };
            let d = (pos[0] - center[0]).powi(2) + (pos[1] - center[1]).powi(2) + (pos[2] - center[2]).powi(2);
            let dist = d.sqrt() / r2;
            if dist > 1.0 {
                continue;
            }
            let dir = {
                let v = [from[0] - center[0], from[1] - center[1], from[2] - center[2]];
                let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                if l < 1e-4 { [0.0; 3] } else { [v[0] / l, v[1] / l, v[2] / l] }
            };
            let mate = |id: i32| sparing_team.is_some() && self.team_of(id) == sparing_team;
            let damages = blast.damages_entities() && !matches!(t, Target::Player(id) | Target::Mob(id) if mate(id));
            // (Powder snow hides a falling block, or who walks on it.)
            let who = match t {
                Target::Player(id) => self.players.get(&id).map(Who::player),
                Target::Simple(id) => self.entities.get(&id).map(|e| e.who()),
                Target::Mob(id) => self.mobs.list.get(&id).map(|m| Who::mob(m)),
            };
            let exposure = seen_percent(cache, &sight, &who.unwrap_or(Who::NONE), center, &bb);
            // `getEntityDamageAmount`.
            let pw = (1.0 - dist) * exposure as f64;
            let damage = if damages { ((pw * pw + pw) / 2.0 * 7.0 * r2 + 1.0) as f32 } else { 0.0 };
            let push = (1.0 - dist) * exposure as f64 * blast.knockback() as f64;
            match t {
                Target::Player(id) => {
                    if damages && damage > 0.0 {
                        // A shield faces the blast, not whoever lit it.
                        self.eng.damage_from = Some(super::shield::DamageFrom { shot: source, blast: kind == DamageKind::Explosion, ..super::shield::DamageFrom::at(center, None) });
                        source.inspect(|&s| self.note_direct_of(s)); // the death message's blast source
                        self.hurt(id, damage, kind, by, 0.0);
                    }
                    // (The dead are thrown about as well.)
                    let Some(p) = self.players.get(&id) else { continue };
                    let resist = p.attr(super::attribute::EXPLOSION_KNOCKBACK_RESISTANCE);
                    // `SimpleExplosionDamageCalculator.getKnockbackMultiplier`: not who flies.
                    let k = if blast != Blast::Normal && p.is_flying() { 0.0 } else { push * (1.0 - resist) };
                    let v = [dir[0] * k, dir[1] * k, dir[2] * k];
                    // `Player.isPushedByExplosions`: not who sits on something, nor who flies
                    // in creative.
                    let goes = p.vehicle.is_none() && !(p.gamemode == 1 && p.is_flying()) && self.plugin_push(id, v, center);
                    let Some(p) = self.players.get_mut(&id) else { continue };
                    if goes {
                        p.pushed(v);
                        p.send(Event::Impulse(v));
                    }
                    // `ServerPlayer.onExplosionHit`: a wind charge's blast spares the fall that
                    // follows from above where it hit (`setIgnoreFallDamageFromCurrentImpulse`).
                    if blast == Blast::WindCharge {
                        p.impulse_at = Some(p.feet());
                        p.impulse_grace = p.impulse_grace.max(40);
                    } else {
                        p.impulse_grace = 0;
                    }
                    self.adv_explosion_later(id, source);
                }
                Target::Mob(id) => {
                    // Every entity takes the hit (`hurtServer`); those that aren't living
                    // decide for themselves (end crystals blow up, projectiles shrug it off).
                    if damages {
                        // (A bed or an anchor is a place, not a thing.)
                        let pos = (kind == DamageKind::BadRespawnPoint).then_some(center);
                        self.hurt_mob_with(id, damage, Damage { attacker: by, direct: source, pos, ..Damage::of(kind) });
                    }
                    // A fireball or wind charge caught in a blast belongs to who caused it.
                    if self.mobs.list.get(&id).is_some_and(|m| m.tagged("redirectable_projectile")) {
                        let owner = by.and_then(|b| match self.players.get(&b) {
                            Some(p) => Some((b, p.snap.uuid, true)),
                            None => self.mobs.list.get(&b).map(|m| (b, m.uuid, false)),
                        });
                        if let Some(m) = self.mobs.list.get_mut(&id) {
                            mob::projectile::set_owner(m, owner);
                        }
                    }
                    let push = [dir[0] * push, dir[1] * push, dir[2] * push];
                    if !self.plugin_push(id, push, center) {
                        continue;
                    }
                    // `Entity.push` on something hanging on a wall knocks it off.
                    if push != [0.0; 3] && self.knock_off_hanging(id) {
                        continue;
                    }
                    // `Creaking.push`: not one that stands still.
                    if self.mobs.list.get(&id).is_some_and(|m| m.b.frozen(m)) {
                        continue;
                    }
                    self.push_from_explosion(id, push);
                }
                Target::Simple(id) => {
                    // (`entity_hurt` knows what takes harm: items and orbs, not falling blocks. Nor lit TNT,
                    // of which there may be hundreds.)
                    let harmed = damages && match self.entities.get(&id).map(|e| &e.body) {
                        Some(Body::Item { .. }) => !spares_things,
                        Some(Body::Tnt(_)) => false,
                        _ => true,
                    };
                    if harmed {
                        self.entity_hurt(id, kind, damage, None);
                    }
                    let push = [dir[0] * push, dir[1] * push, dir[2] * push];
                    if !self.plugin_push(id, push, center) {
                        continue;
                    }
                    let Some(e) = self.entities.still_one(id) else { continue };
                    e.vel = [e.vel[0] + push[0], e.vel[1] + push[1], e.vel[2] + push[2]];
                    e.told.due = true;
                }
            }
        }
    }

    /// `Entity.pushFromExplosion` of a mob, a vehicle and the like. Who rides is not pushed, and
    /// what a player steers is pushed by the player's own client.
    fn push_from_explosion(&mut self, id: i32, push: [f64; 3]) {
        use mob::types_gen::id as ty;
        let Some(m) = self.mobs.list.get(&id).filter(|m| m.vehicle.is_none()) else { return };
        // `AbstractArrow.push`, `AbstractWindCharge.push`: nothing moves a stuck arrow or a
        // wind charge.
        if matches!(m.ty, ty::WIND_CHARGE | ty::BREEZE_WIND_CHARGE) || mob::projectile::proj(m).is_some_and(|p| p.in_ground) {
            return;
        }
        let k = if m.t.has(MobType::LIVING) { 1.0 - m.attr(super::attribute::EXPLOSION_KNOCKBACK_RESISTANCE) } else { 1.0 };
        let push = push.map(|p| p * k);
        let vel = [m.vel[0] + push[0], m.vel[1] + push[1], m.vel[2] + push[2]];
        match m.controller.filter(|_| !m.controlled_by_mob).and_then(|p| self.players.get(&p)) {
            Some(p) => p.send(Event::MountImpulse { id, push, vel }),
            // (`Entity.push`: told with where it is, and not again as a hit's motion is.)
            None => {
                // (`Shulker.setDeltaMovement` does nothing.)
                if let Some(m) = self.mobs.list.get_mut(&id).filter(|m| m.ty != ty::SHULKER) {
                    (m.vel, m.tracker.force) = (vel, true);
                }
            }
        }
    }

    /// `ServerExplosion.interactWithBlocks`: in random order each block breaks with
    /// explosion loot (merged into stacks of up to 16 per spot), TNT lights. `changes`: how many blocks had
    /// been changed when it was looked at what is there.
    #[allow(clippy::too_many_arguments)]
    fn explosion_break_blocks(&mut self, reached: &Reached, mut changes: u64, power: f32, mode: Mode, source: Option<i32>, by: Option<i32>, damage: Option<DamageKind>, drives_bees_out: bool) {
        // Plugins may keep some of the blocks (they are asked here, once, before the drops).
        let (blocks, cause) = self.plugin_blast_blocks(&reached.places);
        let mut order = blocks.into_owned();
        fastrand::shuffle(&mut order);
        let radius = (mode == Mode::DestroyWithDecay).then_some(power);
        let mut stacks: Vec<(P, ItemStack)> = Vec::new();
        // `getIndirectSourceEntity`: a player's own blast, TNT or shot brings experience out of ores. Crystals
        // and carts with TNT are nobody's.
        let nobodys = source.and_then(|s| self.mobs.list.get(&s)).is_some_and(|m| matches!(m.ty, ty::END_CRYSTAL | ty::TNT_MINECART));
        let players = !nobodys && by.is_some_and(|b| self.players.contains_key(&b));
        let mut next = 0;
        loop {
            // Hardly ever does something come to where nothing was, since then or while the others break. It is
            // one more of them, whose turn is as likely to have been already as in any other order.
            let now = self.world.block_changes();
            if now != changes {
                let there = |p: &P| reached.takes(*p) && self.bs(*p) != ids::AIR && !reached.places.contains(p);
                let new: Vec<P> = match self.world.blocks_changed_since(changes) {
                    Some(new) => new.filter(there).collect(),
                    None => reached.all().into_iter().filter(there).collect(),
                };
                for p in new {
                    let turn = fastrand::usize(0..=order.len());
                    if turn >= next && !order.contains(&p) {
                        order.insert(turn, p);
                    }
                }
                changes = now;
            }
            let Some(&p) = order.get(next) else { break };
            next += 1;
            let p = self.first_place(p);
            let state = self.bs(p);
            if registry().info(state).has(flag::AIR) {
                continue;
            }
            let tnt = kind::of(state) == Kind::Tnt;
            self.creaking_heart_broken(p, state, blast_damage(damage, by));
            let mut be = if registry().info(state).has(flag::BLOCK_ENTITY) { self.take_block_entity(p) } else { None };
            if !tnt {
                let items = self.block_loot(state, p, source, ItemStack::EMPTY, radius, None);
                let xp = if players { super::ore_xp(registry().block_of(state).name) } else { 0 };
                let (items, xp) = self.plugin_block_drops(None, p, state, items, xp, false);
                self.pop_experience(p, xp);
                for mut s in items {
                    // `addOrAppendStack`.
                    for (_, c) in stacks.iter_mut() {
                        if s.is_empty() {
                            break;
                        }
                        if c.stacks_with(&s) && c.count < 16 {
                            let n = (16 - c.count).min(s.count);
                            c.count += n;
                            s.count -= n;
                        }
                    }
                    if !s.is_empty() {
                        stacks.push((p, s));
                    }
                }
            }
            if let Some(be) = &mut be {
                self.spill_block_entity(p, state, be);
            }
            // `spawnAfterBreak` (silverfish leave infested blocks).
            if !tnt {
                self.infested_broken(p, state, None);
            }
            if drives_bees_out
                && super::hives::is_hive(state)
                && let Some(be) = &be
            {
                self.empty_broken_hive(p, state, be, None);
            }
            self.set_block_flags(p, ids::AIR, fl::ALL | fl::HELD_IS_OUT);
            if super::hives::is_hive(state) {
                self.anger_nearby_bees(p);
            }
            // `TntBlock.wasExploded`: a short fuse.
            if tnt && self.rules.bool("tnt_explodes") {
                self.spawn_primed_tnt([p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5], by, Some(short_fuse(80)));
            }
        }
        for (p, s) in stacks {
            self.pop_resource(p[0], p[1], p[2], s);
        }
        self.plugins.cause = cause;
    }

    /// `TntBlock.prime`: TNT at `p` lights (the caller removes the block). False when the
    /// game rule keeps TNT from exploding, or a plugin the block where it is.
    pub(super) fn prime_tnt(&mut self, p: P, by: Option<i32>) -> bool {
        if !self.rules.bool("tnt_explodes") {
            return false;
        }
        let state = self.bs(p);
        if kind::of(state) == Kind::Tnt && self.plugins.wants(crate::plugin::Ev::BlockChange) && !self.plugin_block_destroy(p, state) {
            return false;
        }
        let pos = [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5];
        self.spawn_primed_tnt(pos, by, None);
        self.tnt_hiss(pos, pos);
        self.game_event_at(GameEvent::PrimeFuse, p, GameCtx::maybe(by));
        true
    }

    /// TNT is lit at `pos`: Bedrock players hear it by level event 1005, at `bedrock`.
    pub(super) fn tnt_hiss(&self, pos: [f64; 3], bedrock: [f64; 3]) {
        self.broadcast_near(pos, 16.0, Event::Sound { java: "entity.tnt.primed", bedrock: "", pos, volume: 1.0, pitch: 1.0 });
        self.broadcast_near(pos, 16.0, Event::BedrockLevelEvent { pos: bedrock.map(|v| v as f32), id: 1005, data: 0 });
    }

    /// A primed TNT entity (vanilla `new PrimedTnt`: a small random hop, 80 ticks of fuse).
    pub(super) fn spawn_primed_tnt(&mut self, pos: [f64; 3], by: Option<i32>, fuse: Option<i32>) -> i32 {
        let rot = fastrand::f64() * std::f64::consts::TAU;
        let vel = [-rot.sin() * 0.02, 0.2f32 as f64, -rot.cos() * 0.02];
        let by = by.and_then(|id| self.uuid_and_name(id).map(|p| p.0).or_else(|| self.mob(id).map(|m| m.uuid)));
        let t = Tnt { fuse: fuse.unwrap_or(80), power: 4.0, owner: by, state: registry().block("tnt").map_or(0, |b| b.default), used_portal: false };
        self.spawn_entity(pos, vel, Body::Tnt(Box::new(t)))
    }

    /// `PrimedTnt.tick`.
    pub(super) fn tick_tnt(&mut self, id: i32, room: &mut Room) {
        let fast_lava = self.fast_lava();
        let Some(e) = self.entities.get_mut(&id) else { return };
        e.vel[1] -= e.gravity();
        let old = e.pos;
        if self.light_move(id, old, room).is_none() {
            return;
        }
        let Some(e) = self.entities.get_mut(&id) else { return };
        for v in &mut e.vel {
            *v *= AIR_DRAG as f64;
        }
        if e.on_ground {
            e.vel = [e.vel[0] * 0.7, e.vel[1] * -0.5, e.vel[2] * 0.7];
        }
        // `isInWater` as its last tick left it, for the blast (item frames and paintings
        // sit out the blast of TNT in water).
        let in_water = e.wet.in_water();
        let Body::Tnt(t) = &mut e.body else { return };
        t.fuse -= 1;
        if t.fuse <= 0 {
            let (pos, power, portals_safe) = (e.pos, t.power, t.used_portal);
            let owner = self.tnt_owner(id);
            self.plugin_fuse_out(id);
            self.broadcast(Event::EntitiesRemoved(vec![id]));
            if let Some(e) = self.entities.get_mut(&id) {
                e.gone = true;
            }
            if self.rules.bool("tnt_explodes") {
                // `getY(0.0625)`: a sixteenth of the way up the box.
                self.explode_ext([pos[0], pos[1] + TNT_SIZE * 0.0625, pos[2]], power, false, Interaction::Tnt, Some(id), owner, Special { source_in_water: in_water, portals_safe, ..Special::default() });
            }
            // (What it blows up may ask what did it.)
            self.remove_light(id);
            return;
        }
        // Currents push it. (It never splashes: its `firstTick` does not end.)
        e.update_fluids(&room.v, room.currents, true, fast_lava);
    }

    /// Flint and steel or a fire charge used on TNT (`TntBlock.useItemOn`): it lights and
    /// the block goes. False when the item isn't one of those.
    pub(super) fn light_tnt_with_item(&mut self, id: i32, slot: usize, p: P, state: u16) -> bool {
        let Some(pl) = self.players.get(&id) else { return false };
        let stack = pl.inv.slots[slot].clone();
        let class = stack.info().class;
        if kind::of(state) != Kind::Tnt || !matches!(class, "FlintAndSteelItem" | "FireChargeItem") {
            return false;
        }
        // `TntBlock.prime`: adventure players light it with what may break it.
        if self.rules.bool("tnt_explodes") && !self.may_light_tnt(id, &stack, p) {
            self.swing(id);
            return true;
        }
        if !self.prime_tnt(p, Some(id)) {
            if self.rules.bool("tnt_explodes") {
                // (A plugin keeps the block as it is.)
                self.swing(id);
                return true;
            }
            // The use passes on (flint and steel then lights the face) with a notice.
            if let Some(pl) = self.players.get(&id) {
                pl.send(Event::Message { text: Arc::new(crate::text::Text::tr("block.minecraft.tnt.disabled", vec![])), overlay: true });
            }
            return false;
        }
        self.set_block_flags(p, ids::AIR, fl::ALL | fl::IMMEDIATE);
        let pos = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
        // (Mojang's Bedrock server lets only the fuse be heard with flint and steel.)
        let (java, pitch) = if class == "FlintAndSteelItem" {
            ("item.flintandsteel.use", fastrand::f32() * 0.4 + 0.8)
        } else {
            self.fire_charge_heard(p);
            ("item.firecharge.use", (fastrand::f32() - fastrand::f32()) * 0.2 + 1.0)
        };
        self.broadcast_near(pos, 16.0, Event::Sound { java, bedrock: "", pos, volume: 1.0, pitch });
        if class == "FlintAndSteelItem" {
            self.tool_wears(id, slot, 1);
        } else {
            self.consume_one(id, slot);
        }
        self.award_item_stat(id, crate::game::stats::USED, stack.id, 1);
        self.swing(id);
        true
    }
}

/// What a block does to the rays of a blast.
#[derive(Clone, Copy, Default)]
struct Toll {
    /// What a step in it takes from a ray.
    cost: f32,
    kind: TollKind,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum TollKind {
    /// Not looked at yet.
    #[default]
    Unknown,
    /// Rays that get through take it with them.
    Goes,
    /// They have.
    Gone,
    /// It stays whatever happens.
    Stays,
}

/// `ServerExplosion.calculateExplodedPositions`. `sight`: what is around, if it has been looked at.
fn places_reached(v: &Cache, sight: Option<&Sight>, center: [f64; 3], power: f32, special: &Special, dice: &mut fastrand::Rng) -> Reached {
    // (Nearly every blast: whatever is around counts as what it is.)
    match sight.filter(|_| special.is_plain()) {
        Some(sight) => blast::reached(v.view.world(), sight, center, power, dice),
        None => Reached::of(exploded_positions(v, center, power, special, dice)),
    }
}

/// The same block by block, for all kinds of blasts, in vanilla's order.
fn exploded_positions(v: &Cache, center: [f64; 3], power: f32, special: &Special, dice: &mut fastrand::Rng) -> Vec<P> {
    let &Special { water_at, wither, rails_safe, portals_safe, .. } = special;
    let is_rail = |s: u16| crate::game::mob::vehicle::minecart::rail(s).is_some();
    let immune = special.blast.immune();
    let wither_immune = crate::data::items::tags().block("wither_immune");
    let dim = v.view.world().dim;
    let look = |p: P| -> Toll {
        if !in_world(dim, p) {
            // (The ray ends there.)
            return Toll { cost: f32::INFINITY, kind: TollKind::Stays };
        }
        let state = v.block(p[0], p[1], p[2]);
        let spared = rails_safe && (is_rail(state) || is_rail(v.block(p[0], p[1] + 1, p[2])));
        let portal = portals_safe && crate::world::is_nether_portal(state);
        let r = if water_at == Some(p) {
            Some(100.0)
        } else if portal {
            None
        } else if spared {
            resistance(state).map(|_| 0.0)
        } else if let Some(immune) = &immune {
            // Everything else lets it through.
            immune(registry().block_index(state)).then_some(3_600_000.0)
        } else if wither && !registry().info(state).has(flag::AIR) && !wither_immune.is_some_and(|t| t.contains(registry().block_index(state))) {
            resistance(state).map(|r| r.min(0.8))
        } else {
            resistance(state)
        };
        Toll { cost: toll(r), kind: if spared || portal { TollKind::Stays } else { TollKind::Goes } }
    };
    // (A ray starts with 1.3 times the power at most, and every 0.3 blocks take 0.225 of it.)
    let mut near: Cube<Toll> = Cube::new(center, power as f64 * 1.75 + 2.0);
    let mut far: rustc_hash::FxHashMap<P, Toll> = Default::default();
    let mut out = Vec::new();
    for step in rays() {
        let mut remaining = power * (0.7 + dice.f32() * 0.6);
        let mut at = center;
        while remaining > 0.0 {
            let p = [floor(at[0]), floor(at[1]), floor(at[2])];
            let toll = match near.at(p) {
                Some(i) => &mut near.cells[i],
                None => far.entry(p).or_default(),
            };
            if toll.kind == TollKind::Unknown {
                *toll = look(p);
            }
            remaining -= toll.cost;
            if toll.kind == TollKind::Goes && remaining > 0.0 {
                toll.kind = TollKind::Gone;
                out.push(p);
            }
            at = [at[0] + step[0], at[1] + step[1], at[2] + step[2]];
            remaining -= 0.225_000_01;
        }
    }
    out
}

/// `Mth.floor`, without a call.
#[inline(always)]
fn floor(c: f64) -> i32 {
    let i = c as i32;
    i.wrapping_sub((c < i as f64) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::sim::redstone_tests::sim;
    use crate::game::sim::update::P;
    use std::collections::HashSet;

    /// `ServerExplosion.calculateExplodedPositions` written down as vanilla has it: every step of
    /// every ray asks the world anew.
    fn plain_positions(world: &World, center: [f64; 3], power: f32, special: &Special, dice: &mut fastrand::Rng) -> Vec<P> {
        let is_rail = |s: u16| crate::game::mob::vehicle::minecart::rail(s).is_some();
        let immune = special.blast.immune();
        let wither_immune = crate::data::items::tags().block("wither_immune");
        let (mut set, mut out) = (HashSet::new(), Vec::new());
        for n in 0..4096 {
            let grid = [n / 256, n / 16 % 16, n % 16];
            if !grid.iter().any(|&g| g == 0 || g == 15) {
                continue;
            }
            let way = grid.map(|g| (g as f32 / 15.0 * 2.0 - 1.0) as f64);
            let d = (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]).sqrt();
            let way = way.map(|w| w / d);
            let mut remaining = power * (0.7 + dice.f32() * 0.6);
            let mut at = center;
            while remaining > 0.0 {
                let p = at.map(|c| c.floor() as i32);
                if !in_world(world.dim, p) {
                    break;
                }
                let state = world.get_block(p[0], p[1], p[2]);
                let spared = special.rails_safe && (is_rail(state) || is_rail(world.get_block(p[0], p[1] + 1, p[2])));
                let portal = special.portals_safe && crate::world::is_nether_portal(state);
                let r = if special.water_at == Some(p) {
                    Some(100.0)
                } else if portal {
                    None
                } else if spared {
                    resistance(state).map(|_| 0.0)
                } else if let Some(immune) = &immune {
                    immune(registry().block_index(state)).then_some(3_600_000.0)
                } else if special.wither && !registry().info(state).has(flag::AIR) && !wither_immune.is_some_and(|t| t.contains(registry().block_index(state))) {
                    resistance(state).map(|r| r.min(0.8))
                } else {
                    resistance(state)
                };
                if let Some(r) = r {
                    remaining -= (r + 0.3) * 0.3;
                }
                if remaining > 0.0 && !spared && !portal && set.insert(p) {
                    out.push(p);
                }
                at = [0, 1, 2].map(|i| at[i] + way[i] * 0.3f32 as f64);
                remaining -= 0.225_000_01;
            }
        }
        out
    }

    /// `ServerExplosion.getSeenPercent` written down as vanilla has it.
    fn plain_seen<V: BlockView>(v: &V, who: &Who, center: [f64; 3], bb: &physics::Aabb) -> f32 {
        let xs = 1.0 / ((bb.max[0] - bb.min[0]) * 2.0 + 1.0);
        let ys = 1.0 / ((bb.max[1] - bb.min[1]) * 2.0 + 1.0);
        let zs = 1.0 / ((bb.max[2] - bb.min[2]) * 2.0 + 1.0);
        let xo = (1.0 - (1.0 / xs).floor() * xs) / 2.0;
        let zo = (1.0 - (1.0 / zs).floor() * zs) / 2.0;
        if xs < 0.0 || ys < 0.0 || zs < 0.0 {
            return 0.0;
        }
        let (mut hits, mut count) = (0, 0);
        let mut xx = 0.0;
        while xx <= 1.0 {
            let mut yy = 0.0;
            while yy <= 1.0 {
                let mut zz = 0.0;
                while zz <= 1.0 {
                    let x = bb.min[0] + xx * (bb.max[0] - bb.min[0]);
                    let y = bb.min[1] + yy * (bb.max[1] - bb.min[1]);
                    let z = bb.min[2] + zz * (bb.max[2] - bb.min[2]);
                    if view::clip_for(v, who, [x + xo, y, z + zo], center, false).is_none() {
                        hits += 1;
                    }
                    count += 1;
                    zz += zs;
                }
                yy += ys;
            }
            xx += xs;
        }
        hits as f32 / count as f32
    }

    /// Random surroundings with blocks of every resistance, blasts of every size and kind: the
    /// blocks they reach, in the same order, and how much of a body they see.
    #[test]
    fn blasts_reach_what_vanillas_walk_reaches() {
        let s = sim("blast_rays");
        let mut rng = fastrand::Rng::with_seed(17);
        let names = ["air", "air", "air", "stone", "dirt", "obsidian", "water", "lava", "oak_slab", "oak_fence", "rail", "nether_portal", "bedrock", "glass", "end_stone", "powder_snow", "scaffolding", "tall_grass"];
        let (mut reached, mut outside, mut seen) = (0, 0, [0; 3]);
        let (mut blasts, mut shared) = (blast::Blasts::default(), 0);
        for round in 0..160 {
            // (Half of them as on an older processor.)
            blast::NARROW.set(round / 4 % 2 == 1);
            // (Also at the bottom and the top of the world, and across the corners of chunks.)
            let y = [-64, -60, 40, 315][round % 4];
            let mid = [rng.i32(-40..40), y, rng.i32(-40..40)];
            let filled = rng.u32(0..100);
            for _ in 0..600 {
                let p = [mid[0] + rng.i32(-6..=6), mid[1] + rng.i32(-6..=6), mid[2] + rng.i32(-6..=6)];
                let name = if rng.u32(0..100) < filled { names[rng.usize(0..names.len())] } else { "air" };
                s.world.set_block(p[0], p[1], p[2], registry().block(name).unwrap().default);
            }
            let center = [mid[0] as f64 + rng.f64(), mid[1] as f64 + rng.f64(), mid[2] as f64 + rng.f64()];
            let power = [0.5, 1.0, 3.0, 4.0, 6.0, 7.5, 12.0, 30.0][rng.usize(0..8)];
            let blast = if rng.u32(0..4) == 0 { Blast::WindCharge } else { Blast::Normal };
            let special = Special { blast, wither: rng.bool(), rails_safe: rng.bool(), portals_safe: rng.bool(), water_at: rng.bool().then_some(mid), ..Special::default() };
            let seed = rng.u64(..);
            let world = s.world.clone();
            // (Vanilla's walk loads the land it comes to, the others see nothing where none is.)
            for n in 0..81 {
                world.get_block(mid[0] + (n % 9 - 4) * 16, y, mid[2] + (n / 9 - 4) * 16);
            }
            let cache = Cache::new(&world, center, power);
            let ours = exploded_positions(&cache, center, power, &special, &mut fastrand::Rng::with_seed(seed));
            let plain = plain_positions(&world, center, power, &special, &mut fastrand::Rng::with_seed(seed));
            assert!(ours == plain, "round {round}: power {power} at {center:?}, {special:?}: {} blocks, vanilla's walk has {}", ours.len(), plain.len());
            // Most blasts are plain ones, whose rays go side by side: the same places, after as many dice.
            for special in [special, Special::default()] {
                let sorted = |mut l: Vec<P>| {
                    l.sort_unstable();
                    l
                };
                let (mut dice, mut plain_dice) = (fastrand::Rng::with_seed(seed), fastrand::Rng::with_seed(seed));
                let found = places_reached(&cache, Sight::around(&world, center, power).as_ref(), center, power, &special, &mut dice);
                let ours = sorted(found.all());
                let whole = |found: &Reached| {
                    let there = |p: &&P| world.get_block(p[0], p[1], p[2]) != ids::AIR;
                    let all = sorted(found.all());
                    assert_eq!(found.many, all.len(), "round {round}");
                    assert!(all.iter().filter(there).eq(sorted(found.places.clone()).iter().filter(there)), "round {round}");
                };
                whole(&found);
                // And as helpers walk them.
                let (begun, mut dice_there) = (Sight::around(&world, center, power).filter(|_| special.is_plain()).map(Arc::new), fastrand::Rng::with_seed(seed));
                if let Some(rays) = begun.and_then(|s| blasts.begin(&world, &s, center, power, &mut dice_there)) {
                    let found = rays.finish();
                    whole(&found);
                    assert!(sorted(found.all()) == ours, "round {round}: helpers find others");
                    shared += 1;
                }
                let plain = sorted(plain_positions(&world, center, power, &special, &mut plain_dice));
                assert!(ours == plain, "round {round}: power {power} at {center:?}, {special:?}: {} blocks, vanilla's walk has {}", ours.len(), plain.len());
                assert_eq!(dice.u64(..), plain_dice.u64(..), "round {round}");
            }
            reached += ours.len();
            outside += ours.iter().filter(|p| (0..3).any(|i| (p[i] - mid[i]).abs() > 24)).count();
            // Bodies all around: in the air, on the ground, against walls, as far away as they may be, and
            // larger than anything there is.
            let region = view::Region::new(&world);
            let bodies: Vec<physics::Aabb> = (0..12)
                .map(|n| {
                    let mut min = [0, 1, 2].map(|i| center[i] + (rng.f64() - 0.5) * power.min(12.0) as f64 * 4.0);
                    for c in &mut min {
                        *c = if rng.bool() { c.floor() } else { *c };
                    }
                    let size = if n == 0 { [rng.f64() * 20.0, rng.f64() * 20.0] } else { [[TNT_SIZE; 2], [0.25; 2], [rng.f64() * 2.0, rng.f64() * 3.0]][rng.usize(0..3)] };
                    physics::Aabb { min, max: [min[0] + size[0], min[1] + size[1], min[2] + size[0]] }
                })
                .collect();
            // (From a corner of blocks as well.)
            for center in [center, center.map(f64::floor), [center[0], center[1].floor() + TNT_SIZE * 0.0625, center[2].floor() + 0.5]] {
                let mut all = physics::Aabb { min: center, max: center };
                for b in &bodies[1..] {
                    (0..3).for_each(|a| (all.min[a], all.max[a]) = (all.min[a].min(b.min[a]), all.max[a].max(b.max[a])));
                }
                // (The first one, or half of all, are not where it looked.)
                for sight in [Sight::new(&world, center, &all), Sight::new(&world, center, &bodies[1])].into_iter().chain(Sight::around(&world, center, power)) {
                    for bb in &bodies {
                        let (ours, plain) = (seen_percent(&cache, &sight, &Who::NONE, center, bb), plain_seen(&region, &Who::NONE, center, bb));
                        assert_eq!(ours, plain, "round {round}: {bb:?} from {center:?}");
                        seen[(plain * 2.0).ceil() as usize] += 1;
                    }
                }
            }
        }
        assert!(shared > 50 || crate::game::crew::crew().helpers() == 0, "helpers had {shared} blasts");
        assert!(seen.iter().all(|&n| n > 500), "{seen:?} bodies hidden, half hidden, seen");
        assert!(reached > 100_000 && outside > 1_000, "{reached} blocks, {outside} of them far away");
    }
}
