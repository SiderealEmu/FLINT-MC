//! Real games, as they run on a server, that are written down and played again.

use super::journaled::{Played, Wanted, play_with, unpack};
use super::*;
use crate::journal::{Head, Log};
use crate::world::{GenOptions, Worlds};
use parking_lot::Mutex;
use std::path::{Path, PathBuf};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("flint-journal-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Somebody who walks about, digs and hits, as fast as the game goes.
async fn bot(game: crate::game::GameHandle, n: u128, bye: Arc<std::sync::atomic::AtomicBool>) {
    let (tx, mut rx) = crate::game::post::post();
    let info = game.join(Uuid::from_u128(77 + n), format!("bot{n}").into(), Edition::Java, Arc::new([]), None, None, tx).await.unwrap();
    let (id, mut at, mut placed) = (info.id, info.spawn, 0);
    let mut view = crate::world::view::Viewer::default();
    let mut world = info.world.clone();
    game.send(ToGame::Loaded { id });
    let mut dice = fastrand::Rng::with_seed(n as u64);
    while !bye.load(std::sync::atomic::Ordering::Relaxed) {
        while let Ok(e) = rx.try_recv() {
            if let Some(p) = e.places() {
                (at, placed) = (*p, placed + 1);
            }
            if let Event::ChangeDimension(d) = &*e {
                world = d.world.clone();
            }
        }
        // (A connection asks for the land it sends.)
        view.look(&world, crate::world::ChunkPos::of_block(at.x.floor() as i32, at.z.floor() as i32), 6);
        at.x += dice.f64() * 0.5 - 0.2;
        at.z += dice.f64() * 0.5 - 0.25;
        at.yaw = dice.f32() * 360.0;
        game.send(ToGame::Move { id, pos: at, placed, turns: true });
        let (x, y, z) = (at.x.floor() as i32 + dice.i32(-2..=2), at.y.floor() as i32 - 1, at.z.floor() as i32 + dice.i32(-2..=2));
        match dice.u8(..12) {
            0 => game.send(ToGame::Dig { id, action: crate::game::Dig::Start, x, y, z, face: 1, seq: 0 }),
            1 => game.send(ToGame::Dig { id, action: crate::game::Dig::Finish, x, y, z, face: 1, seq: 0 }),
            2 => game.send(ToGame::UseItemOn { id, hand: 0, x, y, z, face: 1, cursor: [0.5, 1.0, 0.5], sneaking: false, seq: 0 }),
            3 => game.send(ToGame::SelectSlot { id, slot: dice.u8(..9) }),
            4 => game.send(ToGame::Swing { id, reset: true }),
            5 => game.send(ToGame::DropHeld { id, all: false }),
            6 => game.send(ToGame::Chat { id, msg: format!("{}", dice.u32(..)), signed: None }),
            7 => (0..4).for_each(|_| game.send(ToGame::Attack { id, target: dice.i32(0..400) })),
            8 => game.send(ToGame::UseItem { id, hand: 0, seq: 0 }),
            _ => {}
        }
        tokio::time::sleep(Duration::from_millis(dice.u64(1..30))).await;
    }
    game.send(ToGame::Leave { id });
}

/// A game in a new world with `opts`: `commands` at first, each of `later` after a while, and
/// `bots`. Then the same from its journal, which has to be the same after every tick (with KEEP
/// set after every turn).
fn twice(name: &str, opts: &GenOptions, settings: impl Fn() -> Settings, bots: u128, commands: &[&str], later: &[&str]) -> Played {
    let (one, other) = (folder(name), folder(&format!("{name}-again")));
    let journal = Arc::new(Mutex::new(Vec::<u8>::new()));
    let told = Arc::new(Mutex::new(Vec::new()));
    let to = journal.clone();
    let mut wanted = Wanted::new(Box::new(move |piece| to.lock().extend(piece)), Head::default(), 1);
    wanted.told = Some(told.clone());
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async {
        let worlds = Worlds::new(World::open_with(&one, 1, 256, opts).unwrap());
        let game = crate::game::spawn(worlds.clone(), Settings { journal: Some(wanted), ..settings() });
        let bye = Arc::new(std::sync::atomic::AtomicBool::new(false));
        // (What looks after chunks on a server, in more of a hurry.)
        let (looked_after, over) = (worlds.clone(), bye.clone());
        std::thread::spawn(move || {
            while !over.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(200));
                looked_after.open().iter().for_each(|w| _ = w.unload_idle(1));
            }
        });
        // (Connections ask for light at any time, and then it is worked out at once.)
        let (lit, over) = (worlds.clone(), bye.clone());
        std::thread::spawn(move || {
            while !over.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(2));
                lit.open().iter().for_each(|w| w.light_up_aside());
            }
        });
        let all: Vec<_> = (0..bots).map(|n| tokio::spawn(bot(game.clone(), n, bye.clone()))).collect();
        for c in commands {
            let said = game.server_command(c.to_string(), false).await;
            eprintln!("{c}: {said:?}");
        }
        // (By the game's ticks, as some machines take their time.)
        let goes_on = || async {
            let (w, since) = (&worlds.overworld, std::time::Instant::now());
            let until = w.game_time() + 30;
            while w.game_time() < until && since.elapsed() < Duration::from_secs(30) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        for c in later {
            goes_on().await;
            let said = game.server_command(c.to_string(), false).await;
            eprintln!("{c}: {said:?}");
        }
        goes_on().await;
        bye.store(true, std::sync::atomic::Ordering::Relaxed);
        for b in all {
            b.await.unwrap();
        }
        game.stop().await;
    });
    let journal = std::mem::take(&mut *journal.lock());
    let told = std::mem::take(&mut *told.lock());
    let _in = rt.enter();
    let mut log = Log::new(&journal).unwrap();
    let opening = unpack(&mut log, &other).unwrap();
    let worlds = Worlds::new(World::open_with(&other.join("world"), 1, 256, &GenOptions { threads: 1, ..opts.clone() }).unwrap());
    let mut turn = 0;
    let keep = std::env::var("KEEP").ok();
    let mut differs = None;
    let played = play_with(&mut log, opening, worlds, settings(), &mut |s, _| {
        // (The first turn is over before a game tells anything.)
        if turn > 0 && differs.is_none() && !told[turn - 1].is_empty() {
            let (a, b) = (&told[turn - 1], s.told());
            if *a != b {
                if let Some(k) = &keep {
                    std::fs::write(format!("{k}-one"), a.join("\n")).and_then(|()| std::fs::write(format!("{k}-again"), b.join("\n"))).unwrap();
                }
                let only = |a: &[String], b: &[String]| a.iter().filter(|l| !b.contains(l)).take(6).cloned().collect::<Vec<_>>().join("\n");
                differs = Some(format!("turn {turn} of {}, {}:\n{}\nagainst\n{}", told.len(), a[0], only(a, &b), only(&b, a)));
            }
        }
        turn += 1;
    });
    if let Some(d) = differs {
        panic!("{name}: another world after {d}\n({played:?})");
    }
    let played = played.unwrap();
    assert_eq!(turn, told.len() + 1);
    // (What there was to get wrong.)
    let most = |what: &str| told.iter().map(|t| t.iter().filter(|l| l.contains(what)).count()).max().unwrap_or(0);
    let kinds: std::collections::BTreeSet<&str> = told.iter().flatten().filter(|l| l.contains("Rng")).filter_map(|l| l.split(' ').nth(2)).collect();
    eprintln!("{name}: at most {} mobs, {} players, {} chunks; kinds {kinds:?}", most("Rng"), most("player "), most(" chunk "));
    eprintln!("{name}: {played:?}, {} KB for {} ticks", journal.len() / 1024, played.ticks);
    clean(&one);
    clean(&other);
    played
}

