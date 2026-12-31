//! What plugins that build machines ask of the world: the first thing along a line, a
//! block's facts, the cracks on a block a machine digs, and items put into and taken out
//! of containers the way a hopper does it. The plugin API's side is in `plugins`.

use super::hopper::Face;
use super::projectile::{clip_aabb, contains, facing_back};
use super::*;
use crate::game::mob::view::{self, Region};
use crate::plugin::{self as pl, Cracks, MACHINE};

/// The first thing on a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Met {
    Block { pos: [i32; 3], face: u8 },
    Entity(i32),
}

/// Ticks between two words about cracks that do not change: a Java client drops cracks it
/// has not heard of for 400, and players who come near have not heard of them yet.
const CRACKS_AGAIN: u64 = 100;
/// Ticks after which cracks go when the plugin says no more about them.
const CRACKS_LAST: u64 = 400;
/// From how far away cracks are seen.
const SEEN: f64 = 32.0;
/// How fast a dig is taken to be until its second step: a step in this many ticks.
const FIRST_STEP: f32 = 10.0;

/// The side of a block a line going along `d` met at `p`.
fn face_met(state: u16, at: [i32; 3], p: [f64; 3], d: [f64; 3]) -> u8 {
    const EPS: f64 = 1.0e-6;
    let on = |b: [f64; 6]| -> Option<u8> {
        (0..3).find_map(|a| {
            if d[a] == 0.0 {
                return None;
            }
            // The plane it goes in through: the low one going up the axis.
            let side = if d[a] > 0.0 { b[a] } else { b[a + 3] } + at[a] as f64;
            let within = (0..3).all(|o| o == a || (p[o] >= b[o] + at[o] as f64 - EPS && p[o] <= b[o + 3] + at[o] as f64 + EPS));
            // Down, up, north, south, west, east.
            let face = [4, 0, 2][a] + (d[a] < 0.0) as u8;
            ((p[a] - side).abs() < EPS && within).then_some(face)
        })
    };
    let fluid = crate::game::mob::fluid::of(state);
    let surface = (!fluid.is_empty()).then(|| [0.0, 0.0, 0.0, 1.0, p[1] - at[1] as f64, 1.0]);
    crate::data::outlines::boxes(state, at).find_map(on).or_else(|| surface.and_then(on)).unwrap_or_else(|| facing_back(d))
}

impl Sim {
    /// The fluid in a block's place, for plugins: also the water a block stands in.
    pub(super) fn fluid_facts(&self, [x, y, z]: [i32; 3]) -> Option<pl::Fluid> {
        let own = crate::game::fluid::of(self.bs([x, y, z]));
        if own.kind >= crate::data::behavior::FIRST_OWN {
            return Some(self.own_fluid_facts(own, [x, y, z]));
        }
        let region = Region::new(&self.world);
        let f = mob::fluid::of(self.world.get_block(x, y, z));
        if f.is_empty() {
            return None;
        }
        let [fx, fy, fz] = mob::motion::flow(&region, f, x, y, z);
        Some(pl::Fluid {
            id: if f.is_water() { "minecraft:water" } else { "minecraft:lava" }.into(),
            source: crate::game::fluid::of(self.world.get_block(x, y, z)).source,
            falling: f.falling,
            height: mob::motion::fluid_height(&region, f, x, y, z),
            flow: pl::Vec3 { x: fx, y: fy, z: fz },
        })
    }

    /// The same of a plugin's liquid.
    fn own_fluid_facts(&self, f: crate::game::fluid::FluidState, p: [i32; 3]) -> pl::Fluid {
        let at = |d: [i32; 3]| crate::game::fluid::of(self.bs([p[0] + d[0], p[1] + d[1], p[2] + d[2]]));
        // Towards where there is less of it, or where it falls. (It stands still for who swims in it.)
        let mut flow = [0.0_f64; 2];
        for [dx, dz] in [[0, -1], [0, 1], [-1, 0], [1, 0]] {
            let (there, below) = (at([dx, 0, dz]), at([dx, -1, dz]));
            let less = match () {
                _ if there.kind == f.kind => f.own_height() - there.own_height(),
                _ if there.is_empty() && below.kind == f.kind => f.own_height() - (below.own_height() - 8.0 / 9.0),
                _ => 0.0,
            };
            flow = [flow[0] + dx as f64 * less as f64, flow[1] + dz as f64 * less as f64];
        }
        let long = flow[0].hypot(flow[1]).max(1e-9);
        let [x, z] = if long < 1e-4 { [0.0; 2] } else { flow.map(|v| v / long) };
        pl::Fluid {
            id: crate::game::fluid::id_of(f.kind).into(),
            source: f.source,
            falling: f.falling(),
            height: if at([0, 1, 0]).kind == f.kind { 1.0 } else { f.own_height() },
            flow: pl::Vec3 { x, y: 0.0, z },
        }
    }

