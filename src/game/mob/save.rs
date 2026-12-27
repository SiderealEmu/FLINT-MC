//! Saving and loading mobs in vanilla's entity format (26.x `Entity.saveWithoutId`,
//! `LivingEntity`/`Mob`/`AgeableMob`/`Animal.addAdditionalSaveData`, then the type's own
//! fields through `Behavior::save`/`load`), as entity region files hold them.

use super::types_gen::{base, meta};
use super::{DROP_CHANCE, Leash, Mob, MobType, SpawnReason, own, slot, types};
use crate::game::ItemStack;
use crate::nbt::{Compound, Picked, Tag, Want};
use std::sync::Arc;
use uuid::Uuid;

fn doubles(v: [f64; 3]) -> Tag {
    Tag::List(6, v.iter().map(|&d| Tag::Double(d)).collect())
}

pub fn uuid_tag(u: Uuid) -> Tag {
    let b = u.as_u128();
    Tag::IntArray(vec![(b >> 96) as u32 as i32, (b >> 64) as u32 as i32, (b >> 32) as u32 as i32, b as u32 as i32])
}

pub fn uuid_of(t: &Tag) -> Option<Uuid> {
    Some(Uuid::from_u128(t.ints::<4>()?.iter().fold(0u128, |acc, &x| (acc << 32) | x as u32 as u128)))
}

/// `Pos` as `Entity.load` takes it.
pub fn read_pos(c: &Compound) -> Option<[f64; 3]> {
    let [x, y, z] = c.numbers::<3>("Pos").filter(|p| p.iter().all(|v| !v.is_nan()))?;
    Some([x.clamp(-3.0000512e7, 3.0000512e7), y.clamp(-2.0e7, 2.0e7), z.clamp(-3.0000512e7, 3.0000512e7)])
}

/// `Motion` as `Entity.load` takes it.
pub fn read_motion(c: &Compound) -> [f64; 3] {
    c.numbers::<3>("Motion").unwrap_or_default().map(|v| if v.is_nan() || v.abs() > 10.0 { 0.0 } else { v })
}

/// `Entity.TAG_LIST_CODEC`, put into a set.
pub fn read_tags(c: &Compound) -> Vec<Arc<str>> {
    let mut tags: Vec<Arc<str>> = Vec::new();
    for t in c.list("Tags").unwrap_or_default().iter().filter_map(Tag::as_str).take(1024) {
        if !tags.iter().any(|x| **x == *t) {
            tags.push(t.into());
        }
    }
    tags
}

fn byte(on: bool) -> Tag {
    Tag::Byte(on as i8)
}

/// Why a mob was in the world at first (`Mob::first_reason`), for plugins: no field of vanilla's,
/// so it is only there where plugins run.
const REASON: &str = "flint:spawn_reason";

/// The only players who are shown an entity (`Mob::seen_by`): a list of UUIDs. Not a field of
/// vanilla's either; only a plugin's entities have it.
pub const SEEN_BY: &str = "flint:seen_by";

/// Whether an entity is not kept with its chunk (`Mob::unsaved`). It is told all the same: one that
/// goes to another dimension is made anew there from this.
const UNSAVED: &str = "flint:unsaved";

pub fn save_unsaved(c: &mut Picked, unsaved: bool) {
    c.put_some(UNSAVED, || unsaved.then_some(Tag::Byte(1)));
}

pub fn read_unsaved(c: &Compound) -> bool {
    c.flag(UNSAVED)
}

pub fn save_seen_by(c: &mut Picked, by: Option<&[Uuid]>) {
    c.put_some(SEEN_BY, || by.map(uuid_list));
}

pub fn uuid_list(all: &[Uuid]) -> Tag {
    Tag::List(11, all.iter().map(|&u| uuid_tag(u)).collect())
}

pub fn read_seen_by(c: &Compound) -> Option<Arc<[Uuid]>> {
    Some(c.list(SEEN_BY)?.iter().filter_map(uuid_of).collect())
}

/// `save`, and why it came where `plugins` run, which may ask for it when it is back.
pub fn save_known(m: &Mob, plugins: bool) -> Compound {
    save_some(m, plugins, Want::ALL)
}

/// A mob as vanilla saves it, with its `id`.
pub fn save(m: &Mob) -> Compound {
    save_some(m, false, Want::ALL)
}

/// What every entity and living thing writes here itself; all else may come from its kind.
/// (`only_what_is_asked_for` holds it against every kind.)
const GENERAL: &[&str] = &[
    "id", "Pos", "Motion", "Rotation", "fall_distance", "Fire", "Air", "OnGround", "Invulnerable", "PortalCooldown", "invulnerable_time", "UUID", "CustomName",
    "CustomNameVisible", "Silent", "NoGravity", "Glowing", "TicksFrozen", "HasVisualFire", "Tags", "data", "Health", "HurtTime", "DeathTime", "AbsorptionAmount", "attributes",
    "active_effects", "equipment", "NoAI", "PersistenceRequired", "Brain", "Passengers",
];

