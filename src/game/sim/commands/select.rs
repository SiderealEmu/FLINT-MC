//! What commands see of entities, and entity selectors matched against them (vanilla
//! `EntitySelector`). Entities are players, dropped items and experience orbs
//! (`Sim.entities`) and everything in the mob store (`Sim.mobs`).

use super::score_map::Whose;
use super::*;
use crate::command::selector::{AdvancementCheck, Filter, Order, Target, TypeName, in_range};
use crate::game::mob::Mob;
use crate::game::sim::sections::turn;
use crate::game::sim::tagged::MOST;
use crate::nbt::{Compound, Picked, Tag, Want};
use smallvec::SmallVec;
use std::borrow::Cow;

/// An entity as commands see it.
#[derive(Clone, Debug)]
pub(in crate::game::sim) struct Ent {
    pub id: i32,
    pub uuid: Uuid,
    /// Entity type id with namespace.
    pub ty: &'static str,
    /// The id its kind goes by: `ty`, or that of a plugin's own mob (`gems:ruby_knight`).
    pub kind: &'static str,
    pub pos: [f64; 3],
    /// Yaw then pitch.
    pub rot: [f32; 2],
    pub width: f64,
    pub height: f64,
    pub eye: f64,
    pub alive: bool,
}

/// Which entity, of what type and where.
pub(super) struct Who {
    pub id: i32,
    pub ty: &'static str,
    pub pos: [f64; 3],
}

impl Ent {
    fn of_mob(id: i32, m: &Mob) -> Ent {
        Ent {
            id,
            uuid: m.uuid,
            ty: mob_type_id(m.ty),
            kind: m.kind_id(),
            pos: m.pos,
            rot: [m.yaw, m.pitch],
            width: m.width(),
            height: m.height(),
            eye: m.eye_height(),
            alive: m.alive(),
        }
    }

    /// An item, an orb, a falling block or lit TNT.
    fn of_light(id: i32, e: &Entity) -> Ent {
        let size = e.size();
        Ent { id, uuid: e.uuid, ty: e.type_id(), kind: e.type_id(), pos: e.pos, rot: e.rot, width: size, height: size, eye: e.eye_height(), alive: true }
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

pub(in crate::game) use crate::nbt::has_all as nbt_matches;

/// Whether an item saved in a field, which is not there without an item, has all of `wanted`.
fn item_shows(s: &ItemStack, wanted: &Tag) -> bool {
    !s.is_empty() && matches!(wanted, Tag::Compound(w) if w.0.iter().all(|(k, v)| s.shows(k, v)))
}

pub(in crate::game::sim) use crate::game::mob::own::type_id as mob_type_id;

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
        if let Some(p) = self.online_by_uuid(u) {
            return Some(p);
        }
        self.entities.by_uuid(u).or_else(|| self.mobs.list.by_uuid(u))
    }

    /// One entity by id.
    #[track_caller]
    pub(in crate::game::sim) fn ent(&self, id: i32) -> Option<Ent> {
        if let Some(p) = self.players.get(&id) {
            return Some(Ent {
                id,
                uuid: p.snap.uuid,
                ty: "minecraft:player",
                kind: "minecraft:player",
                pos: [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z],
                rot: [p.snap.pos.yaw, p.snap.pos.pitch],
                width: p.width(),
                height: p.height(),
                eye: p.eye_height(),
                alive: p.alive(),
            });
        }
        // Mobs killed this tick stay visible to the command that killed them (vanilla
        // keeps the entity object), but selectors no longer list them.
        if let Some(m) = self.mobs.list.get(&id) {
            return Some(Ent::of_mob(id, m));
        }
        self.light_ent(id).map(|e| Ent::of_light(id, e))
    }

    /// Whether `ent` finds something.
    pub(in crate::game::sim) fn has_ent(&self, id: i32) -> bool {
        self.players.contains_key(&id) || self.mobs.list.get(&id).is_some() || self.light_ent(id).is_some()
    }

    /// What predicates ask of `ent` first, which is quick to say.
    pub(super) fn who(&self, id: i32) -> Option<Who> {
        if let Some(p) = self.players.get(&id) {
            return Some(Who { id, ty: "minecraft:player", pos: [p.snap.pos.x, p.snap.pos.y, p.snap.pos.z] });
        }
        if let Some(m) = self.mobs.list.get(&id) {
            return Some(Who { id, ty: mob_type_id(m.ty), pos: m.pos });
        }
        self.light_ent(id).map(|e| Who { id, ty: e.type_id(), pos: e.pos })
    }

    /// `ent` for an entity in any level (selectors may name entities in other levels, and a
    /// command's own entity need not be in the level it runs in).
    pub(in crate::game::sim) fn ent_anywhere(&self, id: i32) -> Option<Ent> {
        self.ent(id).or_else(|| self.mob_anywhere(id).map(|m| Ent::of_mob(id, m))).or_else(|| self.light_anywhere(id).map(|e| Ent::of_light(id, e)))
    }

