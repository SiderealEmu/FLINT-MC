//! Item stacks.
//!
//! A stack is a Java item id, a count and an optional component patch. The patch is kept in
//! vanilla's save format (the `components` compound of an item, with `!name` for removed
//! components), so items read from a world are written back unchanged, even components
//! Flint does not interpret. The Java network encoding is produced from that compound for
//! the components Flint knows how to encode; the rest stay on disk only.

use crate::data::items::{self, ItemInfo};
use crate::nbt::{Compound, Tag};
use crate::net::buf::{DResult, DecodeError, Put, Reader};
use super::damage::DamageKind;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemStack {
    pub id: u16,
    pub count: u8,
    pub components: Option<Box<Compound>>,
}

/// A component as vanilla writes it, where it can be read in a shorter form: a potion is
/// `{potion: id}`. (Two items stack only when their components are equal.)
pub fn full_form(name: &str, v: Tag) -> Tag {
    match (name, v) {
        ("potion_contents", Tag::String(id)) => {
            let mut c = Compound::new();
            c.insert("potion", Tag::String(if id.contains(':') { id } else { format!("minecraft:{id}") }));
            Tag::Compound(c)
        }
        (_, v) => v,
    }
}

/// Give the keys of `c` that lack a namespace Minecraft's (also after the `!` of a removal).
fn named(c: &mut Compound) {
    for (k, _) in c.0.iter_mut().filter(|(k, _)| !k.contains(':')) {
        let (not, name) = k.strip_prefix('!').map_or(("", k.as_str()), |n| ("!", n));
        *k = format!("{not}minecraft:{name}").into();
    }
}

impl ItemStack {
    pub const EMPTY: ItemStack = ItemStack { id: 0, count: 0, components: None };

    pub fn new(id: u16, count: u8) -> Self {
        if id == 0 || count == 0 { Self::EMPTY } else { ItemStack { id, count, components: None } }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.count == 0 || self.id == 0
    }

