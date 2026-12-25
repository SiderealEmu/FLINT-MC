//! The folder of a world saved by an older version: its files go where today's version looks
//! for them (vanilla's `FileFixerUpper`), and the small ones are upgraded there and then.
//! Chunks and mobs are upgraded when they are read.

use super::elsewhere::Elsewhere;
use super::{compound, on, steps, string, upgrade, upgrade_to, version, walk, Fields, Kind, OLDEST};
use crate::data::{block_entities::BLOCK_ENTITY_OF, generated::DATA_VERSION};
use crate::game::container;
use crate::nbt::{Compound, Tag};
use crate::world::{read_gzip_nbt, write_gzip_nbt};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The version since when files are where they are now, and `level.dat` is as short as now.
pub(super) const FILES: i32 = 4772;

fn refuse(why: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// Brings the world in `dir` to today's form, if there is one and it is older. What was done
/// is not done twice: when it is stopped halfway, the next start goes on.
pub fn upgrade_world(dir: &Path) -> io::Result<()> {
    let level_path = dir.join("level.dat");
    super::super::find_level_dat(dir)?;
    if !level_path.exists() {
        return Ok(());
    }
    let mut root = read_gzip_nbt(&level_path)?;
    let Some(Tag::Compound(level)) = root.get_mut("Data") else { return Ok(()) };
    let from = version(level);
    let elsewhere = if from >= OLDEST && from <= DATA_VERSION { Elsewhere::of(dir, level) } else { Elsewhere::default() };
    if from == DATA_VERSION && !elsewhere.any() {
        return Ok(());
    }
    let game = level.compound("Version").and_then(|v| v.str("Name")).unwrap_or("an unknown version").to_string();
    if from > DATA_VERSION {
        log::warn!("The world was saved by a newer version of Minecraft ({game}): what is new in it is not understood here");
        return Ok(());
    }
    if from < OLDEST {
        return Err(refuse(format!("it was saved by {game}, and worlds older than 1.18 can't be read. Open it once with Minecraft 1.18 to 26.4 first")));
    }
    let lock = fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("session.lock"))?;
    if lock.try_lock().is_err() {
        return Err(io::Error::new(io::ErrorKind::WouldBlock, format!("{} is in use by another server", dir.display())));
    }
    for world in elsewhere.worlds() {
        no_chunks_too_old(world)?;
    }
    if from == DATA_VERSION {
        elsewhere.take(dir)?;
        return small_files(dir);
    }
    let started = std::time::Instant::now();
    log::info!("Upgrading the world, which was saved by {game}");
    no_chunks_too_old(dir)?;
    if from < FILES {
        move_files(dir)?;
        split_level(dir, level, from)?;
    }
    elsewhere.take(dir)?;
    if from < 4773 {
        for ns in folders(&dir.join("generated")) {
            shift(&ns, "structures", "structure")?;
        }
    }
    if from < 4899 {
        // Whoever died in a hardcore world of their own can see it all.
        let hardcore = level.compound("difficulty_settings").is_some_and(|d| d.flag_or("hardcore", false));
        let rules = dir.join("data/minecraft/game_rules.dat");
        if hardcore && level.get("singleplayer_uuid").is_some() && rules.exists() {
            let mut file = read_gzip_nbt(&rules)?;
            file.inner("data", |r| r.change("minecraft:spectators_generate_chunks", |_| Tag::Byte(1)));
            write_gzip_nbt(&rules, &file)?;
        }
    }
    small_files(dir)?;
    upgrade(Kind::Level, level, from.max(FILES));
    level.insert("DataVersion", Tag::Int(DATA_VERSION));
    if let Some(v) = crate::world::new_level().compound("Data").and_then(|d| d.get("Version")).cloned() {
        level.insert("Version", v);
    }
    let mut versions = level.list("version_history").unwrap_or(&[]).to_vec();
    if versions.last() != Some(&Tag::Int(DATA_VERSION)) {
        versions.push(Tag::Int(DATA_VERSION));
    }
    level.insert("version_history", Tag::List(3, versions));
    // Last, for it says that all the rest is done.
    write_gzip_nbt(&level_path, &root)?;
    log::info!("The world is upgraded ({:.1} s); its chunks follow as they are needed", started.elapsed().as_secs_f32());
    Ok(())
}

pub(super) fn exists(p: &Path) -> bool {
    p.symlink_metadata().is_ok()
}