/// The fields of a mob's save that somebody asks for (there may be more). `plugins`: also why it
/// was in the world at first.
pub fn save_some(m: &Mob, plugins: bool, want: Want) -> Compound {
    let mut c = Picked::new(want);
    c.put("id", || Tag::String(format!("minecraft:{}", m.t.name)));
    c.put_some(own::KEY, || Some(Tag::String(m.own.map(|o| o.id.as_str()).or(m.missing_own.as_deref())?.into())));
    save_seen_by(&mut c, m.seen_by.as_deref());
    save_unsaved(&mut c, m.unsaved);
    // Entity
    c.put("Pos", || doubles(m.pos));
    c.put("Motion", || doubles(m.vel));
    c.put("Rotation", || Tag::List(5, vec![Tag::Float(m.yaw), Tag::Float(m.pitch)]));
    c.put("fall_distance", || Tag::Double(m.fall_distance));
    c.put("Fire", || Tag::Short(m.fire_ticks as i16));
    c.put("Air", || Tag::Short(m.air as i16));
    c.put("OnGround", || byte(m.on_ground));
    c.put("Invulnerable", || byte(m.invulnerable));
    c.put("PortalCooldown", || Tag::Int(m.portal.cooldown));
    c.put_some("invulnerable_time", || (m.spared > 0).then(|| Tag::Int(m.spared)));
    c.put("UUID", || uuid_tag(m.uuid));
    c.put_some("CustomName", || m.custom_name.as_ref().map(|n| (**n).clone()));
    c.put_some("CustomNameVisible", || m.data.bool(meta::ENTITY_CUSTOM_NAME_VISIBLE).then(|| byte(true)));
    c.put_some("Silent", || m.silent.then(|| byte(true)));
    c.put_some("NoGravity", || m.no_gravity.then(|| byte(true)));
    c.put_some("Glowing", || m.glowing.then(|| byte(true)));
    c.put_some("TicksFrozen", || (m.frozen_ticks > 0).then(|| Tag::Int(m.frozen_ticks)));
    c.put_some("HasVisualFire", || m.visual_fire.then(|| byte(true)));
    c.put_some("Tags", || tag_list(&m.tags));
    c.put_some("data", || m.custom_data.as_ref().map(|d| Tag::Compound((**d).clone())));
    if m.t.has(MobType::LIVING) {
        // `LivingEntity` only; other entities have no such field.
        c.put("current_impulse_context_reset_grace_time", || Tag::Int(m.impulse.0));
        c.put_some("current_explosion_impact_pos", || m.impulse.1.as_ref().map(|p| doubles(**p)));
        save_living(m, &mut c);
    } else if m.t.is_a(base::LEASHABLE) {
        // Boats keep their lead too (`AbstractBoat.addAdditionalSaveData`).
        c.put_some("leash", || leash_tag(m));
    }
    if want.beyond(GENERAL) {
        if let Some(r) = &m.raider {
            super::kinds::raider::save(r, &mut c.data);
        }
        m.b.save(m, &mut c.data);
    }
    // `LivingEntity.addAdditionalSaveData`: the memories a brain keeps (`Brain.pack`); every
    // living thing has a brain, if an empty one.
    if m.t.has(MobType::LIVING) {
        c.put("Brain", || Tag::Compound(m.ai.mind.save()));
        if plugins && m.first_reason() != SpawnReason::Load {
            c.put(REASON, || Tag::String(m.first_reason().name().into()));
        }
    }
    c.data
}

/// Scoreboard tags: vanilla keeps them in a HashSet and saves them in its order.
pub fn tag_list(tags: &[Arc<str>]) -> Option<Tag> {
    let mut tags: Vec<String> = Some(tags).filter(|t| !t.is_empty())?.iter().map(|t| t.to_string()).collect();
    crate::nbt::java_set_order(&mut tags);
    Some(Tag::List(8, tags.into_iter().map(Tag::String).collect()))
}

/// `writeLeashData` (`LeashData.CODEC`): a knot is saved as its fence block, any other
/// holder by UUID.
fn leash_tag(m: &Mob) -> Option<Tag> {
    Some(match m.leash.as_ref()? {
        Leash::Knot(p) | Leash::Tied(_, p) => Tag::IntArray(p.to_vec()),
        Leash::Uuid(u) | Leash::Entity(_, u) => {
            let mut l = Compound::new();
            l.insert("UUID", uuid_tag(*u));
            Tag::Compound(l)
        }
    })
}

/// `readLeashData`: a lead in the data waits for its holder (`leash::tick` finds it).
fn load_leash(m: &mut Mob, c: &Compound) {
    // (One of two codecs has to fit, and a list too long fits none.)
    let fits = |t: &Tag, n: usize| crate::game::codec::ints(t, n).err.is_none();
    m.leash = match c.get("leash") {
        Some(Tag::Compound(l)) => l.get("UUID").filter(|t| fits(t, 4)).and_then(uuid_of).map(Leash::Uuid),
        t => t.filter(|t| fits(t, 3)).and_then(Tag::ints).map(Leash::Knot),
    };
}

