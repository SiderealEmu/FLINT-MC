//! A quarry that is never dug out.
//!
//! - `/quarry here [blocks]`: the land round you is the quarry, so many blocks to each side (24 if
//!   you do not say), from the sky down to the bedrock.
//! - Every so often (`every`, an hour at first), or when an operator says `/quarry renew`, the ground
//!   trembles for some seconds (`Player::shake_camera`, and `server::make_vibration` for sculk). Then
//!   whoever is in the quarry stands at its edge, and the land is as it was when the world was made
//!   (`server::renew_land`), with all its ore and what lives there.
//! - `/quarry find`: your compass points to it (`Player::set_compass`) until you say it again.
//!
//! `/plugins settings quarry` changes how often that is.

use flint_plugin::color;
use flint_plugin::prelude::*;
use flint_plugin::storage;
use std::collections::BTreeSet;

const SECOND: u32 = 20;
/// How long the ground trembles, in ticks.
const QUAKE: u32 = 5 * SECOND;
/// From how far away one feels it, in blocks from the middle's edge.
const FELT: i32 = 48;

/// Where the quarry is.
#[derive(Clone, Copy)]
struct Quarry {
    middle: BlockPos,
    side: i32,
}

impl Quarry {
    /// The one that was there when the server stopped.
    fn stored() -> Option<Quarry> {
        let dimension = server::dimensions().into_iter().find(|d| Some(&d.id) == storage::get("dimension").as_ref())?.dimension;
        let number = |key: &str| storage::get_as::<i32>(key);
        Some(Quarry { middle: BlockPos::in_dimension(dimension, number("x")?, number("y")?, number("z")?), side: number("side")? })
    }

    fn store(&self) -> Result<(), String> {
        storage::set("dimension", self.middle.dimension.id())?;
        [("x", self.middle.x), ("y", self.middle.y), ("z", self.middle.z), ("side", self.side)].iter().try_for_each(|(key, n)| storage::set(key, n))
    }

    /// Whether somebody is in it, or not farther than that from it.
    fn has(&self, p: &Player, far: i32) -> bool {
        let at = p.location.block();
        let near = |a: i32, b: i32| (a - b).abs() <= self.side + far;
        at.dimension == self.middle.dimension && near(at.x, self.middle.x) && near(at.z, self.middle.z)
    }

    /// Its lowest and its highest corner.
    fn corners(&self) -> Option<(BlockPos, BlockPos)> {
        let land = server::dimensions().into_iter().find(|d| d.dimension == self.middle.dimension)?;
        let corner = |side: i32, y: i32| BlockPos { x: self.middle.x + side, y, z: self.middle.z + side, ..self.middle };
        Some((corner(-self.side, land.lowest), corner(self.side, land.highest)))
    }

    /// Where one stands at its edge.
    fn edge(&self) -> Location {
        let x = self.middle.x + self.side + 2;
        let y = server::highest_block(self.middle.dimension, x, self.middle.z).unwrap_or(self.middle.y);
        Location::in_dimension(self.middle.dimension, x as f64 + 0.5, y as f64 + 1.0, self.middle.z as f64 + 0.5)
    }
}

#[derive(Default)]
struct Digs {
    quarry: Option<Quarry>,
    /// The timer that says when it is time again.
    clock: Option<u32>,
    /// The timer at the end of the trembling, and the number of the land that is being made.
    quake: Option<u32>,
    coming: Option<u32>,
    /// Whose compass points here.
    looking: BTreeSet<i32>,
}

impl Digs {
    /// Wait for the next time from now on.
    fn wind_up(&mut self) {
        if let Some(clock) = self.clock.take() {
            server::cancel_task(clock);
        }
        let every = settings::time("every");
        if every > 0 && self.quarry.is_some() {
            self.clock = Some(server::schedule(every, 0));
        }
    }

