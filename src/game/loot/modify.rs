//! What the item modifiers (loot functions) do to a stack. Those that only count are in
//! `recount`, those about other modifiers in `apply_modifiers`.

use super::*;
use crate::data::items::COMPONENT_TYPES;
use crate::game::contents::Holds;
use crate::game::{block_data, component_format, recipe};

/// The sound a goat horn makes; "ponder" is what a horn has by itself.
pub fn set_horn(s: &mut ItemStack, instrument: &str) {
    s.put("instrument", Tag::String(full(instrument)));
}

fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

fn is(s: &ItemStack, item: &str) -> bool {
    !s.is_empty() && items::item(s.id).name == item
}

/// The same made of another item (`transmuteCopy`). Of nothing it makes nothing at all.
fn transmute(s: &mut ItemStack, item: &str) {
    *s = match items::item_id(item) {
        Some(id) if !s.is_empty() => ItemStack::with_patch(id, s.count, s.components.take().map(|c| *c)),
        _ => ItemStack::EMPTY,
    };
}

/// A component that is made of fields, as the item has it, to change it.
fn fields_of(s: &ItemStack, name: &str) -> Compound {
    s.whole(name).and_then(|t| t.as_compound().cloned()).unwrap_or_default()
}

fn list_of(t: Option<&Tag>) -> Vec<Tag> {
    t.and_then(Tag::as_list).unwrap_or_default().to_vec()
}

fn list(l: Vec<Tag>) -> Tag {
    Tag::List(l.first().map_or(0, Tag::id), l)
}

/// The values of a list in a modifier, each made a tag.
fn tags(v: &Value, one: impl Fn(&Value) -> Tag) -> Vec<Tag> {
    arr(v).iter().map(one).collect()
}

/// The ones that can be chosen (`HolderSet`): a #tag's, one, or a list.
fn choices(registry: &str, v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => registry_set(registry, s),
        v => arr(v).iter().filter_map(|s| s.as_str()).map(|s| strip(s).to_string()).collect(),
    }
}

/// What becomes of a list (`ListOperation`). One that would grow over `max` stays as it is, and
/// so does one that is to be changed after its end.
fn onto(f: &Value, old: Vec<Tag>, new: Vec<Tag>, max: usize) -> Vec<Tag> {
    let mode = f["mode"].as_str().unwrap_or("append");
    if mode == "replace_all" {
        return new;
    }
    let from = if mode == "append" { old.len() } else { f["offset"].as_u64().unwrap_or(0) as usize };
    let size = if mode == "replace_section" { f["size"].as_u64().map_or(new.len(), |n| n as usize) } else { 0 };
    if from > old.len() {
        log::error!("Cannot {} when offset is out of bounds", if mode == "insert" { "insert" } else { "replace" });
        return old;
    }
    let rest = &old[(from + size).min(old.len())..];
    if from + new.len() + rest.len() > max {
        log::error!("Contents overflow in section {}", if mode == "insert" { "insertion" } else if mode == "append" { "append" } else { "replacement" });
        return old;
    }
    [&old[..from], &new, rest].concat()
}

