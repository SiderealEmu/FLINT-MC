//! What commands see of entities, and entity selectors matched against them (vanilla
//! `EntitySelector`). Entities are players, dropped items and experience orbs
//! (`Sim.entities`) and everything in the mob store (`Sim.mobs`).

use super::*;
use crate::command::selector::{AdvancementCheck, Filter, Order, Target, in_range};
use crate::nbt::{Compound, Tag};

/// An entity as commands see it.
#[derive(Clone, Debug)]
pub(in crate::game::sim) struct Ent {
    pub id: i32,
    pub uuid: Uuid,
    /// Entity type id with namespace.
    pub ty: &'static str,
    pub pos: [f64; 3],
    /// Yaw then pitch.
    pub rot: [f32; 2],
    pub width: f64,
    pub height: f64,
    pub eye: f64,
    pub alive: bool,
}

impl Ent {
    pub(super) fn intersects(&self, lo: [f64; 3], hi: [f64; 3]) -> bool {
        let w = self.width / 2.0;
        let (a, b) = ([self.pos[0] - w, self.pos[1], self.pos[2] - w], [self.pos[0] + w, self.pos[1] + self.height, self.pos[2] + w]);
        (0..3).all(|i| b[i] > lo[i] && a[i] < hi[i])
    }
    fn dist_sqr(&self, p: [f64; 3]) -> f64 {
        (0..3).map(|i| (self.pos[i] - p[i]).powi(2)).sum()
    }
}

pub(in crate::game::sim) fn uuid_ints(u: Uuid) -> Vec<i32> {
    let u = u.as_u128();
    vec![(u >> 96) as i32, (u >> 64) as i32, (u >> 32) as i32, u as i32]
}

/// A UUID from its four-int NBT form.
pub(in crate::game::sim) fn ints_uuid(a: &[i32]) -> Option<Uuid> {
    let [a, b, c, d] = <[i32; 4]>::try_from(a).ok()?;
    Some(Uuid::from_u128((a as u32 as u128) << 96 | (b as u32 as u128) << 64 | (c as u32 as u128) << 32 | d as u32 as u128))
}

/// Vanilla `NbtUtils.compareNbt` with partial lists: everything in `expected` is in `actual`.
pub(in crate::game::sim) fn nbt_matches(expected: &Tag, actual: &Tag) -> bool {
    match (expected, actual) {
        (Tag::Compound(e), Tag::Compound(a)) => e.0.iter().all(|(k, v)| a.get(k).is_some_and(|av| nbt_matches(v, av))),
        (Tag::List(_, e), Tag::List(_, a)) => {
            if e.is_empty() {
                a.is_empty()
            } else {
                e.iter().all(|ev| a.iter().any(|av| nbt_matches(ev, av)))
            }
        }
        _ => expected == actual,
    }
}

/// Whether an entity type is in an entity type tag (data pack `tags/entity_type`).
fn type_in_tag(tag: &str, ty: &str, depth: u8) -> bool {
    let path = crate::command::reader::short_id(tag);
    let Some(j) = crate::data::items::datapack_json(&format!("tags/entity_type/{path}")) else { return false };
    let Some(values) = j.get("values").and_then(|v| v.as_array()) else { return false };
    values.iter().any(|v| {
        let s = v.as_str().or_else(|| v.get("id").and_then(|i| i.as_str())).unwrap_or("");
        match s.strip_prefix('#') {
            Some(inner) => depth < 8 && type_in_tag(inner, ty, depth + 1),
            None => crate::command::reader::short_id(s) == crate::command::reader::short_id(ty),
        }
    })
}

/// An entity type's namespaced id ("minecraft:pig") from the mob registry.
pub(in crate::game::sim) fn mob_type_id(ty: u16) -> &'static str {
    static IDS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    let ids = IDS.get_or_init(|| crate::game::mob::types_gen::TYPES.iter().map(|t| &*Box::leak(format!("minecraft:{}", t.name).into_boxed_str())).collect());
    ids.get(ty as usize).copied().unwrap_or("minecraft:pig")
}

impl Sim {
    /// A live mob (not removed) by id.
    pub(in crate::game::sim) fn mob(&self, id: i32) -> Option<&crate::game::mob::Mob> {
        self.mobs.list.get(&id).map(|m| &**m).filter(|m| !m.removed)
    }

    pub(in crate::game::sim) fn mob_mut(&mut self, id: i32) -> Option<&mut crate::game::mob::Mob> {
        self.mobs.list.get_mut(&id).map(|m| &mut **m).filter(|m| !m.removed)
    }

