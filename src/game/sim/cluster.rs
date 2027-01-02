//! The game as one of several machines of a world (`crate::cluster`): all tick in step, agree on what holds for
//! the whole world, and give land away.

use super::commands::border::Shape;
use super::*;
use crate::cluster::owners::{Machine, Move, Tile};
use crate::cluster::words::Typed;
use crate::cluster::{Beds, Carried, Files, Order, Seat};
use crate::game::time::Agreed;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// Every so many ticks it is looked which land has to be with the lead,
const PINS: u64 = 10;
/// and land that nobody needs is looked for.
const FREES: u64 = 100;

/// What holds for the whole world, as the lead has it before a tick.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Shared {
    time: Agreed,
    /// In the order of `rules::RULES`.
    rules: Vec<i32>,
    difficulty: u8,
    locked: bool,
    /// By the numbers of the dimensions.
    borders: Vec<Shape>,
    tick: commands::tick::Pace,
    /// Who may do what: account, name, level, and whether they may always come in.
    ops: Vec<(Uuid, String, u8, bool)>,
    beds: Beds,
    bars: Vec<commands::bossbar::Bar>,
}

/// So long those who have just joined may take until their clients are through with that,
const COMES_IN: Duration = Duration::from_secs(20);
/// and so long connections may take to stand still.
const STANDS: Duration = Duration::from_secs(3);

/// How far a patch that leaves has got.
enum Stage {
    /// Whoever has just joined gets there first.
    Waits(Instant),
    /// The players in it have been told to stand still (`Event::StandStill`).
    Told(Instant),
    /// All are out, and the land goes as soon as nobody uses it.
    Out(Vec<Carried>),
}

/// A patch that leaves, until all of it is gone from here.
struct Leaving {
    v: Move,
    land: BTreeSet<Tile>,
    /// The same with what those in it were waiting for.
    all: BTreeSet<Tile>,
    told: BTreeSet<i32>,
    stage: Stage,
}

/// What a game with a seat keeps.
#[derive(Default)]
pub(super) struct State {
    leaving: Vec<Leaving>,
    players_told: Vec<Tile>,
    pinned_told: Vec<Tile>,
    /// Those who share their connection with somebody, or are about to.
    together: BTreeSet<i32>,
    /// The players of other machines, and which one each is on.
    others: BTreeMap<i32, (Machine, PlayerSnapshot)>,
    /// Those who are between two of them, and since when.
    sent: BTreeMap<i32, Instant>,
    /// Becoming like the lead: what is told because of that the others know already.
    quiet: bool,
    /// Whose connections stand still.
    stand: BTreeSet<i32>,
    /// Who of them had the server's figures on their screen (`/stats`), and gets them again there.
    watched: FxHashSet<i32>,
    /// Whose clients are not through yet with what they were told when they joined.
    coming: BTreeSet<i32>,
}

/// So long players may take from one machine to the next.
const ARRIVES: Duration = Duration::from_secs(45);

/// What a player types that only the lead can do: it has the lists, and what holds for the whole world.
const FOR_THE_LEAD: &[&str] = &[
    "ban", "ban-ip", "banlist", "bossbar", "datapack", "defaultgamemode", "deop", "difficulty", "forceload", "gamerule", "list", "op", "pardon", "pardon-ip",
    "publish", "reload", "save-all", "save-off", "save-on", "schedule", "scoreboard", "setidletimeout", "setworldspawn", "stop", "team", "teammsg", "tick", "time", "tm", "weather", "whitelist",
    "worldborder",
];

/// Whether the players of other machines hear of this, too. (Each tells its own of what it does itself in every
/// tick, or is told of by `Shared`.)
fn travels(ev: &Event) -> bool {
    use crate::game::command_out::CmdEvent as C;
    match ev {
        Event::Time(_) | Event::Weather(_) => false,
        Event::Cmd(c) => !matches!(**c, C::GameRule { .. } | C::Difficulty { .. } | C::RuleValues(_) | C::TickingState { .. } | C::TickingStep(_) | C::Waypoints { .. } | C::LowDiskSpace | C::ForBedrock(_)
            // (Each has a scoreboard of its own, which is like the others'.)
            | C::Objective { .. } | C::DisplayObjective { .. } | C::Score { .. } | C::ResetScore { .. } | C::Team { .. }),
        _ => true,
    }
}

