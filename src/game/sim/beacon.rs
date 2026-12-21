//! Beacons (vanilla `BeaconBlockEntity.tick`): every four seconds a beacon whose beam reaches
//! the sky counts the levels of the pyramid under it and gives its effects to the players in
//! range. The beam is checked in one pass at that moment, where vanilla walks up ten blocks a
//! tick; the outcome is the same.

use super::*;
use crate::game::effect::Effect;
use crate::game::machine::{Beacon, Machine};

/// Java and Bedrock names of the beacon's sounds.
pub(super) const ACTIVATE: (&str, &str) = ("block.beacon.activate", "beacon.activate");
pub(super) const DEACTIVATE: (&str, &str) = ("block.beacon.deactivate", "beacon.deactivate");
const AMBIENT: (&str, &str) = ("block.beacon.ambient", "beacon.ambient");
const POWER_SELECT: (&str, &str) = ("block.beacon.power_select", "beacon.power");

/// A beacon sound at the block (vanilla plays them at full volume and pitch).
pub(super) fn sound(pos: [i32; 3], s: (&'static str, &'static str)) -> Event {
    Event::Sound { java: s.0, bedrock: s.1, pos: pos_f(pos), volume: 1.0, pitch: 1.0 }
}

impl Sim {
    pub(super) fn tick_beacon(&mut self, pos: [i32; 3]) {
        let [x, y, z] = pos;
        {
            let Some(c) = self.containers.get_mut(&pos) else { return };
            let Some(Machine::Beacon(b)) = &mut c.machine else { return };
            if !b.checked {
                b.checked = true;
                if self.world.block_entity(x, y, z).is_none() {
                    // A new beacon: give it a block entity, so it ticks again after a restart.
                    c.machine_dirty = true;
                }
            }
        }
        if self.tick % 80 != 0 {
            return;
        }
        let beam = self.beam_reaches_sky(pos);
        let levels = beam.then(|| self.pyramid_levels(pos));
        let Some(c) = self.containers.get_mut(&pos) else { return };
        let Some(m @ Machine::Beacon(_)) = &mut c.machine else { return };
        let Machine::Beacon(b) = m else { return };
        let prev = b.levels;
        // A blocked beam leaves the levels as they were (vanilla only recounts with a beam).
        if let Some(l) = levels {
            b.levels = l;
        }
        b.beam = beam;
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
        if prev == 0 && now > 0 {
            self.broadcast_near(pos_f(pos), 16.0, sound(pos, ACTIVATE));
            // `ConstructBeaconTrigger` for the players (not spectators) whose box touches
            // AABB(x, y - 4, z, x, y, z).inflate(10, 5, 10).
            let (bx, by, bz) = (x as f64, y as f64, z as f64);
            let mut near: Vec<i32> = self
                .players
                .values()
                .filter(|p| {
                    let (px, py, pz) = (p.snap.pos.x, p.snap.pos.y, p.snap.pos.z);
                    if p.gamemode == 3 {
                        return false;
                    }
                    px + 0.3 > bx - 10.0 && px - 0.3 < bx + 10.0 && py + 1.8 > by - 9.0 && py < by + 5.0 && pz + 0.3 > bz - 10.0 && pz - 0.3 < bz + 10.0
                })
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

    /// Whether nothing opaque stands between the beacon and the sky (bedrock lets the beam
    /// through, as in vanilla; glass and stained glass colour it).
    fn beam_reaches_sky(&self, [x, y, z]: [i32; 3]) -> bool {
        let r = registry();
        (y + 1..crate::world::MIN_Y + crate::world::HEIGHT).all(|by| {
            let s = self.world.get_block(x, by, z);
            r.info(s).dampening < 15 || r.block_of(s).name == "bedrock"
        })
    }

    /// Vanilla `updateBase`: how many complete layers of beacon base blocks lie under it.
    fn pyramid_levels(&self, [x, y, z]: [i32; 3]) -> i32 {
        let Some(base) = tags().block("beacon_base_blocks") else { return 0 };
        let r = registry();
        let mut levels = 0;
        for step in 1..=4 {
            let ly = y - step;
            if ly < crate::world::MIN_Y {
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
        let top = (crate::world::HEIGHT) as f64;
        let (min, max) = ([bx - range, by - range, bz - range], [bx + 1.0 + range, by + 1.0 + range + top, bz + 1.0 + range]);
        let amp = if levels >= 4 && Some(primary) == secondary { 1 } else { 0 };
        let duration = (9 + levels * 2) * 20;
        let ids: Vec<i32> = self
            .players
            .values()
            .filter(|p| p.gamemode != 3 && !p.dead)
            .filter(|p| {
                let q = &p.snap.pos;
                q.x - 0.3 < max[0] && q.x + 0.3 > min[0] && q.y < max[1] && q.y + 1.8 > min[1] && q.z - 0.3 < max[2] && q.z + 0.3 > min[2]
            })
            .map(|p| p.snap.id)
            .collect();
        let effect = |id: u8, amplifier: u8| Effect { ambient: true, ..Effect::new(id, duration, amplifier) };
        for &id in &ids {
            self.add_effect(id, effect(primary, amp));
        }
        if let Some(s) = secondary.filter(|&s| levels >= 4 && s != primary) {
            for &id in &ids {
                self.add_effect(id, effect(s, 0));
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
        // Bedrock clients show the chosen effects from the block actor.
        let [x, y, z] = pos;
        let state = self.world.get_block(x, y, z);
        // Block changes go out first, as vanilla sends them before block entity data.
        self.send_block_changes();
        self.broadcast(Event::BlockEntityData { x, y, z, state, ty: "beacon", data: Arc::new(data) });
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
