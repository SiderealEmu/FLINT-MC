//! Java Edition packets for mobs: spawning (ADD_ENTITY and what pairing sends after it) and
//! the changes `ServerEntity.sendChanges` sends, written from `game::mob::track`.

use super::packets::{JavaPut, angle};
use crate::game::mob::data::{Synced, Value, flag};
use crate::game::mob::track::{MobSpawn, MobUpdate, pack_degrees};
use crate::game::mob::types_gen::{id as types_id, meta, ser};
use crate::game::mob::{MobType, attrs, body, own, types};
use crate::data::blocks::registry;
use crate::data::java_blocks::is_held_apart;
use crate::game::ItemStack;
use crate::net::buf::Put;
use crate::plugin::{content, models};

/// Clientbound play packet ids (26.4.1) used only here.
pub mod id {
    pub const DAMAGE_EVENT: i32 = 26;
    pub const ENTITY_POSITION_SYNC: i32 = 36;
    pub const TELEPORT_ENTITY: i32 = 129;
    pub const MOVE_ENTITY_POS: i32 = 55;
    pub const MOVE_ENTITY_POS_ROT: i32 = 56;
    pub const MOVE_MINECART_ALONG_TRACK: i32 = 57;
    pub const MOVE_ENTITY_ROT: i32 = 58;
    pub const ROTATE_HEAD: i32 = 86;
    pub const SET_ENTITY_LINK: i32 = 103;
    pub const SET_ENTITY_MOTION: i32 = 104;
    pub const PROJECTILE_POWER: i32 = 139;
    pub const SET_EQUIPMENT: i32 = 105;
    pub const SET_PASSENGERS: i32 = 110;
    pub const SWING_ANIMATION: i32 = 124;
    pub const UPDATE_ATTRIBUTES: i32 = 135;
}

/// The Java entity type id of a mob type.
pub fn entity_type(ty: u16) -> i32 {
    crate::data::items::entity_type(types::get(ty).name)
}

/// What a mob with a shape of its own is shown as where its kind cannot be made unseen.
fn stand_in(d: &Synced) -> Option<u16> {
    d.shape.and_then(|_| body::stand_in(d.ty)).map(|(ty, _)| ty)
}

/// `Entity.getYHeadRot`: only the living have a head to turn.
fn has_head(ty: u16) -> bool {
    types::get(ty).has(MobType::LIVING)
}

/// ADD_ENTITY for a mob.
pub fn add_entity(b: &mut Vec<u8>, s: &MobSpawn) {
    b.var(s.id);
    b.uuid(&s.uuid);
    b.var(entity_type(if s.data.apart { types_id::ITEM_DISPLAY } else { stand_in(&s.data).unwrap_or(s.ty) }));
    b.f64_be(s.pos[0]);
    b.f64_be(s.pos[1]);
    b.f64_be(s.pos[2]);
    b.lp_vec3(s.told_vel);
    b.u8(pack_degrees(s.pitch));
    b.u8(pack_degrees(s.yaw));
    b.u8(if has_head(s.ty) { pack_degrees(s.head_yaw) } else { 0 });
    b.var(s.spawn_data);
}

/// SET_ENTITY_DATA with the values in `mask` (bit = data id). False if there is nothing to send.
pub fn entity_data(b: &mut Vec<u8>, id: i32, data: &Synced, mut mask: u64) -> bool {
    if stand_in(data).is_some() {
        mask &= own::SHARED;
    }
    if mask == 0 {
        return false;
    }
    b.var(id);
    if data.apart {
        look_apart(b, data, &mut mask);
    }
    let mut m = mask;
    while m != 0 {
        let i = m.trailing_zeros() as u8;
        m &= m - 1;
        if i as usize >= data.vals.len() {
            break;
        }
        let s = data.serializer(i);
        b.u8(i);
        b.var(s as i32);
        if i == meta::ENTITY_SHARED_FLAGS && data.shape.is_some() {
            // Its bones are what players see (`mob::body`).
            b.u8(data.get(i).as_byte() & !flag::GLOWING | flag::INVISIBLE);
            continue;
        }
        if i == meta::ITEM_DISPLAY_ITEM_STACK
            && data.ty == types_id::ITEM_DISPLAY
            && let Value::Item(item) = data.get(i)
            && let Some(plain) = models::without_notes(item)
        {
            plain.write_java_plain(b);
            continue;
        }
        write_value(b, s, data.get(i));
    }
    b.u8(0xff);
    true
}