    /// What the item is and does. A plugin's food, tool or armour piece has facts of its
    /// own (`plugin::item_uses`); every other stack has its item's.
    #[inline]
    pub fn info(&self) -> &'static ItemInfo {
        if let Some(c) = crate::plugin::content::get()
            && self.id == c.carrier
            && let Some(u) = c.of(self).and_then(|it| it.uses.as_ref())
        {
            return u.info;
        }
        items::item(self.id)
    }

    /// The vanilla item it counts as where vanilla goes by what an item is (`#swords`,
    /// `#piglin_safe_armor`): itself, or the one a plugin's tool or armour piece works like. 0
    /// for a plugin's item that works like none.
    pub fn acts_as(&self) -> u16 {
        self.plugin_uses().map_or(self.id, |u| u.map_or(0, |u| u.acts_as))
    }

    /// The vanilla item whose enchantments it takes: itself, or the one a plugin says for its
    /// own (0: it takes none).
    pub fn enchants_as(&self) -> u16 {
        self.plugin_uses().map_or(self.id, |u| u.map_or(0, |u| u.enchants_as))
    }

    /// What a plugin's item does, if it is one.
    fn plugin_uses(&self) -> Option<Option<&'static crate::plugin::item_uses::Uses>> {
        let c = crate::plugin::content::get().filter(|c| c.carrier == self.id)?;
        c.of(self).map(|it| it.uses.as_ref())
    }

    /// Whether the two are the same item, whatever their components (`ItemStack.isSameItem`).
    /// Plugins' items have one number together.
    pub fn same_item(&self, other: &ItemStack) -> bool {
        use crate::plugin::content::item_id_of;
        self.id == other.id && item_id_of(self) == item_id_of(other)
    }

    /// One of the same item as it comes, without the components this one got since.
    pub fn plain(&self) -> ItemStack {
        match crate::plugin::content::get().and_then(|c| Some(c.stack(c.of(self)?, 1))) {
            Some(own) => own,
            None => ItemStack::new(self.id, 1),
        }
    }

    /// Whether an item tag (`#swords`, with or without the `#`) lists it. A plugin's item is in
    /// those that name it (`gems:ruby`) and in those of the vanilla one it works like.
    pub fn in_tag(&self, tag: &str) -> bool {
        let listed = |id: u16| items::tags().item(tag).is_some_and(|t| t.contains(id));
        match crate::plugin::content::item_id_of(self) {
            None => listed(self.id),
            Some(own) => {
                let t = tag.trim_start_matches('#');
                let named = if t.contains(':') { super::predicate::in_tag("item", t, own) } else { super::predicate::in_tag("item", &format!("minecraft:{t}"), own) };
                named || listed(self.acts_as())
            }
        }
    }

    /// Stack limit, honouring a `max_stack_size` override.
    pub fn max_stack(&self) -> u8 {
        self.int_component("max_stack_size").map_or(self.info().max_stack, |v| v.clamp(1, 99) as u8)
    }

    pub fn max_damage(&self) -> u16 {
        self.int_component("max_damage").map_or(self.info().max_damage, |v| v.clamp(0, 65535) as u16)
    }

    pub fn damage(&self) -> u16 {
        self.int_component("damage").unwrap_or(0).clamp(0, 65535) as u16
    }

    pub fn is_damageable(&self) -> bool {
        self.max_damage() > 0 && self.component("unbreakable").is_none()
    }

    pub fn set_damage(&mut self, d: u16) {
        if d == 0 {
            self.remove_component("damage");
        } else {
            self.set_component("damage", Tag::Int(d as i32));
        }
    }

    /// Same item and components (so the two can share a slot). The order components were
    /// set in does not count, as in vanilla: a client, a loot table and the server each
    /// list the same components in an order of their own.
    pub fn stacks_with(&self, other: &ItemStack) -> bool {
        self.id == other.id && self.components == other.components
    }

    /// Take up to `n` items off this stack.
    pub fn split(&mut self, n: u8) -> ItemStack {
        let n = n.min(self.count);
        let mut out = self.clone();
        out.count = n;
        self.count -= n;
        if self.count == 0 {
            *self = Self::EMPTY;
        }
        if n == 0 { Self::EMPTY } else { out }
    }

    pub fn with_count(&self, n: u8) -> ItemStack {
        if n == 0 || self.id == 0 {
            return Self::EMPTY;
        }
        let mut s = self.clone();
        s.count = n;
        s
    }

    pub fn shrink(&mut self, n: u8) {
        self.count = self.count.saturating_sub(n);
        if self.count == 0 {
            *self = Self::EMPTY;
        }
    }

    /// Whether it blocks attacks while it is used (`blocks_attacks`): a shield, or whatever
    /// a command made one.
    pub fn is_shield(&self) -> bool {
        !self.is_empty() && self.has("blocks_attacks", |i| i.blocks_attacks)
    }

    pub fn component(&self, name: &str) -> Option<&Tag> {
        let mine = |(k, _): &&(String, Tag)| k.strip_prefix("minecraft:") == Some(name);
        self.components.as_ref()?.0.iter().find(mine).map(|(_, v)| v)
    }

    fn int_component(&self, name: &str) -> Option<i64> {
        self.component(name)?.as_i64()
    }

    /// What the item has anyway is not written down (`PatchedDataComponentMap.set`), or a
    /// crafted rocket of one gunpowder would not stack with any other.
    pub fn set_component(&mut self, name: &str, v: Tag) {
        let v = full_form(name, v);
        let own = super::item_defaults::get(self.id, name).is_some_and(|d| *d == v);
        let c = self.components.get_or_insert_with(Default::default);
        c.remove(&format!("!minecraft:{name}"));
        if own {
            self.remove_component(name);
        } else {
            c.insert(format!("minecraft:{name}"), v);
        }
    }

    pub fn remove_component(&mut self, name: &str) {
        if let Some(c) = &mut self.components {
            c.remove(&format!("minecraft:{name}"));
            if c.0.is_empty() {
                self.components = None;
            }
        }
    }

    /// `ItemStack.getDamageSource`: the damage type of a blow with this in hand. What the
    /// stack says (`damage_type`, which spears have by default), else the item's own for this
    /// blow (a mace's smash), else what the attacker deals with anything.
    pub fn blow_kind(&self, item: Option<DamageKind>, attacker: DamageKind) -> DamageKind {
        let named = match self.component("damage_type") {
            Some(t) => t.as_str().and_then(DamageKind::by_name),
            None => {
                let removed = self.components.as_ref().is_some_and(|c| c.get("!minecraft:damage_type").is_some());
                (!removed && self.info().name.ends_with("_spear")).then_some(DamageKind::Spear)
            }
        };
        named.or(item).unwrap_or(attacker)
    }

    /// The level of a vanilla enchantment on this item for what it does: 0 when absent, and
    /// when the item does everything by the data packs' tables (enchant_fx.rs).
    pub fn enchantment(&self, name: &str) -> u8 {
        let level = self.enchantment_level(name);
        if level > 0 && super::enchant_fx::has_any(self) { 0 } else { level }
    }

    /// Enchantment level on this item (0 when absent), for loot and the like that go by the
    /// enchantment itself.
    pub fn enchantment_level(&self, name: &str) -> u8 {
        let Some(Tag::Compound(e)) = self.component("enchantments") else { return 0 };
        // 1.21.5+ stores the map directly; older saves wrap it in "levels".
        let levels = e.compound("levels").unwrap_or(e);
        levels.int(&format!("minecraft:{name}")).unwrap_or(0).clamp(0, 255) as u8
    }

    /// `ItemStack.canBeHurtBy` turned round: the stack's `damage_resistant` lists the kind. An
    /// item without the component on the stack has its default one (netherite: `#is_fire`)
    /// unless the stack removes it.
    pub fn resists(&self, kind: crate::game::DamageKind) -> bool {
        if let Some(c) = self.component("damage_resistant") {
            return matches!(c, Tag::Compound(c) if c.get("types").is_some_and(|t| kind.is_in(&crate::game::DamageKind::holder_set(t))));
        }
        let removed = self.components.as_ref().is_some_and(|c| c.get("!minecraft:damage_resistant").is_some());
        // (A nether star is the only item that resists something else by itself.)
        !removed && (self.info().fire_resistant && kind.is_fire() || self.info().name == "nether_star" && kind.is_explosion())
    }

    /// `EnchantmentHelper.hasTag`: whether one of its enchantments is in a tag.
    pub fn enchanted_with(&self, tag: &str) -> bool {
        let Some(Tag::Compound(e)) = self.component("enchantments") else { return false };
        let tag = super::enchant::tag(tag);
        e.compound("levels").unwrap_or(e).0.iter().any(|(k, _)| super::enchant::by_key(k).is_some_and(|e| tag.contains(&e.id)))
    }

    // ---------- save format ----------

    /// Vanilla's item compound: {id, count, components}.
    pub fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("id", Tag::String(format!("minecraft:{}", self.info().name)));
        c.insert("count", Tag::Int(self.count as i32));
        if let Some(comp) = &self.components {
            let mut comp = (**comp).clone();
            // Only lives on screens (vanilla does not save it).
            comp.remove("minecraft:map_post_processing");
            if !comp.0.is_empty() {
                c.insert("components", Tag::Compound(comp));
            }
        }
        c
    }

    /// Whether its saved form (`to_nbt`) has this in the field `name`, without making that form.
    pub fn shows(&self, name: &str, wanted: &Tag) -> bool {
        match (name, wanted) {
            _ if self.is_empty() => false,
            ("id", Tag::String(id)) => id.strip_prefix("minecraft:") == Some(self.info().name),
            ("count", Tag::Int(n)) => *n == self.count as i32,
            ("components", Tag::Compound(all)) => self.components.as_ref().is_some_and(|have| {
                let saved = |k: &str| k != "minecraft:map_post_processing";
                have.0.iter().any(|(k, _)| saved(k)) && all.0.iter().all(|(k, v)| saved(k) && have.get(k).is_some_and(|is| crate::nbt::has_all(v, is)))
            }),
            _ => false,
        }
    }

    /// The same as an `ItemStackTemplate`, for items inside of components: a count of one is
    /// left out.
    pub fn to_template(&self) -> Compound {
        let mut c = self.to_nbt();
        if self.count == 1 {
            c.remove("count");
        }
        c
    }

    pub fn from_nbt(c: &Compound) -> ItemStack {
        let Some(name) = c.str("id") else { return Self::EMPTY };
        // A plugin's own item can be named too (`gems:ruby_sword` in a mob's equipment); it
        // is saved as the vanilla item it is made of, with what makes it the plugin's.
        let own = || crate::plugin::content::get().and_then(|r| Some((r, r.item(name)?)));
        let (id, own) = match items::item_id(name) {
            Some(id) => (id, None),
            None => match own() {
                Some((r, item)) => (r.stack(item, 1).id, Some((r, item))),
                None => return Self::EMPTY,
            },
        };
        // (`orElse(1)`: a count that cannot be is one. "Count" was before 1.20.5: datafix/items.rs.)
        let count = c.whole("count").filter(|n| (1..=99).contains(n)).unwrap_or(1) as u8;
        let components = c.compound("components").filter(|c| !c.0.is_empty()).map(|c| {
            let mut c = Box::new(c.clone());
            // Ids typed without a namespace (`/summon`, `/data`) are Minecraft's own.
            named(&mut c);
            for (_, v) in c.0.iter_mut().filter(|(k, _)| k == "minecraft:enchantments" || k == "minecraft:stored_enchantments") {
                if let Tag::Compound(e) = v {
                    match e.0.iter_mut().find(|(k, _)| k == "levels") {
                        Some((_, Tag::Compound(l))) => named(l),
                        _ => named(e),
                    }
                }
            }
            for (k, v) in c.0.iter_mut().filter(|(k, _)| k == "minecraft:potion_contents") {
                *v = full_form(&k[10..], std::mem::replace(v, Tag::Byte(0)));
            }
            c
        });
        match own {
            // Air has no count (`ItemStack.isEmpty`): one left in a slot took up room.
            _ if count == 0 || id == 0 => Self::EMPTY,
            Some((r, item)) => {
                let mut stack = r.stack(item, count);
                stack.add_components(components.map(|c| *c).unwrap_or_default());
                stack
            }
            None => ItemStack { id, count, components },
        }
    }

    /// Put these components on the stack. What a plugin's item is marked with stays: other
    /// custom data joins it.
    pub fn add_components(&mut self, given: Compound) {
        use crate::plugin::content::MARK;
        let marked = matches!(self.component("custom_data"), Some(Tag::Compound(d)) if d.get(MARK).is_some());
        for (k, v) in given.0 {
            match v {
                Tag::Compound(data) if marked && k == "minecraft:custom_data" => {
                    if let Some(Tag::Compound(have)) = self.components.as_mut().and_then(|c| c.get_mut(&k)) {
                        for (dk, dv) in data.0.into_iter().filter(|(dk, _)| dk != MARK) {
                            have.insert(dk, dv);
                        }
                    }
                }
                v => self.components.get_or_insert_with(Default::default).insert(k, v),
            }
        }
    }

    // ---------- Java network format ----------

    /// `ItemStack.OPTIONAL_STREAM_CODEC`.
    pub fn write_java(&self, b: &mut Vec<u8>) {
        if self.is_empty() {
            b.var(0);
            return;
        }
        b.var(self.count as i32);
        b.var(self.id as i32);
        self.write_java_patch(b);
    }

    /// The same for a stack whose tooltip nobody sees (worn, held or lying about).
    pub fn write_java_plain(&self, b: &mut Vec<u8>) {
        if self.is_empty() {
            b.var(0);
            return;
        }
        b.var(self.count as i32);
        b.var(self.id as i32);
        self.write_java_own_patch(b);
    }

    /// `ItemStack.OPTIONAL_UNTRUSTED_STREAM_CODEC`: the way a client in creative mode says it,
    /// each component with its length.
    pub fn write_java_untrusted(&self, b: &mut Vec<u8>) {
        if self.is_empty() {
            b.var(0);
            return;
        }
        b.var(self.count as i32);
        b.var(self.id as i32);
        let (mut added, mut removed) = (Vec::new(), Vec::new());
        for (k, v) in self.components.iter().flat_map(|c| &c.0) {
            if let Some(id) = k.strip_prefix("!minecraft:").and_then(component_id) {
                removed.push(id);
            } else if let Some((name, id)) = k.strip_prefix("minecraft:").and_then(|n| Some((n, component_id(n)?))) {
                let mut body = Vec::new();
                if encode_component(name, v, &mut body) {
                    added.push((id, body));
                }
            }
        }
        b.var(added.len() as i32);
        b.var(removed.len() as i32);
        for (id, body) in added {
            b.var(id as i32);
            b.var(body.len() as i32);
            b.extend_from_slice(&body);
        }
        removed.into_iter().for_each(|id| b.var(id as i32));
    }

    /// `ItemStackTemplate.STREAM_CODEC` (advancement icons, pot sherds): the item first,
    /// then the count and the component patch.
    pub fn write_java_template(&self, b: &mut Vec<u8>) {
        b.var(self.id as i32);
        b.var(self.count.max(1) as i32);
        self.write_java_patch(b);
    }

    /// The components a plugin item's stacks have for Java clients only: they say what the
    /// item does and are not kept with the stack.
    fn plugin_components(&self) -> impl Iterator<Item = &'static (u16, Vec<u8>)> + use<> {
        let it = crate::plugin::content::get().filter(|c| self.id == c.carrier).and_then(|c| c.of(self));
        let uses = it.and_then(|it| it.uses.as_ref()).map_or(&[][..], |u| u.java());
        uses.iter().chain(it.into_iter().flat_map(|it| it.java.iter().chain(it.disc())))
    }

    /// `write_java_own_patch`, with the tooltip Bedrock would show where Java players get
    /// Bedrock's look.
    fn write_java_patch(&self, b: &mut Vec<u8>) {
        match crate::looks::tooltips().and_then(|damage| crate::looks::java::tooltip(self, damage)) {
            Some(tooltip) => {
                let mut shown = self.clone();
                let c = shown.components.get_or_insert_with(Default::default);
                for (name, v) in tooltip {
                    c.insert(format!("minecraft:{name}"), v);
                }
                shown.write_java_own_patch(b);
            }
            None => self.write_java_own_patch(b),
        }
    }

    /// `DataComponentPatch.STREAM_CODEC`: added components, then removed ones.
    fn write_java_own_patch(&self, b: &mut Vec<u8>) {
        let Some(comp) = &self.components else {
            b.var(0);
            b.var(0);
            return;
        };
        let mut added = Vec::new();
        let mut removed = Vec::new();
        // What a plugin's item is and does (food, a tool), as components a client knows.
        for (id, body) in self.plugin_components() {
            let name = component_name(*id as i32).unwrap_or("");
            if comp.get(&format!("minecraft:{name}")).is_none() && comp.get(&format!("!minecraft:{name}")).is_none() {
                added.push((*id, body.clone()));
            }
        }
        for (k, v) in &comp.0 {
            if let Some(name) = k.strip_prefix("!minecraft:") {
                if let Some(id) = component_id(name) {
                    removed.push(id);
                }
            } else if let Some(name) = k.strip_prefix("minecraft:") {
                let Some(id) = component_id(name) else { continue };
                let mut body = Vec::new();
                // (Under what a plugin says of its item comes what the stack itself says.)
                // Its name goes out for each game to show in its own language.
                let shown = match name {
                    "lore" => crate::plugin::traits::with_lines(self, v),
                    "item_name" => crate::plugin::content::get().and_then(|c| c.java_name(self, v)),
                    _ => None,
                };
                if encode_component(name, shown.as_ref().unwrap_or(v), &mut body) {
                    added.push((id, body));
                }
            }
        }
        b.var(added.len() as i32);
        b.var(removed.len() as i32);
        for (id, body) in added {
            b.var(id as i32);
            b.extend_from_slice(&body);
        }
        for id in removed {
            b.var(id as i32);
        }
    }

    /// Read a stack in `OPTIONAL_STREAM_CODEC` form. Components Flint cannot decode make the
    /// whole read fail, since this format has no lengths to skip them by.
    #[allow(dead_code)]
    pub fn read_java(r: &mut Reader) -> DResult<ItemStack> {
        Self::read_java_impl(r, false)
    }

    /// Read a stack in `OPTIONAL_UNTRUSTED_STREAM_CODEC` form (creative-mode slots), where
    /// every component value is length-prefixed; ones Flint cannot decode are dropped.
    pub fn read_java_untrusted(r: &mut Reader) -> DResult<ItemStack> {
        let mut s = Self::read_java_impl(r, true)?;
        // A plugin item comes back with what Flint tells clients about it: that is the
        // plugin's to say, not the stack's.
        crate::plugin::traits::without_lines(&mut s);
        if let Some(c) = crate::plugin::content::get() {
            c.without_java_name(&mut s);
        }
        for (id, body) in s.plugin_components() {
            let Some(name) = component_name(*id as i32) else { continue };
            let mut now = Vec::new();
            if s.component(name).is_some_and(|v| encode_component(name, v, &mut now)) && now == *body {
                s.remove_component(name);
            }
        }
        Ok(match crate::looks::tooltips() {
            Some(damage) => crate::looks::java::without_tooltip(s, damage),
            None => s,
        })
    }

    fn read_java_impl(r: &mut Reader, delimited: bool) -> DResult<ItemStack> {
        let count = r.var()?;
        if count <= 0 {
            return Ok(Self::EMPTY);
        }
        let id = r.var()?;
        Self::read_java_rest(r, delimited, id, count)
    }

    /// The rest of a stack once its item and count are read: the component patch.
    fn read_java_rest(r: &mut Reader, delimited: bool, id: i32, count: i32) -> DResult<ItemStack> {
        let _in = crate::nbt::in_stack()?;
        if id <= 0 || id as usize >= items::ITEMS.len() {
            return Err(DecodeError("bad item id"));
        }
        let added = r.var()?;
        let removed = r.var()?;
        if !(0..=64).contains(&added) || !(0..=64).contains(&removed) {
            return Err(DecodeError("too many components"));
        }
        let mut comp = Compound::new();
        for _ in 0..added {
            let t = r.var()?;
            if delimited {
                let len = r.var()?;
                if !(0..=1 << 21).contains(&len) {
                    return Err(DecodeError("bad component length"));
                }
                let body = r.take(len as usize)?;
                if let Some(name) = component_name(t) {
                    if let Ok(v) = decode_component(name, &mut Reader::new(body)) {
                        comp.insert(format!("minecraft:{name}"), v);
                    }
                }
                continue;
            }
            let name = component_name(t).ok_or(DecodeError("bad component type"))?;
            let v = decode_component(name, r)?;
            comp.insert(format!("minecraft:{name}"), v);
        }
        for _ in 0..removed {
            let t = r.var()?;
            let name = component_name(t).ok_or(DecodeError("bad component type"))?;
            comp.insert(format!("!minecraft:{name}"), Tag::Compound(Compound::new()));
        }
        if id == 0 {
            return Ok(Self::EMPTY);
        }
        Ok(ItemStack {
            id: id as u16,
            count: count.clamp(1, 99) as u8,
            components: (!comp.0.is_empty()).then(|| Box::new(comp)),
        })
    }
}

