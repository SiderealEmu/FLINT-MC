//! Tripwire, ported from vanilla 26.4.1: `TripWireHookBlock` (two hooks facing each other
//! across up to 40 strings attach, and power when a string is pressed) and `TripWireBlock`
//! (string pressed by players, items and other entities, disarmed by shears).

use super::update::*;
use super::*;
use crate::data::behavior::Support;
use crate::game::kind::{self, Kind};

/// Vanilla `WIRE_DIST_MAX`: hooks see 41 blocks ahead.
const WIRE_DIST: i32 = 42;

#[inline]
fn is_hook(state: u16) -> bool {
    kind::of(state) == Kind::TripwireHook
}

#[inline]
fn is_wire(state: u16) -> bool {
    kind::of(state) == Kind::Tripwire
}

fn hook_facing(state: u16) -> u8 {
    kind::get_dir(state, "facing").unwrap_or(NORTH)
}

fn step(p: P, d: u8, n: i32) -> P {
    let (dx, dy, dz) = place::DIRS[d as usize];
    [p[0] + dx * n, p[1] + dy * n, p[2] + dz * n]
}

/// `TripWireBlock.shouldConnectTo`.
pub(super) fn wire_connects(n: u16, d: u8) -> bool {
    if is_hook(n) {
        hook_facing(n) == opposite(d)
    } else {
        is_wire(n)
    }
}

/// `TripWireBlock.getStateForPlacement` / `updateShape`: string joins string and hooks
/// facing it.
pub(super) fn wire_connections(state: u16, nb: impl Fn(u8) -> u16) -> u16 {
    let mut s = state;
    for d in HORIZONTAL {
        s = kind::set_bool(s, place::DIR_NAMES[d as usize], wire_connects(nb(d), d));
    }
    s
}

impl Sim {
    /// `TripWireHookBlock.calculateState`: the hook looks along its facing for a hook facing
    /// back; with string all the way between them both attach, and a pressed, armed string
    /// powers them. `wire_source` is a string that changed (its new state in `wire_state`).
    pub(super) fn hook_calculate(&mut self, p: P, state: u16, destroying: bool, can_update: bool, wire_source: i32, wire_state: Option<u16>) {
        let Some(dir) = kind::get_dir(state, "facing") else { return };
        let was_attached = kind::get_bool(state, "attached");
        let was_powered = kind::get_bool(state, "powered");
        let block = kind::block(state);
        let mut attached = !destroying;
        let mut powered = false;
        let mut receiver = 0;
        let mut wires = [None::<u16>; WIRE_DIST as usize];
        for i in 1..WIRE_DIST {
            let q = step(p, dir, i);
            let mut ws = self.bs(q);
            if is_hook(ws) {
                if hook_facing(ws) == opposite(dir) {
                    receiver = i;
                }
                break;
            }
            if !is_wire(ws) && i != wire_source {
                wires[i as usize] = None;
                attached = false;
            } else {
                if i == wire_source {
                    ws = wire_state.unwrap_or(ws);
                }
                let armed = !kind::get_bool(ws, "disarmed");
                powered |= armed && kind::get_bool(ws, "powered");
                wires[i as usize] = Some(ws);
                if i == wire_source {
                    self.schedule_block(p, block, 10, super::redstone::prio::NORMAL);
                    attached &= armed;
                }
            }
        }
        attached &= receiver > 1;
        powered &= attached;
        let fresh = kind::set_bool(kind::set_bool(registry().blocks[block as usize].default, "attached", attached), "powered", powered);
        if receiver > 0 {
            let q = step(p, dir, receiver);
            let back = opposite(dir);
            self.set_and_update(q, kind::set_dir(fresh, "facing", back));
            self.hook_notify(block, q, back);
            if !is_hook(self.bs(p)) {
                // Vanilla passes the fresh state here, whose facing is the default (north).
                self.hook_removed(fresh, p);
                return;
            }
            self.hook_emit(q, attached, powered, was_attached, was_powered);
        }
        self.hook_emit(p, attached, powered, was_attached, was_powered);
        if !destroying {
            self.set_and_update(p, kind::set_dir(fresh, "facing", dir));
            if can_update {
                self.hook_notify(block, p, dir);
            }
        }
        if was_attached != attached {
            for i in 1..receiver {
                let q = step(p, dir, i);
                if let Some(wd) = wires[i as usize] {
                    let cur = self.bs(q);
                    if is_wire(cur) || is_hook(cur) {
                        self.set_and_update(q, kind::set_bool(wd, "attached", attached));
                    }
                }
            }
        }
    }

    /// `emitState`: the hook's click.
    fn hook_emit(&mut self, p: P, attached: bool, powered: bool, was_attached: bool, was_powered: bool) {
        let (java, bedrock, pitch, event) = if powered && !was_powered {
            ("block.tripwire.click_on", "power.on", 0.6, GameEvent::BlockActivate)
        } else if !powered && was_powered {
            ("block.tripwire.click_off", "power.off", 0.5, GameEvent::BlockDeactivate)
        } else if attached && !was_attached {
            ("block.tripwire.attach", "attach", 0.7, GameEvent::BlockAttach)
        } else if !attached && was_attached {
            ("block.tripwire.detach", "detach", 1.2 / (fastrand::f32() * 0.2 + 0.9), GameEvent::BlockDetach)
        } else {
            return;
        };
        self.play(p, java, bedrock, 0.4, pitch);
        self.game_event_at(event, p, GameCtx::NONE);
    }

