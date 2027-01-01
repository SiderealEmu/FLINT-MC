//! The game while it is written down (`crate::journal`), and played again from that.

use super::*;
use crate::journal::{Entry, Given, Head, Journal, Log, Ours, Sink, What};
use crate::replay::codec::Bytes;
use crate::world::Worlds;
use crate::world::sites::Site;
use parking_lot::Mutex;
use std::hash::Hasher;
use std::path::Path;

/// The game is to be written down from its beginning.
#[derive(Clone)]
pub struct Wanted {
    /// Where to (taken by the game as it begins).
    sink: Arc<Mutex<Option<Sink>>>,
    head: Head,
    /// Every so many ticks a number goes in for what the world came to.
    every: u64,
    /// Everything there is after each turn, for tests that want to know what differs.
    #[cfg(test)]
    pub(super) told: Option<Arc<Mutex<Vec<Vec<String>>>>>,
}

impl std::fmt::Debug for Wanted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a journal, checked every {} ticks", self.every)
    }
}

impl Wanted {
    pub fn new(sink: Sink, head: Head, every: u64) -> Wanted {
        Wanted { sink: Arc::new(Mutex::new(Some(sink))), head, every: every.max(1), #[cfg(test)] told: None }
    }

    /// On the game's thread, before there is a game.
    pub(super) fn begin(&self, worlds: &Arc<Worlds>) -> Option<(Arc<Journal>, Ours)> {
        let sink = self.sink.lock().take()?;
        let dir = &worlds.overworld.dir;
        // (A new world's spawn is still being looked for.)
        worlds.overworld.spawn_point();
        crate::files::settle(false);
        let j = Journal::keep(dir, sink);
        let dice = fastrand::u64(..);
        fastrand::seed(dice);
        j.put(&Entry::<()>::Head { version: env!("CARGO_PKG_VERSION").into(), dice, settings: Box::new(self.head.clone()) });
        for path in small_files(dir) {
            match std::fs::read(dir.join(&path)) {
                Ok(data) => j.put(&Entry::<()>::File { path: format!("world/{path}"), data: Bytes(data) }),
                Err(e) => log::warn!("{path} is not in the journal: {e}"),
            }
        }
        let lists = commands::admin::admin_dir(dir);
        if lists != *dir {
            for name in commands::admin::LISTS {
                if let Ok(data) = std::fs::read(lists.join(name)) {
                    j.put(&Entry::<()>::File { path: format!("server/{name}"), data: Bytes(data) });
                }
            }
        }
        let ours = j.of_this_thread();
        worlds.open().iter().for_each(|w| w.keep_gate(&j));
        j.begin(0, What::Start);
        worlds.open().iter().for_each(|w| w.come_and_go());
        Some((j, ours))
    }

    pub(super) fn every(&self) -> u64 {
        self.every
    }
}

/// What a world's folder has besides its land and who lives there.
fn small_files(dir: &Path) -> Vec<String> {
    const NOT: [&str; 7] = ["region", "entities", "poi", "session.lock", "backups", "history", "journal"];
    let (mut all, mut folders) = (Vec::new(), vec![String::new()]);
    while let Some(f) = folders.pop() {
        for e in std::fs::read_dir(dir.join(&f)).into_iter().flatten().flatten() {
            let Ok(name) = e.file_name().into_string() else { continue };
            let path = if f.is_empty() { name.clone() } else { format!("{f}/{name}") };
            match e.file_type() {
                _ if NOT.contains(&&*name) => {}
                Ok(t) if t.is_dir() => folders.push(path),
                Ok(t) if t.is_file() => all.push(path),
                _ => {}
            }
        }
    }
    all.sort();
    all
}

/// What another machine of the same world starts from: the small files but those of players, and the folders for land
/// that there are (an old world has some in other places than a new one).
pub fn beginning(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut all = Vec::new();
    for path in small_files(dir).into_iter().filter(|p| !p.starts_with("players/")) {
        match std::fs::read(dir.join(&path)) {
            Ok(data) => all.push((format!("world/{path}"), data)),
            Err(e) => log::warn!("{path} cannot be read: {e}"),
        }
    }
    for d in Dim::all() {
        let land = d.folder(dir).join("region");
        if let Ok(p) = land.strip_prefix(dir)
            && land.exists()
        {
            let names: Vec<_> = p.components().filter_map(|c| c.as_os_str().to_str()).collect();
            all.push((format!("world/{}", names.join("/")), Vec::new()));
        }
    }
    let lists = commands::admin::admin_dir(dir);
    for name in commands::admin::LISTS {
        if let Ok(data) = std::fs::read(lists.join(name)) {
            all.push((format!("server/{name}"), data));
        }
    }
    all
}

impl Sim {
    /// A turn of a game that is written down.
    pub(super) fn turn_written(&mut self, j: &Journal, turn: Turn, ring: bool) {
        let what = match &turn {
            Turn::Mail(_) => What::Mail,
            Turn::Door => What::Door,
            Turn::Keep(due) => What::Keep(due.start, due.end),
            Turn::Bell => What::Bell,
            Turn::Tick { sprint } => What::Tick { sprint: *sprint },
        };
        j.begin(self.cmd.control.take_switches(!0), what);
        match &turn {
            Turn::Mail(ToGame::Hold { .. } | ToGame::KeepHistory(_)) => j.put(&Entry::<()>::Passed),
            Turn::Mail(msg) => j.put(&Entry::Mail(msg)),
            _ => {}
        }
        self.worlds.open().iter().for_each(|w| w.come_and_go());
        let every = self.s.journal.as_ref().map_or(1, Wanted::every);
        let ticks = matches!(turn, Turn::Tick { .. });
        self.turn(turn, ring);
        #[cfg(test)]
        if let Some(told) = self.s.journal.as_ref().and_then(|w| w.told.clone()) {
            // (After the other turns only for who hunts a difference: it is a lot.)
            let all = if ticks || std::env::var_os("KEEP").is_some() { self.told() } else { Vec::new() };
            told.lock().push(all);
        }
        self.no_plugins(j);
        j.end((ticks && self.tick % every == 0).then(|| (self.tick, self.sum())));
    }

