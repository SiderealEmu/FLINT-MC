//! What a game is told once, when it joins, and holds on to until it leaves: which number
//! means which biome, enchantment, item or block. Plugins and data packs add to these lists,
//! and a server that starts anew has the lists of the files it finds then. Players who stay
//! connected through a live update still have the old ones, so the new version can carry
//! them on as they are only if everything it would talk of means the same to them. Where it does
//! not, a Java game is told all the lists again, and a Bedrock game, which reads them only as it
//! joins, comes back by itself.
//!
//! Only what the numbers stand for counts. What an entry looks like or does may have changed:
//! the server goes by the new one, and the players see it as it was until they join again.

use crate::data::{self, blocks, start_files};
use crate::java::older;
use crate::plugin::content;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Lists by what they are of.
type Lists = BTreeMap<String, Vec<String>>;

#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Told {
    /// The registries as Java players get them: an entry's place in its list is its number.
    java: Lists,
    /// What the companion mod got besides (the hash of it).
    java_mod: u64,
    /// Whether this version tells the mod again what is another one now (java/conn/mod_told.rs).
    /// Others leave out this field.
    java_mod_again: bool,
    /// Whether this version can tell a Java game that stays connected all of its lists again
    /// (java/conn/lists_again.rs), and have a Bedrock game come back by itself. (Likewise.)
    java_again: bool,
    bedrock_again: bool,
    /// What Bedrock players get besides Mojang's own, each as `name#number`, in any order.
    bedrock: Lists,
}

/// Whose game was told of the lists: all that decides whether it can go on with others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Who {
    /// `has_mod`: with the companion mod.
    Java { protocol: i32, has_mod: bool },
    /// `returns`: it can be sent out and finds the way back by itself (bedrock/conn/come_back.rs).
    Bedrock { returns: bool },
}

/// How a player goes on with a new version.
#[derive(Clone, Debug, PartialEq)]
pub enum Fate {
    /// As if nothing had happened.
    On,
    /// Still connected or back by themselves, but their game is told everything anew.
    Again,
    /// Not at all as long as they are here, and why.
    Stuck(String),
}

/// Why nobody can be carried on for now.
#[derive(Clone, Debug)]
pub struct InTheWay {
    pub why: String,
    /// Those who have to leave first.
    pub who: Vec<Who>,
}

/// The entries of a Java list that a game of this protocol is sent at all: older ones know only
/// Mojang's, by the order they come in here.
fn sent<'a>(protocol: i32, of: &str, list: &'a [String]) -> Vec<&'a String> {
    match older::of(protocol) {
        None => list.iter().collect(),
        Some(_) if of == "dimension" => list.iter().collect(),
        Some(t) => {
            let known = t.filled.get(of).filter(|f| !f.numbered);
            list.iter().filter(|e| e.starts_with(HEIGHTS) || known.is_some_and(|f| f.entries.contains(&e.as_str()))).collect()
        }
    }
}

/// What the heights of the dimensions stand behind in their list.
const HEIGHTS: &str = "heights#";

