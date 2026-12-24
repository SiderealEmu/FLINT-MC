//! What a plugin's own item is good for besides its behaviour (`item-traits` in the plugin
//! API): fuel, compost, a mould that stays in the grid, what is left of a stew, and what its
//! tooltip says.
//!
//! What burns and what fire spares is in the item's `ItemInfo`, where furnaces and items on the
//! ground look for it; the rest is asked for here by the stack (`leaves`, `compost`, `rarity`,
//! `lines`). Java clients learn it as components of the stack and Bedrock clients as
//! components in the item registry, as with everything an item does (`plugin::item_uses`). Only
//! the description goes with each stack on Bedrock, whose registry has no place for one.

use super::{ItemBehaviour, ItemTraits, Leftover, Rarity, content, item_uses};
use crate::data::items::{self, ItemInfo};
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};

/// The most lines of a description, and characters in one.
const MAX_LINES: usize = 16;
const MAX_LINE: usize = 128;

/// The names of `Rarity`, in its order.
const RARITIES: [&str; 4] = ["common", "uncommon", "rare", "epic"];

/// What an item is good for, as the server asks for it.
#[derive(Default)]
pub struct Traits {
    lines: Vec<String>,
    /// 0 common to 3 epic.
    rarity: u8,
    /// The chance in percent that one adds a layer in a composter (0: it does not go in).
    composts: u8,
    leaves: Option<Leftover>,
    leaves_eaten: Option<String>,
}

/// Those of an item that is good for nothing in particular.
pub fn none() -> ItemTraits {
    ItemTraits { description: Vec::new(), rarity: Rarity::Common, burns: 0, composts: 0.0, leaves: Leftover::Nothing, leaves_eaten: None, fireproof: false }
}

/// What is wrong with an item's traits, if anything.
pub fn problem(t: &ItemTraits, b: &ItemBehaviour) -> Option<String> {
    let id = |id: &str| !id.starts_with('#') && item_uses::names_an_item(id);
    if t.description.len() > MAX_LINES {
        return Some(format!("its description has more than {MAX_LINES} lines"));
    }
    if t.description.iter().any(|l| l.chars().count() > MAX_LINE || l.chars().any(char::is_control)) {
        return Some(format!("a line of its description is longer than {MAX_LINE} characters or not one line"));
    }
    if !(0.0..=1.0).contains(&t.composts) {
        return Some("the chance that it adds to a composter must be 0 to 1".into());
    }
    match &t.leaves {
        Leftover::Item(i) if !id(i) => return Some(format!("\"{i}\", which it leaves, is no item (minecraft:bucket, gems:mould)")),
        Leftover::Worn(0) => return Some("what it is worn by when something is made with it must be 1 or more".into()),
        Leftover::Worn(_) if !item_uses::wears(b) => return Some("it is worn when something is made with it, but it does not wear down".into()),
        _ => {}
    }
    let left = t.leaves_eaten.as_ref()?;
    if !matches!(b, ItemBehaviour::Food(_)) {
        return Some("it says what is left after eating it, but it is no food".into());
    }
    (!id(left)).then(|| format!("\"{left}\", which is left after eating it, is no item (minecraft:bowl)"))
}

/// The traits as text, to see whether a reload changed them.
pub fn describe(t: Option<&ItemTraits>) -> String {
    t.map_or_else(String::new, |t| format!("{t:?}"))
}

impl Traits {
    /// Those of an item; what burns and what fire spares goes into its `ItemInfo`.
    pub fn of(t: Option<&ItemTraits>, info: &mut ItemInfo) -> Traits {
        let Some(t) = t else { return Traits::default() };
        if t.burns > 0 {
            info.fuel = [t.burns, (t.burns / 2).max(1)];
            info.fuel_speed = [1.0, 2.0];
        }
        info.fire_resistant |= t.fireproof;
        Traits {
            lines: t.description.clone(),
            rarity: rarity_number(t.rarity),
            composts: if t.composts > 0.0 { (t.composts * 100.0).round().clamp(1.0, 100.0) as u8 } else { 0 },
            leaves: Some(t.leaves.clone()).filter(|l| !matches!(l, Leftover::Nothing)),
            leaves_eaten: t.leaves_eaten.clone(),
        }
    }