    /// `notifyNeighbors`: the hook and the block it hangs on.
    fn hook_notify(&mut self, block: u16, p: P, dir: u8) {
        let way = self.set_out(Some(opposite(dir)), Some(UP));
        self.update_neighbors_way(p, block, 6, way);
        self.update_neighbors_way(rel(p, opposite(dir)), block, 6, way);
    }

    /// `onRemoved`.
    fn hook_removed(&mut self, state: u16, p: P) {
        let attached = kind::get_bool(state, "attached");
        let powered = kind::get_bool(state, "powered");
        if attached || powered {
            self.hook_calculate(p, state, true, false, -1, None);
        }
        if powered {
            self.hook_notify(kind::block(state), p, hook_facing(state));
        }
    }

    /// `affectNeighborsAfterRemoval` of a hook.
    pub(super) fn hook_after_removal(&mut self, state: u16, p: P, moved: bool) {
        if !moved {
            self.hook_removed(state, p);
        }
    }

    /// `TripWireHookBlock.updateShape`: a hook falls off when its wall goes.
    pub(super) fn hook_update_shape(&self, state: u16, dir: u8, nstate: u16) -> u16 {
        let f = hook_facing(state);
        if opposite(dir) == f && !crate::data::behavior::sturdy(nstate, f, Support::Full) {
            crate::data::generated::AIR
        } else {
            state
        }
    }

    /// `TripWireBlock.updateSource`: the hooks at the ends of this string recalculate.
    pub(super) fn wire_update_source(&mut self, p: P, state: u16) {
        for dir in [SOUTH, WEST] {
            for i in 1..WIRE_DIST {
                let q = step(p, dir, i);
                let b = self.bs(q);
                if is_hook(b) {
                    if hook_facing(b) == opposite(dir) {
                        self.hook_calculate(q, b, false, true, i, Some(state));
                    }
                    break;
                }
                if !is_wire(b) {
                    break;
                }
            }
        }
    }

    /// `TripWireBlock.onPlace`.
    pub(super) fn wire_on_place(&mut self, state: u16, p: P, old: u16) {
        if kind::block(old) != kind::block(state) {
            self.wire_update_source(p, state);
        }
    }

    /// `TripWireBlock.affectNeighborsAfterRemoval`: breaking string trips the hooks
    /// (unless it was disarmed with shears first).
    pub(super) fn tripwire_after_removal(&mut self, state: u16, p: P, moved: bool) {
        if !moved {
            self.wire_update_source(p, kind::set_bool(state, "powered", true));
        }
    }

    /// `TripWireBlock.playerWillDestroy`: shears disarm the string before it breaks.
    pub(super) fn wire_player_will_destroy(&mut self, id: i32, p: P, state: u16, shears: bool) {
        if is_wire(state) && shears {
            self.set_block_flags(p, kind::set_bool(state, "disarmed", true), fl::INVISIBLE | fl::SKIP_BE_SIDE_EFFECTS);
            self.game_event_at(GameEvent::Shear, p, GameCtx::by(id));
        }
    }

    /// The string's shape (vanilla `TripWireBlock` shapes: low when attached).
    pub(super) fn wire_shape(p: P, state: u16) -> physics::Aabb {
        let (y0, y1) = if kind::get_bool(state, "attached") { (1.0 / 16.0, 2.5 / 16.0) } else { (0.0, 0.5) };
        physics::Aabb { min: [p[0] as f64, p[1] as f64 + y0, p[2] as f64], max: [p[0] as f64 + 1.0, p[1] as f64 + y1, p[2] as f64 + 1.0] }
    }

    /// Entities in the string's shape (`checkPressed` looks at its bounds).
    pub(super) fn wire_pressed_by_entities(&self, p: P, state: u16) -> bool {
        self.entities_touching_box(&Self::wire_shape(p, state))
    }

    /// `TripWireBlock.entityInside`: something went through the string, which `presses` it
    /// or not.
    pub(super) fn wire_entity_inside(&mut self, p: P, state: u16, presses: bool) {
        if presses && !kind::get_bool(state, "powered") && !self.has_block_tick(p, kind::block(state)) {
            self.wire_check_pressed(p, true);
        }
    }

    /// `TripWireBlock.tick`.
    pub(super) fn wire_tick(&mut self, p: P) {
        let state = self.bs(p);
        if is_wire(state) && kind::get_bool(state, "powered") {
            let pressed = self.wire_pressed_by_entities(p, state);
            self.wire_check_pressed(p, pressed);
        }
    }

    /// `TripWireBlock.checkPressed`.
    fn wire_check_pressed(&mut self, p: P, pressed: bool) {
        let mut state = self.bs(p);
        let was = kind::get_bool(state, "powered");
        if pressed != was {
            state = kind::set_bool(state, "powered", pressed);
            self.set_and_update(p, state);
            self.wire_update_source(p, state);
        }
        if pressed {
            self.schedule_block(p, kind::block(state), 10, super::redstone::prio::NORMAL);
        } else if was {
            self.schedule_block(p, kind::block(state), 1, super::redstone::prio::NORMAL);
        }
    }
}
