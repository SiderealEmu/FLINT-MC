//! The locator bar for Bedrock players.
//!
//! The game says who is on a player's bar and where (`CmdEvent::Waypoints`, vanilla Java's
//! rules: an exact block while near, a chunk further off, only a direction past 332 blocks).
//! A Java client picks the dot for the distance itself; on Bedrock the server names the dot's
//! texture and size. What Mojang's Bedrock server 1.26.71 sends was recorded with
//! tools/bedrock_diff (the `locator` script): LocatorBar entries under a handle of the
//! server's, with the fields that changed, and a PlayerLocation next to each new position.
//! Its dots change at the same distances as on Java, and closer than about 50 blocks the
//! client moves the dot along with the player it sees: it is told no more positions then.
//! Who sneaks or is invisible keeps a hidden entry; who leaves loses it.

use super::*;
use crate::game::command_out::{WaypointBatch, WaypointKind, WaypointMsg};
use crate::plugin::{content, marks};
use std::collections::BTreeMap;

/// Textures and sizes of the four dots, nearest first.
const DOTS: [(&str, f32); 4] = [
    ("textures/ui/locator_bar_dot_0", 1.0),
    ("textures/ui/locator_bar_dot_1", 1.0),
    ("textures/ui/locator_bar_dot_2", 0.6),
    ("textures/ui/locator_bar_dot_3", 0.2),
];
/// `WaypointStyle.DEFAULT_NEAR_DISTANCE` and `DEFAULT_FAR_DISTANCE`.
const NEAR: f64 = 128.0;
const FAR: f64 = 332.0;
/// Up to here the client moves the dot itself.
const SEEN: f64 = 48.0;

/// UpdateFlag: which fields an entry carries.
const POSITION: u32 = 1;
const VISIBLE: u32 = 2;
const TEXTURE: u32 = 4;
const SIZE: u32 = 8;
const COLOUR: u32 = 16;
const CLIENT_MOVES: u32 = 32;

const ADD: u8 = 1;
const REMOVE: u8 = 2;
const UPDATE: u8 = 3;

/// Someone on this client's locator bar.
pub(super) struct Dot {
    at: [f32; 3],
    /// The place the client was told last.
    told: [f32; 3],
    dot: u8,
    /// A picture of a plugin's own in place of the dot, as large at every distance.
    picture: Option<Arc<str>>,
    client_moves: bool,
    colour: i32,
    visible: bool,
    /// A PlayerLocation told where the player is, and none took it back since.
    located: bool,
}

#[derive(Default)]
pub(super) struct Locator {
    pub dots: BTreeMap<Uuid, Dot>,
    /// Inputs since the distances were last looked at.
    beat: u8,
}

impl Dot {
    /// The texture it is drawn with, and its size.
    fn look(&self) -> (&str, f32) {
        self.picture.as_deref().map_or(DOTS[self.dot as usize], |p| (p, 1.0))
    }
}

/// `WaypointStyle.sprite`: which of the four dots a distance gets.
fn dot_at(d: f64) -> u8 {
    if d < NEAR {
        0
    } else if d >= FAR {
        3
    } else {
        1 + ((d - NEAR) / (FAR - NEAR) * 2.0) as u8
    }
}

/// The colour of someone without one of their own, as Java clients work it out
/// (`LocatorBarRenderer`: the uuid's hash at 90% brightness).
fn colour_of(u: &Uuid) -> i32 {
    let (hi, lo) = u.as_u64_pair();
    let x = hi ^ lo;
    let c = (x >> 32) as u32 ^ x as u32;
    let rgb = [16, 8, 0].map(|s| (c >> s & 255) as f32);
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    let out = rgb.map(|v| if max == 0.0 { 230 } else { (v * 0.9 * 255.0 / max).round() as i32 });
    (255 << 24) | out[0] << 16 | out[1] << 8 | out[2]
}

fn dist(a: [f32; 3], p: Pos) -> f64 {
    ((a[0] as f64 - p.x).powi(2) + (a[1] as f64 - p.y).powi(2) + (a[2] as f64 - p.z).powi(2)).sqrt()
}

