//! The blocks of a moving structure that a client is shown together (`bedrock::hull`): what is seen
//! is one entity for each plate, which goes with the plate's first block (`moving::Joined`). The blocks have
//! no actor of their own, but for those near the player: to be stood on and to be hit, these have
//! the fox that would hold them, unseen and with nothing in its mouth.
//!
//! So it goes for the blocks nobody sees, too (`Joined::Unseen`), for every client: the thousand
//! barriers that are the decks and walls of a ship would be as many creatures.

use super::*;
use crate::bedrock::hull;
use crate::game::mob::decor::moving::Joined;

/// A block that is shown as a part of a plate, once its structure has moved.
#[derive(Clone, Debug)]
pub(super) struct Under {
    joined: Joined,
    /// What the client has of the plate, if this is its first block.
    plate: Option<Box<hull::Told>>,
}

/// So near the middle of a block has to be to the player's feet to be there for them, and so far it goes again.
/// (Their box ends two blocks above these. What they click on is there by itself: `sim::structure_clicks`.)
const NEAR: f64 = 4.5;
const FAR: f64 = 6.0;

/// The actor of the plate whose first block this entity is. (No entity has both of these bits.)
fn plate_actor(id: i32) -> i32 {
    tag_actor(id) ^ SECOND
}

/// What a block is to this client.
fn joined(d: &Synced, shown: &Shown) -> Joined {
    match d.piece {
        Some(Piece::Block { joined, .. }) if shown.own_hull || joined == Joined::Unseen => joined,
        _ => Joined::Not,
    }
}

impl Shown {
    /// Whether it is only there for a player who is near (`comes_near`).
    pub fn is_under(&self) -> bool {
        self.under.is_some()
    }

    /// The actor beside its own that a client has for a plate.
    pub fn plate(&self, id: i32) -> Option<i32> {
        self.under.as_ref()?.plate.as_ref().map(|_| plate_actor(id))
    }

    /// Whether it should be there for a player whose feet are at `eye` and who is going to be `fall`
    /// lower soon, if it is not as it is now.
    pub fn comes_near(&self, eye: [f64; 3], fall: f64) -> Option<bool> {
        self.under.as_ref()?;
        let there = self.form == Form::Held;
        let [x, mut y, z] = [0, 1, 2].map(|i| self.pos[i] + if i == 1 { 0.5 } else { 0.0 } - eye[i]);
        y = if y < 0.0 { (y + fall).min(0.0) } else { y };
        let far = (x * x + y * y + z * z).sqrt();
        let near = far < if there { FAR } else { NEAR } && self.display.as_ref().is_some_and(|d| tall(d) > 0.0);
        (there != near).then_some(!there)
    }
}

/// One that nobody sees is never there from the start, however its structure stands.
pub(super) fn come_unseen(id: i32, shown: &mut Shown) -> Option<Vec<(u32, Vec<u8>)>> {
    let data = shown.display.clone().filter(|d| joined(d, shown) == Joined::Unseen)?;
    come(id, super::super::display::quat(&data, m::DISPLAY_LEFT_ROTATION), shown)
}

/// A block that comes into view while its structure stands askew: under a plate from the start, if
/// it is a part of one.
pub(super) fn come(id: i32, turn: [f32; 4], shown: &mut Shown) -> Option<Vec<(u32, Vec<u8>)>> {
    let data = shown.display.clone().filter(|d| joined(d, shown) != Joined::Not)?;
    let mut out = Vec::new();
    shown.turn = turn;
    enter(id, &data, shown, &mut out);
    (shown.replaced, shown.second) = (None, false);
    Some(out)
}

/// The player came near a block under a plate, or went away from it.
pub fn set_near(id: i32, shown: &mut Shown, near: bool) -> Vec<(u32, Vec<u8>)> {
    let actor = actor(id, shown);
    let Some(data) = shown.display.clone().filter(|_| shown.under.is_some()) else { return Vec::new() };
    if !near {
        shown.form = Form::Hidden;
        return vec![remove(actor)];
    }
    shown.form = Form::Held;
    shown.sent = metadata(&data, actor, [0.0; 2]).prints();
    add_actor(&spawned(actor, data, shown.pos, [0.0; 2]), None)
}

