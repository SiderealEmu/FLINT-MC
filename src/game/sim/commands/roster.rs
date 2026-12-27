//! Whom a selector means, kept between the times it is asked.
//!
//! Data packs ask the same for everybody in turn: `execute as @a at @s if entity @a[distance=..5]`
//! looks at all players once for each of them, and functions that run for every player begin with
//! `@e[tag=..]`. Who has the tag, the type, the name is the same whoever asks from wherever. Asked
//! for the third time, those are written down with where they stand; from then on only how far off
//! they are, and what else depends on who asks, has to be looked at.
//!
//! Nobody has to say that something changed: the lists of entities log whom they lend out to be
//! changed (`moblist::Touched`), by whatever command, and only those are looked at anew.
//!
//! Scores, teams, saved data, predicates, advancements and whether the land is loaded are no
//! matter of the entity alone. They are asked each time, of those who are left by then.

use super::select::{Hit, Kinds, Look, Seen, dist_sqr};
use super::*;
use crate::command::selector::{Filter, Order, Target};
use crate::game::sim::moblist::Mark;
use rustc_hash::FxHashMap;
use smallvec::SmallVec;

/// Before a selector is asked this often nothing is written down.
const OFTEN: u8 = 3;

/// A search in a box looks only at those near it, so more than these are not worth a list.
const MOST_IN_BOX: usize = 128;

/// Those kept for all selectors together.
const MOST: usize = 50_000;

#[derive(Default)]
pub(in crate::game::sim) struct Rosters {
    /// By what is asked of an entity (`Selector::whom`) and the level.
    kept: FxHashMap<(u64, Dim), Roster>,
    /// Of which tick, and of which tags (`/reload`), they are.
    of: (u64, u64),
    /// How many are written down in all of them.
    many: usize,
}

#[derive(Default)]
struct Roster {
    /// Where the logs of mobs, players and other entities stood when it was last right.
    marks: Option<[Mark; 3]>,
    asked: u8,
    /// Too many for one who asks for those in a box.
    wide: bool,
    /// In the order they joined.
    them: Vec<Member>,
    /// There may be players among them.
    players: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct Member {
    place: (i32, u32),
    id: i32,
    player: bool,
    pos: [f64; 3],
    bb: Aabb,
}

impl Rosters {
    fn forget(&mut self) {
        self.kept.clear();
        self.many = 0;
    }
}

impl Sim {
    /// `find_here` from what is kept of the selector. False: it has to be looked for.
    pub(super) fn find_kept(&mut self, look: &Look, every_dim: bool, found: &mut Vec<Hit>) -> bool {
        let sel = look.sel;
        if sel.whom == 0 || sel.current || !matches!(sel.target, Target::Selector(_)) || self.knows().is_some() {
            return false;
        }
        // (If only players can have the scores that are asked for, a search is as quick.)
        if !self.may_score(sel).1 && sel.filters.iter().any(|f| matches!(f, Filter::Scores(_))) {
            return false;
        }
        let (of, key) = ((self.tick, crate::data::items::overlay_load()), (sel.whom ^ every_dim as u64, self.dim()));
        let all = &mut self.cmd.rosters;
        if all.of != of {
            all.forget();
            all.of = of;
        }
        let mut r = std::mem::take(all.kept.entry(key).or_default());
        self.cmd.rosters.many -= r.them.len();
        let ready = self.bring_up(look, every_dim, &mut r);
        if ready {
            #[cfg(test)]
            assert_eq!(r.them, self.members(look, every_dim), "what is kept of {sel:?} is old");
            self.pick_kept(look, &r.them, found);
        }
        let all = &mut self.cmd.rosters;
        all.many += r.them.len();
        all.kept.insert(key, r);
        ready
    }

