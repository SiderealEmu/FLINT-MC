//! How item components look on the wire of older versions, from 1.20.5 on, where stacks got
//! components. `java::older::items` picks the components a version has; here is how each of
//! them is written, as today's table has it or as it was then.

use super::*;
use crate::java::older::{V1_21_2, V1_21_4, V1_21_5, V1_21_6, V1_21_9, V26_1, V26_3, V26_4};

/// `TagKey.streamCodec`: a tag by its name; nothing else fits.
const TAG: W = By(
    |v, b, _| {
        b.str(&full(v.as_str()?.strip_prefix('#')?));
        Some(())
    },
    |r, _| Ok(Tag::String(format!("#{}", r.str(32767)?))),
);
/// Nothing.
const UNIT: W = By(|_, _, _| Some(()), |_, _| Ok(Tag::Compound(Compound::new())));

/// `EitherHolder`: a holder, or the entry's name alone.
macro_rules! either {
    ($reg:literal) => {
        By(
            |v, b, to| {
                b.bool(true);
                holder_to($reg, v, b, to)
            },
            |r, to| if r.bool()? { read(&Holder($reg), r, 0, to) } else { Ok(Tag::String(r.str(32767)?.to_string())) },
        )
    };
}

/// `EitherHolder` round a registry whose entries are never written in full.
macro_rules! either_entry {
    ($reg:literal) => {
        By(
            |v, b, to| {
                b.bool(true);
                b.var(number($reg, v.as_str()?, to)?);
                Some(())
            },
            |r, to| if r.bool()? { entry($reg, r.var()?, to) } else { Ok(Tag::String(r.str(32767)?.to_string())) },
        )
    };
}
/// What stands where a sound has to be and today's component has none.
const NO_SOUND: &str = "minecraft:intentionally_empty";

const ANIMATIONS: &[&str] = &["none", "eat", "drink", "block", "bow", "trident", "crossbow", "spyglass", "toot_horn", "brush", "bundle", "spear"];

const EFFECTS_26_2: W = List(&Typed(&[
    ("minecraft:apply_effects", &[("effects", List(&Effect), Must), ("probability", Float, D::Float(1.0))]),
    ("minecraft:remove_effects", &[("effects", Set("mob_effect"), Must)]),
    ("minecraft:clear_all_effects", &[]),
    ("minecraft:teleport_randomly", &[("diameter", Float, D::Float(16.0))]),
    ("minecraft:play_sound", &[("sound", Sound, Must)]),
]));

/// An entry of a registry in full, where that has changed.
pub(super) fn in_full(v: i32, reg: &str) -> Option<&'static W> {
    Some(match reg {
        // (Before 1.21.5 these name items and armour materials: only registered ones go out.)
        "trim_material" | "trim_pattern" if v < V1_21_5 => &UNWRITABLE,
        // `MaterialAssetGroup`: the end of the picture's name, and other ends for some armour.
        "trim_material" if v < V26_3 => &Rec(&[("palette_id", PALETTE, Must), ("description", Text, Must)]),
        "instrument" if v < V1_21_2 => &UNWRITABLE,
        "instrument" if v < V26_3 => &Rec(&[("sound_event", Sound, Must), ("use_duration", Float, Must), ("range", Float, Must), ("description", Text, Must)]),
        _ => return None,
    })
}

const UNWRITABLE: W = By(|_, _, _| None, |_, _| Err(DecodeError("an entry in full")));
const PALETTE: W = By(
    |v, b, _| {
        let id = strip(v.as_str()?);
        b.str(id.rsplit('/').next()?);
        b.var(0);
        Some(())
    },
    |r, _| {
        let end = r.str(32767)?.to_string();
        for _ in 0..count(r)? {
            (r.str(32767)?, r.str(32767)?);
        }
        Ok(Tag::String(format!("minecraft:trims/color_palettes/{end}")))
    },
);