/// Take in what happens to a block of a structure, if it is to be a part of a plate or was one. False:
/// it is not, and goes the usual way.
pub(super) fn update(u: &MobUpdate, shown: &mut Shown, out: &mut Vec<(u32, Vec<u8>)>) -> bool {
    let id = u.id();
    match u {
        MobUpdate::Data { data, .. } if data.piece.is_some() => match (joined(data, shown), shown.under.is_some()) {
            (Joined::Not, false) => false,
            (Joined::Not, true) => {
                leave(id, shown, out);
                shown.display = Some(data.clone());
                // (Held as it stands, or in steps if nothing can hold it.)
                hold_piece(id, data, shown, out);
                true
            }
            // (Until it moves it is a block like any other.)
            (joined, false) if shown.form != Form::Held && joined != Joined::Unseen => false,
            (_, false) => {
                enter(id, data, shown, out);
                true
            }
            (joined, true) => {
                let new = std::sync::Arc::new(in_hands(data));
                if shown.form == Form::Held && shown.display.as_ref().is_none_or(|d| tall(d) != tall(&new)) {
                    out.extend(changed_data(actor(id, shown), &new, 0, shown));
                }
                shown.display = Some(new);
                shown.under.iter_mut().for_each(|u| u.joined = joined);
                tell(id, shown, out);
                true
            }
        },
        MobUpdate::Piece { pos, turn, .. } => {
            if shown.under.is_none() {
                let Some(data) = shown.display.clone().filter(|d| joined(d, shown) != Joined::Not) else { return false };
                (shown.pos, shown.turn) = (*pos, *turn);
                enter(id, &data, shown, out);
            } else if !shown.is_about_at(*pos, *turn) {
                (shown.pos, shown.turn) = (*pos, *turn);
                tell(id, shown, out);
                if shown.form == Form::Held {
                    out.push(move_absolute(actor(id, shown), shown, false));
                }
            }
            true
        }
        MobUpdate::Flight { .. } if shown.under.is_some() => {
            leave(id, shown, out);
            false
        }
        _ => false,
    }
}

/// From now on a block is seen as a part of its plate.
fn enter(id: i32, data: &std::sync::Arc<Synced>, shown: &mut Shown, out: &mut Vec<(u32, Vec<u8>)>) {
    if shown.form != Form::Hidden {
        shown.replaced = Some(actor(id, shown));
        shown.second ^= true;
    }
    (shown.form, shown.held, shown.hand, shown.still, shown.shift) = (Form::Hidden, None, None, None, [0.0; 3]);
    shown.display = Some(std::sync::Arc::new(in_hands(data)));
    shown.under = Some(Under { joined: joined(data, shown), plate: None });
    tell(id, shown, out);
}

/// It is a block by itself again: as if it were a falling block that is far from its place.
fn leave(id: i32, shown: &mut Shown, out: &mut Vec<(u32, Vec<u8>)>) {
    out.extend(shown.plate(id).map(remove));
    shown.under = None;
    let_go(shown);
}

