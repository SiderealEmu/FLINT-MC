//! A world back as it was in a backup.
//!
//! All that differs is put together beside the world first, in `.flint-restore` in its folder
//! ([`stage`]). Once it is all there a file called `ready` says so, and from then on the world is
//! the one of the backup: [`finish`] moves everything to its place, or does so when the server
//! starts the next time, should it be stopped in the middle of it.

use super::store::{Body, Head, Place, Reader, Region, bad};
use super::take::{self, STAGE, within};
use crate::world::region::{RegionFile, RegionStore};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

const READY: &str = "ready";
/// `ready`, once `finish` has begun to move files.
const MOVING: &str = "moving";
const NEW: &str = "new";

/// What `ready` says.
#[derive(Serialize, Deserialize, Default)]
struct Ready {
    number: u32,
    /// Files of the world that were not in the backup.
    remove: Vec<String>,
}

/// Put a region of a backup together as a file.
fn region(old: &mut Reader, r: &Region, to: &Path) -> io::Result<()> {
    let table = old.table(r.table)?;
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = to.with_extension("mca.new");
    let _ = std::fs::remove_file(&tmp);
    let chunks = table.iter().map(|(&i, c)| Ok((r.x * 32 + i as i32 % 32, r.z * 32 + i as i32 / 32, c.time, old.chunk(c.at)?)));
    RegionFile::make(&tmp, chunks)?;
    std::fs::rename(&tmp, to)
}

fn file(old: &mut Reader, e: &super::store::Entry, to: &Path) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::File::create(to)?;
    for p in &e.parts {
        f.write_all(&old.part(*p)?)?;
    }
    let _ = f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_nanos(e.time));
    f.sync_all()
}

fn called_off(stop: &AtomicBool) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) { Err(io::Error::new(io::ErrorKind::Interrupted, "it was called off")) } else { Ok(()) }
}

/// Nothing in a backup may point out of the world's folder.
fn check(body: &Body) -> io::Result<()> {
    let fine = |p: &str| p.split('/').all(|n| !matches!(n, "." | "..") && !n.contains(['\\', ':', '\0']));
    match body.dirs.iter().chain(body.files.iter().map(|e| &e.path)).find(|p| !fine(p)) {
        Some(p) => Err(bad(format!("the backup has a file with a strange name: {p}"))),
        None => Ok(()),
    }
}

/// A backup's world as a new one in the folder `to`.
pub fn copy_to(backups: &Path, n: u32, to: &Path) -> io::Result<Head> {
    let (head, body) = Place::read(backups, n)?;
    check(&body)?;
    if std::fs::read_dir(to).is_ok_and(|mut d| d.next().is_some()) {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} is there already, and not empty", to.display())));
    }
    let mut old = Reader::new(backups);
    for r in &body.regions {
        let dir = body.dirs.get(r.dir as usize).ok_or_else(|| bad("a region of no folder"))?;
        region(&mut old, r, &within(to, dir).join(format!("r.{}.{}.mca", r.x, r.z)))?;
    }
    body.files.iter().try_for_each(|e| file(&mut old, e, &within(to, &e.path)))?;
    Ok(head)
}

/// A server that takes over reads the data packs and what the terrain is made of before it gets the
/// world. So it can only get one of another time where these are the same.
pub fn same_ground(backups: &Path, body: &Body, world: &Path) -> Result<(), String> {
    let mut old = Reader::new(backups);
    let packs = |p: &str| p.starts_with("datapacks/");
    let ground = |p: &str| packs(p) || p == "data/minecraft/world_gen_settings.dat";
    let other = |what: &str| format!("since that backup {what} changed, which cannot be undone while the server runs. Stop it, and run: flint --restore <number>");
    let was: BTreeMap<&str, &super::store::Entry> = body.files.iter().map(|e| (e.path.as_str(), e)).filter(|(p, _)| ground(p) || *p == "level.dat").collect();
    let now = take::find(world).map_err(|e| e.to_string())?.files;
    if now.iter().filter(|p| packs(p)).any(|p| !was.contains_key(p.as_str())) {
        return Err(other("the data packs"));
    }
    for (path, e) in was {
        let mut then = Vec::new();
        for p in &e.parts {
            then.extend(old.part(*p).map_err(|e| e.to_string())?);
        }
        let now = std::fs::read(within(world, path)).unwrap_or_default();
        if now == then {
            continue;
        }
        if packs(path) {
            return Err(other("the data packs"));
        }
        // (Packed again, it may look different and say the same.)
        let nbt = |b: &[u8]| {
            let mut out = Vec::new();
            io::Read::read_to_end(&mut flate2::read::GzDecoder::new(b), &mut out).ok()?;
            crate::nbt::read_root(&out).ok()
        };
        let (Some(a), Some(b)) = (nbt(&then), nbt(&now)) else { return Err(other(path)) };
        let chosen = |c: &crate::nbt::Compound| c.compound("Data").map(|d| ["DataPacks", "enabled_features", "DataVersion"].map(|k| d.get(k).cloned()));
        if path == "level.dat" && chosen(&a) != chosen(&b) || path != "level.dat" && a.compound("data") != b.compound("data") {
            return Err(other(if path == "level.dat" { "the data packs or the game's version" } else { "the settings of the terrain" }));
        }
    }
    Ok(())
}