fn clean(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

/// Real land, which the generator makes meanwhile, and the other dimensions.
#[test]
fn a_normal_world_is_played_again() {
    let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, ..GenOptions::flat() };
    let later = ["execute in the_nether run tp bot0 0 80 0", "tp bot1 300 120 300", "locate structure village", "execute in the_end run tp bot2 100 60 0", "tick sprint 200", "save-all"];
    let p = twice("normal", &opts, Settings::default, 3, &["gamemode creative @a", "time set midnight", "tick sprint 200"], &later);
    assert!(p.checks > 100, "{p:?}");
}

/// Everybody in one place, and one thread or many in the one game and the other.
#[test]
fn a_crowd_is_played_again() {
    let p = twice("crowd", &GenOptions::flat(), Settings::default, 12, BUSY, &["execute at @a run summon zombie ~4 ~ ~4", "weather thunder", "effect give @a minecraft:speed 20 2", "tick sprint 300"]);
    assert!(p.checks > 100, "{p:?}");
}

/// Chunks nobody needs leave memory, and come again.
#[test]
fn land_that_comes_and_goes_is_played_again() {
    let there_and_back = ["tp bot0 2000 -60 0", "tp bot0 0 -60 0", "tp bot0 2000 -60 0", "tp bot0 0 -60 0", "kill @e[type=!player]", "difficulty peaceful"];
    let p = twice("travel", &GenOptions::flat(), Settings::default, 1, BUSY, &there_and_back);
    assert!(p.checks > 100, "{p:?}");
}

/// Mobs of many kinds, machines, and players far from each other.
const BUSY: &[&str] = &[
    "gamemode survival @a",
    "time set midnight",
    "execute at @a run summon zombie ~4 ~ ~4",
    "execute at @a run summon skeleton ~-5 ~ ~4",
    "execute at @a run summon cow ~3 ~ ~-4",
    "execute at @a run summon villager ~-3 ~ ~-4",
    "execute at @a run summon creeper ~9 ~ ~",
    "execute at @a run summon bee ~2 ~2 ~",
    "execute at @a run summon tnt ~12 ~ ~ {fuse:60}",
    "execute at @a run fill ~6 ~4 ~6 ~9 ~5 ~9 sand",
    "execute at @a run setblock ~-7 ~1 ~ water",
    "give @a stone 64",
    "give @a diamond_sword",
    "tp bot1 400 -60 400",
    "tick sprint 300",
];

#[test]
fn a_flat_world_is_played_again() {
    let p = twice("flat", &GenOptions::flat(), Settings::default, 3, BUSY, &["execute at @a run summon pig ~ ~ ~3", "tp bot1 -500 -60 0", "execute at bot0 run fill ~-3 ~ ~-3 ~3 ~ ~3 tnt", "execute at bot0 run summon tnt ~ ~1 ~"]);
    assert!(p.checks > 100, "{p:?}");
}