/// Tell the client of the plate, if this is its first block.
fn tell(id: i32, shown: &mut Shown, out: &mut Vec<(u32, Vec<u8>)>) {
    let Some(under) = shown.under.as_mut() else { return };
    let state = shown.display.as_ref().map(|d| d.get(m::BLOCK_DISPLAY_BLOCK_STATE).clone());
    let new = match (under.joined, state) {
        (Joined::First(size), Some(Value::State(state))) => hull::Told::new(state, size, 0, shown.pos, shown.turn, under.plate.as_deref()),
        (Joined::Fences { size, ends }, Some(Value::State(state))) => hull::Told::new(state, size, ends, shown.pos, shown.turn, under.plate.as_deref()),
        _ => None,
    };
    let actor = plate_actor(id);
    match (&new, &under.plate) {
        (None, None) => {}
        (None, Some(_)) => out.push(remove(actor)),
        (Some(new), None) => out.push(add_plate(actor, new)),
        (Some(new), Some(last)) => {
            if new.differs(last) {
                let mut b = Vec::with_capacity(40);
                b.uvar64(actor as u64);
                numbers(new.numbers(Some(last))).write(&mut b);
                new.put_properties(&mut b, Some(last));
                b.uvar64(0); // tick
                out.push((SET_ACTOR_DATA, b));
            }
            if new.at != last.at {
                let mut b = Vec::with_capacity(24);
                put_place(&mut b, actor, false, false, new.at, (0.0, 0.0, 0.0));
                out.push((MOVE_ACTOR_ABSOLUTE, b));
            }
        }
    }
    under.plate = new.map(Box::new);
}

fn numbers(list: Vec<(u32, i32)>) -> Meta {
    let mut meta = Meta::default();
    list.into_iter().for_each(|(key, v)| meta.put(key, META_T_I32, |b| b.zz32(v)));
    meta
}

