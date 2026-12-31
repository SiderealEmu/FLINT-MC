//! Marks plugins put on a player's locator bar (plugin API 0.88), beside the players and mobs
//! the game shows there itself (`commands/waypoint.rs`).
//!
//! A mark is a waypoint of the client's own kind, with an id of ours. Each tick of a level its
//! players' marks are looked at: one is there while its place or entity is in the player's level,
//! and clients hear of it when it comes, goes, gets to another block or looks different. Clients
//! work out the direction themselves, however far away it is.

use super::plugins::game_dim;
use super::*;
use crate::game::command_out::{CmdEvent, WaypointBatch, WaypointIcon, WaypointKind, WaypointMsg};
use crate::plugin::{self as pl, MarkPlace, OwnMark, content};

/// How many marks of plugins a player has at most.
const MOST: usize = 64;

/// The mark's id for clients. Java gives a mark without a colour one by its id, so ids have to
/// differ all over (`SplitMix64`, which gives no two numbers the same).
fn id_of(number: u32) -> Uuid {
    let mut x = (number as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    Uuid::from_u64_pair(0xF117_3A2C_0000_4000, x ^ (x >> 31))
}

fn known(icon: &str) -> bool {
    content::get().is_some_and(|c| c.icon(icon).is_some())
}

/// Whether the player's client has the pack that marks' pictures are in. (A Bedrock client does not
/// tell whether it turned the pack down: it is sent the names of pictures, as for items and blocks.)
fn draws_icons(p: &Player) -> bool {
    p.has_pack || p.snap.edition == Edition::Bedrock
}

/// How a player sees a mark: with its picture if they have the pack it is in.
fn look(mark: &pl::Mark, has_pack: bool) -> WaypointIcon {
    let color = mark.color.map(|c| (c & 0xff_ffff) as i32);
    match &mark.icon {
        Some(icon) if has_pack && known(icon) => WaypointIcon { style: icon.clone(), color: color.or(Some(0xff_ffff)) },
        _ => WaypointIcon { style: "minecraft:default".into(), color },
    }
}

fn send(p: &Player, msgs: Vec<WaypointMsg>) {
    if !msgs.is_empty() {
        let picks = (0..msgs.len() as u32).collect();
        p.send(Event::Cmd(Arc::new(CmdEvent::Waypoints { batch: Arc::new(WaypointBatch { msgs, wire: Default::default() }), picks })));
    }
}

fn gone(m: &OwnMark) -> Option<WaypointMsg> {
    m.shown.is_some().then_some(WaypointMsg { op: 1, uuid: m.uuid, body: None })
}

impl Sim {
    pub(super) fn plug_set_mark(&mut self, plugin: &str, id: i32, name: &str, mark: &pl::Mark) -> Result<(), String> {
        let Some(p) = self.players.get(&id) else { return Err(pl::fails::NO_PLAYER.into()) };
        let packed = draws_icons(p);
        let look = Arc::new(look(mark, packed));
        let sc = &mut self.plugins.screens;
        let marks = sc.marks.entry(id).or_default();
        let before = marks.get(&(plugin.to_string(), name.to_string())).and_then(|m| m.mark.icon.as_ref());
        if let Some(icon) = mark.icon.as_ref().filter(|i| Some(*i) != before && !known(i)) {
            log::warn!("plugin {plugin}: there is no icon {icon:?} for a mark: players see the game's dot");
        }
        let full = marks.len() >= MOST;
        match marks.get_mut(&(plugin.to_string(), name.to_string())) {
            Some(m) => {
                (m.mark, m.packed) = (mark.clone(), packed);
                if *m.look != *look {
                    m.look = look;
                }
            }
            None if full => return Err(format!("a player has at most {MOST} marks")),
            None => {
                sc.next += 1;
                marks.insert((plugin.to_string(), name.to_string()), OwnMark { uuid: id_of(sc.next), mark: mark.clone(), look, packed, shown: None });
            }
        }
        Ok(())
    }

    pub(super) fn plug_remove_mark(&mut self, plugin: &str, id: i32, name: &str) {
        let Some(marks) = self.plugins.screens.marks.get_mut(&id) else { return };
        let Some(m) = marks.remove(&(plugin.to_string(), name.to_string())) else { return };
        if marks.is_empty() {
            self.plugins.screens.marks.remove(&id);
        }
        if let Some(p) = self.players.get(&id) {
            send(p, gone(&m).into_iter().collect());
        }
    }

    /// Take all of them off the bars (the plugins stop).
    pub(super) fn plugin_marks_gone(&self, marks: &pl::Marks) {
        for (id, marks) in marks {
            if let Some(p) = self.players.get(id) {
                send(p, marks.values().filter_map(gone).collect());
            }
        }
    }

    /// Every tick of a level: tell its players what is new about their marks. (Of all its areas: `in_all_areas`.)
    pub(super) fn tick_plugin_marks(&mut self) {
        if self.plugins.screens.marks.is_empty() {
            return;
        }
        let here = self.dim();
        let mut all = std::mem::take(&mut self.plugins.screens.marks);
        for (id, marks) in all.iter_mut() {
            let Some(p) = self.players.get(id).filter(|p| p.snap.dim == here) else { continue };
            let mut msgs = Vec::new();
            for m in marks.values_mut() {
                if m.packed != draws_icons(p) {
                    m.packed = !m.packed;
                    m.look = Arc::new(look(&m.mark, m.packed));
                }
                let at = match m.mark.at {
                    MarkPlace::Block(b) => (game_dim(b.dimension) == here).then_some([b.x, b.y, b.z]),
                    // (A player is found wherever they are, all else only in this level.)
                    MarkPlace::Entity(e) if self.players.get(&e).is_some_and(|p| p.snap.dim != here) => None,
                    MarkPlace::Entity(e) => self.pos_in_level(e).map(|p| p.map(|v| v.floor() as i32)),
                };
                let now = at.map(|at| (here, at, m.look.clone()));
                if now == m.shown {
                    continue;
                }
                match (&m.shown, &now) {
                    (_, None) => msgs.extend(gone(m)),
                    (Some((d, _, look)), Some((_, at, _))) if *d == here && Arc::ptr_eq(look, &m.look) => {
                        msgs.push(WaypointMsg { op: 2, uuid: m.uuid, body: Some((m.look.clone(), WaypointKind::Block(*at))) });
                    }
                    (_, Some((_, at, _))) => {
                        msgs.extend(gone(m));
                        msgs.push(WaypointMsg { op: 0, uuid: m.uuid, body: Some((m.look.clone(), WaypointKind::Block(*at))) });
                    }
                }
                m.shown = now;
            }
            send(p, msgs);
        }
        self.plugins.screens.marks = all;
    }

    /// Where an entity of the active level is, in whichever area.
    fn pos_in_level(&self, id: i32) -> Option<[f64; 3]> {
        self.ent_pos(id).or_else(|| {
            let of = |(mobs, light): (&moblist::MobList, &moblist::LightList)| light.get(&id).map(|e| e.pos).or_else(|| mobs.get(&id).filter(|m| !m.removed).map(|m| m.pos));
            self.lists_of(self.dim()).into_iter().find_map(of)
        })
    }
}