    /// Whether what is kept can be used now: what was touched since is looked at anew.
    fn bring_up(&mut self, look: &Look, every_dim: bool, r: &mut Roster) -> bool {
        if look.area.is_some() && (r.wide || r.them.len() > MOST_IN_BOX) {
            return false;
        }
        let now = [self.mobs.list.touched.mark(), self.players.touched.mark(), self.entities.touched.mark()];
        let Some(was) = r.marks.replace(now) else {
            r.asked = 1;
            return false;
        };
        let lists = [&self.mobs.list.touched, &self.players.touched, &self.entities.touched];
        let mut touched: SmallVec<[&[i32]; 3]> = SmallVec::new();
        for (list, was) in lists.iter().zip(was) {
            match list.since(was) {
                // (Players only, and the others do not matter.)
                _ if !look.sel.include_entities && !std::ptr::eq(*list, lists[1]) => {}
                Some(ids) => touched.push(ids),
                None => return r.start_again(),
            }
        }
        let many: usize = touched.iter().map(|l| l.len()).sum();
        if r.asked < OFTEN {
            // (Where everybody changes in between, nothing is worth keeping.)
            if many > 64 {
                return r.start_again();
            }
            r.asked += 1;
            if r.asked < OFTEN {
                return false;
            }
            if look.area.is_some() && self.may_be(look) > MOST_IN_BOX {
                r.wide = true;
                return r.start_again();
            }
            (r.them, r.players) = (self.members(look, every_dim), look.players);
            if self.cmd.rosters.many + r.them.len() > MOST {
                return r.start_again();
            }
            return true;
        }
        if many > 16 + r.them.len() / 2 {
            return r.start_again();
        }
        let mut last = 0;
        for &id in touched.into_iter().flatten() {
            if std::mem::replace(&mut last, id) == id {
                continue;
            }
            let is = self.member(look, id, every_dim);
            // (Everybody but players has the id for a place.)
            let at = match r.them.binary_search_by_key(&(id, 0), |m| m.place) {
                Ok(i) if r.them[i].id == id => Some(i),
                _ if !r.players => None,
                _ => r.them.iter().position(|m| m.id == id),
            };
            match (at, is) {
                (Some(i), Some(m)) if r.them[i].place == m.place => r.them[i] = m,
                (at, is) => {
                    if let Some(i) = at {
                        r.them.remove(i);
                    }
                    if let Some(m) = is {
                        let i = r.them.partition_point(|o| o.place < m.place);
                        r.them.insert(i, m);
                    }
                }
            }
        }
        true
    }

    /// How many a search would look at.
    fn may_be(&self, look: &Look) -> usize {
        let few = look.asked_of_all().map(|t| self.mobs.list.tag_count(t) + self.entities.tag_count(t)).min();
        let players = if look.players { self.players.len() } else { 0 };
        let lights = if look.lights { self.entities.len() } else { 0 };
        few.unwrap_or(usize::MAX).min(self.of_kinds(look) + lights) + players
    }

    /// Everybody a selector can mean, whoever asks from wherever.
    fn members(&self, look: &Look, every_dim: bool) -> Vec<Member> {
        let mut them: Vec<Member> = Vec::new();
        let mut take = |e: Seen| {
            if self.belongs(look, e) {
                them.push(Member::of(e, every_dim));
            }
        };
        if look.players {
            match every_dim {
                true => self.players.all().for_each(|p| take(Seen::Player(p))),
                false => self.players.values().filter(|p| !p.body_gone()).for_each(|p| take(Seen::Player(p))),
            }
        }
        // (Every tag it asks for is asked again: the rarest leaves the fewest.)
        let tag = look.asked_of_all().min_by_key(|t| self.mobs.list.tag_count(t) + self.entities.tag_count(t));
        if look.lights {
            match tag {
                Some(t) => self.entities.with_tag(t).into_iter().for_each(|e| take(Seen::Light(e))),
                None => self.entities.values().for_each(|e| take(Seen::Light(e))),
            }
        }
        self.all_mobs(look, tag.filter(|t| self.mobs.list.tag_count(t) < self.of_kinds(look)), |m| {
            take(Seen::Mob(m));
            true
        });
        them.sort_unstable_by_key(|m| m.place);
        them
    }

    fn member(&self, look: &Look, id: i32, every_dim: bool) -> Option<Member> {
        let player = if every_dim { self.players.get(&id) } else { self.players.get_here(&id).filter(|p| !p.body_gone()) };
        let e = match player {
            Some(p) => Seen::Player(p),
            None if !look.sel.include_entities => return None,
            None => match self.mobs.list.get(&id) {
                Some(m) if m.removed => return None,
                Some(m) => Seen::Mob(m),
                None => Seen::Light(self.entities.get(&id)?),
            },
        };
        self.belongs(look, e).then(|| Member::of(e, every_dim))
    }

