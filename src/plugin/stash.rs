//! Items the server keeps for plugins: named stashes of 54 slots, for item menus players put
//! things into (a backpack, a guild's vault). One is read from the world's folder when somebody
//! asks for it, and leaves the memory again once it is saved and nobody looks at it.

use super::words;
use crate::game::item::ItemStack;
use crate::game::{container, player};
use crate::nbt::{Compound, Tag};
use parking_lot::Mutex;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

pub const SLOTS: usize = 54;

struct Stash {
    plugin: String,
    name: String,
    items: Vec<ItemStack>,
    /// Other than its file says.
    changed: bool,
    /// The players who moved something in or out since its file was written.
    moved_by: BTreeSet<Uuid>,
    /// Whether a plugin changed it itself since then.
    by_plugin: bool,
}

impl Stash {
    /// As its file has it. None: it is empty and has none.
    fn to_nbt(&self) -> Option<Compound> {
        if self.items.iter().all(ItemStack::is_empty) {
            return None;
        }
        let mut c = Compound::new();
        c.insert("DataVersion", Tag::Int(crate::game::mob::store::DATA_VERSION));
        c.insert("Items", container::write_items(&self.items));
        Some(c)
    }
}

/// The stashes that are in memory, by the number menus know them by.
#[derive(Default)]
pub struct Stashes {
    last: u32,
    list: BTreeMap<u32, Stash>,
    writing: Arc<Writing>,
    /// They were to be written while others still were.
    late: bool,
    /// Who left since then: what has to do with them is to be written (`due`).
    left: BTreeSet<Uuid>,
    /// The players whose things a plugin changed since a stash that one changed was written. What it puts into
    /// a stash may have been theirs, and the other way around.
    handled: BTreeSet<Uuid>,
}

/// The thread that writes stashes, while there is one.
#[derive(Default)]
struct Writing {
    busy: AtomicBool,
    failed: Mutex<Vec<u32>>,
}

