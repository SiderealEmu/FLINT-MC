//! Mannequins for Bedrock players. Bedrock has no mannequin, so it is drawn as another
//! player, as Geyser does: an AddPlayer body with the mannequin's data (`mobs::add_mannequin`;
//! moves, data, equipment, hurts and its removal then go as for any mob), and a moment later
//! a player list entry with its skin, taken off the list again at once so the mannequin never
//! shows among the players. Since 1.21.130 the client takes a player's skin from its list
//! entry, and that works for a figure that is not on the list too.
//!
//! The skin comes from the mannequin's profile the way a Java client resolves it: the
//! profile's own skin property; a name or an id alone is looked up at Mojang (kept an hour);
//! a whole profile without properties, or an empty one, gets the one of the game's own skins
//! that belongs to its id. Pictures the profile names itself (`texture`, `cape`, `model`) go
//! before those, and hidden layers are left out of the skin.

use super::link::Listed;
use super::packets::*;
use super::skin::{Skin, SkinData};
use crate::game::mob::data::{Synced, Value};
use crate::game::mob::types_gen::meta;
use crate::java::auth::Property;
use crate::nbt::Tag;
use crate::net::buf::{Put, Reader};
use crate::skin::Look;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

/// How long after the body its skin entry goes out (Geyser's delay: sent at once, the client
/// may not show it).
pub const SKIN_DELAY: Duration = Duration::from_millis(100);

/// Where a profile's skin is to come from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// Nowhere: one of the game's own.
    Default,
    Properties(Vec<Property>),
    Name(String),
    Id(Uuid),
    /// The skin of a plugin's own, here already.
    Own(SkinData),
}

/// How a mannequin is to look.
#[derive(Clone, Debug, PartialEq)]
pub struct Lookup {
    pub source: Source,
    /// The id that decides which of the game's own skins stands in.
    id: Uuid,
    /// The profile's own pictures and arms.
    texture: Option<String>,
    cape: Option<String>,
    slim: Option<bool>,
    /// The skin layers shown.
    parts: u8,
}

/// The skin layers a mannequin shows.
pub fn parts(d: &Synced) -> u8 {
    d.get(meta::AVATAR_PLAYER_MODE_CUSTOMISATION).as_byte() & 0x7f
}

/// The profile a mannequin's data holds (as `mob::decor::mannequin::read_profile` keeps it).
pub fn profile(d: &Synced) -> Option<Arc<Tag>> {
    match d.get(meta::MANNEQUIN_PROFILE) {
        Value::Profile(p) => Some(p.clone()),
        _ => None,
    }
}

/// Where the skin of a saved profile comes from (vanilla `ResolvableProfile`: a profile
/// with both a name and an id is whole as it is; one with only one of them is looked up).
pub fn lookup(profile: &Tag, parts: u8) -> Lookup {
    let mut l = Lookup { source: Source::Default, id: Uuid::nil(), texture: None, cape: None, slim: None, parts };
    let Tag::Compound(c) = profile else { return l };
    // Java clients take this one from the pack.
    l.texture = c.str("texture").map(str::to_string);
    if let Some(skin) = l.texture.as_deref().and_then(own_skin) {
        l.source = Source::Own(skin);
        return l;
    }
    l.cape = c.str("cape").map(str::to_string);
    l.slim = c.str("model").map(|m| m == "slim");
    let props: Vec<Property> = match c.get("properties") {
        Some(Tag::List(_, l)) => l
            .iter()
            .filter_map(|p| {
                let Tag::Compound(p) = p else { return None };
                Some(Property {
                    name: p.get("name")?.as_str()?.to_string(),
                    value: p.get("value")?.as_str()?.to_string(),
                    signature: p.get("signature").and_then(Tag::as_str).map(str::to_string),
                })
            })
            .collect(),
        _ => Vec::new(),
    };
    let name = c.get("name").and_then(Tag::as_str).filter(|n| !n.is_empty());
    let id = match c.get("id") {
        Some(Tag::IntArray(a)) if a.len() == 4 => {
            let hi = (a[0] as u32 as u64) << 32 | a[1] as u32 as u64;
            let lo = (a[2] as u32 as u64) << 32 | a[3] as u32 as u64;
            Some(Uuid::from_u64_pair(hi, lo))
        }
        _ => None,
    };
    // `ResolvableProfile.createPartialProfile`: a name alone has the id of an offline player.
    l.id = id.or(name.map(crate::java::packets::offline_uuid)).unwrap_or_default();
    l.source = match (name, id) {
        _ if props.iter().any(|p| p.name == "textures") => Source::Properties(props),
        (Some(n), None) => Source::Name(n.to_string()),
        (None, Some(id)) => Source::Id(id),
        _ => Source::Default,
    };
    l
}

