//! Backups without a running server: `flint --backups`, `--backup` and `--restore`.

use super::store::{Place, Why};
use super::{Settings, ago, folder, restore, size, take, tidy};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

#[derive(Debug, PartialEq)]
pub enum Wanted {
    List,
    Take(Option<String>),
    Restore(u32, Option<PathBuf>),
}

/// What the command line asks for, if it has to do with backups; its words are taken out.
pub fn take_args(args: &mut Vec<String>) -> Option<Result<Wanted, String>> {
    let at = args.iter().position(|a| ["--backups", "--backup", "--restore"].contains(&a.as_str()))?;
    let what = args.remove(at);
    // What follows, up to the next `--`, is its own.
    let next = |at: usize, args: &mut Vec<String>| (args.len() > at && !args[at].starts_with("--")).then(|| args.remove(at));
    Some(match what.as_str() {
        "--backups" => Ok(Wanted::List),
        "--backup" => Ok(Wanted::Take(next(at, args))),
        _ => {
            let n = next(at, args).and_then(|n| n.trim_start_matches('#').parse().ok());
            let to = args.iter().position(|a| a == "--to").map(|to| {
                args.remove(to);
                next(to, args).map(PathBuf::from).ok_or("--to <folder>: which folder?")
            });
            n.ok_or("--restore <number>: which one? `flint --backups` lists them").and_then(|n| Ok(Wanted::Restore(n, to.transpose()?))).map_err(String::from)
        }
    })
}