/// The values of a block display that Java clients know as an item display (`Synced.apart`): what it
/// holds, and how that is to be moved and turned to be where the block would be. Those written
/// here go from `mask`.
fn look_apart(b: &mut Vec<u8>, data: &Synced, mask: &mut u64) {
    const TURNED: u64 = 1 << meta::DISPLAY_TRANSLATION | 1 << meta::DISPLAY_LEFT_ROTATION | 1 << meta::DISPLAY_SCALE | 1 << meta::DISPLAY_RIGHT_ROTATION;
    const STATE: u64 = 1 << meta::BLOCK_DISPLAY_BLOCK_STATE;
    if *mask & (TURNED | STATE) == 0 {
        return;
    }
    let Value::State(state) = data.get(meta::BLOCK_DISPLAY_BLOCK_STATE) else { return };
    // (Of a block it was not made with, the item.)
    let look = content::get().filter(|_| is_held_apart(*state)).and_then(|c| c.look_apart(*state));
    let (stack, (x, y)) = look.unwrap_or_else(|| {
        let item = crate::data::items::item_id(registry().block_of(*state).name);
        (item.map_or(ItemStack::EMPTY, |id| ItemStack::new(id, 1)), (0, 0))
    });
    if *mask & STATE != 0 {
        b.u8(meta::ITEM_DISPLAY_ITEM_STACK);
        b.var(ser::ITEM_STACK as i32);
        stack.write_java_plain(b);
        *mask &= !STATE;
    }
    if let (Value::Vec3(at), Value::Quat(left), Value::Vec3(scale), Value::Quat(right)) =
        (data.get(meta::DISPLAY_TRANSLATION), data.get(meta::DISPLAY_LEFT_ROTATION), data.get(meta::DISPLAY_SCALE), data.get(meta::DISPLAY_RIGHT_ROTATION))
    {
        // A block display draws from the block's corner, an item display round its middle.
        let turned = models::qmul(*right, models::left_rotation([x as f32, y as f32], 1, 0.0));
        let middle = models::moved([0.5; 3], *left, *scale, *right);
        b.u8(meta::DISPLAY_TRANSLATION);
        b.var(ser::VECTOR3 as i32);
        (0..3).for_each(|i| b.f32_be(at[i] + middle[i]));
        b.u8(meta::DISPLAY_RIGHT_ROTATION);
        b.var(ser::QUATERNION as i32);
        models::qmul(turned, models::RIGHT_ROTATION).iter().for_each(|v| b.f32_be(*v));
        *mask &= !(1 << meta::DISPLAY_TRANSLATION | 1 << meta::DISPLAY_RIGHT_ROTATION);
    }
}