/// The layouts of the components `item.rs` and `blockfx` write by hand today.
fn by_hand(name: &str) -> Option<&'static W> {
    Some(match name {
        "damage" | "max_damage" | "max_stack_size" | "repair_cost" | "map_id" | "map_post_processing" | "ominous_bottle_amplifier" => &Var,
        "unbreakable" | "glider" | "creative_slot_lock" | "waxed" | "hide_tooltip" | "hide_additional_tooltip" | "fire_resistant" => &UNIT,
        "intangible_projectile" | "custom_data" | "bucket_entity_data" => &Nbt,
        "enchantment_glint_override" => &Bool,
        "custom_name" | "item_name" => &Text,
        "lore" => &List(&Text),
        "map_color" => &Int,
        "dyed_color" => &By(
            |v, b, _| {
                b.i32_be(v.as_compound().map_or_else(|| v.as_i64(), |c| c.int("rgb"))? as i32);
                Some(())
            },
            |r, _| Ok(Tag::Int(r.i32_be()?)),
        ),
        "block_state" => &Strings,
        "item_model" => &Id,
        "rarity" => &Enum(&["common", "uncommon", "rare", "epic"]),
        "enchantments" | "stored_enchantments" => &By(write_levels, read_levels),
        "charged_projectiles" | "bundle_contents" => &By(
            |v, b, to| {
                let l: Vec<ItemStack> = v.as_list()?.iter().map(super::super::item::template_stack).filter(|s| !s.is_empty()).collect();
                b.var(l.len() as i32);
                l.iter().for_each(|s| template(s, b, to));
                Some(())
            },
            |r, to| read(&List(&Item), r, 0, to),
        ),
        "pot_decorations" => &By(write_sherds, read_sherds),
        "potion_contents" => &By(write_potion, read_potion),
        "potion_duration_scale" => &Float,
        "banner_patterns" => &By(write_layers, read_layers),
        "base_color" => &DYE,
        "suspicious_stew_effects" => &By(write_stew, |r, to| read(&List(&Rec(&[("id", Reg("mob_effect"), Must), ("duration", Var, Must)])), r, 0, to)),
        "tooltip_display" => &By(write_display, read_display),
        "sign_text_front" | "sign_text_back" => &By(write_sign, |r, _| crate::game::blockfx::components::decode("sign_text_front", r)),
        "jukebox_playable" => &Holder("jukebox_song"),
        "writable_book_content" => &By(
            |v, b, _| crate::game::blockfx::components::encode("writable_book_content", v, b).then_some(()),
            |r, _| crate::game::blockfx::components::decode("writable_book_content", r),
        ),
        "written_book_content" => &By(write_book, read_book),
        _ => return None,
    })
}

