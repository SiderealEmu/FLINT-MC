//! Golems built from blocks, ported from vanilla 26.4.1 `CarvedPumpkinBlock` and
//! `BlockPattern`: a carved pumpkin or jack o'lantern put on two snow blocks makes a snow
//! golem, on a T of four iron blocks an iron golem (one a player built, so it never turns
//! on players), and on one block of copper a copper golem, whose copper turns into a chest
//! (copper_golem.rs). The shape can face any way, lying down or upside down too, as in vanilla.
//! Dispensers put pumpkins down only where they would finish a golem
//! (`SpawnGolemFromCarvedPumpkinDispenseBehavior`).
//! Withers are built the same way (`WitherSkullBlock`): three wither skeleton skulls on a T
//! of soul sand or soul soil, the last skull put there by a player or a dispenser.

use super::update::*;
use super::*;
use crate::data::blocks::{flag, registry};
use crate::game::mob::kinds::animal::BlockTag;
use crate::game::mob::{Mob, SpawnReason, types_gen::id};

/// The cells of a pattern: `^` its head, `#` its body, `~` air, ` ` anything.
type Rows = &'static [&'static str];

/// What a pattern is made of.
#[derive(Clone, Copy)]
enum Made {
    /// A pumpkin on this block.
    Golem(&'static str),
    /// On a block of copper of any age, waxed or not.
    CopperGolem,
    /// Wither skeleton skulls on `#wither_summon_base_blocks`.
    Wither,
}

const SNOW_FULL: Rows = &["^", "#", "#"];
const SNOW_BASE: Rows = &[" ", "#", "#"];
const IRON_FULL: Rows = &["~^~", "###", "~#~"];
const IRON_BASE: Rows = &["~ ~", "###", "~#~"];
const COPPER_FULL: Rows = &["^", "#"];
const COPPER_BASE: Rows = &[" ", "#"];
const WITHER_FULL: Rows = &["^^^", "###", "~#~"];
const WITHER_BASE: Rows = &["   ", "###", "~#~"];

static WITHER_BODY: BlockTag = BlockTag::new("wither_summon_base_blocks");
static COPPER_BODY: BlockTag = BlockTag::new("copper");

/// `Direction.values()` in vanilla order: down, up, north, south, west, east.
const DIRS: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

fn is_pumpkin(state: u16) -> bool {
    matches!(registry().block_of(state).name, "carved_pumpkin" | "jack_o_lantern")
}

fn is_wither_skull(state: u16) -> bool {
    matches!(registry().block_of(state).name, "wither_skeleton_skull" | "wither_skeleton_wall_skull")
}

fn cell_ok(c: u8, made: Made, state: u16) -> bool {
    match (c, made) {
        (b'^', Made::Golem(_) | Made::CopperGolem) => is_pumpkin(state),
        (b'^', Made::Wither) => is_wither_skull(state),
        (b'#', Made::Golem(body)) => registry().block_of(state).name == body,
        (b'#', Made::CopperGolem) => COPPER_BODY.has(registry().block_index(state)),
        (b'#', Made::Wither) => WITHER_BODY.has(registry().block_index(state)),
        (b'~', _) => registry().info(state).has(flag::AIR),
        _ => true,
    }
}

/// `BlockPatternMatch`: where a pattern was found and which way it faces.
struct Found {
    origin: P,
    forwards: [i32; 3],
    up: [i32; 3],
    width: i32,
    height: i32,
}

impl Found {
    /// `getBlock(right, down, 0)`.
    fn block(&self, right: i32, down: i32) -> P {
        translate(self.origin, self.forwards, self.up, right, down, 0)
    }
}

/// `BlockPattern.translateAndRotate`: right is forwards x up.
fn translate(origin: P, f: [i32; 3], u: [i32; 3], right: i32, down: i32, forwards: i32) -> P {
    let r = [f[1] * u[2] - f[2] * u[1], f[2] * u[0] - f[0] * u[2], f[0] * u[1] - f[1] * u[0]];
    [
        origin[0] + u[0] * -down + r[0] * right + f[0] * forwards,
        origin[1] + u[1] * -down + r[1] * right + f[1] * forwards,
        origin[2] + u[2] * -down + r[2] * right + f[2] * forwards,
    ]
}

impl Sim {
    /// `BlockPattern.find`: every spot from `top` to `top + size - 1` on each axis, facing
    /// every way (forwards and up at right angles), the first that matches.
    fn find_pattern(&self, rows: Rows, made: Made, top: P) -> Option<Found> {
        let (width, height) = (rows[0].len() as i32, rows.len() as i32);
        let dist = width.max(height);
        for dz in 0..dist {
            for dy in 0..dist {
                for dx in 0..dist {
                    let origin = [top[0] + dx, top[1] + dy, top[2] + dz];
                    for forwards in DIRS {
                        for up in DIRS {
                            if up == forwards || up == [-forwards[0], -forwards[1], -forwards[2]] {
                                continue;
                            }
                            let fits = (0..height).all(|y| {
                                rows[y as usize].bytes().enumerate().all(|(x, c)| cell_ok(c, made, self.bs(translate(origin, forwards, up, x as i32, y, 0))))
                            });
                            if fits {
                                return Some(Found { origin, forwards, up, width, height });
                            }
                        }
                    }
                }
            }
        }
        None
    }