/// `DataComponentExactPredicate.STREAM_CODEC` (a trade's cost): the components a stack
/// must have exactly, as a list of typed values. Ones Flint cannot encode are left out.
pub(crate) fn write_java_exact(comp: Option<&Compound>, b: &mut Vec<u8>) {
    let mut out = Vec::new();
    for (k, v) in comp.map(|c| c.0.as_slice()).unwrap_or(&[]) {
        let Some(name) = k.strip_prefix("minecraft:") else { continue };
        let Some(id) = component_id(name) else { continue };
        let mut body = Vec::new();
        if encode_component(name, v, &mut body) {
            out.push((id, body));
        }
    }
    b.var(out.len() as i32);
    for (id, body) in out {
        b.var(id as i32);
        b.extend_from_slice(&body);
    }
}

pub(crate) fn component_id(name: &str) -> Option<u16> {
    items::COMPONENT_TYPES.iter().position(|&n| n == name).map(|i| i as u16)
}

pub(crate) fn component_name(id: i32) -> Option<&'static str> {
    items::COMPONENT_TYPES.get(usize::try_from(id).ok()?).copied()
}

fn enchantment_ids() -> &'static [&'static str] {
    static E: OnceLock<&'static [&'static str]> = OnceLock::new();
    E.get_or_init(|| crate::data::java_registry("enchantment"))
}

