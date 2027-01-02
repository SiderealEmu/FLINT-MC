//! Two whole games that share a world.

use super::lead::{Basis, Lead};
use super::owners::Tile;
use super::{Seat, helper};
use crate::config::Config;
use crate::game::post::{Rx, post};
use crate::game::{Edition, Event, GameHandle, JoinInfo, Settings, ToGame};
use crate::link::frames::pipe;
use crate::world::view::Viewer;
use crate::world::{ChunkPos, GenOptions, World, Worlds};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

struct Machine {
    seat: Arc<Seat>,
    game: GameHandle,
    worlds: Arc<Worlds>,
}

impl Machine {
    fn start(seat: Arc<Seat>, dir: &Path, first_tick: u64) -> Machine {
        let world = World::open_prepared(dir, 4, 256, &GenOptions::flat(), None).unwrap();
        seat.take(&world);
        let worlds = Worlds::new(world.clone());
        seat.know(&worlds);
        world.search_spawn();
        let game = crate::game::spawn(worlds.clone(), Settings { seat: Some(seat.clone()), first_tick, first_entity_id: (seat.me() as i32) << 26, ..Settings::default() });
        Machine { seat, game, worlds }
    }

    async fn run(&self, c: &str) -> String {
        let said: String = self.game.server_command(c.into(), true).await.iter().map(|t| t.to_string() + "\n").collect();
        println!("{}: {c}: {}", self.seat.me(), said.trim());
        said
    }
}

/// A world with a lead and a helper.
struct Two {
    dir: PathBuf,
    lead: Machine,
    helper: Machine,
}

