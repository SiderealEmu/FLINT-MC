//! Mobs at doors (vanilla `DoorInteractGoal`, `BreakDoorGoal`, `OpenDoorGoal`): a mob
//! that bumps into a wooden (or copper) door on its path opens it, or beats on it until it
//! gives way. The mob only knows of doors its navigation may plan through
//! (`Navigation.can_open_doors`).

use super::super::brain::tasks::{closer_to_center, mob_door_at};
use super::super::goal::Goal;
use super::super::{Action, Cx, Difficulty, Mob};
use super::nav_of;
use crate::goal_any;

/// The shared part, `DoorInteractGoal`: which door, and whether the mob went through it.
#[derive(Clone, Default)]
struct Door {
    pos: [i32; 3],
    passed: bool,
    dir: [f32; 2],
}

impl Door {
    /// `canUse`: stopped by something, on a path, with a door that opens by hand at one of
    /// the nodes up to the one after next (within 1.5 blocks of the door's corner, as
    /// vanilla measures it), or at the mob's head.
    fn find(&mut self, m: &mut Mob, cx: &Cx) -> bool {
        if !m.h_collision {
            return false;
        }
        let at = m.pos;
        let head = m.block_pos();
        let Some(path) = nav_of(m).path.as_ref().filter(|p| !p.done()) else { return false };
        for n in path.nodes.iter().take(path.next + 2) {
            self.pos = [n.x, n.y + 1, n.z];
            let d2 = (at[0] - n.x as f64).powi(2) + (at[2] - n.z as f64).powi(2);
            if d2 <= 2.25 && mob_door_at(cx, self.pos).is_some() {
                return true;
            }
        }
        self.pos = [head[0], head[1] + 1, head[2]];
        mob_door_at(cx, self.pos).is_some()
    }

    fn towards(&self, m: &Mob) -> [f32; 2] {
        [(self.pos[0] as f64 + 0.5 - m.pos[0]) as f32, (self.pos[2] as f64 + 0.5 - m.pos[2]) as f32]
    }
    fn start(&mut self, m: &Mob) {
        self.passed = false;
        self.dir = self.towards(m);
    }
    /// `tick`: through once the door is behind it.
    fn tick(&mut self, m: &Mob) {
        let now = self.towards(m);
        if self.dir[0] * now[0] + self.dir[1] * now[1] < 0.0 {
            self.passed = true;
        }
    }
    fn open(&self, cx: &Cx) -> bool {
        mob_door_at(cx, self.pos) == Some(true)
    }
}

/// `OpenDoorGoal`: open the door, and shut it a second later or once through. Without
/// `close` it lets go of the door at once (which shuts it, as in vanilla).
#[derive(Clone)]
pub struct OpenDoor {
    door: Door,
    close: bool,
    forget: i32,
}

impl OpenDoor {
    pub fn new(close: bool) -> OpenDoor {
        OpenDoor { door: Door::default(), close, forget: 0 }
    }
    fn set_open(&self, m: &Mob, cx: &mut Cx, open: bool) {
        cx.push(Action::Door { id: m.id, pos: self.door.pos, open, unless_used: false });
    }
}

impl Goal for OpenDoor {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.door.find(m, cx)
    }
    fn can_continue(&mut self, _m: &mut Mob, _cx: &mut Cx) -> bool {
        self.close && self.forget > 0 && !self.door.passed
    }
    fn start(&mut self, m: &mut Mob, cx: &mut Cx) {
        // Vanilla leaves `passed` as the last door left it (`start` does not call `super`).
        self.forget = 20;
        self.set_open(m, cx, true);
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.set_open(m, cx, false);
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.forget -= 1;
        self.door.tick(m);
    }
    goal_any!();
}

/// `BreakDoorGoal.getDoorBreakTime`: 12 seconds (the shorter time vindicators ask for never
/// counts).
pub const DOOR_BREAK_TIME: i32 = 240;
/// Ticks an arm swing lasts (`isSwinging`).
const SWING: u64 = 6;

/// `BreakDoorGoal`: beat on a closed door for 12 seconds until it breaks, on the
/// difficulties in `valid` and only with mob griefing.
#[derive(Clone)]
pub struct BreakDoor {
    door: Door,
    valid: fn(Difficulty) -> bool,
    time: i32,
    /// `lastBreakProgress` (kept from door to door, as in vanilla).
    progress: i32,
    swung: u64,
}

impl BreakDoor {
    pub fn new(valid: fn(Difficulty) -> bool) -> BreakDoor {
        BreakDoor { door: Door::default(), valid, time: 0, progress: -1, swung: 0 }
    }
    fn crack(&self, m: &Mob, cx: &mut Cx, stage: i32) {
        let ticks = DOOR_BREAK_TIME as u16;
        cx.push(Action::CrackBlock { by: m.id, pos: self.door.pos, stage: stage as i8, ticks });
    }
}

impl Goal for BreakDoor {
    fn can_use(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.door.find(m, cx) && cx.mob_griefing && (self.valid)(cx.difficulty) && !self.door.open(cx)
    }
    fn can_continue(&mut self, m: &mut Mob, cx: &mut Cx) -> bool {
        self.time <= DOOR_BREAK_TIME && !self.door.open(cx) && closer_to_center(self.door.pos, m.pos, 2.0) && (self.valid)(cx.difficulty)
    }
    fn start(&mut self, m: &mut Mob, _cx: &mut Cx) {
        self.door.start(m);
        self.time = 0;
    }
    fn stop(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.crack(m, cx, -1);
    }
    fn every_tick(&self) -> bool {
        true
    }
    fn tick(&mut self, m: &mut Mob, cx: &mut Cx) {
        self.door.tick(m);
        if m.rng.int(20) == 0 {
            // The blow on the door (Bedrock's level event 1010).
            cx.push(Action::LevelEvent { pos: self.door.pos, java: 1019, bedrock: 1010, data: 0 });
            if cx.tick >= self.swung + SWING {
                self.swung = cx.tick;
                cx.push(Action::Swing { id: m.id, offhand: false });
            }
        }
        self.time += 1;
        let progress = (self.time as f32 / DOOR_BREAK_TIME as f32 * 10.0) as i32;
        if progress != self.progress {
            self.crack(m, cx, progress);
            self.progress = progress;
        }
        if self.time == DOOR_BREAK_TIME && (self.valid)(cx.difficulty) {
            // The upper half goes; the lower one breaks with it (and drops the door).
            cx.push(Action::RemoveBlock { pos: self.door.pos });
            if !m.silent {
                cx.push(Action::LevelEvent { pos: self.door.pos, java: 1021, bedrock: 1012, data: 0 });
            }
        }
    }
    goal_any!();
}