fn write_value(b: &mut Vec<u8>, s: u8, v: &Value) {
    let s = s as i32;
    match v {
        Value::Byte(x) => b.u8(*x),
        // A painting's variant is a holder that could also be sent whole: ids count from 1.
        Value::Int(x) => b.var(if s == ser::PAINTING_VARIANT { *x + 1 } else { *x }),
        Value::Long(x) => b.uvar64(*x as u64),
        Value::Float(x) => b.f32_be(*x),
        Value::Str(x) => b.str(x),
        Value::Text(t) => {
            if s == ser::OPTIONAL_COMPONENT {
                b.bool(t.is_some());
                if let Some(t) = t {
                    crate::nbt::write_network(t, b);
                }
            } else {
                match t {
                    Some(t) => crate::nbt::write_network(t, b),
                    None => b.text_nbt(""),
                }
            }
        }
        Value::Item(i) => i.write_java_plain(b),
        Value::Bool(x) => b.bool(*x),
        Value::Rotations(r) => {
            for f in r {
                b.f32_be(*f);
            }
        }
        Value::Pos(p) => {
            if s == ser::OPTIONAL_BLOCK_POS {
                b.bool(p.is_some());
            }
            if let Some([x, y, z]) = p {
                b.block_pos(*x, *y, *z);
            } else if s != ser::OPTIONAL_BLOCK_POS {
                b.block_pos(0, 0, 0);
            }
        }
        Value::Uuid(u) => {
            b.bool(u.is_some());
            if let Some(u) = u {
                b.uuid(u);
            }
        }
        Value::State(st) => b.var(crate::data::java_blocks::shown(*st) as i32),
        Value::Particle(p) => {
            b.var(p.ty);
            if crate::game::effect::particle_has_color(p.ty as u16) || crate::game::effect::particle_has_power(p.ty as u16) {
                b.i32_be(p.color);
            }
        }
        Value::ParticleWith(all) => b.extend_from_slice(all),
        Value::Particles(list) => {
            b.var(list.len() as i32);
            for p in list.iter() {
                b.var(p.ty);
                if crate::game::effect::particle_has_color(p.ty as u16) {
                    b.i32_be(p.color);
                }
            }
        }
        Value::Villager { ty, profession, level } => {
            b.var(*ty);
            b.var(*profession);
            b.var(*level);
        }
        Value::OptUint(u) => b.var(u.map_or(0, |x| x as i32 + 1)),
        Value::GlobalPos(g) => {
            b.bool(g.is_some());
            if let Some((dim, [x, y, z])) = g.as_deref() {
                b.str(dim);
                b.block_pos(*x, *y, *z);
            }
        }
        Value::Vec3(v) => {
            for f in v {
                b.f32_be(*f);
            }
        }
        Value::Quat(q) => {
            for f in q {
                b.f32_be(*f);
            }
        }
        Value::Profile(p) => write_profile(b, p),
    }
}

/// `ResolvableProfile.STREAM_CODEC` for a profile in its saved form: a whole game profile
/// (id and name both known) or the partial one, then the skin patch.
pub fn write_profile(b: &mut Vec<u8>, p: &crate::nbt::Tag) {
    use crate::nbt::Tag;
    let c = p.as_compound();
    let name = c.and_then(|c| c.str("name"));
    let id = c.and_then(|c| match c.get("id") {
        Some(Tag::IntArray(a)) if a.len() == 4 => {
            Some(uuid::Uuid::from_u128(a.iter().fold(0u128, |acc, &v| (acc << 32) | v as u32 as u128)))
        }
        _ => None,
    });
    let props: &[Tag] = match c.and_then(|c| c.get("properties")) {
        Some(Tag::List(_, l)) => l,
        _ => &[],
    };
    let write_props = |b: &mut Vec<u8>| {
        b.var(props.len() as i32);
        for p in props {
            let p = p.as_compound();
            b.str(p.and_then(|p| p.str("name")).unwrap_or(""));
            b.str(p.and_then(|p| p.str("value")).unwrap_or(""));
            let sig = p.and_then(|p| p.str("signature"));
            b.bool(sig.is_some());
            if let Some(sig) = sig {
                b.str(sig);
            }
        }
    };
    match (name, id) {
        (Some(name), Some(id)) => {
            b.bool(true);
            b.uuid(&id);
            b.str(name);
            write_props(b);
        }
        _ => {
            b.bool(false);
            b.bool(name.is_some());
            if let Some(name) = name {
                b.str(name);
            }
            b.bool(id.is_some());
            if let Some(id) = id {
                b.uuid(&id);
            }
            write_props(b);
        }
    }
    for key in ["texture", "cape", "elytra"] {
        let v = c.and_then(|c| c.str(key));
        b.bool(v.is_some());
        if let Some(v) = v {
            b.str(v);
        }
    }
    let model = c.and_then(|c| c.str("model"));
    b.bool(model.is_some());
    if let Some(m) = model {
        b.bool(m == "slim");
    }
}

/// UPDATE_ATTRIBUTES. False if the list is empty.
pub fn attributes(b: &mut Vec<u8>, id: i32, list: &[(u8, f64, Vec<attrs::Modifier>)]) -> bool {
    if list.is_empty() {
        return false;
    }
    b.var(id);
    b.var(list.len() as i32);
    for (a, base, mods) in list {
        b.var(*a as i32);
        b.f64_be(*base);
        b.var(mods.len() as i32);
        for m in mods {
            b.str(&m.id);
            b.f64_be(m.amount);
            b.u8(m.op as u8);
        }
    }
    true
}