    /// What plugins do is not in the journal.
    pub(super) fn no_plugins(&self, j: &Journal) {
        if self.plugins.running() {
            j.close("plugins are running, and what they do cannot be played again yet");
        }
    }

    /// A number for where everything is that moves, and where the dice stand: another if the
    /// slightest thing is different.
    pub(super) fn sum(&self) -> u64 {
        let mut h = rustc_hash::FxHasher::default();
        h.write_u64(self.tick);
        h.write_i32(self.next_id);
        h.write_u64(fastrand::get_seed());
        let place = |h: &mut rustc_hash::FxHasher, id: i32, at: [[f64; 3]; 2]| {
            h.write_i32(id);
            at.iter().flatten().for_each(|v| h.write_u64(v.to_bits()));
        };
        for d in Dim::every() {
            let Some(w) = self.worlds.opened(d) else { continue };
            h.write_u64(w.game_time());
            h.write_usize(w.loaded_chunks());
            if let Some(l) = &self.levels[d.index()] {
                h.write_u64(l.dice);
            }
            if let Some(Some(a)) = self.areas.get(d.index()) {
                a.parts.iter().flatten().for_each(|l| h.write_u64(l.dice));
            }
            let (mut mobs, mut others) = (Vec::new(), Vec::new());
            for (m, o) in self.lists_of(d) {
                mobs.extend(m.values());
                others.extend(o.iter().map(|(id, e)| (*id, e)));
            }
            mobs.sort_unstable_by_key(|m| m.id);
            others.sort_unstable_by_key(|o| o.0);
            for m in mobs {
                place(&mut h, m.id, [m.pos, m.vel]);
                h.write_u32(m.health.to_bits());
                h.write_u64(m.rng.stand());
            }
            others.iter().for_each(|(id, e)| place(&mut h, *id, [e.pos, e.vel]));
        }
        let mut players: Vec<_> = self.players.all().collect();
        players.sort_unstable_by_key(|p| p.snap.id);
        for p in players {
            let at = p.snap.pos;
            place(&mut h, p.snap.id, [[at.x, at.y, at.z], [at.yaw as f64, at.pitch as f64, p.health as f64]]);
            h.write_i32(p.xp_total);
            h.write_u8(p.food);
            for i in p.inv.slots.iter().chain([&p.inv.cursor]) {
                h.write_u32((i.id as u32) << 8 | i.count as u32);
            }
        }
        h.finish()
    }
}

#[cfg(test)]
impl Sim {
    /// What `sum` looks at and more, in lines.
    pub(super) fn told(&self) -> Vec<String> {
        let mut out = vec![format!("tick {} next id {} dice {:x} {} players", self.tick, self.next_id, fastrand::get_seed(), self.players.total())];
        for d in Dim::every() {
            let Some(w) = self.worlds.opened(d) else { continue };
            let dice: Vec<_> = self.areas.get(d.index()).and_then(|a| a.as_ref()).into_iter().flat_map(|a| a.parts.iter().flatten().map(|l| l.dice)).collect();
            out.push(format!("{d:?} time {} {} chunks, dice {:?} {dice:x?}", w.game_time(), w.loaded_chunks(), self.levels[d.index()].as_ref().map(|l| l.dice)));
            let mut rest = Vec::new();
            for (mobs, others) in self.lists_of(d) {
                rest.extend(mobs.values().map(|m| (m.id, format!("{d:?} {} {} {} {:?} {:?} {:?} {} {:?}", m.id, m.t.name, m.uuid, m.pos, m.vel, m.rng, m.health, m.target))));
                rest.extend(others.iter().map(|(id, e)| (*id, format!("{d:?} {id} {:?} {:?}", e.pos, e.vel))));
            }
            rest.sort();
            out.extend(rest.into_iter().map(|e| e.1));
            if self.tick % 20 == 0 {
                out.extend(w.told());
            }
        }
        let mut all: Vec<_> = self.players.all().map(|p| (p.snap.id, format!("player {} {:?} {:?} {} {} {}", p.snap.id, p.snap.dim, p.snap.pos, p.health, p.food, p.xp_total))).collect();
        all.sort();
        out.extend(all.into_iter().map(|p| p.1));
        if self.tick % 20 == 0 {
            let mut all: Vec<_> = self.players.all().map(|p| (p.snap.id, format!("save {} {:?}", p.snap.id, p.to_nbt()))).collect();
            all.sort();
            out.extend(all.into_iter().map(|p| p.1));
        }
        out
    }
}

/// How playing a journal again went.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Played {
    pub turns: u64,
    pub ticks: u64,
    /// How often the world was compared, and was the same.
    pub checks: u64,
    pub took: Duration,
}

