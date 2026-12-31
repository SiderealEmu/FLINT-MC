//! Mobs of a plugin's own: one of the game's mobs underneath (how it moves, thinks and is
//! hit), with a name, a look, strengths, drops, sounds and places to turn up of its own.
//!
//! In the world such a mob is a mob of its base type that carries a reference to what is
//! declared here (`Mob::own`, see `game::mob::own`). Clients are never told of a new kind of
//! entity: they see the base type, or, for one that looks like a person, a mannequin with its
//! skin (`game::mob::track`), or a shape of its own (`shapes`). The skin of a Java client comes out of the pack, a Bedrock
//! client is sent it as it is sent any player's.

use super::content::{Drops, Item, JavaFiles, display_problem, name_problem, some_of, split, texture_problem};
use super::shapes::{self, Shape};
use super::{CustomItem, CustomMob, ItemBehaviour, MobChange, MobLook, MobSpawn, worn};
use crate::bedrock::skin::SkinData;
use crate::command::reader::Reader;
use crate::command::snbt;
use crate::game::mob::types::{self, Category, MobType};
use crate::game::mob::types_gen::{attr, id};
use crate::nbt::{Compound, Tag};
use crate::skin::image::{self, Image};

const MAX_MOBS: usize = 1024;
/// The largest side an egg's picture may have.
const MAX_EGG_SIDE: u32 = 64;
/// What the item of a mob's egg is called after the mob.
const EGG: &str = "_spawn_egg";

/// The skin of one that looks like a person.
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    /// 64x64, as the game's own client makes of what it is given.
    pub png: Vec<u8>,
    pub slim: bool,
    /// Where the Java pack has it: `gems:entity/ruby_knight`.
    pub texture: String,
    /// As Bedrock clients are sent it.
    pub bedrock: SkinData,
}

/// Where it turns up by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Spawn {
    /// Biome ids and `#tags`.
    pub biomes: Vec<String>,
    pub weight: i32,
    pub min: i32,
    pub max: i32,
}

/// One mob of a plugin's own.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnMob {
    /// `gems:ruby_knight`.
    pub id: String,
    pub display: String,
    /// The type it is made like.
    pub ty: u16,
    pub skin: Option<Skin>,
    pub shape: Option<Box<Shape>>,
    /// Attribute and base value.
    pub attrs: Vec<(u8, f64)>,
    /// Saved data that every new one gets.
    pub data: Compound,
    /// None: what the type it is made like drops.
    pub drops: Option<Vec<Drops>>,
    /// Its loot table's name, when it has drops of its own.
    pub loot: String,
    pub experience: Option<i32>,
    pub fireproof: bool,
    pub burns: Option<bool>,
    /// Sound ids with their namespace; "" is silence.
    pub ambient: Option<String>,
    pub hurt: Option<String>,
    pub death: Option<String>,
    pub spawns: Vec<Spawn>,
    /// Whether it has a spawn egg.
    pub egg: bool,
}

impl OwnMob {
    /// Once its pictures are in the packs. (Bedrock's skin is not: players are sent it.)
    pub fn packed(&mut self) {
        if let Some(s) = &mut self.skin {
            s.png = Vec::new();
        }
        if let Some(s) = &mut self.shape {
            s.packed();
        }
    }

    /// The base value it has of an attribute, when it is not its type's.
    pub fn attr(&self, a: u8) -> Option<f64> {
        self.attrs.iter().find(|(i, _)| *i == a).map(|(_, v)| *v)
    }
    pub fn base(&self) -> &'static MobType {
        types::get(self.ty)
    }
}

/// What plugins say of all of one kind of the game's own mobs.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub ty: u16,
    /// Attribute and base value.
    pub attrs: Vec<(u8, f64)>,
    pub experience: Option<i32>,
    pub fireproof: Option<bool>,
    pub burns: Option<bool>,
    /// Sound ids with their namespace; "" is silence.
    pub ambient: Option<String>,
    pub hurt: Option<String>,
    pub death: Option<String>,
    /// Where it turns up instead of where the game has it. A weight of 0: not there.
    pub spawns: Vec<Spawn>,
}

impl Change {
    pub fn attr(&self, a: u8) -> Option<f64> {
        self.attrs.iter().find(|(i, _)| *i == a).map(|(_, v)| *v)
    }