fn write_text(b: &mut Vec<u8>, v: &Tag) {
    crate::nbt::write_network(v, b);
}

fn write_enchantments(b: &mut Vec<u8>, v: &Tag) -> bool {
    let Tag::Compound(c) = v else { return false };
    let levels = c.compound("levels").unwrap_or(c);
    let ids = enchantment_ids();
    let list: Vec<(usize, i64)> = levels
        .0
        .iter()
        .filter_map(|(k, v)| Some((ids.iter().position(|&e| e == k.strip_prefix("minecraft:").unwrap_or(k))?, v.as_i64()?)))
        .collect();
    b.var(list.len() as i32);
    for (id, lvl) in list {
        b.var(id as i32);
        b.var(lvl.clamp(1, 255) as i32);
    }
    true
}

fn registry_id(table: &[&str], name: &str) -> Option<i32> {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    table.iter().position(|&e| e == n).map(|i| i as i32)
}

/// `MobEffectInstance.Details` (everything but the effect itself), from its saved form.
pub(super) fn write_effect_details(b: &mut Vec<u8>, c: &Compound, depth: u8) {
    let particles = c.bool("show_particles").unwrap_or(true);
    b.var(c.int("amplifier").unwrap_or(0) as u8 as i32);
    b.var(c.int("duration").unwrap_or(0) as i32);
    b.bool(c.flag("ambient"));
    b.bool(particles);
    b.bool(c.bool("show_icon").unwrap_or(particles));
    match c.compound("hidden_effect").filter(|_| depth < 8) {
        Some(h) => {
            b.bool(true);
            write_effect_details(b, h, depth + 1);
        }
        None => b.bool(false),
    }
}

