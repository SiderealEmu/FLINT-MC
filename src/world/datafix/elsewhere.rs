//! Worlds of Paper and Spigot, which keep parts of a world in other places than vanilla. To
//! vanilla the Nether and the End of such a world are not there, or its seed and its game rules
//! are gone; here all of it is brought where it belongs.
//!
//! - Paper since 26.1 keeps what counts for the whole world (its seed, its game rules, the weather
//!   and the time) with the files of each dimension. The overworld's are the ones that count.
//! - Paper before that and Spigot make worlds of their own of the Nether and the End: the folders
//!   `world_nether` and `world_the_end` beside `world`.

use super::folder::{FILES, bring, exists, files, name, put_aside, write_data};
use super::{Fields, Kind, on, upgrade_to, version};
use crate::nbt::{Compound, Tag};
use crate::world::read_gzip_nbt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const OVERWORLD: &str = "dimensions/minecraft/overworld/data/minecraft";
const SETTINGS: &str = "world_gen_settings";
/// What counts for the whole world. The settings come last: they say that the rest is still to do.
const WHOLE: [&str; 6] = ["game_rules", "scheduled_events", "wandering_trader", "weather", "world_clocks", SETTINGS];

/// A dimension that has a folder of its own beside the world's: what the folder's name ends with,
/// where older versions keep the dimension in it, and its name.
const APART: [(&str, &str, &str); 2] = [("_nether", "DIM-1", "the_nether"), ("_the_end", "DIM1", "the_end")];

/// What there is of a world in other places.
#[derive(Default)]
pub(super) struct Elsewhere {
    /// What counts for the whole world lies with the overworld.
    whole: bool,
    /// The Nether (0) or the End (1), the world made of it, and the folder in that.
    apart: Vec<(usize, PathBuf, PathBuf)>,
}

fn dat(of: &str, what: &str) -> String {
    format!("{of}/{what}.dat")
}

/// Whether there are chunks of a dimension.
fn has_land(dimension: &Path) -> bool {
    files(&dimension.join("region")).iter().any(|f| name(f).ends_with(".mca"))
}

fn seed(settings: &Path) -> Option<i64> {
    read_gzip_nbt(settings).ok()?.compound("data")?.long("seed")
}

impl Elsewhere {
    /// Looks for them. What there is twice stays where it is, and one is told.
    pub fn of(dir: &Path, level: &Compound) -> Elsewhere {
        let mut out = Elsewhere::default();
        // (A world made here has nothing elsewhere: what lies beside it was another's.)
        if level.flag_or(crate::world::past::ALL_NEW, false) {
            return out;
        }
        let (theirs, ours) = (dir.join(dat(OVERWORLD, SETTINGS)), dir.join(dat("data/minecraft", SETTINGS)));
        if theirs.exists() {
            out.whole = !ours.exists();
            if let (false, Some(a), Some(b)) = (out.whole, seed(&theirs), seed(&ours))
                && a != b
            {
                log::warn!(
                    "The world was made by Paper with the seed {a}, and later opened by a server that did not find it and went on with the seed {b}. \
                     If new land does not fit the old one, stop the server, delete {} and start it again",
                    ours.display()
                );
            }
        }
        let Some(own) = dir.file_name().and_then(|n| n.to_str()) else { return out };
        for (i, (end, old, new)) in APART.into_iter().enumerate() {
            let world = dir.with_file_name(format!("{own}{end}"));
            let new = format!("dimensions/minecraft/{new}");
            let Some(from) = [old, &new].map(|d| world.join(d)).into_iter().find(|d| has_land(d)) else { continue };
            match [old, &new].map(|d| dir.join(d)).into_iter().find(|d| has_land(d)) {
                None => out.apart.push((i, world, from)),
                Some(have) => log::warn!(
                    "{} is not used, because the world has one of its own. If that is the one you miss, stop the server, delete {} and start it again",
                    from.display(),
                    have.display()
                ),
            }
        }
        out
    }

    pub fn any(&self) -> bool {
        self.whole || !self.apart.is_empty()
    }

    /// The worlds made of single dimensions.
    pub fn worlds(&self) -> impl Iterator<Item = &Path> {
        self.apart.iter().map(|a| a.1.as_path())
    }

    /// Brings all of it into the world, whose files are where they are since 26.1.
    pub fn take(&self, dir: &Path) -> io::Result<()> {
        if self.whole {
            log::info!("The world was saved by Paper: its seed, game rules, weather and time go where Minecraft's own server has them");
            for what in WHOLE {
                let (theirs, ours) = (dir.join(dat(OVERWORLD, what)), dir.join(dat("data/minecraft", what)));
                // (Paper leaves clocks in both places. The ones over here stand still.)
                if theirs.exists() && (what == "world_clocks" || !ours.exists()) {
                    fs::create_dir_all(dir.join("data/minecraft"))?;
                    fs::rename(&theirs, &ours)?;
                }
            }
        }
        for (i, world, from) in &self.apart {
            let to = dir.join("dimensions/minecraft").join(APART[*i].2);
            log::info!("{} becomes a part of the world, as Minecraft's own server has it. Nothing else in {} is needed any more", from.display(), world.display());
            let data = to.join("data/minecraft");
            fs::create_dir_all(&data)?;
            // What older versions say of it in the world's `level.dat`.
            if let Some((mut level, was)) = read_level(world).filter(|(_, was)| *was < FILES) {
                upgrade_to(Kind::Level, &mut level, was, FILES);
                let mut said = Vec::new();
                on(&mut level, |l| said = vec![("world_border", l.remove("world_border")), ("ender_dragon_fight", l.remove("dragon_fight").filter(|_| *i == 1))]);
                for (file, v) in said.into_iter().filter_map(|(f, v)| Some((f, v?))) {
                    write_data(&data.join(format!("{file}.dat")), v)?;
                }
            }
            for (old, new) in [
                ("chunks", "chunk_tickets"),
                ("raids", "raids"),
                ("raids_end", "raids"),
                ("world_border", "world_border"),
                ("minecraft/chunk_tickets", "chunk_tickets"),
                ("minecraft/raids", "raids"),
                ("minecraft/world_border", "world_border"),
                ("minecraft/ender_dragon_fight", "ender_dragon_fight"),
            ] {
                let old = from.join("data").join(format!("{old}.dat"));
                if old.exists() {
                    bring(&old, &data.join(format!("{new}.dat")))?;
                }
            }
            // (Its chunks last: without them it is still to be done.)
            for what in ["entities", "poi", "region"] {
                let old = from.join(what);
                if exists(&old) {
                    put_aside(&to.join(what))?;
                    bring(&old, &to.join(what))?;
                }
            }
            for left in ["data/minecraft", "data", ""] {
                let _ = fs::remove_dir(from.join(left));
            }
        }
        Ok(())
    }
}

/// The `Data` of a world's `level.dat`, and the version that wrote it.
fn read_level(world: &Path) -> Option<(Tag, i32)> {
    let level = read_gzip_nbt(&world.join("level.dat")).ok()?.remove("Data")?;
    let was = version(level.as_compound()?);
    Some((level, was))
}