impl Told {
    /// What this process tells.
    pub fn here() -> Told {
        let hash = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        let mut java = Lists::new();
        for (reg, names, packet) in data::java_registries() {
            let mut names: Vec<String> = names.into_iter().map(String::from).collect();
            if reg == "dimension_type" {
                // How high a dimension is decides how its chunks are read.
                names.push(format!("{HEIGHTS}{:x}", hash(packet)));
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
        let hashes = data::bedrock_blocks();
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
            add("block look", c.block_looks.iter().flat_map(|l| &l.blocks).map(|(id, says)| format!("{id}#{:x}", hash(says))).collect());
            let shapes = crate::plugin::mobs::shapes_of(c.mobs()).map(|s| (&s.actor, s.rid));
            let actors = c.models.iter().filter(|m| m.leads()).map(|m| (&m.id, m.rid)).chain(shapes).chain(c.paintings().iter().map(|p| (&p.actor, p.rid)));
            add("entity", actors.map(|(id, rid)| format!("{id}#{rid}")).collect());
        }
        Told { java, java_mod: crate::java::told_mods().iter().fold(1, |h, p| h.rotate_left(1) ^ hash(p)), java_mod_again: true, java_again: true, bedrock_again: true, bedrock }
    }

    /// The first entry that a Java game of this protocol would take for another one, or not know.
    fn java_differs(&self, new: &Told, protocol: i32) -> Option<String> {
        new.java.iter().find_map(|(of, list)| {
            let old = sent(protocol, of, self.java.get(of).map_or(&[][..], |l| l.as_slice()));
            let list = sent(protocol, of, list);
            let i = (0..list.len()).find(|&i| old.get(i) != Some(&list[i]))?;
            // An entry that is new moves the ones behind it, and so does one that is gone.
            Some(match old.get(i) {
                Some(o) if old.contains(&list[i]) => named(of, o),
                _ => named(of, list[i]),
            })
        })
    }

    /// The same for Bedrock games.
    fn bedrock_differs(&self, new: &Told) -> Option<String> {
        new.bedrock.iter().find_map(|(of, list)| {
            let old: HashSet<&String> = self.bedrock.get(of).into_iter().flatten().collect();
            list.iter().find(|e| !old.contains(e)).map(|e| named(of, e))
        })
    }

    /// How somebody who was told this goes on with a server that would tell `new`.
    pub fn fate(&self, new: &Told, who: Who) -> Fate {
        // (The new version itself may be what changed it, so that is not said of plugins alone.)
        let stuck = |edition: &str, what: String| {
            Fate::Stuck(format!("{what} is new, gone or another one (by a changed plugin or data pack, or in the new version itself), and there are {edition} players online who cannot learn of that without joining again"))
        };
        match who {
            Who::Java { protocol, has_mod } => match self.java_differs(new, protocol) {
                // (1.20.1 is told of these things in the packet that begins the game, and never again.)
                Some(_) if new.java_again && protocol >= older::V1_20_2 => Fate::Again,
                Some(what) => stuck("Java", what),
                None if has_mod && self.java_mod != new.java_mod && !new.java_mod_again => {
                    Fate::Stuck("it is too old to tell the companion mod, which some of the Java players who are online have, how the plugins' blocks and movements differ from those here".into())
                }
                None => Fate::On,
            },
            Who::Bedrock { returns } => match self.bedrock_differs(new) {
                Some(_) if new.bedrock_again && returns => Fate::Again,
                Some(what) => stuck("Bedrock", what),
                None => Fate::On,
            },
        }
    }

    /// Who of those that are here has to be told everything anew by a server that would tell
    /// `new`; or why it cannot take over while they are here.
    pub fn again(&self, new: &Told, here: impl IntoIterator<Item = Who>) -> Result<HashSet<Who>, InTheWay> {
        let here: BTreeSet<Who> = here.into_iter().collect();
        let mut again = HashSet::new();
        let mut in_the_way: Option<InTheWay> = None;
        for who in here {
            match self.fate(new, who) {
                Fate::On => {}
                Fate::Again => _ = again.insert(who),
                Fate::Stuck(why) => in_the_way.get_or_insert(InTheWay { why, who: Vec::new() }).who.push(who),
            }
        }
        in_the_way.map_or(Ok(again), Err)
    }
}

fn named(of: &str, entry: &str) -> String {
    format!("the {} {}", of.rsplit('/').next().unwrap_or(of).replace('_', " "), entry.split('#').next().unwrap_or(entry))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Who = Who::Java { protocol: crate::java::PROTOCOL, has_mod: false };
    const MOD: Who = Who::Java { protocol: crate::java::PROTOCOL, has_mod: true };
    const BEDROCK: Who = Who::Bedrock { returns: false };
    const RETURNS: Who = Who::Bedrock { returns: true };

    fn lists(l: &[(&str, &[&str])]) -> Lists {
        l.iter().map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect())).collect()
    }

    fn told(ench: &[&str], items: &[&str]) -> Told {
        Told { java: lists(&[("enchantment", ench), ("worldgen/biome", &["plains"])]), java_mod: 1, bedrock: lists(&[("item", items)]), ..Default::default() }
    }

    fn why(old: &Told, new: &Told, who: Who) -> Option<String> {
        match old.fate(new, who) {
            Fate::Stuck(why) => Some(why),
            _ => None,
        }
    }

    #[test]
    fn only_what_players_do_not_know_stands_in_the_way() {
        let old = told(&["a", "b", "c"], &["g:x#900", "g:y#901"]);
        let all = [NOW, MOD, BEDROCK, RETURNS];
        let on = |new: &Told| all.iter().all(|&w| old.fate(new, w) == Fate::On);
        assert!(on(&old));
        // Fewer at the end, or fewer items with the numbers they had: nobody hears of the rest.
        assert!(on(&told(&["a", "b"], &["g:y#901"])));
        // Another order, one that is new, one that is gone.
        let new = told(&["a", "aa", "b", "c"], &["g:x#900", "g:y#902"]);
        assert!(why(&old, &new, NOW).unwrap().contains("the enchantment aa is new"));
        assert!(why(&old, &new, BEDROCK).unwrap().contains("the item g:y is new"));
        assert!(why(&old, &told(&["b", "c"], &[]), NOW).unwrap().contains("the enchantment a is new, gone"));
        assert!(why(&old, &Told { java_mod: 2, ..old.clone() }, MOD).unwrap().contains("companion mod"));
        assert_eq!(why(&old, &Told { java_mod: 2, ..old.clone() }, NOW), None);
        // A version that tells the mod again can say what it likes.
        assert_eq!(why(&old, &Told { java_mod: 2, java_mod_again: true, ..old.clone() }, MOD), None);
        // Nobody is there to notice; and only who does not know has to leave.
        assert!(old.again(&new, []).unwrap().is_empty());
        assert_eq!(old.again(&told(&["a"], &["g:z#1"]), all).unwrap_err().who, [BEDROCK, RETURNS]);
        assert_eq!(old.again(&new, [BEDROCK, MOD, NOW, NOW]).unwrap_err().who, [NOW, MOD, BEDROCK]);
    }

    #[test]
    fn a_version_that_can_tells_everything_anew() {
        let old = told(&["a", "b"], &["g:x#900"]);
        let new = Told { java_again: true, java_mod_again: true, bedrock_again: true, java_mod: 2, ..told(&["b", "a"], &["g:x#901"]) };
        assert_eq!(old.again(&new, [NOW, MOD, RETURNS]).unwrap(), HashSet::from([NOW, MOD, RETURNS]));
        // Whoever would not find back is not sent out.
        assert_eq!(old.again(&new, [NOW, RETURNS, BEDROCK]).unwrap_err().who, [BEDROCK]);
        // Only those whose lists are others now.
        assert_eq!(old.again(&Told { java: old.java.clone(), ..new.clone() }, [NOW, MOD, RETURNS]).unwrap(), HashSet::from([RETURNS]));
    }

    #[test]
    fn older_games_know_only_mojangs_entries() {
        let here = |ench: &[&str]| Told { java_again: true, ..told(ench, &[]) };
        let old = here(&["sharpness", "smite"]);
        let more = here(&["gems:glow", "sharpness", "gems:shine", "smite"]);
        let other = here(&["smite", "sharpness"]);
        for protocol in older::protocols() {
            let who = Who::Java { protocol, has_mod: false };
            assert_eq!(old.fate(&more, who), Fate::On, "{protocol}");
            // (Before 1.20.5 the game numbered them itself.)
            match old.fate(&other, who) {
                Fate::On => assert!(protocol < older::V1_21, "{protocol}"),
                fate => assert_eq!(fate, Fate::Again, "{protocol}"),
            }
        }
        assert_eq!(old.fate(&more, NOW), Fate::Again);
        // Dimensions count for all of them, and 1.20.1 cannot be told again.
        let dims = |d: &[&str]| Told { java: lists(&[("dimension", d)]), java_again: true, ..Default::default() };
        let of = |protocol| dims(&["a#0 overworld"]).fate(&dims(&["b#0 overworld"]), Who::Java { protocol, has_mod: false });
        assert!(matches!(of(763), Fate::Stuck(_)));
        assert_eq!(of(764), Fate::Again);
    }

    #[test]
    fn vanilla_is_all_that_a_server_without_plugins_tells() {
        let here = Told::here();
        assert!(here.java.len() > 25 && here.java["enchantment"].iter().any(|e| e == "sharpness"));
        let again: Told = serde_json::from_str(&serde_json::to_string(&here).unwrap()).unwrap();
        assert!([NOW, MOD, BEDROCK, RETURNS].iter().all(|&w| here.fate(&again, w) == Fate::On));
        assert!(again.java_mod_again && again.java_again && again.bedrock_again);
    }
}
