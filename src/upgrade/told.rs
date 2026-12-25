//! What a game is told once, when it joins, and holds on to until it leaves: which number
//! means which biome, enchantment, item or block. Plugins and data packs add to these lists,
//! and a server that starts anew has the lists of the files it finds then. Players who stay
//! connected through a live update still have the old ones, so the new version can carry
//! them on only if everything it would talk of means the same to them.
//!
//! Only what the numbers stand for counts. What an entry looks like or does may have changed:
//! the server goes by the new one, and the players see it as it was until they join again.

use crate::data::{self, blocks, start_files};
use crate::plugin::content;
use std::collections::BTreeMap;

/// Lists by what they are of.
type Lists = BTreeMap<String, Vec<String>>;

#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Told {
    /// The registries as Java players get them: an entry's place in its list is its number.
    java: Lists,
    /// What the companion mod got besides (the hash of it).
    java_mod: u64,
    /// What Bedrock players get besides Mojang's own, each as `name#number`, in any order.
    bedrock: Lists,
}

/// Who would have to be carried on.
#[derive(Default, Clone, Copy, Debug)]
pub struct Online {
    pub java: bool,
    /// A Java player with the companion mod.
    pub java_mod: bool,
    pub bedrock: bool,
}

impl Told {
    /// What this process tells.
    pub fn here() -> Told {
        let hash = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        let mut java = Lists::new();
        for (reg, names, packet) in data::java_registries() {
            let mut names: Vec<String> = names.into_iter().map(String::from).collect();
            if reg == "dimension_type" {
                // How high a dimension is decides how its chunks are read.
                names.push(format!("heights#{:x}", hash(packet)));
            }
            java.insert(reg.to_string(), names);
        }

        let mut bedrock = Lists::new();
        let mut add = |of: &str, list: Vec<String>| {
            if !list.is_empty() {
                bedrock.insert(of.to_string(), list);
            }
        };
        let r = blocks::registry();
        let looks = data::biome_looks::files().iter().enumerate().map(|(i, l)| format!("{}#{}", l.id, data::biome_looks::bedrock_id(i)));
        add("biome", r.biomes.iter().filter(|b| b.1 >= blocks::FIRST_BEDROCK_PACK_BIOME).map(|(n, id)| format!("{n}#{id}")).chain(looks).collect());
        let hashes = data::java_to_bedrock();
        add("block", (r.vanilla_states..r.state_count()).map(|s| format!("{}#{:x}", r.block_of(s as u16).name, hashes[s])).collect());
        // Which type each is of; Bedrock's numbers for them go by their order. (Vanilla's three
        // stand in the world's settings, where packs can patch them.)
        let patched = ["overworld", "the_nether", "the_end"].into_iter().flat_map(|d| start_files::patches(&format!("dimension/{d}")).into_iter().map(move |v| (d, v)));
        let dimensions = patched.filter(|(_, v)| v.get("type").is_some()).chain(start_files::entries("dimension"));
        let dimensions: Vec<String> = dimensions.enumerate().map(|(i, (id, v))| format!("{id}#{i} {}", v["type"].as_str().unwrap_or_default())).collect();
        let heights = java.get("dimension_type").and_then(|t| t.last()).cloned();
        java.insert("dimension".into(), dimensions.clone());
        add("dimension", dimensions);
        // (Said once, and only where it is not Mojang's.)
        add("dimension_type", heights.filter(|_| start_files::ids("dimension_type").next().is_some()).into_iter().collect());
        if let Some(c) = content::get() {
            add("item", c.items.iter().map(|it| format!("{}#{}", it.id, it.bedrock_id)).collect());
            let shapes = crate::plugin::mobs::shapes_of(c.mobs()).map(|s| (&s.actor, s.rid));
            let actors = c.models.iter().filter(|m| m.leads()).map(|m| (&m.id, m.rid)).chain(shapes).chain(c.paintings().iter().map(|p| (&p.actor, p.rid)));
            add("entity", actors.map(|(id, rid)| format!("{id}#{rid}")).collect());
        }
        Told { java, java_mod: crate::java::told_mods().iter().fold(1, |h, p| h.rotate_left(1) ^ hash(p)), bedrock }
    }

