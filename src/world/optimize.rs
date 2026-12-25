//! Vanilla's `--forceUpgrade`, `--eraseCache` and `--recreateRegionFiles` (`WorldUpgrader`): every
//! chunk of a world is brought up to date at once, instead of each when somebody goes there.
//! Several region files at a time, one thread each.

use super::datafix::{self, Fields, Kind, folder};
use super::region::{Raw, RegionFile, RegionStore};
use crate::data::generated::DATA_VERSION;
use crate::nbt::{self, Compound};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

pub struct Wanted {
    /// Work out light and heights anew.
    pub erase_cache: bool,
    /// Write every file anew, with nothing but its chunks in it and as `region_file_compression` has it.
    pub recreate: bool,
}

/// A region file, and the dimension it is of (`minecraft:overworld`).
struct Of {
    path: PathBuf,
    dim: String,
}

/// The dimensions a world has folders of.
fn dimensions(world: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for ns in folders(&world.join("dimensions")) {
        let mut look = vec![ns.clone()];
        while let Some(d) = look.pop() {
            if ["region", "entities", "poi"].iter().any(|f| d.join(f).is_dir()) {
                let of = |p: &Path| p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
                let space = ns.file_name().unwrap_or_default().to_string_lossy().into_owned();
                out.push((format!("{space}:{}", of(d.strip_prefix(&ns).unwrap_or(&d))), d));
            } else {
                look.extend(folders(&d));
            }
        }
    }
    out.sort();
    out
}

fn folders(of: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(of).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()
}

/// Goes through the world in `dir`, which nobody has open. A chunk that cannot be read stays as it is.
pub fn force_upgrade(dir: &Path, want: &Wanted) -> io::Result<()> {
    if !dir.join("level.dat").exists() {
        return Ok(());
    }
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("session.lock"))?;
    if lock.try_lock().is_err() {
        return Err(io::Error::new(io::ErrorKind::WouldBlock, format!("{} is in use by another server", dir.display())));
    }
    log::info!("Forcing world upgrade!");
    let started = std::time::Instant::now();
    let dims = dimensions(dir);
    for (kind, folder, what) in [(Kind::EntityChunk, "entities", "entities"), (Kind::PoiChunk, "poi", "POIs"), (Kind::Chunk, "region", "blocks")] {
        log::info!("Upgrading {what}");
        let mut all = Vec::new();
        for (dim, at) in &dims {
            let at = at.join(folder);
            all.extend(RegionStore::new(at.clone()).regions().into_iter().map(|(x, z)| Of { path: at.join(format!("r.{x}.{z}.mca")), dim: dim.clone() }));
        }
        go_through(kind, all, want);
    }
    log::info!("World optimization finished after {} seconds", started.elapsed().as_secs());
    Ok(())
}

fn go_through(kind: Kind, all: Vec<Of>, want: &Wanted) {
    let total: usize = all.iter().map(|f| RegionFile::open(&f.path, false).map_or(0, |r| r.held().len())).sum();
    if total == 0 {
        return;
    }
    let (next, done, changed) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let tell = || log::info!("{}% completed ({} / {total} chunks)...", done.load(Relaxed) * 100 / total, done.load(Relaxed));
    std::thread::scope(|s| {
        let threads: Vec<_> = (0..std::thread::available_parallelism().map_or(1, |n| n.get()).min(all.len()))
            .map(|_| {
                s.spawn(|| {
                    while let Some(f) = all.get(next.fetch_add(1, Relaxed)) {
                        let r = if want.recreate { anew(kind, f, want, &done) } else { in_place(kind, f, want, &done) };
                        match r {
                            Ok(n) => drop(changed.fetch_add(n, Relaxed)),
                            Err(e) => log::error!("Failed to convert region file {}: {e}", f.path.display()),
                        }
                    }
                    crate::memory::give_up_pages();
                })
            })
            .collect();
        let mut told = std::time::Instant::now();
        while threads.iter().any(|t| !t.is_finished()) {
            std::thread::park_timeout(std::time::Duration::from_millis(20));
            if told.elapsed().as_secs() >= 1 {
                told = std::time::Instant::now();
                tell();
            }
        }
    });
    tell();
    log::info!("{} of them were written anew", changed.load(Relaxed));
}

/// The chunks of a file that have to change are written into it. How many.
fn in_place(kind: Kind, f: &Of, want: &Wanted, done: &AtomicUsize) -> io::Result<usize> {
    let mut file = RegionFile::open(&f.path, false)?;
    let mut n = 0;
    for (x, z, _) in file.held() {
        match file.read(x, z).and_then(|raw| today(kind, raw, (x, z), f, want)) {
            Ok(Some(new)) => {
                file.write(x, z, new)?;
                n += 1;
            }
            Ok(None) => {}
            Err(e) => log::error!("Error upgrading chunk [{x}, {z}] of {}: {e}", f.path.display()),
        }
        done.fetch_add(1, Relaxed);
    }
    file.commit()?;
    file.sync()?;
    Ok(n)
}