fn folders(of: &Path) -> Vec<PathBuf> {
    let mut out: Vec<_> = fs::read_dir(of).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    out.sort();
    out
}

pub(super) fn files(of: &Path) -> Vec<PathBuf> {
    let mut out: Vec<_> = fs::read_dir(of).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    out.sort();
    out
}

pub(super) fn name(p: &Path) -> &str {
    p.file_name().and_then(|n| n.to_str()).unwrap_or("")
}

/// Moves a file or a folder. What stands in its new place is put aside, not deleted.
fn shift(dir: &Path, old: &str, new: &str) -> io::Result<()> {
    let (from, to) = (dir.join(old), dir.join(new));
    if !exists(&from) {
        return Ok(());
    }
    put_aside(&to)?;
    bring(&from, &to)
}

/// A name for something that is kept, but in nobody's way.
fn aside(p: &Path) -> PathBuf {
    (1..).map(|i| p.with_file_name(format!("{}_before_upgrade_{i}", name(p)))).find(|p| !exists(p)).unwrap()
}

/// Makes a place free, unless it is.
pub(super) fn put_aside(to: &Path) -> io::Result<()> {
    if exists(to) && fs::remove_dir(to).is_err() {
        let aside = aside(to);
        log::warn!("{} is in the way of the world's own files, and is now {}", to.display(), aside.display());
        fs::rename(to, &aside)?;
    }
    Ok(())
}

/// Moves a file or a folder, to another disk as well: then it is copied, and the old one stays
/// under another name.
pub(super) fn bring(from: &Path, to: &Path) -> io::Result<()> {
    let told = |e: io::Error| io::Error::new(e.kind(), format!("could not move {} to {}: {e}", from.display(), to.display()));
    if let Some(p) = to.parent() {
        fs::create_dir_all(p).map_err(told)?;
    }
    match fs::rename(from, to) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => copy_over(from, to).map_err(told),
        done => done.map_err(told),
    }
}

fn copy_over(from: &Path, to: &Path) -> io::Result<()> {
    fn copy(from: &Path, to: &Path) -> io::Result<()> {
        if !from.is_dir() {
            return fs::copy(from, to).map(|_| ());
        }
        fs::create_dir_all(to)?;
        fs::read_dir(from)?.try_for_each(|e| e.and_then(|e| copy(&e.path(), &to.join(e.file_name()))))
    }
    // (Whole or not at all, should it be stopped.)
    let coming = to.with_file_name(format!("{}_coming", name(to)));
    copy(from, &coming)?;
    fs::rename(coming, to)?;
    fs::rename(from, aside(from))
}

/// The folders of dimensions a data pack added: `dimensions/<namespace>/<path>`.
fn own_dimensions(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut look = folders(&dir.join("dimensions")).iter().flat_map(|ns| folders(ns)).collect::<Vec<_>>();
    while let Some(d) = look.pop() {
        for inner in folders(&d) {
            match name(&inner) {
                "data" => out.push(d.clone()),
                "region" | "entities" | "poi" => {}
                _ => look.push(inner),
            }
        }
    }
    out.sort();
    out
}

const DIMENSIONS: [(&str, &str); 3] = [("", "overworld"), ("DIM-1/", "the_nether"), ("DIM1/", "the_end")];

