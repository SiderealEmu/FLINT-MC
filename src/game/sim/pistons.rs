//! Pistons (vanilla `PistonBaseBlock`, `PistonStructureResolver`, `MovingPistonBlock`).

use super::update::*;
use super::*;

impl Sim {
    /// Piston block events (`PistonBaseBlock.triggerEvent`).
    pub(super) fn piston_trigger_event(&mut self, _state: u16, _p: P, _a: i32, _b: i32) -> bool {
        false
    }
}
