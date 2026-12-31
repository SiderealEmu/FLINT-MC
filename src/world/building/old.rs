//! What blocks and items of older versions are called today, for buildings that other programs
//! saved: Java from before 1.18, where `datafix` begins, and Bedrock from 1.17 on. From
//! `src/assets/old_blocks.z` (tools/gen_old_blocks.py), which vanilla's own upgrade made.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::ops::Bound;
use std::sync::OnceLock;

/// The first version whose blocks have names and no numbers beside them: 1.13.
pub const NAMES: i32 = 1451;

/// By the old name: what it is now, up to a version.
type Changes = Vec<(i32, &'static str)>;

struct Tables {
    /// By id * 16 + data.
    numbers: Vec<&'static str>,
    items_by_number: HashMap<i64, &'static str>,
    /// `wool.14`.
    items_by_data: HashMap<&'static str, &'static str>,
    items: HashMap<&'static str, Changes>,
    blocks: BTreeMap<&'static str, Changes>,
    bedrock: BTreeMap<&'static str, &'static str>,
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let mut s = String::new();
        flate2::read::ZlibDecoder::new(&include_bytes!("../../assets/old_blocks.z")[..]).read_to_string(&mut s).expect("old_blocks.z");
        let mut lines = s.leak().lines();
        lines.next();
        let mut numbers: Vec<&str> = Vec::with_capacity(4096);
        for (i, l) in lines.by_ref().take(4096).enumerate() {
            numbers.push(if l.is_empty() { numbers[i / 16 * 16] } else { l });
        }
        let mut t = Tables {
            numbers,
            items_by_number: HashMap::new(),
            items_by_data: HashMap::new(),
            items: HashMap::new(),
            blocks: BTreeMap::new(),
            bedrock: BTreeMap::new(),
        };
        for l in lines {
            let (kind, l) = l.split_once(' ').expect("a kind");
            let mut f = l.split('|');
            let mut next = || f.next().expect("a field");
            match kind {
                "K" => drop(t.items_by_number.insert(next().parse().expect("a number"), next())),
                "D" => drop(t.items_by_data.insert(next(), next())),
                "R" => drop(t.bedrock.insert(next(), next())),
                _ => {
                    let (version, old, new) = (next().parse().expect("a version"), next(), next());
                    if kind == "I" { t.items.entry(old).or_default() } else { t.blocks.entry(old).or_default() }.push((version, new));
                }
            }
        }
        t
    })
}

/// `minecraft:stone[b=1,a=2]`: its name without `minecraft:`, and its properties by their names.
pub fn split(state: &str) -> (&str, Vec<(&str, &str)>) {
    let state = state.trim();
    let state = state.strip_prefix("minecraft:").unwrap_or(state);
    let Some((name, props)) = state.strip_suffix(']').and_then(|s| s.split_once('[')) else { return (state, Vec::new()) };
    let mut props: Vec<(&str, &str)> = props.split(',').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect();
    props.sort_unstable();
    (name.trim(), props)
}

/// The name an item had by its number, as before 1.8; a block's is that of today.
pub fn numbered_item(id: i64) -> Option<&'static str> {
    tables().items_by_number.get(&id).copied()
}

/// The other way.
fn join(name: &str, props: &[(&str, &str)]) -> String {
    if props.is_empty() {
        return name.to_string();
    }
    let props: Vec<String> = props.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("{name}[{}]", props.join(","))
}

/// The entry of a state, or the first of its block that has all of these properties: programs leave
/// out what is as always, and versions add properties.
fn entry<V: Copy>(all: &BTreeMap<&'static str, V>, name: &str, props: &[(&str, &str)], fits: impl Fn(V) -> bool) -> Option<V> {
    let key = join(name, props);
    if let Some(&v) = all.get(key.as_str()).filter(|v| fits(**v)) {
        return Some(v);
    }
    let of_block = all.range::<str, _>((Bound::Included(name), Bound::Unbounded)).take_while(|(k, _)| k.starts_with(name));
    let mut same = of_block.filter(|(k, _)| matches!(k.as_bytes().get(name.len()), None | Some(b'[')));
    same.find(|(k, v)| fits(**v) && props.iter().all(|p| split(k).1.contains(p))).map(|(_, v)| *v)
}

