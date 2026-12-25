//! Tables worked out from the data packs' tags: made when first asked for, and again after a
//! `/reload` that changed the tags.

use super::blocks::{flag, registry};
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
        self.bits().contains(block)
    }
    #[inline]
    pub fn bits(&self) -> &'static Bits {
        self.bits.get_or_init(|| items::tags().block(&self.name).unwrap_or(&NOTHING))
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

/// Whether a block takes the breath of whoever is in it (`isSuffocating`): one that fills its block
/// and is in the tag `causes_suffocation`, but for those that have a rule of their own.
#[inline]
pub fn suffocates(state: u16) -> bool {
    // (Nothing while the tag says what vanilla's does, which is what the flag is made from.)
    static OTHERS: Reloaded<Option<Box<[bool]>>> = Reloaded::new();
    match OTHERS.get_or_init(breath_by_tag) {
        None => registry().info(state).has(flag::SUFFOCATES),
        Some(all) => all[state as usize],
    }
}

fn breath_by_tag() -> Option<Box<[bool]>> {
    let r = registry();
    let tag = items::tags().block("causes_suffocation").unwrap_or(&NOTHING);
    let by_flag = |s: usize| r.info(s as u16).has(flag::SUFFOCATES);
    let by_tag = |s: usize| {
        // (Blocks that plugins add are as their templates are.)
        let block = r.block_of(s as u16);
        if s >= r.vanilla_states || own_breath(block.name) {
            return by_flag(s);
        }
        tag.contains(r.block_index(s as u16)) && *r.shapes[r.info(s as u16).shape as usize] == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
    };
    let all: Box<[bool]> = (0..r.info.len()).map(by_tag).collect();
    all.iter().enumerate().any(|(s, &b)| b != by_flag(s)).then_some(all)
}

/// Blocks with an `isSuffocating` of their own in `Blocks`.
fn own_breath(name: &str) -> bool {
    matches!(name, "mangrove_roots" | "glass" | "tinted_glass" | "moving_piston" | "piston" | "sticky_piston" | "farmland" | "dirt_path" | "soul_sand" | "mud")
        || ["_leaves", "_stained_glass", "copper_grate", "shulker_box"].iter().any(|end| name.ends_with(end))
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_suffocates_follows_from_the_tag() {
        let r = super::registry();
        let tag = super::items::tags().block("causes_suffocation").unwrap();
        let wrong: Vec<_> = (0..r.vanilla_states as u16)
            .filter(|&s| {
                let full = *r.shapes[r.info(s).shape as usize] == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
                !super::own_breath(r.block_of(s).name) && r.info(s).has(super::flag::SUFFOCATES) != (full && tag.contains(r.block_index(s)))
            })
            .map(|s| r.block_of(s).name)
            .collect();
        assert_eq!(wrong, [""; 0]);
    }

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
