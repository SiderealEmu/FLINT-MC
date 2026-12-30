//! Lines plugins put below the names of items, the game's own among them (`set-item-lines`).
//!
//! They are part of what the games are told of a stack and never of the stack itself: Java gets
//! them as the last of its `lore`, Bedrock in its item's `display`. A Java player in creative mode
//! sends stacks back as they were told, so there they are taken off again.

use super::content;
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
use parking_lot::RwLock;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const MOST: usize = 8;
const LONGEST: usize = 128;

/// By item, as `key` names it, and then by plugin.
static LINES: RwLock<Lines> = RwLock::new(BTreeMap::new());
/// Whether there are any: most servers have none, and every stack that is sent asks.
static ANY: AtomicBool = AtomicBool::new(false);
/// What the lines of items were before, the newest last: a stack that somebody in creative mode holds since then comes back with
/// those.
static BEFORE: RwLock<BTreeMap<String, Vec<Vec<String>>>> = RwLock::new(BTreeMap::new());
/// So many are known of each item, and of so many items.
const MOST_BEFORE: usize = 16;
const MOST_ITEMS_BEFORE: usize = 4096;
/// Another number for other lines; 0 for none.
static STATE: AtomicU64 = AtomicU64::new(0);

type Lines = BTreeMap<String, BTreeMap<String, Vec<String>>>;

fn changed(all: &Lines) {
    let state = if all.is_empty() {
        0
    } else {
        let mut h = DefaultHasher::new();
        all.hash(&mut h);
        h.finish() | 1
    };
    STATE.store(state, Ordering::Release);
    ANY.store(!all.is_empty(), Ordering::Release);
}

/// Keep in mind what an item's lines are, which are about to change.
fn note(item: &str, of: &BTreeMap<String, Vec<String>>) {
    let lines: Vec<String> = of.values().flatten().cloned().collect();
    let mut before = BEFORE.write();
    if lines.is_empty() || before.len() >= MOST_ITEMS_BEFORE && !before.contains_key(item) {
        return;
    }
    let all = before.entry(item.to_string()).or_default();
    all.retain(|have| *have != lines);
    all.push(lines);
    let more = all.len().saturating_sub(MOST_BEFORE);
    all.drain(..more);
}

/// Which lines there are, for what is made once and has them in it (Bedrock's recipes and creative inventory). The
/// same lines have the same number, also when their plugin was loaded again.
pub fn state() -> u64 {
    STATE.load(Ordering::Acquire)
}

/// `bread`, or `gems:ruby`.
fn key(s: &ItemStack) -> &'static str {
    content::item_id_of(s).unwrap_or_else(|| s.info().name)
}

pub fn set(plugin: &str, item: &str, lines: Vec<String>) -> Result<(), String> {
    if lines.len() > MOST {
        return Err(format!("an item has at most {MOST} lines, not {}", lines.len()));
    }
    if lines.iter().any(|l| l.chars().count() > LONGEST || l.chars().any(char::is_control)) {
        return Err(format!("a line is longer than {LONGEST} characters or not one line"));
    }
    let item = content::cooldown_named(item).ok_or_else(|| format!("there is no item \"{item}\""))?;
    let mut all = LINES.write();
    if let Some(of) = all.get(&*item).filter(|of| of.get(plugin) != Some(&lines)) {
        note(&item, of);
    }
    if lines.is_empty() {
        if let Some(of) = all.get_mut(&*item) {
            of.remove(plugin);
        }
        all.retain(|_, of| !of.is_empty());
    } else {
        all.entry(item.into_owned()).or_default().insert(plugin.into(), lines);
    }
    changed(&all);
    Ok(())
}

/// A plugin stopped, or all of them did.
pub fn gone(plugin: Option<&str>) {
    if !ANY.load(Ordering::Acquire) {
        return;
    }
    let mut all = LINES.write();
    all.iter().filter(|(_, of)| plugin.is_none_or(|p| of.contains_key(p))).for_each(|(item, of)| note(item, of));
    match plugin {
        Some(p) => all.values_mut().for_each(|of| drop(of.remove(p))),
        None => all.clear(),
    }
    all.retain(|_, of| !of.is_empty());
    changed(&all);
}

/// The lines of a stack's item, plugin by plugin.
fn of(s: &ItemStack) -> Vec<String> {
    if !ANY.load(Ordering::Acquire) || s.is_empty() {
        return Vec::new();
    }
    LINES.read().get(key(s)).into_iter().flat_map(|of| of.values().flatten().cloned()).collect()
}

fn hides_all(s: &ItemStack) -> bool {
    matches!(s.component("tooltip_display"), Some(Tag::Compound(c)) if c.flag("hide_tooltip"))
}

/// As Bedrock shows them: not leaning and purple, as it writes what stands there.
pub fn bedrock(s: &ItemStack) -> Vec<String> {
    if hides_all(s) {
        return Vec::new();
    }
    of(s).into_iter().map(|l| format!("§r§7{}", l.replace("§r", "§r§7"))).collect()
}

fn java(lines: Vec<String>) -> impl ExactSizeIterator<Item = Tag> {
    lines.into_iter().map(|l| {
        let mut c = Compound::new();
        c.insert("text", Tag::String(l));
        c.insert("color", Tag::String("gray".into()));
        c.insert("italic", Tag::Byte(0));
        Tag::Compound(c)
    })
}

