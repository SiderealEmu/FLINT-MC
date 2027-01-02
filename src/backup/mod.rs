//! Backups of the world, built in: quick ones of a running server, each of them whole, and none
//! larger than what has changed since the one before.
//!
//! `/backup now` (or a timer, `[backup]` in flint.toml) holds the game for the few milliseconds
//! it takes to hand over what is in memory; everything else happens on a thread beside it
//! (`take`). What a backup looks like on the disk is in `store`, how old ones go in `tidy`, how a
//! world comes back from one in `restore`.

pub mod gate;
pub mod restore;
pub mod shell;
pub mod store;
pub mod take;
pub mod tidy;

use crate::game::{GameHandle, ToGame};
use crate::text::Text;
use parking_lot::Mutex;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use store::{Head, Place, Why};
use take::{Ask, Moment, Taken};
use uuid::Uuid;

/// `[backup]` in flint.toml.
#[derive(Clone, Debug, serde::Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Take one by itself so often (0: never).
    pub every_minutes: u32,
    /// Of those taken by themselves, how many stay: the last ones, and then one of each of the
    /// last days and weeks.
    pub keep_last: usize,
    pub keep_days: usize,
    pub keep_weeks: usize,
    pub folder: PathBuf,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { every_minutes: 0, keep_last: 24, keep_days: 7, keep_weeks: 4, folder: "backups".into() }
    }
}

/// Where the backups of the world in this folder are.
pub fn folder(s: &Settings, world: &Path) -> PathBuf {
    let name = std::path::absolute(world).ok().and_then(|p| Some(p.file_name()?.to_os_string()));
    s.folder.join(name.unwrap_or_else(|| "world".into()))
}

/// What the running server's backups need.
#[derive(Clone)]
pub struct Ctx {
    pub game: GameHandle,
    /// Held by whoever saves the world in the background.
    pub io: Arc<tokio::sync::Mutex<()>>,
    pub settings: Settings,
    /// The other machines of this world.
    pub seat: Option<Arc<crate::cluster::Seat>>,
}

struct Desk {
    ctx: Mutex<Option<Ctx>>,
    /// Something is being done to the backups.
    busy: AtomicBool,
    stop: AtomicBool,
}

static DESK: Desk = Desk { ctx: Mutex::new(None), busy: AtomicBool::new(false), stop: AtomicBool::new(false) };

/// Whoever has this is the only one at work on the backups.
pub struct Busy(());

impl Busy {
    pub fn get() -> Result<Busy, String> {
        if DESK.busy.swap(true, Ordering::AcqRel) {
            return Err("Another backup is being made or tidied up right now. Try again in a moment.".into());
        }
        Ok(Busy(()))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        DESK.busy.store(false, Ordering::Release);
    }
}

fn ctx() -> Result<Ctx, String> {
    DESK.ctx.lock().clone().ok_or_else(|| "The server is still starting.".into())
}

/// The server runs: backups can be made from now on, and are if the settings say so.
pub fn init(ctx: Ctx) {
    let every = ctx.settings.every_minutes as u64 * 60;
    *DESK.ctx.lock() = Some(ctx.clone());
    if every == 0 {
        return;
    }
    tokio::spawn(async move {
        // (After a restart it goes on where it was.)
        let dir = folder(&ctx.settings, &ctx.game.world.dir);
        let mut last = Place::list(&dir).iter().filter(|h| h.why != Why::Restore).map(|h| h.at).max().unwrap_or_else(take::seconds);
        let mut anybody = true;
        loop {
            tokio::time::sleep(Duration::from_secs(20)).await;
            // (A world nobody was in is the same as it was.)
            anybody |= ctx.game.online() > 0;
            if !anybody || take::seconds() < last.saturating_add(every) {
                continue;
            }
            let Ok(busy) = Busy::get() else { continue };
            last = take::seconds();
            anybody = ctx.game.online() > 0;
            let ctx = ctx.clone();
            let _ = tokio::task::spawn_blocking(move || now(&ctx, busy, Ask { name: None, why: Why::Timer, by: None })).await;
        }
    });
}