    /// Another plugin's word on the same kind, which counts where both say something. True when
    /// they do.
    fn add(&mut self, more: Change) -> bool {
        fn over<T>(mine: &mut Option<T>, more: Option<T>) -> bool {
            let both = mine.is_some() && more.is_some();
            if more.is_some() {
                *mine = more;
            }
            both
        }
        let mut both = false;
        for (a, v) in more.attrs {
            let had = self.attrs.len();
            self.attrs.retain(|(o, _)| *o != a);
            both |= self.attrs.len() != had;
            self.attrs.push((a, v));
        }
        both |= over(&mut self.experience, more.experience);
        both |= over(&mut self.fireproof, more.fireproof);
        both |= over(&mut self.burns, more.burns);
        both |= over(&mut self.ambient, more.ambient);
        both |= over(&mut self.hurt, more.hurt);
        // (Of places the last one named counts, one by one.)
        self.spawns.extend(more.spawns);
        both | over(&mut self.death, more.death)
    }
}

/// The mob whose egg an item is, by the item's id (`gems:ruby_knight_spawn_egg`).
pub fn hatches(item: &str) -> Option<&str> {
    item.strip_suffix(EGG)
}

/// The type a mob may be made like, by name.
fn base_type(name: &str) -> Result<u16, String> {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let ty = types::by_name(short).ok_or_else(|| super::near::not_mob(format!("there is no mob {name} to make it like"), name))?;
    let t = types::get(ty);
    let fits = t.has(MobType::SUMMON) && t.has(MobType::LIVING) && !matches!(ty, id::PLAYER | id::ARMOR_STAND | id::MANNEQUIN | id::ENDER_DRAGON);
    if fits { Ok(ty) } else { Err(format!("a mob cannot be made like {name}")) }
}

pub(super) fn attribute(name: &str) -> Option<u8> {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    attr::INFO.iter().position(|i| i.0 == short).map(|i| i as u8)
}

/// The type of one of the game's mobs that plugins can change.
fn changeable(name: &str) -> Option<u16> {
    let ty = types::by_name(name.strip_prefix("minecraft:").unwrap_or(name))?;
    (types::get(ty).has(MobType::LIVING) && !matches!(ty, id::PLAYER | id::ARMOR_STAND | id::MANNEQUIN)).then_some(ty)
}

/// A skin out of a picture of one. `texture` is what the Java pack has it as.
pub(super) fn skin(id: &str, texture: String, png: &[u8], slim: bool) -> Result<Skin, String> {
    if let Some(why) = texture_problem("skin", png).filter(|why| !why.contains("must be square")) {
        return Err(why);
    }
    let img = Image::decode_png(png).map_err(|e| format!("its skin cannot be read: {e}"))?;
    let shown = image::java_skin(&img).ok_or_else(|| format!("its skin is {}x{}: a player's skin is 64x64", img.w, img.h))?;
    let bedrock = SkinData::new(&crate::bedrock::skin::Skin::from_java(&shown, slim, None, id).encode());
    Ok(Skin { png: shown.encode_png(), slim, texture, bedrock })
}

/// `gems:entity/ruby_knight`.
fn texture(id: &str) -> String {
    let (ns, name) = split(id);
    format!("{ns}:entity/{name}")
}

/// What is wrong with a sound id, if anything.
fn sound_id(id: Option<String>) -> Result<Option<String>, String> {
    let id = match id {
        Some(id) if !id.is_empty() => id,
        silent_or_usual => return Ok(silent_or_usual),
    };
    let full = if id.contains(':') { id } else { format!("minecraft:{id}") };
    let fine = full.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.' | b'/' | b':'));
    if fine && full.matches(':').count() == 1 { Ok(Some(full)) } else { Err(format!("\"{full}\" is not the id of a sound")) }
}

/// Base values for the attributes of a mob of this type, or one made like it.
fn attributes(t: &MobType, said: &[(String, f64)]) -> Result<Vec<(u8, f64)>, String> {
    let mut attrs: Vec<(u8, f64)> = Vec::new();
    for (name, v) in said {
        let a = attribute(name).ok_or_else(|| super::near::attribute(name))?;
        if t.attr(a).is_none() {
            return Err(format!("a {} has no {name}, so neither has what is made like it", t.name));
        }
        if !v.is_finite() {
            return Err(format!("its {name} is not a number"));
        }
        let (_, _, least, most) = attr::INFO[a as usize];
        attrs.retain(|(o, _)| *o != a);
        attrs.push((a, v.clamp(least, most)));
    }
    Ok(attrs)
}