    /// Why players who were told this cannot go on with a server that would tell `new`.
    pub fn stands_in_the_way(&self, new: &Told, online: Online) -> Option<String> {
        let what = |of: &str, entry: &str| format!("the {} {}", of.rsplit('/').next().unwrap_or(of).replace('_', " "), entry.split('#').next().unwrap_or(entry));
        let java = || {
            new.java.iter().find_map(|(of, list)| {
                let old = self.java.get(of).map_or(&[][..], |l| l.as_slice());
                let i = (0..list.len()).find(|&i| old.get(i) != Some(&list[i]))?;
                // An entry that is new moves the ones behind it, and so does one that is gone.
                Some(match old.get(i) {
                    Some(o) if old.contains(&list[i]) => what(of, o),
                    _ => what(of, &list[i]),
                })
            })
        };
        let bedrock = || {
            new.bedrock.iter().find_map(|(of, list)| {
                let old: std::collections::HashSet<&String> = self.bedrock.get(of).into_iter().flatten().collect();
                list.iter().find(|e| !old.contains(e)).map(|e| what(of, e))
            })
        };
        let (who, what) = None
            .or_else(|| online.java.then(java)?.map(|w| ("Java", w)))
            .or_else(|| (online.java_mod && self.java_mod != new.java_mod).then(|| ("Java", "what plugins tell the companion mod".to_string())))
            .or_else(|| online.bedrock.then(bedrock)?.map(|w| ("Bedrock", w)))?;
        Some(format!(
            "plugins or data packs changed since the server started ({what} is new, gone or another one), and the {who} players who are online cannot learn of that without joining again; ask for the update again when they have left, or restart the server"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists(l: &[(&str, &[&str])]) -> Lists {
        l.iter().map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect())).collect()
    }

    #[test]
    fn only_what_players_do_not_know_stands_in_the_way() {
        let all = Online { java: true, java_mod: true, bedrock: true };
        let told = |ench: &[&str], items: &[&str]| Told { java: lists(&[("enchantment", ench), ("worldgen/biome", &["plains"])]), java_mod: 1, bedrock: lists(&[("item", items)]) };
        let old = told(&["a", "b", "c"], &["g:x#900", "g:y#901"]);
        let why = |new: &Told, online| old.stands_in_the_way(new, online);
        assert_eq!(why(&old, all), None);
        // Fewer at the end, or fewer items with the numbers they had: nobody hears of the rest.
        assert_eq!(why(&told(&["a", "b"], &["g:y#901"]), all), None);
        // Another order, one that is new, one that is gone.
        let java = Online { java: true, ..Default::default() };
        let bedrock = Online { bedrock: true, ..Default::default() };
        let new = told(&["a", "aa", "b", "c"], &["g:x#900", "g:y#902"]);
        assert!(why(&new, java).unwrap().contains("(the enchantment aa is new"));
        assert!(why(&new, bedrock).unwrap().contains("(the item g:y is new"));
        assert!(why(&told(&["b", "c"], &[]), java).unwrap().contains("(the enchantment a is new, gone"));
        // Nobody is there to notice.
        assert_eq!(why(&new, Online::default()), None);
        assert!(why(&Told { java_mod: 2, ..old.clone() }, all).unwrap().contains("companion mod"));
        assert_eq!(why(&Told { java_mod: 2, ..old.clone() }, java), None);
    }

    #[test]
    fn vanilla_is_all_that_a_server_without_plugins_tells() {
        let here = Told::here();
        assert!(here.java.len() > 25 && here.java["enchantment"].iter().any(|e| e == "sharpness"));
        let again: Told = serde_json::from_str(&serde_json::to_string(&here).unwrap()).unwrap();
        assert_eq!(here.stands_in_the_way(&again, Online { java: true, java_mod: true, bedrock: true }), None);
    }
}