fn save_living(m: &Mob, c: &mut Picked) {
    c.put("Health", || Tag::Float(m.health));
    c.put("HurtTime", || Tag::Short(m.hurt_time as i16));
    c.put("DeathTime", || Tag::Short(m.death_time as i16));
    if let Some((_, uuid)) = m.last_hurt_by_player {
        c.put("last_hurt_by_player", || uuid_tag(uuid));
        c.put("last_hurt_by_player_memory_time", || Tag::Int(m.last_hurt_by_player_time));
    }
    if let Some(uuid) = m.last_hurt_by_uuid {
        c.put("last_hurt_by_mob", || uuid_tag(uuid));
        c.put("ticks_since_last_hurt_by_mob", || Tag::Int(m.age.wrapping_sub(m.last_hurt_by_mob_time) as i32));
    }
    c.put("AbsorptionAmount", || Tag::Float(m.absorption));
    c.put("attributes", || m.attrs.to_nbt(m.t, m.age > 0, |a| m.usual_attr(a)));
    c.put_some("active_effects", || (!m.effects.is_empty()).then(|| Tag::List(10, m.effects.iter().map(|e| Tag::Compound(e.write())).collect())));
    c.put("FallFlying", || byte(m.data.flag(meta::ENTITY_SHARED_FLAGS, super::data::flag::FALL_FLYING)));
    c.put_some("sleeping_pos", || super::sleep::bed(m).map(|bed| Tag::IntArray(bed.to_vec())));
    // One entry for each slot that has something to tell, if any has.
    let slots = |of: &dyn Fn(usize) -> Option<Tag>| {
        let c = Compound::of(slot::NAMES.iter().enumerate().filter_map(|(s, name)| Some((name.to_string(), of(s)?))).collect());
        (!c.0.is_empty()).then_some(Tag::Compound(c))
    };
    c.put_some("equipment", || slots(&|s| (!m.equipment[s].is_empty()).then(|| Tag::Compound(m.equipment[s].to_nbt()))));
    c.put_some("locator_bar_icon", || m.locator_icon.as_ref().map(|icon| Tag::Compound((**icon).clone())));
    if !m.t.is_a(base::MOB) {
        return;
    }
    // Mob
    c.put("CanPickUpLoot", || byte(m.b.can_pick_up_loot(m)));
    c.put("PersistenceRequired", || byte(m.persistent));
    c.put("LeftHanded", || byte(m.left_handed));
    if let Some(l) = &m.death_loot {
        c.put_some("DeathLootTable", || l.0.clone().map(Tag::String));
        c.put_some("DeathLootTableSeed", || (l.1 != 0).then_some(Tag::Long(l.1)));
    }
    c.put_some("NoAI", || m.no_ai.then(|| byte(true)));
    c.put_some("drop_chances", || slots(&|s| Some(m.drop_chances[s]).filter(|&ch| ch != DROP_CHANCE).map(Tag::Float)));
    c.put_some("leash", || leash_tag(m));
    if let Some((p, r)) = m.home {
        c.put("home_pos", || Tag::IntArray(p.to_vec()));
        c.put("home_radius", || Tag::Int(r));
    }
    if m.t.is_a(base::AGEABLEMOB) && m.b.can_be_a_baby(m) {
        c.put("Age", || Tag::Int(m.baby_age));
        c.put("ForcedAge", || Tag::Int(m.forced_age));
        c.put("AgeLocked", || byte(m.data.bool(meta::AGEABLE_MOB_AGE_LOCKED)));
    }
    if m.t.is_a(base::ANIMAL) {
        c.put("InLove", || Tag::Int(m.in_love));
        c.put_some("LoveCause", || m.love_cause.map(uuid_tag));
    }
    if m.t.is_a(base::TAMABLEANIMAL) {
        c.put_some("Owner", || m.owner.map(uuid_tag));
        c.put("Sitting", || byte(m.sitting));
    }
    if m.t.is_a(base::NEUTRALMOB) {
        c.put("anger_end_time", || Tag::Long(m.anger_end));
        c.put_some("angry_at", || m.angry_at.map(uuid_tag));
    }
}

/// What a mob that comes with new land is like that others are not. Vanilla keeps it in the chunk as
/// saved data until the land is done, and what is read back has no more health than its maximum, which
/// `finalizeSpawn` may have made lower (horses, llamas); and a pillager picks up what lies about only
/// once it was read (`readAdditionalSaveData`).
pub fn read_back(m: &mut Mob) {
    m.set_health(m.health);
    if m.ty == super::types_gen::id::PILLAGER {
        m.can_pick_up_loot = true;
    }
}

/// A saved mob back as a live one with a new entity id. None for types Flint does not keep
/// as mobs, for players and fishing bobbers, and for broken data.
pub fn load(c: &Compound, id: i32) -> Option<Mob> {
    let t = types::get(own::named(c.str("id")?)?.0);
    // Lightning and leash knots are never saved, but come from `/summon` data all the same.
    if t.has(MobType::SAVE) || t.has(MobType::SUMMON) { read(c, id) } else { None }
}

/// What stands for "this many ticks from now" in `Mob.anger_end` until `anger_from_now`.
const ANGER_TIME: i64 = i64::MIN + (1 << 31);

/// A mob that `AngerTime` made angry is so from now on.
pub fn anger_from_now(m: &mut Mob, now: i64) {
    if m.anger_end < ANGER_TIME + (1 << 31) {
        m.anger_end = now + (m.anger_end - ANGER_TIME);
    }
}