    /// Add those a selector means from where it is asked now, in vanilla's order.
    fn pick_kept(&self, look: &Look, them: &[Member], found: &mut Vec<Hit>) {
        let sel = look.sel;
        // Of many only those who have a score that is asked for.
        let few: Vec<Member>;
        let them = match if them.len() > 4 { self.few_scored(sel, them.len()) } else { None } {
            Some(scored) => {
                let mut ids: Vec<i32> = scored.iter().filter_map(|&u| self.mobs.list.by_uuid(u).or_else(|| self.entities.by_uuid(u))).collect();
                ids.sort_unstable();
                few = them.iter().filter(|m| m.player || ids.binary_search(&m.id).is_ok()).cloned().collect();
                &few[..]
            }
            None => them,
        };
        let near = |m: &Member| look.area.as_ref().is_none_or(|a| m.bb.intersects(a)) && sel.reaches(m.pos, look.pos);
        let hit = |m: &Member| Hit { id: m.id, dist: dist_sqr(m.pos, look.pos) };
        let more = look.tag.is_some() || sel.filters.iter().any(|f| !of_itself(f));
        let is = |m: &Member| {
            if !look.hidden.is_empty() && look.hidden.contains(&m.id) {
                return false;
            }
            if !m.player && !self.land_shown(look, m.pos) {
                return false;
            }
            if !more {
                return true;
            }
            let Some(e) = self.seen(m.id) else { return false };
            look.tag.is_none_or(|t| e.has_tag(t)) && sel.filters.iter().all(|f| of_itself(f) || self.asks(look, e, f))
        };
        if look.any {
            found.extend(them.iter().find(|m| near(m) && is(m)).map(hit));
            return;
        }
        // The nearest of all: nobody else has to be asked. (Of two as near the first in order
        // counts, and predicates are asked of everybody, as they may throw dice.)
        if sel.max == 1 && matches!(sel.order, Order::Nearest | Order::Furthest) && look.predicates.is_empty() {
            let mut not: SmallVec<[i32; 4]> = SmallVec::new();
            while not.len() < 4 {
                let (mut best, mut tie): (Option<Hit>, bool) = (None, false);
                for m in them.iter().filter(|m| !not.contains(&m.id) && near(m)) {
                    let h = hit(m);
                    let closer = best.is_none_or(|b| if sel.order == Order::Nearest { h.dist < b.dist } else { h.dist > b.dist });
                    if closer {
                        (best, tie) = (Some(h), false);
                    } else {
                        tie |= best.is_some_and(|b| b.dist == h.dist);
                    }
                }
                let Some(h) = best else { return };
                if tie || h.dist.is_nan() {
                    break;
                }
                if them.iter().find(|m| m.id == h.id).is_some_and(is) {
                    found.push(h);
                    return;
                }
                not.push(h.id);
            }
        }
        let room = look.limit - found.len();
        if look.area.is_none() {
            return found.extend(them.iter().filter(|m| near(m) && is(m)).take(room).map(hit));
        }
        let mut here: Vec<&Member> = them.iter().filter(|m| near(m)).collect();
        // (Players alone stay in the order they joined.)
        if here.len() > 1 && (look.lights || !matches!(look.mobs, Kinds::None)) {
            here.sort_by_cached_key(|m| self.seen(m.id).map(|e| e.turn()));
        }
        found.extend(here.into_iter().filter(|m| is(m)).take(room).map(hit));
    }
}

impl Roster {
    fn start_again(&mut self) -> bool {
        self.asked = 1;
        self.them = Vec::new();
        false
    }
}

impl Member {
    fn of(e: Seen, every_dim: bool) -> Member {
        let place = if let Seen::Player(p) = e && every_dim { p.online_place() } else { e.place() };
        Member { place, id: e.id(), player: matches!(e, Seen::Player(_)), pos: e.pos(), bb: e.bb() }
    }
}

/// Whether an option asks for something that is the entity's own.
pub(super) fn of_itself(f: &Filter) -> bool {
    matches!(f, Filter::Name(..) | Filter::Gamemode(..) | Filter::Type(..) | Filter::TypeTag(..) | Filter::Tag(..))
}

#[cfg(test)]
mod tests {
    use crate::game::sim::environment_tests::join;
    use crate::game::sim::redstone_tests::sim;