impl Writing {
    fn wait(&self) {
        while self.busy.load(Ordering::Acquire) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

fn folder(world: &Path, plugin: &str) -> PathBuf {
    world.join("data/flint/stashes").join(plugin)
}

fn file(world: &Path, plugin: &str, name: &str) -> PathBuf {
    folder(world, plugin).join(format!("{name}.dat"))
}

fn delete(file: &Path) -> std::io::Result<()> {
    for f in [file.with_extension("dat_old"), file.to_path_buf()] {
        if f.exists() {
            std::fs::remove_file(f)?;
        }
    }
    Ok(())
}

impl Stashes {
    /// The stash of this name. One nobody has put anything into is empty.
    pub fn open(&mut self, world: &Path, plugin: &str, name: &str) -> Result<u32, String> {
        words::check_file_name(name, "a stash")?;
        if let Some((&n, _)) = self.list.iter().find(|(_, s)| s.name == name && s.plugin == plugin) {
            return Ok(n);
        }
        let path = file(world, plugin, name);
        // (The one before is all there is if the server was cut off while it saved.)
        let old = path.with_extension("dat_old");
        let path = if !path.exists() && old.exists() { old } else { path };
        let items = if path.exists() {
            // (An empty one in its place would be saved over what is in there.)
            let c = player::read_file(&path).ok_or_else(|| format!("{} cannot be read", path.display()))?;
            container::read_items(c.list("Items"), SLOTS)
        } else {
            vec![ItemStack::EMPTY; SLOTS]
        };
        self.last += 1;
        self.list.insert(self.last, Stash { plugin: plugin.into(), name: name.into(), items, changed: false, moved_by: BTreeSet::new(), by_plugin: false });
        Ok(self.last)
    }

    pub fn items(&self, stash: u32) -> &[ItemStack] {
        self.list.get(&stash).map_or(&[], |s| &s.items)
    }

    pub fn set(&mut self, stash: u32, slot: usize, item: ItemStack) {
        if let Some(s) = self.list.get_mut(&stash)
            && let Some(old) = s.items.get_mut(slot)
            && *old != item
        {
            *old = item;
            s.changed = true;
            s.by_plugin = true;
        }
    }

    /// A player moved something: this is in it now, from the first slot on.
    pub fn moved(&mut self, stash: u32, items: &[ItemStack], by: Uuid) {
        if let Some(s) = self.list.get_mut(&stash)
            && s.items.iter().zip(items).any(|(old, new)| old != new)
        {
            s.items.iter_mut().zip(items).for_each(|(old, new)| old.clone_from(new));
            s.changed = true;
            s.moved_by.insert(by);
        }
    }

    /// A plugin changed what this player has.
    pub fn handled(&mut self, player: Uuid) {
        self.handled.insert(player);
    }

    /// All players were written just now, and the stashes with them.
    pub fn all_saved(&mut self) {
        if !self.late {
            self.handled.clear();
        }
    }

    /// This player left, and is in a file as they were then: see `due`.
    pub fn left(&mut self, player: Uuid) {
        self.left.insert(player);
    }

    /// Whether some are to be written before the time comes for all, and can be now.
    pub fn are_due(&self) -> bool {
        (self.late || !self.left.is_empty()) && !self.writing.busy.load(Ordering::Acquire)
    }

    /// Which are to be written now, and the players who have to be with them: after a crash nothing may be in
    /// both or in neither. Those are the stashes that who left moved something in or out of, who else did that,
    /// what else they moved, and so on. The others wait until the land is saved too (a plugin may have put
    /// something into them that lay there).
    pub fn due(&self) -> (BTreeSet<u32>, BTreeSet<Uuid>) {
        let changed = || self.list.iter().filter(|(_, s)| s.changed);
        let mut players = self.left.clone();
        let mut stashes: BTreeSet<u32> = changed().filter(|_| self.late).map(|(n, _)| *n).collect();
        loop {
            let before = (stashes.len(), players.len());
            for (n, s) in changed() {
                let theirs = !s.moved_by.is_disjoint(&players) || s.by_plugin && !self.handled.is_disjoint(&players);
                if theirs || stashes.contains(n) {
                    stashes.insert(*n);
                    players.extend(&s.moved_by);
                    players.extend(self.handled.iter().filter(|_| s.by_plugin));
                }
            }
            if before == (stashes.len(), players.len()) {
                return (stashes, players);
            }
        }
    }

    /// Put an item into the first `slots` slots, as a hopper does. Returns what found no place.
    pub fn add(&mut self, stash: u32, slots: usize, mut item: ItemStack) -> ItemStack {
        let Some(s) = self.list.get_mut(&stash) else { return item };
        let slots = slots.min(SLOTS);
        for old in s.items[..slots].iter_mut() {
            if old.is_empty() || !old.stacks_with(&item) {
                continue;
            }
            let n = item.count.min(old.max_stack().saturating_sub(old.count));
            if n > 0 {
                old.count += n;
                item.shrink(n);
                s.changed = true;
                s.by_plugin = true;
            }
            if item.is_empty() {
                return ItemStack::EMPTY;
            }
        }
        for old in s.items[..slots].iter_mut().filter(|o| o.is_empty()) {
            let n = item.max_stack().min(item.count);
            *old = item.split(n);
            s.changed = true;
            s.by_plugin = true;
            if item.is_empty() {
                return ItemStack::EMPTY;
            }
        }
        item
    }

    /// Throw one away with everything in it. False when there was nothing. (Its file goes when those that
    /// changed are written: what was in it may be a player's now, and is in no file of theirs yet.)
    pub fn remove(&mut self, stash: u32) -> bool {
        let Some(s) = self.list.get_mut(&stash) else { return false };
        let some = s.items.iter().any(|i| !i.is_empty());
        if some {
            s.items.fill(ItemStack::EMPTY);
            (s.changed, s.by_plugin) = (true, true);
        }
        some
    }

    /// The names of a plugin's stashes that hold something.
    pub fn names(&self, world: &Path, plugin: &str) -> Vec<String> {
        let saved = std::fs::read_dir(folder(world, plugin)).into_iter().flatten().flatten();
        let mut names: BTreeSet<String> = saved.filter_map(|e| e.file_name().to_str()?.strip_suffix(".dat").map(str::to_string)).collect();
        for s in self.list.values().filter(|s| s.plugin == plugin) {
            if s.items.iter().all(ItemStack::is_empty) {
                names.remove(&s.name);
            } else {
                names.insert(s.name.clone());
            }
        }
        names.into_iter().collect()
    }

    /// Write what changed (`only` these of it), on a thread of its own unless it has to be done `now`.
    /// Those that are written and nobody looks at (`seen`) leave the memory.
    pub fn save(&mut self, world: &Path, seen: &BTreeSet<u32>, only: Option<&BTreeSet<u32>>, now: bool) {
        if now {
            self.writing.wait();
        } else if self.writing.busy.load(Ordering::Acquire) {
            self.late = true;
            return;
        }
        self.late = false;
        self.left.clear();
        self.failed_again();
        self.list.retain(|n, s| s.changed || seen.contains(n));
        let mut work = Vec::new();
        for (&n, s) in self.list.iter_mut().filter(|(n, s)| s.changed && only.is_none_or(|o| o.contains(n))) {
            s.changed = false;
            s.moved_by.clear();
            if std::mem::take(&mut s.by_plugin) {
                self.handled.clear();
            }
            work.push((n, file(world, &s.plugin, &s.name), s.to_nbt()));
        }
        if work.is_empty() {
            return;
        }
        let writing = self.writing.clone();
        let write = move || {
            for (n, path, items) in work {
                let done = items.map_or_else(|| delete(&path), |c| player::write_file(&path, &c));
                if let Err(e) = done {
                    log::error!("saving {} failed: {e}", path.display());
                    writing.failed.lock().push(n);
                }
            }
            writing.busy.store(false, Ordering::Release);
        };
        if now {
            write();
            self.failed_again();
        } else {
            self.writing.busy.store(true, Ordering::Release);
            tokio::task::spawn_blocking(write);
        }
    }

    #[cfg(test)]
    pub fn stays(&mut self, player: Uuid) {
        self.left.remove(&player);
    }

    #[cfg(test)]
    pub fn pretend_to_write(&self, busy: bool) {
        if busy {
            self.writing.wait();
        }
        self.writing.busy.store(busy, Ordering::Release);
    }

    /// What could not be written is tried again the next time.
    fn failed_again(&mut self) {
        for n in std::mem::take(&mut *self.writing.failed.lock()) {
            if let Some(s) = self.list.get_mut(&n) {
                s.changed = true;
            }
        }
    }
}
