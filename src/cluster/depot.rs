//! The files of a world that is on another machine. Land and players are always read from the lead's disk and
//! written there, so that they are all in one place, and whoever gets a piece of land finds it as the last one
//! left it. Everything else in a joined machine's own folder is a copy, and thrown away.

use crate::world::region::Raw;
use parking_lot::RwLock;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The lead's disk. Paths are those in the world's folder, with `/` between their names. What is written is
/// there for whoever reads later, also on another machine.
pub trait Depot: Send + Sync {
    fn chunk(&self, folder: &str, x: i32, z: i32) -> io::Result<Option<Raw>>;
    fn put_chunk(&self, folder: &str, x: i32, z: i32, raw: Raw) -> io::Result<()>;
    /// Returns once all that was written is on the disk.
    fn flush(&self) -> io::Result<()>;
    fn file(&self, path: &str) -> io::Result<Vec<u8>>;
    fn put_file(&self, path: &str, bytes: &[u8]) -> io::Result<()>;
}

static ANY: AtomicBool = AtomicBool::new(false);
static ALL: RwLock<Vec<(PathBuf, Arc<dyn Depot>)>> = RwLock::new(Vec::new());

/// From now on the land and the players of the world in this folder are there.
pub fn lies_at(world: &Path, depot: Arc<dyn Depot>) {
    let mut all = ALL.write();
    all.retain(|(p, _)| p != world);
    all.push((world.into(), depot));
    ANY.store(true, Ordering::Release);
}

/// The depot of a path, and what the path is there.
#[inline]
pub fn of(path: &Path) -> Option<(Arc<dyn Depot>, String)> {
    if !ANY.load(Ordering::Acquire) { None } else { look(path) }
}

#[cold]
fn look(path: &Path) -> Option<(Arc<dyn Depot>, String)> {
    ALL.read().iter().find_map(|(world, d)| {
        let rest = path.strip_prefix(world).ok()?;
        let names: Option<Vec<&str>> = rest.components().map(|c| c.as_os_str().to_str()).collect();
        Some((d.clone(), names?.join("/")))
    })
}

/// The same for one of the small files that are kept there: those of players.
#[inline]
pub fn of_file(path: &Path) -> Option<(Arc<dyn Depot>, String)> {
    of(path).filter(|(_, p)| is_players(p))
}

pub fn is_players(path: &str) -> bool {
    path.starts_with("players/") && !path.split('/').any(|n| n.is_empty() || n == "." || n == ".." || n.contains('\\') || n.contains(':'))
}

/// Whether a folder in a world is one for chunks, entities or points of interest of a dimension.
pub fn is_land(folder: &str) -> bool {
    let names: Vec<&str> = folder.split('/').collect();
    matches!(names.last(), Some(&("region" | "entities" | "poi"))) && !names.iter().any(|n| n.is_empty() || *n == "." || *n == ".." || n.contains('\\') || n.contains(':'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_belongs_there_is_asked_for() {
        for (p, land, players) in [
            ("region", true, false),
            ("DIM-1/poi", true, false),
            ("dimensions/a/b/entities", true, false),
            ("players/data/x.dat", false, true),
            ("players/../level.dat", false, false),
            ("../other/region", false, false),
            ("/etc/region", false, false),
            ("level.dat", false, false),
            ("players/..\\..\\x", false, false),
            ("C:/region", false, false),
        ] {
            assert_eq!((is_land(p), is_players(p)), (land, players), "{p}");
        }
    }
}