fn tile_of(d: Dim, c: (i32, i32)) -> Tile {
    Tile::of_chunk(d.index() as u16, c.0, c.1)
}

impl Sim {
    /// What others have to agree on.
    pub(super) fn shared(&self) -> Shared {
        Shared {
            time: self.time.agreed(self.world_of_time().game_time()),
            rules: crate::game::rules::RULES.iter().map(|r| self.rules.server(r.0)).collect(),
            difficulty: self.difficulty_of_all(),
            locked: self.cmd.admin.settings.difficulty_locked,
            borders: Dim::all().map(|d| self.cmd.borders.of(d).shape()).collect(),
            tick: self.cmd.tick.pace(),
            ops: self.cmd.admin.ops.iter().map(|o| (o.uuid, o.name.clone(), o.level, o.bypasses_limit)).collect(),
            beds: self.s.seat.as_ref().map(|s| s.beds()).unwrap_or_default(),
            bars: self.cmd.bars.bars.clone(),
        }
    }

    fn world_of_time(&self) -> &World {
        &self.worlds.overworld
    }

    /// Be like the lead. Mostly this is like it already, as it did the same: then nobody hears anything.
    fn agree(&mut self, tick: u64, s: &Shared) {
        self.tick = tick - 1;
        let now = self.shared();
        if now == *s {
            return;
        }
        self.cluster.quiet = true;
        let here = self.place();
        self.go_back((Dim::Overworld, 0));
        if now.time != s.time {
            let clocks = self.time.clocks.clone();
            self.time.agree(&s.time);
            for w in self.worlds.open() {
                w.set_game_time(s.time.game_time);
            }
            if clocks != self.time.clocks {
                self.advance_time_changed();
            }
        }
        for (i, v) in s.rules.iter().enumerate().filter(|(i, v)| now.rules.get(*i) != Some(*v)) {
            let name = crate::game::rules::RULES[i].0;
            self.rules.set(name, *v);
            self.apply_rules();
            self.rule_changed(name, *v);
        }
        if (now.difficulty, now.locked) != (s.difficulty, s.locked) {
            self.cmd.admin.settings.difficulty_locked = s.locked;
            self.set_difficulty_of_all(s.difficulty);
            self.tell_difficulty();
        }
        for (d, b) in Dim::all().zip(&s.borders) {
            if self.cmd.borders.of(d).shape() != *b {
                self.cmd.borders.change(d, b);
                self.border_moved(d);
                let all: Vec<i32> = self.players.all().filter(|p| p.snap.dim == d).map(|p| p.snap.id).collect();
                all.into_iter().for_each(|id| self.border_sync(id));
            }
        }
        if now.tick != s.tick {
            self.keep_pace(&s.tick);
        }
        if now.beds != s.beds
            && let Some(seat) = self.s.seat.clone()
        {
            for d in seat.beds_are(&s.beds) {
                self.in_all_areas(d, |s| s.wake_all());
            }
        }
        if now.bars != s.bars {
            self.bars_are(&s.bars);
        }
        if now.ops != s.ops {
            self.ops_are(&s.ops);
        }
        self.cluster.quiet = false;
        self.go_back(here);
    }

    // ---------- players of other machines ----------

    /// The players here hear this, and those of other machines do as well.
    pub(super) fn tell_machines(&self, ev: &Arc<Event>) {
        if let Some(s) = &self.s.seat
            && !self.cluster.quiet
            // (Who goes along with their land does not leave.)
            && !(self.parking && matches!(**ev, Event::PlayerLeft { .. }))
            && travels(ev)
        {
            if matches!(**ev, Event::PlayerLeft { .. }) {
                // (Whoever lets them in again there finds what was saved of them here.)
                crate::files::settle(false);
            }
            s.tell(ev);
        }
    }

    fn tell_all_here(&self, ev: &Arc<Event>) {
        self.players.all().for_each(|p| _ = p.tx.send(ev.clone()));
    }