/// A new file with all of its chunks takes the place of the old one, unless one could not be read.
fn anew(kind: Kind, f: &Of, want: &Wanted, done: &AtomicUsize) -> io::Result<usize> {
    let mut file = RegionFile::open(&f.path, false)?;
    let held = file.held();
    let folder = f.path.parent().unwrap_or(Path::new("."));
    let beside = folder.with_file_name(format!("new_{}", folder.file_name().unwrap_or_default().to_string_lossy()));
    std::fs::create_dir_all(&beside)?;
    let new = beside.join(f.path.file_name().unwrap_or_default());
    // (Of a start that was stopped.)
    let _ = std::fs::remove_file(&new);
    let made = RegionFile::make(
        &new,
        held.iter().map(|&(x, z, time)| {
            let raw = file.read(x, z)?;
            let same = raw.clone().ok_or(io::ErrorKind::NotFound)?;
            done.fetch_add(1, Relaxed);
            Ok((x, z, time, match today(kind, raw, (x, z), f, want)? {
                Some(new) => new,
                None => Raw::pack(&same.unpack()?)?,
            }))
        }),
    );
    drop(file);
    let large = || std::fs::read_dir(&beside).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "mcc") && held.iter().any(|(x, z, _)| p.ends_with(format!("c.{x}.{z}.mcc"))));
    let end = made.and_then(|_| {
        // (Chunks too large for the file have one of their own.)
        for p in large() {
            std::fs::rename(&p, folder.join(p.file_name().unwrap_or_default()))?;
        }
        std::fs::rename(&new, &f.path)
    });
    if end.is_err() {
        large().for_each(|p| drop(std::fs::remove_file(p)));
        let _ = std::fs::remove_file(&new);
    }
    // (The last one takes the folder with it.)
    let _ = std::fs::remove_dir(&beside);
    end.map(|()| held.len())
}

/// A record in today's form, None if it is already.
fn today(kind: Kind, raw: Option<Raw>, at: (i32, i32), f: &Of, want: &Wanted) -> io::Result<Option<Raw>> {
    let Some(raw) = raw else { return Ok(None) };
    let mut c = nbt::read_root(&raw.unpack()?).map_err(io::Error::other)?;
    let old = (datafix::OLDEST..DATA_VERSION).contains(&datafix::version(&c));
    if kind == Kind::Chunk {
        folder::chunk(&mut c, &f.dim);
        let says = (c.int("xPos").unwrap_or(0) as i32, c.int("zPos").unwrap_or(0) as i32);
        if says != at {
            log::warn!("Chunk [{}, {}] has invalid position [{}, {}]", at.0, at.1, says.0, says.1);
        }
    } else {
        folder::record(kind, &mut c);
    }
    let erased = want.erase_cache && kind == Kind::Chunk && erase(&mut c);
    if !old && !erased {
        return Ok(None);
    }
    if old {
        c.insert("DataVersion", nbt::Tag::Int(DATA_VERSION));
    }
    let mut out = Vec::new();
    nbt::write_root(&c, &mut out);
    Raw::pack(&out).map(Some)
}

/// `verifyChunkPosAndEraseCache`: what can be worked out from the blocks goes. Whether there was any.
fn erase(c: &mut Compound) -> bool {
    let mut any = false;
    for k in ["Heightmaps", "isLightOn", "flint:light"] {
        any |= c.remove(k).is_some();
    }
    let lit = |c: &Compound| c.list("sections").is_some_and(|l| l.iter().filter_map(nbt::Tag::as_compound).any(|s| s.get("BlockLight").or(s.get("SkyLight")).is_some()));
    if lit(c) {
        any = true;
        c.each("sections", |s| {
            s.remove("BlockLight");
            s.remove("SkyLight");
        });
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::blocks::registry;
    use crate::world::{ChunkPos, World};
    use std::sync::Arc;

    fn square() -> impl Iterator<Item = ChunkPos> {
        (-2..3).flat_map(|z| (-2..3).map(move |x| ChunkPos { x, z }))
    }

    /// Sky and block light of the chunks in the middle.
    fn light(w: &World) -> Vec<(u8, u8)> {
        square().for_each(|p| drop(w.live(p)));
        (-16..32).flat_map(|x| (-16..32).flat_map(move |z| (-62..-40).map(move |y| (x, y, z)))).map(|(x, y, z)| (w.sky_light(x, y, z), w.block_light(x, y, z))).collect()
    }

    /// Light that is worked out anew is what it was, across the borders of chunks as well, and
    /// files that are written anew have the same chunks.
    #[test]
    fn chunks_lose_nothing() {
        let dir = std::env::temp_dir().join(format!("flint-optimize-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let open = || -> Arc<World> { World::open(&dir, 1, 256).unwrap() };
        let w = open();
        square().for_each(|p| drop(w.live(p)));
        let [stone, lamp] = ["stone", "glowstone"].map(|n| registry().state(n, |_| None).unwrap());
        // A roof over several chunks, and lamps under it beside their borders.
        for (x, z) in (-10..26).flat_map(|x| (-10..26).map(move |z| (x, z))) {
            w.set_block(x, -50, z, stone);
        }
        for (x, z) in [(15, 3), (0, 15), (8, 17), (-1, -1)] {
            w.set_block(x, -58, z, lamp);
        }
        let before = light(&w);
        assert!(w.save_all() > 0);
        drop(w);
        for want in [Wanted { erase_cache: false, recreate: true }, Wanted { erase_cache: true, recreate: false }, Wanted { erase_cache: true, recreate: true }] {
            force_upgrade(&dir, &want).unwrap();
            assert!(!dir.join("dimensions/minecraft/overworld/new_region").exists());
            let mut file = RegionFile::open(&dir.join("dimensions/minecraft/overworld/region/r.0.0.mca"), false).unwrap();
            assert_eq!(file.held().len(), 4);
            let c = nbt::read_root(&file.read(0, 0).unwrap().unwrap().unpack().unwrap()).unwrap();
            assert_eq!(c.get("Heightmaps").is_none(), want.erase_cache);
            drop(file);
            let w = open();
            let after = light(&w);
            let wrong = before.iter().zip(&after).filter(|(a, b)| a != b).count();
            assert_eq!(wrong, 0, "of {} blocks", before.len());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