/// What a block state that version `from` wrote is called today, if that is something else.
pub fn block(name: &str, props: &[(&str, &str)], from: i32) -> Option<&'static str> {
    static FLAT: OnceLock<BTreeMap<&'static str, &'static Changes>> = OnceLock::new();
    let all = FLAT.get_or_init(|| tables().blocks.iter().map(|(k, v)| (*k, v)).collect());
    let of = |c: &Changes| c.iter().find(|(upto, _)| from <= *upto).map(|c| c.1);
    entry(all, name, props, |c| of(c).is_some()).and_then(of)
}

/// The block that had this number and data before 1.13.
pub fn numbered(id: u16, data: u8) -> Option<&'static str> {
    tables().numbers.get(id as usize * 16 + (data & 15) as usize).copied()
}

/// What an item of version `from` is called today, without `minecraft:`.
pub fn item(name: &str, from: i32) -> Option<&'static str> {
    tables().items.get(name)?.iter().find(|(upto, _)| from <= *upto).map(|c| c.1)
}

/// The same for one from before 1.13, by its name and its damage. None: it is called what it was, and
/// the damage is wear.
pub fn item_with_data(name: &str, data: i64) -> Option<&'static str> {
    tables().items_by_data.get(format!("{name}.{data}").as_str()).copied()
}

/// The block of today's Java that a state of an older Bedrock version was.
pub fn bedrock(name: &str, props: &[(&str, &str)]) -> Option<&'static str> {
    entry(&tables().bedrock, name, props, |_| true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_names_are_todays() {
        let now = |s: &str, from| {
            let (name, props) = split(s);
            block(name, &props, from)
        };
        assert_eq!(now("minecraft:sign[waterlogged=false,rotation=3]", 1631), Some("oak_sign[rotation=3,waterlogged=false]"));
        // A slab of 1.13 is the smooth one of 1.14, where the same name is another slab.
        assert_eq!(now("stone_slab[type=bottom,waterlogged=false]", 1631), Some("smooth_stone_slab[type=bottom,waterlogged=false]"));
        assert_eq!(now("stone_slab[type=bottom,waterlogged=false]", 1952), None);
        assert_eq!(
            now("cobblestone_wall[east=true,north=false,south=false,up=true,waterlogged=false,west=true]", 2230),
            Some("cobblestone_wall[east=low,north=none,south=none,up=true,waterlogged=false,west=low]")
        );
        // (With only some of its properties.)
        assert_eq!(now("cobblestone_wall[east=true]", 2230), Some("cobblestone_wall[east=low,north=none,south=none,up=false,waterlogged=false,west=none]"));
        assert_eq!(now("cobblestone_wall[east=low]", 2586), None);
        assert_eq!(now("grass", 2730), Some("short_grass"));
        assert_eq!(now("oak_log[axis=x]", 1631), None);
        // Before 1.13.
        assert_eq!(now("wool[color=red]", 1343), Some("red_wool"));
        assert_eq!(
            (numbered(35, 14), numbered(5, 1), numbered(53, 6)),
            (Some("red_wool"), Some("spruce_planks"), Some("oak_stairs[facing=south,half=top,shape=straight]"))
        );
        assert_eq!(
            (item_with_data("wool", 14), item_with_data("apple", 0), item("sign", 1631), item("sign", 1343)),
            (Some("red_wool"), None, Some("oak_sign"), Some("oak_sign"))
        );
        let was = |s: &str| {
            let (name, props) = split(s);
            bedrock(name, &props)
        };
        assert_eq!(was("minecraft:wool[color=red]"), Some("red_wool"));
        assert_eq!(was("planks[wood_type=birch]"), Some("birch_planks"));
        assert_eq!(was("no_such_block"), None);
    }
}