    /// Something that players of machine `from` heard.
    fn hear_from(&mut self, from: Machine, ev: Arc<Event>) {
        if let Some(l) = self.s.seat.as_ref().and_then(|s| s.lead()) {
            l.tell(Some(from), &ev);
        }
        match &*ev {
            Event::PlayerJoined(p) => {
                if self.players.contains_key(&p.id) {
                    return;
                }
                self.cluster.sent.remove(&p.id);
                let known = self.cluster.others.insert(p.id, (from, p.clone())).is_some();
                self.count_online();
                if known {
                    return;
                }
            }
            Event::PlayerLeft { id, .. } => {
                if self.cluster.others.remove(id).is_none() {
                    return;
                }
                self.cluster.sent.remove(id);
                self.count_online();
            }
            Event::PlayerSkin { player, .. } => {
                if let Some(o) = self.cluster.others.get_mut(&player.id) {
                    o.1 = player.clone();
                }
            }
            Event::Cmd(c) => {
                if let crate::game::command_out::CmdEvent::PlayerGameMode { id, gamemode, .. } = **c
                    && let Some(o) = self.cluster.others.get_mut(&id)
                {
                    o.1.gamemode = gamemode;
                }
            }
            Event::Message { text, overlay: false } => log::info!("System chat: {}", text.to_plain()),
            Event::ChatLine(l) => l.log(),
            _ => {}
        }
        self.tell_all_here(&ev);
    }

    /// Those on other machines, for the list of players.
    pub(super) fn others(&self) -> impl Iterator<Item = &PlayerSnapshot> {
        self.cluster.others.values().map(|o| &o.1)
    }

    /// A player on another machine.
    pub(super) fn other(&self, id: i32) -> Option<&PlayerSnapshot> {
        self.cluster.others.get(&id).map(|o| &o.1)
    }

    /// Whether somebody with this account is on another machine: whoever logs in with it waits until they are
    /// saved and gone from there.
    pub(super) fn is_elsewhere(&self, uuid: Uuid) -> bool {
        self.others().any(|o| o.uuid == uuid)
    }

    /// They leave that one.
    pub(super) fn send_away_elsewhere(&self, uuid: Uuid) {
        if let Some(l) = self.s.seat.as_ref().and_then(|s| s.lead()) {
            self.cluster.others.values().filter(|o| o.1.uuid == uuid).for_each(|o| l.send_away(o.0, uuid));
        }
    }

    /// Somebody who was elsewhere is here now.
    pub(super) fn came_here(&mut self, id: i32) {
        self.cluster.others.remove(&id);
        self.cluster.sent.remove(&id);
    }

    /// How many there are in the whole world, for the servers' lists.
    pub(super) fn count_online(&self) {
        self.online.store(self.players.total() + self.cluster.others.len(), Ordering::Relaxed);
    }

    pub(super) fn all_players(&self) -> usize {
        self.players.total() + self.cluster.others.len()
    }

    /// Tells one player something, wherever they are.
    pub(super) fn tell_one(&self, id: i32, ev: Arc<Event>) {
        if let Some(p) = self.players.get(&id) {
            let _ = p.tx.send(ev);
            return;
        }
        let Some(s) = &self.s.seat else { return };
        match (s.lead(), s.helper(), self.cluster.others.get(&id)) {
            (Some(_), _, _) if id == commands::CONSOLE => {
                if let Event::Message { text, .. } = &*ev {
                    log::info!("{}", text.to_plain());
                }
            }
            (Some(l), _, Some(o)) => l.to(o.0, id, ev),
            (_, Some(h), _) => h.to(id, ev),
            _ => {}
        }
    }

    /// Whether what was typed here (by a player, or on the lead's console) is done on another machine. It is on its
    /// way there then, and whoever typed it hears what came of it.
    pub(super) fn is_done_elsewhere(&self, id: i32, line: &str) -> bool {
        let Some(seat) = &self.s.seat else { return false };
        let line = line.strip_prefix('/').unwrap_or(line);
        let src = match id {
            // (Whoever sits at a helper means that machine: `stop` above all.)
            commands::CONSOLE if seat.helper().is_some() => return false,
            commands::CONSOLE => self.server_source(commands::Origin::Console),
            _ => match self.player_source(id) {
                Some(s) => s,
                None => return false,
            },
        };
        // (Nobody is there who would be meant with `@s`.)
        let me = self.players.get(&id).map(|p| p.snap.name.clone());
        let words: Vec<&str> = line.split(' ').map(|w| if w == "@s" { me.as_deref().unwrap_or(w) } else { w }).collect();
        let root = words[0].strip_prefix("minecraft:").unwrap_or(words[0]);
        let with = if FOR_THE_LEAD.contains(&root) {
            if seat.lead().is_some() {
                return false;
            }
            None
        } else {
            // (The last one is where a teleport goes.)
            let of = |w: &&str| self.others().find(|o| o.name.eq_ignore_ascii_case(w)).map(|o| o.id);
            match words[1..].iter().rev().find_map(of) {
                Some(id) if !self.cluster.others.is_empty() => Some(id),
                _ => return false,
            }
        };
        self.send_line(Typed { id, with, level: src.level, dim: src.dim.index() as u16, pos: src.pos, rot: src.rot, line: words.join(" ") });
        true
    }