/// The layout of a component in a version, by the name it had there.
fn layout_then(v: i32, name: &str) -> Option<&'static W> {
    let earlier: Option<&'static W> = match name {
        "consumable" if v < V26_4 => Some(if v < V26_3 {
            &Rec(&[
                ("consume_seconds", Float, D::Float(1.6)),
                ("animation", Enum(ANIMATIONS), D::Name("eat")),
                ("sound", Sound, D::Name(NO_SOUND)),
                ("has_consume_particles", Bool, D::Bool(true)),
                ("on_consume_effects", EFFECTS_26_2, Empty),
            ])
        } else {
            &Rec(&[
                ("consume_seconds", Float, D::Float(1.6)),
                ("animation", Enum(ANIMATIONS), D::Name("eat")),
                ("sound", Sound, D::Name(NO_SOUND)),
                ("has_consume_particles", Bool, D::Bool(true)),
                ("on_consume_effects", EFFECTS, Empty),
            ])
        }),
        "death_protection" if v < V26_3 => Some(&Rec(&[("death_effects", EFFECTS_26_2, Empty)])),
        "equippable" if v < V26_4 => Some(equippable_then(v)),
        "swing_animation" => Some(&SWING),
        "damage_resistant" if v < V26_1 => Some(&Rec(&[("types", TAG, Must)])),
        "provides_banner_patterns" if v < V26_1 => Some(&TAG),
        "blocks_attacks" if v < V26_1 => Some(&Rec(&[
            ("block_delay_seconds", Float, D::Float(0.0)),
            ("disable_cooldown_scale", Float, D::Float(1.0)),
            (
                "damage_reductions",
                List(&Rec(&[("horizontal_blocking_angle", Float, D::Float(90.0)), ("type", DAMAGE, May), ("base", Float, Must), ("factor", Float, Must)])),
                D::Tag(all_from_the_front),
            ),
            ("item_damage", Rec(&[("threshold", Float, Must), ("base", Float, Must), ("factor", Float, Must)]), D::Tag(one_for_one)),
            ("bypassed_by", TAG, May),
            ("block_sound", Sound, May),
            ("disabled_sound", Sound, May),
        ])),
        "jukebox_playable" if v < V26_1 => Some(&either!("jukebox_song")),
        "provides_trim_material" if v < V26_1 => Some(&either!("trim_material")),
        // (Only 1.21.5 to 1.21.11 took an instrument by its name alone.)
        "instrument" if (V1_21_5..V26_1).contains(&v) => Some(&either!("instrument")),
        "damage_type" if v < V26_1 => Some(&either_entry!("damage_type")),
        "chicken/variant" if v < V26_1 => Some(&either_entry!("chicken_variant")),
        "zombie_nautilus/variant" if v < V26_1 => Some(&either_entry!("zombie_nautilus_variant")),
        "profile" if v < V1_21_9 => Some(&By(write_owner, read_owner)),
        "entity_data" | "block_entity_data" if v < V1_21_9 => Some(&By(
            |v, b, to| {
                crate::nbt::write_network(&older::items::data_then(to?, v)?, b);
                Some(())
            },
            |r, _| super::super::item::read_nbt(r),
        )),
        "bees" if v < V1_21_9 => Some(&List(&Rec(&[("entity_data", Nbt, Must), ("ticks_in_hive", Var, Must), ("min_ticks_in_hive", Var, Must)]))),
        "attribute_modifiers" if v < V1_21_6 => Some(if v < older::V1_21 {
            &List(&By(write_modifier_with_uuid, read_modifier_with_uuid))
        } else {
            &List(&Rec(&[
                ("type", Reg("attribute"), Must),
                ("id", Id, Must),
                ("amount", Double, Must),
                ("operation", Enum(&["add_value", "add_multiplied_base", "add_multiplied_total"]), Must),
                ("slot", Enum(&["any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body"]), D::Name("any")),
            ]))
        }),
        "tool" if v < V1_21_5 => Some(&Rec(&[
            ("rules", List(&Rec(&[("blocks", Set("block"), Must), ("speed", Float, May), ("correct_for_drops", Bool, May)])), Must),
            ("default_mining_speed", Float, D::Float(1.0)),
            ("damage_per_block", Var, D::Int(1)),
        ])),
        "can_place_on" | "can_break" if v < V1_21_5 => Some(&OneOrMore(&Rec(&[("blocks", Set("block"), May), ("state", States, May), ("nbt", Nbt, May)]))),
        "custom_model_data" if v < V1_21_4 => Some(&By(
            |v, b, _| {
                let n = match v {
                    Tag::Compound(c) => c.get("floats").and_then(elements)?.first()?.as_f64()? as i32,
                    t => t.as_i64()? as i32,
                };
                b.var(n);
                Some(())
            },
            |r, _| {
                let n = r.var()?;
                let mut c = Compound::new();
                c.insert("floats", Tag::List(5, vec![Tag::Float(n as f32)]));
                Ok(Tag::Compound(c))
            },
        )),
        "food" if v < V1_21_2 => Some(&By(write_food, read_food)),
        // What locks a container became an item to hold.
        "lock" if v < V1_21_2 => Some(&UNWRITABLE),
        _ => None,
    };
    earlier.or_else(|| by_hand(name)).or_else(|| layout(name))
}

const SLOTS: W = Named(&[("mainhand", 0), ("offhand", 5), ("feet", 1), ("legs", 2), ("chest", 3), ("head", 4), ("body", 6), ("saddle", 7)]);

fn equippable_then(v: i32) -> &'static W {
    if v < V1_21_5 {
        return &Rec(&[
            ("slot", SLOTS, Must),
            ("equip_sound", Sound, D::Name(NO_SOUND)),
            ("asset_id", Id, May),
            ("camera_overlay", Id, May),
            ("allowed_entities", Set("entity_type"), May),
            ("dispensable", Bool, D::Bool(true)),
            ("swappable", Bool, D::Bool(true)),
            ("damage_on_hurt", Bool, D::Bool(true)),
        ]);
    }
    if v < V1_21_6 {
        return &Rec(&[
            ("slot", SLOTS, Must),
            ("equip_sound", Sound, D::Name(NO_SOUND)),
            ("asset_id", Id, May),
            ("camera_overlay", Id, May),
            ("allowed_entities", Set("entity_type"), May),
            ("dispensable", Bool, D::Bool(true)),
            ("swappable", Bool, D::Bool(true)),
            ("damage_on_hurt", Bool, D::Bool(true)),
            ("equip_on_interact", Bool, D::Bool(false)),
        ]);
    }
    &Rec(&[
        ("slot", SLOTS, Must),
        ("equip_sound", Sound, D::Name(NO_SOUND)),
        ("asset_id", Id, May),
        ("camera_overlay", Id, May),
        ("allowed_entities", Set("entity_type"), May),
        ("dispensable", Bool, D::Bool(true)),
        ("swappable", Bool, D::Bool(true)),
        ("damage_on_hurt", Bool, D::Bool(true)),
        ("equip_on_interact", Bool, D::Bool(false)),
        ("can_be_sheared", Bool, D::Bool(false)),
        ("shearing_sound", Sound, D::Name(NO_SOUND)),
    ])
}

