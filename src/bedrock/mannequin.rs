//! Mannequins for Bedrock players. Bedrock has no mannequin, so it is drawn as another
//! player, as Geyser does: an AddPlayer body with the mannequin's data (`mobs::add_mannequin`;
//! moves, data, equipment, hurts and its removal then go as for any mob), and a moment later
//! a player list entry with its skin, taken off the list again at once so the mannequin never
//! shows among the players. Since 1.21.130 the client takes a player's skin from its list
//! entry, and that works for a figure that is not on the list too.
//!
//! The skin comes from the mannequin's profile the way a Java client resolves it: the
//! profile's own skin property; a name or an id alone is looked up at Mojang (kept an hour);
//! a whole profile without properties, or an empty one, gets the default skin.

use super::packets::*;
use crate::game::mob::data::{Synced, Value};
use crate::game::mob::types_gen::meta;
use crate::java::auth::Property;
use crate::nbt::Tag;
use crate::net::buf::Put;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

/// How long after the body its skin entry goes out (Geyser's delay: sent at once, the client
/// may not show it).
pub const SKIN_DELAY: Duration = Duration::from_millis(100);

/// Where a profile's skin is to come from.
#[derive(Clone, Debug, PartialEq)]
pub enum Lookup {
    Default,
    Properties(Vec<Property>),
    Name(String),
    Id(Uuid),
    /// The skin of a mob of a plugin's own, here already.
    Own(Arc<[u8]>),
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
pub fn lookup(profile: &Tag) -> Lookup {
    let Tag::Compound(c) = profile else { return Lookup::Default };
    // Java clients take this one from the pack.
    if let Some(skin) = c.str("texture").and_then(own_skin) {
        return Lookup::Own(skin);
    }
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
    if props.iter().any(|p| p.name == "textures") {
        return Lookup::Properties(props);
    }
    let name = c.get("name").and_then(Tag::as_str).filter(|n| !n.is_empty());
    let id = match c.get("id") {
        Some(Tag::IntArray(a)) if a.len() == 4 => {
            let hi = (a[0] as u32 as u64) << 32 | a[1] as u32 as u64;
            let lo = (a[2] as u32 as u64) << 32 | a[3] as u32 as u64;
            Some(Uuid::from_u64_pair(hi, lo))
        }
        _ => None,
    };
    match (name, id) {
        (Some(n), None) => Lookup::Name(n.to_string()),
        (None, Some(id)) => Lookup::Id(id),
        _ => Lookup::Default,
    }
}

/// The skin a plugin gave its mob, by the picture's name in the Java pack
/// (`gems:entity/ruby_knight`).
fn own_skin(texture: &str) -> Option<Arc<[u8]>> {
    let (ns, name) = texture.split_once(":entity/")?;
    let skin = crate::game::mob::own::find(&format!("{ns}:{name}"))?.skin.as_ref()?;
    Some(skin.bedrock.clone())
}

/// Whether a skin has to be looked up off the connection's task (a network or disk call).
pub fn needs_service(l: &Lookup) -> bool {
    !matches!(l, Lookup::Default | Lookup::Own(_)) && crate::skin::service().is_some_and(|s| s.java_to_bedrock())
}

/// The Bedrock skin for a profile, or `None` for the default skin. Blocks on the network
/// the first time a skin is seen.
pub fn resolve(l: &Lookup) -> Option<Arc<[u8]>> {
    let s = crate::skin::service().filter(|s| s.java_to_bedrock())?;
    let props: Arc<[Property]> = match l {
        Lookup::Default | Lookup::Own(_) => return None,
        Lookup::Properties(p) => p.clone().into(),
        Lookup::Name(n) => s.offline_properties(n),
        Lookup::Id(id) => s.properties_by_id(*id),
    };
    s.bedrock_skin(&props)
}

/// PlayerList: the figure's entry with its skin, then the entry taken off again.
pub fn skin_packets(uuid: &Uuid, id: i32, skin: &[u8]) -> [(u32, Vec<u8>); 2] {
    let mut add = Vec::with_capacity(skin.len() + 64);
    add.uvar(1);
    add.uvar(1); // add
    add.u8(0); // legacy action byte: add
    add.b_uuid(uuid);
    add.zz64(id as i64);
    add.str(""); // a mannequin has no player name (Geyser)
    add.str(""); // xuid
    add.str(""); // PlayFab id
    add.str(""); // platform chat id
    add.i32_le(-1); // platform
    add.bytes(skin);
    add.bool(false); // teacher
    add.bool(false); // host
    add.bool(false); // split-screen sub-client
    add.bytes(&[0, 0, 0, 0xff]); // colour
    let mut remove = Vec::with_capacity(24);
    remove.uvar(1);
    remove.uvar(0); // remove
    remove.u8(1); // legacy action byte: remove
    remove.b_uuid(uuid);
    [(PLAYER_LIST, add), (PLAYER_LIST, remove)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::decor::mannequin::read_profile;

    fn of(s: &str) -> Lookup {
        lookup(&read_profile(&crate::command::snbt::parse_str(s).ok().unwrap()).unwrap())
    }

    /// Java clients resolve a name or an id alone; a whole profile is used as it is.
    #[test]
    fn skins_come_from_where_java_clients_take_them() {
        assert_eq!(of(r#""Notch""#), Lookup::Name("Notch".into()));
        assert_eq!(of(r#"{id:[I;0,0,0,1]}"#), Lookup::Id(Uuid::from_u64_pair(0, 1)));
        assert_eq!(of(r#"{id:[I;-1,0,0,1]}"#), Lookup::Id(Uuid::from_u64_pair(0xffff_ffff_0000_0000, 1)));
        assert_eq!(of(r#"{name:"Al",id:[I;0,0,0,1]}"#), Lookup::Default);
        assert_eq!(of("{}"), Lookup::Default);
        assert_eq!(of(r#"{texture:"entity/player/wide/alex"}"#), Lookup::Default);
        let with = of(r#"{name:"Al",properties:[{name:"textures",value:"e30=",signature:"c2ln"}]}"#);
        assert_eq!(with, Lookup::Properties(vec![Property { name: "textures".into(), value: "e30=".into(), signature: Some("c2ln".into()) }]));
        // Without a skin property the name is looked up.
        assert_eq!(of(r#"{name:"Al",properties:[{name:"other",value:"x"}]}"#), Lookup::Name("Al".into()));
    }

    /// The entry carries the skin and comes off the list again.
    #[test]
    fn the_skin_goes_on_the_list_and_off_again() {
        let u = Uuid::from_u64_pair(1, 2);
        let [(a, add), (r, remove)] = skin_packets(&u, 7, &[9, 9, 9]);
        assert_eq!((a, r), (PLAYER_LIST, PLAYER_LIST));
        assert_eq!(&add[..3], &[1, 1, 0]);
        assert_eq!(&remove[..3], &[1, 0, 1]);
        assert_eq!(remove.len(), 3 + 16);
        // The encoded skin as it is, three false flags, the colour.
        assert!(add.ends_with(&[9, 9, 9, 0, 0, 0, 0, 0, 0, 0xff]));
    }
}