/// The skin a plugin gave its mob or a person, by the picture's name in the Java pack
/// (`gems:entity/ruby_knight`, `market:skin/keeper`).
fn own_skin(texture: &str) -> Option<SkinData> {
    if let Some(id) = crate::plugin::skins::id_of(texture) {
        return Some(crate::plugin::content::get()?.skin(&id)?.skin.bedrock.clone());
    }
    let (ns, name) = texture.split_once(":entity/")?;
    let skin = crate::game::mob::own::find(&format!("{ns}:{name}"))?.skin.as_ref()?;
    Some(skin.bedrock.clone())
}

/// Whether a skin has to be looked up off the connection's task (a network or disk call).
pub fn needs_service(l: &Lookup) -> bool {
    !matches!(l.source, Source::Own(_)) && crate::skin::service().is_some_and(|s| s.java_to_bedrock())
}

/// The Bedrock skin for a profile, or `None` for Flint's own plain one. Blocks on the network
/// the first time a skin is seen.
pub fn resolve(l: &Lookup) -> Option<SkinData> {
    if let Source::Own(skin) = &l.source {
        return Some(skin.clone());
    }
    crate::skin::service()?.bedrock_skin(&look(l)?)
}

/// The same for who is only a head (`bedrock::heads`).
pub fn resolve_head(l: &Lookup) -> Option<SkinData> {
    if let Source::Own(skin) = &l.source {
        let whole = Skin::read(&mut Reader::new(&skin.encoded())).ok()?;
        return super::heads::skin(&whole.image, &format!("{}-head", whole.full_id)).encoded();
    }
    crate::skin::service()?.bedrock_head(&look(l)?)
}

/// What a Java client draws for a profile. Blocks on the network if somebody has to be asked who it is.
pub fn look(l: &Lookup) -> Option<Look> {
    let s = crate::skin::service().filter(|s| s.java_to_bedrock())?;
    match &l.source {
        Source::Own(_) => None,
        Source::Default => Some(l.wearing(&[])),
        Source::Properties(p) => Some(l.wearing(p)),
        Source::Name(n) => Some(l.wearing(&s.offline_properties(n))),
        Source::Id(id) => Some(l.wearing(&s.properties_by_id(*id))),
    }
}

/// Whose skin it is, in a word that says enough to find it again: the skin's address if the profile has it, and otherwise who
/// has to be asked for (`is_asked_for`). One that a plugin brought is called after its picture in the Java pack.
pub fn whose(l: &Lookup) -> Option<String> {
    match &l.source {
        Source::Own(_) => l.texture.clone(),
        // (The profile's own picture goes before what it is told of its owner.)
        Source::Name(n) if l.texture.is_none() => Some(format!("@{}", n.to_lowercase())),
        Source::Id(id) if l.texture.is_none() => Some(format!("#{id}")),
        Source::Properties(p) => Some(l.wearing(p).skin),
        _ => Some(l.wearing(&[]).skin),
    }
    .filter(|w| !w.contains(char::is_whitespace))
}

/// Whether `whose` names somebody, not a skin.
pub fn is_asked_for(whose: &str) -> bool {
    whose.starts_with(['@', '#'])
}

