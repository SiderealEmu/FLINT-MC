//! Where in a saved record the things are that the steps change: items in items, mobs on mobs,
//! texts in signs... (the schemas of vanilla's data fixer, all versions put together).

use crate::nbt::Tag;

/// What a step changes, or a kind of record.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Level,
    Player,
    Chunk,
    EntityChunk,
    PoiChunk,
    /// A structure template.
    Structure,
    /// One from before 1.11, or one that does not say its version: its entities and the data of
    /// its blocks had other ids then (`Chest`), so with those of today they are left alone.
    OldStructure,
    /// `data/*.dat`, by name.
    Saved(&'static str),
    WorldGen,
    Entity,
    BlockEntity,
    Item,
    Components,
    Trade,
    Text,
    Particle,
    /// `{Name, Properties}`.
    State,
    /// `minecraft:stone[a=b]`.
    FlatState,
    ItemName,
    BlockName,
    EntityName,
    EventName,
    Recipe,
    Fluid,
}
use Kind::*;

type Places = &'static [(&'static str, Kind)];

/// Paths: `a.b` a field in a field, `a[]` every element of a list, `a{}` every value of a
/// compound, `a<>` every key of one.
fn places(k: Kind) -> Places {
    match k {
        // (Its player and its terrain settings are taken out as records of their own.)
        Level => &[("CustomBossEvents{}.Name", Text)],
        Player => &[
            ("RootVehicle.Entity", Entity),
            ("ender_pearls[]", Entity),
            ("Inventory[]", Item),
            ("EnderItems[]", Item),
            ("ShoulderEntityLeft", Entity),
            ("ShoulderEntityRight", Entity),
            ("recipeBook.recipes[]", Recipe),
            ("recipeBook.toBeDisplayed[]", Recipe),
            ("equipment{}", Item),
        ],
        Chunk => &[
            ("entities[]", Entity),
            ("block_entities[]", BlockEntity),
            ("block_ticks[].i", BlockName),
            ("fluid_ticks[].i", Fluid),
            ("sections[].block_states.palette[]", State),
        ],
        EntityChunk => &[("Entities[]", Entity)],
        Structure => &[("entities[].nbt", Entity), ("blocks[].nbt", BlockEntity), ("palette[]", State), ("palettes[][]", State)],
        OldStructure => &[("palette[]", State), ("palettes[][]", State)],
        Saved("custom_boss_events") => &[("data{}.Name", Text)],
        Saved("map") => &[("data.banners[].Name", Text), ("data.banners[].name", Text)],
        Saved("scoreboard") => &[
            ("data.Objectives[].DisplayName", Text),
            ("data.Teams[].MemberNamePrefix", Text),
            ("data.Teams[].MemberNameSuffix", Text),
            ("data.Teams[].DisplayName", Text),
            ("data.PlayerScores[].display", Text),
        ],
        Saved("world_gen_settings") => &[("data", WorldGen)],
        WorldGen => &[
            ("dimensions{}.generator.settings.layers[].block", BlockName),
            ("dimensions{}.generator.settings.default_block", BlockName),
            ("dimensions{}.generator.settings.default_fluid", BlockName),
        ],
        Trade => &[("buy", Item), ("buyB", Item), ("sell", Item)],
        Particle => &[("item", Item), ("block_state", State)],
        Item => &[
            ("id", ItemName),
            ("tag.EntityTag", Entity),
            ("tag.BlockEntityTag", BlockEntity),
            ("tag.CanDestroy[]", BlockName),
            ("tag.CanPlaceOn[]", BlockName),
            ("tag.Items[]", Item),
            ("tag.ChargedProjectiles[]", Item),
            ("tag.pages[]", Text),
            ("tag.filtered_pages{}", Text),
            ("tag.display.Name", Text),
            ("tag.display.Lore[]", Text),
            ("components", Components),
        ],
        Components => &[
            ("minecraft:bees[].entity_data", Entity),
            ("minecraft:block_entity_data", BlockEntity),
            ("minecraft:bundle_contents[]", Item),
            ("minecraft:can_break.predicates[].blocks", BlockName),
            ("minecraft:can_break.predicates[].blocks[]", BlockName),
            ("minecraft:can_break.blocks", BlockName),
            ("minecraft:can_break.blocks[]", BlockName),
            ("minecraft:can_break[].blocks", BlockName),
            ("minecraft:can_break[].blocks[]", BlockName),
            ("minecraft:can_place_on.predicates[].blocks", BlockName),
            ("minecraft:can_place_on.predicates[].blocks[]", BlockName),
            ("minecraft:can_place_on.blocks", BlockName),
            ("minecraft:can_place_on.blocks[]", BlockName),
            ("minecraft:can_place_on[].blocks", BlockName),
            ("minecraft:can_place_on[].blocks[]", BlockName),
            ("minecraft:charged_projectiles[]", Item),
            ("minecraft:container[].item", Item),
            ("minecraft:entity_data", Entity),
            ("minecraft:pot_decorations[]", ItemName),
            ("minecraft:pot_decorations{}", Item),
            ("minecraft:food.using_converts_to", Item),
            ("minecraft:use_remainder", Item),
            ("minecraft:custom_name", Text),
            ("minecraft:item_name", Text),
            ("minecraft:lore[]", Text),
            ("minecraft:written_book_content.pages[].raw", Text),
            ("minecraft:written_book_content.pages[].filtered", Text),
        ],
        _ => &[],
    }
}