    /// An entity id by UUID (players, items, orbs and mobs).
    pub(in crate::game::sim) fn ent_by_uuid(&self, u: Uuid) -> Option<i32> {
        if let Some(p) = self.players.all().find(|p| p.snap.uuid == u) {
            return Some(p.snap.id);
        }
        if let Some((id, _)) = self.entities.iter().find(|(_, e)| e.uuid == u) {
            return Some(*id);
        }
        self.mobs.list.values().find(|m| !m.removed && m.uuid == u).map(|m| m.id)
    }

    /// One entity by id.
    pub(in crate::game::sim) fn ent(&self, id: i32) -> Option<Ent> {
        if let Some(p) = self.players.get(&id) {
            let crouch = false;
            return Some(Ent {
                id,
                uuid: p.snap.uuid,
                ty: "minecraft:player",
                pos: [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z],
                rot: [p.snap.pos.yaw, p.snap.pos.pitch],
                width: 0.6,
                height: if crouch { 1.5 } else { 1.8 },
                eye: if crouch { 1.27 } else { 1.62 },
                alive: !p.dead,
            });
        }
        // Mobs killed this tick stay visible to the command that killed them (vanilla
        // keeps the entity object), but selectors no longer list them.
        if let Some(m) = self.mobs.list.get(&id) {
            return Some(Ent {
                id,
                uuid: m.uuid,
                ty: mob_type_id(m.ty),
                pos: m.pos,
                rot: [m.yaw, m.pitch],
                width: m.width(),
                height: m.height(),
                eye: m.eye_height(),
                alive: m.alive(),
            });
        }
        let e = self.entities.get(&id)?;
        let (ty, size) = match e.body {
            Body::Item { .. } => ("minecraft:item", ITEM_SIZE),
            Body::Xp { .. } => ("minecraft:experience_orb", ORB_SIZE),
            Body::Falling(_) => ("minecraft:falling_block", super::super::falling::SIZE),
            Body::Tnt(_) => ("minecraft:tnt", super::super::explosion::TNT_SIZE),
        };
        Some(Ent { id, uuid: e.uuid, ty, pos: e.pos, rot: e.rot, width: size, height: size, eye: size * 0.85, alive: true })
    }

    /// `ent` for an entity in any level (selectors may name entities in other levels).
    pub(in crate::game::sim) fn ent_anywhere(&mut self, id: i32) -> Option<Ent> {
        self.in_ent_level(id, |s| s.ent(id))
    }

    /// `ent_by_uuid` in every open level, the active one first.
    pub(in crate::game::sim) fn ent_by_uuid_anywhere(&mut self, u: Uuid) -> Option<i32> {
        if let Some(id) = self.ent_by_uuid(u) {
            return Some(id);
        }
        let back = self.dim();
        let mut hit = None;
        for d in self.open_levels() {
            self.enter(d);
            hit = self.ent_by_uuid(u);
            if hit.is_some() {
                break;
            }
        }
        self.enter(back);
        hit
    }

    /// `display_name` for an entity in any level.
    pub(in crate::game::sim) fn name_anywhere(&mut self, id: i32) -> Text {
        self.in_ent_level(id, |s| s.display_name(id))
    }

    /// Make entity `id`'s level the active one (commands acting on targets one by one call
    /// this before each, and go back to the source's level after).
    pub(in crate::game::sim) fn enter_ent(&mut self, id: i32) {
        if let Some(d) = self.ent_level(id) {
            self.enter(d);
        }
    }

    /// Every entity in the order it was added (ids are handed out in order, like
    /// vanilla's insertion-ordered entity lookup). `every_dim`: players of every dimension,
    /// not just the active one (selectors without a position, like vanilla's).
    pub(in crate::game::sim) fn all_ents(&self, every_dim: bool) -> Vec<Ent> {
        let mut ids: Vec<i32> = if every_dim { self.players.all_ids().copied().collect() } else { self.players.keys().copied().collect() };
        ids.extend(self.entities.keys().copied());
        ids.extend(self.mobs.list.iter().filter(|(_, m)| !m.removed).map(|(id, _)| *id));
        ids.sort_unstable();
        ids.into_iter().filter_map(|id| self.ent(id)).collect()
    }

    pub(in crate::game::sim) fn is_player(&self, id: i32) -> bool {
        self.players.contains_key(&id)
    }