/// `ResourcePackLocationFileFix`, `DimensionStorageFileFix`, `PlayerStorageFileFix` and
/// `RemoveObsoleteFilesFileFix`.
fn move_files(dir: &Path) -> io::Result<()> {
    shift(dir, "resources.zip", "resourcepacks/resources.zip")?;
    const OF_DIMENSIONS: [(&str, &str); 3] = [("chunks", "chunk_tickets"), ("raids", "raids"), ("world_border", "world_border")];
    for d in own_dimensions(dir) {
        for (old, new) in OF_DIMENSIONS {
            shift(&d, &format!("data/{old}.dat"), &format!("data/minecraft/{new}.dat"))?;
        }
    }
    for (old_dir, dim) in DIMENSIONS {
        for (old, new) in OF_DIMENSIONS.into_iter().chain([("raids_end", "raids")]) {
            shift(dir, &format!("{old_dir}data/{old}.dat"), &format!("dimensions/minecraft/{dim}/data/minecraft/{new}.dat"))?;
        }
    }
    for f in files(&dir.join("data")) {
        let Some(what) = name(&f).strip_suffix(".dat") else { continue };
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let new = match what {
            "scoreboard" | "stopwatches" | "random_sequences" => format!("minecraft/{what}"),
            "idcounts" => "minecraft/maps/last_id".into(),
            _ => match (what.strip_prefix("command_storage_"), what.strip_prefix("map_")) {
                (Some(ns), _) if !ns.is_empty() && ns.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-')) => format!("{ns}/command_storage"),
                (_, Some(n)) if digits(n) => format!("minecraft/maps/{n}"),
                _ => continue,
            },
        };
        shift(dir, &format!("data/{what}.dat"), &format!("data/{new}.dat"))?;
    }
    for (old_dir, dim) in DIMENSIONS {
        for what in ["region", "entities", "poi"] {
            shift(dir, &format!("{old_dir}{what}"), &format!("dimensions/minecraft/{dim}/{what}"))?;
        }
    }
    for (old, new) in [("advancements", "advancements"), ("playerdata", "data"), ("stats", "stats")] {
        shift(dir, old, &format!("players/{new}"))?;
    }
    // Structures as versions before 1.13 noted them, and villages before 1.14.
    for f in ["", "DIM-1", "DIM1"].iter().flat_map(|d| files(&dir.join(d).join("data"))) {
        let what = name(&f).strip_suffix(".dat").unwrap_or("");
        let what = what.strip_suffix("_index").unwrap_or(what);
        let gone = [
            "villages", "villages_end", "villages_nether", "Monument", "Stronghold", "Mineshaft", "Temple", "Mansion", "Village", "Fortress", "EndCity",
        ];
        if gone.contains(&what) {
            fs::remove_file(&f)?;
        }
    }
    // (Only if there is nothing left in them.)
    for d in ["DIM-1/data", "DIM-1", "DIM1/data", "DIM1"] {
        let _ = fs::remove_dir(dir.join(d));
    }
    Ok(())
}

pub(super) fn write_data(path: &Path, data: Tag) -> io::Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    write_gzip_nbt(path, &Compound::of(vec![("data".into(), data), ("DataVersion".into(), Tag::Int(FILES))]))
}

/// `LevelDatToSavedDataFileFix`: most of what was in `level.dat` has a file of its own.
fn split_level(dir: &Path, level: &mut Compound, from: i32) -> io::Result<()> {
    let mut all = Tag::Compound(std::mem::take(level));
    upgrade_to(Kind::Level, &mut all, from, FILES);
    on(&mut all, |c| *level = std::mem::take(c));
    let data = dir.join("data/minecraft");
    let of = |dim: &str| dir.join("dimensions/minecraft").join(dim).join("data/minecraft");
    // (Of a dimension: once, because a server that was stopped may since have taken one of another
    // world in, `elsewhere`.)
    let once = |path: &Path, v: Tag| if exists(path) { Ok(()) } else { write_data(path, v) };
    if let Some(mut player) = level.remove("Player") {
        let old = player.as_compound().map_or(-1, version);
        upgrade_to(Kind::Player, &mut player, old, FILES);
        let id = player.as_compound().and_then(|p| p.get("UUID")).cloned();
        if id.is_none() {
            on(&mut player, |p| p.insert("DataVersion", Tag::Int(FILES)));
            let players = dir.join("players/data");
            fs::create_dir_all(&players)?;
            if let Tag::Compound(p) = &player {
                write_gzip_nbt(&players.join(format!("{}.dat", uuid::Uuid::nil())), p)?;
            }
        }
        level.insert("singleplayer_uuid", id.unwrap_or(Tag::IntArray(vec![0; 4])));
    }
    if let Some(border) = level.remove("world_border") {
        for (dim, scale) in [("overworld", 1.0), ("the_nether", 8.0), ("the_end", 1.0)] {
            let mut b = border.clone();
            on(&mut b, |b| {
                for k in ["center_x", "center_z"] {
                    b.change(k, |t| Tag::Double(t.as_f64().unwrap_or(0.0) / scale));
                }
            });
            once(&of(dim).join("world_border.dat"), b)?;
        }
    }
    if let Some(mut settings) = level.remove("world_gen_settings") {
        upgrade_to(Kind::WorldGen, &mut settings, from, FILES);
        write_data(&data.join("world_gen_settings.dat"), settings)?;
    }
    if let Some(fight) = level.remove("dragon_fight") {
        once(&of("the_end").join("ender_dragon_fight.dat"), fight)?;
    }
    for (field, path) in [
        ("wandering_trader_migration_data", data.join("wandering_trader.dat")),
        ("CustomBossEvents", data.join("custom_boss_events.dat")),
        ("weather_data", data.join("weather.dat")),
        ("scheduled_events", data.join("scheduled_events.dat")),
        ("game_rules", data.join("game_rules.dat")),
        ("world_clocks", data.join("world_clocks.dat")),
    ] {
        if let Some(v) = level.remove(field) {
            write_data(&path, v)?;
        }
    }
    Ok(())
}