/// What every entity has.
const ANY_ENTITY: Places = &[
    ("Passengers[]", Entity),
    ("CustomName", Text),
    ("ArmorItems[]", Item),
    ("HandItems[]", Item),
    ("body_armor_item", Item),
    ("saddle", Item),
    ("equipment{}", Item),
];

const SPAWNER: Places = &[("SpawnPotentials[].data.entity", Entity), ("SpawnData.entity", Entity)];

fn entity_places(id: &str) -> [Places; 2] {
    const CART: Places = &[("DisplayState", State)];
    const HEARS: (&str, Kind) = ("listener.event.game_event", EventName);
    let p: Places = match id {
        "area_effect_cloud" => &[("Particle", Particle), ("custom_particle", Particle)],
        "arrow" | "spectral_arrow" => &[("inBlockState", State), ("item", Item), ("weapon", Item)],
        "trident" => &[("inBlockState", State), ("Trident", Item), ("item", Item)],
        "chest_minecart" | "hopper_minecart" => &[("DisplayState", State), ("Items[]", Item)],
        "command_block_minecart" => &[("DisplayState", State), ("LastOutput", Text)],
        "minecart" | "furnace_minecart" | "tnt_minecart" => CART,
        "spawner_minecart" => return [CART, SPAWNER],
        "donkey" | "mule" => &[("Items[]", Item), ("SaddleItem", Item)],
        "llama" | "trader_llama" => &[("Items[]", Item), ("SaddleItem", Item), ("DecorItem", Item)],
        "horse" | "skeleton_horse" | "zombie_horse" => &[("ArmorItem", Item), ("SaddleItem", Item)],
        "enderman" => &[("carriedBlockState", State)],
        "falling_block" => &[("BlockState", State), ("TileEntityData", BlockEntity)],
        "firework_rocket" => &[("FireworksItem", Item)],
        "item" | "item_frame" | "glow_item_frame" | "potion" | "splash_potion" | "lingering_potion" => &[("Item", Item)],
        "villager" | "wandering_trader" => &[("Inventory[]", Item), ("Offers.Recipes[]", Trade)],
        "zombie_villager" => &[("Offers.Recipes[]", Trade)],
        "pillager" | "piglin" => &[("Inventory[]", Item)],
        "allay" => const { &[("Inventory[]", Item), HEARS] },
        "warden" => const { &[HEARS] },
        "item_display" | "ominous_item_spawner" => &[("item", Item)],
        "block_display" | "tnt" => &[("block_state", State)],
        "text_display" => &[("text", Text)],
        _ if id.ends_with("chest_boat") || id == "bamboo_chest_raft" => &[("Items[]", Item)],
        _ => &[],
    };
    [p, &[]]
}

fn block_entity_places(id: &str) -> Places {
    match id {
        "furnace" | "smoker" | "blast_furnace" => &[("Items[]", Item), ("CustomName", Text), ("RecipesUsed<>", Recipe)],
        "chest" | "trapped_chest" | "dispenser" | "dropper" | "brewing_stand" | "hopper" | "shulker_box" | "barrel" | "crafter" => {
            &[("Items[]", Item), ("CustomName", Text)]
        }
        "campfire" | "chiseled_bookshelf" | "shelf" => &[("Items[]", Item)],
        "jukebox" => &[("RecordItem", Item)],
        "lectern" => &[("Book", Item)],
        "sign" | "hanging_sign" => &[
            ("Text1", Text),
            ("Text2", Text),
            ("Text3", Text),
            ("Text4", Text),
            ("FilteredText1", Text),
            ("FilteredText2", Text),
            ("FilteredText3", Text),
            ("FilteredText4", Text),
            ("front_text.messages[]", Text),
            ("front_text.filtered_messages[]", Text),
            ("back_text.messages[]", Text),
            ("back_text.filtered_messages[]", Text),
        ],
        "mob_spawner" => SPAWNER,
        "piston" => &[("blockState", State)],
        "enchanting_table" | "beacon" | "banner" => &[("CustomName", Text)],
        "skull" => &[("custom_name", Text)],
        "command_block" => &[("CustomName", Text), ("LastOutput", Text)],
        "jigsaw" => &[("final_state", FlatState)],
        "beehive" => &[("Bees[].EntityData", Entity), ("bees[].entity_data", Entity)],
        "sculk_sensor" | "sculk_shrieker" => &[("listener.event.game_event", EventName)],
        "decorated_pot" => &[("shards[]", ItemName), ("sherds[]", ItemName), ("sherds{}", Item), ("item", Item)],
        "suspicious_sand" | "brushable_block" => &[("item", Item)],
        "trial_spawner" => &[("spawn_potentials[].data.entity", Entity), ("spawn_data.entity", Entity)],
        "vault" => &[("config.key_item", Item), ("server_data.items_to_eject[]", Item), ("shared_data.display_item", Item)],
        "test_instance_block" => &[("data.error_message", Text), ("errors[].text", Text)],
        _ => &[],
    }
}