/// Apply one modifier to a stack. False drops the stack.
pub(super) fn modify(ty: &str, f: &Value, ctx: &Ctx, s: &mut ItemStack) -> bool {
    match ty {
        "discard" => return false,
        "set_item" => transmute(s, f["item"].as_str().unwrap_or("")),
        "set_damage" => {
            if s.is_damageable() {
                let max = s.max_damage() as f32;
                let have = if f["add"].as_bool() == Some(true) { 1.0 - s.damage() as f32 / max } else { 0.0 };
                let gone = 1.0 - (number(&f["damage"], ctx) + have).clamp(0.0, 1.0);
                s.set_damage((gone * max).floor() as u16);
            }
        }
        "set_components" => {
            if s.id != 0 {
                // (All of it or nothing: `applyComponentsAndValidate`.)
                let mut with = s.clone();
                with.apply_patch(component_format::patch_of(&f["components"]));
                if with.wrong().is_none() {
                    *s = with;
                }
            }
        }
        "copy_components" => copy_components(f, ctx, s),
        "copy_state" => copy_state(f, ctx, s),
        "copy_name" => {
            let name = match f["source"].as_str() {
                Some("block_entity") if ctx.block_entity.is_some() => name_of_block(ctx),
                Some(of) => ctx.world.and_then(|w| w.name_of(of)),
                None => None,
            };
            match name {
                Some(Some(name)) => s.put("custom_name", name),
                Some(None) => s.remove_component("custom_name"),
                None => {}
            }
        }
        "set_name" => {
            if !f["name"].is_null() {
                let target = if f["target"].as_str() == Some("item_name") { "item_name" } else { "custom_name" };
                s.put(target, filled_in(f, ctx, json_tag(&f["name"])));
            }
        }
        "set_lore" => {
            let lines = tags(&f["lore"], |l| filled_in(f, ctx, json_tag(l)));
            let old = list_of(s.whole("lore").as_deref());
            s.put("lore", list(onto(f, old, lines, 256)));
        }
        "set_custom_data" => {
            if let Tag::Compound(more) = json_tag(&f["tag"]) {
                let mut data = fields_of(s, "custom_data");
                crate::game::spawner::merge(&mut data, &more);
                set_custom_data(s, data);
            }
        }
        "copy_custom_data" => {
            if let Some(from) = ctx.world.and_then(|w| w.data(&f["source"])) {
                if let Some(data) = crate::game::sim::copy_data(fields_of(s, "custom_data"), &from, arr(&f["ops"])) {
                    set_custom_data(s, data);
                }
            }
        }
        "enchant_randomly" => enchant_randomly(f, ctx, s),
        "enchant_with_levels" => {
            // `EnchantmentHelper.enchantItem` with the options (all enchantments if none).
            let cost = int_range(&f["levels"], ctx);
            let pool = enchantment_set(&f["options"]);
            let drawn = ctx.random.draw(|rng| enchant::select(rng, s, cost, &pool));
            let chosen = drawn.unwrap_or_else(|| enchant::select(&mut enchant::JavaRandom::new(fastrand::i64(..)), s, cost, &pool));
            new_book(s);
            change_enchantments(s, |list| {
                for (id, lvl) in chosen {
                    enchant::upgrade(list, id, lvl);
                }
            });
            if f["include_additional_cost_component"].as_bool() == Some(true) && ctx.additional_cost && !s.is_empty() && cost > 0 {
                s.put("additional_trade_cost", Tag::Int(cost));
            }
        }
        "set_enchantments" => {
            if is(s, "book") {
                transmute(s, "enchanted_book");
            }
            let add = f["add"].as_bool() == Some(true);
            change_enchantments(s, |list| {
                for (k, v) in f["enchantments"].as_object().into_iter().flatten() {
                    let Some(e) = enchant::by_key(k) else { continue };
                    let have = if add { list.iter().find(|x| x.0 == e.id).map_or(0, |x| x.1) } else { 0 };
                    let lvl = have.wrapping_add(int_range(v, ctx)).clamp(0, 255);
                    match list.iter().position(|x| x.0 == e.id) {
                        Some(i) if lvl > 0 => list[i].1 = lvl,
                        Some(i) => {
                            list.remove(i);
                        }
                        None if lvl > 0 => list.push((e.id, lvl)),
                        None => {}
                    }
                }
            });
        }
        "set_attributes" => set_attributes(f, ctx, s),
        "set_contents" => {
            let Some(holds) = f["component"].as_str().and_then(Holds::named).filter(|_| !s.is_empty()) else { return true };
            let mut inside = Vec::new();
            for e in arr(&f["entries"]) {
                let mut cands = Vec::new();
                expand(e, ctx, &mut cands);
                cands.iter().for_each(|c| c.give(ctx, &mut |r| split_stack(r, true, &mut inside)));
            }
            holds.fill(s, inside);
        }
        "modify_contents" => {
            let Some(holds) = f["component"].as_str().and_then(Holds::named) else { return true };
            let Some(mut inside) = holds.items(s) else { return true };
            for i in inside.iter_mut().filter(|i| !i.is_empty()) {
                let r = apply_modifiers(&f["modifier"], ctx, Rolled::new(i.clone()));
                *i = r.stack.with_count(r.count.min(r.stack.max_stack() as i32) as u8);
            }
            holds.fill(s, inside);
        }
        "set_loot_table" => {
            if !s.is_empty() {
                let mut c = Compound::new();
                c.insert("loot_table", Tag::String(full(f["loot_table_id"].as_str().unwrap_or(""))));
                c.insert("seed", Tag::Long(f["seed"].as_i64().unwrap_or(0)));
                s.put("container_loot", Tag::Compound(c));
            }
        }
        "fill_player_head" => {
            if is(s, "player_head") {
                if let Some(p) = f["entity"].as_str().and_then(|of| ctx.world?.profile_of(of)) {
                    s.put("profile", p);
                }
            }
        }
        "set_banner_pattern" => {
            let new = list_of(Some(&json_tag(&f["patterns"])));
            let old = if f["append"].as_bool() == Some(true) { list_of(s.whole("banner_patterns").as_deref()) } else { Vec::new() };
            s.put("banner_patterns", list([old, new].concat()));
        }
        "set_fireworks" => {
            let mut c = fields_of(s, "fireworks");
            if let Some(n) = f["flight_duration"].as_i64() {
                c.insert("flight_duration", Tag::Int(n as i32));
            }
            change_list(&f["explosions"], &mut c, "explosions", 256, json_tag);
            s.put("fireworks", Tag::Compound(c));
        }
        "set_firework_explosion" => {
            let mut c = fields_of(s, "firework_explosion");
            if c.get("shape").is_none() {
                c.insert("shape", Tag::String("small_ball".into()));
            }
            for (field, to) in [("shape", "shape"), ("colors", "colors"), ("fade_colors", "fade_colors"), ("trail", "has_trail"), ("twinkle", "has_twinkle")] {
                if !f[field].is_null() {
                    c.insert(to, json_tag(&f[field]));
                }
            }
            s.put("firework_explosion", Tag::Compound(c));
        }
        "set_book_cover" => {
            let mut c = written_book(s);
            for k in ["title", "author", "generation"] {
                if !f[k].is_null() {
                    c.insert(k, json_tag(&f[k]));
                }
            }
            s.put("written_book_content", Tag::Compound(c));
        }
        "set_written_book_pages" => {
            let mut c = written_book(s);
            let new = list_of(Some(&json_tag(&f["pages"])));
            c.insert("pages", list(onto(f, list_of(c.get("pages")), new, usize::MAX)));
            // What is in them is filled in anew.
            c.remove("resolved");
            s.put("written_book_content", Tag::Compound(c));
        }
        "set_writable_book_pages" => {
            let mut c = fields_of(s, "writable_book_content");
            let new = list_of(Some(&json_tag(&f["pages"])));
            c.insert("pages", list(onto(f, list_of(c.get("pages")), new, 100)));
            s.put("writable_book_content", Tag::Compound(c));
        }
        "toggle_tooltips" => {
            let mut c = fields_of(s, "tooltip_display");
            let mut hidden = list_of(c.get("hidden_components"));
            if let Tag::Compound(toggles) = json_tag(&f["toggles"]) {
                for (name, shown) in toggles.0 {
                    let (name, shown) = (Tag::String(full(&name)), shown.as_i64() == Some(1));
                    if hidden.contains(&name) == shown {
                        if shown {
                            hidden.retain(|h| *h != name);
                        } else {
                            hidden.push(name);
                        }
                    }
                }
            }
            c.insert("hidden_components", list(hidden));
            s.put("tooltip_display", Tag::Compound(c));
        }
        "set_custom_model_data" => {
            let mut c = fields_of(s, "custom_model_data");
            change_list(&f["floats"], &mut c, "floats", usize::MAX, |v| Tag::Float(number(v, ctx)));
            change_list(&f["flags"], &mut c, "flags", usize::MAX, json_tag);
            change_list(&f["strings"], &mut c, "strings", usize::MAX, json_tag);
            change_list(&f["colors"], &mut c, "colors", usize::MAX, |v| Tag::Int(int_range(v, ctx)));
            s.put("custom_model_data", Tag::Compound(c));
        }
        "set_random_dyes" => {
            let n = int_range(&f["number_of_dyes"], ctx);
            if n > 0 {
                let dyes: Vec<u8> = (0..n).map(|_| ctx.random.below(16) as u8).collect();
                let current = match s.whole("dyed_color").as_deref() {
                    Some(Tag::Int(c)) => Some(*c as u32),
                    Some(Tag::Compound(c)) => c.int("rgb").map(|c| c as u32),
                    _ => None,
                };
                *s = s.with_count(s.count.min(1));
                s.put("dyed_color", Tag::Int(recipe::apply_dyes(current, &dyes) as i32));
            }
        }
        "set_potion" => set_potion(s, f["id"].as_str().unwrap_or("")),
        "set_random_potion" => {
            let options = match &f["options"] {
                Value::Null => items::POTION_TYPES.iter().map(|p| p.to_string()).collect(),
                v => choices("potion", v),
            };
            if !options.is_empty() {
                set_potion(s, &options[ctx.random.below(options.len())]);
            }
        }
        "set_stew_effect" => {
            let effects = arr(&f["effects"]);
            if is(s, "suspicious_stew") && !effects.is_empty() {
                let e = &effects[ctx.random.below(effects.len())];
                let id = full(e["type"].as_str().unwrap_or(""));
                let mut duration = int_range(&e["duration"], ctx);
                if !matches!(strip(&id), "instant_health" | "instant_damage" | "saturation") {
                    duration = duration.wrapping_mul(20);
                }
                let mut c = Compound::new();
                c.insert("id", Tag::String(id));
                c.insert("duration", Tag::Int(duration));
                let mut l = list_of(s.whole("suspicious_stew_effects").as_deref());
                l.push(Tag::Compound(c));
                s.put("suspicious_stew_effects", list(l));
            }
        }
        "set_ominous_bottle_amplifier" => s.put("ominous_bottle_amplifier", Tag::Int(int_range(&f["amplifier"], ctx).clamp(0, 4))),
        "set_instrument" => {
            let options = choices("instrument", &f["options"]);
            if !options.is_empty() {
                set_horn(s, &options[ctx.random.below(options.len())]);
            }
        }
        "furnace_smelt" => {
            // `SmeltItemFunction`: the smelting result, as many as went in (unless told not to).
            // Nothing stays raw, also where Looting makes something of it afterwards.
            if s.is_empty() {
                return true;
            }
            let recipes = recipe::recipes();
            let Some(r) = recipes.cooking(recipe::Station::Furnace, s) else { return true };
            if let recipe::Kind::Cooking { result, .. } = &recipes.get(r).kind {
                let per = if f["use_input_count"].as_bool() == Some(false) { 1 } else { s.count as u32 };
                let n = (per * result.count as u32).min(result.max_stack() as u32);
                *s = result.with_count(n as u8);
            }
        }
        // A new map centred on the nearest structure of the destination, with its marker
        // (`MapItemSavedData.addTargetDecoration`). When nothing is found the item stays as
        // it is, and chest tables drop it through `filtered`.
        "exploration_map" => {
            let (Some(origin), Some(explore), false) = (ctx.origin, ctx.explore, s.is_empty()) else { return true };
            let req = ExploreMap {
                destination: &f["destination"],
                zoom: f["zoom"].as_i64().unwrap_or(2).clamp(0, 4) as u8,
                radius: f["search_radius"].as_i64().unwrap_or(50) as i32,
                skip_known: f["skip_existing_chunks"].as_bool().unwrap_or(true),
                origin,
            };
            if let Some((map, at)) = explore(&req) {
                s.put("map_id", Tag::Int(map));
                let mut mark = Compound::new();
                mark.insert("type", Tag::String(full(f["decoration"].as_str().unwrap_or("mansion"))));
                mark.insert("x", Tag::Double(at[0] as f64));
                mark.insert("z", Tag::Double(at[2] as f64));
                mark.insert("rotation", Tag::Float(180.0));
                let mut marks = fields_of(s, "map_decorations");
                marks.insert("+", Tag::Compound(mark));
                s.put("map_decorations", Tag::Compound(marks));
            }
        }
        _ => {}
    }
    true
}