/// One turn as the journal has it.
struct Written {
    now: u64,
    wall: i64,
    flags: u8,
    what: What,
    mail: Option<ToGame>,
    left: Vec<(Dim, Vec<(i32, i32)>)>,
    came: Vec<(Dim, ChunkPos, crate::journal::Land)>,
    sites: Vec<(Dim, ChunkPos, Vec<Site>)>,
    given: Given,
    check: Option<(u64, u64)>,
}

/// What is at the beginning of a journal.
pub struct Opening {
    pub head: Head,
    pub version: String,
    dice: u64,
    /// The beginning of the first turn.
    first: (u64, i64, u8, What),
}

/// Put the files a journal begins with into the folder `dir`: the world into `world` there.
pub fn unpack(log: &mut Log, dir: &Path) -> Result<Opening, String> {
    let Some(Ok(Entry::Head { version, dice, settings })) = log.next() else { return Err("the journal has no beginning".into()) };
    loop {
        match log.next() {
            Some(Ok(Entry::File { path, data })) => {
                // (It may come from somewhere else.)
                if Path::new(&path).components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
                    return Err(format!("the journal has a file with the name {path}"));
                }
                let to = dir.join(&path);
                to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&to, &data.0)).map_err(|e| format!("{}: {e}", to.display()))?;
            }
            Some(Ok(Entry::Turn { now, wall, flags, what })) => return Ok(Opening { head: *settings, version, dice, first: (now, wall, flags, what) }),
            Some(Ok(_)) => return Err("the journal is out of order".into()),
            Some(Err(e)) => return Err(e.to_string()),
            None => return Err("the journal ends before the game begins".into()),
        }
    }
}

/// The rest of a turn. None: the journal ends in the middle of it.
/// `sites`: what came before it began.
fn rest_of_turn(log: &mut Log, (now, wall, flags, what): (u64, i64, u8, What), sites: Vec<(Dim, ChunkPos, Vec<Site>)>) -> Result<Option<Written>, String> {
    let mut t = Written { now, wall, flags, what, mail: None, left: Vec::new(), came: Vec::new(), sites, given: Given::default(), check: None };
    loop {
        let Some(e) = log.next() else { return Ok(None) };
        match e.map_err(|e| e.to_string())? {
            Entry::Mail(msg) => t.mail = Some(msg),
            Entry::Passed => {}
            Entry::Left { dim, all } => t.left.push((dim, all)),
            Entry::Came { dim, x, z, land } => t.came.push((dim, ChunkPos { x, z }, land)),
            Entry::Found { dim, x, z, land, late } => _ = t.given.found.insert((dim, x, z), (land, late)),
            Entry::Sites { dim, x, z, all } => t.sites.push((dim, ChunkPos { x, z }, all)),
            Entry::Mobs { of, n, all } => _ = t.given.mobs.insert((of, n), all),
            Entry::Outside(did) => t.given.outside.push_back(did),
            Entry::End { check } => {
                t.check = check;
                return Ok(Some(t));
            }
            Entry::Head { .. } | Entry::File { .. } | Entry::Turn { .. } => return Err("the journal is out of order".into()),
        }
    }
}