    fn send_line(&self, t: Typed) {
        let Some(s) = &self.s.seat else { return };
        match (s.lead(), t.with.and_then(|id| self.cluster.others.get(&id))) {
            (Some(l), Some(o)) => l.run(o.0, t),
            (None, _) => s.helper().into_iter().for_each(|h| h.run(t.clone())),
            _ => {}
        }
    }

    /// Something that was typed on another machine.
    fn run_for(&mut self, t: Typed) {
        if t.with.is_some_and(|id| !self.players.contains_key(&id)) {
            // (They may have moved on meanwhile. Only the lead passes it on: it knows where everybody is.)
            if self.s.seat.as_ref().is_some_and(|s| s.lead().is_some()) {
                self.send_line(t);
            }
            return;
        }
        let Some(dim) = Dim::from_index(t.dim as usize) else { return };
        let who = self.other(t.id).map_or("The console of another machine", |p| &*p.name);
        log::info!("{who} issued server command: /{}", t.line);
        if t.level >= 2
            && let Some(back) = self.teleport_to_here(&t)
        {
            return self.send_line(back);
        }
        let src = commands::Source { origin: commands::Origin::Player(t.id), level: t.level, entity: None, pos: t.pos, rot: t.rot, eyes: false, silent: false, told: Default::default(), dim };
        self.settle_tickets();
        self.own_chain(|s| s.run_command(src, &t.line));
    }

    /// Somebody on another machine wants to get to a player here: that one is told where this is.
    fn teleport_to_here(&self, t: &Typed) -> Option<Typed> {
        let words: Vec<&str> = t.line.split_whitespace().collect();
        let (who, to) = match words[..] {
            ["tp" | "teleport" | "minecraft:tp" | "minecraft:teleport", to] => (self.other(t.id)?, to),
            ["tp" | "teleport" | "minecraft:tp" | "minecraft:teleport", who, to] => (self.others().find(|o| o.name.eq_ignore_ascii_case(who))?, to),
            _ => return None,
        };
        let p = &self.players.all().find(|p| p.snap.name.eq_ignore_ascii_case(to))?.snap;
        let Pos { x, y, z, yaw, pitch, .. } = p.pos;
        let line = format!("execute in {} run tp {} {x:.3} {y:.3} {z:.3} {yaw:.1} {pitch:.1}", p.dim.key(), who.name);
        Some(Typed { with: Some(who.id), line, ..t.clone() })
    }