/// Every file but those of chunks, mobs and points of interest.
fn small_files(dir: &Path) -> io::Result<()> {
    let data = dir.join("data/minecraft");
    for what in ["scoreboard", "random_sequences", "custom_boss_events", "world_gen_settings"] {
        saved_file(&data.join(format!("{what}.dat")), Kind::Saved(what));
    }
    for f in files(&data) {
        saved_file(&f, Kind::Saved(""));
    }
    for f in files(&data.join("maps")) {
        saved_file(&f, Kind::Saved(if name(&f) == "last_id.dat" { "" } else { "map" }));
    }
    let vanilla = DIMENSIONS.map(|(_, d)| dir.join("dimensions/minecraft").join(d));
    for d in own_dimensions(dir).into_iter().chain(vanilla) {
        for (file, kind) in [("chunk_tickets", "chunks"), ("raids", "raids"), ("world_border", "world_border"), ("ender_dragon_fight", "")] {
            saved_file(&d.join("data/minecraft").join(format!("{file}.dat")), Kind::Saved(kind));
        }
    }
    for f in files(&dir.join("players/data")).iter().filter(|f| name(f).ends_with(".dat")) {
        saved_file(f, Kind::Player);
    }
    for f in files(&dir.join("players/stats")) {
        json_file(&f, stats);
    }
    for f in files(&dir.join("players/advancements")) {
        json_file(&f, advancements);
    }
    Ok(())
}

/// One that can't be read stays as it is: whoever needs it says so.
fn saved_file(path: &Path, kind: Kind) {
    if !path.exists() {
        return;
    }
    let r = read_gzip_nbt(path).and_then(|mut c| {
        let from = version(&c);
        if from >= DATA_VERSION {
            return Ok(());
        }
        if from >= OLDEST {
            upgrade(kind, &mut c, from);
            if kind == Kind::Player {
                container::settle_entity(&mut c);
            }
        } else {
            log::warn!("{} is from before 1.18: what changed since is not brought up to date", path.display());
        }
        c.insert("DataVersion", Tag::Int(DATA_VERSION));
        write_gzip_nbt(path, &c)
    });
    if let Err(e) = r {
        log::warn!("{} could not be upgraded: {e}", path.display());
    }
}

type Json = serde_json::Map<String, serde_json::Value>;

fn json_file(path: &Path, f: fn(&mut Json, i32)) {
    if !name(path).ends_with(".json") {
        return;
    }
    let r = fs::read(path).and_then(|b| {
        let mut v: serde_json::Value = serde_json::from_slice(&b)?;
        let Some(o) = v.as_object_mut() else { return Ok(()) };
        // (A file that says nothing is as old as can be, to vanilla: 1.12.)
        let from = o.get("DataVersion").and_then(|v| v.as_i64()).unwrap_or(1343) as i32;
        if from >= DATA_VERSION {
            return Ok(());
        }
        f(o, from);
        o.insert("DataVersion".into(), DATA_VERSION.into());
        let tmp = path.with_extension("json_new");
        fs::write(&tmp, serde_json::to_vec(&v)?)?;
        fs::rename(tmp, path)
    });
    if let Err(e) = r {
        log::warn!("{} could not be upgraded: {e}", path.display());
    }
}

fn rename_keys(o: &mut Json, names: &[(&str, &str)]) {
    for (old, new) in names {
        if let Some(v) = o.remove(&format!("minecraft:{old}")) {
            o.insert(format!("minecraft:{new}"), v);
        }
    }
}