/// One entry of a LocatorBar packet, with the fields `flags` names.
fn put_entry(b: &mut Vec<u8>, id: &Uuid, action: u8, flags: u32, dim: i32, d: &Dot, actor: Option<i64>) {
    b.b_uuid(id);
    b.u32_le(flags);
    b.bool(flags & VISIBLE != 0);
    if flags & VISIBLE != 0 {
        b.bool(d.visible);
    }
    b.bool(flags & POSITION != 0);
    if flags & POSITION != 0 {
        b.vec3(d.at[0], d.at[1], d.at[2]);
        b.zz32(dim);
    }
    let (texture, size) = d.look();
    b.bool(flags & TEXTURE != 0);
    if flags & TEXTURE != 0 {
        b.str(texture);
    }
    b.bool(flags & SIZE != 0);
    if flags & SIZE != 0 {
        b.f32_le(size);
        b.f32_le(size);
    }
    b.bool(flags & COLOUR != 0);
    if flags & COLOUR != 0 {
        b.i32_le(d.colour);
    }
    b.bool(flags & CLIENT_MOVES != 0);
    if flags & CLIENT_MOVES != 0 {
        b.bool(d.client_moves);
    }
    b.bool(actor.is_some());
    if let Some(a) = actor {
        b.zz64(a);
    }
    b.u8(action);
}

impl Conn {
    pub(super) fn waypoints(&mut self, batch: &WaypointBatch, picks: &[u32]) {
        for m in picks.iter().filter_map(|&i| batch.msgs.get(i as usize)) {
            self.waypoint(m);
        }
    }

    fn waypoint(&mut self, m: &WaypointMsg) {
        let Some((icon, kind)) = m.body.as_ref().filter(|_| m.op != 1) else {
            let Some(mut d) = self.locator.dots.remove(&m.uuid) else { return };
            if self.actor_of(&m.uuid).is_none() {
                self.forget_waypoint(&m.uuid);
            } else if std::mem::take(&mut d.visible) {
                self.send_waypoint(&m.uuid, UPDATE, VISIBLE, &d, None);
                if std::mem::take(&mut d.located) {
                    self.hide_location(&m.uuid);
                }
                self.locator.dots.insert(m.uuid, d);
            } else {
                self.locator.dots.insert(m.uuid, d);
            }
            return;
        };
        let at = match *kind {
            WaypointKind::Block([x, y, z]) => [x as f32 + 0.5, y as f32 + EYE as f32, z as f32 + 0.5],
            WaypointKind::Chunk(x, z) => [(x * 16 + 8) as f32, self.pos.y as f32, (z * 16 + 8) as f32],
            // Only the direction is known: far enough that way (`TrackedWaypoint.AzimuthWaypoint`).
            WaypointKind::Azimuth(a) => [(self.pos.x - a.sin() as f64 * 1000.0) as f32, self.pos.y as f32, (self.pos.z + a.cos() as f64 * 1000.0) as f32],
        };
        let colour = icon.color.map_or_else(|| colour_of(&m.uuid), |c| c | 255 << 24);
        // (`/waypoint` may name a style that only Java players have.)
        let own = icon.style != "minecraft:default" && content::get().is_some_and(|c| c.icon(&icon.style).is_some());
        let picture = own.then(|| marks::bedrock_texture(&icon.style).into());
        let old = self.locator.dots.remove(&m.uuid);
        let actor = self.actor_of(&m.uuid);
        let mut new = Dot { at, told: at, dot: dot_at(dist(at, self.pos)), picture, client_moves: actor.is_some() && dist(at, self.pos) < SEEN, colour, visible: true, located: old.as_ref().is_some_and(|o| o.located) };
        let mut flags = 0;
        match &old {
            None => flags = POSITION | VISIBLE | TEXTURE | SIZE | COLOUR | CLIENT_MOVES,
            Some(o) => {
                if o.client_moves && new.client_moves {
                    new.told = o.told;
                } else if o.told != at {
                    flags |= POSITION;
                }
                flags |= if o.visible { 0 } else { VISIBLE };
                flags |= if o.colour != new.colour { COLOUR } else { 0 };
                flags |= distance_flags(o, &new);
            }
        }
        if flags != 0 {
            self.send_waypoint(&m.uuid, if old.is_none() { ADD } else { UPDATE }, flags, &new, actor.filter(|_| old.is_none()));
        }
        if flags & POSITION != 0
            && let Some(a) = actor
        {
            new.located = true;
            self.send(PLAYER_LOCATION, |b| {
                b.zz64(a);
                b.uvar(0); // coordinates
                b.zz32(0);
                b.vec3(at[0], at[1], at[2]);
            });
        }
        self.locator.dots.insert(m.uuid, new);
    }