/// Change a list that is one field of a component (`ListOperation.StandAlone`), if asked to.
fn change_list(f: &Value, c: &mut Compound, field: &str, max: usize, one: impl Fn(&Value) -> Tag) {
    if f.is_object() {
        let new = tags(&f["values"], one);
        let old = list_of(c.get(field));
        c.insert(field, list(onto(f, old, new, max)));
    }
}

/// `CustomData.set`: no data is no component.
fn set_custom_data(s: &mut ItemStack, data: Compound) {
    if data.0.is_empty() {
        s.take_away("custom_data");
    } else {
        s.put("custom_data", Tag::Compound(data));
    }
}

/// `PotionContents.withPotion`: other contents (colour, custom effects) stay.
fn set_potion(s: &mut ItemStack, potion: &str) {
    let mut c = fields_of(s, "potion_contents");
    c.insert("potion", Tag::String(full(potion)));
    s.put("potion_contents", Tag::Compound(c));
}

/// What stands in a written book, or in an empty one (`WrittenBookContent.EMPTY`).
fn written_book(s: &ItemStack) -> Compound {
    match s.whole("written_book_content").as_deref() {
        Some(Tag::Compound(c)) => c.clone(),
        _ => {
            let mut c = Compound::new();
            c.insert("title", Tag::String(String::new()));
            c.insert("author", Tag::String(String::new()));
            c.insert("resolved", Tag::Byte(1));
            c
        }
    }
}

