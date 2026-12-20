//! `/ride` (vanilla `RideCommand`) on the riding API in sim/riding.rs.

use super::*;

impl Sim {
    pub(super) fn cmd_ride(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let target = self.arg_entity(a, "target", src)?;
        if a.path().contains(&"dismount") {
            // `dismount`
            let Some(vehicle) = self.vehicle_of(target) else {
                return Err(CmdError::tr("commands.ride.not_riding", vec![self.display_name(target)]));
            };
            let (tn, vn) = (self.display_name(target), self.display_name(vehicle));
            self.stop_riding(target);
            self.ok(src, Text::tr("commands.ride.dismount.success", vec![tn, vn]), true);
            return Ok(1);
        }
        // `mount`
        let vehicle = self.arg_entity(a, "vehicle", src)?;
        if let Some(current) = self.vehicle_of(target) {
            return Err(CmdError::tr("commands.ride.already_riding", vec![self.display_name(target), self.display_name(current)]));
        }
        if self.players.contains_key(&vehicle) {
            return Err(CmdError::key("commands.ride.mount.failure.cant_ride_players"));
        }
        // `getSelfAndPassengers().anyMatch(e -> e == vehicle)`.
        if vehicle == target || self.indirect_passengers(target).contains(&vehicle) {
            return Err(CmdError::key("commands.ride.mount.failure.loop"));
        }
        // Non-players found by a selector are in the active level; players can be elsewhere.
        let dim_of = |s: &Sim, id: i32| s.players.get(&id).map_or(s.world.dim(), |p| p.snap.dim);
        if dim_of(self, target) != dim_of(self, vehicle) {
            return Err(CmdError::key("commands.ride.mount.failure.wrong_dimension"));
        }
        if !self.start_riding(target, vehicle, true) {
            return Err(CmdError::tr("commands.ride.mount.failure.generic", vec![self.display_name(target), self.display_name(vehicle)]));
        }
        let (tn, vn) = (self.display_name(target), self.display_name(vehicle));
        self.ok(src, Text::tr("commands.ride.mount.success", vec![tn, vn]), true);
        Ok(1)
    }
}