/// `load` for data written into a mob that is there: some of it does more where it is something new.
pub fn load_over(c: &Compound, old: &Mob) -> Option<Mob> {
    let t = types::get(own::named(c.str("id")?)?.0);
    if !t.has(MobType::SAVE) && !t.has(MobType::SUMMON) {
        return None;
    }
    let mut m = read_from(c, old.id, Some(old))?;
    if m.ty == super::types_gen::id::SULFUR_CUBE && old.is_baby() && !m.is_baby() {
        // (Its size is read before its age, `ageBoundaryReached`.)
        let b = m.b;
        b.age_boundary_reached(&mut m);
    }
    Some(m)
}

/// `load` for any type, also those that are never saved to disk.
pub fn read(c: &Compound, id: i32) -> Option<Mob> {
    read_from(c, id, None)
}

fn read_from(c: &Compound, id: i32, old: Option<&Mob>) -> Option<Mob> {
    let (ty, mut kind) = own::named(c.str("id")?)?;
    // One of a plugin's own, saved as what it is made like. Its plugin may be gone, or have
    // made it like something else meanwhile.
    let saved = c.str(own::KEY).filter(|_| kind.is_none());
    kind = kind.or_else(|| own::find(saved?).filter(|o| o.ty == ty));
    // Vanilla reads a missing position as the origin (/summon passengers have none).
    let pos = read_pos(c).unwrap_or_default();
    let mut m = Mob::new_of(ty, kind, id, pos, SpawnReason::Load);
    if let Some(old) = old.filter(|o| o.ty == ty) {
        // What is only looked at again when it changes (`setAge`, `onSyncedDataUpdated`).
        if m.t.is_a(base::AGEABLEMOB) {
            m.baby_age = old.baby_age;
            m.data.set_bool(meta::AGEABLE_MOB_BABY, old.is_baby());
        } else if ty == super::types_gen::id::PHANTOM {
            m.data.set_int(meta::PHANTOM_ID_SIZE, old.data.int(meta::PHANTOM_ID_SIZE));
        }
    }
    m.missing_own = saved.filter(|_| kind.is_none()).map(Into::into);
    m.came_as = c.str(REASON).and_then(SpawnReason::named);
    m.seen_by = read_seen_by(c);
    m.unsaved = read_unsaved(c);
    m.old_pos = pos;
    m.tracker.force = true;
    // (`Shulker.setDeltaMovement` does nothing.)
    if m.ty != super::types_gen::id::SHULKER {
        m.vel = read_motion(c);
    }
    if let Some(r) = c.numbers::<2>("Rotation") {
        let [y, p] = r.map(|v| if (v as f32).is_finite() { v as f32 } else { 0.0 });
        m.turn_head(y);
        (m.old_yaw, m.body_yaw) = (y, y);
        m.yaw = y % 360.0;
        m.pitch = (p % 360.0).clamp(-90.0, 90.0);
        m.old_look[1] = m.pitch;
    }
    m.fall_distance = c.float("fall_distance").or_else(|| c.float("FallDistance")).unwrap_or(0.0);
    m.fire_ticks = c.short("Fire").unwrap_or(0) as i32;
    m.visual_fire = c.flag("HasVisualFire");
    m.spared = c.int("invulnerable_time").unwrap_or(0) as i32;
    if let Some(a) = c.int("Air") {
        super::motion::set_air(&mut m, a as i32);
    }
    m.on_ground = c.flag("OnGround");
    m.invulnerable = c.flag("Invulnerable");
    m.portal.cooldown = c.int("PortalCooldown").unwrap_or(0) as i32;
    if let Some(u) = c.get("UUID").and_then(uuid_of) {
        m.uuid = u;
    }
    if let Some(n) = c.get("CustomName") {
        m.set_custom_name(Some(Arc::new(n.clone())));
    }
    m.data.set_bool(meta::ENTITY_CUSTOM_NAME_VISIBLE, c.flag("CustomNameVisible"));
    m.set_silent(c.flag("Silent"));
    m.set_no_gravity(c.flag("NoGravity"));
    m.glowing = c.flag("Glowing");
    m.set_shared_flag(super::data::flag::GLOWING, m.glowing);
    m.frozen_ticks = c.int("TicksFrozen").unwrap_or(0) as i32;
    m.data.set_int(meta::ENTITY_TICKS_FROZEN, m.frozen_ticks);
    m.tags = read_tags(c).into();
    m.custom_data = c.compound("data").filter(|d| !d.0.is_empty()).map(|d| Box::new(d.clone()));
    super::duty::load(&mut m);
    if m.t.has(MobType::LIVING) {
        load_living(&mut m, c);
    } else if m.t.is_a(base::LEASHABLE) {
        load_leash(&mut m, c);
    }
    if let Some(r) = &mut m.raider {
        super::kinds::raider::load(r, c);
    }
    let b = m.b;
    b.load(&mut m, c);
    super::kinds::shulker::settle(&mut m);
    if let Some(Tag::Compound(brain)) = c.get("Brain") {
        m.ai.mind.load(brain);
    }
    Some(m)
}