/// Read one. What is only partly wrong is put right and told (`log`).
fn read(plugin: &str, m: CustomMob) -> Result<(OwnMob, Option<Vec<u8>>), String> {
    let id = format!("{plugin}:{}", m.name);
    if let Some(why) = name_problem(&m.name) {
        return Err(why);
    }
    if let Some(why) = display_problem(&m.display_name) {
        return Err(why);
    }
    let ty = base_type(&m.made_like)?;
    let t = types::get(ty);
    let (skin, shape) = match &m.look {
        MobLook::Same => (None, None),
        MobLook::Person(png) => (Some(skin(&id, texture(&id), png, false)?), None),
        MobLook::SlimPerson(png) => (Some(skin(&id, texture(&id), png, true)?), None),
        // (Its Bedrock type gets its number once all mobs are known.)
        MobLook::Shape(s) => (None, Some(Box::new(shapes::read(&id, s, 0)?))),
    };
    let attrs = attributes(t, &m.attributes)?;
    let mut data = match &m.data {
        Some(s) if !s.trim().is_empty() => {
            snbt::parse_compound(&mut Reader::new(s.trim())).map_err(|e| format!("its data cannot be read: {}", e.msg().to_plain()))?
        }
        _ => Compound::new(),
    };
    crate::game::sim::plain_mob_words(plugin, m.made_like.strip_prefix("minecraft:").unwrap_or(&m.made_like), &mut data)?;
    // Which one it is and where, and what rides it, is not for all of them to share.
    for key in ["id", "UUID", "Pos", "Passengers", KEY] {
        data.remove(key);
    }
    let drops = m.drops.map(|all| all.iter().map(some_of).collect());
    let spawns = places(plugin, &m.name, t, m.spawns, false);
    let (ns, name) = split(&id);
    let own = OwnMob {
        display: m.display_name.trim().to_string(),
        ty,
        skin,
        shape,
        attrs,
        data,
        drops,
        loot: format!("{ns}:entities/{name}"),
        experience: m.experience.map(|x| x.min(i32::MAX as u32) as i32),
        fireproof: m.fireproof,
        burns: m.burns_in_daylight,
        ambient: sound_id(m.sounds.ambient)?,
        hurt: sound_id(m.sounds.hurt)?,
        death: sound_id(m.sounds.death)?,
        spawns,
        egg: m.egg.is_some(),
        id,
    };
    Ok((own, m.egg))
}

/// Where a mob made like `t` turns up. `gone`: a place may be one where it does not.
fn places(plugin: &str, name: &str, t: &MobType, told: Vec<MobSpawn>, gone: bool) -> Vec<Spawn> {
    if !told.is_empty() && !Category::SPAWNING.contains(&t.category) {
        log::error!("plugin {plugin}: mob \"{name}\" does not turn up by itself, because no {} does", t.name);
        return Vec::new();
    }
    let read = |s: MobSpawn| {
        let nowhere = gone && s.weight == 0;
        if s.biomes.is_empty() || !nowhere && (s.weight == 0 || s.min == 0 || s.min > s.max || s.max > 64) {
            log::error!(
                "plugin {plugin}: mob \"{name}\" has a place to turn up that is left out: it needs a biome, a weight and a number of 1 to 64, least first"
            );
            return None;
        }
        Some(Spawn { biomes: s.biomes, weight: s.weight as i32, min: s.min as i32, max: s.max as i32 })
    };
    told.into_iter().filter_map(read).collect()
}

/// Read a change to one of the game's own mobs.
fn read_change(plugin: &str, m: MobChange) -> Result<Change, String> {
    let ty = changeable(&m.mob).ok_or("the game has no such mob")?;
    let t = types::get(ty);
    let mut attrs = attributes(t, &m.attributes)?;
    if t.is_a(crate::game::mob::types_gen::base::ABSTRACTCUBEMOB) {
        attrs.retain(|(a, _)| {
            let by_size = matches!(*a, attr::MAX_HEALTH | attr::MOVEMENT_SPEED | attr::ATTACK_DAMAGE | attr::ARMOR);
            if by_size {
                log::warn!("plugin {plugin}: the {} of a {} goes by its size and stays as it is", attr::INFO[*a as usize].0, t.name);
            }
            !by_size
        });
    }
    Ok(Change {
        ty,
        attrs,
        experience: m.experience.map(|x| x.min(i32::MAX as u32) as i32),
        fireproof: m.fireproof,
        burns: m.burns_in_daylight,
        ambient: sound_id(m.sounds.ambient)?,
        hurt: sound_id(m.sounds.hurt)?,
        death: sound_id(m.sounds.death)?,
        spawns: places(plugin, &m.mob, t, m.spawns, true),
    })
}

