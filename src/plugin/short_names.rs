//! Names as plugins may write them in what they bring: `dirt` is `minecraft:dirt`, `#planks` is
//! `#minecraft:planks`, and `ruby` the plugin's own `gems:ruby`, if the game has nothing of that name.

use super::*;

/// The names of a plugin's own things.
struct Own {
    plugin: String,
    items: Vec<String>,
    blocks: Vec<String>,
}

impl Own {
    fn whole(&self, name: &mut String, own: &[String], games: impl Fn(&str) -> bool) {
        // (`ore[lit=true]`)
        let bare = name.split('[').next().unwrap_or_default();
        if bare.is_empty() || bare.contains(':') {
            return;
        }
        *name = match name.strip_prefix('#') {
            Some(tag) => format!("#minecraft:{tag}"),
            None if !games(bare) && own.iter().any(|o| o == bare) => format!("{}:{name}", self.plugin),
            None => format!("minecraft:{name}"),
        };
    }

    /// An item or a tag of items.
    fn item(&self, name: &mut String) {
        self.whole(name, &self.items, |n| crate::data::items::item_id(n).is_some());
    }

    /// A block or a tag of blocks.
    fn block(&self, name: &mut String) {
        self.whole(name, &self.blocks, crate::data::blocks::is_games);
    }

    /// A tag's file among those of a data pack.
    fn tag(&self, f: &mut WorldFile) {
        let whole = match () {
            _ if f.path.contains("/tags/item/") => Own::item,
            _ if f.path.contains("/tags/block/") => Own::block,
            _ => return,
        };
        let Ok(mut json) = serde_json::from_slice::<serde_json::Value>(&f.contents) else { return };
        let mut changed = false;
        for v in json.get_mut("values").and_then(|v| v.as_array_mut()).into_iter().flatten() {
            let id = if v.is_object() { v.get_mut("id") } else { Some(v) };
            if let Some(serde_json::Value::String(id)) = id {
                let was = id.clone();
                whole(self, id);
                changed |= *id != was;
            }
        }
        if changed {
            f.contents = json.to_string().into_bytes();
        }
    }

    fn block_brought(&self, b: &mut CustomBlock) {
        match &mut b.drops {
            BlockDrops::Items(d) => self.item(&mut d.item),
            BlockDrops::Several(all) => all.iter_mut().for_each(|d| self.item(&mut d.item)),
            BlockDrops::Itself | BlockDrops::Nothing => {}
        }
        let values = b.properties.iter_mut().flat_map(|p| &mut p.values);
        values.filter_map(|v| v.drops.as_mut()).flatten().for_each(|d| self.item(&mut d.item));
        self.traits(&mut b.item_traits);
        if let Some(p) = &mut b.plant {
            p.grows_on.iter_mut().for_each(|on| self.block(on));
            if let Some(PlantBoneMeal::Into(other)) = &mut p.bone_meal {
                self.block(other);
            }
        }
        for m in b.fluid.iter_mut().flat_map(|f| &mut f.hardens) {
            self.block(&mut m.with);
            self.block(&mut m.makes);
        }
    }

    fn traits(&self, t: &mut Option<ItemTraits>) {
        let Some(t) = t else { return };
        t.leaves_eaten.iter_mut().for_each(|left| self.item(left));
        if let Leftover::Item(left) = &mut t.leaves {
            self.item(left);
        }
    }

    fn land(&self, part: &mut LandPart) {
        let targets = |all: &mut Vec<OreTarget>| {
            for t in all {
                self.block(&mut t.replaces);
                self.block(&mut t.block);
            }
        };
        match part {
            LandPart::Ore(o) => targets(&mut o.targets),
            LandPart::Layers(l) => {
                l.replaces.iter_mut().for_each(|r| self.block(r));
                for b in l.beds.iter_mut().flat_map(|b| &mut b.blocks) {
                    b.block.iter_mut().for_each(|b| self.block(b));
                    targets(&mut b.instead);
                }
            }
            LandPart::Underground(_) | LandPart::Surface(_) => {}
        }
    }

    fn recipe(&self, r: &mut CustomRecipe) {
        self.item(&mut r.output);
        match &mut r.input {
            RecipeInput::Shaped(s) => s.key.iter_mut().for_each(|(_, i)| self.item(i)),
            RecipeInput::Shapeless(all) => all.iter_mut().for_each(|i| self.item(i)),
            RecipeInput::Cooking(c) => self.item(&mut c.ingredient),
            RecipeInput::Stonecutting(i) => self.item(i),
            RecipeInput::Smithing(s) => {
                self.item(&mut s.base);
                s.template.iter_mut().chain(&mut s.addition).for_each(|i| self.item(i));
            }
            RecipeInput::Brewing(b) => {
                self.item(&mut b.bottle);
                self.item(&mut b.reagent);
            }
        }
    }
}