    /// `CarvedPumpkinBlock.onPlace`: a pumpkin that was not there before may finish a golem.
    pub(super) fn pumpkin_on_place(&mut self, state: u16, p: P, old: u16) {
        if is_pumpkin(state) && registry().block_of(old).name != registry().block_of(state).name {
            self.try_spawn_golem(p);
        }
    }

    /// `CarvedPumpkinBlock.canSpawnGolem`: the body of a golem waits below `top`.
    pub(super) fn can_spawn_golem(&self, top: P) -> bool {
        self.find_pattern(SNOW_BASE, Made::Golem("snow_block"), top).is_some()
            || self.find_pattern(IRON_BASE, Made::Golem("iron_block"), top).is_some()
            || self.find_pattern(COPPER_BASE, Made::CopperGolem, top).is_some()
    }

    /// `CarvedPumpkinBlock.trySpawnGolem`: a snow golem first, then an iron one, then
    /// a copper one.
    fn try_spawn_golem(&mut self, top: P) {
        if let Some(found) = self.find_pattern(SNOW_FULL, Made::Golem("snow_block"), top) {
            let at = found.block(0, 2);
            self.spawn_built_golem(&found, id::SNOW_GOLEM, at);
            return;
        }
        if let Some(found) = self.find_pattern(IRON_FULL, Made::Golem("iron_block"), top) {
            let at = found.block(1, 2);
            self.spawn_built_golem(&found, id::IRON_GOLEM, at);
            return;
        }
        if let Some(found) = self.find_pattern(COPPER_FULL, Made::CopperGolem, top) {
            let (at, chest) = (found.block(0, 0), found.block(0, 1));
            let (pumpkin, copper) = (self.bs(at), self.bs(chest));
            let golem = self.spawn_built_golem(&found, id::COPPER_GOLEM, at);
            self.copper_golem_built(golem, chest, copper, kind::value(pumpkin, "facing"));
            self.send_block_changes();
        }
    }

    /// `WitherSkullBlock.checkSpawn`: the skull just put at `p` may finish a wither.
    pub(super) fn wither_skull_placed(&mut self, p: P) {
        if self.s.difficulty == 0 || !is_wither_skull(self.bs(p)) {
            return;
        }
        let Some(found) = self.find_pattern(WITHER_FULL, Made::Wither, p) else { return };
        let at = found.block(1, 2);
        let mut m = Mob::new(id::WITHER, 0, [at[0] as f64 + 0.5, at[1] as f64 + 0.55, at[2] as f64 + 0.5], SpawnReason::Triggered);
        let yaw = if found.forwards[0] != 0 { 0.0 } else { 90.0 };
        (m.yaw, m.old_yaw, m.head_yaw, m.body_yaw, m.pitch) = (yaw, yaw, 0.0, yaw, 0.0);
        crate::game::mob::kinds::wither::make_invulnerable(&mut m);
        self.spawn_built(&found, m, 50.0);
    }