    /// Take a source of water or lava as an empty bucket does (vanilla
    /// `BucketPickup.pickupBlock`); its id, or None when there is none to take.
    pub(super) fn scoop(&mut self, p: [i32; 3]) -> Option<&'static str> {
        let state = self.world.get_block(p[0], p[1], p[2]);
        // (Powder snow goes in a bucket too, but is no fluid.)
        let id = match crate::game::fluid::of(state).kind {
            crate::data::behavior::WATER => "minecraft:water",
            crate::data::behavior::LAVA => "minecraft:lava",
            0 => return None,
            own => crate::game::fluid::id_of(own),
        };
        let (_, java, bedrock) = self.pickup_block(p, state, false)?;
        self.bucket_sound(None, p.map(|c| c as f64 + 0.5), java, bedrock);
        self.game_event_at(GameEvent::FluidPickup, p, GameCtx::NONE);
        Some(id)
    }

    /// The first block (by its outline; the surface of fluids too with `fluids`) or entity
    /// on the line from `from` to `to` in the active level, and where it is met.
    pub(super) fn first_on_line(
        &self,
        from: [f64; 3],
        to: [f64; 3],
        blocks: bool,
        fluids: bool,
        entities: bool,
        ignore: Option<i32>,
    ) -> Option<(Met, [f64; 3])> {
        let d: [f64; 3] = std::array::from_fn(|a| to[a] - from[a]);
        let mut end = to;
        let mut met = None;
        if blocks || fluids {
            let world = self.world.clone();
            let region = Region::new(&world);
            let hit = if fluids { view::clip_outline_fluids(&region, from, to) } else { view::clip_outline(&region, from, to) };
            if let Some((p, at)) = hit {
                end = p;
                met = Some((Met::Block { pos: at, face: face_met(self.bs(at), at, p, d) }, p));
            }
        }
        if entities {
            let area = Aabb { min: std::array::from_fn(|a| from[a].min(end[a])), max: std::array::from_fn(|a| from[a].max(end[a])) };
            let mount = ignore.and_then(|id| self.vehicle_of(id));
            let items = self.entities.near(&area).into_iter().filter(|e| matches!(e.body, Body::Item { .. })).map(|e| (e.listed.id, e.bb()));
            let near = self.targets_in(&area).into_iter().map(|t| (t.id, t.bb)).chain(items);
            // The nearest, and of two just as near the one with the lower number.
            let mut best: Option<(f64, i32, [f64; 3])> = None;
            for (id, bb) in near.filter(|(id, _)| Some(*id) != ignore && Some(*id) != mount) {
                let Some(p) = (if contains(&bb, from) { Some(from) } else { clip_aabb(&bb, from, end) }) else { continue };
                let far = (0..3).map(|a| (p[a] - from[a]).powi(2)).sum::<f64>();
                if best.is_none_or(|(f, i, _)| (far, id) < (f, i)) {
                    best = Some((far, id, p));
                }
            }
            if let Some((_, id, p)) = best {
                // One of a dragon's parts is the dragon.
                let id = self.dragon_part(id).map_or(id, |(d, _)| d);
                met = Some((Met::Entity(id), p));
            }
        }
        met
    }

    /// Set one slot of the block at `pos` (its items are live), by the block's own rules: a
    /// disc starts to play, food to cook, a bookshelf shows its books, a furnace given
    /// another thing to smelt starts over. An error says what may not go in.
    pub(super) fn fill_slot(&mut self, pos: [i32; 3], slot: usize, stack: ItemStack) -> Result<(), String> {
        let c = self.containers.get_mut(&pos).ok_or("that block holds no items")?;
        let (ty, n) = (c.ty, c.items.len());
        if slot >= n {
            return Err(format!("slot {slot} is not 0..{n}"));
        }
        if stack.count > 1 && matches!(ty, "jukebox" | "chiseled_bookshelf" | "lectern" | "campfire") {
            return Err(format!("a {} holds one item in a slot", ty.replace('_', " ")));
        }
        match ty {
            "jukebox" if stack.is_empty() || crate::game::blockfx::tables::song_of(&stack).is_some() => self.jukebox_set(pos, stack),
            "jukebox" => return Err("only music discs go into a jukebox".into()),
            "chiseled_bookshelf" if stack.is_empty() || super::bookshelf::is_book(&stack) => self.bookshelf_set(pos, slot, stack),
            "chiseled_bookshelf" => return Err("only books go into a chiseled bookshelf".into()),
            "shelf" => self.shelf_set(pos, slot, stack),
            "lectern" => return if self.lectern_put(pos, stack) { Ok(()) } else { Err("only written books and books and quills go on a lectern".into()) },
            "campfire" => return if self.campfire_set(pos, slot, stack) { Ok(()) } else { Err("that does not cook on a campfire".into()) },
            _ => {
                if let Some(m) = &mut c.machine {
                    m.slot_set(slot, &c.items[slot], &stack);
                    c.machine_dirty = true;
                }
                c.items[slot] = stack;
                c.version = c.version.wrapping_add(1);
                // Comparators read containers.
                self.contents_changed(pos);
            }
        }
        Ok(())
    }

    /// The kind of a block that a hand puts things on and no hopper reaches, its items live.
    fn by_hand(&mut self, pos: [i32; 3]) -> Option<&'static str> {
        let ty = crate::data::block_entities::of(registry().block_index(self.bs(pos))).filter(|t| matches!(*t, "campfire" | "lectern"))?;
        self.load_container(pos);
        Some(ty)
    }

    /// Put a stack into the container at `pos` as a hopper would, through `face` (None: any
    /// slot): what is left. None when nothing there holds items.
    pub(super) fn put_into(&mut self, pos: [i32; 3], mut stack: ItemStack, face: Option<Face>) -> Option<ItemStack> {
        if let (None, Some(ty)) = (face, self.by_hand(pos)) {
            if ty == "campfire" {
                while !stack.is_empty() && self.campfire_place_food(None, pos, &stack) {
                    stack.shrink(1);
                }
            } else if self.containers.get(&pos).is_some_and(|c| c.items[0].is_empty()) && !stack.is_empty() && self.lectern_put(pos, stack.with_count(1)) {
                stack.shrink(1);
            }
            return Some(stack);
        }
        let inv = self.container_at(pos)?;
        // A slot takes a stack at a time: more than that goes in piece by piece.
        while !stack.is_empty() {
            let n = stack.count.min(stack.max_stack().max(1));
            let left = self.inv_add(None, &inv, stack.with_count(n), face).count;
            stack.shrink(n - left);
            if left > 0 {
                break;
            }
        }
        Some(stack)
    }

    /// Take up to `count` of one item out of the container at `pos`, as a hopper would
    /// through `face` (None: any slot): the first item `wanted` says yes to. None when
    /// nothing there holds items.
    pub(super) fn take_out_of(&mut self, pos: [i32; 3], count: u8, face: Option<Face>, wanted: impl Fn(&ItemStack) -> bool) -> Option<ItemStack> {
        if let (None, Some(_)) = (face, self.by_hand(pos)) {
            let items = self.containers.get(&pos)?.items.clone();
            let mut out = ItemStack::EMPTY;
            for (slot, s) in items.into_iter().enumerate() {
                if !s.is_empty() && wanted(&s) && out.count < count.min(s.max_stack()) && (out.is_empty() || out.stacks_with(&s)) {
                    self.fill_slot(pos, slot, ItemStack::EMPTY).ok()?;
                    out = s.with_count(out.count + 1);
                }
            }
            return Some(out);
        }
        let inv = self.container_at(pos)?;
        let slots: Vec<usize> = match face {
            Some(f) => inv.slots(f).to_vec(),
            None => (0..inv.size()).collect(),
        };
        let mut out = ItemStack::EMPTY;
        for slot in slots {
            let s = self.inv_get(&inv, slot);
            if s.is_empty() || !wanted(&s) || face.is_some_and(|f| !Sim::inv_gives(&inv, slot, &s, f)) || !(out.is_empty() || out.stacks_with(&s)) {
                continue;
            }
            let n = count.min(s.max_stack()).saturating_sub(out.count).min(s.count);
            if n == 0 {
                break;
            }
            self.inv_put(&inv, slot, s.with_count(s.count - n));
            out = s.with_count(out.count + n);
        }
        Some(out)
    }

    /// The cracks of a block a plugin's machine digs, `progress` (0 to 1) of the way.
    pub(super) fn machine_cracks(&mut self, pos: [i32; 3], progress: f32) {
        let (dim, tick, state) = (self.dim(), self.tick, self.bs(pos));
        let stage = ((progress * 10.0) as i8).min(9);
        let i = match self.plugins.cracks.iter().position(|c| (c.dim, c.pos) == (dim, pos)) {
            Some(i) => i,
            None => {
                self.plugins.next_crack = (self.plugins.next_crack + 1) & 0xff_ffff;
                let by = MACHINE - self.plugins.next_crack;
                let c = Cracks {
                    dim,
                    pos,
                    by,
                    state,
                    stage: -1,
                    progress,
                    since: tick,
                    called: tick,
                    sent: tick,
                    shown: 0.0,
                    pace: 0.1 / FIRST_STEP,
                    aim: progress + 0.1,
                };
                self.plugins.cracks.push(c);
                self.plugins.cracks.len() - 1
            }
        };
        let c = &mut self.plugins.cracks[i];
        c.called = tick;
        if stage == c.stage {
            return;
        }
        // Bedrock clients move the cracks on by themselves, at a pace: the one that has
        // them where the machine will be when the next step is due, if it goes on like this.
        let took = (tick - c.since) as f32;
        c.shown += c.pace * (tick - c.sent) as f32;
        if took > 0.0 && c.stage >= 0 {
            c.aim = (progress + (progress - c.progress)).clamp(progress, 1.0);
            c.pace = ((c.aim - c.shown) / took).clamp(0.0, 1.0);
        }
        (c.stage, c.progress, c.since, c.state) = (stage, progress, tick, state);
        self.send_cracks(i);
    }

    /// Tell the players near about cracks number `i`.
    fn send_cracks(&mut self, i: usize) {
        let tick = self.tick;
        let Some(c) = self.plugins.cracks.get_mut(i) else { return };
        c.sent = tick;
        let c = *c;
        let ticks = (1.0 / c.pace.max(1.0e-5)).min(65_535.0) as u16;
        self.broadcast_near(c.pos.map(|v| v as f64), SEEN, Event::BreakProgress { by: c.by, x: c.pos[0], y: c.pos[1], z: c.pos[2], stage: c.stage, ticks });
    }

    /// The machine stopped, or its block is gone: no more cracks.
    pub(super) fn machine_cracks_gone(&mut self, pos: [i32; 3]) {
        let dim = self.dim();
        let Some(i) = self.plugins.cracks.iter().position(|c| (c.dim, c.pos) == (dim, pos)) else { return };
        self.plugins.cracks[i].stage = -1;
        self.send_cracks(i);
        self.plugins.cracks.remove(i);
    }

    /// One tick of the cracks plugins show: those of a block that changed or that nobody
    /// speaks of any more go, and the others are told again now and then.
    pub(super) fn machine_cracks_tick(&mut self) {
        let back = self.place();
        let open = self.open_levels();
        for c in self.plugins.cracks.clone() {
            if !open.contains(&c.dim) {
                self.plugins.cracks.retain(|o| (o.dim, o.pos) != (c.dim, c.pos));
                continue;
            }
            self.enter_around(c.dim, c.pos, SEEN);
            if self.tick - c.called >= CRACKS_LAST || self.bs(c.pos) != c.state {
                self.machine_cracks_gone(c.pos);
                continue;
            }
            let Some(i) = self.plugins.cracks.iter().position(|o| (o.dim, o.pos) == (c.dim, c.pos)) else { continue };
            // A machine that slowed down: a Bedrock client must not get a step ahead.
            let ahead = c.shown + c.pace * (self.tick - c.sent) as f32;
            if c.pace > 0.0 && ahead >= c.aim + 0.1 {
                let c = &mut self.plugins.cracks[i];
                (c.shown, c.pace) = (ahead, 0.0);
                self.send_cracks(i);
            } else if self.tick - c.sent >= CRACKS_AGAIN {
                self.plugins.cracks[i].shown = ahead;
                self.send_cracks(i);
            }
        }
        if self.place() != back {
            self.go_back(back);
        }
    }
}