    /// `find` and `find_kept` hold every answer against a search of everybody: this asks from
    /// many places while everything changes that a selector can ask for.
    #[test]
    fn what_is_kept_is_what_a_search_finds() {
        let mut t = sim("rosters");
        let mut dice = fastrand::Rng::with_seed(7);
        let ids: Vec<i32> = (0..4).map(|i| join(&mut t, [i as f64 * 2.0 + 0.5, -60.0, 0.5]).0).collect();
        t.console_command("scoreboard objectives add n dummy", false);
        t.console_command("scoreboard objectives add m dummy", false);
        t.console_command("team add red", false);
        for kind in ["cow", "marker", "item", "armor_stand"] {
            for i in 0..6 {
                t.console_command(&format!("summon {kind} {} -60 {} {{Tags:[\"t{}\"],Item:{{id:stone}},NoAI:1b}}", i * 3 - 8, i * 2 - 5, i % 3), false);
            }
        }
        let asked = [
            "@a", "@p", "@a[distance=..5]", "@a[distance=0.01..]", "@a[limit=2]", "@a[sort=furthest,limit=1]", "@a[gamemode=creative]", "@a[tag=t1]", "@a[tag=!t1,distance=..6]",
            "@a[scores={n=1..}]", "@a[team=red]", "@a[x_rotation=..0]", "@a[name=p1001]", "@e", "@n", "@n[tag=t1]", "@e[tag=t0,distance=..9]", "@e[type=cow]", "@e[type=cow,limit=1]",
            "@e[type=!cow,distance=..7]", "@e[type=item,sort=nearest]", "@n[type=marker,tag=t2]", "@e[type=player,distance=..4]", "@e[dx=6,dy=3,dz=6]", "@e[tag=t1,scores={n=2}]", "@e[tag=]",
            "@e[nbt={OnGround:1b}]", "@n[distance=1..]", "@e[x=0,y=-60,z=0,distance=..3,limit=2]", "@e[type=#skeletons]", "@e[tag=t0,tag=t1]", "@e[sort=random,type=cow]", "@e[team=!red,tag=t2]",
            "@e[scores={n=2..}]", "@e[scores={n=..0},type=cow]", "@e[scores={n=1..,m=..3},distance=..8]", "@n[scores={m=4..}]", "@e[type=!cow,scores={m=0..9},limit=2]", "@a[scores={m=5..}]",
            "@e[tag=t9]", "@a[tag=t9,distance=..9]", "@e[scores={gone=1}]", "@e[scores={m=1..},tag=!t0,sort=furthest]", "@e[predicate=nobody:knows,scores={n=1..}]",
        ];
        let mut kept = 0;
        for _ in 0..400 {
            let who = asked[dice.usize(..asked.len())];
            let other = asked[dice.usize(..asked.len())];
            let (x, z, n) = (dice.i32(-9..9), dice.i32(-9..9), dice.i32(0..3));
            let change = match dice.u8(..21) {
                0 => format!("tag @e[sort=random,limit=2] add t{n}"),
                1 => format!("tag @e[sort=random,limit=2] remove t{n}"),
                2 => format!("tp @e[sort=random,limit=1] {x} -60 {z}"),
                3 => format!("kill @e[type=!player,sort=random,limit=1,tag=!t{n}]"),
                4 => format!("summon cow {x} -60 {z} {{Tags:[\"t{n}\"],NoAI:1b}}"),
                5 => format!("scoreboard players set @e[sort=random,limit=3] n {n}"),
                6 => format!("gamemode {} @r", ["creative", "survival"][dice.usize(..2)]),
                7 => format!("team {} @r", ["join red", "leave"][dice.usize(..2)]),
                8 => format!("rotate @r {} {}", x * 20, z * 9),
                9 => format!("execute in the_nether run tp @r {x} 70 {z}"),
                10 => format!("execute in overworld run tp @r {x} -60 {z}"),
                11 => format!("data merge entity @e[type=!player,sort=random,limit=1] {{Tags:[\"t{n}\"]}}"),
                12 => format!("summon item {x} -60 {z} {{Item:{{id:dirt}},Tags:[\"t{n}\"]}}"),
                13 => format!("scoreboard players add @e[sort=random,limit=9] m {n}"),
                14 => format!("scoreboard players reset @e[sort=random,limit=5] {}", ["n", "m", ""][dice.usize(..3)]),
                15 => format!("scoreboard players operation @e[sort=random,limit=4] m -= @r n"),
                16 => format!("tag @e[sort=random,limit=1] {} t9", ["add", "remove"][dice.usize(..2)]),
                17 => format!("scoreboard players set #sign m {}", x * 9),
                _ => "say nothing".to_string(),
            };
            let lines = [
                format!("execute as @a at @s if entity {who} run scoreboard players add @s n 1"),
                change,
                format!("execute as @a at @s positioned ~{x} ~ ~{z} unless entity {other} run scoreboard players remove @s n 1"),
                format!("execute at @e[type=cow] run tag {who} add t{n}"),
                format!("execute at {other} run tag {who} remove t{n}"),
            ];
            for l in lines {
                t.console_command(&l, false);
            }
            kept += t.cmd.rosters.kept.values().filter(|r| r.asked >= super::OFTEN).count();
            if dice.u8(..8) == 0 {
                t.run_tick();
            }
        }
        assert!(kept > 1000, "hardly anything was kept ({kept})");
        assert_eq!(ids.len(), 4);
        let many: usize = t.cmd.rosters.kept.values().map(|r| r.them.len()).sum();
        assert_eq!(many, t.cmd.rosters.many);
    }
}
