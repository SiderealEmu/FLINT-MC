//! What the weapons and armour that mobs come with are enchanted with (`EnchantmentProvider`):
//! the data pack folder `enchantment_provider`, a registry, so it is read once.

use super::enchant;
use super::item::ItemStack;
use super::mob::Rng;
use crate::data::items;
use crate::world::worldgen::providers::IntP;
use crate::world::worldgen::rand::Random;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::OnceLock;

enum Provider {
    /// `SingleEnchantment`.
    Single(String, IntP),
    /// `EnchantmentsByCost`.
    ByCost(Those, IntP),
    /// `EnchantmentsByCostWithDifficulty`: the least cost, and how much more it may be where the
    /// game is hardest.
    ByDifficulty(Those, i32, i32),
}

/// The enchantments to choose from: a tag, which a `/reload` may change, or some by name.
enum Those {
    Tag(String),
    Named(Vec<String>),
}

impl Those {
    fn read(v: &Value) -> Those {
        let name = |s: &str| s.strip_prefix("minecraft:").unwrap_or(s).to_string();
        match v {
            Value::Array(all) => Those::Named(all.iter().filter_map(Value::as_str).map(name).collect()),
            v => match v.as_str().unwrap_or("") {
                s if s.starts_with('#') => Those::Tag(name(&s[1..])),
                s => Those::Named(vec![name(s)]),
            },
        }
    }

    fn choose(&self, rng: &mut Rng, item: &ItemStack, cost: i32) -> Vec<(u16, i32)> {
        let mut rng = enchant::JavaRandom::new(rng.double().to_bits() as i64);
        match self {
            Those::Tag(t) => enchant::select(&mut rng, item, cost, enchant::tag(t)),
            Those::Named(all) => {
                let ids: Vec<u16> = all.iter().filter_map(|n| enchant::by_key(n)).map(|e| e.id).collect();
                enchant::select(&mut rng, item, cost, &ids)
            }
        }
    }
}

fn read(v: &Value) -> Option<Provider> {
    let int = |k: &str| v.get(k)?.as_i64().map(|n| n as i32);
    let ty = v.get("type")?.as_str()?;
    Some(match ty.strip_prefix("minecraft:").unwrap_or(ty) {
        "single" => Provider::Single(v.get("enchantment")?.as_str()?.to_string(), IntP::parse(v.get("level")?).ok()?),
        "by_cost" => Provider::ByCost(Those::read(v.get("enchantments")?), IntP::parse(v.get("cost")?).ok()?),
        "by_cost_with_difficulty" => Provider::ByDifficulty(Those::read(v.get("enchantments")?), int("min_cost")?, int("max_cost_span")?),
        _ => return None,
    })
}

/// `EnchantmentHelper.enchantItemFromProvider`: adds the enchantments of a provider
/// ("mob_spawn_equipment") to an item. `special` is the local difficulty's special multiplier.
pub fn enchant(item: &mut ItemStack, provider: &str, special: f32, rng: &mut Rng) {
    static ALL: OnceLock<HashMap<&'static str, Provider>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let folder = "enchantment_provider/";
        items::datapack_list(folder).filter_map(|path| Some((&path[folder.len()..], read(&items::datapack_json(path)?)?))).collect()
    });
    let Some(provider) = all.get(provider) else { return };
    // (Numbers are thrown with dice of the mob's.)
    let number = |p: &IntP, rng: &mut Rng| match p {
        IntP::Const(n) => *n,
        p => p.sample(&mut Random::legacy(rng.double().to_bits() as i64)),
    };
    let chosen = match provider {
        Provider::Single(name, level) => {
            let level = number(level, rng);
            enchant::by_key(name).map(|e| (e.id, level.clamp(1, e.max_level as i32))).into_iter().collect()
        }
        Provider::ByCost(those, cost) => {
            let cost = number(cost, rng);
            those.choose(rng, item, cost)
        }
        Provider::ByDifficulty(those, min, span) => {
            let cost = rng.range(*min, min + (special * *span as f32) as i32);
            those.choose(rng, item, cost)
        }
    };
    let comp = enchant::component_of(item);
    let mut list = enchant::read(item, comp);
    for (id, level) in chosen {
        enchant::upgrade(&mut list, id, level);
    }
    enchant::write(item, comp, &list);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enchanted(item: &str, provider: &str, special: f32, rng: &mut Rng) -> Vec<(&'static str, i32)> {
        let mut s = ItemStack::new(items::item_id(item).unwrap(), 1);
        enchant(&mut s, provider, special, rng);
        enchant::read(&s, enchant::component_of(&s)).into_iter().map(|(id, l)| (enchant::all()[id as usize].key, l)).collect()
    }

    #[test]
    fn vanillas_providers() {
        let mut rng = Rng::seeded(1);
        for (item, provider, what) in [
            ("crossbow", "pillager_spawn_crossbow", ("piercing", 1)),
            ("crossbow", "raid/pillager_post_wave_3", ("quick_charge", 1)),
            ("crossbow", "raid/pillager_post_wave_5", ("quick_charge", 2)),
            ("iron_axe", "raid/vindicator", ("sharpness", 1)),
            ("iron_axe", "raid/vindicator_post_wave_5", ("sharpness", 2)),
            ("diamond_axe", "enderman_loot_drop", ("silk_touch", 1)),
        ] {
            assert_eq!(enchanted(item, provider, 0.0, &mut rng), [what], "{provider}");
        }
        assert_eq!(enchanted("iron_axe", "nobody_has_this", 1.0, &mut rng), []);
        let mut most = |special: f32| (0..300).map(|_| enchanted("diamond_sword", "mob_spawn_equipment", special, &mut rng).len()).max().unwrap();
        assert!(most(0.0) >= 1 && most(1.0) >= 2);
    }

    #[test]
    fn providers_of_packs() {
        let provider = |v: serde_json::Value| read(&v).unwrap();
        let mut rng = Rng::seeded(2);
        let sword = ItemStack::new(items::item_id("diamond_sword").unwrap(), 1);
        let Provider::ByCost(those, cost) = provider(serde_json::json!({"type": "by_cost", "enchantments": ["looting", "minecraft:unbreaking"], "cost": {"type": "uniform", "min_inclusive": 20, "max_inclusive": 30}})) else { panic!() };
        assert!(matches!(cost, IntP::Uniform(20, 30)));
        let mut seen: Vec<_> = (0..200).flat_map(|_| those.choose(&mut rng, &sword, 25)).map(|(id, _)| enchant::all()[id as usize].key).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen, ["looting", "unbreaking"]);
        assert!(matches!(provider(serde_json::json!({"type": "minecraft:by_cost_with_difficulty", "enchantments": "#minecraft:curse", "min_cost": 3, "max_cost_span": 4})), Provider::ByDifficulty(Those::Tag(t), 3, 4) if t == "curse"));
    }
}