    /// `WitherSkullBlock.canSpawnMob`: a wither waits for its last skull at `p`.
    pub(super) fn can_spawn_wither(&self, p: P) -> bool {
        p[1] >= self.dim().min_y() + 2 && self.s.difficulty != 0 && self.find_pattern(WITHER_BASE, Made::Wither, p).is_some()
    }

    /// `spawnGolemInWorld`: the golem stands where its feet were, facing south. An iron golem
    /// made this way is player-built.
    fn spawn_built_golem(&mut self, found: &Found, ty: u16, at: P) -> i32 {
        // `EntityType.create(TRIGGERED)` then `snapTo(x + 0.5, y + 0.05, z + 0.5, 0, 0)`.
        let mut golem = Mob::new(ty, 0, [at[0] as f64 + 0.5, at[1] as f64 + 0.05, at[2] as f64 + 0.5], SpawnReason::Triggered);
        // The constructor's random facing is replaced: `snapTo` turns it to face south.
        (golem.yaw, golem.head_yaw, golem.body_yaw, golem.pitch) = (0.0, 0.0, 0.0, 0.0);
        if ty == id::IRON_GOLEM {
            crate::game::mob::kinds::iron_golem::set_player_created(&mut golem, true);
        }
        self.spawn_built(found, golem, 5.0)
    }

    /// The blocks of a pattern go (with break particles), `m` joins the world, the players
    /// within `near` blocks of it have summoned it, and the neighbours hear the blocks went.
    fn spawn_built(&mut self, found: &Found, m: Mob, near: f64) -> i32 {
        let air = registry().block("air").map_or(0, |b| b.default);
        // `clearPatternBlocks`.
        for x in 0..found.width {
            for y in 0..found.height {
                let q = found.block(x, y);
                let state = self.bs(q);
                self.set_block_flags(q, air, fl::CLIENTS);
                // Level event 2001: a client shows nothing for air.
                if !registry().info(state).has(flag::AIR) {
                    self.broadcast(Event::BlockBroken { by: 0, x: q[0], y: q[1], z: q[2], state });
                }
            }
        }
        let bb = m.bb().inflate(near, near, near);
        let id = self.add_mob(m);
        // `SUMMONED_ENTITY` for the players around it.
        let mut near: Vec<i32> = self
            .players
            .iter()
            .filter(|(_, p)| Aabb::at([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], PLAYER_WIDTH, PLAYER_HEIGHT).intersects(&bb))
            .map(|(id, _)| *id)
            .collect();
        near.sort_unstable();
        for p in near {
            self.adv_entity(p, super::commands::triggers::kind::SUMMONED_ENTITY, id);
        }
        // `updatePatternBlocks`.
        for x in 0..found.width {
            for y in 0..found.height {
                self.update_neighbors_at(found.block(x, y), kind::block(air));
            }
        }
        self.send_block_changes();
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_is_forwards_cross_up() {
        // Facing north with up up, right is east (vanilla's frontTopLeft walks east).
        assert_eq!(translate([0, 0, 0], [0, 0, -1], [0, 1, 0], 1, 0, 0), [1, 0, 0]);
        // Down goes against up.
        assert_eq!(translate([0, 0, 0], [0, 0, -1], [0, 1, 0], 0, 2, 0), [0, -2, 0]);
        // Lying down: up is east, so down walks west.
        assert_eq!(translate([5, 5, 5], [0, 0, 1], [1, 0, 0], 0, 1, 0), [4, 5, 5]);
    }
}