/// A running backup ends early, and none is made any more: the server is about to stop, or to
/// hand the world to another process. What this returns lets them go on, should that fail.
pub async fn hold_off() -> HeldOff {
    DESK.stop.store(true, Ordering::Release);
    while DESK.busy.swap(true, Ordering::AcqRel) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    DESK.stop.store(false, Ordering::Release);
    HeldOff(Busy(()))
}

pub struct HeldOff(#[allow(dead_code)] Busy);

/// Take a backup of the running server's world, on this thread.
pub fn now(ctx: &Ctx, busy: Busy, ask: Ask) -> Result<Taken, String> {
    take_now(ctx, busy, ask).1
}

fn take_now(ctx: &Ctx, busy: Busy, ask: Ask) -> (Busy, Result<Taken, String>) {
    let world = &ctx.game.world.dir;
    let dir = folder(&ctx.settings, world);
    let go = || -> io::Result<Taken> {
        let place = Place::open(&dir)?;
        let mut moment = |dirs: Vec<PathBuf>| -> io::Result<Moment> {
            // Nobody else saves the world until the moment has come. What is not saved by then
            // stays in memory twice where it changes, so first of all it is saved.
            let _io = ctx.io.clone().blocking_lock_owned();
            ctx.game.control.await_containers();
            if let Some(s) = &ctx.seat {
                s.all_save();
            }
            for w in ctx.game.worlds.open() {
                w.save_all();
            }
            let (reply, answer) = tokio::sync::oneshot::channel();
            ctx.game.send(ToGame::Hold { dirs, reply });
            answer.blocking_recv().map_err(|_| io::Error::new(io::ErrorKind::Interrupted, "the server is stopping"))
        };
        let taken = take::take(&place, world, ask, &DESK.stop, Some(&mut moment))?;
        if let Err(e) = tidy::tidy(&place, &ctx.settings, &DESK.stop) {
            log::warn!("Old backups could not be tidied up: {e}");
        }
        Ok(taken)
    };
    let done = go();
    let done = match done {
        Ok(t) => {
            log::info!("Backup {}: {} ({} new) in {:.1} s; the game stood still for {:.1} ms", t.head.number, size(t.head.bytes), size(t.head.new_bytes), t.took.as_secs_f64(), t.paused.as_secs_f64() * 1000.0);
            Ok(t)
        }
        Err(e) => {
            log::error!("The backup failed: {e}");
            Err(format!("The backup failed: {e}"))
        }
    };
    (busy, done)
}

/// The world is as it was in this backup now.
pub fn restored(backups: &Path, n: u32) {
    // (The next one is compared with it.)
    if let Err(e) = std::fs::create_dir_all(backups).and_then(|()| store::set_base(backups, Some(n))) {
        log::warn!("{}: {e}", backups.display());
    }
}

/// If the world was taken back to a backup and there was none since: what tells this time from
/// others, and the moment the backup shows.
pub fn came_from(s: &Settings, world: &Path) -> Option<(u64, u64)> {
    let dir = folder(s, world);
    let (n, mark) = store::restored(&dir)?;
    Some((mark, Place::read(&dir, n).ok()?.0.at))
}

/// Take the running server's world back to a backup, with everybody on it: another process takes
/// over, as for a live update, and finds the world as it was.
pub fn begin_restore(n: u32, who: Option<Uuid>, by: Option<String>) -> Result<(), String> {
    let ctx = ctx()?;
    let busy = Busy::get()?;
    let world = ctx.game.world.dir.clone();
    let dir = folder(&ctx.settings, &world);
    let (_, body) = Place::read(&dir, n).map_err(|_| format!("There is no backup {n}."))?;
    tokio::spawn(async move {
        let (game, to) = (ctx.game.clone(), dir.clone());
        let ready = tokio::task::spawn_blocking(move || -> Result<(Busy, u32), String> {
            restore::same_ground(&dir, &body, &world)?;
            // First of all, a way back. (Its number is told in the end.)
            let (busy, was) = take_now(&ctx, busy, Ask { name: None, why: Why::Restore, by });
            let was = was.map_err(|e| format!("The world as it is now could not be backed up first, so nothing was changed. {e}"))?;
            restore::forget(&world);
            restore::stage(&dir, n, &world, &DESK.stop).map_err(|e| {
                restore::forget(&world);
                format!("Nothing was changed: {e}")
            })?;
            Ok((busy, was.head.number))
        });
        let done = match ready.await.unwrap_or_else(|e| Err(e.to_string())) {
            Ok((busy, was)) => {
                log::info!("Taking the world back to backup {n}; as it was just now, it is in backup {was}");
                game.send(ToGame::Tell { who, text: Text::plain(format!("Taking the world back to backup {n}. As it was just now, it is in backup {was}.")).color("green") });
                crate::upgrade::run_with(None, Some(crate::upgrade::Rewind { backups: to, number: n, busy })).await.map(drop)
            }
            Err(e) => Err(e),
        };
        if let Err(e) = done {
            log::error!("The world stays as it is: {e}");
            game.send(ToGame::Tell { who, text: Text::plain(format!("The world stays as it is: {e}")).color("red") });
        }
    });
    Ok(())
}

/// Take a backup, and tell who asked for it when it is there.
pub fn begin(ask: Ask, who: Option<Uuid>) -> Result<(), String> {
    let ctx = ctx()?;
    let busy = Busy::get()?;
    tokio::task::spawn_blocking(move || {
        let said = match now(&ctx, busy, ask) {
            Ok(t) => Text::plain(format!("Backup {} is done: {} new, {} in all.", t.head.number, size(t.head.new_bytes), size(t.head.bytes))).color("green"),
            Err(e) => Text::plain(e).color("red"),
        };
        ctx.game.send(ToGame::Tell { who, text: said });
    });
    Ok(())
}

/// The backups there are, and how much room all of them take.
pub fn list() -> Result<(Vec<Head>, u64), String> {
    let ctx = ctx()?;
    let dir = folder(&ctx.settings, &ctx.game.world.dir);
    Ok((Place::list(&dir), Place::data_files(&dir).values().sum()))
}

/// How often backups are made by themselves, in minutes.
pub fn every() -> u32 {
    ctx().map_or(0, |c| c.settings.every_minutes)
}

/// Delete a backup, and what only it needed.
pub fn delete(n: u32, who: Option<Uuid>) -> Result<(), String> {
    let ctx = ctx()?;
    let busy = Busy::get()?;
    let dir = folder(&ctx.settings, &ctx.game.world.dir);
    if !Place::list(&dir).iter().any(|h| h.number == n) {
        return Err(format!("There is no backup {n}."));
    }
    tokio::task::spawn_blocking(move || {
        let go = || -> io::Result<()> {
            let place = Place::open(&dir)?;
            place.remove(n)?;
            tidy::sweep(&place, &DESK.stop)
        };
        let done = go();
        drop(busy);
        let said = match done {
            Ok(()) => Text::plain(format!("Backup {n} is deleted.")).color("green"),
            Err(e) => Text::plain(format!("Backup {n} could not be deleted: {e}")).color("red"),
        };
        log::info!("{}", said.to_plain());
        ctx.game.send(ToGame::Tell { who, text: said });
    });
    Ok(())
}

/// A size as people read it.
pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{:.0} KB", bytes as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.2} GB", bytes as f64 / 1e9),
    }
}

/// How long ago something was, in words.
pub fn ago(at: u64) -> String {
    let s = take::seconds().saturating_sub(at);
    let of = |n: u64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match s {
        0..60 => "just now".into(),
        60..3600 => of(s / 60, "minute"),
        3600..172_800 => of(s / 3600, "hour"),
        _ => of(s / 86_400, "day"),
    }
}