/// What the plugins change of the game's own mobs, one of each kind. Where two say something of the
/// same, the later one's word counts.
pub fn check_changes(declared: Vec<(String, MobChange)>) -> Vec<Change> {
    let mut good: Vec<(String, Change)> = Vec::new();
    for (plugin, m) in declared {
        let name = m.mob.clone();
        let change = match read_change(&plugin, m) {
            Ok(change) => change,
            Err(why) => {
                log::error!("plugin {plugin}: its change to the mob \"{name}\" is left out: {why}");
                continue;
            }
        };
        match good.iter_mut().find(|(_, c)| c.ty == change.ty) {
            Some((by, before)) => {
                if before.add(change) && *by != plugin {
                    log::warn!("plugins {by} and {plugin} change the same of the mob {name}: what {plugin} says counts");
                }
                *by = plugin;
            }
            None => good.push((plugin, change)),
        }
    }
    let mut good: Vec<Change> = good.into_iter().map(|(_, c)| c).collect();
    good.sort_by_key(|c| c.ty);
    good
}

/// The key a saved mob names its kind under, next to the base type's `id`: a server that does
/// not know it still has the base type.
pub const KEY: &str = "flint:mob";

/// The mobs with nothing wrong, by id, and their eggs, which are items like any other the
/// plugins declare.
pub fn check(declared: Vec<(String, CustomMob)>, left_out: &mut Vec<String>) -> (Vec<OwnMob>, Vec<(String, CustomItem)>) {
    let mut good: Vec<OwnMob> = Vec::new();
    let mut eggs = Vec::new();
    for (plugin, m) in declared {
        let id = format!("{plugin}:{}", m.name);
        if good.iter().any(|o| o.id == id) {
            log::error!("plugin {plugin}: mob \"{}\" is declared twice; the first one counts", m.name);
            continue;
        }
        if good.len() >= MAX_MOBS {
            left_out.push(format!("the mob {id} is left out: the server holds at most {MAX_MOBS} plugin mobs"));
            continue;
        }
        let name = m.name.clone();
        let (mut own, egg) = match read(&plugin, m) {
            Ok(read) => read,
            Err(why) => {
                log::error!("plugin {plugin}: mob \"{name}\" is left out: {why}");
                continue;
            }
        };
        if let Some(png) = egg {
            let large = super::content::png_size(&png).is_some_and(|(w, _)| w > MAX_EGG_SIDE);
            match texture_problem("egg's picture", &png).or(large.then(|| format!("its egg's picture is larger than {MAX_EGG_SIDE}x{MAX_EGG_SIDE}"))) {
                Some(why) => {
                    log::error!("plugin {plugin}: mob \"{name}\" has no spawn egg: {why}");
                    own.egg = false;
                }
                None => eggs.push((
                    plugin.clone(),
                    CustomItem {
                        name: format!("{name}{EGG}"),
                        display_name: format!("{} Spawn Egg", own.display),
                        texture: png,
                        max_stack: 64,
                        handheld: false,
                        glint: false,
                        behaviour: ItemBehaviour::Plain,
                        repaired_by: None,
                        enchanting: None,
                        in_hand: None,
                        traits: None,
                        song: None,
                    },
                )),
            }
        }
        good.push(own);
    }
    good.sort_by(|a, b| a.id.cmp(&b.id));
    for (k, s) in good.iter_mut().filter_map(|m| m.shape.as_mut()).enumerate() {
        s.rid = shapes::FIRST_RID + k as i32;
    }
    (good, eggs)
}

/// The shapes among them.
pub fn shapes_of(mobs: &[OwnMob]) -> impl Iterator<Item = &Shape> {
    mobs.iter().filter_map(|m| m.shape.as_deref())
}