    /// `ent_by_uuid` in every open level, the active one first.
    pub(in crate::game::sim) fn ent_by_uuid_anywhere(&mut self, u: Uuid) -> Option<i32> {
        if let Some(id) = self.ent_by_uuid(u) {
            return Some(id);
        }
        self.reach(None);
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

    /// Its name for an answer, if anybody is told one: texts take longer than most commands.
    pub(super) fn name_told(&self, id: i32, src: &Source) -> Text {
        if src.silent { Text::empty() } else { self.display_name(id) }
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
        self.all_ids(every_dim).into_iter().filter_map(|id| self.ent(id)).collect()
    }

    /// The ids of the same.
    pub(in crate::game::sim) fn all_ids(&self, every_dim: bool) -> Vec<i32> {
        self.placed_ids(every_dim).into_iter().map(|(_, id)| id).collect()
    }

    /// The same with what they are in order by.
    pub(in crate::game::sim) fn placed_ids(&self, every_dim: bool) -> Vec<((i32, u32), i32)> {
        let mut ids: Vec<((i32, u32), i32)> = if every_dim { self.players.all().map(|p| (p.online_place(), p.snap.id)).collect() } else { self.players.values().map(|p| (p.level_place(), p.snap.id)).collect() };
        ids.extend(self.entities.keys().map(|&id| ((id, 0), id)));
        ids.extend(self.mobs.list.iter().filter(|(_, m)| !m.removed).map(|(&id, _)| ((id, 0), id)));
        ids.sort_unstable();
        ids
    }

    /// Those of the active level that stand no farther than `radius` from a place, in the same
    /// order, without a look at all the others.
    pub(in crate::game::sim) fn ids_near(&self, at: [f64; 3], radius: f64) -> Vec<i32> {
        let near = |p: [f64; 3]| (0..3).map(|i| (p[i] - at[i]).powi(2)).sum::<f64>() <= radius * radius;
        // The lists are searched by the boxes. That of a painting is a little beside its place.
        let r = radius.abs() + 2.0;
        let area = Aabb { min: at.map(|c| c - r), max: at.map(|c| c + r) };
        let mut ids: Vec<((i32, u32), i32)> = self.players.values().filter(|p| near(p.feet())).map(|p| (p.level_place(), p.snap.id)).collect();
        self.entities.each_near(&area, |e| near(e.pos), |e| ids.push(((e.listed.id, 0), e.listed.id)));
        self.mobs.list.each_near(&area, |m| near(m.pos), |m| ids.push(((m.id, 0), m.id)));
        ids.sort_unstable();
        let ids: Vec<i32> = ids.into_iter().map(|(_, id)| id).collect();
        #[cfg(test)]
        assert_eq!(ids, self.all_ents(false).iter().filter(|e| near(e.pos)).map(|e| e.id).collect::<Vec<_>>(), "a search by place found others than a look at everything");
        ids
    }

    pub(in crate::game::sim) fn is_player(&self, id: i32) -> bool {
        self.players.contains_key(&id)
    }

    /// The player with this name (any case), if online.
    pub(in crate::game::sim) fn player_by_name(&self, name: &str) -> Option<i32> {
        self.players.named(name).map(|p| p.snap.id)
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
        if let Some(m) = self.mob_anywhere(id) {
            return mob_name(m);
        }
        // `Entity.getName`: a custom name goes before the type's.
        let light = self.light_anywhere(id);
        if let Some(n) = light.and_then(|e| e.more.as_ref()).and_then(|m| m.look.name.as_ref()) {
            return Text((**n).clone());
        }
        match light.map(|e| &e.body) {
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

    /// An entity's display name (vanilla `getDisplayName()`), in whatever level it is: team
    /// colours, hover, and for players a click that starts a private message.
    #[track_caller]
    pub(in crate::game::sim) fn display_name(&self, id: i32) -> Text {
        let Some(e) = self.ent_anywhere(id) else { return Text::empty() };
        let name = self.ent_name(id);
        let shown = self.team_decorate(id, name.clone());
        let t = names_entity(shown, name, e.ty, e.uuid);
        if let Some(p) = self.players.get(&id) {
            t.suggest(&format!("/tell {} ", p.snap.name)).insertion(&p.snap.name)
        } else {
            t.insertion(&e.uuid.to_string())
        }
    }

    /// `display_name` of a mob that may be out of the mob list (a flying projectile).
    pub(in crate::game::sim) fn mob_display_name(&self, m: &mob::Mob) -> Text {
        let name = mob_name(m);
        let uuid = m.uuid.to_string();
        names_entity(self.team_decorate_holder(&uuid, name.clone()), name, mob_type_id(m.ty), m.uuid).insertion(&uuid)
    }

    /// A player's display name from the profile alone (joining and leaving players are not
    /// in the player list): the same as `display_name` gives a player.
    pub(in crate::game::sim) fn profile_display_name(&self, uuid: Uuid, name: &str) -> Text {
        let shown = self.team_decorate_holder(name, Text::plain(name));
        names_entity(shown, Text::plain(name), "minecraft:player", uuid).suggest(&format!("/tell {name} ")).insertion(name)
    }

    /// Scoreboard tags (`/tag`, `Tags` in saves).
    pub(in crate::game::sim) fn ent_tags(&self, id: i32) -> Cow<'_, [Arc<str>]> {
        // (One that is gone keeps its tags: a snowball that hit is still asked about.)
        if let Some(m) = self.mobs.list.get(&id) {
            return Cow::Borrowed(&m.tags);
        }
        match self.players.get(&id) {
            Some(p) => player_tags(p).map(Arc::from).collect::<Vec<_>>().into(),
            None => Cow::Borrowed(self.light_ent(id).and_then(|e| e.more.as_ref()).map_or(&[], |m| &m.tags)),
        }
    }

    /// Gives an entity of any level a scoreboard tag, or takes it away. Whether that changed
    /// anything.
    pub(in crate::game::sim) fn set_ent_tag(&mut self, id: i32, tag: &str, on: bool) -> bool {
        if let Some(changed) = self.mobs.list.set_tag(id, tag, on).or_else(|| self.entities.set_tag(id, tag, on)) {
            return changed;
        }
        self.in_ent_level(id, |s| {
            let mut tags = s.ent_tags(id).into_owned();
            if tags.iter().any(|t| **t == *tag) == on || on && tags.len() >= MOST {
                return false;
            }
            if on {
                tags.push(tag.into());
            } else {
                tags.retain(|t| **t != *tag);
            }
            s.set_ent_tags(id, tags);
            true
        })
    }

    fn set_ent_tags(&mut self, id: i32, tags: Vec<Arc<str>>) {
        if let Some(m) = self.mobs.list.get_mut(&id) {
            m.tags = tags.into();
        } else if let Some(p) = self.players.get_mut(&id) {
            if tags.is_empty() {
                p.extra.remove("Tags");
            } else {
                let mut tags: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
                crate::nbt::java_set_order(&mut tags);
                p.extra.insert("Tags", Tag::List(8, tags.into_iter().map(Tag::String).collect()));
            }
        } else if let Some(e) = self.light_ent_mut(id)
            && !(tags.is_empty() && e.more.is_none())
        {
            e.more_mut().tags = tags.into();
        }
    }

    /// An entity's saved data (what `/data get entity` and `nbt=` see).
    pub(in crate::game::sim) fn ent_nbt(&self, id: i32) -> Option<Compound> {
        self.ent_some(id, Want::ALL)
    }

    /// The fields of an entity's saved data that somebody asks for.
    fn ent_some(&self, id: i32, want: Want) -> Option<Compound> {
        if let Some(p) = self.players.get(&id) {
            let mut c = Picked { data: p.save_some(want), want };
            // `saveWithoutId`: a rider's saved place is its mount's, at its own height.
            c.put_some("Pos", || {
                let v = p.vehicle.and_then(|v| self.ent_pos(v))?;
                Some(Tag::List(6, [v[0], p.snap.pos.y, v[2]].iter().map(|&x| Tag::Double(x)).collect()))
            });
            // What would leave with the player.
            c.put_some("RootVehicle", || self.mount_saved(id).map(Tag::Compound));
            c.put_some("ender_pearls", || {
                let pearls = self.pearls_saved(p.snap.uuid);
                (!pearls.is_empty()).then(|| Tag::List(10, pearls.into_iter().map(|(_, c)| c).collect()))
            });
            return Some(c.data);
        }
        match self.mobs.list.get(&id) {
            // Gone in this very moment (a villager that turned), and still asked about, as `ent`.
            Some(m) if m.removed => Some(crate::game::mob::save::save_some(m, self.plugins.running(), want)),
            Some(_) => self.save_some(id, want),
            None => self.simple_some(id, want),
        }
    }

    /// What `/data` and `nbt=` see of an entity (`NbtPredicate.getEntityTagToCompare`), as far as
    /// somebody asks for it.
    pub(in crate::game::sim) fn ent_compare_nbt(&self, id: i32, want: Want) -> Option<Compound> {
        // (Something just taken out of the world can still be looked at.)
        let mut n = match self.mobs.list.get(&id) {
            Some(m) if m.removed => crate::game::mob::save::save_some(m, false, want),
            _ => self.ent_some(id, want)?,
        };
        // `saveWithoutId`: only riders carry their type.
        n.remove("id");
        if let Some(p) = self.players.get(&id)
            && want.has("SelectedItem")
        {
            let held = p.inv.held();
            if !held.is_empty() {
                n.insert("SelectedItem", Tag::Compound(held.to_nbt()));
            }
        }
        #[cfg(test)]
        if !want.all() {
            let whole = self.ent_compare_nbt(id, Want::ALL).unwrap();
            for name in want.names() {
                assert_eq!(format!("{:?}", n.get(name)), format!("{:?}", whole.get(name)), "{name} asked for alone");
            }
        }
        Some(n)
    }

    /// Whether an entity has all of this data (`NbtPredicate.matches`). Items and tags are looked at
    /// where they are; of the rest only what is asked for is written down first.
    pub(in crate::game::sim) fn ent_has_nbt(&self, id: i32, wanted: &Compound) -> bool {
        self.seen(id).is_some_and(|e| self.has_nbt(e, wanted))
    }

    fn has_nbt(&self, e: Seen, wanted: &Compound) -> bool {
        let id = e.id();
        let mut left: SmallVec<[&str; 8]> = SmallVec::new();
        let near = wanted.0.iter().all(|(name, v)| {
            e.shows(name, v).unwrap_or_else(|| {
                left.push(name);
                true
            })
        });
        let rest = |is: Compound| wanted.0.iter().filter(|e| left.contains(&&*e.0)).all(|(k, v)| is.get(k).is_some_and(|is| nbt_matches(v, is)));
        let has = near && (left.is_empty() && !wanted.0.is_empty() || self.ent_compare_nbt(id, Want::only(&left)).is_some_and(rest));
        #[cfg(test)]
        {
            let whole = self.ent_compare_nbt(id, Want::ALL).is_some_and(|is| nbt_matches(&Tag::Compound(wanted.clone()), &Tag::Compound(is)));
            assert_eq!(has, whole, "{wanted:?}");
        }
        has
    }

    /// Entities a selector matches for this source (vanilla `findEntities`), sorted and
    /// limited. Never fails for finding nothing. Entity selectors without a position, box or
    /// distance (and UUIDs) look in every level, as vanilla's do: the ids may then name
    /// entities in other levels (`ent_level`, `in_ent_level`).
    pub(in crate::game::sim) fn select(&mut self, sel: &Selector, src: &Source) -> CResult<Vec<i32>> {
        self.select_with(sel, src, None, false)
    }

    /// Whether it matches anybody.
    pub(super) fn selects_any(&mut self, a: &Args, name: &str, src: &Source) -> CResult<bool> {
        let sel = a.sel(name).ok_or_else(|| CmdError::key("argument.entity.notfound.entity"))?;
        Ok(!self.select_with(sel, src, None, true)?.is_empty())
    }

    /// Whom a selector that is written out means in this level, read at a place and by nobody or somebody.
    pub(in crate::game::sim) fn selected(&mut self, text: &str, pos: [f64; 3], rot: [f32; 2], by: Option<i32>) -> CResult<Vec<i32>> {
        let mut r = crate::command::reader::Reader::new(text);
        let sel = crate::command::selector::parse(&mut r, true)?;
        if r.can_read() {
            return Err(CmdError::key("argument.entity.invalid").at(&r));
        }
        let src = Source { entity: by, pos, rot, dim: self.dim(), ..self.server_source(super::Origin::Quiet) };
        self.select(&sel, &src)
    }

    /// `select`, but of those a search finds only the ones with this scoreboard tag, if one is given.
    /// `any`: one is enough, whoever it is.
    fn select_with(&mut self, sel: &Selector, src: &Source, tag: Option<&str>, any: bool) -> CResult<Vec<i32>> {
        if sel.is_source()
            && let Some(id) = src.entity
            && self.seen(id).is_some()
        {
            return Ok(vec![id]);
        }
        // `@s`: the source entity, looked at in its own level.
        if sel.current && matches!(sel.target, Target::Selector(_)) {
            return match src.entity {
                Some(id) => self.in_ent_level(id, |s| s.select_here(sel, src)),
                None => Ok(Vec::new()),
            };
        }
        if sel.include_entities && matches!(sel.target, Target::Selector(_)) && sel_aabb(sel, sel_pos(sel, src)).is_some_and(|a| runs_over(&a)) {
            self.break_chain("a selector's box reaches further than vanilla can number the chunks (33554415 blocks)");
            return Err(CmdError::key("command.failed"));
        }
        if self.nobody_has(sel) {
            #[cfg(test)]
            assert!(self.search(sel, src, tag, any)?.is_empty(), "nobody should have what is asked for: {sel:?}");
            return Ok(Vec::new());
        }
        let found = self.search(sel, src, tag, any)?;
        if found.is_empty() {
            self.scores_in_vain(sel);
        }
        Ok(found)
    }

    fn search(&mut self, sel: &Selector, src: &Source, tag: Option<&str>, any: bool) -> CResult<Vec<i32>> {
        let every_level = match &sel.target {
            Target::Name(_) => false,
            Target::Uuid(_) => sel.include_entities,
            Target::Selector(_) => sel.include_entities && !sel.current && !world_limited(sel),
        };
        let mut levels = if every_level { self.open_levels() } else { Vec::new() };
        levels.retain(|&d| !self.nobody_in(d));
        if let Target::Name(_) = &sel.target {
            return self.select_here(sel, src);
        }
        let mut look = Look { tag, ..self.look_for(sel, src) };
        // (Predicates are asked of everybody: they may throw dice.)
        if any && look.predicates.is_empty() {
            (look.any, look.limit) = (true, 1);
        }
        if levels.len() < 2 {
            let mut found = Vec::new();
            self.find(&look, players_everywhere(sel), &mut found);
            return Ok(look.pick(found));
        }
        // Each level's entities in turn, overworld first (vanilla `getAllLevels`).
        let back = self.dim();
        levels.retain(|&d| !self.none_there(d, &look));
        let mut found: Vec<Hit> = Vec::new();
        for d in levels {
            self.enter(d);
            // (The chunk asked for last was another level's.)
            look.land.set(NOWHERE);
            self.find(&look, false, &mut found);
            if found.len() >= look.limit {
                break;
            }
        }
        self.enter(back);
        Ok(look.pick(found))
    }

    /// Whether a level that is not the active one is known to have nobody a selector can mean, by
    /// the tags and types it asks for: packs ask for `@e[tag=..]` hundreds of times a tick, and going
    /// into a level takes longer than this.
    fn none_there(&self, d: Dim, look: &Look) -> bool {
        let Some(l) = self.levels[d.index()].as_ref().filter(|_| d != self.dim() && !self.scattered(d)) else { return false };
        if matches!(look.sel.target, Target::Uuid(_)) || self.players.all().any(|p| p.snap.dim == d) {
            return false;
        }
        let (mobs, lights) = (&l.mobs.list, &l.entities);
        look.tags_asked().any(|t| mobs.tag_count(t) == 0 && lights.tag_count(t) == 0)
            || (!look.lights || lights.is_empty())
                && match &look.mobs {
                    Kinds::None => true,
                    Kinds::All => mobs.is_empty(),
                    Kinds::Some(tys) => tys.iter().all(|&t| mobs.of_kind(t).next().is_none()),
                }
    }

    /// Whether it is known without a search that nobody has a score or a tag it asks for. Most of
    /// the lines a data pack runs every tick are for somebody who is not there now.
    fn nobody_has(&self, sel: &Selector) -> bool {
        const FEW: usize = 16;
        sel.filters.iter().any(|f| match f {
            Filter::Scores(_) => self.may_score(sel) == (false, false),
            Filter::Tag(t, false) if !t.is_empty() && self.players.all_ids().len() <= FEW && self.knows().is_none() => {
                let (players, others) = kinds_meant(sel);
                !(others && (self.tag_there(self.dim(), t) || !world_limited(sel) && Dim::every().any(|d| d != self.dim() && self.tag_there(d, t))))
                    && !(players && self.players.all().any(|p| player_tags(p).any(|has| has == t)))
            }
            _ => false,
        })
    }

    /// Whether players, and whether others, may have all the scores a selector asks for. A no is certain.
    pub(super) fn may_score(&self, sel: &Selector) -> (bool, bool) {
        let (mut players, mut others) = kinds_meant(sel);
        for (obj, range) in sel.filters.iter().filter_map(|f| if let Filter::Scores(l) = f { Some(l) } else { None }).flatten() {
            let Some(o) = self.cmd.scores.objective(obj) else { return (false, false) };
            players &= o.scores.may(Whose::Name, range) || o.scores.may(Whose::Sign, range) && self.players.any_sign();
            others &= o.scores.may(Whose::Entity, range);
        }
        (players, others)
    }

    /// Nobody was found who has all the scores that are asked for.
    fn scores_in_vain(&self, sel: &Selector) {
        for (obj, _) in sel.filters.iter().filter_map(|f| if let Filter::Scores(l) = f { Some(l) } else { None }).flatten() {
            if let Some(o) = self.cmd.scores.objective(obj) {
                o.scores.in_vain();
            }
        }
    }

    /// Whether anybody but players may have a tag in a level.
    fn tag_there(&self, d: Dim, tag: &str) -> bool {
        // (Of a level in areas only one is at hand. Who asks in the active one alone means that one.)
        if self.scattered(d) && (d != self.dim() || self.looks_over()) {
            return true;
        }
        if d == self.dim() {
            return self.mobs.list.may_have_tag(tag) || self.entities.may_have_tag(tag);
        }
        self.levels[d.index()].as_ref().is_some_and(|l| l.mobs.list.may_have_tag(tag) || l.entities.may_have_tag(tag))
    }

    /// `select` in the active level only (players come from every dimension unless the
    /// selector is limited to the source's world).
    pub(in crate::game::sim) fn select_here(&self, sel: &Selector, src: &Source) -> CResult<Vec<i32>> {
        if let Target::Name(name) = &sel.target {
            return Ok(self.player_by_name(name).filter(|&id| !self.out_of_reach(src, id)).into_iter().collect());
        }
        let look = self.look_for(sel, src);
        if sel.current {
            let hit = |id: &i32| self.seen(*id).is_some_and(|e| (sel.include_entities || matches!(e, Seen::Player(_))) && self.matches(&look, e));
            return Ok(src.entity.filter(hit).into_iter().collect());
        }
        let mut found = Vec::new();
        self.find_here(&look, players_everywhere(sel), &mut found);
        Ok(look.pick(found))
    }

    /// `find_here`, or what is kept of the last times (roster.rs).
    fn find(&mut self, look: &Look, every_dim: bool, found: &mut Vec<Hit>) {
        if self.looks_over() && self.scattered(self.dim()) && !every_dim {
            // Each area's own, put in the order they have in the whole level.
            let (at, room) = (self.place(), look.limit - found.len());
            let mut all: Vec<((i32, u32), Hit)> = Vec::new();
            self.in_each_area(at.0, |s| {
                // (The chunk asked for last was another area's.)
                look.land.set(NOWHERE);
                let mut some = Vec::new();
                s.find_here(look, false, &mut some);
                all.extend(some.into_iter().map(|h| (s.seen(h.id).map_or((h.id, 0), |e| e.place()), h)));
            });
            self.go_back(at);
            all.sort_by_key(|h| h.0);
            return found.extend(all.into_iter().take(room).map(|h| h.1));
        }
        #[cfg(test)]
        let before = found.clone();
        // (What is kept is of a whole level.)
        if self.scattered(self.dim()) || !self.find_kept(look, every_dim, found) {
            return self.find_here(look, every_dim, found);
        }
        #[cfg(test)]
        {
            let mut new = before;
            self.find_here(look, every_dim, &mut new);
            let ids = |l: &[Hit]| l.iter().map(|h| h.id).collect::<Vec<_>>();
            let same = match look.sel.order {
                _ if look.any => found.is_empty() == new.is_empty(),
                Order::Nearest | Order::Furthest => look.pick(found.clone()) == look.pick(new.clone()),
                _ => ids(found) == ids(&new),
            };
            assert!(same, "{:?} at {:?} finds {:?}, not {:?}", look.sel, look.pos, ids(found), ids(&new));
        }
    }

    /// An entity as selectors look at it.
    pub(super) fn seen(&self, id: i32) -> Option<Seen<'_>> {
        let player = self.players.get(&id).map(Seen::Player);
        player.or_else(|| self.mobs.list.get(&id).map(|m| Seen::Mob(m))).or_else(|| self.light_ent(id).map(Seen::Light))
    }

    /// What is the same for every entity a selector is held against.
    fn look_for<'a>(&self, sel: &'a Selector, src: &Source) -> Look<'a> {
        let pos = sel_pos(sel, src);
        let blind = !sel.current && src.entity.and_then(|id| self.players.get(&id)).is_some_and(|p| !p.cannot_see.is_empty());
        let quick = sel.filters.iter().take_while(|f| f.is_quick()).count();
        let mut l = Look {
            sel,
            slow: &sel.filters[quick..],
            any: false,
            tag: None,
            predicates: Default::default(),
            pos,
            area: sel_aabb(sel, pos),
            limit: if sel.order == Order::Arbitrary { sel.max } else { usize::MAX },
            players: true,
            lights: sel.include_entities,
            mobs: if sel.include_entities { Kinds::All } else { Kinds::None },
            tags: Vec::new(),
            names: Default::default(),
            hidden: if blind { self.players.all().map(|p| p.snap.id).filter(|&id| self.out_of_reach(src, id)).collect() } else { Vec::new() },
            land: std::cell::Cell::new(NOWHERE),
        };
        if let Target::Uuid(_) = sel.target {
            l.limit = 1;
            return l;
        }
        if sel.current {
            // (Nobody is searched for.)
            l.tags.extend(sel.filters.iter().filter_map(|f| if let Filter::TypeTag(tag, _) = f { Some(crate::data::entity_tags::get(tag)) } else { None }));
            return l;
        }
        // The types it can only be, by the options that say so.
        if let Some(ty) = &sel.only_type {
            l.only_type(ty);
        }
        for f in &sel.filters {
            match f {
                Filter::TypeTag(tag, inv) => {
                    let tag = crate::data::entity_tags::get(tag);
                    if !inv {
                        l.only(tag.types().into(), false);
                    }
                    l.tags.push(tag);
                }
                Filter::Predicate(name, _) => l.predicates.push((name, crate::game::predicate::CONDITIONS.get(name))),
                _ => {}
            }
        }
        l
    }

    /// Add the active level's entities that match (`every_dim`: players of every dimension
    /// too), in vanilla's order: those a box is given for by chunk section (`sections.rs`), else
    /// in the order they joined (ids are handed out in order).
    fn find_here(&self, look: &Look, every_dim: bool, found: &mut Vec<Hit>) {
        #[cfg(test)]
        {
            let mut long = found.clone();
            self.find_by(look, every_dim, &mut long, false);
            self.find_by(look, every_dim, found, true);
            let ids = |l: &[Hit]| l.iter().map(|h| h.id).collect::<Vec<_>>();
            if look.any {
                assert!(found.is_empty() == long.is_empty() && found.iter().all(|h| long.is_empty() || self.seen(h.id).is_some()), "{:?}", look.sel);
            } else if look.sel.order == Order::Nearest {
                assert_eq!(look.pick(found.clone()), look.pick(long), "the nearest: {:?}", look.sel);
            } else {
                assert_eq!(ids(found), ids(&long), "a search by scores: {:?}", look.sel);
            }
        }
        #[cfg(not(test))]
        self.find_by(look, every_dim, found, true);
    }

    /// `short`: without a look at everybody it is not needed for. Where few have a score that is
    /// asked for, only those are looked at; whether there is anybody, the first one tells; and who
    /// is further away than the nearest so far is not looked at any more.
    fn find_by(&self, look: &Look, every_dim: bool, found: &mut Vec<Hit>, short: bool) {
        if let Target::Uuid(u) = look.sel.target {
            let there = |p: &&Player| p.snap.uuid == u && !look.hidden.contains(&p.snap.id);
            let player = if every_dim { self.players.all().find(there) } else { self.players.values().find(|p| there(p) && !p.body_gone()) };
            let other = || self.entities.by_uuid(u).or_else(|| self.mobs.list.by_uuid(u)).filter(|id| self.seen(*id).is_some_and(|e| self.in_sight(look, e)));
            let id = player.map(|p| p.snap.id).or_else(|| if look.lights { other() } else { None });
            found.extend(id.map(|id| Hit { id, dist: 0.0 }));
            return;
        }
        let hit = |e: Seen| Hit { id: e.id(), dist: dist_sqr(e.pos(), look.pos) };
        let may = if short { self.may_score(look.sel) } else { (true, true) };
        let mut players: Vec<Seen> = if !look.players || !may.0 {
            Vec::new()
        } else if every_dim {
            self.players.all().map(Seen::Player).collect()
        } else {
            // (Who has been dead for a second and not come back is online, but in no level.)
            self.players.values().filter(|p| !p.body_gone()).map(Seen::Player).collect()
        };
        players.retain(|e| !look.hidden.contains(&e.id()) && self.matches(look, *e));
        players.sort_unstable_by_key(|e| if let Seen::Player(p) = e && every_dim { p.online_place() } else { e.place() });
        if !look.lights && matches!(look.mobs, Kinds::None) || !may.1 {
            let room = look.limit - found.len();
            return found.extend(players.into_iter().take(room).map(hit));
        }
        let list = &self.mobs.list;
        let tag = look.tags_asked().min_by_key(|t| list.tag_count(t));
        if let Some(area) = &look.area {
            if short && look.any {
                let tys = if let Kinds::Some(tys) = &look.mobs { Some(&tys[..]) } else { None };
                let may = |at: [f64; 3]| look.sel.reaches(at, look.pos);
                let mut one = players.into_iter().next();
                if one.is_none() && !matches!(look.mobs, Kinds::None) {
                    one = list.one_near(area, tag, tys, |m| may(m.pos), |m| self.matches(look, Seen::Mob(m))).map(|m| Seen::Mob(m));
                }
                if one.is_none() && look.lights {
                    one = self.entities.one_near(area, tag, None, |e| may(e.pos), |e| self.matches(look, Seen::Light(e))).map(Seen::Light);
                }
                return found.extend(one.map(hit));
            }
            if short
                && let Some(near) = self.nearest(look, area, &players, tag)
            {
                return found.extend(near.into_iter().map(hit));
            }
            let near = self.seen_near(area, players, look.lights, &look.mobs, tag, |at| look.sel.reaches(at, look.pos));
            let room = look.limit - found.len();
            return found.extend(near.into_iter().filter(|e| self.matches(look, *e)).take(room).map(hit));
        }
        // Players and light entities that match, and the mobs in between.
        let mut few = players;
        let tagged = tag.map_or(usize::MAX, |t| list.tag_count(t));
        let of_kinds = self.of_kinds(look);
        let lights = if look.lights { tag.map_or(usize::MAX, |t| self.entities.tag_count(t)).min(self.entities.len()) } else { 0 };
        let scored = if short { self.few_scored(look.sel, of_kinds.min(tagged) + lights) } else { None };
        if let Some(them) = &scored {
            few.extend(them.iter().filter_map(|&u| self.entities.get(&self.entities.by_uuid(u)?)).map(Seen::Light).filter(|e| self.matches(look, *e)));
            few.sort_unstable_by_key(|e| e.place());
        } else if look.lights {
            match tag.filter(|t| self.entities.tag_count(t) < self.entities.len()) {
                Some(t) => few.extend(self.entities.with_tag(t).into_iter().map(Seen::Light).filter(|e| self.matches(look, *e))),
                None => few.extend(self.entities.values().map(Seen::Light).filter(|e| self.matches(look, *e))),
            }
            few.sort_unstable_by_key(|e| e.place());
        }
        let mut few = few.into_iter().peekable();
        let mut mob = |m: &Mob| {
            while found.len() < look.limit
                && let Some(e) = few.next_if(|e| e.place() < (m.id, 0))
            {
                found.push(hit(e));
            }
            if found.len() < look.limit && self.matches(look, Seen::Mob(m)) {
                found.push(hit(Seen::Mob(m)));
            }
            found.len() < look.limit
        };
        match &scored {
            Some(them) if of_kinds > 0 => {
                let mut ids: Vec<i32> = them.iter().filter_map(|&u| list.by_uuid(u)).collect();
                ids.sort_unstable();
                ids.iter().filter_map(|id| list.get(id)).filter(|m| !m.removed).all(|m| mob(m))
            }
            _ => self.all_mobs(look, tag.filter(|_| tagged < of_kinds), mob),
        };
        let room = look.limit - found.len();
        found.extend(few.take(room).map(hit));
    }

    /// Those of an area that a selector for the nearest few can mean, in the order a search finds
    /// them, with some that are further away. None if that is not what is asked for, or another
    /// way is as quick.
    fn nearest<'a>(&'a self, look: &Look, area: &Aabb, players: &[Seen<'a>], tag: Option<&str>) -> Option<Vec<Seen<'a>>> {
        const FEW: usize = 8;
        let max = look.sel.max;
        // (A predicate may roll dice.)
        if look.sel.order != Order::Nearest || max > FEW || !look.predicates.is_empty() {
            return None;
        }
        let mut near: Vec<Seen> = Vec::new();
        let mut best: SmallVec<[f64; FEW + 1]> = SmallVec::new();
        let far = std::cell::Cell::new(f64::INFINITY);
        let mut add = |e: Seen<'a>| {
            let d = dist_sqr(e.pos(), look.pos);
            if d > far.get() {
                return;
            }
            near.push(e);
            best.insert(best.partition_point(|&b| b <= d), d);
            if best.len() >= max {
                best.truncate(max);
                far.set(best[max - 1]);
            }
        };
        for &p in players {
            add(p);
        }
        let tys = if let Kinds::Some(tys) = &look.mobs { Some(&tys[..]) } else { None };
        let mut mob = |m: &'a Box<Mob>| {
            if self.matches(look, Seen::Mob(m)) {
                add(Seen::Mob(m));
            }
        };
        if !matches!(look.mobs, Kinds::None) && !self.mobs.list.each_nearer(area, tag, tys, look.pos, &far, &mut mob) {
            return None;
        }
        if look.lights {
            for e in self.entities.near_that(area, tag, |e| look.sel.reaches(e.pos, look.pos)) {
                if self.matches(look, Seen::Light(e)) {
                    add(Seen::Light(e));
                }
            }
        }
        if near.len() > 1 {
            near.sort_by_cached_key(|e| e.turn());
        }
        Some(near)
    }

    /// How many mobs there are of the types it can be.
    pub(super) fn of_kinds(&self, look: &Look) -> usize {
        let list = &self.mobs.list;
        match &look.mobs {
            Kinds::None => 0,
            Kinds::All => list.len(),
            Kinds::Some(tys) => tys.iter().map(|&t| list.sections.of_kind(t).len()).sum(),
        }
    }

    /// The mobs of the types it can be, or those with a tag it asks for, in the order they joined,
    /// until `f` has enough.
    pub(super) fn all_mobs<'a>(&'a self, look: &Look, tag: Option<&str>, mut f: impl FnMut(&'a Mob) -> bool) -> bool {
        let list = &self.mobs.list;
        match &look.mobs {
            Kinds::None => true,
            _ if let Some(t) = tag => list.with_tag(t).into_iter().all(|m| f(m)),
            Kinds::All => list.values().filter(|m| !m.removed).all(|m| f(m)),
            Kinds::Some(tys) if tys.len() == 1 => list.these(list.sections.of_kind(tys[0])).filter(|m| m.ty == tys[0] && !m.removed).all(|m| f(m)),
            Kinds::Some(tys) => {
                let mut ids: Vec<i32> = tys.iter().flat_map(|&t| list.sections.of_kind(t)).copied().collect();
                ids.sort_unstable();
                ids.dedup();
                list.these(&ids).filter(|m| !m.removed).all(|m| f(m))
            }
        }
    }

    /// The entities that have a score a selector asks for (packs keep timers that way), if they are
    /// far fewer than `others`, those who would be looked at otherwise.
    pub(super) fn few_scored(&self, sel: &Selector, others: usize) -> Option<Vec<Uuid>> {
        let asked = sel.filters.iter().filter_map(|f| if let Filter::Scores(l) = f { Some(l) } else { None }).flatten();
        let lists = asked.map(|(obj, range)| (range, self.cmd.scores.objective(obj).map(|o| &o.scores)));
        let (range, scores) = lists.min_by_key(|(_, s)| s.map_or(0, |s| s.len()))?;
        let Some(scores) = scores else { return Some(Vec::new()) };
        // (To go through the scores takes far less than to look at entities and find theirs.)
        if scores.len() > others.saturating_mul(4) { None } else { scores.entities(range, others / 2) }
    }

    /// These players and the active level's light entities and mobs whose box touches `area`,
    /// in the order vanilla finds them (`Level.getEntities`).
    /// With a `tag` those without it may be missing, and so may those who stand where `may`
    /// says no (that is asked before their box).
    fn seen_near<'a>(
        &'a self,
        area: &Aabb,
        players: Vec<Seen<'a>>,
        lights: bool,
        mobs: &Kinds,
        tag: Option<&str>,
        may: impl Fn([f64; 3]) -> bool,
    ) -> Vec<Seen<'a>> {
        let mut near = players;
        if lights {
            near.extend(self.entities.near_that(area, tag, |e| may(e.pos)).into_iter().map(Seen::Light));
        }
        let several = !near.is_empty();
        let mobs = match mobs {
            Kinds::None => Vec::new(),
            Kinds::All => self.mobs.list.near_that(area, tag, |m| may(m.pos)),
            Kinds::Some(tys) => self.mobs.list.near_of(area, tag, tys, |m| may(m.pos)),
        };
        near.extend(mobs.into_iter().map(|m| Seen::Mob(m)));
        if several {
            near.sort_by_cached_key(|e| e.turn());
        }
        near
    }

    /// The ids of the active level's entities whose box touches `area`, with or without
    /// players, in the order vanilla finds them.
    pub(in crate::game::sim) fn ents_near(&self, area: &Aabb, players: bool) -> Vec<i32> {
        let mut here: Vec<Seen> = if players { self.players.values().filter(|p| p.bb().intersects(area)).map(Seen::Player).collect() } else { Vec::new() };
        here.sort_unstable_by_key(|e| e.place());
        self.seen_near(area, here, true, &Kinds::All, None, |_| true).iter().map(|e| e.id()).collect()
    }

    /// `ents_near` for a blast that reaches `far` around `center`. Light entities it does not reach are
    /// left out: they stay where they are while it hits the others.
    pub(in crate::game::sim) fn ents_in_blast(&self, area: &Aabb, center: [f64; 3], far: f64) -> Vec<i32> {
        let mut found: Vec<Seen> = self.players.values().filter(|p| p.bb().intersects(area)).map(Seen::Player).collect();
        found.sort_unstable_by_key(|e| e.place());
        let players = found.len();
        // (A little further, for whoever looks closely to say no.)
        found.extend(self.entities.near_within(area, center, far + 1.0e-3).into_iter().map(Seen::Light));
        let lights = found.len() - players;
        found.extend(self.mobs.list.near(area).into_iter().map(|m| Seen::Mob(m)));
        // (Each kind by itself is in order, but for the players.)
        if players > 0 || lights > 0 && lights < found.len() {
            found.sort_by_cached_key(|e| e.turn());
        }
        found.iter().map(|e| e.id()).collect()
    }

    /// Whether an entity is one a selector means.
    fn matches(&self, look: &Look, e: Seen) -> bool {
        let sel = look.sel;
        if look.tag.is_some_and(|t| !e.has_tag(t)) {
            return false;
        }
        // (`seen_near` finds nothing else, but nobody searched for `@s`.)
        if (sel.current || matches!(e, Seen::Player(_))) && look.area.as_ref().is_some_and(|a| !e.bb().intersects(a)) {
            return false;
        }
        if !sel.reaches(e.pos(), look.pos) {
            return false;
        }
        // The quick questions first: one no is enough.
        self.is_kind_asked(look, e) && (sel.current || self.in_sight(look, e)) && look.slow.iter().all(|f| self.asks(look, e, f))
    }

    /// Whether it is one a selector can mean, whoever asks from wherever.
    pub(super) fn belongs(&self, look: &Look, e: Seen) -> bool {
        self.is_kind_asked(look, e) && look.sel.filters.iter().all(|f| !matches!(f, Filter::Name(..)) || self.asks(look, e, f))
    }

    /// The same, but for its name.
    fn is_kind_asked(&self, look: &Look, e: Seen) -> bool {
        let sel = look.sel;
        if sel.alive_only && !e.alive() || sel.only_type.as_ref().is_some_and(|ty| !e.is(ty)) {
            return false;
        }
        let player = if let Seen::Player(p) = e { Some(p) } else { None };
        if let Some(seldom) = &sel.seldom {
            if let Some(range) = &seldom.level
                && !player.is_some_and(|p| in_range(range, p.xp_level as i64))
            {
                return false;
            }
            let rot = e.rot();
            if !turned_to(&seldom.rot_x, rot[1]) || !turned_to(&seldom.rot_y, rot[0]) {
                return false;
            }
        }
        let mut tags = look.tags.iter();
        sel.filters.iter().all(|f| match f {
            Filter::Gamemode(g, inv) => player.is_some_and(|p| (p.gamemode == *g) != *inv),
            Filter::Type(ty, inv) => e.is(ty) != *inv,
            Filter::TypeTag(_, inv) => tags.next().is_some_and(|t| t.holds(e.type_number())) != *inv,
            Filter::Tag(tag, inv) => e.has_tag(tag) != *inv,
            _ => true,
        })
    }

    /// Whether anybody can find an entity where it is (`Visibility.isAccessible`): not in land that
    /// is not loaded, until that comes in with all that is there.
    pub(super) fn in_sight(&self, look: &Look, e: Seen) -> bool {
        matches!(e, Seen::Player(_)) || self.land_shown(look, e.pos())
    }

    pub(super) fn land_shown(&self, look: &Look, pos: [f64; 3]) -> bool {
        // (This is asked of everybody, and many stand in the same chunk as the one before.)
        let ([x, z], there) = look.land.get();
        if (x..x + 16.0).contains(&pos[0]) && (z..z + 16.0).contains(&pos[2]) {
            return there;
        }
        let [x, z] = [pos[0], pos[2]].map(|v| v.floor() as i32 >> 4);
        let there = self.chunk_shown(ChunkPos { x, z });
        look.land.set(([x, z].map(|c| f64::from(c) * 16.0), there));
        there
    }

    /// The options of a selector that take longer to look at.
    pub(super) fn asks(&self, look: &Look, e: Seen, f: &Filter) -> bool {
        let id = e.id();
        match f {
            Filter::Name(n, inv) => self.is_named(look, e, n) != *inv,
            Filter::Team(team, inv) => {
                let sides = self.teams();
                let on = match e {
                    _ if !sides.any() => None,
                    Seen::Player(p) => sides.team_with(&Holder::Name(p.snap.name.clone())),
                    Seen::Mob(m) => self.mobs_team(m),
                    Seen::Light(e) => sides.team_with(&Holder::Entity(e.uuid)),
                };
                (on.map_or("", |t| t.name.as_str()) == team) != *inv
            }
            Filter::Nbt(c, inv) => self.has_nbt(e, c) != *inv,
            Filter::Scores(list) => {
                let holder = match e {
                    Seen::Player(p) => Holder::Name(p.snap.name.clone()),
                    _ => Holder::Entity(e.uuid()),
                };
                list.iter().all(|(obj, range)| self.score_of(&holder, obj).is_some_and(|v| in_range(range, v as i64)))
            }
            Filter::Advancements(list) => {
                matches!(e, Seen::Player(_))
                    && list.iter().all(|(adv_id, check)| {
                        let adv = &self.cmd.adv;
                        let i = if adv_id.contains(':') { adv.tree.get(adv_id) } else { adv.tree.get(&format!("minecraft:{adv_id}")) };
                        let Some(i) = i else { return false };
                        match check {
                            AdvancementCheck::Done(d) => adv.is_done(id, i) == *d,
                            AdvancementCheck::Criteria(c) => c.iter().all(|(name, d)| adv.crit_state(id, i, name) == Some(*d)),
                        }
                    })
            }
            Filter::Predicate(name, inv) => {
                let ctx = super::predicate::LootCtx { this: Some(id), origin: Some(e.pos()), ..Default::default() };
                // A predicate that does not exist fails, negated or not.
                let test = |c: &Option<Arc<_>>| c.as_ref().is_some_and(|c| self.test_cond(c, &ctx, 1) != *inv);
                match look.predicates.iter().find(|p| std::ptr::eq(p.0, name.as_str())) {
                    Some((_, c)) => test(c),
                    None => test(&crate::game::predicate::CONDITIONS.get(name)),
                }
            }
            _ => true,
        }
    }

    /// `name=`: the plain name. Mobs without one of their own share their type's.
    fn is_named(&self, look: &Look, e: Seen, name: &str) -> bool {
        match e {
            Seen::Player(p) => &*p.snap.name == name,
            Seen::Mob(m) if m.custom_name.is_none() && m.own.is_none() && m.ty != mob::types_gen::id::VILLAGER => {
                let mut known = look.names.borrow_mut();
                if let Some(k) = known.iter().find(|k| k.0 == m.ty) {
                    return k.1;
                }
                let is = mob_name(m).to_plain() == name;
                known.push((m.ty, is));
                is
            }
            _ => self.ent_plain_name(e.id()) == name,
        }
    }

    /// The name an entity has on the scoreboard (player name or UUID).
    pub(in crate::game::sim) fn score_name(&self, id: i32) -> Holder {
        self.holder_here(id).unwrap_or_else(|| Holder::of(""))
    }

    /// The same, if it is a player or in the active level.
    pub(in crate::game::sim) fn holder_here(&self, id: i32) -> Option<Holder> {
        self.seen(id).map(|e| match e {
            Seen::Player(p) => Holder::Name(p.snap.name.clone()),
            _ => Holder::Entity(e.uuid()),
        })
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

    /// `arg_entities`, but where a search finds them only those with this scoreboard tag: for what
    /// does nothing to the others. (The one error may stand for the other, so only if nobody
    /// hears of it.)
    pub(super) fn arg_tagged(&mut self, a: &Args, name: &str, src: &Source, tag: &str) -> CResult<Vec<i32>> {
        let sel = a.sel(name).ok_or_else(|| CmdError::key("argument.entity.notfound.entity"))?;
        // (Of a number of them, or the nearest, any may be without it.)
        let all = matches!(sel.target, Target::Selector(_)) && !sel.current && sel.max >= i32::MAX as usize && !tag.is_empty();
        let list = self.select_with(sel, src, Some(tag).filter(|_| all), false)?;
        #[cfg(test)]
        if all {
            let mut long = self.select(sel, src)?;
            long.retain(|&id| self.in_ent_level(id, |s| s.ent_tags(id).iter().any(|t| **t == *tag)));
            assert_eq!(list, long, "only those with the tag {tag}");
        }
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
        if a.sel(name).is_some_and(|s| s.is_source())
            && let Some(id) = src.entity
            && self.has_ent(id)
        {
            return Ok(id);
        }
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
            return Ok(vec![self.named_account(n, &a.path())?]);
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

/// An entity where it is kept: what a selector asks of it is worked out when it asks.
#[derive(Clone, Copy)]
pub(super) enum Seen<'a> {
    Player(&'a Player),
    Light(&'a Entity),
    Mob(&'a Mob),
}

impl Seen<'_> {
    /// Its place among the entities of its level.
    pub fn place(&self) -> (i32, u32) {
        if let Seen::Player(p) = self { p.level_place() } else { (self.id(), 0) }
    }
    pub fn id(&self) -> i32 {
        match self {
            Seen::Player(p) => p.snap.id,
            Seen::Light(e) => e.listed.id,
            Seen::Mob(m) => m.id,
        }
    }
    fn uuid(&self) -> Uuid {
        match self {
            Seen::Player(p) => p.snap.uuid,
            Seen::Light(e) => e.uuid,
            Seen::Mob(m) => m.uuid,
        }
    }
    pub fn pos(&self) -> [f64; 3] {
        match self {
            Seen::Player(p) => p.feet(),
            Seen::Light(e) => e.pos,
            Seen::Mob(m) => m.pos,
        }
    }
    fn rot(&self) -> [f32; 2] {
        match self {
            Seen::Player(p) => [p.snap.pos.yaw, p.snap.pos.pitch],
            Seen::Light(e) => e.rot,
            Seen::Mob(m) => [m.yaw, m.pitch],
        }
    }
    pub fn bb(&self) -> Aabb {
        match self {
            Seen::Player(p) => p.bb(),
            Seen::Light(e) => e.bb(),
            Seen::Mob(m) => m.bb(),
        }
    }
    /// Its type, or the one a plugin's mob is made from.
    fn type_number(&self) -> u16 {
        match self {
            Seen::Player(_) => mob::types_gen::id::PLAYER,
            Seen::Light(e) => e.ty(),
            Seen::Mob(m) => m.ty,
        }
    }
    /// Whether it is of a type. (A plugin's mob is not of the one it is made from.)
    fn is(&self, ty: &TypeName) -> bool {
        match self {
            Seen::Mob(m) if m.own.is_some() => m.kind_id() == ty.id,
            e => ty.ty == Some(e.type_number()),
        }
    }
    fn alive(&self) -> bool {
        match self {
            Seen::Player(p) => p.alive(),
            Seen::Light(e) => !e.gone,
            Seen::Mob(m) => m.alive(),
        }
    }
    /// `tag=`; none at all with an empty one.
    pub fn has_tag(&self, tag: &str) -> bool {
        let tags = match self {
            Seen::Player(p) if tag.is_empty() => return player_tags(p).next().is_none(),
            Seen::Player(p) => return player_tags(p).any(|t| t == tag),
            Seen::Light(e) => e.more.as_ref().map_or(&[][..], |m| &m.tags),
            Seen::Mob(m) => &m.tags,
        };
        if tag.is_empty() { tags.is_empty() } else { tags.iter().any(|t| **t == *tag) }
    }
    /// Whether its field has all of `wanted`, if that can be seen without writing the field down.
    fn shows(&self, name: &str, wanted: &Tag) -> Option<bool> {
        let tagged = |tags: &[Arc<str>]| match wanted {
            Tag::List(_, w) => !tags.is_empty() && !w.is_empty() && w.iter().all(|w| w.as_str().is_some_and(|w| tags.iter().any(|t| **t == *w))),
            _ => false,
        };
        let has = |data: Option<&Compound>| matches!((data, wanted), (Some(d), Tag::Compound(w)) if d.holds(w));
        let is = |t: Tag| Some(*wanted == t);
        let flag = |on: bool| is(Tag::Byte(on as i8));
        if name == "UUID" {
            let u = self.uuid().as_u128();
            return Some(matches!(wanted, Tag::IntArray(w) if w[..] == [(u >> 96) as i32, (u >> 64) as i32, (u >> 32) as i32, u as i32]));
        }
        match self {
            Seen::Player(p) => {
                let slot = |i: usize, w: &Tag| {
                    let s = &p.inv.slots[i];
                    !s.is_empty() && matches!(w, Tag::Compound(w) if w.0.iter().all(|(k, v)| if k == "Slot" { *v == Tag::Byte(i as i8) } else { s.shows(k, v) }))
                };
                let slots = 0..crate::game::inventory::MAIN_END;
                match (name, wanted) {
                    ("SelectedItem", w) => Some(item_shows(p.inv.held(), w)),
                    ("Inventory", Tag::List(_, w)) if !w.is_empty() => Some(w.iter().all(|w| slots.clone().any(|i| slot(i, w)))),
                    ("OnGround", _) => flag(p.melee.grounded),
                    ("HurtTime", _) => is(Tag::Short(p.hurt_time as i16)),
                    _ => None,
                }
            }
            Seen::Mob(m) => {
                use crate::game::mob::{decor, slot, types_gen::id::ITEM_DISPLAY};
                match (name, wanted) {
                    ("Tags", _) => Some(tagged(&m.tags)),
                    ("data", _) => Some(has(m.custom_data.as_deref())),
                    ("OnGround", _) => flag(m.on_ground),
                    ("HurtTime", _) if m.t.has(mob::MobType::LIVING) => is(Tag::Short(m.hurt_time as i16)),
                    ("Item", w) if decor::is_frame(m.ty) => Some(item_shows(decor::item(m), w)),
                    ("item", w) if m.ty == ITEM_DISPLAY => Some(item_shows(decor::display::item(m), w)),
                    ("equipment", Tag::Compound(w)) if !w.0.is_empty() && m.t.has(mob::MobType::LIVING) => {
                        Some(w.0.iter().all(|(k, v)| slot::NAMES.iter().position(|n| n == k).is_some_and(|s| item_shows(&m.equipment[s], v))))
                    }
                    _ => flag(decor::saved_flag(m, name)?),
                }
            }
            Seen::Light(e) => match (name, &e.body) {
                ("Tags", _) => Some(tagged(e.more.as_ref().map_or(&[], |m| &m.tags))),
                ("data", _) => Some(has(e.more.as_ref().and_then(|m| m.data.as_ref()))),
                ("OnGround", _) => flag(e.on_ground),
                ("Item", Body::Item { stack, .. }) => Some(item_shows(stack, wanted)),
                // (At rest it does not count on by itself.)
                ("Age", Body::Item { .. } | Body::Xp { .. }) if !e.listed.asleep => is(Tag::Short(e.age as i16)),
                ("PickupDelay", Body::Item { pickup_delay, .. }) => is(Tag::Short(*pickup_delay)),
                _ => None,
            },
        }
    }
    /// Its place in the order of a search by place.
    pub fn turn(&self) -> (i64, u64) {
        match self {
            Seen::Player(p) => turn(&p.listed, p.feet()),
            Seen::Light(e) => turn(&e.listed, e.pos),
            Seen::Mob(m) => turn(&m.listed, m.pos),
        }
    }
}

/// `Entity.getDisplayName`: what is shown, with the entity itself in a note under the pointer.
pub(in crate::game::sim) fn names_entity(shown: Text, name: Text, ty: &str, uuid: Uuid) -> Text {
    let mut hover = Compound::new();
    hover.insert("action", Tag::String("show_entity".into()));
    hover.insert("id", Tag::String(ty.into()));
    hover.insert("uuid", Tag::IntArray(uuid_ints(uuid)));
    hover.insert("name", name.0);
    let mut c = shown.into_compound();
    c.insert("hover_event", Tag::Compound(hover));
    Text(Tag::Compound(c))
}

fn player_tags(p: &Player) -> impl Iterator<Item = &str> {
    let list = if let Some(Tag::List(_, v)) = p.extra.get("Tags") { &v[..] } else { &[] };
    list.iter().filter_map(|t| t.as_str())
}

pub(super) fn dist_sqr(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

impl Selector {
    /// Whether who stands at `at` is as far from `from` as its `distance` asks.
    #[inline]
    pub(super) fn reaches(&self, at: [f64; 3], from: [f64; 3]) -> bool {
        self.distance.is_none_or(|(lo, hi)| {
            let d = dist_sqr(at, from);
            !(lo.is_some_and(|l| d < l * l) || hi.is_some_and(|h| d > h * h))
        })
    }
}

/// One that was found, and how far off it is (squared).
#[derive(Clone, Copy)]
pub(super) struct Hit {
    pub id: i32,
    pub dist: f64,
}

/// Which mobs a selector can only mean.
pub(super) enum Kinds {
    None,
    All,
    /// Of these types.
    Some(SmallVec<[u16; 4]>),
}

/// A selector as it is used by one source: whom to look at, and what to ask.
pub(super) struct Look<'a> {
    pub sel: &'a Selector,
    /// Its options from the first on that takes longer to look at.
    slow: &'a [Filter],
    /// It only matters whether there is anybody.
    pub any: bool,
    /// Only those that have this scoreboard tag besides are wanted.
    pub tag: Option<&'a str>,
    /// The selector's predicates (not of `@s`).
    pub predicates: SmallVec<[(&'a str, Option<Arc<crate::game::predicate::Cond>>); 1]>,
    pub pos: [f64; 3],
    /// Only what touches this box.
    pub area: Option<Aabb>,
    /// So many are enough.
    pub limit: usize,
    pub players: bool,
    /// Items, orbs, falling blocks and TNT.
    pub lights: bool,
    pub mobs: Kinds,
    /// The tags of the `type=#` options, in their order.
    tags: Vec<Arc<crate::data::entity_tags::EntityTag>>,
    /// Whether the names of these types are the one asked for.
    names: std::cell::RefCell<Vec<(u16, bool)>>,
    /// Players whom the one who gives the command is not to find.
    pub hidden: Vec<i32>,
    /// Where the chunk asked for last begins, and whether entities can be seen there.
    land: std::cell::Cell<([f64; 2], bool)>,
}

/// (No place is in it.)
const NOWHERE: ([f64; 2], bool) = ([f64::NAN; 2], false);

impl<'a> Look<'a> {
    /// The scoreboard tags whoever is meant must have.
    pub fn tags_asked(&self) -> impl Iterator<Item = &'a str> {
        let tagged = self.sel.filters.iter().filter_map(|f| if let Filter::Tag(t, false) = f { Some(t.as_str()).filter(|t| !t.is_empty()) } else { None });
        tagged.chain(self.tag)
    }

    /// The same of the selector alone, without the tag that is asked for besides.
    pub fn asked_of_all(&self) -> impl Iterator<Item = &'a str> {
        self.sel.filters.iter().filter_map(|f| if let Filter::Tag(t, false) = f { Some(t.as_str()).filter(|t| !t.is_empty()) } else { None })
    }

    /// It can only be of this type.
    fn only_type(&mut self, ty: &TypeName) {
        // (A plugin's mob is of some other type besides.)
        let own = ty.ty.is_none() && ty.id.contains(':');
        self.only(ty.ty.into_iter().collect(), own);
    }

    /// It can only be of these types, or a plugin's mob.
    fn only(&mut self, mut tys: SmallVec<[u16; 4]>, own: bool) {
        use mob::types_gen::id;
        let light = |t: u16| matches!(t, id::ITEM | id::EXPERIENCE_ORB | id::FALLING_BLOCK | id::TNT);
        self.players &= tys.contains(&id::PLAYER);
        self.lights &= tys.iter().any(|t| light(*t));
        if own {
            return;
        }
        tys.retain(|t| *t != id::PLAYER && !light(*t));
        match &mut self.mobs {
            Kinds::None => {}
            Kinds::Some(have) => have.retain(|t| tys.contains(t)),
            all => *all = Kinds::Some(tys),
        }
        if matches!(&self.mobs, Kinds::Some(have) if have.is_empty()) {
            self.mobs = Kinds::None;
        }
    }

    /// `sortAndLimit`.
    fn pick(&self, mut hits: Vec<Hit>) -> Vec<i32> {
        let max = self.sel.max;
        match self.sel.order {
            Order::Arbitrary => {}
            Order::Nearest | Order::Furthest => {
                let sign = if self.sel.order == Order::Nearest { 1.0 } else { -1.0 };
                let nearer = |a: &Hit, b: &Hit| (sign * a.dist).total_cmp(&(sign * b.dist));
                if max == 1 {
                    // (The first of those as near.)
                    return hits.iter().min_by(|a, b| nearer(a, b)).map(|h| h.id).into_iter().collect();
                }
                hits.sort_by(nearer);
            }
            Order::Random => {
                for i in (1..hits.len()).rev() {
                    let j = fastrand::usize(..=i);
                    hits.swap(i, j);
                }
            }
        }
        hits.truncate(max);
        hits.into_iter().map(|h| h.id).collect()
    }
}

/// `createRotationPredicate`: an end that is not given is 0 or 359 (so -1), and a range that
/// ends below its start goes round.
fn turned_to(range: &Option<(Option<f32>, Option<f32>)>, v: f32) -> bool {
    let Some((lo, hi)) = range else { return true };
    let (lo, hi, v) = (wrap_degrees(lo.unwrap_or(0.0)), wrap_degrees(hi.unwrap_or(359.0)), wrap_degrees(v));
    if lo > hi { v >= lo || v <= hi } else { v >= lo && v <= hi }
}

/// An item stack's name (`getHoverName`): the custom one, a written book's title or the
/// item's own.
pub(crate) fn item_name(stack: &ItemStack) -> Text {
    if let Some(n) = stack.component("custom_name") {
        return Text(n.clone());
    }
    let title = stack.component("written_book_content").and_then(|t| t.as_compound()?.get("title")).and_then(|t| match t {
        Tag::Compound(c) => c.str("raw"),
        t => t.as_str(),
    });
    match title {
        Some(title) if !title.trim().is_empty() => Text::plain(title),
        _ => plain_item_name(stack),
    }
}

/// `ItemStack.getItemName`: the name without a custom one.
fn plain_item_name(stack: &ItemStack) -> Text {
    if stack.is_empty() {
        return Text::key("block.minecraft.air");
    }
    let key = |tail: &str| Text::key(&format!("{}.{tail}", item_key(stack.id)));
    match crate::data::items::item(stack.id).name {
        "potion" | "splash_potion" | "lingering_potion" | "tipped_arrow" => {
            // (A potion without anything of its own is written as its name alone.)
            let own = stack.whole("potion_contents");
            let named = match own.as_deref() {
                Some(Tag::Compound(c)) => Some((c.str("custom_name"), c.str("potion"))),
                Some(Tag::String(p)) => Some((None, Some(p.as_str()))),
                _ => None,
            };
            if let Some((custom, potion)) = named {
                let potion = potion.map(|p| p.strip_prefix("minecraft:").unwrap_or(p));
                let base = potion.map(|p| p.strip_prefix("long_").or(p.strip_prefix("strong_")).unwrap_or(p));
                return key(&format!("effect.{}", custom.or(base).unwrap_or("empty")));
            }
        }
        "player_head" => {
            let name = match stack.component("profile") {
                Some(Tag::Compound(p)) => p.str("name"),
                Some(Tag::String(s)) => Some(s.as_str()),
                _ => None,
            };
            if let Some(name) = name {
                return Text::tr("block.minecraft.player_head.named", vec![Text::plain(name)]);
            }
        }
        "shield" => {
            if let Some(color) = stack.component("base_color").and_then(|t| t.as_str()) {
                return key(color);
            }
        }
        "compass" if stack.component("lodestone_tracker").is_some() => return Text::key("item.minecraft.lodestone_compass"),
        _ => {}
    }
    let Some(name) = stack.whole("item_name") else { return Text::empty() };
    // (Of a plugin's item, in each reader's language.)
    let own = crate::plugin::content::get().and_then(|c| c.java_name(stack, &name));
    Text(own.unwrap_or_else(|| name.into_owned()))
}

/// The translation key of an item (`block.minecraft.stone` or `item.minecraft.diamond`).
pub(in crate::game) fn item_key(id: u16) -> String {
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

/// The selector's base position: the source's, with x, y and z replaced where given.
fn sel_pos(sel: &Selector, src: &Source) -> [f64; 3] {
    let mut pos = src.pos;
    for i in 0..3 {
        if let Some(v) = sel.seldom().pos[i] {
            pos[i] = v;
        }
    }
    pos
}

/// The land (x and z) with everybody that a selector can mean and all it asks about them, if that is
/// known beforehand. `from`: the place it is asked from, as far as that is known.
pub(in crate::game::sim) fn only_between(selector: &str, from: [Option<f64>; 3]) -> Option<([f64; 2], [f64; 2])> {
    let mut r = crate::command::reader::Reader::new(selector);
    let sel = crate::command::selector::parse(&mut r, true).ok()?;
    // (A predicate may ask about anything.)
    let near = sel.include_entities && !sel.current && matches!(sel.target, Target::Selector(_)) && !sel.filters.iter().any(|f| matches!(f, Filter::Predicate(..)));
    if r.can_read() || !near {
        return None;
    }
    let own = sel.seldom().pos;
    let [x, _, z] = [0, 1, 2].map(|i| own[i].or(from[i]));
    let area = sel_aabb(&sel, [x?, 0.0, z?])?;
    let (from, to) = ([area.min[0], area.min[2]], [area.max[0], area.max[2]]);
    from.iter().chain(&to).all(|v| v.abs() < 3.0e7).then_some((from, to))
}

/// Whether a selector is about everybody in a level, or in all of them, and can be answered by looking
/// at one area after the other.
pub(in crate::game::sim) fn anywhere(selector: &str) -> bool {
    let mut r = crate::command::reader::Reader::new(selector);
    let Ok(sel) = crate::command::selector::parse(&mut r, true) else { return false };
    let of_all = !sel.current && matches!(sel.target, Target::Selector(_)) && sel_aabb(&sel, [0.0; 3]).is_none();
    // (A predicate may ask about anything.)
    !r.can_read() && of_all && !sel.filters.iter().any(|f| matches!(f, Filter::Predicate(..)))
}

/// Whether a predicate only asks what the land is like at the place it is asked for: that takes one
/// area.
fn about_the_land(test: &str) -> bool {
    let Ok(Tag::Compound(t)) = crate::command::snbt::parse_str(test) else { return false };
    let is = t.str("type").or(t.str("condition")).is_some_and(|k| k.strip_prefix("minecraft:").unwrap_or(k) == "location_check");
    let place = t.compound("predicate").is_some_and(|p| p.0.iter().all(|(k, _)| matches!(k.as_str(), "structures" | "biomes" | "dimension" | "position")));
    is && place && t.0.iter().all(|(k, _)| matches!(k.as_str(), "type" | "condition" | "predicate"))
}

/// What a command of the server's has to do with, if that is known before it runs.
#[derive(Debug, PartialEq)]
pub(in crate::game::sim) enum Asks<'a> {
    /// What is between two places (x and z) of the overworld, and nothing else feels it.
    Between([f64; 2], [f64; 2]),
    /// The same, but it only asks whether anybody is there.
    Near([f64; 2], [f64; 2]),
    /// It looks at everybody (`anywhere`), at the land under each player, or at nobody at all.
    OfAll,
    /// One player gets an advancement.
    Grant(&'a str, &'a str),
    Whatever,
}

/// The commands that plugins run all the time: is there such an entity, let a block fly, give somebody
/// an advancement.
pub(in crate::game::sim) fn asks(line: &str) -> Asks<'_> {
    let line = line.strip_prefix('/').unwrap_or(line);
    if line == "difficulty" {
        return Asks::OfAll;
    }
    if let Some(rest) = line.strip_prefix("advancement grant ") {
        let words: Vec<&str> = rest.split(' ').collect();
        return if let [name, "only", what] = words[..] && !name.starts_with('@') { Asks::Grant(name, what) } else { Asks::Whatever };
    }
    let in_it = line.strip_prefix("execute ").map(|r| r.strip_prefix("in minecraft:overworld ").or(r.strip_prefix("in overworld ")).unwrap_or(r));
    if let Some(selector) = in_it.and_then(|r| r.strip_prefix("if entity ").or(r.strip_prefix("unless entity "))) {
        return match only_between(selector, [None; 3]) {
            Some((from, to)) => Asks::Near(from, to),
            None if anywhere(selector) => Asks::OfAll,
            None => Asks::Whatever,
        };
    }
    if let Some((who, test)) = in_it.and_then(|r| r.strip_prefix("at ")).and_then(|r| r.split_once(" if predicate ").or(r.split_once(" unless predicate "))) {
        return if who.starts_with("@a") && anywhere(who) && about_the_land(test) { Asks::OfAll } else { Asks::Whatever };
    }
    in_it.map_or(Some(line), |r| r.strip_prefix("run ")).and_then(summons).map_or(Asks::Whatever, |at| Asks::Between(at, at))
}

/// Where a `summon` puts an item, an orb, lit TNT or a falling block that is new and has no riders.
fn summons(line: &str) -> Option<[f64; 2]> {
    let mut words = line.strip_prefix("summon ")?.splitn(5, ' ');
    let kind = words.next()?;
    let light = matches!(kind.strip_prefix("minecraft:").unwrap_or(kind), "item" | "experience_orb" | "tnt" | "falling_block");
    let [x, _, z] = [words.next()?, words.next()?, words.next()?].map(|w| w.parse::<f64>().ok().filter(|v| v.abs() < 3.0e7));
    let data = words.next().unwrap_or_default();
    (light && !data.contains("UUID") && !data.contains("Passengers")).then_some([x?, z?])
}

/// Whether vanilla's search of a box ends in an error. It goes through the chunk sections of the box
/// from west to east (`EntitySectionStorage.forEachAccessibleNonEmptySection`), each a number of
/// 22 bits; at the last positive one the numbers it asks for run over, wherever in the box that is.
fn runs_over(area: &Aabb) -> bool {
    let section = |v: f64| (v.floor() as i32 >> 4) as i64;
    let up_to = |s: i64| (s - ((1 << 21) - 1)).div_euclid(1 << 22);
    up_to(section(area.max[0] + 2.0)) > up_to(section(area.min[0] - 2.0) - 1)
}

/// The box a search is limited to (`EntitySelectorParser.getSelector`): of dx, dy and dz, else
/// around the farthest distance.
fn sel_aabb(sel: &Selector, pos: [f64; 3]) -> Option<Aabb> {
    let delta = sel.seldom().delta;
    let (lo, hi) = if delta.iter().any(|d| d.is_some()) {
        let d = delta.map(|d| d.unwrap_or(0.0));
        (d.map(|d| d.min(0.0)), d.map(|d| d.max(0.0) + 1.0))
    } else {
        let far = sel.distance?.1?;
        ([-far; 3], [far + 1.0; 3])
    };
    Some(Aabb { min: std::array::from_fn(|i| pos[i] + lo[i]), max: std::array::from_fn(|i| pos[i] + hi[i]) })
}

/// Whether it can mean players, and whether others.
fn kinds_meant(sel: &Selector) -> (bool, bool) {
    let only = sel.only_type.as_ref().map(|t| t.ty == Some(mob::types_gen::id::PLAYER));
    (only != Some(false), sel.include_entities && only != Some(true))
}

/// Vanilla `isWorldLimited`: a position, box or distance keeps a selector to the source's
/// level.
fn world_limited(sel: &Selector) -> bool {
    let seldom = sel.seldom();
    seldom.pos.iter().chain(&seldom.delta).any(|v| v.is_some()) || sel.distance.is_some()
}

/// Whether a selector finds the players of all levels: only a position, box or distance keeps it
/// to the source's.
fn players_everywhere(sel: &Selector) -> bool {
    !sel.include_entities && !world_limited(sel)
}

/// A mob's name (vanilla `getName()`): its custom name, else its type's.
pub(in crate::game::sim) fn mob_name(m: &mob::Mob) -> Text {
    match &m.custom_name {
        Some(n) => Text((**n).clone()),
        None if m.own.is_some() => match (m.own, crate::plugin::content::get()) {
            (Some(o), Some(c)) => c.names.shown("entity", &o.id, &o.display),
            (o, _) => Text::plain(o.map_or("", |o| o.display.as_str())),
        },
        // `Villager.getTypeName`: the profession's name.
        None if m.ty == mob::types_gen::id::VILLAGER => {
            let prof = mob::kinds::villager::get(m).profession as usize;
            Text::key(&format!("entity.minecraft.villager.{}", mob::kinds::villager::PROFESSIONS.get(prof).copied().unwrap_or("none")))
        }
        None => Text::key(&format!("entity.minecraft.{}", m.t.name)),
    }
}
