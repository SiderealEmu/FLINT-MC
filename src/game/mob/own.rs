//! Mobs of a plugin's own in the world. One is a mob of its base type in everything the game
//! does with it (`Mob::ty`), and `Mob::own` is what its plugin declared of it
//! (`plugin::mobs`): its attributes, name, drops, sounds and look are taken from there.
//!
//! A saved one is a saved mob of the base type with the plugin's id next to it, so a world
//! that loses the plugin keeps its mobs, as plain ones that turn back when it returns
//! (`Mob::missing_own`).

use super::data::{Synced, Value};
use super::spawn::Group;
use super::types_gen::{attr, id, meta};
use super::{Cx, Mob, SpawnReason, types};
use crate::game::ItemStack;
use crate::nbt::{Compound, Tag};
pub use crate::plugin::mobs::{Change, KEY, OwnMob};
use std::sync::Arc;

/// The mob some plugin declared under an id (`gems:ruby_knight`).
pub fn find(id: &str) -> Option<&'static OwnMob> {
    crate::plugin::content::get()?.mob(id)
}

/// The mob that comes out of a spawn egg, one of the game's or a plugin's; None for anything
/// that is no spawn egg. The egg's `entity_data` can name another (`TypedEntityData.getType`).
pub fn hatched_by(s: &ItemStack) -> Option<(u16, Option<&'static OwnMob>)> {
    let usual = match crate::plugin::content::item_id_of(s) {
        Some(id) => {
            let own = find(crate::plugin::mobs::hatches(id)?).filter(|o| o.egg)?;
            (own.ty, Some(own))
        }
        None => (types::by_name(s.info().name.strip_suffix("_spawn_egg")?)?, None),
    };
    match s.component("entity_data").and_then(|t| t.as_compound()).and_then(|c| c.str("id")) {
        Some(name) => named(name),
        None => Some(usual),
    }
}

/// The entity an item makes, whatever item it is (`TypedEntityData.getType`): what its
/// `entity_data` names, which eggs, boats and carts have from the start.
pub fn made_by(s: &ItemStack) -> Option<(u16, Option<&'static OwnMob>)> {
    let of_plugin = || hatched_by(s).filter(|(_, own)| own.is_some() && s.component("entity_data").is_none());
    of_plugin().or_else(|| named(s.whole_component("entity_data")?.as_compound()?.str("id")?))
}

/// What an entity id stands for: one of the game's types, and the plugin's mob if it is one.
pub fn named(name: &str) -> Option<(u16, Option<&'static OwnMob>)> {
    match types::by_name(name.strip_prefix("minecraft:").unwrap_or(name)) {
        Some(ty) => Some((ty, None)),
        None => find(name).map(|o| (o.ty, Some(o))),
    }
}

/// The type of an entity id, a plugin's mob being of the type it is made like.
pub fn type_named(name: &str) -> Option<u16> {
    named(name).map(|(ty, _)| ty)
}

/// An entity type's namespaced id ("minecraft:pig") from the mob registry.
pub fn type_id(ty: u16) -> &'static str {
    static IDS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    let ids = IDS.get_or_init(|| super::types_gen::TYPES.iter().map(|t| &*Box::leak(format!("minecraft:{}", t.name).into_boxed_str())).collect());
    ids.get(ty as usize).copied().unwrap_or("minecraft:pig")
}

impl Mob {
    /// A new mob of a type, or of a plugin's own made like it.
    pub fn new_of(ty: u16, own: Option<&'static OwnMob>, id: i32, pos: [f64; 3], reason: SpawnReason) -> Mob {
        let mut m = Mob::new(ty, id, pos, reason);
        if let Some(own) = own {
            m.become_own(own);
        }
        m
    }

    /// Make a mob that was only just made of its base type one of a plugin's own.
    pub fn become_own(&mut self, own: &'static OwnMob) {
        debug_assert_eq!(self.ty, own.ty);
        self.own = Some(own);
        self.missing_own = None;
        self.own_attributes(own);
        self.set_health(self.max_health());
        super::body::give(self, own);
    }