fn stats(file: &mut Json, from: i32) {
    let Some(stats) = file.get_mut("stats").and_then(|s| s.as_object_mut()) else { return };
    for (kind, of) in stats {
        let Some(of) = of.as_object_mut() else { continue };
        match walk::short(kind) {
            "mined" => steps::BLOCK_NAMES.iter().filter(|n| n.0 > from).for_each(|n| rename_keys(of, n.1)),
            "crafted" | "used" | "broken" | "picked_up" | "dropped" => steps::ITEM_NAMES.iter().filter(|n| n.0 > from).for_each(|n| rename_keys(of, n.1)),
            _ => {}
        }
    }
}

fn advancements(file: &mut Json, from: i32) {
    let criteria = file.get_mut("minecraft:husbandry/complete_catalogue").and_then(|a| a.get_mut("criteria")).and_then(|c| c.as_object_mut());
    if let Some(c) = criteria {
        let cat = |old: &str| {
            let mut s = old.to_string();
            if from < 3086 {
                if let Some(n) = s.strip_prefix("textures/entity/cat/").and_then(|n| n.strip_suffix(".png")) {
                    s = format!("minecraft:{}", if n == "british_shorthair" { "british" } else { n });
                }
            }
            if from < 3097 && s == "minecraft:british" {
                s = "minecraft:british_shorthair".into();
            }
            s
        };
        *c = std::mem::take(c).into_iter().map(|(k, v)| (cat(&k), v)).collect();
    }
    steps::ADVANCEMENTS.iter().filter(|n| n.0 > from).for_each(|n| rename_keys(file, n.1));
}

/// A chunk nobody went to since 1.17 is still as that version saved it. Nothing here can read
/// it, and to make it anew would be the end of what was built there: so the world is not opened.
fn no_chunks_too_old(dir: &Path) -> io::Result<()> {
    let mut regions = Vec::new();
    let mut look = vec![dir.to_path_buf()];
    while let Some(d) = look.pop() {
        for f in folders(&d) {
            match name(&f) {
                "region" => regions.extend(files(&f).into_iter().filter(|f| name(f).ends_with(".mca"))),
                _ if ["dimensions", "DIM-1", "DIM1"].iter().any(|n| f.starts_with(dir.join(n))) => look.push(f),
                _ => {}
            }
        }
    }
    let (next, old, unread) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get()).min(regions.len()) {
            s.spawn(|| {
                while let Some(path) = regions.get(next.fetch_add(1, Ordering::Relaxed)) {
                    crate::world::region::versions(path, &mut |v| match v {
                        Some(v) if v < OLDEST => drop(old.fetch_add(1, Ordering::Relaxed)),
                        Some(_) => {}
                        None => drop(unread.fetch_add(1, Ordering::Relaxed)),
                    });
                }
            });
        }
    });
    if unread.into_inner() > 0 {
        log::warn!("Some chunks can't be read; they will be made anew");
    }
    match old.into_inner() {
        0 => Ok(()),
        n => Err(refuse(format!(
            "{n} of its chunks were last saved by a version older than 1.18, which can't be read here. \
             Start the world once with Minecraft's own server (1.18 to 26.4) and the argument --forceUpgrade, then with Flint"
        ))),
    }
}

/// A chunk as it was read: older ones are brought to today's form, as today's version writes
/// it. `dimension` is the id of the dimension it is in.
pub fn chunk(c: &mut Compound, dimension: &str) {
    let from = version(c);
    if !(OLDEST..DATA_VERSION).contains(&from) {
        return;
    }
    c.insert("__context", compound([("dimension", string(dimension))]));
    upgrade(Kind::Chunk, c, from);
    c.remove("__context");
    c.each("block_entities", |b| {
        let known = b.str("id").and_then(|id| BLOCK_ENTITY_OF.iter().find(|(_, ty)| *ty == walk::short(id)));
        if let Some((_, ty)) = known {
            container::settle_items(ty, b);
        }
    });
}

/// The same for mobs, points of interest and structures.
pub fn record(kind: Kind, c: &mut Compound) {
    let from = version(c);
    if kind == Kind::Structure {
        return structure(c, from);
    }
    if (OLDEST..DATA_VERSION).contains(&from) {
        upgrade(kind, c, from);
        c.each("Entities", container::settle_entity);
    }
}

/// A structure template of version `from`, -1 if it does not say: then it is taken to be of 1.9
/// (`NbtUtils.getDataVersion(tag, 500)`).
pub(super) fn structure(c: &mut Compound, from: i32) {
    let from = if from < 0 { 500 } else { from };
    upgrade(if from < 704 { Kind::OldStructure } else { Kind::Structure }, c, from);
}