pub(super) fn read_effect_details(r: &mut Reader, c: &mut Compound, depth: u8) -> DResult<()> {
    let (amplifier, duration, ambient, particles) = (r.var()?.clamp(0, 255) as u8 as i8, r.var()?, r.bool()?, r.bool()?);
    // (What is as usual is not in the saved form: `Effect::write`.)
    if amplifier != 0 {
        c.insert("amplifier", Tag::Byte(amplifier));
    }
    if duration != 0 {
        c.insert("duration", Tag::Int(duration));
    }
    if ambient {
        c.insert("ambient", Tag::Byte(1));
    }
    if !particles {
        c.insert("show_particles", Tag::Byte(0));
    }
    c.insert("show_icon", Tag::Byte(r.bool()? as i8));
    if r.bool()? {
        if depth >= 8 {
            return Err(DecodeError("hidden effects nest too deep"));
        }
        let mut h = Compound::new();
        read_effect_details(r, &mut h, depth + 1)?;
        c.insert("hidden_effect", Tag::Compound(h));
    }
    Ok(())
}

/// `PotionContents.STREAM_CODEC` from the saved form (a bare potion id, or
/// `{potion, custom_color, custom_effects, custom_name}`).
fn write_potion_contents(b: &mut Vec<u8>, v: &Tag) -> bool {
    let empty = Compound::new();
    let (potion, c) = match v {
        Tag::String(p) => (Some(p.as_str()), &empty),
        Tag::Compound(c) => (c.str("potion"), c),
        _ => return false,
    };
    match potion.and_then(|p| registry_id(items::POTION_TYPES, p)) {
        Some(id) => {
            b.bool(true);
            b.var(id);
        }
        None => b.bool(false),
    }
    match c.int("custom_color") {
        Some(rgb) => {
            b.bool(true);
            b.i32_be(rgb as i32);
        }
        None => b.bool(false),
    }
    let effects: Vec<(i32, &Compound)> = c
        .list("custom_effects")
        .unwrap_or(&[])
        .iter()
        .filter_map(|t| {
            let e = t.as_compound()?;
            Some((registry_id(items::MOB_EFFECTS, e.str("id")?)?, e))
        })
        .collect();
    b.var(effects.len() as i32);
    for (id, e) in effects {
        b.var(id);
        write_effect_details(b, e, 0);
    }
    match c.str("custom_name") {
        Some(n) => {
            b.bool(true);
            b.str(n);
        }
        None => b.bool(false),
    }
    true
}