/// An id without `minecraft:`.
pub fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// Calls `f` on everything of the kind `want` in `v`, which is a `k`; what lies deeper first.
pub fn each(k: Kind, v: &mut Tag, want: Kind, f: &mut dyn FnMut(&mut Tag)) {
    let go = |v: &mut Tag, places: Places, f: &mut dyn FnMut(&mut Tag)| {
        for &(path, k) in places {
            at(path, v, &mut |t| each(k, t, want, f));
        }
    };
    match k {
        Entity => {
            // (An owned copy: what is walked changes.)
            let id = v.as_compound().and_then(|c| c.str("id")).map(|i| short(i).to_string());
            go(v, ANY_ENTITY, f);
            for p in entity_places(id.as_deref().unwrap_or("")) {
                go(v, p, f);
            }
        }
        BlockEntity => {
            let id = v.as_compound().and_then(|c| c.str("id")).map(|i| short(i).to_string());
            go(v, block_entity_places(id.as_deref().unwrap_or("")), f);
            go(v, &[("components", Components)], f);
        }
        Text => text_parts(v, want, f),
        _ => go(v, places(k), f),
    }
    if k == want {
        f(v);
    }
}

fn text_parts(v: &mut Tag, want: Kind, f: &mut dyn FnMut(&mut Tag)) {
    if !matches!(v, Tag::Compound(_) | Tag::List(..)) {
        return;
    }
    let mut go = |path: &str, k: Kind, v: &mut Tag| at(path, v, &mut |t| each(k, t, want, f));
    if let Tag::List(..) = v {
        return go("[]", Text, v);
    }
    go("extra[]", Text, v);
    go("separator", Text, v);
    let Tag::Compound(c) = v else { return };
    if let Some(e) = c.get_mut("hoverEvent") {
        match e.as_compound().and_then(|e| e.str("action")).unwrap_or("") {
            "show_text" => go("contents", Text, e),
            "show_item" if e.as_compound().and_then(|e| e.str("contents")).is_some() => go("contents", ItemName, e),
            "show_item" => go("contents", Item, e),
            "show_entity" => {
                go("type", EntityName, e);
                go("name", Text, e);
            }
            _ => {}
        }
    }
    if let Some(e) = c.get_mut("hover_event") {
        match e.as_compound().and_then(|e| e.str("action")).unwrap_or("") {
            "show_text" => go("value", Text, e),
            "show_item" => each(Item, e, want, f),
            "show_entity" => {
                go("id", EntityName, e);
                go("name", Text, e);
            }
            _ => {}
        }
    }
}

/// Calls `f` on what `path` leads to.
pub fn at(path: &str, v: &mut Tag, f: &mut dyn FnMut(&mut Tag)) {
    if path.is_empty() {
        return f(v);
    }
    let rest = |p: &'static str| path.strip_prefix(p);
    if let Some(rest) = rest("[]") {
        if let Tag::List(_, l) = v {
            let mut l = std::mem::take(l);
            for e in &mut l {
                at(rest, e, f);
            }
            *v = list(l);
        }
    } else if let Some(rest) = rest("{}") {
        if let Tag::Compound(c) = v {
            c.0.iter_mut().for_each(|(_, e)| at(rest, e, f));
        }
    } else if path == "<>" {
        if let Tag::Compound(c) = v {
            for (k, _) in &mut c.0 {
                let mut t = Tag::String(std::mem::take(k));
                f(&mut t);
                if let Tag::String(s) = t {
                    *k = s;
                }
            }
        }
    } else {
        let path = path.strip_prefix('.').unwrap_or(path);
        let end = path.find(['.', '[', '{', '<']).unwrap_or(path.len());
        if let Tag::Compound(c) = v {
            if let Some(t) = c.get_mut(&path[..end]) {
                at(&path[end..], t, f);
            }
        }
    }
}

/// A list of these elements, of whatever types they are.
pub fn list(l: Vec<Tag>) -> Tag {
    let id = l.first().map_or(0, Tag::id);
    Tag::List(if l.iter().all(|e| e.id() == id) { id } else { 10 }, l)
}