    /// The actor of someone this client is shown.
    fn actor_of(&self, uuid: &Uuid) -> Option<i64> {
        self.others.values().find(|o| o.uuid == *uuid).map(|o| o.id as i64)
    }

    fn send_waypoint(&mut self, id: &Uuid, action: u8, flags: u32, d: &Dot, actor: Option<i64>) {
        let dim = self.dim.bedrock_id();
        self.send(LOCATOR_BAR, |b| {
            b.uvar(1);
            put_entry(b, id, action, flags, dim, d, actor);
        });
    }

    fn hide_location(&mut self, uuid: &Uuid) {
        if let Some(a) = self.actor_of(uuid) {
            self.send(PLAYER_LOCATION, |b| {
                b.zz64(a);
                b.uvar(1); // hide
                b.zz32(1);
            });
        }
    }

    /// Someone left the game.
    pub(super) fn waypoint_left(&mut self, uuid: &Uuid) {
        if self.locator.dots.remove(uuid).is_some() {
            self.forget_waypoint(uuid);
        }
    }

    /// Someone goes off the bar.
    pub(super) fn forget_waypoint(&mut self, uuid: &Uuid) {
        let none = Dot { at: [0.0; 3], told: [0.0; 3], dot: 0, picture: None, client_moves: false, colour: 0, visible: false, located: false };
        self.send_waypoint(uuid, REMOVE, 0, &none, None);
        self.hide_location(uuid);
    }

    /// The player moves too: twice a second the dots are looked at again.
    pub(super) fn refresh_locator(&mut self) {
        if self.locator.dots.is_empty() {
            return;
        }
        self.locator.beat += 1;
        if self.locator.beat < 10 {
            return;
        }
        self.locator.beat = 0;
        let mut dots = std::mem::take(&mut self.locator.dots);
        for (id, d) in dots.iter_mut().filter(|(_, d)| d.visible) {
            let far = dist(d.at, self.pos);
            let mut new = Dot { at: d.at, told: d.told, dot: dot_at(far), picture: d.picture.clone(), client_moves: far < SEEN && self.actor_of(id).is_some(), colour: d.colour, visible: true, located: d.located };
            let mut flags = distance_flags(d, &new);
            if !new.client_moves && new.told != new.at {
                flags |= POSITION;
                new.told = new.at;
            }
            if flags != 0 {
                self.send_waypoint(id, UPDATE, flags, &new, None);
                *d = new;
            }
        }
        self.locator.dots = dots;
    }
}

/// What a change of distance (or of its picture) changes about a dot.
fn distance_flags(old: &Dot, new: &Dot) -> u32 {
    let mut f = 0;
    let ((old_texture, old_size), (texture, size)) = (old.look(), new.look());
    if old_texture != texture {
        f |= TEXTURE;
        if old_size != size {
            f |= SIZE;
        }
    }
    if old.client_moves != new.client_moves {
        f |= CLIENT_MOVES;
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_change_where_mojangs_do() {
        // BDS 1.26.71, by distance.
        for (d, dot) in [(4.0, 0), (112.0, 0), (131.0, 1), (205.0, 1), (233.0, 2), (331.0, 2), (337.0, 3), (3000.0, 3)] {
            assert_eq!(dot_at(d), dot, "{d}");
        }
    }

    /// The 91 bytes BDS sent for a player far above (the packet id left out).
    #[test]
    fn a_new_entry_has_every_field() {
        let id = Uuid::parse_str("2acb47ec-3c04-4a77-90b4-d2ae22cf94bd").unwrap();
        let at = [0.5, -58.38, 0.5];
        let d = Dot { at, told: at, dot: 3, picture: None, client_moves: false, colour: -1184275, visible: true, located: true };
        let mut b = Vec::new();
        b.uvar(1);
        put_entry(&mut b, &id, ADD, 63, 0, &d, Some(-4294967295));
        assert_eq!(b.len(), 91);
        assert_eq!(b[17..21], 63u32.to_le_bytes());
        assert_eq!(*b.last().unwrap(), ADD);
    }
}