fn read_potion_contents(r: &mut Reader) -> DResult<Tag> {
    let mut c = Compound::new();
    if r.bool()? {
        let id = r.var()?;
        let p = items::POTION_TYPES.get(id as usize).ok_or(DecodeError("bad potion"))?;
        c.insert("potion", Tag::String(format!("minecraft:{p}")));
    }
    if r.bool()? {
        c.insert("custom_color", Tag::Int(r.i32_be()?));
    }
    let n = r.var()?;
    if !(0..=64).contains(&n) {
        return Err(DecodeError("too many effects"));
    }
    if n > 0 {
        let mut list = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let id = r.var()?;
            let e = items::MOB_EFFECTS.get(id as usize).ok_or(DecodeError("bad effect"))?;
            let mut ec = Compound::new();
            ec.insert("id", Tag::String(format!("minecraft:{e}")));
            read_effect_details(r, &mut ec, 0)?;
            list.push(Tag::Compound(ec));
        }
        c.insert("custom_effects", Tag::List(10, list));
    }
    if r.bool()? {
        c.insert("custom_name", Tag::String(r.str(1024)?.to_string()));
    }
    // A plain potion saves as its bare id, like vanilla.
    if c.0.len() == 1 {
        if let Some(Tag::String(p)) = c.get("potion") {
            return Ok(Tag::String(p.clone()));
        }
    }
    Ok(Tag::Compound(c))
}

/// An item template inside a component: an item compound, or only the item's name.
pub(crate) fn template_stack(t: &Tag) -> ItemStack {
    match t {
        Tag::Compound(c) => ItemStack::from_nbt(c),
        Tag::String(id) => {
            let mut c = Compound::new();
            c.insert("id", Tag::String(id.clone()));
            ItemStack::from_nbt(&c)
        }
        _ => ItemStack::EMPTY,
    }
}

/// An item template off the wire, as components save it.
pub(crate) fn read_template(r: &mut Reader) -> DResult<Tag> {
    let id = r.var()?;
    let count = r.var()?;
    let stack = ItemStack::read_java_rest(r, false, id, count)?;
    let mut t = stack.to_nbt();
    if stack.count == 1 {
        t.remove("count");
    }
    Ok(Tag::Compound(t))
}

/// Encode one component's network value from its saved form. False when Flint does not
/// encode this component (it is then left out of the packet, not the item).
pub(crate) fn encode_component(name: &str, v: &Tag, b: &mut Vec<u8>) -> bool {
    match name {
        "damage" | "max_damage" | "max_stack_size" | "repair_cost" => {
            b.var(v.as_i64().unwrap_or(0).clamp(0, i32::MAX as i64) as i32);
            true
        }
        // A map's id, and what taking it from a cartography table will do (0 lock, 1 zoom out).
        "map_id" | "map_post_processing" => {
            b.var(v.as_i64().unwrap_or(0) as i32);
            true
        }
        "unbreakable" | "glider" | "creative_slot_lock" => true,
        // (The one unit without a stream codec of its own: it goes as it is saved.)
        "intangible_projectile" => {
            crate::nbt::write_network(&Tag::Compound(Compound::new()), b);
            true
        }
        "enchantment_glint_override" => {
            b.bool(v.as_i64().unwrap_or(0) != 0);
            true
        }
        "custom_name" | "item_name" => {
            write_text(b, v);
            true
        }
        "lore" => {
            let Tag::List(_, l) = v else { return false };
            b.var(l.len() as i32);
            for t in l {
                write_text(b, t);
            }
            true
        }
        "enchantments" | "stored_enchantments" => write_enchantments(b, v),
        "dyed_color" => {
            let rgb = match v {
                Tag::Compound(c) => c.int("rgb").unwrap_or(0),
                t => t.as_i64().unwrap_or(0),
            };
            b.i32_be(rgb as i32);
            true
        }
        "custom_data" | "bucket_entity_data" => {
            let Tag::Compound(_) = v else { return false };
            crate::nbt::write_network(v, b);
            true
        }
        // The block state properties the item places its block with.
        "block_state" => {
            let Tag::Compound(c) = v else { return false };
            let props: Vec<_> = c.0.iter().filter_map(|(k, v)| Some((k, v.as_str()?))).collect();
            b.var(props.len() as i32);
            for (k, v) in props {
                b.str(k);
                b.str(v);
            }
            true
        }
        // The model an item is drawn with (an identifier): how plugin items get their look.
        "item_model" => {
            let Some(id) = v.as_str() else { return false };
            b.str(id);
            true
        }
        "rarity" => {
            let r = ["common", "uncommon", "rare", "epic"].iter().position(|&x| Some(x) == v.as_str()).unwrap_or(0);
            b.var(r as i32);
            true
        }
        "tooltip_display" => {
            let Tag::Compound(c) = v else { return false };
            let flag = |k: &str, default: bool| c.int(k).map_or(default, |x| x != 0);
            b.bool(flag("split_lines", true));
            b.bool(flag("hide_tooltip", false));
            let hidden: Vec<i32> = match c.get("hidden_components") {
                Some(Tag::List(_, l)) => l
                    .iter()
                    .filter_map(|t| t.as_str())
                    .filter_map(|n| component_id(n.strip_prefix("minecraft:").unwrap_or(n)))
                    .map(|i| i as i32)
                    .collect(),
                _ => Vec::new(),
            };
            b.var(hidden.len() as i32);
            for id in hidden {
                b.var(id);
            }
            true
        }
        // Four optional item templates: back, left, right, front.
        "pot_decorations" => {
            let Tag::Compound(c) = v else { return false };
            for side in ["back", "left", "right", "front"] {
                let stack = match c.get(side) {
                    Some(Tag::Compound(t)) => ItemStack::from_nbt(t),
                    Some(Tag::String(id)) => {
                        let mut t = Compound::new();
                        t.insert("id", Tag::String(id.clone()));
                        ItemStack::from_nbt(&t)
                    }
                    _ => ItemStack::EMPTY,
                };
                b.bool(!stack.is_empty());
                if !stack.is_empty() {
                    stack.write_java_template(b);
                }
            }
            true
        }
        "potion_contents" => write_potion_contents(b, v),
        // A list of item templates (`ChargedProjectiles`, `BundleContents`).
        "charged_projectiles" | "bundle_contents" => {
            let Tag::List(_, l) = v else { return false };
            let stacks: Vec<ItemStack> = l.iter().map(template_stack).filter(|s| !s.is_empty()).collect();
            b.var(stacks.len() as i32);
            for s in &stacks {
                s.write_java_template(b);
            }
            true
        }
        "potion_duration_scale" => {
            b.f32_be(v.as_f64().unwrap_or(1.0) as f32);
            true
        }
        "banner_patterns" => {
            // Layers: pattern holder (registry id + 1) and dye colour id.
            let layers = super::banner::layers(Some(v));
            b.var(layers.len() as i32);
            for (p, d) in layers {
                b.var(p as i32 + 1);
                b.var(d as i32);
            }
            true
        }
        "base_color" => match v {
            Tag::String(c) => match super::banner::dye_id(c) {
                Some(d) => {
                    b.var(d as i32);
                    true
                }
                None => false,
            },
            _ => false,
        },
        "ominous_bottle_amplifier" => {
            b.var(v.as_i64().unwrap_or(0).clamp(0, 4) as i32);
            true
        }
        "suspicious_stew_effects" => {
            let Tag::List(_, l) = v else { return false };
            let effects: Vec<(i32, i32)> = l
                .iter()
                .filter_map(|t| {
                    let e = t.as_compound()?;
                    Some((registry_id(items::MOB_EFFECTS, e.str("id")?)?, e.int("duration").unwrap_or(160) as i32))
                })
                .collect();
            b.var(effects.len() as i32);
            for (id, d) in effects {
                b.var(id);
                b.var(d);
            }
            true
        }
        // The block-interaction features' components (sign text...), then the ones with a
        // fixed layout.
        _ => super::blockfx::components::encode(name, v, b) || super::wire::encode(name, v, b),
    }
}

