//! Golems built from blocks, ported from vanilla 26.4.1 `CarvedPumpkinBlock` and
//! `BlockPattern`: a carved pumpkin or jack o'lantern put on two snow blocks makes a snow
//! golem, on a T of four iron blocks an iron golem (one a player built, so it never turns
//! on players), and on one block of copper a copper golem, whose copper turns into a chest
//! (copper_golem.rs). The shape can face any way, lying down or upside down too, as in vanilla.
//! Dispensers put pumpkins down only where they would finish a golem
//! (`SpawnGolemFromCarvedPumpkinDispenseBehavior`).

use super::update::*;
use super::*;
use crate::data::blocks::{flag, registry};
use crate::game::mob::{Mob, SpawnReason, types_gen::id};

/// A cell of a golem pattern: `^` a pumpkin, `#` the body block, `~` air, ` ` anything.
type Rows = &'static [&'static str];

const SNOW_FULL: Rows = &["^", "#", "#"];
const SNOW_BASE: Rows = &[" ", "#", "#"];
const IRON_FULL: Rows = &["~^~", "###", "~#~"];
const IRON_BASE: Rows = &["~ ~", "###", "~#~"];
const COPPER_FULL: Rows = &["^", "#"];
const COPPER_BASE: Rows = &[" ", "#"];
/// The body of a copper golem: a block tag, where the others name one block.
const COPPER: &str = "#copper";

/// `Direction.values()` in vanilla order: down, up, north, south, west, east.
const DIRS: [[i32; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

fn is_pumpkin(state: u16) -> bool {
    matches!(registry().block_of(state).name, "carved_pumpkin" | "jack_o_lantern")
}

fn cell_ok(c: u8, body: &str, state: u16) -> bool {
    match c {
        b'^' => is_pumpkin(state),
        b'#' => match body.strip_prefix('#') {
            Some(tag) => tags().block(tag).is_some_and(|t| t.contains(registry().block_index(state))),
            None => registry().block_of(state).name == body,
        },
        b'~' => registry().info(state).has(flag::AIR),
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
    fn find_pattern(&self, rows: Rows, body: &str, top: P) -> Option<Found> {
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
                                rows[y as usize].bytes().enumerate().all(|(x, c)| cell_ok(c, body, self.bs(translate(origin, forwards, up, x as i32, y, 0))))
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
        self.find_pattern(SNOW_BASE, "snow_block", top).is_some()
            || self.find_pattern(IRON_BASE, "iron_block", top).is_some()
            || self.find_pattern(COPPER_BASE, COPPER, top).is_some()
    }

    /// `CarvedPumpkinBlock.trySpawnGolem`: a snow golem first, then an iron one, then
    /// a copper one.
    fn try_spawn_golem(&mut self, top: P) {
        if let Some(found) = self.find_pattern(SNOW_FULL, "snow_block", top) {
            let at = found.block(0, 2);
            self.spawn_built_golem(&found, id::SNOW_GOLEM, at);
            return;
        }
        if let Some(found) = self.find_pattern(IRON_FULL, "iron_block", top) {
            let at = found.block(1, 2);
            self.spawn_built_golem(&found, id::IRON_GOLEM, at);
            return;
        }
        if let Some(found) = self.find_pattern(COPPER_FULL, COPPER, top) {
            let (at, chest) = (found.block(0, 0), found.block(0, 1));
            let (pumpkin, copper) = (self.bs(at), self.bs(chest));
            let golem = self.spawn_built_golem(&found, id::COPPER_GOLEM, at);
            self.copper_golem_built(golem, chest, copper, kind::value(pumpkin, "facing"));
            self.send_block_changes();
        }
    }

    /// `spawnGolemInWorld`: the blocks go (with break particles), the golem stands where
    /// its feet were, facing south, and the neighbours hear the blocks went. An iron golem
    /// made this way is player-built.
    fn spawn_built_golem(&mut self, found: &Found, ty: u16, at: P) -> i32 {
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
        // `EntityType.create(TRIGGERED)` then `snapTo(x + 0.5, y + 0.05, z + 0.5, 0, 0)`.
        let mut golem = Mob::new(ty, 0, [at[0] as f64 + 0.5, at[1] as f64 + 0.05, at[2] as f64 + 0.5], SpawnReason::Triggered);
        // The constructor's random facing is replaced: `snapTo` turns it to face south.
        (golem.yaw, golem.head_yaw, golem.body_yaw, golem.pitch) = (0.0, 0.0, 0.0, 0.0);
        if ty == id::IRON_GOLEM {
            crate::game::mob::kinds::iron_golem::set_player_created(&mut golem, true);
        }
        let bb = golem.bb().inflate(5.0, 5.0, 5.0);
        let golem = self.add_mob(golem);
        // `SUMMONED_ENTITY` for the players within 5 blocks of it.
        let mut near: Vec<i32> = self
            .players
            .iter()
            .filter(|(_, p)| Aabb::at([p.snap.pos.x, p.snap.pos.y, p.snap.pos.z], PLAYER_WIDTH, PLAYER_HEIGHT).intersects(&bb))
            .map(|(id, _)| *id)
            .collect();
        near.sort_unstable();
        for p in near {
            self.adv_entity(p, super::commands::triggers::kind::SUMMONED_ENTITY, golem);
        }
        // `updatePatternBlocks`.
        for x in 0..found.width {
            for y in 0..found.height {
                self.update_neighbors_at(found.block(x, y), kind::block(air));
            }
        }
        self.send_block_changes();
        golem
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
