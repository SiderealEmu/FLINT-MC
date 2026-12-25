//! What two of vanilla's start options ask for: `--demo` (`DemoMode`: a world that can be played for
//! five days) and `--bonusChest`.

use super::*;
use crate::text::Text;
use crate::world::worldgen::feature::{self, level::P};
use crate::world::worldgen::rand::Random;

/// The demo is over after so many ticks.
const PLAY_TICKS: u64 = 120_500;
const DAY: u64 = 24_000;
/// What vanilla's client shows when it is told `DEMO_EVENT` with these numbers.
const DEMO_EVENT: u8 = 5;
const WELCOME: f32 = 0.0;
const HOW_TO_MOVE: f32 = 101.0;
const HOW_TO_JUMP: f32 = 102.0;
const HOW_TO_OPEN_INVENTORY: f32 = 103.0;
const FIVE_DAYS_OVER: f32 = 104.0;

/// How far a player is in the demo. It begins anew with every life.
#[derive(Default)]
pub(super) struct Played {
    ticks: u32,
    welcomed: bool,
    since_reminder: u32,
}

impl Sim {
    /// Each tick, when the levels are through (`DemoMode.tick`).
    pub(super) fn tick_demo(&mut self) {
        if !self.cmd.admin.settings.demo {
            return;
        }
        let time = self.world.game_time();
        let (day, of_day) = (time / DAY + 1, time % DAY);
        let show = |p: &player::Player, what: f32| {
            if p.snap.edition == Edition::Java {
                p.send(Event::GameEvent { event: DEMO_EVENT, value: what });
            } else if let Some(key) = match what {
                WELCOME => Some("demo.help.fullWrapped"),
                FIVE_DAYS_OVER => Some("demo.demoExpired"),
                _ => None,
            } {
                // (Bedrock's game knows no demo of a server.)
                p.send(Event::Message { text: Arc::new(Text::key(key)), overlay: false });
            }
        };
        let say = |p: &player::Player, key: &str| p.send(Event::Message { text: Arc::new(Text::key(key)), overlay: false });
        for p in self.players.all() {
            let c = &mut self.cmd.conns.entry(p.snap.id).or_default().demo;
            c.ticks += 1;
            if !c.welcomed && c.ticks > 20 {
                c.welcomed = true;
                show(p, WELCOME);
            }
            if time > PLAY_TICKS {
                c.since_reminder += 1;
            }
            match (day, of_day) {
                (6, 500) => show(p, FIVE_DAYS_OVER),
                (1..=5, 500) => say(p, &format!("demo.day.{day}")),
                (1, 100) => show(p, HOW_TO_MOVE),
                (1, 175) => show(p, HOW_TO_JUMP),
                (1, 250) => show(p, HOW_TO_OPEN_INVENTORY),
                (5, 22_000) => say(p, "demo.day.warning"),
                _ => {}
            }
        }
    }

    pub(super) fn demo_is_over(&self, now: u64) -> bool {
        self.cmd.admin.settings.demo && now > PLAY_TICKS
    }

    /// A life begins.
    pub(super) fn demo_begins(&mut self, id: i32) {
        if let Some(c) = self.cmd.conns.get_mut(&id) {
            c.demo = Played::default();
        }
    }

    /// Whether the demo is over for what a player does: then nothing comes of digging and of using things.
    pub(super) fn demo_refuses(&mut self, msg: &ToGame) -> bool {
        if !self.knows().map_or_else(|| self.demo_is_over(self.world.game_time()), |s| s.demo_over) {
            return false;
        }
        let (id, seq, blocks) = match *msg {
            ToGame::Dig { id, seq, .. } => (id, seq, Vec::new()),
            ToGame::UseItemOn { id, x, y, z, face, seq, .. } => (id, seq, vec![[x, y, z], commands::face_step([x, y, z], face)]),
            ToGame::UseItem { id, seq, .. } => (id, seq, Vec::new()),
            _ => return false,
        };
        blocks.into_iter().for_each(|b| self.resend_block(id, b));
        self.ack(id, seq);
        let since = &mut self.cmd.conns.entry(id).or_default().demo.since_reminder;
        if *since > 100 {
            *since = 0;
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Message { text: Arc::new(Text::key("demo.reminder")), overlay: false });
            }
        }
        true
    }

    /// The first tick of a new world made with `--bonusChest`: the chest is put near its spawn
    /// (`MinecraftServer.setInitialSpawn`).
    pub(super) fn give_bonus_chest(&mut self) {
        if !std::mem::take(&mut self.cmd.admin.settings.bonus_chest) {
            return;
        }
        self.enter(Dim::Overworld);
        let at = self.world.spawn_point();
        if at.dim != self.world.dim() {
            return;
        }
        let c = crate::world::ChunkPos::of_block(at.pos[0], at.pos[2]);
        for (x, z) in (-1..=1).flat_map(|z| (-1..=1).map(move |x| (x, z))) {
            self.world.read_chunk(crate::world::ChunkPos { x: c.x + x, z: c.z + z }, |_| ());
        }
        let mut random = Random::legacy(fastrand::i64(..));
        let placed = feature::configured_ref("minecraft:bonus_chest").ok().and_then(|f| {
            self.with_gen_region(c.x, c.z, false, |l| f.place(feature::Features::get(), l, &mut random, P::new(at.pos[0], at.pos[1], at.pos[2])))
        });
        if placed != Some(true) {
            log::warn!("There was no place for the bonus chest near the spawn");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Dig;
    use crate::game::sim::environment_tests::join;
    use crate::game::sim::redstone_tests::sim;

    #[test]
    fn five_days_to_play() {
        let mut t = sim("demo");
        t.cmd.admin.settings.demo = true;
        let (id, mut rx) = join(&mut t, [0.5, -60.0, 0.5]);
        t.players.get_mut(&id).unwrap().gamemode = 1;
        let mut told = move || {
            let mut out = Vec::new();
            while let Ok(e) = rx.try_recv() {
                match &*e {
                    Event::GameEvent { event: DEMO_EVENT, value } => out.push(value.to_string()),
                    Event::Message { text, .. } if format!("{:?}", text.0).contains("demo.") => out.push(text.to_plain()),
                    _ => {}
                }
            }
            out
        };
        let mut at = |t: &mut Sim, time: u64| {
            t.world.set_game_time(time);
            t.tick_demo();
            told()
        };
        (0..20).for_each(|n| assert!(at(&mut t, n).is_empty()));
        assert_eq!(at(&mut t, 20), ["0"]);
        assert_eq!(at(&mut t, 100), ["101"]);
        assert_eq!(at(&mut t, 500), ["This demo will last five game days. Do your best!"]);
        assert_eq!(at(&mut t, 4 * DAY + 22_000), ["Your time is almost up!"]);
        assert_eq!(at(&mut t, PLAY_TICKS), ["104"]);
        let dig = |t: &mut Sim, x: i32| {
            t.take(ToGame::Dig { id, action: Dig::Start, x, y: -61, z: 0, face: 1, seq: 1 });
            t.world.get_block(x, -61, 0) == crate::data::generated::AIR
        };
        assert!(dig(&mut t, 1), "one may still dig");
        for n in 1..=101 {
            assert!(at(&mut t, PLAY_TICKS + n).is_empty());
        }
        assert!(!dig(&mut t, 2), "it is over");
        assert_eq!(at(&mut t, PLAY_TICKS + 102), ["The demo time has expired. Buy the game to continue or start a new world!"]);
        assert!(!dig(&mut t, 2) && at(&mut t, PLAY_TICKS + 103).is_empty(), "told now and then");
    }
}
