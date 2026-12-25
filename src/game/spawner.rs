//! What spawner blocks save: vanilla `SpawnData` (the entity to make, its light rules and
//! equipment), the `BaseSpawner` settings of a mob spawner, weighted lists of them, and what
//! a Bedrock client is told about a spawner. The ticking is in `sim/spawners.rs`.

use crate::game::mob::own;
use crate::nbt::{Compound, Tag};

/// `SpawnData.CustomSpawnRules`: the light a spawn position may have, inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightRules {
    pub block: (i32, i32),
    pub sky: (i32, i32),
}

impl LightRules {
    pub fn allows(&self, block: i32, sky: i32) -> bool {
        (self.block.0..=self.block.1).contains(&block) && (self.sky.0..=self.sky.1).contains(&sky)
    }
}

/// `SpawnData`: one thing a spawner can make.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SpawnData {
    /// The entity's saved form: its `id` and whatever else it starts with.
    pub entity: Compound,
    pub rules: Option<LightRules>,
    /// `EquipmentTable` as saved (`loot_table`, `slot_drop_chances`).
    pub equipment: Option<Compound>,
}

/// `InclusiveRange.INT`: a number, a pair, or `min_inclusive` and `max_inclusive`.
pub(super) fn light_range(t: Option<&Tag>) -> Option<(i32, i32)> {
    const ALL: (i32, i32) = (0, 15);
    let r = match t {
        None => return Some(ALL),
        Some(Tag::Compound(c)) => match (c.int("min_inclusive"), c.int("max_inclusive")) {
            (Some(a), Some(b)) => (a as i32, b as i32),
            _ => return Some(ALL),
        },
        Some(Tag::IntArray(v)) if v.len() == 2 => (v[0], v[1]),
        Some(Tag::List(_, v)) if v.len() == 2 => match (v[0].as_i64(), v[1].as_i64()) {
            (Some(a), Some(b)) => (a as i32, b as i32),
            _ => return Some(ALL),
        },
        Some(t) => match t.as_i64() {
            Some(a) => (a as i32, a as i32),
            // `lenientOptionalFieldOf`: what cannot be read is the default.
            None => return Some(ALL),
        },
    };
    // A range that reads but is upside down or leaves 0..15 fails the whole codec.
    (r.0 <= r.1 && r.0 >= 0 && r.1 <= 15).then_some(r)
}

fn write_range(c: &mut Compound, key: &str, r: (i32, i32)) {
    if r == (0, 15) {
        return;
    }
    c.insert(key, if r.0 == r.1 { Tag::Int(r.0) } else { Tag::List(3, vec![Tag::Int(r.0), Tag::Int(r.1)]) });
}

impl SpawnData {
    /// A spawn of one entity type with nothing else set.
    pub fn of(entity: &str) -> SpawnData {
        let mut e = Compound::new();
        e.insert("id", Tag::String(namespaced(entity)));
        SpawnData { entity: e, rules: None, equipment: None }
    }

    /// `SpawnData.CODEC`, where anything wrong with it means that there is none.
    pub fn load(c: &Compound) -> Option<SpawnData> {
        Self::read(c).filter(|(_, whole)| *whole).map(|(d, _)| d)
    }

    /// The same where what can be read of it is taken; whether that was all.
    pub fn read(c: &Compound) -> Option<(SpawnData, bool)> {
        let mut entity = c.compound("entity")?.clone();
        // The constructor writes the id back in its full form, or drops one that is no id.
        match entity.str("id").map(namespaced) {
            Some(id) if valid_id(&id) => entity.insert("id", Tag::String(id)),
            _ => {
                entity.remove("id");
            }
        }
        let rules = c.compound("custom_spawn_rules").and_then(|r| {
            Some(LightRules { block: light_range(r.get("block_light_limit"))?, sky: light_range(r.get("sky_light_limit"))? })
        });
        let equipment = c.compound("equipment").filter(|e| e.str("loot_table").is_some()).cloned();
        let whole = rules.is_some() == c.get("custom_spawn_rules").is_some() && equipment.is_some() == c.get("equipment").is_some();
        Some((SpawnData { entity, rules, equipment }, whole))
    }

