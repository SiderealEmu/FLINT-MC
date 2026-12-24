//! The worlds plugins make while the server runs: what each is made of. The list is saved with
//! the world, in `data/flint/plugin_worlds.json`, so they are all there again after a restart.
//! Their chunks are where any dimension's are, in `dimensions/<plugin>/<name>`.

use super::dim::{self, Dim};
use super::dimgen;
use crate::data::items::datapack_json;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// What a world is made of.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    /// A dimension as a data pack writes it down: its type and its generator.
    pub stem: Value,
    pub seed: i64,
    pub structures: bool,
    /// Which one it is of all that were ever made here: that tells it from another that had
    /// or gets the same id. (`Worlds::make` counts.)
    pub number: u64,
    /// It is a copy of another, and not all of it is there yet.
    pub copying: bool,
}

/// The worlds of a server's world.
#[derive(Default)]
pub struct List {
    /// How many were ever made.
    pub made: u64,
    /// Those that are there, by id.
    pub worlds: BTreeMap<String, Made>,
}

fn file(world: &Path) -> PathBuf {
    world.join("data/flint/plugin_worlds.json")
}

/// The list as it is saved. (None saved: an empty one.)
pub fn read(world: &Path) -> Result<List, String> {
    let path = file(world);
    let text = match std::fs::read(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(List::default()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let v: Value = serde_json::from_slice(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let one = |(id, m): (&String, &Value)| {
        let made = Made {
            stem: m.get("stem")?.clone(),
            seed: m.get("seed")?.as_i64()?,
            structures: m.get("structures")?.as_bool()?,
            number: m.get("number")?.as_u64()?,
            copying: m.get("copying").is_some(),
        };
        Some((id.clone(), made))
    };
    let all = v.get("worlds").and_then(Value::as_object).ok_or_else(|| format!("{}: not a list of worlds", path.display()))?;
    let worlds = all.iter().map(|e| one(e).ok_or_else(|| format!("{}: {} is not written as a world", path.display(), e.0))).collect::<Result<_, _>>()?;
    Ok(List { made: v.get("made").and_then(Value::as_u64).unwrap_or(0), worlds })
}

/// Save the list. The old file stays whole until the new one is.
pub fn write(world: &Path, list: &List) -> io::Result<()> {
    let path = file(world);
    let one = |m: &Made| {
        let mut v = json!({"stem": m.stem, "seed": m.seed, "structures": m.structures, "number": m.number});
        if m.copying {
            v["copying"] = json!(true);
        }
        v
    };
    let all: serde_json::Map<String, Value> = list.worlds.iter().map(|(id, m)| (id.clone(), one(m))).collect();
    std::fs::create_dir_all(path.parent().expect("it is in a folder"))?;
    let new = path.with_extension("json.new");
    crate::backup::gate::pass();
    std::fs::write(&new, serde_json::to_vec_pretty(&json!({"made": list.made, "worlds": all}))?)?;
    std::fs::rename(&new, &path)
}

impl Made {
    /// What the list of dimensions says of it, where everything it names is there.
    pub fn listed(&self, key: &str) -> Result<dimgen::Listed, String> {
        self.terrain()?;
        let id = self.stem.get("type").and_then(Value::as_str).ok_or("its dimension type has to be named")?;
        let type_id = id.strip_prefix("minecraft:").unwrap_or(id).to_string();
        let ty = datapack_json(&format!("dimension_type/{type_id}")).ok_or_else(|| format!("unknown dimension type {id}"))?;
        Ok(dimgen::Listed { key: key.to_string(), type_id, ty, there: true, made: self.number })
    }

    pub fn terrain(&self) -> Result<dimgen::Terrain, String> {
        dimgen::parse_stem(&self.stem)
    }
}

/// Where the files of removed worlds wait to be deleted: next to them, under a name no world
/// can have.
pub const GONE: &str = ".removed-";

/// Where the chunks of the world with this id are.
pub fn folder(world: &Path, key: &str) -> PathBuf {
    let (plugin, name) = key.split_once(':').unwrap_or(("minecraft", key));
    world.join("dimensions").join(plugin).join(name)
}

/// Every world of the list is there again, before anyone asks for a dimension. One that cannot
/// be (a plugin's data pack is gone) is left alone: its files stay, and it is back when they are.
pub fn settle(world: &Path) {
    let mut list = read(world).unwrap_or_else(|e| {
        log::error!("The worlds plugins made cannot be read, so they are not there: {e}");
        List::default()
    });
    let half: Vec<String> = list.worlds.iter().filter(|(_, m)| m.copying).map(|(key, _)| key.clone()).collect();
    for key in &half {
        log::warn!("The server stopped while {key} was being copied from another world: it is not there (its plugin can make it again)");
        let _ = std::fs::remove_dir_all(folder(world, key));
        list.worlds.remove(key);
    }
    if !half.is_empty()
        && let Err(e) = write(world, &list)
    {
        log::error!("The list of worlds plugins made cannot be saved: {e}");
    }
    shows_go(world, &mut list);
    for (key, made) in &list.worlds {
        if Dim::from_key(key).is_some() {
            log::error!("A plugin made the world {key}, but a data pack has a dimension of that name now, which is the one that is there");
        } else if let Err(e) = made.listed(key).and_then(|l| dim::put(&l, |_| true)) {
            log::error!("The world {key}, made by a plugin, is not there for now: {e}");
        }
    }
    // What a server that was stopped in the middle of it had left to delete.
    let folders = |p: &Path| std::fs::read_dir(p).into_iter().flatten().flatten();
    for plugin in folders(&world.join("dimensions")) {
        for f in folders(&plugin.path()).filter(|f| f.file_name().to_string_lossy().starts_with(GONE)) {
            let _ = std::fs::remove_dir_all(f.path());
        }
    }
}

/// Worlds that recordings were being shown in as the server stopped (`replay::play`).
fn shows_go(world: &Path, list: &mut List) {
    use crate::replay::play::WORLDS;
    let listed = list.worlds.len();
    list.worlds.retain(|key, _| !key.starts_with(WORLDS));
    if list.worlds.len() < listed
        && let Err(e) = write(world, list)
    {
        log::error!("The list of worlds cannot be saved: {e}");
    }
    let (plugin, name) = WORLDS.split_once(':').expect("a key");
    let folders = std::fs::read_dir(world.join("dimensions").join(plugin)).into_iter().flatten().flatten();
    for f in folders.filter(|f| f.file_name().to_string_lossy().starts_with(name)) {
        let _ = std::fs::remove_dir_all(f.path());
    }
}

/// The files of a world that was never listed.
pub fn forget(world: &Path, key: &str) {
    if let Err(e) = delete_files(&folder(world, key)) {
        log::warn!("The files of {key} cannot be deleted: {e}");
    }
}

/// Delete a dimension's files. They are moved aside at once, so another world can have the name;
/// the deleting itself, which can take a while, is done on a thread of its own.
pub fn delete_files(folder: &Path) -> io::Result<()> {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static N: AtomicU32 = AtomicU32::new(0);
    if !folder.exists() {
        return Ok(());
    }
    let parent = folder.parent().expect("a dimension's folder is in another");
    let gone = (0..).map(|_| parent.join(format!("{GONE}{}", N.fetch_add(1, Relaxed)))).find(|p| !p.exists()).expect("a free name");
    std::fs::rename(folder, &gone)?;
    std::thread::Builder::new().name("remove-world".into()).spawn(move || {
        if let Err(e) = std::fs::remove_dir_all(&gone) {
            log::warn!("{} is left over from a removed world: {e}", gone.display());
        }
    })?;
    Ok(())
}