/// Fields vanilla takes over from data only if they are there and can be read: a mob that is
/// there already keeps those it has.
pub fn keep_unread(old: &Mob, c: &mut Compound) {
    use super::types_gen::id;
    if old.t.has(MobType::LIVING) {
        // `AttributeMap.apply`: attributes and modifiers it says nothing about stay.
        let mut all = old.attrs.clone();
        super::kinds::cube::attrs_before(old.ty, &mut all, c);
        all.load_nbt(c.list("attributes").unwrap_or(&[]), old.t, |a| old.usual_attr(a));
        c.insert("attributes", all.to_nbt(old.t, old.age > 0, |a| old.usual_attr(a)));
        // (Of one that can be read, only the memories it names are left.)
        if c.compound("Brain").and_then(|b| b.compound("memories")).is_none() {
            c.insert("Brain", Tag::Compound(old.ai.mind.save()));
        }
    }
    let number = |c: &Compound, k: &str| c.long(k).is_some();
    let saved = save(old);
    // (`VariantUtils.readVariant(..).ifPresent(..)`: a variant nobody knows changes nothing.)
    let (coat, voice) = match old.ty {
        id::CAT => ("cat_variant", "cat_sound_variant"),
        id::CHICKEN => ("chicken_variant", "chicken_sound_variant"),
        id::COW => ("cow_variant", "cow_sound_variant"),
        id::PIG => ("pig_variant", "pig_sound_variant"),
        id::WOLF => ("wolf_variant", "wolf_sound_variant"),
        id::FROG => ("frog_variant", ""),
        id::ZOMBIE_NAUTILUS => ("zombie_nautilus_variant", ""),
        id::PAINTING => ("painting_variant", ""),
        _ => ("", ""),
    };
    for (key, registry) in [("variant", coat), ("sound_variant", voice)] {
        let known = |c: &Compound| c.str(key).is_some_and(|n| super::kinds::animal::variant_id(registry, n).is_some());
        if !registry.is_empty() && !known(c) && let Some(t) = saved.get(key) {
            c.insert(key, t.clone());
        }
    }
    let (key, read) = match old.ty {
        id::CHICKEN => ("EggLayTime", number(c, "EggLayTime")),
        id::ARMADILLO => ("scute_time", number(c, "scute_time")),
        id::ENDER_DRAGON => ("DragonPhase", number(c, "DragonPhase")),
        id::CREAKING => ("home_pos", c.ints::<3>("home_pos").is_some()),
        id::ARMOR_STAND => ("Pose", c.compound("Pose").is_some()),
        id::TEXT_DISPLAY => ("text", c.get("text").is_some_and(|t| saved.get("text") == Some(t) || crate::game::component_format::text(t).val.is_some())),
        id::MANNEQUIN => ("profile", c.get("profile").and_then(super::decor::mannequin::read_profile).is_some()),
        id::VILLAGER | id::PILLAGER | id::PIGLIN | id::ALLAY => ("Inventory", c.list("Inventory").is_some()),
        id::SPAWNER_MINECART => ("SpawnData", c.compound("SpawnData").and_then(crate::game::spawner::SpawnData::read).is_some()),
        // (Data lights a creeper, and never puts it out.)
        id::CREEPER => ("ignited", c.flag("ignited")),
        _ => return,
    };
    if !read && let Some(t) = saved.get(key) {
        c.insert(key, t.clone());
    }
}