    /// The player with this name (any case), if online.
    pub(in crate::game::sim) fn player_by_name(&self, name: &str) -> Option<i32> {
        self.players.all().find(|p| p.snap.name.eq_ignore_ascii_case(name)).map(|p| p.snap.id)
    }

    /// An entity's plain name (vanilla `getName().getString()`).
    pub(in crate::game::sim) fn ent_plain_name(&self, id: i32) -> String {
        if let Some(p) = self.players.get(&id) {
            return p.snap.name.to_string();
        }
        self.ent_name(id).to_plain()
    }

    /// An entity's name (vanilla `getName()`).
    fn ent_name(&self, id: i32) -> Text {
        if let Some(p) = self.players.get(&id) {
            return Text::plain(p.snap.name.to_string());
        }
        if let Some(m) = self.mobs.list.get(&id) {
            return mob_name(m);
        }
        match self.entities.get(&id).map(|e| &e.body) {
            // `ItemEntity.getName`: the stack's item name, which a custom name does not change.
            Some(Body::Item { stack, .. }) => plain_item_name(stack),
            Some(Body::Xp { .. }) => Text::key("entity.minecraft.experience_orb"),
            // `FallingBlockEntity.getTypeName`: "Falling <block>".
            Some(Body::Falling(f)) => {
                let r = registry();
                let name = r.block_of(f.state).name;
                Text::tr("entity.minecraft.falling_block_type", vec![Text::key(&format!("block.minecraft.{name}"))])
            }
            Some(Body::Tnt(_)) => Text::key("entity.minecraft.tnt"),
            None => Text::empty(),
        }
    }

    /// An entity's display name (vanilla `getDisplayName()`): team colours, hover, and for
    /// players a click that starts a private message.
    pub(in crate::game::sim) fn display_name(&self, id: i32) -> Text {
        let Some(e) = self.ent(id) else { return Text::empty() };
        let name = self.ent_name(id);
        let name = self.team_decorate(id, name);
        let mut hover = Compound::new();
        hover.insert("action", Tag::String("show_entity".into()));
        hover.insert("id", Tag::String(e.ty.into()));
        hover.insert("uuid", Tag::IntArray(uuid_ints(e.uuid)));
        hover.insert("name", self.ent_name(id).0);
        let mut c = name.into_compound();
        c.insert("hover_event", Tag::Compound(hover));
        let mut t = Text(Tag::Compound(c));
        if let Some(p) = self.players.get(&id) {
            t = t.suggest(&format!("/tell {} ", p.snap.name)).insertion(&p.snap.name);
        } else {
            t = t.insertion(&e.uuid.to_string());
        }
        t
    }

    /// `display_name` of a mob that may be out of the mob list (a flying projectile).
    pub(in crate::game::sim) fn mob_display_name(&self, m: &mob::Mob) -> Text {
        let name = mob_name(m);
        let mut hover = Compound::new();
        hover.insert("action", Tag::String("show_entity".into()));
        hover.insert("id", Tag::String(mob_type_id(m.ty).into()));
        hover.insert("uuid", Tag::IntArray(uuid_ints(m.uuid)));
        hover.insert("name", name.0.clone());
        let mut c = self.team_decorate_holder(&m.uuid.to_string(), name).into_compound();
        c.insert("hover_event", Tag::Compound(hover));
        Text(Tag::Compound(c)).insertion(&m.uuid.to_string())
    }

    /// A player's display name from the profile alone (joining and leaving players are not
    /// in the player list): the same as `display_name` gives a player.
    pub(in crate::game::sim) fn profile_display_name(&self, uuid: Uuid, name: &str) -> Text {
        let mut hover = Compound::new();
        hover.insert("action", Tag::String("show_entity".into()));
        hover.insert("id", Tag::String("minecraft:player".into()));
        hover.insert("uuid", Tag::IntArray(uuid_ints(uuid)));
        hover.insert("name", Text::plain(name).0);
        let mut c = self.team_decorate_holder(name, Text::plain(name)).into_compound();
        c.insert("hover_event", Tag::Compound(hover));
        Text(Tag::Compound(c)).suggest(&format!("/tell {name} ")).insertion(name)
    }

    /// Scoreboard tags (`/tag`, `Tags` in saves).
    pub(in crate::game::sim) fn ent_tags(&self, id: i32) -> Vec<String> {
        if let Some(m) = self.mob(id) {
            return m.tags.clone();
        }
        let list = match self.players.get(&id) {
            Some(p) => p.extra.get("Tags"),
            None => None,
        };
        match list {
            Some(Tag::List(_, v)) => v.iter().filter_map(|t| if let Tag::String(s) = t { Some(s.clone()) } else { None }).collect(),
            _ => self.cmd.entity_tags.get(&id).cloned().unwrap_or_default(),
        }
    }