/// A text as the entity named with it sees it (`SetNameFunction.createResolver`).
fn filled_in(f: &Value, ctx: &Ctx, text: Tag) -> Tag {
    match (ctx.world, f["entity"].as_str()) {
        (Some(w), Some(of)) => w.fill_in(text, of),
        _ => text,
    }
}

/// `Nameable.getCustomName` of the block's data; None if it is none that can have a name.
fn name_of_block(ctx: &Ctx) -> Option<Option<Tag>> {
    let ty = crate::data::block_entities::of_block(blocks::registry().block_of(ctx.block_state?).name)?;
    let can = block_data::fields(ty).iter().any(|f| f.1 == "CustomName") && ty != "command_block";
    can.then(|| ctx.block_entity?.get("CustomName").cloned())
}

/// `CopyComponentsFunction`.
fn copy_components(f: &Value, ctx: &Ctx, s: &mut ItemStack) {
    let named = |k: &str| f[k].as_array().map(|l| l.iter().filter_map(|n| n.as_str()).map(strip).collect::<Vec<_>>());
    let (include, exclude) = (named("include"), named("exclude").unwrap_or_default());
    let from: Vec<(String, Tag)> = match f["source"].as_str().unwrap_or("") {
        "tool" => match ctx.tool {
            // With what its item comes with.
            Some(t) => COMPONENT_TYPES.iter().filter_map(|n| Some((n.to_string(), t.whole(n)?.into_owned()))).collect(),
            None => return,
        },
        "block_entity" => {
            let ty = ctx.block_state.and_then(|b| crate::data::block_entities::of_block(blocks::registry().block_of(b).name));
            let (Some(ty), Some(be)) = (ty, ctx.block_entity) else { return };
            block_data::collect(ty, be).0.into_iter().map(|(k, v)| (strip(&k).to_string(), v)).collect()
        }
        of => ctx.world.and_then(|w| w.components(of)).unwrap_or_default(),
    };
    for (name, v) in from {
        if include.as_ref().is_none_or(|l| l.contains(&name.as_str())) && !exclude.contains(&name.as_str()) {
            s.put(&name, v);
        }
    }
}

