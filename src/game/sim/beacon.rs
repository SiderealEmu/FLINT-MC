//! Beacons (vanilla `BeaconBlockEntity.tick`): every four seconds a beacon whose beam reaches
//! the sky counts the levels of the pyramid under it and gives its effects to the players in
//! range. The beam is checked in one pass at that moment, where vanilla walks up ten blocks a
//! tick; the outcome is the same.

use super::*;
use crate::game::effect::Effect;
use crate::game::machine::{Beacon, Machine};
use crate::game::physics::Aabb;

/// The beacon's sounds. Java only: a Bedrock client works them out from the beacon it sees
/// (Mojang's Bedrock server sends none of them).
pub(super) const ACTIVATE: &str = "block.beacon.activate";
pub(super) const DEACTIVATE: &str = "block.beacon.deactivate";
const AMBIENT: &str = "block.beacon.ambient";
const POWER_SELECT: &str = "block.beacon.power_select";

/// A beacon sound at the block (vanilla plays them at full volume and pitch).
pub(super) fn sound(pos: [i32; 3], java: &'static str) -> Event {
    Event::Sound { java, bedrock: "", pos: pos_f(pos), volume: 1.0, pitch: 1.0 }
}

impl Sim {
    pub(super) fn tick_beacon(&mut self, pos: [i32; 3]) {
        let [x, y, z] = pos;
        let Some(c) = self.containers.get_mut(&pos) else { return };
        let Some(Machine::Beacon(b)) = &mut c.machine else { return };
        if !b.checked {
            b.checked = true;
            if self.world.block_entity(x, y, z).is_none() {
                // A new beacon: give it a block entity, so it ticks again after a restart.
                c.machine_dirty = true;
            }
        }
        let check = b.check;
        let Some((surface, last, free)) = self.follow_beam(pos, check) else { return };
        let Some(c) = self.containers.get_mut(&pos) else { return };
        let Some(Machine::Beacon(b)) = &mut c.machine else { return };
        b.check = Some((last, free));
        let (prev, lit) = (b.levels, b.beam);
        if self.world.game_time() % 80 == 0 {
            self.beacon_count(pos, lit);
        }
        if last < surface {
            return;
        }
        // Followed to the top. (Only now a beacon goes on or off for those who hear it: one
        // whose levels changed while the beam was still on its way says nothing.)
        let Some(c) = self.containers.get_mut(&pos) else { return };
        let Some(Machine::Beacon(b)) = &mut c.machine else { return };
        (b.check, b.beam) = (None, free);
        let now = b.levels;
        self.beacon_switched(pos, prev, now);
    }

    /// Ten more blocks of the beam (the first half of `BeaconBlockEntity.tick`): the first
    /// free height of the column, how far it was followed, and whether it is free up to there.
    fn follow_beam(&self, [x, y, z]: [i32; 3], check: Option<(i32, bool)>) -> Option<(i32, i32, bool)> {
        let r = registry();
        self.world.with_loaded_chunk(crate::world::ChunkPos::of_block(x, z), |c| {
            let surface = c.top(crate::world::chunk::HM_WORLD_SURFACE, x, z);
            let (mut last, mut free) = check.unwrap_or((y - 1, false));
            for _ in 0..10 {
                let at = last + 1;
                if at > surface {
                    break;
                }
                // (The beacon itself is where the beam begins.)
                let s = c.at(x, at, z);
                free = at == y || free && (r.info(s).dampening < 15 || r.block_of(s).name == "bedrock");
                if !free {
                    last = surface;
                    break;
                }
                last = at;
            }
            (surface, last, free)
        })
    }

    /// Every four seconds: the levels, and what the beacon gives.
    fn beacon_count(&mut self, pos: [i32; 3], beam: bool) {
        // A blocked beam leaves the levels as they were (vanilla only recounts with a beam).
        let levels = beam.then(|| self.pyramid_levels(pos));
        let Some(c) = self.containers.get_mut(&pos) else { return };
        let Some(m @ Machine::Beacon(_)) = &mut c.machine else { return };
        let Machine::Beacon(b) = m else { return };
        let prev = b.levels;
        if let Some(l) = levels {
            b.levels = l;
        }
        let (now, primary, secondary) = (b.levels, b.primary, b.secondary);
        if now != prev {
            c.machine_dirty = true;
        }
        let d = m.data();
        self.beacon_viewers(pos, d);
        if now > 0 && beam {
            self.beacon_effects(pos, now, primary, secondary);
            self.broadcast_near(pos_f(pos), 16.0, sound(pos, AMBIENT));
        }
    }