    pub(in crate::game::sim) fn set_ent_tags(&mut self, id: i32, tags: Vec<String>) {
        if let Some(m) = self.mob_mut(id) {
            m.tags = tags;
            return;
        }
        if let Some(p) = self.players.get_mut(&id) {
            if tags.is_empty() {
                p.extra.remove("Tags");
            } else {
                let mut tags = tags;
                crate::nbt::java_set_order(&mut tags);
                p.extra.insert("Tags", Tag::List(8, tags.into_iter().map(Tag::String).collect()));
            }
        } else if tags.is_empty() {
            self.cmd.entity_tags.remove(&id);
        } else {
            self.cmd.entity_tags.insert(id, tags);
        }
    }

    /// An entity's saved data (what `/data get entity` and `nbt=` see).
    pub(in crate::game::sim) fn ent_nbt(&self, id: i32) -> Option<Compound> {
        if let Some(p) = self.players.get(&id) {
            let mut c = p.to_nbt();
            // `saveWithoutId`: a rider's saved place is its mount's, at its own height.
            if let Some(v) = p.vehicle.and_then(|v| self.mob(v)) {
                c.insert("Pos", Tag::List(6, [v.pos[0], p.snap.pos.y, v.pos[2]].iter().map(|&x| Tag::Double(x)).collect()));
            }
            return Some(c);
        }
        if self.mob(id).is_some() {
            return self.mob_nbt(id);
        }
        let e = self.entities.get(&id)?;
        let mut c = Compound::new();
        let ent = self.ent(id)?;
        c.insert("id", Tag::String(ent.ty.into()));
        c.insert("Pos", Tag::List(6, e.pos.iter().map(|&v| Tag::Double(v)).collect()));
        c.insert("Motion", Tag::List(6, e.vel.iter().map(|&v| Tag::Double(v)).collect()));
        c.insert("Rotation", Tag::List(5, vec![Tag::Float(e.rot[0]), Tag::Float(e.rot[1])]));
        c.insert("OnGround", Tag::Byte(e.on_ground as i8));
        c.insert("UUID", Tag::IntArray(uuid_ints(e.uuid)));
        c.insert("Air", Tag::Short(300));
        c.insert("Fire", Tag::Short(e.fire as i16));
        c.insert("fall_distance", Tag::Double(0.0));
        c.insert("Invulnerable", Tag::Byte(e.invulnerable as i8));
        c.insert("PortalCooldown", Tag::Int(e.portal.cooldown));
        if e.invulnerable_time > 0 {
            c.insert("invulnerable_time", Tag::Int(e.invulnerable_time));
        }
        if e.visual_fire {
            c.insert("HasVisualFire", Tag::Byte(1));
        }
        if e.no_gravity {
            c.insert("NoGravity", Tag::Byte(1));
        }
        match &e.body {
            Body::Item { stack, pickup_delay } => {
                c.insert("Age", Tag::Short(e.age.min(i16::MAX as u32) as i16));
                c.insert("Health", Tag::Short(e.health));
                c.insert("PickupDelay", Tag::Short(*pickup_delay as i16));
                c.insert("Item", Tag::Compound(stack.to_nbt()));
            }
            Body::Xp { value, count } => {
                c.insert("Age", Tag::Short(e.age.min(i16::MAX as u32) as i16));
                c.insert("Health", Tag::Short(e.health));
                c.insert("Value", Tag::Short(*value as i16));
                c.insert("Count", Tag::Int(*count as i32));
            }
            Body::Tnt(t) => {
                c.insert("fuse", Tag::Short(t.fuse as i16));
                c.insert("block_state", state_codec_tag(t.state));
                if t.power != 4.0 {
                    c.insert("explosion_power", Tag::Float(t.power));
                }
            }
            Body::Falling(f) => {
                c.insert("BlockState", state_codec_tag(f.state));
                c.insert("Time", Tag::Int(f.time));
                c.insert("DropItem", Tag::Byte(f.drop_item as i8));
                c.insert("HurtEntities", Tag::Byte(f.hurt.is_some() as i8));
                c.insert("FallHurtAmount", Tag::Float(f.hurt.map_or(0.0, |h| h.0)));
                c.insert("FallHurtMax", Tag::Int(f.hurt.map_or(40, |h| h.1)));
                c.insert("CancelDrop", Tag::Byte(f.cancel_drop as i8));
            }
        }
        let tags = self.ent_tags(id);
        if !tags.is_empty() {
            let mut tags = tags;
            crate::nbt::java_set_order(&mut tags);
            c.insert("Tags", Tag::List(8, tags.into_iter().map(Tag::String).collect()));
        }
        Some(c)
    }