/// `CopyBlockState`: the properties the named block has too.
fn copy_state(f: &Value, ctx: &Ctx, s: &mut ItemStack) {
    let Some(state) = ctx.block_state else { return };
    let reg = blocks::registry();
    let values = |b: &blocks::BlockDef, name: &str| b.props.iter().find(|p| p.name == name).map(|p| p.values.clone());
    let of = reg.block(f["block"].as_str().unwrap_or(""));
    let mut c = fields_of(s, "block_state");
    for name in arr(&f["properties"]).iter().filter_map(|p| p.as_str()) {
        if of.is_none_or(|of| values(of, name) == values(reg.block_of(state), name)) {
            if let Some(v) = reg.prop(state, name) {
                c.insert(name, Tag::String(v.to_string()));
            }
        }
    }
    s.put("block_state", Tag::Compound(c));
}

/// `SetAttributesFunction`.
fn set_attributes(f: &Value, ctx: &Ctx, s: &mut ItemStack) {
    let mut l = if f["replace"].as_bool() == Some(false) { list_of(s.whole("attribute_modifiers").as_deref()) } else { Vec::new() };
    for m in arr(&f["modifiers"]) {
        let slots = m["slot"].as_array().map_or(std::slice::from_ref(&m["slot"]), |l| l.as_slice());
        // (The dice are thrown for one slot as well.)
        let slot = slots[ctx.random.below(slots.len())].as_str().unwrap_or("any");
        let (attribute, id) = (full(m["attribute"].as_str().unwrap_or("")), full(m["id"].as_str().unwrap_or("")));
        // One with the same id for the same attribute makes way.
        l.retain(|e| !e.as_compound().is_some_and(|c| c.str("type") == Some(&attribute) && c.str("id") == Some(&id)));
        let mut c = Compound::new();
        c.insert("type", Tag::String(attribute));
        c.insert("id", Tag::String(id));
        c.insert("amount", Tag::Double(number(&m["amount"], ctx) as f64));
        c.insert("operation", Tag::String(m["operation"].as_str().unwrap_or("add_value").into()));
        c.insert("slot", Tag::String(slot.into()));
        l.push(Tag::Compound(c));
    }
    s.put("attribute_modifiers", list(l));
}