/// The stack as a Java client is sent it, if its item has lines.
pub fn with_lines(s: &ItemStack) -> Option<ItemStack> {
    let lines = of(s);
    if lines.is_empty() {
        return None;
    }
    let mut lore = match s.component("lore") {
        // (All of a list are of one kind.)
        Some(Tag::List(8, l)) => l.iter().map(object).collect(),
        Some(Tag::List(_, l)) => l.clone(),
        // The lines a plugin's item has of its own are sent only with a stack that has none.
        _ => Vec::new(),
    };
    lore.extend(java(lines));
    let mut shown = s.clone();
    shown.set_component("lore", Tag::List(10, lore));
    Some(shown)
}

fn object(text: &Tag) -> Tag {
    let mut c = Compound::new();
    c.insert("text", text.clone());
    Tag::Compound(c)
}

/// Take them off a stack a Java client sent back: those of now, or those that were there when it was sent the stack.
pub fn without_lines(s: &mut ItemStack) {
    let Some(Tag::List(kind, l)) = s.component("lore") else { return };
    let ends_with = |lines: &[String]| {
        let own = l.len().checked_sub(lines.len()).filter(|_| !lines.is_empty())?;
        java(lines.to_vec()).zip(&l[own..]).all(|(a, b)| crate::looks::java::same_text(&a, b)).then_some(own)
    };
    // (Asked for before `BEFORE` is held: `set` takes the two in this order as well.)
    let now = ends_with(&of(s));
    let before = BEFORE.read().get(key(s)).into_iter().flatten().filter_map(|lines| ends_with(lines)).min();
    // (Of two that fit the longer one: the other may be the end of it.)
    let Some(own) = now.into_iter().chain(before).min() else { return };
    match own {
        0 => s.remove_component("lore"),
        n => {
            let own = Tag::List(*kind, l[..n].to_vec());
            s.set_component("lore", own);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::items::item_id;
    use crate::net::buf::Reader;

    /// What a client reads of a stack, and what it sends back of it in creative mode.
    fn told(s: &ItemStack) -> ItemStack {
        let mut b = Vec::new();
        s.write_java(&mut b);
        ItemStack::read_java(&mut Reader::new(&b)).unwrap()
    }

    fn lines(s: &ItemStack) -> usize {
        s.component("lore").and_then(Tag::as_list).map_or(0, <[Tag]>::len)
    }

    #[test]
    fn lines_are_told_and_never_kept() {
        // (No other test has to do with this item's tooltip.)
        let bait = ItemStack::new(item_id("tropical_fish").unwrap(), 3);
        assert_eq!(told(&bait), bait);
        assert!(set("a", "minecraft:nothing_like_it", vec!["x".into()]).is_err());
        assert!(set("a", "minecraft:tropical_fish", vec!["x\ny".into()]).is_err());
        assert!(set("a", "minecraft:tropical_fish", vec![String::new(); 9]).is_err());
        set("a", "minecraft:tropical_fish", vec!["One".into(), "§6Two".into()]).unwrap();
        set("b", "tropical_fish", vec!["Three".into()]).unwrap();
        let mut named = bait.clone();
        named.set_component("lore", Tag::List(8, vec![Tag::String("Mine".into())]));
        for (own, count) in [(&bait, 0), (&named, 1)] {
            let shown = told(own);
            assert_eq!(lines(&shown), count + 3);
            let mut b = Vec::new();
            shown.write_java_untrusted(&mut b);
            let back = ItemStack::read_java_untrusted(&mut Reader::new(&b)).unwrap();
            assert_eq!((back.count, lines(&back)), (3, count), "only its own are left");
        }
        assert_eq!(bedrock(&bait), ["§r§7One", "§r§7§6Two", "§r§7Three"]);
        gone(Some("a"));
        assert_eq!(bedrock(&bait), ["§r§7Three"]);
        set("b", "tropical_fish", Vec::new()).unwrap();
        assert_eq!(told(&bait), bait);
    }

    /// A stack that was sent with lines that are others by now, or gone, does not keep them.
    #[test]
    fn lines_of_before_are_taken_off_too() {
        let stew = ItemStack::new(item_id("beetroot_soup").unwrap(), 1);
        let mut named = stew.clone();
        named.set_component("lore", Tag::List(8, vec![Tag::String("Mine".into())]));
        let mut sent = Vec::new();
        for price in 0..3 {
            set("shop", "beetroot_soup", vec!["For sale".into(), format!("Costs {price}")]).unwrap();
            sent.extend([(with_lines(&stew).unwrap(), 0), (with_lines(&named).unwrap(), 1)]);
        }
        set("shop", "beetroot_soup", vec!["Costs 2".into()]).unwrap();
        for gone_too in [false, true] {
            for (stack, own) in &sent {
                let mut back = stack.clone();
                without_lines(&mut back);
                assert_eq!(lines(&back), *own);
            }
            if !gone_too {
                gone(Some("shop"));
            }
        }
        // What somebody wrote stays.
        let mut other = named.clone();
        without_lines(&mut other);
        assert_eq!(other, named);
        for n in 0..100 {
            set("shop", "beetroot_soup", vec![n.to_string()]).unwrap();
        }
        set("shop", "beetroot_soup", Vec::new()).unwrap();
        assert_eq!(BEFORE.read()["beetroot_soup"].len(), MOST_BEFORE);
    }
}