    /// Entities a selector matches for this source (vanilla `findEntities`), sorted and
    /// limited. Never fails for finding nothing. Entity selectors without a position, box or
    /// distance (and UUIDs) look in every level, as vanilla's do: the ids may then name
    /// entities in other levels (`ent_level`, `in_ent_level`).
    pub(in crate::game::sim) fn select(&mut self, sel: &Selector, src: &Source) -> CResult<Vec<i32>> {
        // `@s`: the source entity, looked at in its own level.
        if sel.current && matches!(sel.target, Target::Selector(_)) {
            return match src.entity {
                Some(id) => self.in_ent_level(id, |s| s.select_here(sel, src)),
                None => Ok(Vec::new()),
            };
        }
        let every_level = match &sel.target {
            Target::Name(_) => false,
            Target::Uuid(_) => sel.include_entities,
            Target::Selector(_) => sel.include_entities && !sel.current && !world_limited(sel),
        };
        if !every_level || self.open_levels().len() < 2 {
            return self.select_here(sel, src);
        }
        // Each level's entities in turn, overworld first (vanilla `getAllLevels`).
        let back = self.dim();
        let mut found: Vec<Ent> = Vec::new();
        for d in self.open_levels() {
            self.enter(d);
            found.extend(self.matching_here(sel, src, false));
            if matches!(sel.target, Target::Uuid(_)) && !found.is_empty() {
                break;
            }
        }
        self.enter(back);
        if matches!(sel.target, Target::Uuid(_)) {
            return Ok(found.first().map(|e| e.id).into_iter().collect());
        }
        Ok(self.sort_and_limit(sel, sel_pos(sel, src), found))
    }

    /// `select` in the active level only (players come from every dimension unless the
    /// selector is limited to the source's world).
    pub(in crate::game::sim) fn select_here(&self, sel: &Selector, src: &Source) -> CResult<Vec<i32>> {
        match &sel.target {
            Target::Name(name) => return Ok(self.player_by_name(name).into_iter().collect()),
            Target::Uuid(_) => return Ok(self.matching_here(sel, src, true).into_iter().map(|e| e.id).collect()),
            Target::Selector(_) => {}
        }
        let pos = sel_pos(sel, src);
        if sel.current {
            let aabb = sel_aabb(sel, pos);
            let Some(id) = src.entity else { return Ok(Vec::new()) };
            let Some(e) = self.ent(id) else { return Ok(Vec::new()) };
            if !sel.include_entities && e.ty != "minecraft:player" {
                return Ok(Vec::new());
            }
            return Ok(if self.sel_matches(sel, &e, pos, aabb) { vec![id] } else { Vec::new() });
        }
        // Vanilla `isWorldLimited`: a position, box or distance keeps the selector to the
        // source's dimension; otherwise players come from every dimension.
        let hits = self.matching_here(sel, src, !world_limited(sel));
        Ok(self.sort_and_limit(sel, pos, hits))
    }

    /// The active level's entities this selector accepts (`every_dim`: players of every
    /// dimension too), in id order.
    fn matching_here(&self, sel: &Selector, src: &Source, every_dim: bool) -> Vec<Ent> {
        let kind_ok = |e: &Ent| sel.include_entities || e.ty == "minecraft:player";
        if let Target::Uuid(u) = &sel.target {
            return self.all_ents(every_dim).into_iter().filter(|e| e.uuid == *u && kind_ok(e)).take(1).collect();
        }
        let pos = sel_pos(sel, src);
        let aabb = sel_aabb(sel, pos);
        self.all_ents(every_dim).into_iter().filter(|e| kind_ok(e) && self.sel_matches(sel, e, pos, aabb)).collect()
    }

    fn sort_and_limit(&self, sel: &Selector, pos: [f64; 3], mut hits: Vec<Ent>) -> Vec<i32> {
        match sel.order {
            Order::Arbitrary => {}
            Order::Nearest => hits.sort_by(|a, b| a.dist_sqr(pos).total_cmp(&b.dist_sqr(pos))),
            Order::Furthest => hits.sort_by(|a, b| b.dist_sqr(pos).total_cmp(&a.dist_sqr(pos))),
            Order::Random => {
                for i in (1..hits.len()).rev() {
                    let j = fastrand::usize(..=i);
                    hits.swap(i, j);
                }
            }
        }
        hits.truncate(sel.max);
        hits.into_iter().map(|e| e.id).collect()
    }