    /// The beacon goes on or off, for those around it.
    fn beacon_switched(&mut self, pos: [i32; 3], prev: i32, now: i32) {
        let [x, y, z] = pos;
        if prev == 0 && now > 0 {
            self.broadcast_near(pos_f(pos), 16.0, sound(pos, ACTIVATE));
            // `ConstructBeaconTrigger` for the players (not spectators) whose box touches
            // AABB(x, y - 4, z, x, y, z).inflate(10, 5, 10).
            let (bx, by, bz) = (x as f64, y as f64, z as f64);
            let around = Aabb { min: [bx - 10.0, by - 9.0, bz - 10.0], max: [bx + 10.0, by + 5.0, bz + 10.0] };
            let mut near: Vec<i32> = self
                .players
                .values()
                .filter(|p| p.gamemode != 3 && p.bb().intersects(&around))
                .map(|p| p.snap.id)
                .collect();
            near.sort_unstable();
            for id in near {
                self.adv_beacon(id, now);
            }
        } else if prev > 0 && now == 0 {
            self.broadcast_near(pos_f(pos), 16.0, sound(pos, DEACTIVATE));
        }
    }

    /// Vanilla `updateBase`: how many complete layers of beacon base blocks lie under it.
    fn pyramid_levels(&self, [x, y, z]: [i32; 3]) -> i32 {
        let Some(base) = tags().block("beacon_base_blocks") else { return 0 };
        let r = registry();
        let mut levels = 0;
        for step in 1..=4 {
            let ly = y - step;
            if ly < self.dim().min_y() {
                break;
            }
            let full = (x - step..=x + step).all(|lx| (z - step..=z + step).all(|lz| base.contains(r.block_index(self.world.get_block(lx, ly, lz)))));
            if !full {
                break;
            }
            levels = step;
        }
        levels
    }

    /// Vanilla `applyEffects`: players in range (a box `levels * 10 + 10` blocks around the
    /// beacon, reaching to the top of the world) get the effects for `(9 + 2 * levels)`
    /// seconds; a level-4 beacon with the same effect twice gives it at level II.
    fn beacon_effects(&mut self, pos: [i32; 3], levels: i32, primary: Option<u8>, secondary: Option<u8>) {
        let Some(primary) = primary else { return };
        let range = (levels * 10 + 10) as f64;
        let [bx, by, bz] = pos.map(|v| v as f64);
        let top = self.dim().height() as f64;
        let reach = Aabb { min: [bx - range, by - range, bz - range], max: [bx + 1.0 + range, by + 1.0 + range + top, bz + 1.0 + range] };
        let amp = if levels >= 4 && Some(primary) == secondary { 1 } else { 0 };
        let duration = (9 + levels * 2) * 20;
        let ids: Vec<i32> = self
            .players
            .values()
            .filter(|p| p.gamemode != 3 && p.alive() && p.bb().intersects(&reach))
            .map(|p| p.snap.id)
            .collect();
        let effect = |id: u8, amplifier: u8| Effect { ambient: true, ..Effect::new(id, duration, amplifier) };
        for &id in &ids {
            let e = effect(primary, amp);
            if self.plugin_beacon(pos, id, &e) {
                self.add_effect(id, e);
            }
        }
        if let Some(s) = secondary.filter(|&s| levels >= 4 && s != primary) {
            for &id in &ids {
                let e = effect(s, 0);
                if self.plugin_beacon(pos, id, &e) {
                    self.add_effect(id, e);
                }
            }
        }
    }

    /// The effects were chosen in a beacon's screen (and paid for).
    pub(super) fn beacon_chosen(&mut self, pos: [i32; 3], primary: Option<u8>, secondary: Option<u8>) {
        let Some(c) = self.containers.get_mut(&pos) else { return };
        let Some(m @ Machine::Beacon(_)) = &mut c.machine else { return };
        let Machine::Beacon(b) = m else { return };
        let beam = b.beam;
        b.primary = primary.filter(|&e| Beacon::required_level(e).is_some());
        b.secondary = secondary.filter(|&e| Beacon::required_level(e).is_some());
        c.machine_dirty = true;
        let d = m.data();
        let data = c.to_nbt();
        self.beacon_viewers(pos, d);
        if beam {
            self.broadcast_near(pos_f(pos), 16.0, sound(pos, POWER_SELECT));
        }
        // Bedrock clients show the chosen effects from the block actor; Java's are not told.
        let [x, y, z] = pos;
        let state = self.world.get_block(x, y, z);
        // Block changes go out first, as vanilla sends them before block entity data.
        self.send_block_changes();
        self.broadcast(Event::Fx(crate::game::blockfx::Fx::BlockActor { pos, state, data: Arc::new(data) }));
    }

    /// Everyone with this beacon's screen open sees its current data.
    fn beacon_viewers(&mut self, pos: [i32; 3], d: [i32; 10]) {
        for p in self.players.values_mut() {
            if p.menu.kind == MenuKind::Beacon && p.menu.block == Some(pos) {
                p.menu.work.beacon = [d[0], d[1], d[2]];
            }
        }
    }
}