    /// The items these name that nobody has.
    pub fn unknown<'a>(&'a self, known: impl Fn(&str) -> bool + 'a) -> impl Iterator<Item = &'a str> {
        let left = match &self.leaves {
            Some(Leftover::Item(id)) => Some(id),
            _ => None,
        };
        left.into_iter().chain(&self.leaves_eaten).map(String::as_str).filter(move |id| !known(id))
    }

    /// The components that tell a Java client. (Its rarity goes with every item: see
    /// `java_rarity`.)
    pub fn java(&self, info: &ItemInfo) -> Vec<(&'static str, Tag)> {
        let object = |fields: Vec<(&str, Tag)>| Tag::Compound(Compound::of(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect()));
        let mut out = Vec::new();
        if !self.lines.is_empty() {
            out.push(("lore", Tag::List(10, self.java_lines().collect())));
        }
        if info.fuel[0] > 0 {
            out.push(("cooking_fuel", object(vec![("burn_time", Tag::Int(info.fuel[0] as i32)), ("speed_multiplier", Tag::Float(1.0))])));
        }
        if self.composts > 0 {
            // (How many layers it fills is the server's to roll.)
            out.push(("compostable", object(vec![("layers", Tag::Int(1))])));
        }
        if let Some(left) = self.leaves_eaten.as_deref().and_then(named) {
            out.push(("use_remainder", Tag::Compound(left.to_nbt())));
        }
        if info.fire_resistant {
            out.push(("damage_resistant", object(vec![("types", Tag::String("#minecraft:is_fire".into()))])));
        }
        out
    }

    fn java_lines(&self) -> impl Iterator<Item = Tag> + '_ {
        // (Lines on an item lean and are purple unless they say otherwise.)
        self.lines.iter().map(|l| {
            let mut c = Compound::new();
            c.insert("text", Tag::String(l.clone()));
            c.insert("color", Tag::String("gray".into()));
            c.insert("italic", Tag::Byte(0));
            Tag::Compound(c)
        })
    }

    /// The components of the item's entry in Bedrock's item registry.
    pub fn bedrock(&self, info: &ItemInfo, comps: &mut Compound) {
        let object = |field: &str, v: Tag| {
            let mut c = Compound::new();
            c.insert(field, v);
            Tag::Compound(c)
        };
        if self.rarity > 0 {
            comps.insert("minecraft:rarity", object("value", Tag::String(RARITIES[self.rarity as usize].into())));
        }
        if info.fuel[0] > 0 {
            comps.insert("minecraft:fuel", object("duration", Tag::Float(info.fuel[0] as f32 / 20.0)));
        }
        if self.composts > 0 {
            comps.insert("minecraft:compostable", object("composting_chance", Tag::Byte(self.composts as i8)));
        }
        if info.fire_resistant {
            comps.insert("minecraft:fire_resistant", object("value", Tag::Byte(1)));
        }
        let left = self.leaves_eaten.as_deref().and_then(named);
        if let (Some(left), Some(Tag::Compound(food))) = (left, comps.get_mut("minecraft:food")) {
            let name = content::item_id_of(&left).or_else(|| crate::bedrock::item_name(left.id));
            if let Some(name) = name {
                food.insert("using_converts_to", object("name", Tag::String(name.into())));
            }
        }
    }

    /// Whether a Bedrock client has to be told more of the item than its name: a block's item
    /// then is one of its own rather than one the game makes from the block.
    pub fn need_an_entry(&self, info: &ItemInfo) -> bool {
        self.rarity > 0 || info.fuel[0] > 0 || self.composts > 0 || info.fire_resistant
    }
}

fn rarity_number(r: Rarity) -> u8 {
    match r {
        Rarity::Common => 0,
        Rarity::Uncommon => 1,
        Rarity::Rare => 2,
        Rarity::Epic => 3,
    }
}