    fn sel_matches(&self, sel: &Selector, e: &Ent, pos: [f64; 3], aabb: Option<([f64; 3], [f64; 3])>) -> bool {
        if sel.alive_only && !e.alive {
            return false;
        }
        if let Some(ty) = &sel.only_type {
            if crate::command::reader::short_id(ty) != crate::command::reader::short_id(e.ty) {
                return false;
            }
        }
        if let Some((lo, hi)) = aabb {
            if !e.intersects(lo, hi) {
                return false;
            }
        }
        if let Some((lo, hi)) = &sel.distance {
            let d = e.dist_sqr(pos);
            if lo.is_some_and(|l| d < l * l) || hi.is_some_and(|h| d > h * h) {
                return false;
            }
        }
        let player = self.players.get(&e.id);
        if let Some(range) = &sel.level {
            match player {
                Some(p) if in_range(range, p.xp_level as i64) => {}
                _ => return false,
            }
        }
        if let Some((lo, hi)) = &sel.rot_x {
            if !wrapped_in(*lo, *hi, wrap_degrees(e.rot[1])) {
                return false;
            }
        }
        if let Some((lo, hi)) = &sel.rot_y {
            if !wrapped_in(*lo, *hi, wrap_degrees(e.rot[0])) {
                return false;
            }
        }
        for f in &sel.filters {
            let ok = match f {
                Filter::Name(n, inv) => (self.ent_plain_name(e.id) == *n) != *inv,
                Filter::Gamemode(g, inv) => match player {
                    Some(p) => (p.gamemode == *g) != *inv,
                    None => false,
                },
                Filter::Team(team, inv) => {
                    let t = self.team_of(e.id);
                    let hit = if team.is_empty() { t.is_none() } else { t.as_deref() == Some(team.as_str()) };
                    hit != *inv
                }
                Filter::Type(ty, inv) => (crate::command::reader::short_id(ty) == crate::command::reader::short_id(e.ty)) != *inv,
                Filter::TypeTag(tag, inv) => type_in_tag(tag, e.ty, 0) != *inv,
                Filter::Tag(tag, inv) => {
                    let tags = self.ent_tags(e.id);
                    let hit = if tag.is_empty() { tags.is_empty() } else { tags.iter().any(|t| t == tag) };
                    hit != *inv
                }
                Filter::Nbt(c, inv) => {
                    let actual = self.ent_nbt(e.id).map(|mut n| {
                        if let Some(p) = player {
                            // Players also show their held item (vanilla adds SelectedItem).
                            let held = p.inv.held();
                            if !held.is_empty() {
                                n.insert("SelectedItem", Tag::Compound(held.to_nbt()));
                            }
                        }
                        Tag::Compound(n)
                    });
                    actual.is_some_and(|a| nbt_matches(&Tag::Compound(c.clone()), &a)) != *inv
                }
                Filter::Scores(list) => {
                    let holder = self.score_name(e.id);
                    list.iter().all(|(obj, range)| self.score_of(&holder, obj).is_some_and(|v| in_range(range, v as i64)))
                }
                Filter::Advancements(list) => {
                    player.is_some()
                        && list.iter().all(|(id, check)| {
                            let adv = &self.cmd.adv;
                            let full = if id.contains(':') { id.clone() } else { format!("minecraft:{id}") };
                            let Some(i) = adv.tree.get(&full) else { return false };
                            match check {
                                AdvancementCheck::Done(d) => adv.is_done(e.id, i) == *d,
                                AdvancementCheck::Criteria(c) => c.iter().all(|(name, d)| adv.crit_state(e.id, i, name) == Some(*d)),
                            }
                        })
                }
                Filter::Predicate(id, inv) => {
                    let ctx = super::predicate::LootCtx { this: Some(e.id), origin: Some(e.pos), ..Default::default() };
                    // A predicate that does not exist fails, negated or not.
                    crate::game::predicate::registry_has("predicate", id) && self.test_cond(&crate::game::predicate::Cond::Ref(id.clone()), &ctx, 0) != *inv
                }
            };
            if !ok {
                return false;
            }
        }
        true
    }