/// Write a component's value as a version has it; false (and nothing written) when it cannot
/// be said there.
pub fn encode(t: &'static Tables, name: &str, v: &Tag, b: &mut Vec<u8>) -> bool {
    let start = b.len();
    let ok = layout_then(t.protocol, name).is_some_and(|w| write(w, v, b, Some(t)).is_some());
    if !ok {
        b.truncate(start);
    }
    ok
}

pub fn decode(t: &'static Tables, name: &str, r: &mut Reader) -> DResult<Tag> {
    read(layout_then(t.protocol, name).ok_or(DecodeError("unknown component"))?, r, 0, Some(t))
}

fn write_levels(v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    let c = v.as_compound()?;
    let levels = c.compound("levels").unwrap_or(c);
    let l: Vec<(i32, i64)> = levels.0.iter().filter_map(|(k, v)| Some((number("enchantment", k, to)?, v.as_i64()?))).collect();
    b.var(l.len() as i32);
    for (id, level) in l {
        b.var(id);
        b.var(level.clamp(1, 255) as i32);
    }
    Some(())
}

fn read_levels(r: &mut Reader, to: To) -> DResult<Tag> {
    let mut c = Compound::new();
    for _ in 0..count(r)? {
        let Tag::String(name) = entry("enchantment", r.var()?, to)? else { continue };
        c.insert(name, Tag::Int(r.var()?.clamp(1, 255)));
    }
    Ok(Tag::Compound(c))
}

const SIDES: [&str; 4] = ["back", "left", "right", "front"];

/// The four sides of a pot: with their items in full, or before 26.3 their items' numbers.
fn write_sherds(v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    let c = v.as_compound()?;
    let whole = to.is_none_or(|t| t.protocol >= V26_3);
    if !whole {
        b.var(4);
    }
    for side in SIDES {
        let s = c.get(side).map(super::super::item::template_stack).filter(|s| !s.is_empty());
        if whole {
            b.bool(s.is_some());
            if let Some(s) = &s {
                template(s, b, to);
            }
        } else {
            b.var(number("item", s.map_or("brick", |s| items::item(s.id).name), to)?);
        }
    }
    Some(())
}

fn read_sherds(r: &mut Reader, to: To) -> DResult<Tag> {
    let mut c = Compound::new();
    if to.is_none_or(|t| t.protocol >= V26_3) {
        for side in SIDES {
            if r.bool()? {
                c.insert(side, read_template(r, to)?);
            }
        }
    } else {
        for i in 0..count(r)? {
            let item = entry("item", r.var()?, to)?;
            if i < 4 && item.as_str() != Some("minecraft:brick") {
                let mut t = Compound::new();
                t.insert("id", item);
                c.insert(SIDES[i], Tag::Compound(t));
            }
        }
    }
    Ok(Tag::Compound(c))
}

fn write_potion(v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    let empty = Compound::new();
    let (potion, c) = match v {
        Tag::String(p) => (Some(p.as_str()), &empty),
        Tag::Compound(c) => (c.str("potion"), c),
        _ => return None,
    };
    let potion = potion.and_then(|p| number("potion", p, to));
    b.bool(potion.is_some());
    if let Some(id) = potion {
        b.var(id);
    }
    let color = c.int("custom_color");
    b.bool(color.is_some());
    if let Some(rgb) = color {
        b.i32_be(rgb as i32);
    }
    let effects: Vec<&Tag> =
        c.list("custom_effects").unwrap_or(&[]).iter().filter(|e| e.as_compound().and_then(|e| number("mob_effect", e.str("id")?, to)).is_some()).collect();
    b.var(effects.len() as i32);
    for e in effects {
        write(&Effect, e, b, to)?;
    }
    if to.is_none_or(|t| t.protocol >= V1_21_2) {
        let name = c.str("custom_name");
        b.bool(name.is_some());
        if let Some(n) = name {
            b.str(n);
        }
    }
    Some(())
}