impl Lookup {
    fn wearing(&self, props: &[Property]) -> Look {
        Look::new(props, self.id, self.parts).patched(self.texture.as_deref(), self.cape.as_deref(), self.slim)
    }
}

/// The figure's entry in the player list with its skin, and the PlayerList packet that takes it
/// off again.
pub fn skin_entry(uuid: &Uuid, id: i32, skin: &SkinData) -> (Listed, Vec<u8>) {
    let mut add = Vec::with_capacity(64);
    add.uvar(1); // add
    add.u8(0); // legacy action byte: add
    add.b_uuid(uuid);
    add.zz64(id as i64);
    add.str(""); // a mannequin has no player name (Geyser)
    add.str(""); // xuid
    add.str(""); // PlayFab id
    add.str(""); // platform chat id
    add.i32_le(-1); // platform
    let mut after = Vec::with_capacity(8);
    after.bool(false); // teacher
    after.bool(false); // host
    after.bool(false); // split-screen sub-client
    after.bytes(&[0, 0, 0, 0xff]); // colour
    let mut remove = Vec::with_capacity(24);
    remove.uvar(1);
    remove.uvar(0); // remove
    remove.u8(1); // legacy action byte: remove
    remove.b_uuid(uuid);
    (Listed { before: add, skin: skin.clone(), after }, remove)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::decor::mannequin::read_profile;

    fn whole(s: &str) -> Lookup {
        lookup(&read_profile(&crate::command::snbt::parse_str(s).ok().unwrap()).unwrap(), 0x7f)
    }

    fn of(s: &str) -> Source {
        whole(s).source
    }

    /// Java clients resolve a name or an id alone; a whole profile is used as it is.
    #[test]
    fn skins_come_from_where_java_clients_take_them() {
        assert_eq!(of(r#""Notch""#), Source::Name("Notch".into()));
        assert_eq!(of(r#"{id:[I;0,0,0,1]}"#), Source::Id(Uuid::from_u64_pair(0, 1)));
        assert_eq!(of(r#"{id:[I;-1,0,0,1]}"#), Source::Id(Uuid::from_u64_pair(0xffff_ffff_0000_0000, 1)));
        assert_eq!(of(r#"{name:"Al",id:[I;0,0,0,1]}"#), Source::Default);
        assert_eq!(of("{}"), Source::Default);
        let l = whole(r#"{texture:"entity/player/wide/alex",model:"slim"}"#);
        assert_eq!((l.source, l.texture.as_deref(), l.slim, l.id), (Source::Default, Some("minecraft:entity/player/wide/alex"), Some(true), Uuid::nil()));
        assert_eq!(whole(r#""Notch""#).id, crate::java::packets::offline_uuid("Notch"));
        let with = of(r#"{name:"Al",properties:[{name:"textures",value:"e30=",signature:"c2ln"}]}"#);
        assert_eq!(with, Source::Properties(vec![Property { name: "textures".into(), value: "e30=".into(), signature: Some("c2ln".into()) }]));
        // Without a skin property the name is looked up.
        assert_eq!(of(r#"{name:"Al",properties:[{name:"other",value:"x"}]}"#), Source::Name("Al".into()));
    }

    /// The entry carries the skin and comes off the list again.
    #[test]
    fn the_skin_goes_on_the_list_and_off_again() {
        let u = Uuid::from_u64_pair(1, 2);
        let (add, remove) = skin_entry(&u, 7, &SkinData::new(&[9, 9, 9]));
        assert_eq!(&add.before[..2], &[1, 0]);
        assert_eq!(&remove[..3], &[1, 0, 1]);
        assert_eq!(remove.len(), 3 + 16);
        // The skin, three false flags, the colour.
        assert_eq!((add.skin.encoded(), add.after), (vec![9, 9, 9], vec![0, 0, 0, 0, 0, 0, 0xff]));
    }
}