pub(crate) fn decode_component(name: &str, r: &mut Reader) -> DResult<Tag> {
    Ok(match name {
        "tooltip_display" => {
            let mut c = Compound::new();
            let split = r.bool()?;
            let hide = r.bool()?;
            let n = r.var()?;
            if !(0..=256).contains(&n) {
                return Err(DecodeError("too many hidden components"));
            }
            let mut hidden = Vec::new();
            for _ in 0..n {
                let name = component_name(r.var()?).ok_or(DecodeError("bad component type"))?;
                hidden.push(Tag::String(format!("minecraft:{name}")));
            }
            if !split {
                c.insert("split_lines", Tag::Byte(0));
            }
            if hide {
                c.insert("hide_tooltip", Tag::Byte(1));
            }
            if !hidden.is_empty() {
                c.insert("hidden_components", Tag::List(8, hidden));
            }
            Tag::Compound(c)
        }
        "charged_projectiles" | "bundle_contents" => {
            let n = r.var()?;
            if !(0..=256).contains(&n) {
                return Err(DecodeError("too many items"));
            }
            let mut l = Vec::new();
            for _ in 0..n {
                l.push(read_template(r)?);
            }
            Tag::List(if l.is_empty() { 0 } else { 10 }, l)
        }
        "pot_decorations" => {
            let mut c = Compound::new();
            for side in ["back", "left", "right", "front"] {
                if r.bool()? {
                    c.insert(side, read_template(r)?);
                }
            }
            Tag::Compound(c)
        }
        "damage" | "max_damage" | "max_stack_size" | "repair_cost" | "map_id" => Tag::Int(r.var()?),
        "map_post_processing" => Tag::Int(r.var()?.clamp(0, 1)),
        "unbreakable" | "glider" | "creative_slot_lock" => Tag::Compound(Compound::new()),
        "intangible_projectile" => read_nbt(r)?,
        "enchantment_glint_override" => Tag::Byte(r.bool()? as i8),
        "custom_name" | "item_name" | "custom_data" | "bucket_entity_data" => read_nbt(r)?,
        "item_model" => Tag::String(r.str(32767)?.to_string()),
        "block_state" => {
            let n = r.var()?;
            if !(0..=256).contains(&n) {
                return Err(DecodeError("too many block properties"));
            }
            let mut c = Compound::new();
            for _ in 0..n {
                let k = r.str(32767)?.to_string();
                c.insert(k, Tag::String(r.str(32767)?.to_string()));
            }
            Tag::Compound(c)
        }
        "lore" => {
            let n = r.var()?;
            if !(0..=256).contains(&n) {
                return Err(DecodeError("lore too long"));
            }
            let mut l = Vec::with_capacity(n as usize);
            for _ in 0..n {
                l.push(read_nbt(r)?);
            }
            let et = l.first().map_or(8, |t| t.id());
            Tag::List(et, l)
        }
        "enchantments" | "stored_enchantments" => {
            let n = r.var()?;
            if !(0..=64).contains(&n) {
                return Err(DecodeError("too many enchantments"));
            }
            let ids = enchantment_ids();
            let mut c = Compound::new();
            for _ in 0..n {
                let id = r.var()?;
                let lvl = r.var()?;
                let e = ids.get(id as usize).ok_or(DecodeError("bad enchantment"))?;
                c.insert(crate::data::start_files::full(e), Tag::Int(lvl.clamp(1, 255)));
            }
            Tag::Compound(c)
        }
        "dyed_color" => Tag::Int(r.i32_be()?),
        "rarity" => Tag::String(["common", "uncommon", "rare", "epic"].get(r.var()? as usize).copied().unwrap_or("common").into()),
        "potion_contents" => full_form(name, read_potion_contents(r)?),
        "potion_duration_scale" => Tag::Float(r.f32_be()?),
        "banner_patterns" => {
            let n = r.var()?;
            if !(0..=64).contains(&n) {
                return Err(DecodeError("too many banner layers"));
            }
            let mut layers = Vec::with_capacity(n as usize);
            for _ in 0..n {
                let p = r.var()? - 1;
                let p = u16::try_from(p).ok().filter(|&p| (p as usize) < super::banner::patterns().len()).ok_or(DecodeError("inline banner pattern"))?;
                let d = u8::try_from(r.var()?).ok().filter(|&d| d < 16).ok_or(DecodeError("bad dye"))?;
                layers.push((p, d));
            }
            super::banner::layers_tag(&layers)
        }
        "base_color" => Tag::String(super::banner::DYES.get(r.var()? as usize).ok_or(DecodeError("bad dye"))?.to_string()),
        "ominous_bottle_amplifier" => Tag::Int(r.var()?.clamp(0, 4)),
        "suspicious_stew_effects" => {
            let n = r.var()?;
            if !(0..=64).contains(&n) {
                return Err(DecodeError("too many effects"));
            }
            let mut l = Vec::with_capacity(n as usize);
            for _ in 0..n {
                let id = r.var()?;
                let e = items::MOB_EFFECTS.get(id as usize).ok_or(DecodeError("bad effect"))?;
                let mut c = Compound::new();
                c.insert("id", Tag::String(format!("minecraft:{e}")));
                c.insert("duration", Tag::Int(r.var()?));
                l.push(Tag::Compound(c));
            }
            Tag::List(10, l)
        }
        _ if super::wire::knows(name) => super::wire::decode(name, r)?,
        _ => return super::blockfx::components::decode(name, r),
    })
}