fn add_plate(id: i32, told: &hull::Told) -> (u32, Vec<u8>) {
    let mut b = Vec::with_capacity(96);
    b.zz64(id as i64);
    b.uvar64(id as u64);
    b.str(hull::ACTOR);
    b.vec3(told.at[0] as f32, told.at[1] as f32, told.at[2] as f32);
    b.vec3(0.0, 0.0, 0.0);
    (0..4).for_each(|_| b.f32_le(0.0)); // pitch, yaw, head and body yaw: its bones turn
    b.uvar(0); // attributes
    let mut meta = numbers(told.numbers(None));
    let flags: u64 = 1 << bf::NO_AI | 1 << bf::SILENT | 1 << bf::FIRE_IMMUNE;
    meta.put(key::FLAGS, META_T_I64, |b| b.zz64(flags as i64));
    meta.put(key::SCALE, META_T_F32, |b| b.f32_le(1.0));
    // Nothing to run into or to hit.
    meta.put(key::WIDTH, META_T_F32, |b| b.f32_le(0.0));
    meta.put(key::HEIGHT, META_T_F32, |b| b.f32_le(0.0));
    meta.write(&mut b);
    told.put_properties(&mut b, None);
    b.uvar(0); // links
    b.bool(false); // not riding a block
    (ADD_ACTOR, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::buf::Reader;

    fn data(joined: Joined, tall: f32) -> Synced {
        let stone = crate::data::blocks::registry().block("stone").unwrap().default;
        let mut d = Synced::new(ty::BLOCK_DISPLAY);
        d.vals[m::BLOCK_DISPLAY_BLOCK_STATE as usize] = Value::State(stone);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.0, 0.0, 1.0]);
        d.piece = Some(Piece::Block { state: stone, at: [2.0, -0.5, 0.0], tall, many: false, gathered: false, joined });
        d
    }

    fn shown(d: &Synced) -> Shown {
        let mut s = spawned(9, d.clone().into(), [0.5, 64.5, 0.5], [0.0; 2]);
        s.vehicle = Some(8);
        let mut shown = Shown::of(&s, false);
        shown.own_hull = true;
        shown
    }

    /// What it leads to: the packets, and for each the actor and, for one that comes, its type.
    fn told(shown: &mut Shown, u: MobUpdate) -> Vec<(u32, i64, String)> {
        let mut out = Vec::new();
        super::super::update(&u, shown, &mut out);
        out.iter().map(|p| said(p)).collect()
    }

    fn said((pid, b): &(u32, Vec<u8>)) -> (u32, i64, String) {
        let mut r = Reader::new(b);
        let id = if matches!(*pid, ADD_ACTOR | REMOVE_ACTOR) { r.zz64().unwrap() } else { r.uvar64().unwrap() as i64 };
        let kind = if *pid == ADD_ACTOR { (r.uvar64().unwrap(), r.str(64).unwrap().to_string()).1 } else { String::new() };
        (*pid, id, kind)
    }

    fn go(x: f64, deg: f32) -> MobUpdate {
        let (sin, cos) = (deg.to_radians() / 2.0).sin_cos();
        MobUpdate::Piece { id: 9, pos: [x, 64.0, 0.5], turn: [0.0, sin, 0.0, cos] }
    }

    fn change(joined: Joined, tall: f32) -> MobUpdate {
        MobUpdate::Data { id: 9, data: data(joined, tall).into(), dirty: 1, health: 0.0, max_health: 0.0 }
    }

    /// A plate's first block brings the plate once the structure moves; the block itself is only
    /// there for who is near.
    #[test]
    fn a_plate_comes_for_its_blocks() {
        let plate = (9 ^ 0x6000_0000) as i64;
        let mut s = shown(&data(Joined::First([3, 1, 2]), 1.0));
        assert_eq!((s.form, s.plate(9)), (Form::Own, None), "a falling block until it moves");
        assert_eq!(told(&mut s, go(2.6, 0.0)), [(ADD_ACTOR, plate, hull::ACTOR.into())]);
        assert_eq!((s.replaced.take(), s.form, s.plate(9), lags(&s)), (Some(9), Form::Hidden, Some(plate as i32), None));
        assert_eq!(told(&mut s, go(3.0, 0.0)), [(MOVE_ACTOR_ABSOLUTE, plate, String::new())]);
        assert_eq!(told(&mut s, go(3.0, 3.0)).iter().map(|p| p.0).collect::<Vec<_>>(), [SET_ACTOR_DATA, MOVE_ACTOR_ABSOLUTE]);
        assert!(told(&mut s, go(3.001, 3.0)).is_empty());
        // Somebody comes near.
        assert_eq!((s.comes_near([3.0, 65.0, 9.0], 0.0), s.comes_near([3.0, 65.0, 4.0], 0.0)), (None, Some(true)));
        assert_eq!((s.comes_near([3.0, 80.0, 0.5], 0.0), s.comes_near([3.0, 80.0, 0.5], 12.0)), (None, Some(true)), "falling onto it");
        let own = (9 | SECOND) as i64;
        let out = set_near(9, &mut s, true);
        assert_eq!(out.iter().map(said).collect::<Vec<_>>(), [(ADD_ACTOR, own, "minecraft:fox".into())]);
        assert_eq!(told(&mut s, go(4.0, 3.0)).iter().map(|p| (p.0, p.1)).collect::<Vec<_>>(), [(MOVE_ACTOR_ABSOLUTE, plate), (MOVE_ACTOR_ABSOLUTE, own)]);
        assert_eq!(told(&mut s, change(Joined::First([3, 1, 2]), 0.0)), [(SET_ACTOR_DATA, own, String::new())]);
        assert_eq!((s.comes_near([4.0, 65.0, 4.0], 0.0), s.comes_near([4.0, 65.0, 5.0], 0.0)), (Some(false), Some(false)), "nothing to stand on any more");
        assert_eq!(gone(9, &s).iter().map(|p| said(p).1).collect::<Vec<_>>(), [plate, own]);
        assert_eq!(set_near(9, &mut s, false).iter().map(said).collect::<Vec<_>>(), [(REMOVE_ACTOR, own, String::new())]);
        // The plate gets smaller, and then another block is its first.
        assert_eq!(told(&mut s, change(Joined::First([2, 1, 2]), 0.0))[0], (SET_ACTOR_DATA, plate, String::new()));
        assert_eq!(told(&mut s, change(Joined::Under, 0.0)), [(REMOVE_ACTOR, plate, String::new())]);
        assert!(told(&mut s, go(5.0, 3.0)).is_empty() && gone(9, &s).is_empty());
        // By itself again: held, as in clients without the pack.
        let out = told(&mut s, change(Joined::Not, 0.0));
        assert_eq!((out[0].0, out[0].2.as_str(), s.form), (ADD_ACTOR, "minecraft:fox", Form::Held));
        assert_eq!(told(&mut s, change(Joined::First([1; 3]), 0.0)), [(ADD_ACTOR, plate, hull::ACTOR.into())]);
    }

    /// A barrier is there for nobody but who is near, in any client and however its structure stands, and glides then.
    #[test]
    fn what_nobody_sees_is_there_for_who_is_near() {
        for own_hull in [true, false] {
            let mut s = shown(&data(Joined::Unseen, 1.0));
            s.own_hull = own_hull;
            assert!(come_held(9, &mut s).unwrap().is_empty() && s.form == Form::Hidden && s.is_under());
            assert!(told(&mut s, go(2.6, 30.0)).is_empty() && lags(&s).is_none() && gone(9, &s).is_empty());
            assert_eq!((s.comes_near([2.6, 65.0, 5.5], 0.0), s.comes_near([2.6, 65.0, 4.5], 0.0)), (None, Some(true)));
            assert_eq!(set_near(9, &mut s, true).iter().map(said).collect::<Vec<_>>(), [(ADD_ACTOR, 9, "minecraft:fox".into())]);
            assert_eq!(s.comes_near([2.6, 65.0, 6.0], 0.0), None, "it stays a bit longer");
            assert_eq!(told(&mut s, go(2.8, 31.0)), [(MOVE_ACTOR_ABSOLUTE, 9, String::new())]);
            assert!(lags(&s).is_none(), "no steps");
            assert_eq!(s.comes_near([2.8, 65.0, 7.0], 0.0), Some(false));
            assert_eq!(set_near(9, &mut s, false).iter().map(said).collect::<Vec<_>>(), [(REMOVE_ACTOR, 9, String::new())]);
            // One that does not stop anybody is never there.
            let mut s = shown(&data(Joined::Unseen, 0.0));
            s.own_hull = own_hull;
            assert!(come_held(9, &mut s).unwrap().is_empty() && s.comes_near([0.5, 64.5, 0.5], 0.0).is_none());
        }
    }

    /// One that comes into view on a structure that stands askew is under its plate at once, and
    /// who has no such pack sees each block.
    #[test]
    fn it_comes_askew_or_as_ever() {
        let mut d = data(Joined::Under, 1.0);
        d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.6, 0.0, 0.8]);
        let mut s = shown(&d);
        assert!(come_held(9, &mut s).unwrap().is_empty() && s.form == Form::Hidden && s.replaced.is_none());
        assert_eq!(actor(9, &s), 9);
        let mut s = shown(&d);
        s.own_hull = false;
        assert_eq!(said(&come_held(9, &mut s).unwrap()[0]), (ADD_ACTOR, 9, "minecraft:fox".into()));
    }

    /// The blocks of a very large structure glide for who sees whole pieces of it, also those that are none, and go
    /// in steps for others.
    #[test]
    fn a_large_structure_glides_in_pieces() {
        for (own_hull, joined, kind) in [(true, Joined::First([3, 1, 2]), hull::ACTOR), (true, Joined::Not, "minecraft:fox"), (false, Joined::First([3, 1, 2]), "")] {
            let mut d = data(joined, 0.0);
            if let Some(Piece::Block { many, gathered, .. }) = &mut d.piece {
                (*many, *gathered) = (true, true);
            }
            let mut s = shown(&d);
            s.own_hull = own_hull;
            let out = told(&mut s, go(2.6, 30.0));
            assert_eq!(out.first().map_or("", |o| &o.2), kind);
            assert_eq!(lags(&s).is_some(), !own_hull);
            d.vals[m::DISPLAY_LEFT_ROTATION as usize] = Value::Quat([0.0, 0.6, 0.0, 0.8]);
            let mut s = shown(&d);
            s.own_hull = own_hull;
            assert_eq!(come_held(9, &mut s).is_some(), own_hull);
        }
    }
}