    /// Another machine, or this one's own list of land, wants something.
    pub(super) fn order(&mut self, o: Order) {
        match o {
            Order::Tell(from, ev) => self.hear_from(from, ev),
            Order::To(id, ev) => {
                if let Event::Kick(why) = &*ev
                    && self.players.contains_key(&id)
                {
                    return self.kick(id, (**why).clone());
                }
                self.tell_one(id, ev);
            }
            Order::SendAway(uuid) => self.send_away_twins(|p| p.snap.uuid == uuid),
            Order::Run(t) => self.run_for(*t),
            Order::Everyone(m) => {
                let Some(l) = self.s.seat.as_ref().and_then(|s| s.lead()) else { return };
                let mut all: Vec<&PlayerSnapshot> = self.players.all().map(|p| &p.snap).chain(self.others()).collect();
                all.sort_unstable_by_key(|p| p.id);
                all.into_iter().for_each(|p| l.tell_only(m, Arc::new(Event::PlayerJoined(p.clone()))));
                l.scores_for(m, self.all_scores());
                self.tells_scores(true);
            }
            Order::Scores(t) => {
                let Some(seat) = self.s.seat.clone() else { return };
                let here = self.place();
                self.go_back((Dim::Overworld, 0));
                let quiet = std::mem::replace(&mut self.cluster.quiet, true);
                self.scores_told(seat.me(), &t);
                self.cluster.quiet = quiet;
                self.go_back(here);
                if let Some(l) = seat.lead() {
                    l.scores(&t);
                }
            }
            Order::Sleep(m, all) => {
                if let Some(s) = &self.s.seat {
                    s.sleep_on(m, all);
                }
            }
            Order::Lost(m) => {
                if let Some(s) = &self.s.seat {
                    s.nobody_on(m);
                }
                let gone: Vec<(i32, Uuid)> = self.cluster.others.iter().filter(|(_, o)| o.0 == m).map(|(id, o)| (*id, o.1.uuid)).collect();
                self.forget_others(&gone);
            }
            Order::Sent(all) => {
                let now = Instant::now();
                // (Who comes here is here as soon as they have joined.)
                self.cluster.sent.extend(all.into_iter().map(|id| (id, now)));
            }
            Order::Save => {
                self.save_all_blocking();
                let (seat, worlds) = (self.s.seat.clone(), self.worlds.clone());
                // (What is land of ours is saved beside the game, as ever.)
                let save = move || {
                    worlds.open().iter().for_each(|w| _ = w.save_all());
                    crate::files::settle(true);
                    seat.iter().filter_map(|s| s.helper()).for_each(|h| h.saved());
                };
                std::thread::Builder::new().name("flint-saves".into()).spawn(save).expect("a thread that saves");
            }
            Order::Go { tick, shared } => self.agree(tick, &shared),
            Order::Give(v) => {
                let land = v.land.iter().copied().collect();
                let all = v.land.iter().chain(&v.wished).copied().collect();
                self.cluster.leaving.push(Leaving { v, land, all, told: BTreeSet::new(), stage: Stage::Waits(Instant::now()) });
                self.go_on_leaving();
            }
            Order::Files(reply) => {
                self.save_cmd();
                self.save_time();
                self.rules.save();
                self.sequences.save(&self.world.dir);
                self.save_maps();
                // (Where players are, and what is still being looked for, is no helper's.)
                self.worlds.overworld.spawn_point();
                crate::files::settle(false);
                let _ = reply.send(Files { tick: self.tick, files: journaled::beginning(&self.world.dir) });
            }
        }
    }

    /// Whether it runs a part of a world that another machine has.
    pub(super) fn helps(&self) -> bool {
        self.s.seat.as_ref().is_some_and(|s| s.helper().is_some())
    }

    /// Whether anything goes on here. (Land stays awake until it has been given back.)
    pub(super) fn has_anything(&self) -> bool {
        !self.players.nobody() || self.land.at_the_door() || self.worlds.open().iter().any(|w| w.has_land())
    }

    /// The lead ticks, and so does this.
    pub(super) fn run_helpers_tick(&mut self) {
        if self.has_anything() {
            self.run_tick();
        } else {
            self.tick += 1;
            self.idle_tick();
        }
    }

    /// Whether some land is on its way to another machine.
    pub(super) fn is_leaving(&self) -> bool {
        !self.cluster.leaving.is_empty()
    }

    /// Goes on with what is on its way.
    pub(super) fn go_on_leaving(&mut self) {
        if self.cluster.leaving.is_empty() {
            return;
        }
        let Some(seat) = self.s.seat.clone() else { return };
        let here = self.place();
        for mut l in std::mem::take(&mut self.cluster.leaving) {
            if !matches!(l.stage, Stage::Out(_)) {
                if !self.all_stand(&mut l) {
                    self.cluster.leaving.push(l);
                    continue;
                }
                l.stage = Stage::Out(self.let_go_of(&l));
            }
            // (The generator may still have some of it in hand.)
            let mut gone = true;
            for (d, _) in crate::cluster::by_dimension(l.land.iter().copied()) {
                gone &= self.worlds.get(d).land_goes(&l.land);
            }
            if !gone {
                self.cluster.leaving.push(l);
                continue;
            }
            for (d, tiles) in crate::cluster::by_dimension(l.land.iter().copied()) {
                self.worlds.get(d).land_left(&tiles);
            }
            let Stage::Out(players) = l.stage else { continue };
            if !l.v.land.is_empty() || !players.is_empty() {
                log::info!("A patch of {} tile(s) has gone to machine {}, and {} player(s) with it", l.v.land.len(), l.v.to, players.len());
            }
            seat.left(l.v, players);
        }
        self.go_back(here);
    }