    pub fn save(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("entity", Tag::Compound(self.entity.clone()));
        if let Some(r) = &self.rules {
            let mut rules = Compound::new();
            write_range(&mut rules, "block_light_limit", r.block);
            write_range(&mut rules, "sky_light_limit", r.sky);
            c.insert("custom_spawn_rules", Tag::Compound(rules));
        }
        if let Some(e) = &self.equipment {
            c.insert("equipment", Tag::Compound(e.clone()));
        }
        c
    }

    /// The entity type's name without its namespace ("zombie"), if one is set.
    pub fn entity_name(&self) -> Option<&str> {
        self.entity.str("id").map(|n| n.strip_prefix("minecraft:").unwrap_or(n))
    }

    /// `hasNoConfiguration`: only the type is given, so the new mob is set up as a fresh
    /// spawn (`finalizeSpawn`).
    pub fn only_id(&self) -> bool {
        // (Which mob of a plugin's own it is counts as part of the type.)
        self.entity.str("id").is_some() && self.entity.0.iter().all(|(k, _)| k == "id" || k == own::KEY)
    }
}

fn namespaced(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// `Identifier.isValidNamespace` / `isValidPath`.
fn valid_id(id: &str) -> bool {
    let Some((ns, path)) = id.split_once(':') else { return false };
    let ok = |c: char, path: bool| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.') || (path && c == '/');
    ns.chars().all(|c| ok(c, false)) && path.chars().all(|c| ok(c, true))
}

/// `WeightedList<SpawnData>`: entries with their weights, in saved order.
pub type Potentials = Vec<(SpawnData, i32)>;

/// `SpawnData.LIST_CODEC`: `[{data: {...}, weight: n}]`. What does not read is left out.
pub fn load_potentials(list: &[Tag]) -> Potentials {
    let one = |t: &Tag| {
        let c = t.as_compound()?;
        let weight = c.whole("weight").filter(|w| *w >= 0)?;
        Some((SpawnData::read(c.compound("data")?)?.0, weight as i32))
    };
    list.iter().filter_map(one).collect()
}

pub fn save_potentials(list: &Potentials) -> Tag {
    let entries = list
        .iter()
        .map(|(d, w)| {
            let mut c = Compound::new();
            c.insert("data", Tag::Compound(d.save()));
            c.insert("weight", Tag::Int(*w));
            Tag::Compound(c)
        })
        .collect::<Vec<_>>();
    Tag::List(if entries.is_empty() { 0 } else { 10 }, entries)
}

/// `WeightedList.getRandom`: `roll` is a random number below the total weight (see
/// `total_weight`); nothing for an empty list or one whose weights are all zero.
pub fn pick<T>(list: &[(T, i32)], roll: i32) -> Option<&T> {
    let mut left = roll;
    for (d, w) in list {
        if left < *w {
            return Some(d);
        }
        left -= *w;
    }
    None
}

pub fn total_weight<T>(list: &[(T, i32)]) -> i32 {
    list.iter().map(|(_, w)| *w).sum()
}

/// A mob spawner's saved state (`BaseSpawner`).
#[derive(Clone, Debug, PartialEq)]
pub struct MobSpawner {
    pub delay: i32,
    pub potentials: Potentials,
    pub next: Option<SpawnData>,
    pub min_delay: i32,
    pub max_delay: i32,
    pub count: i32,
    pub max_nearby: i32,
    pub player_range: i32,
    pub spawn_range: i32,
    /// The block entity's other saved fields, kept as they are.
    pub rest: Compound,
}

const KEYS: [&str; 13] = ["id", "x", "y", "z", "Delay", "MinSpawnDelay", "MaxSpawnDelay", "SpawnCount", "MaxNearbyEntities", "RequiredPlayerRange", "SpawnRange", "SpawnData", "SpawnPotentials"];

impl MobSpawner {
    /// `BaseSpawner.load`, from a block entity (or none: a freshly placed spawner).
    pub fn load(be: Option<&Compound>) -> MobSpawner {
        let empty = Compound::new();
        let c = be.unwrap_or(&empty);
        let int = |k: &str, d: i32| c.int(k).map_or(d, |v| v as i32);
        let next = c.compound("SpawnData").and_then(SpawnData::read).map(|(d, _)| d);
        // One just placed has read nothing yet, so its list is empty.
        let fresh = c.0.iter().all(|(k, _)| matches!(k.as_str(), "id" | "x" | "y" | "z"));
        let potentials = c.get("SpawnPotentials").and_then(crate::game::codec::elements).map(|l| load_potentials(&l)).unwrap_or_else(|| if fresh { Vec::new() } else { vec![(next.clone().unwrap_or_default(), 1)] });
        let mut rest = c.clone();
        for k in KEYS {
            rest.remove(k);
        }
        MobSpawner {
            delay: c.short("Delay").map_or(20, i32::from),
            potentials,
            next,
            min_delay: int("MinSpawnDelay", 200),
            max_delay: int("MaxSpawnDelay", 800),
            count: int("SpawnCount", 4),
            max_nearby: int("MaxNearbyEntities", 6),
            player_range: int("RequiredPlayerRange", 16),
            spawn_range: int("SpawnRange", 4),
            rest,
        }
    }

    /// `BaseSpawner.save` (without the block entity's id and position).
    pub fn save(&self) -> Compound {
        let mut c = self.rest.clone();
        for (k, v) in [
            ("Delay", self.delay),
            ("MinSpawnDelay", self.min_delay),
            ("MaxSpawnDelay", self.max_delay),
            ("SpawnCount", self.count),
            ("MaxNearbyEntities", self.max_nearby),
            ("RequiredPlayerRange", self.player_range),
            ("SpawnRange", self.spawn_range),
        ] {
            c.insert(k, Tag::Short(v as i16));
        }
        if let Some(n) = &self.next {
            c.insert("SpawnData", Tag::Compound(n.save()));
        }
        c.insert("SpawnPotentials", save_potentials(&self.potentials));
        c
    }

    /// `getOrCreateNextSpawnData`: what it makes next, chosen from the list the first time
    /// (`roll` below the list's total weight). True if it had to choose.
    pub fn ensure_next(&mut self, roll: i32) -> bool {
        if self.next.is_some() {
            return false;
        }
        self.next = Some(pick(&self.potentials, roll).cloned().unwrap_or_default());
        true
    }

    /// `setEntityId` / `TypedEntityData.loadInto(SpawnData)` (a spawn egg used on the
    /// spawner): the next spawn becomes `entity`, with `data` merged into it. Vanilla
    /// changes the list entry the spawn came from as well (it is the same object).
    pub fn set_entity(&mut self, entity: &str, data: Option<&Compound>, roll: i32) {
        self.ensure_next(roll);
        let before = self.next.clone().unwrap_or_default();
        let next = self.next.as_mut().unwrap();
        next.entity.remove(own::KEY);
        next.entity.insert("id", Tag::String(namespaced(entity)));
        if let Some(d) = data {
            merge(&mut next.entity, d);
        }
        let after = next.clone();
        if let Some(e) = self.potentials.iter_mut().find(|(d, _)| *d == before) {
            e.0 = after;
        }
    }
}

/// `CompoundTag.merge`: compounds merge key by key, everything else is replaced.
pub fn merge(into: &mut Compound, from: &Compound) {
    for (k, v) in &from.0 {
        if let (Tag::Compound(src), Some(Tag::Compound(dst))) = (v, into.get_mut(k)) {
            merge(dst, src);
        } else {
            into.insert(k.clone(), v.clone());
        }
    }
}

/// The Bedrock `MobSpawner` block actor for a Java spawner block entity: the settings, and
/// the mob shown inside by its Bedrock identifier and size (as Geyser sends it).
pub fn bedrock_mob_spawner(x: i32, y: i32, z: i32, be: Option<&Compound>) -> Compound {
    let mut c = Compound::new();
    c.insert("id", Tag::String("MobSpawner".into()));
    c.insert("x", Tag::Int(x));
    c.insert("y", Tag::Int(y));
    c.insert("z", Tag::Int(z));
    let s = MobSpawner::load(be);
    for (k, v) in [
        ("Delay", s.delay),
        ("MinSpawnDelay", s.min_delay),
        ("MaxSpawnDelay", s.max_delay),
        ("SpawnCount", s.count),
        ("MaxNearbyEntities", s.max_nearby),
        ("RequiredPlayerRange", s.player_range),
        ("SpawnRange", s.spawn_range),
    ] {
        c.insert(k, Tag::Short(v as i16));
    }
    bedrock_display(&mut c, s.next.as_ref());
    c.insert("isMovable", Tag::Byte(1));
    c
}

/// The mob a Bedrock spawner shows: `EntityIdentifier` and its display size.
pub fn bedrock_display(c: &mut Compound, data: Option<&SpawnData>) {
    let Some(ty) = data.and_then(|d| d.entity_name()).and_then(own::type_named) else { return };
    let t = crate::game::mob::types::get(ty);
    if t.bedrock.is_empty() {
        return;
    }
    c.insert("EntityIdentifier", Tag::String(t.bedrock.into()));
    c.insert("DisplayEntityWidth", Tag::Float(t.width));
    c.insert("DisplayEntityHeight", Tag::Float(t.height));
    c.insert("DisplayEntityScale", Tag::Float(1.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compound(pairs: Vec<(&str, Tag)>) -> Compound {
        Compound::of(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    #[test]
    fn spawn_data_reads_and_writes_like_vanilla() {
        let c = compound(vec![
            ("entity", Tag::Compound(compound(vec![("id", Tag::String("zombie".into())), ("Health", Tag::Float(5.0))]))),
            ("custom_spawn_rules", Tag::Compound(compound(vec![("block_light_limit", Tag::IntArray(vec![0, 7])), ("sky_light_limit", Tag::Int(3))]))),
            ("equipment", Tag::Compound(compound(vec![("loot_table", Tag::String("minecraft:equipment/trial_chamber".into()))]))),
        ]);
        let d = SpawnData::load(&c).unwrap();
        assert_eq!(d.entity.str("id"), Some("minecraft:zombie"));
        assert_eq!(d.entity_name(), Some("zombie"));
        assert!(!d.only_id());
        assert_eq!(d.rules, Some(LightRules { block: (0, 7), sky: (3, 3) }));
        assert!(d.rules.unwrap().allows(7, 3) && !d.rules.unwrap().allows(8, 3) && !d.rules.unwrap().allows(0, 4));
        let s = d.save();
        assert_eq!(SpawnData::load(&s).unwrap(), d);
        let r = s.compound("custom_spawn_rules").unwrap();
        assert_eq!(r.get("block_light_limit"), Some(&Tag::List(3, vec![Tag::Int(0), Tag::Int(7)])));
        assert_eq!(r.get("sky_light_limit"), Some(&Tag::Int(3)));
        // The whole range is the default and is not written; the object form reads too.
        let c = compound(vec![
            ("entity", Tag::Compound(Compound::new())),
            (
                "custom_spawn_rules",
                Tag::Compound(compound(vec![("block_light_limit", Tag::Compound(compound(vec![("min_inclusive", Tag::Int(0)), ("max_inclusive", Tag::Int(15))])))])),
            ),
        ]);
        let d = SpawnData::load(&c).unwrap();
        assert_eq!(d.rules, Some(LightRules { block: (0, 15), sky: (0, 15) }));
        assert!(d.save().compound("custom_spawn_rules").unwrap().0.is_empty());
        // Light outside 0..15 fails the codec; a bad id is dropped; no entity is no data.
        let bad = compound(vec![("entity", Tag::Compound(Compound::new())), ("custom_spawn_rules", Tag::Compound(compound(vec![("sky_light_limit", Tag::Int(16))])))]);
        assert!(SpawnData::load(&bad).is_none());
        let odd = compound(vec![("entity", Tag::Compound(compound(vec![("id", Tag::String("Not An Id".into()))])))]);
        assert!(SpawnData::load(&odd).unwrap().entity.0.is_empty());
        assert!(SpawnData::load(&Compound::new()).is_none());
    }

    #[test]
    fn a_spawner_loads_defaults_and_saves_shorts() {
        let s = MobSpawner::load(None);
        assert_eq!((s.delay, s.min_delay, s.max_delay, s.count, s.max_nearby, s.player_range, s.spawn_range), (20, 200, 800, 4, 6, 16, 4));
        assert_eq!(s.next, None);
        assert_eq!(s.potentials, vec![]);
        // Read without a list: one empty entry, as `WeightedList.of(new SpawnData())`.
        let s = MobSpawner::load(Some(&compound(vec![("Delay", Tag::Short(20))])));
        assert_eq!(s.potentials, vec![(SpawnData::default(), 1)]);
        let c = s.save();
        assert_eq!(c.get("Delay"), Some(&Tag::Short(20)));
        assert_eq!(c.get("MaxSpawnDelay"), Some(&Tag::Short(800)));
        assert!(c.get("SpawnData").is_none());
        assert_eq!(c.list("SpawnPotentials").unwrap().len(), 1);
        assert_eq!(MobSpawner::load(Some(&c)), s);

        // A dungeon's spawner: data, an empty list, and fields that are not the spawner's.
        let mut c = compound(vec![
            ("id", Tag::String("minecraft:mob_spawner".into())),
            ("Delay", Tag::Short(-1)),
            ("SpawnData", Tag::Compound(SpawnData::of("skeleton").save())),
            ("SpawnPotentials", Tag::List(0, Vec::new())),
            ("components", Tag::Compound(Compound::new())),
        ]);
        let s = MobSpawner::load(Some(&c));
        assert_eq!(s.delay, -1);
        assert_eq!(s.next.as_ref().unwrap().entity_name(), Some("skeleton"));
        assert!(s.next.as_ref().unwrap().only_id());
        assert!(s.potentials.is_empty());
        assert!(s.rest.get("components").is_some() && s.rest.get("id").is_none());
        let saved = s.save();
        assert!(saved.get("components").is_some());
        assert_eq!(saved.list("SpawnPotentials").unwrap().len(), 0);
        // Without a list the data stands in for it.
        c.remove("SpawnPotentials");
        let s = MobSpawner::load(Some(&c));
        assert_eq!(s.potentials.len(), 1);
        assert_eq!(s.potentials[0].0, s.next.clone().unwrap());
    }

    #[test]
    fn weights_choose_and_eggs_change_the_spawn() {
        let list = vec![("a", 1), ("b", 0), ("c", 3)];
        assert_eq!(total_weight(&list), 4);
        assert_eq!([0, 1, 2, 3].map(|r| *pick(&list, r).unwrap()), ["a", "c", "c", "c"]);
        assert_eq!(pick(&Vec::<(u8, i32)>::new(), 0), None);

        // A spawner read without a list takes the egg's type into its data and into its one
        // list entry; one just placed only into its data.
        let mut s = MobSpawner::load(None);
        s.set_entity("pig", None, 0);
        assert_eq!((s.next.as_ref().unwrap().entity.str("id"), s.potentials.len()), (Some("minecraft:pig"), 0));
        let mut s = MobSpawner::load(Some(&compound(vec![("Delay", Tag::Short(20))])));
        s.set_entity("pig", None, 0);
        assert_eq!(s.next.as_ref().unwrap().entity.str("id"), Some("minecraft:pig"));
        assert_eq!(s.potentials[0].0.entity.str("id"), Some("minecraft:pig"));
        // Another egg keeps what else the spawn had and merges the egg's own data.
        s.next.as_mut().unwrap().entity.insert("Health", Tag::Float(3.0));
        let extra = compound(vec![("CustomName", Tag::String("Bob".into()))]);
        s.set_entity("minecraft:cow", Some(&extra), 0);
        let e = &s.next.as_ref().unwrap().entity;
        assert_eq!((e.str("id"), e.float("Health"), e.str("CustomName")), (Some("minecraft:cow"), Some(3.0), Some("Bob")));

        let mut a = compound(vec![("x", Tag::Int(1)), ("in", Tag::Compound(compound(vec![("a", Tag::Int(1)), ("b", Tag::Int(2))])))]);
        merge(&mut a, &compound(vec![("x", Tag::Int(5)), ("in", Tag::Compound(compound(vec![("b", Tag::Int(9))])))]));
        assert_eq!(a.int("x"), Some(5));
        assert_eq!((a.compound("in").unwrap().int("a"), a.compound("in").unwrap().int("b")), (Some(1), Some(9)));
    }

    #[test]
    fn bedrock_sees_the_mob_inside() {
        let mut be = MobSpawner::load(None);
        be.set_entity("zombie", None, 0);
        let c = bedrock_mob_spawner(1, 2, 3, Some(&be.save()));
        assert_eq!(c.str("id"), Some("MobSpawner"));
        assert_eq!(c.str("EntityIdentifier"), Some("minecraft:zombie"));
        assert_eq!(c.get("Delay"), Some(&Tag::Short(20)));
        assert!(c.float("DisplayEntityHeight").unwrap() > 1.9);
        // An empty spawner names no entity.
        assert!(bedrock_mob_spawner(1, 2, 3, None).get("EntityIdentifier").is_none());
    }
}