    fn tremble(&mut self) -> Result<(), String> {
        let quarry = self.quarry.ok_or("There is no quarry: /quarry here")?;
        if self.quake.is_some() || self.coming.is_some() {
            return Err("It is on its way".into());
        }
        for p in server::online_players().iter().filter(|p| quarry.has(p, FELT)) {
            p.shake_camera(if quarry.has(p, 0) { 2.0 } else { 0.5 }, QUAKE);
            server::play_sound("minecraft:entity.warden.sonic_charge", p.location, 1.0, 0.5, Some(p.id));
            p.send_message(&format!("{}The ground trembles: the quarry fills up", color::GOLD));
        }
        let middle = quarry.middle;
        let at = Location::in_dimension(middle.dimension, middle.x as f64 + 0.5, middle.y as f64, middle.z as f64 + 0.5);
        server::make_vibration(at, "minecraft:explode", None)?;
        self.quake = Some(server::schedule(QUAKE, 0));
        Ok(())
    }

    /// The trembling is over.
    fn renew(&mut self) -> Result<(), String> {
        let Some(quarry) = self.quarry else { return Ok(()) };
        let (low, high) = quarry.corners().ok_or("The quarry's world is gone")?;
        for p in server::online_players().iter().filter(|p| quarry.has(p, 0)) {
            p.teleport(quarry.edge());
        }
        self.coming = Some(server::renew_land(low, high, true)?);
        Ok(())
    }

    fn command(&mut self, sender: &CommandSender, given: &Given) -> Result<String, String> {
        if given.has("find") {
            let p = sender.player().ok_or("Only players have a compass")?;
            if self.looking.remove(&p.id) {
                p.set_compass(None);
                return Ok("Your compass points to the world's spawn again".into());
            }
            p.set_compass(Some(self.quarry.ok_or("There is no quarry yet")?.middle));
            self.looking.insert(p.id);
            return Ok("Your compass points to the quarry".into());
        }
        if sender.player().is_some_and(|p| !p.has_permission("quarry.manage")) {
            return Err("That is up to the operators".into());
        }
        if given.has("renew") {
            return self.tremble().map(|_| "The quarry fills up".into());
        }
        let p = sender.player().ok_or("Stand in the middle of it and say it there")?;
        let quarry = Quarry { middle: p.location.block(), side: given.whole("blocks").unwrap_or(24) as i32 };
        quarry.store()?;
        self.quarry = Some(quarry);
        self.looking.iter().filter_map(|&id| server::get_player(id)).for_each(|p| p.set_compass(Some(quarry.middle)));
        self.wind_up();
        Ok(format!("The land {} blocks round you is the quarry", quarry.side))
    }
}

impl Plugin for Digs {
    fn info(info: PluginInfo) -> PluginInfo {
        info.settings([Setting::time("every", 60 * 60 * SECOND, "How often the quarry fills up by itself. 0: only when an operator says so.")])
    }

    fn enable() -> Result<Self, String> {
        permission::declare("quarry.manage", "Say where the quarry is and when it fills up", 2)?;
        Command::new("quarry")
            .description("A piece of land to dig in that grows back")
            .form([part::word("here")])
            .form([part::word("here"), part::whole("blocks", 4..=128)])
            .form([part::word("renew")])
            .form([part::word("find")])
            .register()?;
        let mut digs = Digs { quarry: Quarry::stored(), ..Digs::default() };
        digs.wind_up();
        Ok(digs)
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        match self.command(&sender, &Command::given()) {
            Ok(said) => server::reply(&said),
            Err(why) => server::reply(&format!("{}{why}", color::RED)),
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, task: u32) -> Outcome {
        if self.quake == Some(task) {
            self.quake = None;
            if let Err(e) = self.renew() {
                flint_plugin::warn!("the quarry stays as it is: {e}");
            }
        } else if self.clock == Some(task) {
            self.wind_up();
            // (One that fills up right now does not have to do it twice.)
            let _ = self.tremble();
        }
        Outcome::Allow
    }

    fn on_land_renewed(&mut self, number: u32, changed: Result<u32, String>) -> Outcome {
        if self.coming == Some(number) {
            self.coming = None;
            match changed {
                Ok(n) => server::broadcast(&format!("{}The quarry is as new: {n} blocks came back", color::GOLD)),
                Err(e) => flint_plugin::warn!("the quarry is not what it was: {e}"),
            }
        }
        Outcome::Allow
    }

    fn on_settings_change(&mut self, _settings: Vec<String>) -> Outcome {
        self.wind_up();
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.looking.remove(&player.id);
        Outcome::Allow
    }
}

flint_plugin::export!(Digs);