    fn own_attributes(&mut self, own: &OwnMob) {
        for &(a, v) in &own.attrs {
            self.attrs.set_base(a, v);
        }
    }

    /// The base value an attribute has in a new one of its kind.
    pub fn usual_attr(&self, a: u8) -> Option<f64> {
        self.own.and_then(|o| o.attr(a)).or_else(|| self.attrs.usual(a))
    }

    /// The same, where the game's own code gives it `vanilla`: when it grows up, is tamed and so on.
    pub fn told_attr(&self, a: u8, vanilla: f64) -> f64 {
        self.told(|o| o.attr(a), |c| c.attr(a)).unwrap_or(vanilla)
    }

    /// The attributes of a saved one.
    pub fn load_attributes(&mut self, list: &[Tag]) {
        let mut attrs = self.attrs.clone();
        attrs.load_nbt(list, self.t, |a| self.usual_attr(a));
        self.attrs = attrs;
    }

    /// What plugins say of it: of a mob of their own, or else of all of a kind of the game's.
    #[inline]
    fn told<T>(&self, own: impl FnOnce(&'static OwnMob) -> Option<T>, change: impl FnOnce(&'static Change) -> Option<T>) -> Option<T> {
        self.own.and_then(own).or_else(|| self.attrs.change().and_then(change))
    }
    /// The experience it gives.
    pub fn told_experience(&self) -> Option<i32> {
        self.told(|o| o.experience, |c| c.experience)
    }
    /// Whether neither fire nor lava hurts it.
    #[inline]
    pub fn told_fireproof(&self) -> Option<bool> {
        self.told(|o| o.fireproof.then_some(true), |c| c.fireproof)
    }
    /// Whether daylight sets it on fire.
    #[inline]
    pub fn told_burning(&self) -> Option<bool> {
        self.told(|o| if o.fireproof { Some(false) } else { o.burns }, |c| if c.fireproof == Some(true) { Some(false) } else { c.burns })
    }
    /// The sounds it makes now and then, when it is hurt and when it dies; "" is silence.
    pub fn told_ambient(&self) -> Option<&'static str> {
        self.told(|o| o.ambient.as_deref(), |c| c.ambient.as_deref())
    }
    pub fn told_hurt(&self) -> Option<&'static str> {
        self.told(|o| o.hurt.as_deref(), |c| c.hurt.as_deref())
    }
    pub fn told_death(&self) -> Option<&'static str> {
        self.told(|o| o.death.as_deref(), |c| c.death.as_deref())
    }

    /// The id commands, plugins and saves know its kind by.
    pub fn kind_id(&self) -> &'static str {
        self.own.map_or_else(|| type_id(self.ty), |o| o.id.as_str())
    }

    /// The type clients are shown it as.
    pub fn shown_type(&self) -> u16 {
        if self.looks_like_a_person() { id::MANNEQUIN } else { self.ty }
    }

    pub fn looks_like_a_person(&self) -> bool {
        self.own.is_some_and(|o| o.skin.is_some())
    }
}

/// `Behavior::finalize_spawn` for a mob that may be of a plugin's own: those then get what
/// their plugin gives every new one, over what the game rolled for the base type.
pub fn finalize_spawn(m: &mut Mob, cx: &mut Cx, group: &mut Group) {
    let b = m.b;
    b.finalize_spawn(m, cx, group);
    settle(m);
}

/// The second half of `finalize_spawn`. It comes alone, whatever the game rolled: the zombie that
/// a plugin sends somewhere is not to sit on a chicken now and then.
pub fn settle(m: &mut Mob) {
    // (Horses and the like rolled dice for theirs. A young hoglin still bites like one.)
    for &(a, v) in m.attrs.change().iter().flat_map(|c| &c.attrs) {
        if !(a == attr::ATTACK_DAMAGE && m.is_baby()) {
            m.attrs.set_base(a, v);
        }
        if a == attr::MAX_HEALTH {
            m.set_health(m.max_health());
        }
    }
    let Some(own) = m.own else { return };
    m.jockey = None;
    m.own_attributes(own);
    let health = own.data.get("Health").is_some();
    if !own.data.0.is_empty() {
        let mut saved = super::save::save(m);
        // What it wears by its plugin's word it wears as told, not mixed with what the game
        // gave it to wear.
        if let (Some(Tag::Compound(worn)), Some(told)) = (saved.get_mut("equipment"), own.data.compound("equipment")) {
            worn.0.retain(|(slot, _)| told.get(slot).is_none());
        }
        crate::game::spawner::merge(&mut saved, &own.data);
        if let Some(mut new) = super::save::read(&saved, m.id) {
            super::kinds::carry_over(m, &mut new);
            new.spawn_reason = m.spawn_reason;
            new.pitch = m.pitch;
            *m = new;
        }
    }
    if !health {
        m.set_health(m.max_health());
    }
}