/// Write out all names in what a plugin brings.
pub fn write_out(plugin: &str, c: &mut Content) {
    let blocks: Vec<String> = c.blocks.iter().map(|b| b.name.clone()).collect();
    let eggs = c.mobs.iter().filter(|m| m.egg.is_some()).map(|m| format!("{}_spawn_egg", m.name));
    let items = c.items.iter().map(|i| i.name.clone()).chain(eggs).chain(blocks.iter().cloned()).collect();
    let own = Own { plugin: plugin.into(), items, blocks };
    for i in &mut c.items {
        i.repaired_by.iter_mut().flatten().for_each(|by| own.item(by));
        i.enchanting.iter_mut().for_each(|e| own.item(&mut e.like));
        own.traits(&mut i.traits);
    }
    c.blocks.iter_mut().for_each(|b| own.block_brought(b));
    c.mobs.iter_mut().filter_map(|m| m.drops.as_mut()).flatten().for_each(|d| own.item(&mut d.item));
    let enchantments: Vec<String> = c.enchantments.iter().map(|e| e.name.clone()).collect();
    for e in &mut c.enchantments {
        e.fits.iter_mut().chain(e.at_table.iter_mut().flatten()).for_each(|on| own.item(on));
        e.excludes.iter_mut().for_each(|x| own.whole(x, &enchantments, |n| crate::vanilla::datapack().contains(&format!("enchantment/{n}"))));
    }
    c.land.iter_mut().for_each(|l| own.land(&mut l.part));
    c.world_files.iter_mut().for_each(|f| own.tag(f));
    c.recipes.iter_mut().for_each(|r| own.recipe(r));
    for e in c.loot.iter_mut().flat_map(|l| &mut l.edits) {
        match e {
            LootEdit::RemoveItems(all) => all.iter_mut().for_each(|i| own.item(i)),
            LootEdit::AddPool(p) => p.entries.iter_mut().for_each(|e| own.item(&mut e.item)),
            LootEdit::Clear | LootEdit::AddJson(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_are_the_games_or_the_plugins_own() {
        let own = Own { plugin: "gems".into(), items: vec!["ruby".into(), "stick".into(), "ore".into()], blocks: vec!["ore".into()] };
        let whole = |to: fn(&Own, &mut String), name: &str| {
            let mut name = name.to_string();
            to(&own, &mut name);
            name
        };
        let items = ["dirt", "#planks", "ruby", "stick", "rubby", "other:ruby", "#gems:all", ""].map(|n| whole(Own::item, n));
        assert_eq!(items, ["minecraft:dirt", "#minecraft:planks", "gems:ruby", "minecraft:stick", "minecraft:rubby", "other:ruby", "#gems:all", ""]);
        let blocks = ["ore[lit=true]", "stone", "ruby", "water"].map(|n| whole(Own::block, n));
        assert_eq!(blocks, ["gems:ore[lit=true]", "minecraft:stone", "minecraft:ruby", "minecraft:water"]);

        let tag = |path: &str, text: &str| {
            let mut f = WorldFile { path: path.into(), contents: text.into(), mode: WorldFileMode::Replace };
            own.tag(&mut f);
            String::from_utf8(f.contents).unwrap()
        };
        let text = r##"{"values":["ruby",{"id":"stick","required":false},"#planks"]}"##;
        let whole = r##"{"values":["gems:ruby",{"id":"minecraft:stick","required":false},"#minecraft:planks"]}"##;
        assert_eq!(tag("minecraft/tags/item/all.json", text), whole);
        assert_eq!(tag("minecraft/tags/entity_type/all.json", text), text);
        assert_eq!(tag("minecraft/tags/item/all.json", "[1]"), "[1]");
    }

    #[test]
    fn the_games_blocks_are_known_before_the_registry() {
        let r = crate::data::blocks::registry();
        assert!(r.blocks.iter().filter(|b| !b.name.contains(':')).all(|b| crate::data::blocks::is_games(b.name)));
        assert!(!crate::data::blocks::is_games("ruby") && !crate::data::blocks::is_games(""));
    }
}