    /// The name an entity has on the scoreboard (player name or UUID).
    pub(in crate::game::sim) fn score_name(&self, id: i32) -> String {
        match self.players.get(&id) {
            Some(p) => p.snap.name.to_string(),
            None => self.ent(id).map(|e| e.uuid.to_string()).unwrap_or_default(),
        }
    }

    // ---------- argument helpers (vanilla EntityArgument getters) ----------

    /// `getEntities`: at least one entity.
    pub(in crate::game::sim) fn arg_entities(&mut self, a: &Args, name: &str, src: &Source) -> CResult<Vec<i32>> {
        let sel = a.sel(name).ok_or_else(|| CmdError::key("argument.entity.notfound.entity"))?;
        let list = self.select(sel, src)?;
        if list.is_empty() {
            return Err(CmdError::key("argument.entity.notfound.entity"));
        }
        Ok(list)
    }

    /// `getOptionalEntities`: maybe none.
    pub(in crate::game::sim) fn arg_entities_opt(&mut self, a: &Args, name: &str, src: &Source) -> CResult<Vec<i32>> {
        let sel = a.sel(name).ok_or_else(|| CmdError::key("argument.entity.notfound.entity"))?;
        self.select(sel, src)
    }

    /// `getEntity`: exactly one.
    pub(in crate::game::sim) fn arg_entity(&mut self, a: &Args, name: &str, src: &Source) -> CResult<i32> {
        let list = self.arg_entities(a, name, src)?;
        if list.len() > 1 {
            return Err(CmdError::key("argument.entity.toomany"));
        }
        Ok(list[0])
    }

    /// `getPlayers`: at least one player.
    /// `getOptionalPlayers`: the players a selector matches, possibly none.
    pub(in crate::game::sim) fn arg_players_opt(&mut self, a: &Args, name: &str, src: &Source) -> CResult<Vec<i32>> {
        let sel = a.sel(name).ok_or_else(|| CmdError::key("argument.entity.notfound.player"))?;
        Ok(self.select(sel, src)?.into_iter().filter(|id| self.is_player(*id)).collect())
    }

    pub(in crate::game::sim) fn arg_players(&mut self, a: &Args, name: &str, src: &Source) -> CResult<Vec<i32>> {
        let sel = a.sel(name).ok_or_else(|| CmdError::key("argument.entity.notfound.player"))?;
        let list: Vec<i32> = self.select(sel, src)?.into_iter().filter(|id| self.is_player(*id)).collect();
        if list.is_empty() {
            return Err(CmdError::key("argument.entity.notfound.player"));
        }
        Ok(list)
    }

    /// `getPlayer`: exactly one player.
    pub(in crate::game::sim) fn arg_player(&mut self, a: &Args, name: &str, src: &Source) -> CResult<i32> {
        let list = self.arg_players(a, name, src)?;
        if list.len() > 1 {
            return Err(CmdError::key("argument.player.toomany"));
        }
        Ok(list[0])
    }

    /// Game profiles (`GameProfileArgument`): online players by selector or name, else the
    /// name from the user cache (or its offline UUID in offline mode).
    pub(in crate::game::sim) fn arg_profiles(&mut self, a: &Args, name: &str, src: &Source) -> CResult<Vec<(Uuid, String)>> {
        let sel = a.sel(name).ok_or_else(|| CmdError::key("argument.player.unknown"))?;
        if let Target::Name(n) = &sel.target {
            if let Some(id) = self.player_by_name(n) {
                let p = &self.players[&id];
                return Ok(vec![(p.snap.uuid, p.snap.name.to_string())]);
            }
            if let Some((u, real)) = self.cmd.admin.cached_profile(n) {
                return Ok(vec![(u, real)]);
            }
            if !self.cmd.admin.settings.online_mode {
                // Vanilla's offline name lookup (`CachedUserNameToIdResolver`) keys names in
                // lower case and remembers the profile it made.
                let lower = n.to_lowercase();
                let uuid = admin::offline_uuid(&lower);
                self.cmd.admin.remember(uuid, &lower);
                return Ok(vec![(uuid, lower)]);
            }
            return Err(CmdError::key("argument.player.unknown"));
        }
        let list: Vec<(Uuid, String)> = self.select(sel, src)?.into_iter().filter_map(|id| self.players.get(&id)).map(|p| (p.snap.uuid, p.snap.name.to_string())).collect();
        if list.is_empty() {
            return Err(CmdError::key("argument.player.unknown"));
        }
        Ok(list)
    }