/// Put together what of the world differs from the backup. Done again, only what has changed
/// since is.
pub fn stage(backups: &Path, n: u32, world: &Path, stop: &AtomicBool) -> io::Result<()> {
    let (_, body) = Place::read(backups, n)?;
    check(&body)?;
    let new = world.join(STAGE).join(NEW);
    let mut old = Reader::new(backups);
    let mut stores = BTreeMap::new();
    for r in &body.regions {
        called_off(stop)?;
        let dir = body.dirs.get(r.dir as usize).ok_or_else(|| bad("a region of no folder"))?;
        let name = format!("r.{}.{}.mca", r.x, r.z);
        let staged = within(&new, dir).join(&name);
        let store = stores.entry(dir).or_insert_with(|| RegionStore::shared(&within(world, dir)));
        let now = store.lock().frozen_table((r.x, r.z))?;
        if r.print != 0 && now.is_some_and(|t| t.print == r.print) {
            // (Its chunks may have files of their own, which stay as well.)
            let _ = std::fs::remove_file(&staged);
        } else if !staged.exists() {
            region(&mut old, r, &staged)?;
        }
    }
    for e in &body.files {
        file(&mut old, e, &within(&new, &e.path))?;
    }
    Ok(())
}

/// All of it is there: from now on the world is the backup's, as soon as `finish` was called.
/// Nobody may write in the world any more.
pub fn commit(backups: &Path, n: u32, world: &Path) -> io::Result<()> {
    let (_, body) = Place::read(backups, n)?;
    let found = take::find(world)?;
    let files: BTreeSet<&str> = body.files.iter().map(|e| e.path.as_str()).collect();
    let regions: BTreeSet<(&str, i32, i32)> = body.regions.iter().filter_map(|r| Some((body.dirs.get(r.dir as usize)?.as_str(), r.x, r.z))).collect();
    let mut remove: Vec<String> = found.files.into_iter().filter(|f| !files.contains(f.as_str())).collect();
    let staged = within(world, STAGE).join(NEW);
    for dir in found.dirs {
        for f in std::fs::read_dir(within(world, &dir))?.flatten() {
            let Some(name) = f.file_name().to_str().map(String::from) else { continue };
            let gone = match RegionStore::named(&name) {
                Some((x, z)) => !regions.contains(&(dir.as_str(), x, z)),
                // A chunk's own file goes with a region that is another one now.
                None => name.strip_prefix("c.").and_then(|n| n.strip_suffix(".mcc")).is_some_and(|at| {
                    let at: Vec<i32> = at.split('.').filter_map(|n| n.parse().ok()).collect();
                    let [x, z] = at[..] else { return false };
                    let of = (dir.as_str(), x >> 5, z >> 5);
                    !regions.contains(&of) || within(&staged, &dir).join(format!("r.{}.{}.mca", of.1, of.2)).exists()
                }),
            };
            // (What is staged under the same name takes its place.)
            if gone && !within(&staged, &dir).join(&name).exists() {
                remove.push(format!("{dir}/{name}"));
            }
        }
    }
    let ready = Ready { number: n, remove };
    let at = world.join(STAGE).join(READY);
    std::fs::create_dir_all(world.join(STAGE))?;
    let tmp = at.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(&serde_json::to_vec(&ready)?)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(tmp, at)
}

/// After `commit`: whether somebody has called `finish`. The world is no longer the one it was.
pub fn begun(world: &Path) -> bool {
    !world.join(STAGE).join(READY).exists()
}

/// Forget about a restore that was not committed (or, before anybody called `finish`, one that
/// was).
pub fn forget(world: &Path) {
    let _ = std::fs::remove_file(world.join(STAGE).join(READY));
    let _ = std::fs::remove_file(world.join(STAGE).join(MOVING));
    let _ = std::fs::remove_dir_all(world.join(STAGE));
}

/// To be called before anything of a world is read: finish a restore that was committed.
/// Returns the number of the backup if there was one.
pub fn finish(world: &Path) -> io::Result<Option<u32>> {
    let stage = world.join(STAGE);
    if stage.join(READY).exists() {
        std::fs::rename(stage.join(READY), stage.join(MOVING))?;
    }
    let text = match std::fs::read(stage.join(MOVING)) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if stage.exists() {
                forget(world);
            }
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    let ready: Ready = serde_json::from_slice(&text)?;
    let new = stage.join(NEW);
    let mut moves = Vec::new();
    if new.exists() {
        files_in(&new, &mut moves)?;
    }
    for r in &ready.remove {
        match std::fs::remove_file(within(world, r)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    for from in moves {
        let to = world.join(from.strip_prefix(&new).map_err(io::Error::other)?);
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::rename(&from, &to)?;
    }
    // Vanilla falls back on these where the newer file cannot be read.
    let mut all = Vec::new();
    files_in(world, &mut all)?;
    for f in all.iter().filter(|f| f.extension().is_some_and(|e| e == "dat_old")) {
        let _ = std::fs::remove_file(f);
    }
    forget(world);
    Ok(Some(ready.number))
}

/// What `finish` does, told in the log.
pub fn go_on(world: &Path) -> io::Result<()> {
    if let Some(n) = finish(world)? {
        log::info!("The world is as it was in backup {n}");
    }
    Ok(())
}

fn files_in(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for f in std::fs::read_dir(dir)? {
        let f = f?;
        if f.file_type()?.is_dir() { files_in(&f.path(), out)? } else { out.push(f.path()) }
    }
    Ok(())
}