/// `Entity.load` on a mob that is there already (`/data merge entity`): `new` was made from
/// the data and takes the place of `old`. What is not in the data goes on as it was, and the
/// viewers hear of what changed, nothing else.
pub fn carry_on(mut old: Mob, new: &mut Mob) {
    super::vehicle::minecart::command_read(&old, new);
    // What its kind keeps, if the data says nothing new of that.
    if !matches!(old.kind, super::kinds::Kind::None) {
        let said = save(new);
        let version = super::vehicle::chest(new).map_or(0, |c| c.version);
        let read = std::mem::replace(&mut new.kind, old.kind.clone());
        if save(new) != said {
            // Read into what is there, so that what data does not speak of stays (how far a creeper
            // has swollen, whom a cloud has touched).
            let mut there = new.clone();
            new.b.load(&mut there, &said);
            new.kind = if save(&there) == said { there.kind } else { read };
            // (That there are other things in its chest by now was noted there.)
            if let Some(chest) = super::vehicle::chest_mut(new) {
                chest.version = version;
            }
        }
    }
    let settled = super::kinds::villager::finalized(new);
    // (Camels say they are tame, and are once that was read.)
    let camel = matches!(new.ty, super::types_gen::id::CAMEL | super::types_gen::id::CAMEL_HUSK).then(|| super::kinds::horse::flagged_tame(new));
    let same = load(&save(&old), old.id).map_or_else(|| super::data::Data::new(new.ty), |m| m.data);
    if camel.is_some() && new.pose() != super::data::pose::SITTING {
        // (`LastPoseTick` makes it sit, but not get up.)
        new.set_pose(old.pose());
    }
    if super::sleep::bed(new).is_none() && super::sleep::sleeping(&old) {
        // (Without its bed in the data it still lies there.)
        new.set_pose(old.pose());
    }
    if new.effects.is_empty() && !old.effects.is_empty() {
        // (Nothing tells clients that its effects are gone until it has another one.)
        for key in [meta::LIVING_ENTITY_EFFECT_PARTICLES, meta::LIVING_ENTITY_EFFECT_AMBIENCE] {
            new.data.set(key, same.get(key).clone());
        }
        for flag in [super::data::flag::INVISIBLE, super::data::flag::GLOWING] {
            if same.flag(meta::ENTITY_SHARED_FLAGS, flag) {
                new.set_shared_flag(flag, true);
            }
        }
    }
    new.data = {
        let mut data = std::mem::replace(&mut old.data, super::data::Data::new(new.ty));
        data.become_like(&new.data, &same);
        data
    };
    if new.t.has(MobType::LIVING) {
        // (`setHealth` cuts it to what it may be by now, also where the data says nothing of it.)
        new.data.set_float(meta::LIVING_ENTITY_HEALTH, new.health);
    }
    if new.effects.is_empty() && old.effects.is_empty() {
        // (`setGlowingTag`: the glow of an effect that data took away goes with the next data.)
        new.set_shared_flag(super::data::flag::GLOWING, new.glowing);
    }
    if new.t.is_a(base::TAMABLEANIMAL) {
        // (Reading makes those sit at once that were told to.)
        new.set_in_sitting_pose(new.sitting);
    }
    if let Some(tame) = camel {
        super::kinds::horse::set_tamed(new, tame);
    }
    if new.ty == super::types_gen::id::GOAT {
        let body = std::mem::replace(&mut new.body_yaw, old.body_yaw);
        new.turn_head(new.yaw);
        new.body_yaw = body;
    }
    if settled {
        // (Data says what a villager is, so reading it settles that, also where it's the same.)
        super::kinds::villager::set_finalized(new, true);
    }
    new.attrs.keep_transient(&old.attrs);
    new.attrs.told_like(&old.attrs);
    (new.boots_at, new.fx) = (old.boots_at, old.fx.take());
    if new.own.map(|o| &o.id) == old.own.map(|o| &o.id) {
        new.body = old.body.take();
    }
    new.tracker = std::mem::take(&mut old.tracker);
    // (Viewers hear of other gear with its next tick, `detectEquipmentUpdates`.)
    new.equipment_dirty = old.equipment_dirty || new.equipment != old.equipment;
    // (A lead that is still in the data finds its holder again with the next tick, and is told then.)
    new.tracker.leash |= new.leash.is_none() && old.leash.is_some_and(|l| l.holder().is_some());
    new.tracker.force = true;
    new.viewers = std::mem::take(&mut old.viewers);
    new.rng = old.rng.clone();
    if new.ty != super::types_gen::id::AREA_EFFECT_CLOUD {
        new.age = old.age; // (A cloud's is in its data.)
    }
    (new.water, new.lava, new.in_powder_snow) = (old.water, old.lava, old.in_powder_snow);
    (new.h_collision, new.v_collision, new.v_collision_below, new.support) = (old.h_collision, old.v_collision, old.v_collision_below, old.support);
    (new.move_dist, new.fly_dist, new.next_step) = (old.move_dist, old.fly_dist, old.next_step);
    (new.jumping, new.no_jump_delay, new.speed) = (old.jumping, old.no_jump_delay, old.speed);
    (new.xxa, new.yya, new.zza) = (old.xxa, old.yya, old.zza);
    (new.invulnerable_time, new.last_hurt) = (old.invulnerable_time, old.last_hurt);
    // (It was read as if the mob were new.)
    new.last_hurt_by_mob_time = new.last_hurt_by_mob_time.wrapping_add(old.age);
    if new.last_hurt_by_uuid == old.last_hurt_by_uuid {
        new.last_hurt_by_mob = old.last_hurt_by_mob;
    }
    if new.last_hurt_by_player.map(|p| p.1) == old.last_hurt_by_player.map(|p| p.1) {
        new.last_hurt_by_player = old.last_hurt_by_player;
    }
    (new.last_hurt_mob, new.last_hurt_mob_time) = (old.last_hurt_mob, old.last_hurt_mob_time);
    (new.last_damage, new.last_damage_tick) = (old.last_damage, old.last_damage_tick);
    (new.no_action_time, new.ambient_sound_time, new.swing) = (old.no_action_time, old.ambient_sound_time, old.swing);
    (new.spawn_reason, new.xp_reward) = (old.spawn_reason, old.xp_reward);
    if new.team != old.team {
        new.team = old.team.clone();
    }
    // How it moved last, what it is in the middle of.
    (new.last_known_pos, new.known_speed, new.old_look) = (old.last_known_pos, old.known_speed, [old.old_look[0], new.pitch]);
    (new.on_ground_no_blocks, new.minor_h_collision, new.stuck) = (old.on_ground_no_blocks, old.minor_h_collision, old.stuck);
    (new.crystal_intensity, new.last_crystal_tick, new.was_in_powder_snow) = (old.crystal_intensity, old.last_crystal_tick, old.was_in_powder_snow);
    (new.swimming, new.sprinting, new.crouching) = (old.swimming, old.sprinting, old.crouching);
    (new.extinguish_cooldown, new.stuck_things, new.portal.inside) = (old.extinguish_cooldown, old.stuck_things, old.portal.inside);
    (new.fresh, new.unheard) = (old.fresh, old.unheard);
    new.moves = std::mem::take(&mut old.moves);
    // (Health does not bring back who has died.)
    new.dead = old.dead;
    if old.has_rare() {
        (new.using, new.stabbed) = (old.using, std::mem::take(&mut old.stabbed));
        (new.in_boat, new.dry_below, new.steer) = (old.in_boat, old.dry_below, old.steer.take());
        new.glided = old.glided;
        (new.forced_age_timer, new.age_lock_timer, new.jockey) = (old.forced_age_timer, old.age_lock_timer, old.jockey.take());
        (new.errand, new.hunt, new.lit) = (old.errand.take(), old.hunt.take(), old.lit.take());
        (new.stays_until, new.no_jumps_until, new.keeps_job_until) = (old.stays_until, old.no_jumps_until, old.keeps_job_until);
    }
    // The goals it is busy with. (Other gear can mean other goals.)
    if new.ai.brain.is_some() && old.ai.brain.is_some() {
        // A brain is made anew from its memories in vanilla too, but not what moves the mob.
        let (mind, brain) = (std::mem::take(&mut new.ai.mind), new.ai.brain.take());
        new.ai = old.ai;
        (new.ai.mind, new.ai.brain) = (mind, brain);
    } else if new.ai.brain.is_none() && new.equipment == old.equipment && new.ai.same_goals(&old.ai) {
        (new.target, new.unfit_target) = (old.target, old.unfit_target);
        new.ai = old.ai;
    }
}