/// The names and values of the attributes clients know a mannequin to have.
fn person_has(a: u8) -> bool {
    types::get(id::MANNEQUIN).attr(a).is_some()
}

/// The synced values every living thing has: the first ones of them all, in the same places.
pub const SHARED: u64 = (1 << meta::AVATAR_PLAYER_MAIN_HAND) - 1;

/// The profile that gives a mannequin a skin out of the Java pack. (A Bedrock connection
/// finds the skin by the same name, see `bedrock::mannequin`.)
fn profile(own: &OwnMob) -> Option<Arc<Tag>> {
    let skin = own.skin.as_ref()?;
    let mut c = Compound::new();
    c.insert("texture", Tag::String(skin.texture.clone()));
    c.insert("model", Tag::String(if skin.slim { "slim" } else { "wide" }.into()));
    Some(Arc::new(Tag::Compound(c)))
}

/// The values clients are sent of a mob that is shown as a person: a mannequin's, with the
/// mob's own where every living thing has them.
pub fn person(m: &Mob) -> Arc<Synced> {
    let real = m.data.snapshot();
    let mut out = Synced::new(id::MANNEQUIN);
    for i in 0..meta::AVATAR_PLAYER_MAIN_HAND {
        out.vals[i as usize] = real.get(i).clone();
    }
    out.set = real.set & SHARED;
    let mut set = |i: u8, v: Value| {
        out.vals[i as usize] = v;
        out.set |= 1 << i;
    };
    set(meta::AVATAR_PLAYER_MODE_CUSTOMISATION, Value::Byte(super::decor::mannequin::ALL_LAYERS));
    set(meta::AVATAR_PLAYER_MAIN_HAND, Value::Int(!m.left_handed as i32));
    set(meta::MANNEQUIN_DESCRIPTION, Value::Text(None));
    if let Some(p) = m.own.and_then(profile) {
        set(meta::MANNEQUIN_PROFILE, Value::Profile(p));
    }
    // What only Bedrock is told of any mob.
    out.grown = person_scale(m) as f32;
    (out.riding, out.dressed, out.leash, out.bed_facing) = (real.riding, real.dressed, real.leash, real.bed_facing);
    (out.ranged, out.charged, out.charge, out.target) = (real.ranged, real.charged, real.charge, real.target);
    Arc::new(out)
}

/// A baby is a person of half the size, since mannequins have no young.
fn person_scale(m: &Mob) -> f64 {
    m.attrs.get(attr::SCALE) * if m.is_baby() { 0.5 } else { 1.0 }
}

/// The attributes a client is sent of one shown as a person: those a mannequin has.
pub fn person_attributes(m: &Mob, mut list: Vec<(u8, f64, Vec<super::attrs::Modifier>)>) -> Vec<(u8, f64, Vec<super::attrs::Modifier>)> {
    list.retain(|(a, ..)| person_has(*a) && *a != attr::SCALE);
    list.push((attr::SCALE, person_scale(m), Vec::new()));
    list
}

/// Whether a mob may turn into one of another type by itself (a drowning zombie, a piglin
/// out of the Nether): one of a plugin's own stays what it is.
pub fn turns(m: &Mob) -> bool {
    m.own.is_none()
}

/// A young, split off or called up mob of the same type is one of the same plugin mob.
pub fn like(parent: &Mob, child: &mut Mob) {
    if let Some(own) = parent.own.filter(|o| o.ty == child.ty && child.own.is_none()) {
        child.become_own(own);
    }
}