/// `EnchantmentHelper.updateEnchantments`: nothing happens to an item that cannot have any.
fn change_enchantments(s: &mut ItemStack, change: impl FnOnce(&mut Vec<(u16, i32)>)) {
    if s.is_empty() {
        return;
    }
    let comp = enchant::component_of(s);
    if s.whole(comp).is_some() {
        let mut list = enchant::read(s, comp);
        change(&mut list);
        enchant::write(s, comp, &list);
    }
}

/// `EnchantRandomlyFunction`: one enchantment from the options (only ones the item takes,
/// unless it is a book), at a random level.
fn enchant_randomly(f: &Value, ctx: &Ctx, s: &mut ItemStack) {
    let check = !is(s, "book") && f["only_compatible"].as_bool() != Some(false);
    let all = enchant::all();
    let pool: Vec<u16> = enchantment_set(&f["options"]).into_iter().filter(|&e| !check || all[e as usize].supports(s.enchants_as())).collect();
    if pool.is_empty() {
        return;
    }
    let e = &all[pool[ctx.random.below(pool.len())] as usize];
    let level = ctx.random.between(1, e.max_level as i32);
    new_book(s);
    change_enchantments(s, |list| enchant::upgrade(list, e.id, level));
    if f["include_additional_cost_component"].as_bool() == Some(true) && ctx.additional_cost {
        s.put("additional_trade_cost", Tag::Int(2 + ctx.random.below((5 + level * 10) as usize) as i32 + 3 * level));
    }
}

/// Books that are enchanted by chance make way for one new enchanted book.
fn new_book(s: &mut ItemStack) {
    if is(s, "book") {
        *s = ItemStack::new(items::item_id("enchanted_book").unwrap_or(0), 1);
    }
}

/// An enchantment holder set ("#tag", one id, or a list), or every enchantment.
fn enchantment_set(v: &Value) -> Vec<u16> {
    let one = |x: &str| -> Vec<u16> {
        match x.strip_prefix('#') {
            Some(t) => enchant::tag(strip(t)).to_vec(),
            None => enchant::by_key(x).map(|e| vec![e.id]).unwrap_or_default(),
        }
    };
    match v {
        Value::String(x) => one(x),
        Value::Array(l) => l.iter().filter_map(|x| x.as_str()).flat_map(one).collect(),
        _ => (0..enchant::all().len() as u16).collect(),
    }
}