fn load_living(m: &mut Mob, c: &Compound) {
    if let Some(l) = c.list("attributes") {
        m.load_attributes(l);
    }
    if let Some(a) = c.float("AbsorptionAmount") {
        m.absorption = a as f32;
    }
    m.effects = crate::game::effect::Effect::read_all(c);
    m.effects_dirty = !m.effects.is_empty();
    if m.effects_dirty {
        // Clients see their particles. (What they do to its attributes is saved with those.)
        m.refresh_look();
    }
    // (One that says nothing of its health has all of it.)
    let health = c.float("Health").map_or(m.max_health(), |h| h as f32);
    m.set_health(health);
    m.hurt_time = c.short("HurtTime").unwrap_or(0) as i32;
    m.death_time = c.short("DeathTime").unwrap_or(0) as i32;
    m.impulse = (c.int("current_impulse_context_reset_grace_time").unwrap_or(0) as i32, c.numbers::<3>("current_explosion_impact_pos").map(Box::new));
    m.last_hurt_by_player = c.get("last_hurt_by_player").and_then(uuid_of).map(|u| (0, u));
    m.last_hurt_by_player_time = c.int("last_hurt_by_player_memory_time").unwrap_or(0) as i32;
    m.last_hurt_by_uuid = c.get("last_hurt_by_mob").and_then(uuid_of);
    m.last_hurt_by_mob_time = m.age.wrapping_sub(c.int("ticks_since_last_hurt_by_mob").unwrap_or(0) as u32);
    m.set_shared_flag(super::data::flag::FALL_FLYING, c.flag("FallFlying"));
    // A sleeper lies down again; its first tick puts it back on the bed.
    if let Some(bed) = c.ints("sleeping_pos") {
        super::sleep::lie_down(m, bed, None);
    }
    if let Some(eq) = c.compound("equipment") {
        for (s, name) in slot::NAMES.iter().enumerate() {
            if let Some(t) = eq.compound(name) {
                m.set_item(s, ItemStack::from_nbt(t));
            }
        }
    }
    m.locator_icon = c.compound("locator_bar_icon").and_then(crate::game::component_format::waypoint_icon).map(Box::new);
    if !m.t.is_a(base::MOB) {
        return;
    }
    m.can_pick_up_loot = c.flag("CanPickUpLoot");
    m.persistent = c.flag("PersistenceRequired");
    let table = c.str("DeathLootTable").and_then(crate::command::reader::valid_id);
    let seed = c.long("DeathLootTableSeed").unwrap_or(0);
    m.death_loot = (table.is_some() || seed != 0).then(|| Box::new((table, seed)));
    m.set_left_handed(c.flag("LeftHanded"));
    m.set_no_ai(c.flag("NoAI"));
    let dc = c.compound("drop_chances");
    for (s, name) in slot::NAMES.iter().enumerate() {
        m.drop_chances[s] = dc.and_then(|dc| dc.float(name)).map_or(DROP_CHANCE, |v| v as f32);
    }
    load_leash(m, c);
    if let Some(r) = c.int("home_radius").map(|r| r as i32).filter(|r| *r != -1) {
        // (Less than nothing is as good as that much, but the place is not asked for.)
        m.home = Some((c.ints("home_pos").filter(|_| r >= 0).unwrap_or_default(), r));
    }
    if m.t.is_a(base::AGEABLEMOB) && m.b.can_be_a_baby(m) {
        m.set_baby_age(c.int("Age").unwrap_or(0) as i32);
        m.forced_age = c.int("ForcedAge").unwrap_or(0) as i32;
        m.data.set_bool(meta::AGEABLE_MOB_AGE_LOCKED, c.flag("AgeLocked"));
    }
    if m.t.is_a(base::ANIMAL) {
        m.in_love = c.int("InLove").unwrap_or(0) as i32;
        m.love_cause = c.get("LoveCause").and_then(uuid_of);
    }
    if m.t.is_a(base::TAMABLEANIMAL) {
        m.set_owner(c.get("Owner").and_then(uuid_of));
        m.sitting = c.flag("Sitting");
        m.set_in_sitting_pose(m.sitting);
    }
    if m.t.is_a(base::NEUTRALMOB) {
        // `NeutralMob.readPersistentAngerSaveData`, also as it was before 26.
        m.anger_end = c.long("anger_end_time").or_else(|| Some(ANGER_TIME + c.int("AngerTime")?)).unwrap_or(-1);
        m.angry_at = c.get("angry_at").and_then(uuid_of);
        // (Whom it goes for: `Sim::anger_is_back`.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let pig = types::by_name("pig").unwrap();
        let mut m = Mob::new(pig, 7, [1.5, 64.0, -2.25], SpawnReason::Command);
        m.yaw = 33.0;
        m.set_health(6.5);
        m.persistent = true;
        m.set_baby_age(-1200);
        m.set_custom_name(Some(Arc::new(Tag::String("Wilbur".into()))));
        m.tags = ["farm"].into_iter().collect();
        let c = save(&m);
        assert_eq!(c.str("id"), Some("minecraft:pig"));
        let mut buf = Vec::new();
        crate::nbt::write_root(&c, &mut buf);
        let back = crate::nbt::read_root(&buf).unwrap();
        let n = load(&back, 9).unwrap();
        assert_eq!(n.id, 9);
        assert_eq!(n.uuid, m.uuid);
        assert_eq!(n.pos, m.pos);
        assert_eq!(n.yaw, 33.0);
        assert_eq!(n.health, 6.5);
        assert!(n.persistent && n.is_baby() && n.baby_age == -1200);
        assert_eq!(n.tags[..], ["farm".into()]);
        assert!(n.custom_name.is_some());
    }

    #[test]
    fn every_living_type_saves_and_loads() {
        // Shared accessors must not read data ids another type's layout lacks.
        for ty in 0..super::super::types_gen::COUNT as u16 {
            let t = types::get(ty);
            if !t.has(MobType::LIVING) || !t.has(MobType::SAVE) {
                continue;
            }
            let m = Mob::new(ty, 1, [0.5, 64.0, 0.5], SpawnReason::Command);
            let _ = m.in_sitting_pose();
            let mut buf = Vec::new();
            crate::nbt::write_root(&save(&m), &mut buf);
            let back = crate::nbt::read_root(&buf).unwrap();
            let n = load(&back, 2).unwrap_or_else(|| panic!("{} did not load", t.name));
            assert_eq!(n.ty, ty);
        }
    }

    #[test]
    fn tamed_wolf_round_trip() {
        let wolf = types::by_name("wolf").unwrap();
        let mut m = Mob::new(wolf, 7, [1.5, 64.0, -2.25], SpawnReason::Command);
        let owner = Uuid::from_u128(0x1234_5678_9abc_def0_1122_3344_5566_7788);
        m.set_owner(Some(owner));
        m.sitting = true;
        m.set_in_sitting_pose(true);
        m.anger_end = 4321;
        m.angry_at = Some(owner);
        let mut buf = Vec::new();
        crate::nbt::write_root(&save(&m), &mut buf);
        let back = crate::nbt::read_root(&buf).unwrap();
        let n = load(&back, 9).unwrap();
        assert_eq!(n.owner, Some(owner));
        assert!(n.tame() && n.sitting && n.in_sitting_pose());
        assert_eq!((n.anger_end, n.angry_at), (4321, Some(owner)));
    }

    #[test]
    fn loads_vanilla_pig() {
        // As a vanilla 26.4.1 server saved a summoned pig.
        let mut c = Compound::new();
        c.insert("id", Tag::String("minecraft:pig".into()));
        c.insert("Pos", doubles([0.5, -60.0, 0.5]));
        c.insert("Motion", doubles([0.0; 3]));
        c.insert("Rotation", Tag::List(5, vec![Tag::Float(90.0), Tag::Float(0.0)]));
        c.insert("Health", Tag::Float(10.0));
        c.insert("Age", Tag::Int(0));
        c.insert("UUID", Tag::IntArray(vec![1166933845, -537311859, -1144542791, 1434916171]));
        let mut a = Compound::new();
        a.insert("id", Tag::String("minecraft:follow_range".into()));
        a.insert("base", Tag::Double(16.0));
        c.insert("attributes", Tag::List(10, vec![Tag::Compound(a)]));
        let m = load(&c, 1).unwrap();
        assert_eq!(m.t.name, "pig");
        assert_eq!(m.yaw, 90.0);
        assert_eq!(m.health, 10.0);
        assert!(!m.is_baby());
        assert_eq!(save(&m).get("UUID"), c.get("UUID"));
    }
}