fn read_potion(r: &mut Reader, to: To) -> DResult<Tag> {
    let mut c = Compound::new();
    if r.bool()? {
        c.insert("potion", entry("potion", r.var()?, to)?);
    }
    if r.bool()? {
        c.insert("custom_color", Tag::Int(r.i32_be()?));
    }
    let effects = read(&List(&Effect), r, 0, to)?;
    if !is_empty(&effects) {
        c.insert("custom_effects", effects);
    }
    if to.is_none_or(|t| t.protocol >= V1_21_2) && r.bool()? {
        c.insert("custom_name", Tag::String(r.str(32767)?.to_string()));
    }
    Ok(Tag::Compound(c))
}

fn write_layers(v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    let names = crate::game::banner::patterns();
    let l: Vec<(i32, u8)> = crate::game::banner::layers(Some(v)).into_iter().filter_map(|(p, d)| Some((number("banner_pattern", names.get(p as usize)?, to)?, d))).collect();
    b.var(l.len() as i32);
    for (p, d) in l {
        b.var(p + 1);
        b.var(d as i32);
    }
    Some(())
}

fn read_layers(r: &mut Reader, to: To) -> DResult<Tag> {
    let mut l = Vec::new();
    for _ in 0..count(r)? {
        let p = entry("banner_pattern", r.var()? - 1, to)?;
        let p = p.as_str().and_then(crate::game::banner::pattern_id).ok_or(DecodeError("bad banner pattern"))?;
        l.push((p, u8::try_from(r.var()?).ok().filter(|&d| d < 16).ok_or(DecodeError("bad dye"))?));
    }
    Ok(crate::game::banner::layers_tag(&l))
}

fn write_stew(v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    let l: Vec<(i32, i32)> = v
        .as_list()?
        .iter()
        .filter_map(|e| {
            let e = e.as_compound()?;
            Some((number("mob_effect", e.str("id")?, to)?, e.int("duration").unwrap_or(160) as i32))
        })
        .collect();
    b.var(l.len() as i32);
    for (id, duration) in l {
        b.var(id);
        b.var(duration);
    }
    Some(())
}

/// `TooltipDisplay`: whether the lines are apart (from 26.4 on), whether nothing is shown, and
/// the components that are not.
fn write_display(v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    let c = v.as_compound()?;
    let t = to?;
    if t.protocol >= V26_4 {
        b.bool(c.bool("split_lines").unwrap_or(true));
    }
    b.bool(c.flag("hide_tooltip"));
    let hidden: Vec<i32> = c
        .list("hidden_components")
        .unwrap_or(&[])
        .iter()
        .filter_map(|n| t.number("data_component_type", super::super::item::component_id(strip(n.as_str()?))? as i32))
        .collect();
    b.var(hidden.len() as i32);
    hidden.into_iter().for_each(|n| b.var(n));
    Some(())
}

fn read_display(r: &mut Reader, to: To) -> DResult<Tag> {
    let t = to.ok_or(DecodeError("tooltip display"))?;
    let mut c = Compound::new();
    if t.protocol >= V26_4 && !r.bool()? {
        c.insert("split_lines", Tag::Byte(0));
    }
    if r.bool()? {
        c.insert("hide_tooltip", Tag::Byte(1));
    }
    let mut hidden = Vec::new();
    for _ in 0..count(r)? {
        if let Some(name) = t.our_number("data_component_type", r.var()?).and_then(super::super::item::component_name) {
            hidden.push(Tag::String(format!("minecraft:{name}")));
        }
    }
    if !hidden.is_empty() {
        c.insert("hidden_components", Tag::List(8, hidden));
    }
    Ok(Tag::Compound(c))
}

fn write_sign(v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    let mut v = v.clone();
    if let (Tag::Compound(c), Some(t)) = (&mut v, to) {
        for k in ["messages", "filtered_messages"] {
            if let Some(Tag::List(_, l)) = c.get_mut(k) {
                l.iter_mut().for_each(|l| older::text::turn(t, l));
            }
        }
    }
    crate::game::blockfx::components::encode("sign_text_front", &v, b).then_some(())
}

fn write_book(v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    let mut v = v.clone();
    if let (Tag::Compound(c), Some(t)) = (&mut v, to) {
        if let Some(Tag::List(_, l)) = c.get_mut("pages") {
            for page in l {
                match page {
                    Tag::Compound(p) if p.get("raw").is_some() => {
                        for k in ["raw", "filtered"] {
                            if let Some(v) = p.get_mut(k) {
                                older::text::turn(t, v);
                            }
                        }
                    }
                    page => older::text::turn(t, page),
                }
            }
        }
    }
    crate::game::blockfx::components::encode("written_book_content", &v, b).then_some(())
}