/// The component that says how rare an item is. Every plugin item needs one: the vanilla item
/// they are all made of is an uncommon one.
pub fn java_rarity(t: Option<&ItemTraits>) -> (u16, Vec<u8>) {
    let name = RARITIES[t.map_or(0, |t| rarity_number(t.rarity)) as usize];
    (item_uses::component("rarity"), item_uses::coded("rarity", &Tag::String(name.into())).unwrap_or_default())
}

/// The traits of a stack, if it is a plugin's item that has any.
fn of(s: &ItemStack) -> Option<&'static Traits> {
    content::get()?.of(s)?.uses.as_ref().map(|u| &u.traits)
}

/// How rare a plugin's item is, 0 (common) to 3 (epic). None: it is none.
pub fn rarity(s: &ItemStack) -> Option<u8> {
    content::item_id_of(s).map(|_| of(s).map_or(0, |t| t.rarity))
}

/// The chance in percent that a plugin's item adds a layer in a composter. None: it does not go
/// into one.
pub fn compost(s: &ItemStack) -> Option<u8> {
    of(s).map(|t| t.composts).filter(|&c| c > 0)
}

/// One of the item an id names.
fn named(id: &str) -> Option<ItemStack> {
    if let Some((c, it)) = content::get().and_then(|c| Some((c, c.item(id)?))) {
        return Some(c.stack(it, 1));
    }
    items::item_id(id.strip_prefix("minecraft:")?).filter(|&i| i != 0).map(|i| ItemStack::new(i, 1))
}

/// What stays of one of a plugin's items when something is made with it.
pub fn leaves(s: &ItemStack) -> Option<ItemStack> {
    match of(s)?.leaves.as_ref()? {
        Leftover::Nothing => None,
        Leftover::Item(id) => named(id),
        Leftover::Itself => Some(s.with_count(1)),
        Leftover::Worn(by) => {
            let mut left = s.with_count(1);
            if left.is_damageable() {
                let worn = left.damage().saturating_add(*by);
                if worn >= left.max_damage() {
                    return None;
                }
                left.set_damage(worn);
            }
            Some(left)
        }
    }
}

/// What is left of one of a plugin's items after eating it.
pub fn leaves_eaten(s: &ItemStack) -> Option<ItemStack> {
    named(of(s)?.leaves_eaten.as_deref()?)
}

/// The lines under the name of a plugin's item as Bedrock shows them. They lean and are purple
/// there too unless they say otherwise.
pub fn bedrock_lines(s: &ItemStack) -> impl Iterator<Item = String> {
    of(s).into_iter().flat_map(|t| &t.lines).map(|l| format!("§r§7{}", l.replace("§r", "§r§7")))
}

/// The lines a Java client is sent for a stack with lines of its own: the item's come first.
pub fn with_lines(s: &ItemStack, own: &Tag) -> Option<Tag> {
    let t = of(s).filter(|t| !t.lines.is_empty())?;
    let Tag::List(kind, own) = own else { return None };
    let own = own.iter().map(|l| if *kind == 8 { text(l) } else { l.clone() });
    Some(Tag::List(10, t.java_lines().chain(own).collect()))
}

/// A plain text in the form of an object, for a list whose others are.
fn text(t: &Tag) -> Tag {
    let mut c = Compound::new();
    c.insert("text", t.clone());
    Tag::Compound(c)
}