/// Play on from the `opening` of a journal in the world that was unpacked from it, on this thread.
/// `look` sees the game after every turn.
pub(super) fn play_with(log: &mut Log, opening: Opening, worlds: Arc<Worlds>, settings: Settings, look: &mut dyn FnMut(&mut Sim, bool)) -> Result<Played, String> {
    let started = std::time::Instant::now();
    let mut played = Played::default();
    let j = Journal::again(&worlds.overworld.dir);
    let _ours = j.of_this_thread();
    fastrand::seed(opening.dice);
    worlds.open().iter().for_each(|w| w.keep_gate(&j));
    let begin = |t: &mut Written| {
        j.begin_again(t.now, t.wall, t.flags, std::mem::take(&mut t.given));
        for (d, all) in t.left.drain(..) {
            worlds.get(d).leave(&all);
        }
        for (d, pos, all) in t.sites.drain(..) {
            worlds.get(d).knows_sites(pos, all);
        }
        t.came.drain(..).try_for_each(|(d, pos, land)| worlds.get(d).comes(pos, land))
    };
    let Some(mut first) = rest_of_turn(log, opening.first, Vec::new())? else { return Ok(played) };
    begin(&mut first)?;
    let plugins = settings.plugins.clone();
    let links = settings.cmd.cross_save;
    let mut sim = Sim::with_worlds(worlds.clone(), Arc::new(AtomicUsize::new(0)), settings);
    sim.cmd.control.links.load(&commands::admin::admin_dir(&worlds.overworld.dir), links);
    sim.start_plugins(&plugins);
    sim.prepare_land();
    let mut next = Some(first);
    while let Some(mut t) = next {
        let turn = match (&t.what, t.mail.take()) {
            (What::Start, _) => None,
            (What::Mail, None) => None,
            (What::Mail, Some(msg)) => Some(Turn::Mail(msg)),
            (What::Door, _) => Some(Turn::Door),
            (What::Keep(from, to), _) => Some(Turn::Keep(*from..*to)),
            (What::Bell, _) => Some(Turn::Bell),
            (What::Tick { sprint }, _) => Some(Turn::Tick { sprint: *sprint }),
        };
        played.turns += 1;
        let ticks = matches!(turn, Some(Turn::Tick { .. }));
        played.ticks += ticks as u64;
        if let Some(turn) = turn {
            sim.turn(turn, true);
        }
        for ((d, x, z), land) in j.not_asked_for() {
            let (w, pos) = (worlds.get(d), ChunkPos { x, z });
            if !w.is_loaded(pos) {
                w.comes(pos, land)?;
            }
        }
        if let Some((tick, sum)) = t.check {
            if (sim.tick, sim.sum()) != (tick, sum) {
                look(&mut sim, ticks);
                return Err(format!("the world is another one after tick {tick} (turn {}, here it is tick {})", played.turns, sim.tick));
            }
            played.checks += 1;
        }
        j.end(None);
        look(&mut sim, ticks);
        let mut sites = Vec::new();
        next = loop {
            break match log.next() {
                None => None,
                Some(Ok(Entry::Turn { now, wall, flags, what })) => rest_of_turn(log, (now, wall, flags, what), sites)?,
                Some(Ok(Entry::Sites { dim, x, z, all })) => {
                    sites.push((dim, ChunkPos { x, z }, all));
                    continue;
                }
                Some(Ok(e)) => return Err(format!("the journal has this after turn {} (tick {}): {}", played.turns, sim.tick, e.what())),
                Some(Err(e)) => return Err(e.to_string()),
            };
        };
        if let Some(t) = &mut next {
            begin(t)?;
        }
    }
    played.took = started.elapsed();
    Ok(played)
}

/// The same for who only wants to know how it went. Called in a runtime.
pub fn play(log: &mut Log, opening: Opening, worlds: Arc<Worlds>, settings: Settings) -> Result<Played, String> {
    let rt = tokio::runtime::Handle::current();
    std::thread::scope(|s| {
        let game = std::thread::Builder::new().name("flint-game".into()).stack_size(8 << 20).spawn_scoped(s, move || {
            let _in = rt.enter();
            play_with(log, opening, worlds, settings, &mut |_, _| {})
        });
        game.map_err(|e| e.to_string())?.join().unwrap_or_else(|_| Err("the game broke (see above)".into()))
    })
}