/// Take out the drops there is something wrong with (`wrong`), once all items are known.
pub fn check_drops(mobs: &mut [OwnMob], wrong: impl Fn(&Drops) -> Option<String>) {
    for m in mobs {
        let Some(drops) = &mut m.drops else { continue };
        drops.retain(|d| {
            let why = wrong(d);
            if let Some(why) = &why {
                log::error!("mob {} {why}; it does not drop that", m.id);
            }
            why.is_none()
        });
    }
}

/// Take what is no item (`wrong`) out of what they wear and hold, once all items are known.
pub fn check_worn(mobs: &mut [OwnMob], wrong: impl Fn(&str) -> Option<String>) {
    for m in mobs {
        let Some(Tag::Compound(worn)) = m.data.get_mut("equipment") else { continue };
        worn.0.retain(|(slot, one)| {
            let id = if let Tag::Compound(one) = one { one.get("id").and_then(Tag::as_str) } else { None };
            let why = id.and_then(|id| wrong(&if id.contains(':') { id.into() } else { format!("minecraft:{id}") }));
            if let Some(why) = &why {
                log::error!("mob {} has as its {slot} what {why}; it does without", m.id);
            }
            why.is_none()
        });
    }
}

/// Whether armour is drawn on the shape of any of them.
pub fn wear_armour(mobs: &[OwnMob]) -> bool {
    shapes_of(mobs).any(|s| !s.limbs.is_empty())
}

/// The mobs' part of the Java pack: the skins of those that look like people, and shapes. `items`: the
/// plugins' own, with the picture of those that have a look of their own when worn.
pub fn java_files<'a>(mobs: &[OwnMob], items: impl Iterator<Item = (&'a Item, &'a [u8])>, out: &mut impl JavaFiles) {
    for skin in mobs.iter().filter_map(|m| m.skin.as_ref()) {
        let (ns, path) = split(&skin.texture);
        out.file(&format!("assets/{ns}/textures/{path}.png"), &skin.png);
    }
    let mut looks = worn::Looks::of_the_game();
    if wear_armour(mobs) {
        items.for_each(|(it, png)| looks.add(it, png, out));
    }
    for shape in shapes_of(mobs) {
        shape.java_files(&looks, out);
    }
}

#[cfg(test)]
mod tests {
    use super::super::content::tests::png;
    use super::super::{MobSounds, MobSpawn};
    use super::*;

    fn declare(name: &str, like: &str) -> CustomMob {
        CustomMob {
            name: name.into(),
            display_name: "Some Mob".into(),
            made_like: like.into(),
            look: MobLook::Same,
            attributes: Vec::new(),
            data: None,
            drops: None,
            experience: None,
            fireproof: false,
            burns_in_daylight: None,
            sounds: MobSounds { ambient: None, hurt: None, death: None },
            spawns: Vec::new(),
            egg: None,
        }
    }

    fn checked(m: CustomMob) -> Option<(OwnMob, Vec<(String, CustomItem)>)> {
        let (mut mobs, eggs) = check(vec![("zoo".into(), m)], &mut Vec::new());
        mobs.pop().map(|m| (m, eggs))
    }

    #[test]
    fn a_mob_is_made_like_something_that_lives() {
        assert_eq!(checked(declare("ape", "minecraft:zombie")).unwrap().0.ty, id::ZOMBIE);
        assert_eq!(checked(declare("ape", "cow")).unwrap().0.id, "zoo:ape");
        for like in
            ["minecraft:player", "minecraft:armor_stand", "minecraft:mannequin", "minecraft:ender_dragon", "minecraft:arrow", "minecraft:boat", "zoo:ape", ""]
        {
            assert!(checked(declare("ape", like)).is_none(), "{like}");
        }
        assert!(checked(declare("Ape", "cow")).is_none());
        let twice = check(vec![("zoo".into(), declare("ape", "cow")), ("zoo".into(), declare("ape", "pig"))], &mut Vec::new()).0;
        assert_eq!(twice.iter().map(|m| m.ty).collect::<Vec<_>>(), [id::COW]);
    }