/// SET_EQUIPMENT (Java equipment slot ids: mainhand 0, offhand 1, feet 2 ... head 5, body 6,
/// saddle 7). False if there is nothing to send.
pub fn equipment(b: &mut Vec<u8>, id: i32, slots: &[(u8, crate::game::ItemStack)]) -> bool {
    if slots.is_empty() {
        return false;
    }
    b.var(id);
    for (i, (slot, item)) in slots.iter().enumerate() {
        b.u8(if i + 1 < slots.len() { slot | 0x80 } else { *slot });
        item.write_java_plain(b);
    }
    true
}

/// The packets for `list`, once for every connection.
pub fn updates(list: &[MobUpdate], threshold: Option<usize>) -> crate::game::Wire {
    let mut w = crate::game::Wire::new(threshold, list.len(), 18);
    for u in list {
        w.add(|b| {
            if let Some((pid, body)) = update(u) {
                b.var(pid);
                b.extend_from_slice(&body);
            }
        });
    }
    w
}

/// One tracked change as a Java packet: (packet id, body). None when Java has nothing for it.
pub fn update(u: &MobUpdate) -> Option<(i32, Vec<u8>)> {
    let mut b = Vec::with_capacity(32);
    let pid = match u {
        MobUpdate::Move { id, ty, from, to, pos, rot, sync, near, yaw, pitch, head_yaw, on_ground, path } => {
            if let Some(vel) = path.put {
                b.var(*id);
                to.iter().chain(&vel).for_each(|c| b.f64_be(*c));
                b.f32_be(*yaw);
                b.f32_be(*pitch);
                b.i32_be(0); // nothing of it relative
                b.bool(*on_ground);
                id::TELEPORT_ENTITY
            } else if *sync && !near {
                // ENTITY_POSITION_SYNC: a plain way to the absolute position, or one with steps.
                b.var(*id);
                b.var(!path.is_plain() as i32);
                if path.is_plain() {
                    to.iter().for_each(|c| b.f64_be(*c));
                } else {
                    b.var(path.steps(*to).count() as i32);
                    for (at, ticks) in path.steps(*to) {
                        at.iter().for_each(|c| b.f64_be(*c));
                        b.var(ticks as i32);
                    }
                    b.bool(path.now);
                }
                b.f32_be(*yaw);
                b.f32_be(*pitch);
                b.f32_be(if has_head(*ty) { *head_yaw } else { 0.0 });
                b.bool(*on_ground);
                id::ENTITY_POSITION_SYNC
            } else {
                b.var(*id);
                if *pos {
                    // 26.x VecDelta: three shorts of 1/4096 block, for each step if there are any.
                    let delta = |b: &mut Vec<u8>, from: [f64; 3], to: [f64; 3]| {
                        for k in 0..3 {
                            // VecDeltaCodec: Math.round(v * 4096).
                            let enc = |v: f64| (v * 4096.0 + 0.5).floor() as i64;
                            b.i16_be((enc(to[k]) - enc(from[k])) as i16);
                        }
                    };
                    b.var(*on_ground as i32 | (path.steps(*to).count() as i32) << 1);
                    if path.is_plain() {
                        delta(&mut b, *from, *to);
                    } else {
                        b.bool(path.now);
                        let mut last = *from;
                        for (at, ticks) in path.steps(*to) {
                            b.var(ticks as i32);
                            delta(&mut b, last, at);
                            last = at;
                        }
                    }
                    if *rot {
                        b.u8(angle(*yaw));
                        b.u8(angle(*pitch));
                        id::MOVE_ENTITY_POS_ROT
                    } else {
                        id::MOVE_ENTITY_POS
                    }
                } else {
                    // Here the ground comes first, unlike in the absolute position packet.
                    b.bool(*on_ground);
                    b.u8(angle(*yaw));
                    b.u8(angle(*pitch));
                    id::MOVE_ENTITY_ROT
                }
            }
        }
        MobUpdate::Far { .. } | MobUpdate::Near { .. } | MobUpdate::Air { due: true, .. } => return None, // for Bedrock
        MobUpdate::Exact { id, head_yaw, at } => {
            b.var(*id);
            b.var(0); // a plain way
            at.pos.iter().for_each(|c| b.f64_be(*c));
            b.f32_be(at.yaw);
            b.f32_be(at.pitch);
            b.f32_be(if has_head(at.ty) { *head_yaw } else { 0.0 });
            b.bool(at.on_ground);
            id::ENTITY_POSITION_SYNC
        }
        MobUpdate::Head { at, .. } if !has_head(at.ty) => return None,
        MobUpdate::Head { id, head_yaw, .. } => {
            b.var(*id);
            b.u8(angle(*head_yaw));
            id::ROTATE_HEAD
        }
        MobUpdate::Motion { id, vel } => {
            motion(&mut b, *id, *vel);
            id::SET_ENTITY_MOTION
        }
        // (`Conn` tells older clients.)
        // (Its displays hold them: `body`.)
        MobUpdate::Unfelt { .. } | MobUpdate::OnShape { .. } => return None,
        MobUpdate::Power { id, power } => {
            b.var(*id);
            b.f64_be(*power);
            id::PROJECTILE_POWER
        }
        MobUpdate::CartSteps { id, steps } => {
            b.var(*id);
            b.var(steps.len() as i32);
            for s in steps {
                for v in s.pos.iter().chain(&s.vel) {
                    b.f64_be(*v);
                }
                b.u8(crate::game::mob::track::pack_degrees(s.yaw));
                b.u8(crate::game::mob::track::pack_degrees(s.pitch));
                b.f32_be(s.weight);
            }
            id::MOVE_MINECART_ALONG_TRACK
        }
        MobUpdate::Data { id, data, dirty, .. } => {
            if !entity_data(&mut b, *id, data, *dirty) {
                return None;
            }
            super::packets::cb::SET_ENTITY_DATA
        }
        MobUpdate::Air { id, data, .. } => {
            if !entity_data(&mut b, *id, data, crate::game::mob::track::AIR) {
                return None;
            }
            super::packets::cb::SET_ENTITY_DATA
        }
        MobUpdate::Attributes { id, list } => {
            if !attributes(&mut b, *id, list) {
                return None;
            }
            id::UPDATE_ATTRIBUTES
        }
        MobUpdate::Equipment { id, slots } => {
            if !equipment(&mut b, *id, slots) {
                return None;
            }
            id::SET_EQUIPMENT
        }
        MobUpdate::Event { id, event } | MobUpdate::JavaEvent { id, event } => {
            b.i32_be(*id);
            b.u8(*event);
            super::packets::cb::ENTITY_EVENT
        }
        MobUpdate::Damage { id, kind, attacker, direct, pos, .. } => {
            b.var(*id);
            b.var(super::conn::damage_type_id(*kind));
            b.var(attacker.map_or(0, |a| a + 1));
            b.var(direct.map_or(0, |a| a + 1));
            // (`sourcePositionRaw`: only of what no thing has done.)
            let pos = pos.filter(|_| attacker.is_none() && direct.is_none());
            b.bool(pos.is_some());
            pos.iter().flatten().for_each(|c| b.f64_be(*c));
            id::DAMAGE_EVENT
        }
        MobUpdate::Swing { id, offhand, motion } => {
            // 26.x: ANIMATE no longer swings arms; SWING_ANIMATION carries the hand, the
            // animation type and its duration.
            b.var(*id);
            b.var(*offhand as i32);
            b.var(motion.kind as i32);
            b.var(motion.ticks);
            id::SWING_ANIMATION
        }
        MobUpdate::Flight { .. } | MobUpdate::Piece { .. } | MobUpdate::Drank { .. } | MobUpdate::BedrockAttack { .. } | MobUpdate::LandingDust { .. } | MobUpdate::Fed { .. } | MobUpdate::Hearts { .. } | MobUpdate::BedrockEvent { .. } | MobUpdate::Fish { .. } | MobUpdate::Shrugged { .. } => return None,
        MobUpdate::Leash { id, holder } => {
            entity_link(&mut b, *id, *holder);
            id::SET_ENTITY_LINK
        }
        MobUpdate::Passengers { id, list, .. } => {
            passengers(&mut b, *id, list);
            id::SET_PASSENGERS
        }
    };
    Some((pid, b))
}

