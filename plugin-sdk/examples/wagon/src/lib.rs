//! Freight wagons: moving structures that hoppers load and unload, and that one can shoot at.
//!
//! - `/wagon <blocks>`: a wagon that goes that far the way you look and back again, for ever. It
//!   waits a few seconds at each end. Players and mobs can ride on it (`set_structure_solid`);
//! - the barrel in its middle is for hoppers (`set_structure_hoppers`): put one that points down
//!   above the place where the barrel waits, and it loads the wagon; one below that place unloads
//!   it;
//! - there is a target on its side: hit it with an arrow and the wagon stops where it is, hit it
//!   again and it goes on (`on_structure_shot`). The arrows stick in the wagon and go along.
//!   Snowballs fly through it: that is what cancelling the event does;
//! - `/wagon gone`: the wagon next to you is gone, and drops what was in it.

use flint_plugin::prelude::*;
use std::collections::HashMap;

/// How long a wagon waits at each end, in seconds, and how many ticks it takes for a block.
const WAIT: u32 = 5;
const PACE: f64 = 4.0;

/// Where a wagon goes. It is written on the wagon itself (`set_data`), which is saved with the
/// world, so that this plugin has nothing of its own to remember.
struct Way {
    home: Vec3,
    to: Direction,
    far: f64,
}

impl Way {
    fn of(wagon: i32) -> Option<Way> {
        let said = server::get_data(DataHolder::Entity(wagon), "way")?;
        let mut words = said.split(' ');
        let to = words.next().and_then(|name| Direction::ALL.into_iter().find(|d| d.name() == name))?;
        let mut number = || words.next()?.parse().ok();
        Some(Way { to, far: number()?, home: Vec3::new(number()?, number()?, number()?) })
    }

    fn write(&self, wagon: i32) -> Result<(), String> {
        let Vec3 { x, y, z } = self.home;
        server::set_data(DataHolder::Entity(wagon), "way", Some(&format!("{} {} {x} {y} {z}", self.to.name(), self.far)))
    }

    fn end(&self, out: bool) -> Vec3 {
        let (step, far) = (Vec3::from(self.to), if out { self.far } else { 0.0 });
        Vec3::new(self.home.x + step.x * far, self.home.y, self.home.z + step.z * far)
    }
}

fn long(a: Vec3, b: Vec3) -> f64 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

/// Something written on a wagon that is either there or not.
fn marked(wagon: i32, key: &str) -> bool {
    server::get_data(DataHolder::Entity(wagon), key).is_some()
}
fn mark(wagon: i32, key: &str, on: bool) {
    let _ = server::set_data(DataHolder::Entity(wagon), key, on.then_some("yes"));
}

/// Send a wagon on: to where it was going, or, if it is there, to the other end.
fn go_on(wagon: i32, way: &Way) {
    let Some(now) = server::get_structure(wagon) else { return };
    let at = Vec3::from(now.at);
    let mut out = marked(wagon, "out");
    if long(at, way.end(out)) < 0.1 {
        out = !out;
        mark(wagon, "out", out);
    }
    let end = way.end(out);
    let _ = server::move_structure(wagon, end, Turn::NONE, (long(at, end) * PACE).ceil() as u32);
}

/// A wagon in front of a player, which will go the way they look.
fn build(p: &Player, far: f64) -> Result<(), String> {
    let to = p.facing();
    let step = Vec3::from(to);
    let at =
        Location { x: p.location.x.floor() + 0.5 + 3.0 * step.x, y: p.location.y.floor() + 0.5, z: p.location.z.floor() + 0.5 + 3.0 * step.z, ..p.location };
    let floor = (0..9).map(|i| (i % 3 - 1, i / 3 - 1)).filter(|&side| side != (0, 0));
    let mut blocks: Vec<StructureBlock> = floor.map(|(x, z)| StructureBlock::new(x, 0, z, "minecraft:spruce_planks")).collect();
    blocks.push(StructureBlock::new(0, 0, 0, "minecraft:barrel[facing=up]"));
    // (Beside the way of the barrel, where the hoppers are.)
    let (x, z) = if step.x != 0.0 { (0, 1) } else { (1, 0) };
    blocks.push(StructureBlock::new(x, 1, z, "minecraft:target"));
    let wagon = server::spawn_structure(&blocks, at)?;
    server::set_structure_solid(wagon, true)?;
    server::set_structure_hoppers(wagon, true)?;
    Way { home: at.into(), to, far }.write(wagon)
}

/// The wagon next to a player goes, and what it carries stays there.
fn take_away(p: &Player) -> Result<(), String> {
    let near = |id: &i32| {
        Way::of(*id).is_some()
            && server::get_structure(*id).is_some_and(|s| s.at.dimension == p.location.dimension && long(s.at.into(), p.location.into()) < 6.0)
    };
    let wagon = server::structures().into_iter().find(near).ok_or("There is no wagon next to you")?;
    for item in StructurePos::new(wagon, 0, 0, 0).items().into_iter().flatten().flatten() {
        server::drop_item(&item, p.location)?;
    }
    server::remove_entity(wagon);
    Ok(())
}

#[derive(Default)]
struct Wagons {
    /// How long each wagon has been waiting, in seconds.
    waits: HashMap<i32, u32>,
}

impl Plugin for Wagons {
    fn enable() -> Result<Self, String> {
        Command::new("wagon").description("A freight wagon that goes to and fro").usage("/wagon <blocks>|gone").op_level(2).register()?;
        server::schedule(20, 20);
        Ok(Wagons::default())
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players can do that");
            return Outcome::Allow;
        };
        let done = match args.first().map(String::as_str) {
            Some("gone") => take_away(&p).map(|()| "It is gone"),
            Some(n) => match n.parse::<u16>() {
                Ok(far @ 1..=500) => build(&p, far as f64).map(|()| "Off it goes in a moment"),
                _ => Err("From 1 to 500 blocks".into()),
            },
            None => Err("How many blocks far?".into()),
        };
        match done {
            Ok(words) => server::reply(words),
            Err(e) => server::reply(&format!("§c{e}")),
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, _task: u32) -> Outcome {
        let mut waits = HashMap::new();
        for wagon in server::structures() {
            let Some(way) = Way::of(wagon) else { continue };
            if marked(wagon, "stopped") || server::get_structure(wagon).is_none_or(|s| s.moving) {
                continue;
            }
            match self.waits.get(&wagon).map_or(1, |n| n + 1) {
                WAIT => go_on(wagon, &way),
                n => _ = waits.insert(wagon, n),
            }
        }
        self.waits = waits;
        Outcome::Allow
    }

    fn on_structure_shot(&mut self, projectile: Entity, _shooter: Option<i32>, hit: StructureHit) -> Outcome {
        let wagon = hit.pos.structure;
        let Some(way) = Way::of(wagon) else { return Outcome::Allow };
        if projectile.kind == "minecraft:snowball" {
            return Outcome::Cancel;
        }
        if hit.block.starts_with("minecraft:target") {
            let stop = !marked(wagon, "stopped");
            mark(wagon, "stopped", stop);
            if stop {
                let _ = server::drive_structure(wagon, StructureMotion::STILL);
            } else {
                go_on(wagon, &way);
            }
            let at = Location { x: hit.at.x, y: hit.at.y, z: hit.at.z, ..projectile.location };
            server::play_sound("minecraft:block.bell.use", at, 1.0, if stop { 0.8 } else { 1.2 }, None);
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Wagons);