pub fn run(what: Wanted, s: &Settings, world: &Path) -> Result<String, String> {
    let dir = folder(s, world);
    let text = |e: std::io::Error| e.to_string();
    let stop = AtomicBool::new(false);
    // Whoever has the world open has this file locked.
    let lock = || -> Result<File, String> {
        let f = File::options().write(true).open(world.join("session.lock")).or_else(|_| File::create(world.join("session.lock"))).map_err(|e| format!("{}: {e}", world.display()))?;
        f.try_lock().map_err(|_| "A server is running with this world: use /backup there, or stop it first.".to_string())?;
        Ok(f)
    };
    match what {
        Wanted::List => {
            let mut out = Vec::new();
            for h in Place::list(&dir) {
                let why = if h.why == Why::Restore { " (before a restore)" } else { "" };
                let name = h.name.map_or_else(String::new, |n| format!(" \"{n}\""));
                out.push(format!("#{} {}{name}{why}, {}", h.number, ago(h.at), size(h.bytes)));
            }
            out.push(format!("{} backup(s) in {}, {} in all", out.len(), dir.display(), size(Place::data_files(&dir).values().sum())));
            Ok(out.join("\n"))
        }
        Wanted::Take(name) => {
            if !world.join("level.dat").exists() {
                return Err(format!("There is no world in {}.", world.display()));
            }
            let _lock = lock()?;
            restore::finish(world).map_err(text)?;
            let place = Place::open(&dir).map_err(text)?;
            let taken = take::take(&place, world, take::Ask { name, why: Why::Asked, by: None }, &stop, None).map_err(text)?;
            let _ = tidy::tidy(&place, s, &stop);
            Ok(format!("Backup {} is done: {} new, {} in all.", taken.head.number, size(taken.head.new_bytes), size(taken.head.bytes)))
        }
        Wanted::Restore(n, Some(to)) => {
            restore::copy_to(&dir, n, &to).map_err(text)?;
            Ok(format!("The world of backup {n} is in {}.", to.display()))
        }
        Wanted::Restore(n, None) => {
            // (Read before anything is done, should it not be there.)
            Place::read(&dir, n).map_err(|e| format!("Backup {n} cannot be read: {e}"))?;
            std::fs::create_dir_all(world).map_err(text)?;
            let _lock = lock()?;
            restore::finish(world).map_err(text)?;
            let place = Place::open(&dir).map_err(text)?;
            let mut out = String::new();
            // (A world that is gone altogether is a good reason to be here.)
            if world.join("level.dat").exists() {
                let was = take::take(&place, world, take::Ask { name: None, why: Why::Restore, by: None }, &stop, None).map_err(|e| format!("The world as it is now could not be backed up first, so nothing was changed: {e}"))?;
                out = format!(" As it was just now, it is in backup {}.", was.head.number);
            }
            let go = || restore::stage(&dir, n, world, &stop).and_then(|()| restore::commit(&dir, n, world));
            go().inspect_err(|_| restore::forget(world)).map_err(|e| format!("Nothing was changed: {e}"))?;
            restore::finish(world).map_err(|e| format!("Not everything could be moved to its place yet ({e}); it goes on when the server starts."))?;
            place.set_base(Some(n)).map_err(text)?;
            Ok(format!("The world is as it was in backup {n}.{out}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::region::RegionStore;

    #[test]
    fn what_is_asked_for() {
        let of = |s: &str| {
            let mut args: Vec<String> = s.split_whitespace().map(String::from).collect();
            let w = take_args(&mut args);
            (w, args.join(" "))
        };
        assert_eq!(of("my.toml --safeMode"), (None, "my.toml --safeMode".into()));
        assert_eq!(of("my.toml --backup now"), (Some(Ok(Wanted::Take(Some("now".into())))), "my.toml".into()));
        assert_eq!(of("--backups my.toml"), (Some(Ok(Wanted::List)), "my.toml".into()));
        assert_eq!(of("--restore 12 --to a my.toml"), (Some(Ok(Wanted::Restore(12, Some("a".into())))), "my.toml".into()));
        assert_eq!(of("my.toml --restore #3"), (Some(Ok(Wanted::Restore(3, None))), "my.toml".into()));
        assert!(matches!(of("--restore x").0, Some(Err(_))) && matches!(of("--restore 1 --to").0, Some(Err(_))));
    }

    /// Every file in a folder and what is in it: of region files their chunks.
    fn all_of(world: &Path) -> Vec<(String, Vec<u8>)> {
        let found = take::find(world).unwrap();
        let mut out: Vec<(String, Vec<u8>)> = found.files.iter().map(|f| (f.clone(), std::fs::read(take::within(world, f)).unwrap())).collect();
        for d in &found.dirs {
            let mut s = RegionStore::new(take::within(world, d));
            for (x, z) in s.regions() {
                for (x, z) in s.chunks(x, z) {
                    out.push((format!("{d} {x} {z}"), s.read(x, z).unwrap().unwrap()));
                }
            }
        }
        out
    }

    /// Regions with nothing to be had: a server that died left one with no chunk yet, and in
    /// another one no chunk can be read.
    #[test]
    fn regions_without_a_chunk() {
        let root = std::env::temp_dir().join(format!("flint-backup-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let world = root.join("world");
        let s = Settings { folder: root.join("backups"), ..Settings::default() };
        std::fs::create_dir_all(world.join("region")).unwrap();
        std::fs::write(world.join("level.dat"), "one").unwrap();
        std::fs::write(world.join("region/r.5.5.mca"), [0; 8192]).unwrap();
        let mut broken = vec![0; 3 * 4096];
        broken[..4].copy_from_slice(&(2u32 << 8 | 1).to_be_bytes());
        broken[4096] = 1;
        broken[8192..8200].fill(99);
        std::fs::write(world.join("region/r.6.6.mca"), broken).unwrap();
        RegionStore::shared(&take::within(&world, "region")).lock().write(3, 3, b"a chunk").unwrap();
        for _ in 0..2 {
            run(Wanted::Take(None), &s, &world).unwrap();
        }
        let dir = folder(&s, &world);
        // (The second time the regions are the same as before, so nobody reads them.)
        assert_eq!(Place::list(&dir).iter().map(|h| (h.chunks, h.new_chunks, h.broken)).collect::<Vec<_>>(), [(1, 1, 1), (1, 0, 0)]);
        run(Wanted::Restore(1, Some(root.join("copy"))), &s, &world).unwrap();
        assert!(!root.join("copy/region/r.5.5.mca").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Three backups of a world, back to each of them, and what goes when one does.
    #[test]
    fn there_and_back() {
        let root = std::env::temp_dir().join(format!("flint-backup-shell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let world = root.join("my world");
        let s = Settings { folder: root.join("backups"), ..Settings::default() };
        let write = |dir: &str, x: i32, z: i32, what: &str| {
            let store = RegionStore::shared(&take::within(&world, dir));
            store.lock().write(x, z, what.repeat(200).as_bytes()).unwrap();
        };
        let put = |f: &str, what: &str| {
            let f = take::within(&world, f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, what).unwrap();
        };
        assert!(run(Wanted::Take(None), &s, &world).is_err(), "no world, no backup");
        put("level.dat", "one");
        put("level.dat_old", "none");
        put("players/data/a.dat", "a player");
        put("datapacks/fun/pack.mcmeta", &"{}".repeat(5000));
        (0..40).for_each(|x| write("region", x, 3, &format!("{x}")));
        write("dimensions/minecraft/the_nether/entities", -5, -5, "pig");
        run(Wanted::Take(Some("first".into())), &s, &world).unwrap();
        let first = all_of(&world);
        // (A file is only taken for the same if it is older than a moment.)
        put("level.dat", "two, longer");
        put("players/data/b.dat", "another player");
        std::fs::remove_file(world.join("players/data/a.dat")).unwrap();
        write("region", 3, 3, "changed");
        write("region", 100, 100, "new");
        std::fs::remove_file(world.join("dimensions/minecraft/the_nether/entities/r.-1.-1.mca")).unwrap();
        run(Wanted::Take(None), &s, &world).unwrap();
        let second = all_of(&world);
        run(Wanted::Take(None), &s, &world).unwrap();
        let dir = folder(&s, &world);
        let heads = Place::list(&dir);
        assert_eq!(heads.iter().map(|h| (h.number, h.chunks)).collect::<Vec<_>>(), [(1, 41), (2, 41), (3, 41)]);
        assert_eq!((heads[0].new_chunks, heads[1].new_chunks, heads[2].new_chunks), (41, 2, 0));
        assert_eq!((heads[0].name.as_deref(), heads[0].files, heads[1].files), (Some("first"), 3, 3));
        // A server that runs has it.
        let held = File::options().write(true).open(world.join("session.lock")).unwrap();
        held.lock().unwrap();
        assert!(run(Wanted::Restore(1, None), &s, &world).is_err());
        drop(held);
        let said = run(Wanted::Restore(1, None), &s, &world).unwrap();
        assert!(said.contains("in backup 4"), "{said}");
        assert_eq!(all_of(&world), first);
        assert!(!world.join(take::STAGE).exists() && !world.join("level.dat_old").exists());
        // Compared with the one it was taken back to, nothing is new.
        run(Wanted::Take(None), &s, &world).unwrap();
        assert_eq!(Place::list(&dir).last().map(|h| (h.number, h.new_chunks)), Some((5, 0)));
        run(Wanted::Restore(2, None), &s, &world).unwrap();
        assert_eq!(all_of(&world), second);
        // As a new world somewhere else.
        run(Wanted::Restore(1, Some(root.join("copy"))), &s, &world).unwrap();
        assert_eq!(all_of(&root.join("copy")), first);
        assert!(run(Wanted::Restore(1, Some(root.join("copy"))), &s, &world).is_err(), "there is one already");
        // The first one goes: most of its data file is still needed by nobody but 5, which
        // goes too. What the others share with it stays.
        let place = Place::open(&dir).unwrap();
        let stop = AtomicBool::new(false);
        let before: u64 = Place::data_files(&dir).values().sum();
        write("region", 7, 3, "once more");
        [1, 4, 5, 6].iter().for_each(|n| place.remove(*n).unwrap());
        tidy::sweep(&place, &stop).unwrap();
        drop(place);
        assert!(Place::data_files(&dir).values().sum::<u64>() < before);
        for (n, of) in [(2, &second), (3, &second)] {
            let to = root.join(format!("copy {n}"));
            run(Wanted::Restore(n, Some(to.clone())), &s, &world).unwrap();
            assert_eq!(&all_of(&to), of);
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
