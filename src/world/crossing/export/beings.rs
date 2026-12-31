//! Creatures and things as Bedrock keeps them: each under a number of its own, and a list of them with
//! their chunk.

use super::{Job, Told};
use super::land::{Records, bytes};
use crate::bedrock::{mob_y_offset, mob_yaw_offset, saved_being};
use crate::game::mob::save::uuid_of;
use crate::game::mob::types;
use crate::nbt::{Compound, Tag};
use crate::world::crossing::land::Spot;
use uuid::Uuid;

/// A thing's name here as its number there. (0 and -1 say that there is none.)
pub fn number(u: Uuid) -> i64 {
    let n = u.as_u128();
    match (n >> 64) as i64 ^ n as i64 {
        n @ (0 | -1) => n - 2,
        n => n,
    }
}

/// Takes the frames out of `all`: they are blocks there.
pub fn take_frames(all: &mut Vec<Compound>) -> Vec<Compound> {
    let (frames, rest) = std::mem::take(all).into_iter().partition(|e| matches!(e.str("id"), Some("minecraft:item_frame" | "minecraft:glow_item_frame")));
    *all = rest;
    frames
}

/// Who a thing's data names under `key`.
fn who(e: &Compound, key: &str) -> Option<Uuid> {
    e.get(key).and_then(uuid_of)
}

/// Puts all of a chunk into `out`.
pub fn write(job: &Job, spot: Spot, all: &[Compound], out: &mut Records, news: &mut Told) {
    let mut ids: Vec<u8> = Vec::new();
    for (n, e) in all.iter().enumerate() {
        one(job, spot, e, &[n], &mut ids, out, news);
    }
    if !ids.is_empty() {
        out.push((spot.digest(), ids));
    }
}

/// One with all that ride on it. `at`: its place in the chunk's list, for one that has no name.
fn one(job: &Job, spot: Spot, e: &Compound, at: &[usize], ids: &mut Vec<u8>, out: &mut Records, news: &mut Told) -> Option<i64> {
    let riders: Vec<i64> = e
        .list("Passengers")
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .filter_map(|(n, r)| one(job, spot, r.as_compound()?, &[at, &[n]].concat(), ids, out, news))
        .collect();
    let name = e.str("id").unwrap_or("?");
    let own = who(e, "UUID").unwrap_or_else(|| Uuid::new_v3(&Uuid::NAMESPACE_OID, format!("{spot:?}{at:?}").as_bytes()));
    let id = number(own);
    let pos = e.numbers::<3>("Pos").filter(|p| p.iter().all(|v| v.is_finite()))?;
    let ty = types::by_name(name).map(types::get);
    let there = ty.map_or(pos, |ty| [pos[0], pos[1] + mob_y_offset(types::by_name(ty.name).unwrap_or(0)) as f64, pos[2]]);
    let Some(mut c) = saved_being(e, there, id) else {
        // (What lasts a moment is no loss.)
        let passing = ty.is_some_and(|t| t.name.ends_with("arrow") || matches!(t.name, "leash_knot" | "area_effect_cloud" | "lightning_bolt" | "evoker_fangs" | "fishing_bobber" | "eye_of_ender"));
        if !passing {
            *news.left.entry(name.trim_start_matches("minecraft:").to_string()).or_default() += 1;
        }
        return None;
    };
    let kind = types::by_name(name)?;
    let turned = mob_yaw_offset(kind);
    if turned != 0.0
        && let Some(Tag::List(_, r)) = c.get_mut("Rotation")
        && let Some(Tag::Float(yaw)) = r.first_mut()
    {
        *yaw += turned;
    }
    if let Some(m) = e.numbers::<3>("Motion") {
        c.insert("Motion", Tag::List(5, m.map(|v| Tag::Float(v as f32)).to_vec()));
    }
    c.insert("OnGround", Tag::Byte(e.flag("OnGround") as i8));
    c.insert("Fire", Tag::Short(e.short("Fire").unwrap_or(0).max(0)));
    if let Some(l @ Tag::List(8, t)) = e.get("Tags")
        && !t.is_empty()
    {
        c.insert("Tags", l.clone());
    }
    if !riders.is_empty() {
        let link = |(n, id): (usize, &i64)| Tag::Compound(Compound::of(vec![("entityID".into(), Tag::Long(*id)), ("linkID".into(), Tag::Int(n as i32))]));
        c.insert("LinksTag", Tag::List(10, riders.iter().enumerate().map(link).collect()));
    }
    let owner = who(e, "Owner").map(|u| number(job.there(u)));
    for k in ["OwnerNew", "OwnerID"] {
        c.insert(k, Tag::Long(owner.unwrap_or(-1)));
    }
    let mut holder = -1;
    if let Some(leash) = e.get("leash") {
        if let Some(at) = leash.ints::<3>() {
            // The knot is a thing there. (Several may hang on one.)
            holder = number(Uuid::new_v3(&Uuid::NAMESPACE_OID, format!("knot:{:?}:{at:?}", spot.dim).as_bytes()));
            let key = holder.to_le_bytes();
            if !ids.chunks_exact(8).any(|k| k == key) && at[0] >> 4 == spot.x && at[2] >> 4 == spot.z {
                let mut k = Compound::new();
                k.insert("identifier", Tag::String("minecraft:leash_knot".into()));
                k.insert("definitions", Tag::List(8, vec![Tag::String("+minecraft:leash_knot".into())]));
                k.insert("UniqueID", Tag::Long(holder));
                k.insert("Pos", Tag::List(5, [0.5, 0.25, 0.5].iter().zip(at).map(|(m, v)| Tag::Float(v as f32 + m)).collect()));
                k.insert("Rotation", Tag::List(5, vec![Tag::Float(0.0); 2]));
                k.insert("Persistent", Tag::Byte(1));
                ids.extend(key);
                out.push(([b"actorprefix".as_slice(), &key].concat(), bytes(&k)));
            }
        } else if let Some(u) = leash.as_compound().and_then(|l| who(l, "UUID")) {
            holder = number(job.there(u));
        }
    }
    c.insert("LeasherID", Tag::Long(holder));
    let key = id.to_le_bytes();
    if ids.chunks_exact(8).any(|k| k == key) || !job.once(id) {
        return None;
    }
    ids.extend(key);
    out.push(([b"actorprefix".as_slice(), &key].concat(), bytes(&c)));
    news.entities += 1;
    Some(id)
}