fn read_book(r: &mut Reader, to: To) -> DResult<Tag> {
    let mut v = crate::game::blockfx::components::decode("written_book_content", r)?;
    if let (Tag::Compound(c), Some(t)) = (&mut v, to) {
        if let Some(Tag::List(_, l)) = c.get_mut("pages") {
            l.iter_mut().for_each(|p| older::text::back(t, p));
        }
    }
    Ok(v)
}

/// `ResolvableProfile` before 1.21.9: a name, an id and properties, all optional.
fn write_owner(v: &Tag, b: &mut Vec<u8>, _: To) -> Option<()> {
    let (name, id, properties) = match v {
        Tag::String(n) => (Some(n.as_str()), None, None),
        t => {
            let c = t.as_compound()?;
            (c.str("name"), c.get("id"), c.get("properties"))
        }
    };
    b.bool(name.is_some());
    if let Some(n) = name {
        b.str(n);
    }
    b.bool(id.is_some());
    if let Some(id) = id {
        write_uuid(id, b)?;
    }
    write_properties(properties, b)
}

fn read_owner(r: &mut Reader, _: To) -> DResult<Tag> {
    let mut c = Compound::new();
    if r.bool()? {
        c.insert("name", Tag::String(r.str(16)?.to_string()));
    }
    if r.bool()? {
        c.insert("id", Tag::IntArray((0..4).map(|_| r.i32_be()).collect::<DResult<_>>()?));
    }
    let mut l = Vec::new();
    for _ in 0..count(r)?.min(16) {
        let mut p = Compound::new();
        p.insert("name", Tag::String(r.str(64)?.to_string()));
        p.insert("value", Tag::String(r.str(32767)?.to_string()));
        if r.bool()? {
            p.insert("signature", Tag::String(r.str(1024)?.to_string()));
        }
        l.push(Tag::Compound(p));
    }
    if !l.is_empty() {
        c.insert("properties", Tag::List(10, l));
    }
    Ok(Tag::Compound(c))
}

fn write_modifier_with_uuid(v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    let c = v.as_compound()?;
    b.var(number("attribute", c.str("type")?, to)?);
    let id = full(c.str("id")?);
    b.bytes(&older::modifier_uuid(&id));
    b.str(&id);
    b.f64_be(c.float("amount")?);
    write(&Enum(&["add_value", "add_multiplied_base", "add_multiplied_total"]), c.get("operation")?, b, to)?;
    let slot = c.str("slot").unwrap_or("any");
    b.var(["any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body"].iter().position(|&s| s == slot)? as i32);
    Some(())
}

fn read_modifier_with_uuid(r: &mut Reader, to: To) -> DResult<Tag> {
    let mut c = Compound::new();
    c.insert("type", entry("attribute", r.var()?, to)?);
    let uuid = r.take(16)?;
    let name = r.str(32767)?;
    let id = older::modifier_id(uuid.try_into().unwrap(), name);
    c.insert("id", Tag::String(id));
    c.insert("amount", Tag::Double(r.f64_be()?));
    c.insert("operation", read(&Enum(&["add_value", "add_multiplied_base", "add_multiplied_total"]), r, 0, to)?);
    c.insert("slot", read(&Enum(&["any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body"]), r, 0, to)?);
    Ok(Tag::Compound(c))
}

/// Food before 1.21.2 also said how long it takes, what is left and what it does; today
/// that is the `consumable` component, which `older::items` puts beside it.
fn write_food(v: &Tag, b: &mut Vec<u8>, to: To) -> Option<()> {
    let c = v.as_compound()?;
    b.var(c.int("nutrition")? as i32);
    b.f32_be(c.float("saturation")? as f32);
    b.bool(c.flag("can_always_eat"));
    b.f32_be(c.float("eat_seconds").unwrap_or(1.6) as f32);
    if to?.protocol >= older::V1_21 {
        b.bool(false);
    }
    b.var(0);
    Some(())
}

fn read_food(r: &mut Reader, to: To) -> DResult<Tag> {
    let mut c = Compound::new();
    c.insert("nutrition", Tag::Int(r.var()?));
    c.insert("saturation", Tag::Float(r.f32_be()?));
    if r.bool()? {
        c.insert("can_always_eat", Tag::Byte(1));
    }
    r.f32_be()?;
    if to.is_some_and(|t| t.protocol >= older::V1_21) && r.bool()? {
        read_template(r, to)?;
    }
    for _ in 0..count(r)? {
        read(&Effect, r, 0, to)?;
        r.f32_be()?;
    }
    Ok(Tag::Compound(c))
}