/// Take the item's lines off a stack a Java client sent back: they are the item's to say, not
/// the stack's.
pub fn without_lines(s: &mut ItemStack) {
    let Some(t) = of(s).filter(|t| !t.lines.is_empty()) else { return };
    let Some(Tag::List(kind, l)) = s.component("lore") else { return };
    if l.len() < t.lines.len() || !t.java_lines().zip(l).all(|(a, b)| crate::looks::java::same_text(&a, b)) {
        return;
    }
    let own = Tag::List(*kind, l[t.lines.len()..].to_vec());
    match &own {
        Tag::List(_, l) if l.is_empty() => s.remove_component("lore"),
        _ => s.set_component("lore", own),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::buf::Reader;
    use crate::plugin::content::tests::{png, with_content};
    use crate::plugin::{CustomItem, FoodSpec};

    const NONE: ItemTraits = ItemTraits {
        description: Vec::new(),
        rarity: Rarity::Common,
        burns: 0,
        composts: 0.0,
        leaves: Leftover::Nothing,
        leaves_eaten: None,
        fireproof: false,
    };

    fn stew() -> ItemBehaviour {
        ItemBehaviour::Food(FoodSpec { nutrition: 4, saturation: 4.8, eat_ticks: 32, always_edible: false, drink: false, effects: Vec::new() })
    }

    fn item(name: &str, behaviour: ItemBehaviour, traits: Option<ItemTraits>) -> (String, CustomItem) {
        let item = CustomItem {
            name: name.into(),
            display_name: name.into(),
            texture: png(16, [200, 30, 60, 255]),
            max_stack: 64,
            handheld: false,
            glint: false,
            behaviour,
            repaired_by: None,
            enchanting: None,
            in_hand: None,
            traits,
            song: None,
        };
        ("gems".to_string(), item)
    }

    fn gems() -> impl Drop {
        let lines = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        let items = vec![
            item(
                "coke",
                ItemBehaviour::Plain,
                Some(ItemTraits {
                    description: lines(&["Burns long", "§cHot§r, too"]),
                    rarity: Rarity::Rare,
                    burns: 3200,
                    composts: 0.3,
                    fireproof: true,
                    ..NONE
                }),
            ),
            item("stew", stew(), Some(ItemTraits { leaves_eaten: Some("minecraft:bowl".into()), ..NONE })),
            item("ruby", ItemBehaviour::Plain, None),
        ];
        with_content(content::Registry::build(content::check(content::Declared { items, ..Default::default() }), 900).unwrap())
    }

    fn own(name: &str) -> ItemStack {
        let c = content::get().unwrap();
        c.stack(c.item(&format!("gems:{name}")).unwrap(), 1)
    }

    fn read_back(s: &ItemStack) -> ItemStack {
        let mut b = Vec::new();
        s.write_java(&mut b);
        ItemStack::read_java(&mut Reader::new(&b)).unwrap()
    }

    #[test]
    fn traits_that_make_no_sense_are_refused() {
        let why = |t: ItemTraits, b: ItemBehaviour| problem(&t, &b).unwrap_or_default();
        let plain = || ItemBehaviour::Plain;
        assert_eq!(why(NONE, plain()), "");
        assert!(why(ItemTraits { description: vec![String::new(); 17], ..NONE }, plain()).contains("more than 16 lines"));
        assert!(why(ItemTraits { description: vec!["a\nb".into()], ..NONE }, plain()).contains("not one line"));
        for chance in [-0.1, 1.5, f32::NAN] {
            assert!(why(ItemTraits { composts: chance, ..NONE }, plain()).contains("0 to 1"));
        }
        for bad in ["bucket", "#minecraft:planks", "minecraft:no_such_thing", ""] {
            assert!(why(ItemTraits { leaves: Leftover::Item(bad.into()), ..NONE }, plain()).contains("is no item"), "{bad}");
            assert!(why(ItemTraits { leaves_eaten: Some(bad.into()), ..NONE }, stew()).contains("is no item"), "{bad}");
        }
        assert_eq!(why(ItemTraits { leaves: Leftover::Item("other:mould".into()), ..NONE }, plain()), "", "another plugin's is not known yet");
        assert!(why(ItemTraits { leaves: Leftover::Worn(1), ..NONE }, plain()).contains("does not wear down"));
        assert!(why(ItemTraits { leaves_eaten: Some("minecraft:bowl".into()), ..NONE }, plain()).contains("no food"));
    }

    #[test]
    fn java_clients_are_told_what_an_item_is_good_for() {
        let _content = gems();
        let coke = read_back(&own("coke"));
        let object = |name: &str| coke.component(name).and_then(Tag::as_compound).cloned().unwrap_or_else(|| panic!("no {name}"));
        assert_eq!(object("cooking_fuel").int("burn_time"), Some(3200));
        assert_eq!(object("compostable").int("layers"), Some(1));
        assert_eq!(object("damage_resistant").str("types"), Some("#minecraft:is_fire"));
        assert_eq!(coke.component("rarity").and_then(Tag::as_str), Some("rare"));
        let Some(Tag::List(_, lore)) = coke.component("lore") else { panic!("no description") };
        let line = lore[1].as_compound().unwrap();
        assert_eq!((lore.len(), line.str("text"), line.str("color"), line.get("italic")), (2, Some("§cHot§r, too"), Some("gray"), Some(&Tag::Byte(0))));
        // What the vanilla item they are made of is (uncommon) no plugin item is by itself.
        let ruby = read_back(&own("ruby"));
        assert_eq!((ruby.component("rarity").and_then(Tag::as_str), ruby.component("lore")), (Some("common"), None));
        assert_eq!((rarity(&own("coke")), rarity(&own("ruby")), rarity(&ItemStack::new(1, 1))), (Some(2), Some(0), None));
        let left = read_back(&own("stew")).component("use_remainder").and_then(Tag::as_compound).map(ItemStack::from_nbt).unwrap();
        assert_eq!((left.info().name, left.count), ("bowl", 1));
    }

    #[test]
    fn a_stacks_own_lines_come_under_those_of_its_item() {
        let _content = gems();
        let mut s = own("coke");
        s.set_component("lore", Tag::List(8, vec![Tag::String("Mine".into())]));
        let sent = read_back(&s);
        let Some(Tag::List(_, lore)) = sent.component("lore") else { panic!("no lines") };
        let words: Vec<_> = lore.iter().map(|l| crate::text::Text(l.clone()).to_plain()).collect();
        assert_eq!(words, ["Burns long", "§cHot§r, too", "Mine"]);
        // What comes back from a creative player's inventory loses the item's again.
        let mut back = sent.clone();
        without_lines(&mut back);
        let Some(Tag::List(_, lore)) = back.component("lore") else { panic!("its own line is lost") };
        assert_eq!((lore.len(), crate::text::Text(lore[0].clone()).to_plain()), (1, "Mine".to_string()));
        let mut plain = read_back(&own("coke"));
        without_lines(&mut plain);
        assert!(plain.component("lore").is_none());
        assert_eq!(bedrock_lines(&s).collect::<Vec<_>>(), ["§r§7Burns long", "§r§7§cHot§r§7, too"]);
    }

    #[test]
    fn bedrock_clients_are_told_in_the_items_entry() {
        let _content = gems();
        let c = content::get().unwrap();
        let told = |id: &str, behaviour: &str| {
            let u = c.item(id).unwrap().uses.as_ref().unwrap();
            let (mut comps, mut props, mut tags) = (Compound::new(), Compound::new(), Vec::new());
            item_uses::bedrock(id, u, &mut comps, &mut props, &mut tags);
            comps.0.retain(|(k, _)| k.starts_with(behaviour));
            crate::command::snbt::to_snbt(&Tag::Compound(comps))
        };
        // As Mojang's server lays them out for `minecraft:wooden_spear`, `minecraft:red_shrub` and
        // an add-on's item.
        let coke = told("gems:coke", "minecraft:");
        for part in [
            r#""minecraft:fuel":{duration:160.0f}"#,
            r#""minecraft:compostable":{composting_chance:30b}"#,
            r#""minecraft:rarity":{value:"rare"}"#,
            r#""minecraft:fire_resistant":{value:1b}"#,
        ] {
            assert!(coke.replace(": ", ":").contains(part), "{part} is not in {coke}");
        }
        let stew = told("gems:stew", "minecraft:food").replace(": ", ":");
        assert!(stew.contains(r#"using_converts_to:{name:"minecraft:bowl"}"#), "{stew}");
    }
}