    fn players_in(&self, all: &BTreeSet<Tile>) -> BTreeSet<i32> {
        self.players.all().filter(|p| all.contains(&tile_of(p.snap.dim, p.chunk()))).map(|p| p.snap.id).collect()
    }

    /// Whether the connections of all players in this patch stand still, and have said all they had to say.
    fn all_stand(&mut self, l: &mut Leaving) -> bool {
        let here = self.players_in(&l.all);
        if let Stage::Waits(since) = l.stage {
            if since.elapsed() < COMES_IN && here.iter().any(|id| self.cluster.coming.contains(id)) {
                return false;
            }
            l.stage = Stage::Told(Instant::now());
        }
        let Stage::Told(since) = l.stage else { return true };
        // (Somebody may come walking into it even now.)
        for &id in &here {
            if l.told.insert(id) {
                if self.sees_stats(id) {
                    self.cluster.watched.insert(id);
                    self.stats_go(id);
                }
                if let Some(p) = self.players.get(&id) {
                    p.send(Event::StandStill);
                }
            }
        }
        here.iter().all(|id| self.cluster.stand.contains(id)) || since.elapsed() >= STANDS
    }

    /// A player's connection stands still.
    pub(super) fn stands(&mut self, id: i32) {
        self.cluster.stand.insert(id);
        self.go_on_leaving();
    }

    /// Whether a player's client is still busy with what it was told when it joined.
    pub(super) fn is_coming(&mut self, id: i32, is: bool) {
        match is {
            true => self.cluster.coming.insert(id),
            false => self.cluster.coming.remove(&id),
        };
    }

    /// Everybody and everything in this land is saved, and not here any more.
    fn let_go_of(&mut self, l: &Leaving) -> Vec<Carried> {
        let (v, land) = (&l.v, &l.land);
        for (d, tiles) in crate::cluster::by_dimension(v.land.iter().chain(&v.wished).copied()) {
            self.enter(d);
            // (What happened since the last tick.)
            self.pistons_set_off();
            self.arrivals_told();
            self.flush();
            let (land, wished): (Vec<Tile>, Vec<Tile>) = tiles.into_iter().partition(|t| land.contains(t));
            self.worlds.get(d).land_leaves(&land, &wished);
        }
        // Who waits to come in does so there.
        self.land.send_elsewhere(v.to, |d, x, z| l.all.contains(&tile_of(d, (x >> 4, z >> 4))), self.world.spawn_as_set());
        let mut carried = Vec::new();
        self.parking = true;
        for id in self.players_in(&l.all) {
            let mail = self.land.mail_of(id).iter().filter_map(crate::cluster::write_mail).collect();
            let mut was = self.players.get(&id).map(|p| p.frozen(self.tick)).unwrap_or_default();
            was.busy.live_stats = self.cluster.watched.remove(&id) || self.sees_stats(id);
            let snap = self.players.get(&id).map(|p| p.snap.clone());
            let stands = self.cluster.stand.contains(&id);
            if self.cluster.stand.remove(&id) {
                carried.push(Carried { id, was, mail });
            } else if !cfg!(test) {
                log::warn!("The connection of player {id} did not stand still, and ends");
            }
            self.handle(ToGame::Leave { id });
            if let Some(snap) = snap {
                match stands {
                    // They stay on the list of players.
                    true => {
                        self.tell_all_here(&Arc::new(Event::PlayerJoined(snap.clone())));
                        self.cluster.others.insert(id, (v.to, snap));
                    }
                    false => {
                        if let Some(s) = &self.s.seat {
                            s.tell(&Arc::new(Event::PlayerLeft { id, uuid: snap.uuid }));
                        }
                    }
                }
            }
        }
        self.count_online();
        self.parking = false;
        for (d, _) in crate::cluster::by_dimension(land.iter().copied()) {
            self.enter(d);
            self.save_level();
            self.containers_go(|p| land.contains(&tile_of(d, (p[0] >> 4, p[2] >> 4))));
            self.entities_go(|c| land.contains(&tile_of(d, c)));
        }
        self.near.forget();
        crate::files::settle(false);
        carried
    }