async fn soon(what: &str, mut is: impl AsyncFnMut() -> bool) {
    let till = Instant::now() + Duration::from_secs(20);
    while !is().await {
        assert!(Instant::now() < till, "not so: {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

impl Two {
    async fn start(name: &str) -> Two {
        let dir = std::env::temp_dir().join(format!("flint-two-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let basis = Basis { settings: String::new(), view_distance: 6, difficulty: "normal".into(), hardcore: false, secret: String::new() };
        let lead = Machine::start(Lead::seat(basis), &dir.join("lead"), 0);
        let (a, b) = tokio::io::duplex(1 << 16);
        lead.seat.lead().unwrap().serve(pipe(a), "a test".into(), None).unwrap();
        let mut w = helper::join(pipe(b)).await.unwrap();
        let cfg = w.unpack(&dir.join("joined"), &Config::default()).unwrap();
        let helper = Machine::start(w.seat.clone(), Path::new(&cfg.world), w.tick());
        soon("it is ready", async || lead.seat.lead().unwrap().ready() == 1).await;
        Two { dir, lead, helper }
    }

    async fn end(self) {
        self.helper.game.stop().await;
        self.helper.worlds.open().iter().for_each(|w| _ = w.save_all());
        self.helper.seat.helper().unwrap().leave();
        soon("it is gone", async || self.lead.seat.lead().unwrap().is_alone()).await;
        self.lead.game.stop().await;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Player {
    game: GameHandle,
    info: JoinInfo,
    rx: Rx<Arc<Event>>,
    _view: Viewer,
}

/// What the log says.
struct Said;

impl log::Log for Said {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, r: &log::Record) {
        if r.target().starts_with("flint") {
            println!("  [{}] {}", std::thread::current().name().unwrap_or_default(), r.args());
        }
    }
    fn flush(&self) {}
}

async fn join(m: &Machine, name: &str, n: u128) -> Player {
    let (tx, rx) = post();
    let joins = m.game.join_here(Uuid::from_u128(n), name.into(), Edition::Java, Arc::new([]), None, None, None, None, tx);
    let info = tokio::time::timeout(Duration::from_secs(20), joins).await.expect("they can join").unwrap();
    let mut view = Viewer::default();
    let at = ChunkPos::of_block(info.spawn.x as i32, info.spawn.z as i32);
    view.look(&info.world, at, 4);
    m.game.send(ToGame::Loaded { id: info.id });
    Player { game: m.game.clone(), info, rx, _view: view }
}

impl Player {
    async fn hears(&mut self, what: &str) {
        let till = Instant::now() + Duration::from_secs(20);
        loop {
            let e = tokio::time::timeout_at(till.into(), self.rx.recv()).await.unwrap_or_else(|_| panic!("{what} was never heard")).expect("the game goes on");
            if format!("{e:?}").contains(what) {
                return;
            }
        }
    }

    fn leaves(self) {
        self.game.send(ToGame::Leave { id: self.info.id });
    }
}

#[test]
fn two_machines_run_one_world() {
    let _ = log::set_logger(&Said).map(|()| log::set_max_level(log::LevelFilter::Info));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async {
        let two = Two::start("world").await;
        let (lead, helper) = (&two.lead, &two.helper);
        {
            let all = lead.seat.lead().unwrap().clone();
            tokio::spawn(async move {
                let mut last = String::new();
                loop {
                    let now = all.told();
                    if now != last {
                        println!("  {now}");
                        last = now;
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            });
        }
        let owner = |x: i32, z: i32| lead.seat.lead().unwrap().owner(Tile::of_chunk(0, x >> 4, z >> 4));
        let _home = join(lead, "home", 1).await;
        soon("the lead has what its player is at", async || owner(0, 0) == Some(0)).await;
        // Something far away from there.
        let far = join(lead, "far", 2).await;
        lead.run("tp far 2000 -60 2000").await;
        soon("they are there", async || lead.run("execute at far run setblock 2003 -60 2003 chest{Items:[{Slot:0b,id:\"minecraft:dirt\",count:7}]}").await.contains("Changed")).await;
        lead.run("execute at far run summon pig 2005 -60 2005 {NoAI:1b,CustomName:\"Oink\"}").await;
        far.leaves();
        // (Until then it is the lead's player who counts there, and whoever wants that land is sent to it.)
        let on = |m: u32| lead.seat.lead().unwrap().load(m);
        soon("it is known that they are gone", async || on(0) == 1).await;
        // On the other machine they go on where they were.
        let mut far = join(helper, "far", 2).await;
        assert_eq!((far.info.spawn.x, far.info.spawn.z), (2000.5, 2000.5));
        assert_eq!(owner(2000, 2000), Some(helper.seat.me()));
        assert_eq!(owner(0, 0), Some(0));
        soon("the chest is there", async || helper.run("data get block 2003 -60 2003 Items[0].count").await.contains('7')).await;
        soon("the pig is there", async || helper.run("execute if entity @e[type=pig,name=Oink]").await.contains("passed")).await;
        assert!(lead.run("execute if entity @e[type=pig,name=Oink]").await.contains("failed"), "and only there");
        // One pace, and the same for everybody.
        lead.run("time set 6000").await;
        lead.run("weather thunder 5000").await;
        lead.run("gamerule keep_inventory true").await;
        lead.run("difficulty hard").await;
        lead.run("worldborder set 7000").await;
        far.hears("keep_inventory").await;
        far.hears("Border").await;
        for (c, is) in [("gamerule keep_inventory", "true"), ("difficulty", "Hard"), ("worldborder get", "7000")] {
            let said = helper.run(c).await;
            assert!(said.contains(is), "{c}: {said}");
        }
        // The scoreboard is one: what the lead has it do is there, and what happens here is known there.
        for c in ["scoreboard objectives add n dummy", "scoreboard objectives setdisplay sidebar n", "scoreboard players set #all n 5", "team add red", "team join red far", "bossbar add b \"Bar\"", "bossbar set b value 30"] {
            lead.run(c).await;
        }
        far.hears("DisplayObjective").await;
        soon("the score is there", async || helper.run("scoreboard players get #all n").await.contains('5')).await;
        for _ in 0..3 {
            helper.run("scoreboard players add #all n 1").await;
        }
        soon("it is known", async || lead.run("scoreboard players get #all n").await.contains('8')).await;
        assert!(helper.run("execute if entity @a[name=far,team=red]").await.contains("passed"));
        helper.run("team leave far").await;
        soon("they are on no team", async || lead.run("team list red").await.contains("no members")).await;
        lead.run("scoreboard objectives remove n").await;
        soon("it is gone", async || helper.run("scoreboard objectives list").await.contains("no objectives")).await;
        soon("the bar is there", async || helper.run("bossbar get b value").await.contains("30")).await;
        // Everybody is on everybody's list, and hears what is said.
        assert!(helper.run("list").await.contains("home"));
        lead.run("say hello there").await;
        far.hears("hello there").await;
        let at = |m: &Machine| m.worlds.overworld.game_time();
        let (a, b) = (at(lead), at(helper));
        assert!(a.abs_diff(b) <= 1, "{a} {b}");
        tokio::time::sleep(Duration::from_secs(1)).await;
        let (c, d) = (at(lead), at(helper));
        assert!(c >= a + 15 && c.abs_diff(d) <= 1, "{a} {b} {c} {d}");
        // What is done there is there for whoever comes later, wherever that is.
        helper.run("setblock 2003 -60 2004 gold_block").await;
        helper.run("data merge entity @e[type=pig,limit=1] {CustomName:\"Grunt\"}").await;
        assert_eq!(on(1), 1);
        far.leaves();
        soon("it is known that they are gone from there", async || on(1) == 0).await;
        // Somebody else gets there from the lead.
        lead.run("tp home 2000 -60 2000").await;
        soon("the land has come back", async || owner(2000, 2000) == Some(0)).await;
        soon("the block is there", async || lead.run("execute if block 2003 -60 2004 gold_block").await.contains("passed")).await;
        soon("the pig as well", async || lead.run("execute if entity @e[type=pig,name=Grunt]").await.contains("passed")).await;
        two.end().await;
    });
}

/// A helper whose power is cut takes at most the last moments with it, and what it had goes on from one moment.
#[test]
fn a_lost_helper_goes_back_to_one_moment() {
    let _ = log::set_logger(&Said).map(|()| log::set_max_level(log::LevelFilter::Info));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async {
        let two = Two::start("lost").await;
        let (lead, helper) = (&two.lead, &two.helper);
        let all = lead.seat.lead().unwrap().clone();
        let _home = join(lead, "home", 1).await;
        let far = join(lead, "far", 2).await;
        lead.run("tp far 2000 -60 2000").await;
        soon("they are there", async || lead.run("execute at far run setblock 2003 -60 2003 chest").await.contains("Changed")).await;
        far.leaves();
        soon("it is known that they are gone", async || all.load(0) == 1).await;
        let far = join(helper, "far", 2).await;
        soon("the chest is there", async || helper.run("execute if block 2003 -60 2003 chest").await.contains("passed")).await;
        // One after the other, the same number in the chest and in their hand.
        let began = Instant::now();
        let mut n = 0;
        while began.elapsed() < Duration::from_secs(4) && n < 64 {
            n += 1;
            helper.game.server_command(format!("data merge block 2003 -60 2003 {{Items:[{{Slot:0b,id:\"minecraft:dirt\",count:{n}}}]}}"), true).await;
            helper.game.server_command(format!("item replace entity far hotbar.0 with dirt {n}"), true).await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let pace = began.elapsed() / n;
        helper.seat.helper().unwrap().dies();
        drop(far);
        soon("it is gone", async || all.is_alone()).await;
        let _far = join(lead, "far", 2).await;
        let number = |s: String| s.trim().rsplit(' ').next().and_then(|w| w.trim_end_matches('b').parse::<u32>().ok());
        let mut found = (None, None);
        soon("the chest is there as well", async || {
            found.0 = number(lead.run("data get block 2003 -60 2003 Items[0].count").await);
            found.1 = number(lead.run("data get entity far Inventory[0].count").await);
            found.0.is_some() && found.1.is_some()
        })
        .await;
        let (chest, hand) = (found.0.unwrap(), found.1.unwrap());
        assert!(chest.abs_diff(hand) <= 1, "of {n}: {chest} in the chest, {hand} in the hand");
        assert!(pace * (n - chest) < Duration::from_secs(3), "of {n}, {chest} are left: {:?} are lost", pace * (n - chest));
        helper.game.stop().await;
        lead.game.stop().await;
        let _ = std::fs::remove_dir_all(&two.dir);
    });
}