/// SET_PASSENGERS: everyone on `vehicle`, in the order they got on.
pub fn passengers(b: &mut Vec<u8>, vehicle: i32, list: &[i32]) {
    b.var(vehicle);
    b.var(list.len() as i32);
    for p in list {
        b.var(*p);
    }
}

/// Everything pairing sends after ADD_ENTITY (vanilla `ServerEntity.sendPairingData`):
/// non-default data, syncable attributes, equipment, passengers. `last`: it is the last one of
/// those on its mount that is shown now. (Vanilla sends the mount's list with every one of them.)
pub fn pairing(s: &MobSpawn, last: bool) -> Vec<(i32, Vec<u8>)> {
    let mut out = Vec::new();
    let mut b = Vec::new();
    let unseen = if s.data.shape.is_some() { 1 << meta::ENTITY_SHARED_FLAGS } else { 0 };
    if entity_data(&mut b, s.id, &s.data, s.data.set | unseen) {
        out.push((super::packets::cb::SET_ENTITY_DATA, std::mem::take(&mut b)));
    }
    if attributes(&mut b, s.id, &s.attrs) {
        out.push((id::UPDATE_ATTRIBUTES, std::mem::take(&mut b)));
    }
    // (What one with a shape holds and wears is shown by its displays: `body`.)
    let drawn = |k: usize| s.data.shape.is_none() || !crate::game::mob::body::SHOWN.contains(&k);
    let slots: Vec<(u8, crate::game::ItemStack)> =
        s.equipment.iter().enumerate().filter(|(k, i)| !i.is_empty() && drawn(*k)).map(|(k, i)| (k as u8, i.clone())).collect();
    if equipment(&mut b, s.id, &slots) {
        out.push((id::SET_EQUIPMENT, std::mem::take(&mut b)));
    }
    if !s.passengers.is_empty() {
        passengers(&mut b, s.id, &s.passengers);
        out.push((id::SET_PASSENGERS, std::mem::take(&mut b)));
    }
    // A passenger shown after its vehicle: the vehicle's list again, now that this one exists.
    if let Some(v) = s.vehicle
        && last
    {
        passengers(&mut b, v, &s.vehicle_passengers);
        out.push((id::SET_PASSENGERS, std::mem::take(&mut b)));
    }
    if s.leash.is_some() {
        entity_link(&mut b, s.id, s.leash);
        out.push((id::SET_ENTITY_LINK, b));
    }
    out
}