    /// `getPosition`-style entity position.
    pub(in crate::game::sim) fn ent_pos(&self, id: i32) -> Option<[f64; 3]> {
        self.ent(id).map(|e| e.pos)
    }
}

/// Vanilla `WrappedMinMaxBounds.matches`: a min above the max wraps around.
fn wrapped_in(lo: Option<f32>, hi: Option<f32>, v: f32) -> bool {
    match (lo, hi) {
        (Some(l), Some(h)) if l > h => v >= l || v <= h,
        _ => lo.is_none_or(|l| v >= l) && hi.is_none_or(|h| v <= h),
    }
}

/// An item stack's name (custom name, else the item's translated name).
pub(in crate::game::sim) fn item_name(stack: &ItemStack) -> Text {
    if let Some(c) = &stack.components {
        if let Some(n) = c.get("minecraft:custom_name") {
            return Text(n.clone());
        }
    }
    plain_item_name(stack)
}

/// `ItemStack.getItemName`: the name without a custom one.
fn plain_item_name(stack: &ItemStack) -> Text {
    if let Some(c) = &stack.components {
        if let Some(n) = c.get("minecraft:item_name") {
            return Text(n.clone());
        }
        // `PlayerHeadItem.getName`: "Steve's Head".
        if crate::data::items::item(stack.id).name == "player_head" {
            let name = match c.get("minecraft:profile") {
                Some(Tag::Compound(p)) => p.str("name"),
                Some(Tag::String(s)) => Some(s.as_str()),
                _ => None,
            };
            if let Some(name) = name {
                return Text::tr("block.minecraft.player_head.named", vec![Text::plain(name)]);
            }
        }
    }
    Text::key(&item_key(stack.id))
}

/// The translation key of an item (`block.minecraft.stone` or `item.minecraft.diamond`).
pub(in crate::game::sim) fn item_key(id: u16) -> String {
    let name = crate::data::items::item(id).name;
    let block = format!("block.minecraft.{name}");
    // Three blocks whose item goes by its own name (`useItemDescriptionPrefix`); for the
    // others with both keys the block's is the one in use.
    if crate::text::lang().contains_key(&block) && !matches!(name, "wheat" | "nether_wart" | "resin_clump") {
        block
    } else {
        format!("item.minecraft.{name}")
    }
}

/// 26.x `BlockState.CODEC` on output: the block's name for its default state, else
/// `{id, properties}`.
fn state_codec_tag(state: u16) -> Tag {
    let r = crate::data::blocks::registry();
    let b = r.block_of(state);
    if state == b.default { Tag::String(b.id().into_owned()) } else { Tag::Compound(crate::world::chunk::state_nbt(state)) }
}

/// The selector's base position: the source's, with x, y and z replaced where given.
fn sel_pos(sel: &Selector, src: &Source) -> [f64; 3] {
    let mut pos = src.pos;
    for i in 0..3 {
        if let Some(v) = sel.pos[i] {
            pos[i] = v;
        }
    }
    pos
}

/// The dx/dy/dz box, if any.
fn sel_aabb(sel: &Selector, pos: [f64; 3]) -> Option<([f64; 3], [f64; 3])> {
    if !sel.delta.iter().any(|d| d.is_some()) {
        return None;
    }
    let mut lo = [0.0; 3];
    let mut hi = [0.0; 3];
    for i in 0..3 {
        let d = sel.delta[i].unwrap_or(0.0);
        lo[i] = pos[i] + d.min(0.0);
        hi[i] = pos[i] + d.max(0.0) + 1.0;
    }
    Some((lo, hi))
}

/// Vanilla `isWorldLimited`: a position, box or distance keeps a selector to the source's
/// level.
fn world_limited(sel: &Selector) -> bool {
    sel.pos.iter().any(|v| v.is_some()) || sel.delta.iter().any(|d| d.is_some()) || sel.distance.is_some()
}

/// A mob's name (vanilla `getName()`): its custom name, else its type's.
fn mob_name(m: &mob::Mob) -> Text {
    match &m.custom_name {
        Some(n) => Text((**n).clone()),
        // `Villager.getTypeName`: the profession's name.
        None if m.ty == mob::types_gen::id::VILLAGER => {
            let prof = mob::kinds::villager::get(m).profession as usize;
            Text::key(&format!("entity.minecraft.villager.{}", mob::kinds::villager::PROFESSIONS.get(prof).copied().unwrap_or("none")))
        }
        None => Text::key(&format!("entity.minecraft.{}", m.t.name)),
    }
}