    /// These players of other machines are gone.
    fn forget_others(&mut self, all: &[(i32, Uuid)]) {
        for &(id, uuid) in all {
            self.came_here(id);
            let ev = Arc::new(Event::PlayerLeft { id, uuid });
            self.tell_all_here(&ev);
            self.tell_machines(&ev);
        }
        self.count_online();
    }

    /// After a tick: the lead hears where everybody is, and gets back what nobody needs.
    pub(super) fn look_after_land(&mut self, seat: &Seat) {
        let tick = self.tick;
        seat.sleep_here(self.sleepers());
        if seat.lead().is_some_and(|l| l.is_alone()) {
            self.tells_scores(false);
        } else if let Some(t) = self.new_scores(seat.me()) {
            seat.scores(t);
        }
        if seat.lead().is_some() && !self.cluster.sent.is_empty() {
            // (Their connections ended on the way.)
            let late: Vec<i32> = self.cluster.sent.iter().filter(|(_, t)| t.elapsed() > ARRIVES).map(|(id, _)| *id).collect();
            let gone: Vec<(i32, Uuid)> = late.iter().filter_map(|id| Some((*id, self.other(*id)?.uuid))).collect();
            late.iter().for_each(|id| _ = self.cluster.sent.remove(id));
            self.forget_others(&gone);
        }
        self.players_are(seat, tick % PINS == 0);
        if tick % FREES == 0 {
            let here = self.place();
            for d in Dim::all() {
                if let Some(w) = self.worlds.opened(d) {
                    let mut used = Vec::new();
                    if self.open_levels().contains(&d) {
                        self.in_each_area(d, |s| used.extend(s.entity_chunks()));
                    }
                    w.free_land(used.into_iter());
                }
            }
            self.go_back(here);
        }
    }

    fn players_are(&mut self, seat: &Seat, pins: bool) {
        let at: Vec<Tile> = self.players.all().map(|p| tile_of(p.snap.dim, p.chunk())).collect();
        let pinned = if pins { self.pinned(seat.lead().is_some()) } else { self.cluster.pinned_told.clone() };
        if (&at, &pinned) != (&self.cluster.players_told, &self.cluster.pinned_told) {
            self.cluster.players_told.clone_from(&at);
            self.cluster.pinned_told.clone_from(&pinned);
            seat.players(at, pinned);
        }
    }

    /// Somebody wants to join on a split screen. All who share a connection are in one game, the lead's, so that
    /// it has to have the land they come to.
    pub(super) fn guest_comes(&mut self) {
        if let Some(seat) = self.s.seat.clone() {
            self.players_are(&seat, true);
        }
    }

    /// This player here shares their connection, or is about to.
    pub(super) fn shares_connection(&mut self, id: i32) {
        self.cluster.together.insert(id);
        self.guest_comes();
    }

    /// The land that has to be with the lead: what it keeps loaded by itself, and where those are who share a
    /// connection.
    fn pinned(&mut self, lead: bool) -> Vec<Tile> {
        let players = &self.players;
        self.cluster.together.retain(|id| players.contains_key(id));
        let of = |p: &PlayerSnapshot| p.bedrock.as_ref().map(|b| (b.device_id.clone(), b.sub));
        let guests: BTreeSet<String> = self.players.all().filter_map(|p| of(&p.snap)).filter(|(_, sub)| *sub > 0).map(|(d, _)| d).collect();
        let shares = |p: &PlayerSnapshot| of(p).is_some_and(|(d, sub)| sub > 0 || !d.is_empty() && guests.contains(&d));
        let mut all: BTreeSet<Tile> = self.players.all().filter(|p| self.cluster.together.contains(&p.snap.id) || shares(&p.snap)).map(|p| tile_of(p.snap.dim, p.chunk())).collect();
        if !lead {
            return all.into_iter().collect();
        }
        all.extend(self.land.guests_at(self.world.spawn_as_set()).into_iter().map(|(d, c)| tile_of(d, c)));
        let here = self.place();
        for d in Dim::all() {
            if !self.any_forced(d) {
                continue;
            }
            self.in_each_area(d, |s| all.extend(s.forced.held().map(|c| tile_of(d, c))));
        }
        self.go_back(here);
        all.into_iter().collect()
    }
}
