//! Who a warden is angry at, and how much (vanilla `AngerManagement` and `AngerLevel`).
//!
//! Suspects are kept by entity id while they are in the level, and by UUID while they are
//! not (saved wardens, players who left): those are looked for every other second or so.

use super::{Cx, Mob, scene::Ent};
use crate::nbt::{Compound, Tag};
use uuid::Uuid;

/// `MAX_ANGER`.
const MAX: i32 = 150;

/// `AngerLevel`: calm below 40, angry from 80.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Calm,
    Agitated,
    Angry,
}

impl Level {
    /// `getMinimumAnger` of the last level.
    pub const ANGRY: i32 = 80;

    pub fn of(anger: i32) -> Level {
        match anger {
            Self::ANGRY.. => Level::Angry,
            40.. => Level::Agitated,
            _ => Level::Calm,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Suspect {
    id: i32,
    uuid: Uuid,
    player: bool,
    anger: i32,
}

#[derive(Debug, Default)]
pub struct Suspects {
    /// The most suspicious first: those it is angry at, then players, then by anger.
    here: Vec<Suspect>,
    /// The ones not in the level, in the order they were added.
    away: Vec<(Uuid, i32)>,
    highest: i32,
    /// `conversionDelay`: ticks (of this, one a second) until it looks for the ones away.
    look: i32,
}

crate::clone_fields!(Suspects {
    here, away, highest, look,
});

impl Suspects {
    fn sort(&mut self) {
        self.highest = self.here.iter().map(|s| s.anger).max().unwrap_or(0);
        self.here.sort_by_key(|s| (Level::of(s.anger) < Level::Angry, !s.player, -s.anger));
    }

    /// Once a second: everyone's anger wears off by one, and it forgets whom it can't get at.
    pub fn tick(&mut self, m: &Mob, cx: &Cx, valid: impl Fn(&Mob, &Cx, &Ent) -> bool) {
        self.look -= 1;
        if self.look <= 0 {
            self.look = 2;
            let here = &mut self.here;
            self.away.retain(|&(uuid, anger)| match cx.scene.by_uuid(uuid) {
                Some(e) => {
                    here.push(Suspect { id: e.id, uuid, player: e.player, anger });
                    false
                }
                None => true,
            });
        }
        self.away.retain_mut(|a| {
            a.1 -= 1;
            a.1 > 0
        });
        let away = &mut self.away;
        self.here.retain_mut(|s| {
            s.anger -= 1;
            match cx.scene.get(s.id) {
                Some(e) => s.anger > 0 && valid(m, cx, e),
                // It left the level (one that died was dropped while it fell over).
                None => {
                    if s.anger > 0 {
                        away.push((s.uuid, s.anger));
                    }
                    false
                }
            }
        });
        self.sort();
    }

    /// `increaseAnger`: the entity's anger now.
    pub fn increase(&mut self, e: &Ent, by: i32) -> i32 {
        let now = match self.here.iter_mut().find(|s| s.id == e.id) {
            Some(s) => {
                s.anger = (s.anger + by).min(MAX);
                s.anger
            }
            None => {
                let before = self.away.iter().position(|a| a.0 == e.uuid).map_or(0, |i| self.away.remove(i).1);
                let anger = by.min(MAX) + before;
                self.here.push(Suspect { id: e.id, uuid: e.uuid, player: e.player, anger });
                anger
            }
        };
        self.sort();
        now
    }

    pub fn clear(&mut self, id: i32) {
        self.here.retain(|s| s.id != id);
        self.sort();
    }

    /// `getActiveAnger`: at whom it is after, or else the most it has for anybody.
    pub fn anger(&self, target: Option<i32>) -> i32 {
        match target {
            None => self.highest,
            Some(id) => self.here.iter().find(|s| s.id == id).map_or(0, |s| s.anger),
        }
    }

    /// `getActiveEntity`: the first suspect it can get at.
    pub fn top(&self, m: &Mob, cx: &Cx, valid: impl Fn(&Mob, &Cx, &Ent) -> bool) -> Option<i32> {
        self.here.iter().map(|s| s.id).find(|&id| cx.scene.get(id).is_some_and(|e| valid(m, cx, e)))
    }

    pub fn save(&self) -> Compound {
        let all = self.here.iter().map(|s| (s.uuid, s.anger)).chain(self.away.iter().copied());
        let list: Vec<Tag> = all
            .map(|(uuid, anger)| {
                let mut c = Compound::new();
                c.insert("uuid", super::save::uuid_tag(uuid));
                c.insert("anger", Tag::Int(anger));
                Tag::Compound(c)
            })
            .collect();
        let mut c = Compound::new();
        if !list.is_empty() {
            c.insert("suspects", Tag::List(10, list));
        }
        c
    }

    /// (One suspect that cannot be read, and there are none.)
    pub fn load(c: Option<&Compound>) -> Suspects {
        use crate::game::{codec::{self, C, F}, component_format::UUID};
        const LIST: C = C::List(&C::Rec(&[F::Must("uuid", UUID), F::Must("anger", C::NotNegative)]));
        let mut s = Suspects::default();
        let list = c.and_then(|c| c.get("suspects")).and_then(|t| codec::read(&LIST, t).result().ok());
        for t in list.iter().flat_map(|l| l.as_list().unwrap_or_default()) {
            if let Some((uuid, anger)) = t.as_compound().and_then(|t| Some((t.get("uuid").and_then(super::save::uuid_of)?, t.int("anger")? as i32))) {
                s.away.retain(|a| a.0 != uuid);
                s.away.push((uuid, anger));
            }
        }
        s
    }
}
