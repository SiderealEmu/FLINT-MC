//! Water and lava (vanilla `FlowingFluid`, `WaterFluid`, `LavaFluid`, `LiquidBlock`). The
//! flow itself lands in the fluids part of milestone 7; these are the engine's entry points.

use super::update::*;
use super::*;

impl Sim {
    /// `LiquidBlock.neighborChanged`: lava meeting water hardens; otherwise the fluid ticks.
    pub(super) fn liquid_neighbor_changed(&mut self, _state: u16, _p: P) {}

    /// A fluid inside a block hears that a neighbour changed (`updateShape` schedules a
    /// fluid tick).
    pub(super) fn fluid_shape_update(&mut self, _state: u16, _p: P, _fluid: u8, _dir: u8, _nstate: u16) {}

    /// `LiquidBlock.onPlace`.
    pub(super) fn liquid_on_place(&mut self, _state: u16, _p: P, _old: u16) {}

    /// A scheduled fluid tick (`FluidState.tick`).
    pub(super) fn tick_fluid(&mut self, _state: u16, _p: P) {}
}
