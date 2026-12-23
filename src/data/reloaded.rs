//! Tables worked out from the data packs' tags: made when first asked for, and again after a
//! `/reload` that changed the tags.

use super::items::{self, Bits};
use parking_lot::Mutex;
use std::borrow::Cow;
use std::sync::atomic::{AtomicPtr, Ordering};

/// A `OnceLock` for what tags have a say in: it forgets when the data packs' tags change.
/// (What it held before is never freed, so references to it stay good.)
pub struct Reloaded<T: 'static> {
    /// The table, with the `items::overlay_load` it was made in.
    now: AtomicPtr<(u64, T)>,
    making: Mutex<()>,
}

impl<T: Send + Sync + 'static> Reloaded<T> {
    pub const fn new() -> Self {
        Reloaded { now: AtomicPtr::new(std::ptr::null_mut()), making: Mutex::new(()) }
    }

    #[inline]
    pub fn get_or_init(&self, make: impl FnOnce() -> T) -> &'static T {
        match self.current() {
            Some(t) => t,
            None => self.renew(make),
        }
    }

    #[inline]
    fn current(&self) -> Option<&'static T> {
        // SAFETY: only `renew` stores here, pointers from `Box::leak` that are never freed.
        let (load, t) = unsafe { self.now.load(Ordering::Acquire).as_ref() }?;
        (*load == items::overlay_load()).then_some(t)
    }

    #[cold]
    fn renew(&self, make: impl FnOnce() -> T) -> &'static T {
        let _one = self.making.lock();
        if let Some(t) = self.current() {
            return t;
        }
        // The number comes first: tags that change while the table is made make it an old one.
        let load = items::overlay_load();
        let made = Box::leak(Box::new((load, make())));
        self.now.store(made, Ordering::Release);
        &made.1
    }
}

impl<T: std::fmt::Debug + Send + Sync + 'static> std::fmt::Debug for Reloaded<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        self.current().fmt(f)
    }
}

impl<T: Send + Sync + 'static> Default for Reloaded<T> {
    fn default() -> Self {
        Reloaded::new()
    }
}

static NOTHING: Bits = Bits::empty();

/// A block tag to ask often, with what the data packs have in it now.
pub struct BlockTag {
    name: Cow<'static, str>,
    bits: Reloaded<&'static Bits>,
}

impl BlockTag {
    pub const fn new(name: &'static str) -> BlockTag {
        BlockTag { name: Cow::Borrowed(name), bits: Reloaded::new() }
    }
    /// The tag a data file names (`minecraft:` optional).
    pub fn named(name: &str) -> BlockTag {
        BlockTag { name: Cow::Owned(name.to_string()), bits: Reloaded::new() }
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Whether a block, by its index, is in it.
    #[inline]
    pub fn has(&self, block: u16) -> bool {
        self.bits.get_or_init(|| items::tags().block(&self.name).unwrap_or(&NOTHING)).contains(block)
    }
}

/// An item tag to ask often, with what the data packs have in it now.
pub struct ItemTag {
    name: &'static str,
    bits: Reloaded<&'static Bits>,
}

impl ItemTag {
    pub const fn new(name: &'static str) -> ItemTag {
        ItemTag { name, bits: Reloaded::new() }
    }
    #[inline]
    pub fn has(&self, item: u16) -> bool {
        self.bits.get_or_init(|| items::tags().item(self.name).unwrap_or(&NOTHING)).contains(item)
    }
}

/// A fluid tag, with what the data packs have in it now.
pub struct FluidTag {
    name: &'static str,
    /// Bit k: fluids of kind k (`behavior::EMPTY`, `WATER`, `LAVA`).
    kinds: Reloaded<u8>,
}

impl FluidTag {
    pub const fn new(name: &'static str) -> FluidTag {
        FluidTag { name, kinds: Reloaded::new() }
    }
    #[inline]
    pub fn has(&self, kind: u8) -> bool {
        let kinds = self.kinds.get_or_init(|| {
            let ids = super::start_files::tag_ids("fluid", self.name).unwrap_or_default();
            ids.iter().filter_map(|id| ["empty", "water", "lava"].iter().position(|n| n == id)).fold(0, |bits, kind| bits | 1 << kind)
        });
        // (Plugins' liquids are in none of them.)
        kind < 8 && kinds >> kind & 1 != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_once_for_the_same_tags() {
        static T: Reloaded<Vec<u8>> = Reloaded::new();
        // (Other tests may load packs meanwhile.)
        let same = (0..100).any(|_| std::ptr::eq(T.get_or_init(|| vec![1]), T.get_or_init(|| vec![2])));
        assert!(same);
        let old = T.get_or_init(|| vec![1]);
        T.now.store(Box::leak(Box::new((u64::MAX, vec![3]))), Ordering::Release);
        assert_eq!(T.get_or_init(|| vec![4]), &[4]);
        assert!(!old.is_empty());
    }
    /// A misspelt or renamed tag is empty and says nothing, so the names in the source are looked
    /// up here.
    #[test]
    fn the_tags_asked_for_are_vanillas() {
        fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    files(&p, out);
                } else if p.extension().is_some_and(|e| e == "rs") && !p.to_str().unwrap().contains("test") {
                    out.push(p);
                }
            }
        }
        let mut all = Vec::new();
        files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        let calls = [
            ("BlockTag::new(\"", "block"),
            ("tags().block(\"", "block"),
            ("ItemTag::new(\"", "item"),
            ("tags().item(\"", "item"),
            ("FluidTag::new(\"", "fluid"),
            ("tag_ids(\"", ""),
        ];
        let (mut seen, mut unknown) = (0, Vec::new());
        for file in all {
            let text = std::fs::read_to_string(&file).unwrap();
            for (call, registry) in calls {
                for (at, _) in text.match_indices(call) {
                    let mut words = text[at + call.len()..].split('"');
                    let first = words.next().unwrap();
                    let (registry, tag) = match (registry, words.next()) {
                        ("", Some(", ")) => (first, words.next().unwrap()),
                        ("", _) => continue,
                        _ => (registry, first),
                    };
                    seen += 1;
                    if crate::data::start_files::tag_ids(registry, tag).is_none() {
                        unknown.push(format!("{registry}/{tag} in {}", file.display()));
                    }
                }
            }
        }
        assert!(seen > 100 && unknown.is_empty(), "{seen} looked up, unknown: {unknown:#?}");
    }
}