    /// An attribute the game's mob does not have, a skin that is none and data that cannot be
    /// read leave the mob out; a value out of bounds is put right.
    #[test]
    fn what_makes_no_sense_leaves_a_mob_out() {
        let with = |name: &str, v: f64| checked(CustomMob { attributes: vec![(name.into(), v)], ..declare("ape", "cow") }).map(|(m, _)| m.attrs);
        assert_eq!(with("minecraft:max_health", 60.0), Some(vec![(attr::MAX_HEALTH, 60.0)]));
        assert_eq!(with("max_health", 1e9), Some(vec![(attr::MAX_HEALTH, 1024.0)]));
        assert_eq!([with("minecraft:attack_damage", 3.0), with("minecraft:charm", 1.0), with("max_health", f64::NAN)], [None, None, None]);

        let looks = |look: MobLook| checked(CustomMob { look, ..declare("ape", "cow") }).map(|(m, _)| m.skin.map(|s| (s.texture, s.slim)));
        assert_eq!(looks(MobLook::Person(png(64, [1, 2, 3, 255]))), Some(Some(("zoo:entity/ape".to_string(), false))));
        assert_eq!(looks(MobLook::SlimPerson(png(64, [1, 2, 3, 255]))), Some(Some(("zoo:entity/ape".to_string(), true))));
        assert_eq!([looks(MobLook::Person(png(16, [1, 2, 3, 255]))), looks(MobLook::Person(b"GIF89a".to_vec()))], [None, None]);

        let data =
            |s: &str| checked(CustomMob { data: Some(s.into()), ..declare("ape", "cow") }).map(|(m, _)| m.data.0.into_iter().map(|e| e.0).collect::<Vec<_>>());
        assert_eq!(data("{Tags:[\"a\"],Pos:[0d,0d,0d],id:\"pig\",Glowing:1b}"), Some(vec!["Tags".to_string(), "Glowing".to_string()]));
        assert_eq!([data("{Tags:["), data("7")], [None, None]);

        // What it wears can be named as it is, and what is no item it does without.
        let (m, _) = checked(CustomMob { data: Some("{equipment:{hand:'iron_sword',head:'crown',feet:'iron_botos'}}".into()), ..declare("ape", "zombie") }).unwrap();
        let mut all = [m];
        check_worn(&mut all, |id| (!["minecraft:iron_sword", "zoo:crown"].contains(&id)).then(|| "is no item".into()));
        let worn = all[0].data.compound("equipment").unwrap();
        assert_eq!([worn.compound("mainhand").and_then(|i| i.str("id")), worn.compound("head").and_then(|i| i.str("id"))], [Some("minecraft:iron_sword"), Some("zoo:crown")]);
        assert_eq!(worn.0.iter().count(), 2);
    }

    #[test]
    fn eggs_sounds_and_places() {
        let egg = |side: u32| checked(CustomMob { egg: Some(png(side, [9, 9, 9, 255])), ..declare("ape", "cow") }).map(|(m, eggs)| (m.egg, eggs));
        let (has, eggs) = egg(16).unwrap();
        assert!(has);
        assert_eq!(
            (eggs[0].1.name.as_str(), eggs[0].1.display_name.as_str(), hatches("zoo:ape_spawn_egg")),
            ("ape_spawn_egg", "Some Mob Spawn Egg", Some("zoo:ape"))
        );
        assert!(egg(128).is_some_and(|(has, eggs)| !has && eggs.is_empty()));

        let sounds = |id: &str| {
            checked(CustomMob { sounds: MobSounds { ambient: Some(id.into()), hurt: None, death: None }, ..declare("ape", "cow") })
                .map(|(m, _)| m.ambient.unwrap())
        };
        assert_eq!(
            [sounds("entity.cow.ambient"), sounds("zoo:hoo"), sounds("")],
            [Some("minecraft:entity.cow.ambient".into()), Some("zoo:hoo".into()), Some(String::new())]
        );
        assert_eq!([sounds("a:b:c"), sounds("Hoo Hoo")], [None, None]);

        let place = |weight: u16, min: u8, max: u8| MobSpawn { biomes: vec!["minecraft:plains".into()], weight, min, max };
        let places = |like: &str, spawns: Vec<MobSpawn>| checked(CustomMob { spawns, ..declare("ape", like) }).unwrap().0.spawns.len();
        assert_eq!(places("cow", vec![place(10, 1, 4), place(0, 1, 4), place(10, 0, 4), place(10, 3, 2)]), 1);
        // Golems and villagers belong to no group that turns up by itself.
        assert_eq!([places("iron_golem", vec![place(10, 1, 4)]), places("villager", vec![place(10, 1, 4)])], [0, 0]);
    }
}