pub(crate) fn read_nbt(r: &mut Reader) -> DResult<Tag> {
    let rest = r.buf;
    let (t, used) = crate::nbt::read_network(rest).map_err(|_| DecodeError("bad nbt"))?;
    r.skip(used)?;
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Items in items, as many deep as asked: read as far as bundles go, refused beyond.
    #[test]
    fn stacks_in_stacks_come_to_an_end() {
        let bundle = items::item_id("bundle").unwrap();
        let mut one = Vec::new();
        ItemStack::new(bundle, 1).write_java(&mut one);
        let id = (0..).find(|&i| component_name(i) == Some("minecraft:bundle_contents") || component_name(i) == Some("bundle_contents")).unwrap();
        let nested = move |levels: usize| {
            let mut b = Vec::new();
            for _ in 0..levels {
                b.uvar(1);
                b.uvar(bundle as u32);
                b.uvar(1); // one component, none removed
                b.uvar(0);
                b.uvar(id as u32);
                b.uvar(1); // one stack in it
            }
            b.extend_from_slice(&one);
            b
        };
        let reads = move |levels: usize| ItemStack::read_java(&mut Reader::new(&nested(levels))).is_ok();
        assert!(reads(0) && reads(1) && reads(16));
        assert!(!reads(40));
        // On a stack as small as the threads have that read packets.
        assert!(!std::thread::Builder::new().stack_size(1 << 20).spawn(move || reads(200_000)).unwrap().join().unwrap());
    }

    #[test]
    fn java_round_trip() {
        let sword = items::item_id("diamond_sword").unwrap();
        let mut s = ItemStack::new(sword, 1);
        s.set_damage(12);
        let mut e = Compound::new();
        e.insert("minecraft:sharpness", Tag::Int(3));
        s.set_component("enchantments", Tag::Compound(e));
        let mut b = Vec::new();
        s.write_java(&mut b);
        let back = ItemStack::read_java(&mut Reader::new(&b)).unwrap();
        assert_eq!(back.damage(), 12);
        assert_eq!(back.enchantment("sharpness"), 3);
        let nbt = back.to_nbt();
        assert_eq!(ItemStack::from_nbt(&nbt), back);
        let mut b = Vec::new();
        ItemStack::EMPTY.write_java(&mut b);
        assert_eq!(b, [0]);
        // Potions keep their potion (bare id) and custom effects across the wire.
        let mut pot = ItemStack::new(items::item_id("potion").unwrap(), 1);
        pot.set_component("potion_contents", Tag::String("minecraft:awkward".into()));
        let mut b = Vec::new();
        pot.write_java(&mut b);
        assert_eq!(ItemStack::read_java(&mut Reader::new(&b)).unwrap(), pot);
        let mut pc = Compound::new();
        pc.insert("potion", Tag::String("minecraft:swiftness".into()));
        pc.insert("custom_color", Tag::Int(0x123456));
        let mut eff = Compound::new();
        eff.insert("id", Tag::String("minecraft:speed".into()));
        eff.insert("amplifier", Tag::Byte(-56)); // 200
        eff.insert("duration", Tag::Int(600));
        eff.insert("show_particles", Tag::Byte(0));
        eff.insert("show_icon", Tag::Byte(1));
        pc.insert("custom_effects", Tag::List(10, vec![Tag::Compound(eff)]));
        pot.set_component("potion_contents", Tag::Compound(pc));
        let mut b = Vec::new();
        pot.write_java(&mut b);
        assert_eq!(ItemStack::read_java(&mut Reader::new(&b)).unwrap(), pot);
        // A hive with a bee inside.
        let mut hive = ItemStack::new(items::item_id("beehive").unwrap(), 1);
        let mut data = Compound::new();
        data.insert("id", Tag::String("minecraft:bee".into()));
        data.insert("Health", Tag::Float(7.0));
        let mut bee = Compound::new();
        bee.insert("entity_data", Tag::Compound(data));
        bee.insert("ticks_in_hive", Tag::Int(40));
        bee.insert("min_ticks_in_hive", Tag::Int(600));
        hive.set_component("bees", Tag::List(10, vec![Tag::Compound(bee)]));
        let mut state = Compound::new();
        state.insert("honey_level", Tag::String("5".into()));
        hive.set_component("block_state", Tag::Compound(state));
        let mut b = Vec::new();
        hive.write_java(&mut b);
        assert_eq!(ItemStack::read_java(&mut Reader::new(&b)).unwrap(), hive);
    }
}