/// SET_ENTITY_MOTION.
pub fn motion(b: &mut Vec<u8>, id: i32, vel: [f64; 3]) {
    b.var(id);
    b.lp_vec3(vel);
}

/// SET_ENTITY_LINK: who holds an entity's lead (two plain ints; 0 for nobody).
fn entity_link(b: &mut Vec<u8>, id: i32, holder: Option<i32>) {
    b.i32_be(id);
    b.i32_be(holder.unwrap_or(0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::mob::decor::mannequin;
    use crate::nbt::Tag;

    /// Flint's notes on a model stay with the server; what others write into an item is sent.
    #[test]
    fn a_model_is_sent_without_notes() {
        let sent = |note: &str| {
            let mut item = ItemStack::new(1, 1);
            item.set_component("item_model", Tag::String("a:b".into()));
            let mut data = crate::nbt::Compound::new();
            data.insert(note, Tag::String("a:b".into()));
            item.set_component("custom_data", Tag::Compound(data));
            let mut d = crate::game::mob::data::Data::new(types_id::ITEM_DISPLAY);
            d.set(meta::ITEM_DISPLAY_ITEM_STACK, Value::Item(item));
            let mut b = Vec::new();
            assert!(entity_data(&mut b, 7, &d.snapshot(), 1 << meta::ITEM_DISPLAY_ITEM_STACK));
            b
        };
        let has = |b: &[u8], what: &str| b.windows(what.len()).any(|w| w == what.as_bytes());
        let (model, other) = (sent(models::MODEL), sent("mine"));
        assert!(has(&model, "a:b") && !has(&model, models::MODEL));
        assert!(has(&other, "a:b") && has(&other, "mine"));
    }

    /// `VecDelta.Stepped` and `PositionPath.Stepped`: where it bounced on the way comes along.
    #[test]
    fn a_way_with_steps() {
        use crate::game::mob::track::Path;
        let path = Path { ticks: 2, now: true, turns: Some([([1.0, 0.5, 0.0], 1)].into()), put: None };
        let went = |sync, ty| MobUpdate::Move { id: 5, ty, from: [1.0, 1.0, 0.0], to: [1.0, 0.75, 0.0], pos: true, rot: false, sync, near: false, yaw: 1.0, pitch: 2.0, head_yaw: 3.0, on_ground: true, path: path.clone() };
        let cow = crate::game::mob::types_gen::id::COW;
        assert_eq!(update(&went(false, cow)).unwrap(), (id::MOVE_ENTITY_POS, vec![5, 1 | 2 << 1, 1, 1, 0, 0, 0xf8, 0, 0, 0, 2, 0, 0, 4, 0, 0, 0]));
        let mut b = vec![5u8, 1, 2];
        for (at, ticks) in [([1.0, 0.5, 0.0], 1), ([1.0f64, 0.75, 0.0], 2)] {
            at.iter().for_each(|c: &f64| b.f64_be(*c));
            b.u8(ticks);
        }
        b.u8(1);
        [1.0, 2.0, 3.0].iter().for_each(|f| b.f32_be(*f));
        b.u8(1);
        assert_eq!(update(&went(true, cow)).unwrap(), (id::ENTITY_POSITION_SYNC, b.clone()));
        // What does not live has no head to turn.
        let n = b.len();
        b[n - 5..n - 1].fill(0);
        assert_eq!(update(&went(true, crate::game::mob::types_gen::id::MINECART)).unwrap().1, b);
    }

    /// `ClientboundSetEntityLinkPacket`: the leashed entity and its holder as plain ints.
    #[test]
    fn the_link_packet_is_two_plain_ints() {
        let mut b = Vec::new();
        entity_link(&mut b, 300, Some(7));
        assert_eq!(b, [0, 0, 1, 44, 0, 0, 0, 7]);
        b.clear();
        entity_link(&mut b, 300, None);
        assert_eq!(b, [0, 0, 1, 44, 0, 0, 0, 0], "0 for nobody");
    }

    /// `ClientboundMoveEntityPacket.Rot`: the id, whether it is on the ground, then the angles.
    #[test]
    fn a_turn_on_the_spot_goes_out_as_the_client_reads_it() {
        let turn = MobUpdate::Move { id: 5, ty: 0, from: [0.0; 3], to: [0.0; 3], pos: false, rot: true, sync: false, near: false, yaw: 90.0, pitch: -45.0, head_yaw: 0.0, on_ground: true, path: Default::default() };
        assert_eq!(update(&turn), Some((id::MOVE_ENTITY_ROT, vec![5, 1, 64, 224])));
    }

    fn snbt(s: &str) -> Tag {
        crate::command::snbt::parse_str(s).ok().unwrap()
    }

    #[test]
    fn profiles_go_out_as_the_client_reads_them() {
        let mut b = Vec::new();
        write_profile(&mut b, &mannequin::empty_profile());
        assert_eq!(b, [0, 0, 0, 0, 0, 0, 0, 0], "partial, no name, no id, no properties, empty patch");
        let mut b = Vec::new();
        write_profile(&mut b, &mannequin::read_profile(&Tag::String("Al".into())).unwrap());
        assert_eq!(b, [0, 1, 2, b'A', b'l', 0, 0, 0, 0, 0, 0]);
        let mut b = Vec::new();
        write_profile(&mut b, &mannequin::read_profile(&snbt(r#"{name:"Al",id:[I;0,0,0,1]}"#)).unwrap());
        assert_eq!(b[0], 1, "with both id and name it is a whole profile");
        assert_eq!(&b[1..17], &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(&b[17..], &[2, b'A', b'l', 0, 0, 0, 0, 0]);
    }
}
