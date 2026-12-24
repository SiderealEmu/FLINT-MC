//! Entity type tags as the data packs have them now (`tags/entity_type`), worked out once for
//! every (re)load.

use super::items;
use parking_lot::RwLock;
use rustc_hash::FxHashMap;
use std::sync::{Arc, OnceLock};

/// The types in a tag, by id without `minecraft:`.
#[derive(Default, Debug)]
pub struct EntityTag {
    names: Vec<String>,
    /// Their numbers (`mob::types`), smallest first.
    types: Vec<u16>,
    /// A bit for each number: `@e[type=#...]` asks this of every entity it looks at.
    bits: Box<[u64]>,
}

impl EntityTag {
    pub fn has(&self, id: &str) -> bool {
        self.names.binary_search_by(|n| n.as_str().cmp(short(id))).is_ok()
    }
    pub fn names(&self) -> &[String] {
        &self.names
    }
    pub fn types(&self) -> &[u16] {
        &self.types
    }
    pub fn holds(&self, ty: u16) -> bool {
        self.bits.get(ty as usize / 64).is_some_and(|b| b >> (ty % 64) & 1 != 0)
    }
}

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn expand(tag: &str, out: &mut Vec<String>, depth: u32) {
    let Some(j) = items::datapack_json(&format!("tags/entity_type/{tag}")) else { return };
    for v in j["values"].as_array().into_iter().flatten() {
        let s = v.as_str().or(v["id"].as_str()).unwrap_or("");
        match s.strip_prefix('#') {
            Some(t) if depth < 8 => expand(short(t), out, depth + 1),
            Some(_) => {}
            None => out.push(short(s).to_string()),
        }
    }
}

/// Which load of the data packs they are of, and the tags asked for since.
type Known = RwLock<(u64, FxHashMap<String, Arc<EntityTag>>)>;

/// A tag by id; an empty one if there is none.
pub fn get(tag: &str) -> Arc<EntityTag> {
    static KNOWN: OnceLock<Known> = OnceLock::new();
    let known = KNOWN.get_or_init(Default::default);
    let (tag, load) = (short(tag), items::overlay_load());
    {
        let k = known.read();
        if k.0 == load
            && let Some(t) = k.1.get(tag)
        {
            return t.clone();
        }
    }
    let mut names = Vec::new();
    expand(tag, &mut names, 0);
    names.sort_unstable();
    names.dedup();
    let mut types: Vec<u16> = names.iter().filter_map(|n| crate::game::mob::types::by_name(n)).collect();
    types.sort_unstable();
    let mut bits = vec![0u64; types.last().map_or(0, |&t| t as usize / 64 + 1)];
    for &t in &types {
        bits[t as usize / 64] |= 1 << (t % 64);
    }
    let t = Arc::new(EntityTag { names, types, bits: bits.into() });
    let mut k = known.write();
    if k.0 != load {
        *k = (load, FxHashMap::default());
    }
    k.1.insert(tag.to_string(), t.clone());
    t
}

#[cfg(test)]
mod tests {
    #[test]
    fn tags_within_tags() {
        let t = super::get("minecraft:undead");
        assert!(t.has("zombie") && t.has("minecraft:stray") && !t.has("pig"), "{t:?}");
        for ty in 0..400 {
            assert_eq!(t.holds(ty), t.types().contains(&ty), "{ty}");
        }
        assert!(super::get("nothing:of_the_kind").names().is_empty() && !super::get("nothing:of_the_kind").holds(3));
        assert!(std::sync::Arc::ptr_eq(&t, &super::get("undead")));
    }
}
