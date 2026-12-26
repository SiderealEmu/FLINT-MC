//! What one plugin does with the game's time, looked at closely for a few seconds (`plugins times
//! <plugin> <seconds>`): what it asks of the server, and which of its own functions it is in.
//!
//! While somebody looks, a clock beats about a thousand times a second. At the first moment after a
//! beat at which the plugin can be stopped it is noted what it is in the middle of, so what comes
//! out is a sample. A plugin nobody looks at pays nothing for it.

use super::*;
use wasmtime::{CallHook, StoreHookState, WasmBacktrace};

/// How often the clock beats.
const BEAT: Duration = Duration::from_millis(1);

/// Counts the beats, for as long as somebody has it.
struct Clock(AtomicU64);

impl Clock {
    /// Each beat moves the engine's epoch on too: that is what stops a plugin. (How long a call may
    /// take is a matter of real time, so nobody loses any by that.) Before the first one the thread
    /// does `first`.
    fn start(engine: &Engine, first: impl FnOnce() + Send + 'static) -> Arc<Clock> {
        let clock = Arc::new(Clock(AtomicU64::new(0)));
        let (weak, engine) = (Arc::downgrade(&clock), engine.weak());
        let _ = std::thread::Builder::new().name("flint-plugin-look".into()).stack_size(8 << 20).spawn(move || {
            first();
            loop {
                std::thread::sleep(BEAT);
                let (Some(clock), Some(engine)) = (weak.upgrade(), engine.upgrade()) else { break };
                clock.0.fetch_add(1, Ordering::Relaxed);
                engine.increment_epoch();
            }
        });
        clock
    }

    fn now(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// What a plugin's instance has with it while it is looked at.
pub struct Look {
    clock: Arc<Clock>,
    /// The beats up to here are accounted for.
    seen: u64,
    /// When the plugin last asked something of the server, and how many such calls it is in: the
    /// server calls the plugin back to find room for an answer.
    asked: u64,
    deep: u32,
    /// The tick the look began in.
    from: u64,
    times: Vec<(For, Spent)>,
    /// Where the plugin was in this call, and in all of them.
    now: Places,
    places: Places,
    /// The call that took longest: what it was for, how long it took, and where the plugin was.
    longest: Option<(For, Duration, Places)>,
    callers: Arc<OnceLock<Vec<String>>>,
}

/// For how many beats a plugin was at a place, the innermost function first, and whether the server was at
/// work for it.
type Places = HashMap<(bool, Vec<Place>), u64>;

/// A function a plugin is in.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Place {
    Named(String),
    /// Its number, and how many functions there are where it is.
    Numbered(u32, u32),
}

/// What came of a look. The numbers are beats.
#[derive(Default)]
pub struct Sight {
    /// What it was called for, and how long that took.
    pub times: Vec<(For, Spent)>,
    /// How many ticks went by.
    pub ticks: u32,
    pub beats: u64,
    /// While the server did what the plugin asked for, by the names of the functions. The empty
    /// one: those whose names the file does not tell.
    pub server: HashMap<String, u64>,
    /// In the plugin's own code, by the function it was in.
    pub own: HashMap<String, u64>,
    /// In each function and all that it calls, the server's part included.
    pub within: HashMap<String, u64>,
    /// Its functions have names.
    pub named: bool,
    /// The call that kept the game waiting longest: what it was for, how long it took, and what of it.
    pub longest: Option<(For, Duration, Box<Sight>)>,
}

/// `flint:plugin/server@0.127.0-read-chunk` as authors know it: `read_chunk`. What the tools that
/// make a plugin call the piece of code by which it calls a function that takes or gives more than
/// a few numbers.
fn asked_of_server(name: &str) -> Option<String> {
    let name = name.strip_prefix("indirect-")?;
    let (whose, function) = match name.split_once('@') {
        Some((whose, rest)) => (whose, rest.split_once('-')?.1),
        None => name.split_once('-')?,
    };
    let function = function.rsplit(']').next().unwrap_or(function);
    Some(match whose.split_once('/') {
        Some(("flint:plugin", _)) => function.replace('-', "_"),
        Some((_, part)) => format!("{part} {function}"),
        None => function.into(),
    })
}

/// What the pieces of code are called by which a plugin's file calls the server (`asked_of_server`), by
/// their numbers. They are in a module that has nothing else.
///
/// The names stay in a file that has lost those of the plugin's own functions: they are those of the
/// component, which has each of the pieces from what the module exports, as `0`, `1` and so on.
fn callers(plugin: &[u8]) -> Result<Vec<String>, wasmparser::BinaryReaderError> {
    use wasmparser::{CanonicalFunction, ComponentAlias, ComponentName, ExternalKind, KnownCustom, Parser, Payload};
    // The number in the component of each function of a module, and in the module that exports it.
    let (mut functions, mut exported) = (0u32, BTreeMap::new());
    let (mut names, mut inside) = (BTreeMap::new(), 0);
    for p in Parser::new(0).parse_all(plugin) {
        let p = p?;
        match &p {
            Payload::ModuleSection { .. } | Payload::ComponentSection { .. } => inside += 1,
            Payload::End(_) => inside -= 1,
            _ if inside > 0 => {}
            Payload::ComponentAliasSection(all) => {
                for a in all.clone() {
                    if let ComponentAlias::CoreInstanceExport { kind: ExternalKind::Func, name, .. } = a? {
                        exported.extend(name.parse::<u32>().ok().map(|n| (functions, n)));
                        functions += 1;
                    }
                }
            }
            Payload::ComponentCanonicalSection(all) => {
                for c in all.clone() {
                    functions += !matches!(c?, CanonicalFunction::Lift { .. }) as u32;
                }
            }
            Payload::CustomSection(s) => {
                let KnownCustom::ComponentName(parts) = s.as_known() else { continue };
                for part in parts {
                    let ComponentName::CoreFuncs(all) = part? else { continue };
                    for n in all {
                        let n = n?;
                        names.extend(exported.get(&n.index).filter(|_| n.name.starts_with("indirect-")).map(|at| (*at, n.name.to_string())));
                    }
                }
            }
            _ => {}
        }
    }
    Ok((0..names.len() as u32).map_while(|n| names.remove(&n)).collect())
}

/// What a function of a plugin is called, for those who know its source.
fn own_name(name: &str) -> String {
    format!("{:#}", rustc_demangle::demangle(name)).replace("flint_plugin::bindings::flint::plugin::", "")
}

/// The function of the server that this one of the Rust SDK calls.
fn calls_server(own: &str) -> Option<&str> {
    own.strip_prefix("server::")?.split("::").next()
}

/// What every plugin has around its own functions, which says nothing.
fn is_wrapping(name: &str) -> bool {
    name.starts_with("flint_plugin::")
        || name.starts_with("server::")
        || name.starts_with("flint:plugin/")
        || name.contains("as flint_plugin::") && name.contains("Guest")
        || name.contains("_cabi")
}

impl Sight {
    /// `callers`: what the pieces of code are called by which the plugin calls the server.
    fn of(all: &Places, callers: &[String]) -> Sight {
        let mut sight = Sight::default();
        for ((served, places), beats) in all {
            let name = |p: &'_ Place| match p {
                Place::Named(n) => Some(n.clone()),
                Place::Numbered(n, of) if *of as usize == callers.len() => callers.get(*n as usize).cloned(),
                _ => None,
            };
            let names: Vec<Option<String>> = places.iter().map(name).collect();
            sight.add(*beats, *served, names.iter().map(Option::as_deref));
        }
        sight
    }

    /// So many beats at a place in the plugin, the innermost function first. `served`: the server
    /// was at work for it.
    fn add<'a>(&mut self, beats: u64, served: bool, stack: impl Iterator<Item = Option<&'a str>>) {
        self.beats += beats;
        let (mut asked, mut own): (Option<String>, Vec<Option<String>>) = (None, Vec::new());
        for name in stack {
            match name.map(|n| (asked_of_server(n), n)) {
                // (What the plugin does for the server on the way, such as finding room for the answer, is a part of that.)
                Some((Some(function), _)) if asked.is_none() => {
                    asked = Some(function);
                    own.clear();
                }
                Some((Some(_), _)) => {}
                Some((None, n)) => own.push(Some(own_name(n))),
                None => own.push(None),
            }
        }
        self.named |= own.iter().any(Option::is_some);
        let mut put = |to: &mut HashMap<String, u64>, name: String| *to.entry(name).or_default() += beats;
        if served || asked.is_some() {
            let caller = own.first().and_then(|n| calls_server(n.as_deref()?));
            put(&mut self.server, asked.or(caller.map(String::from)).unwrap_or_default());
        } else {
            put(&mut self.own, own.first().cloned().flatten().unwrap_or_default());
        }
        let mut names: Vec<String> = own.into_iter().flatten().filter(|n| !is_wrapping(n)).collect();
        names.sort_unstable();
        names.dedup();
        names.into_iter().for_each(|n| put(&mut self.within, n));
    }

    /// The part of the time (0 to 1) that went to the server's work.
    pub fn server_part(&self) -> f64 {
        self.part(self.server.values().sum())
    }

    pub fn part(&self, beats: u64) -> f64 {
        beats as f64 / self.beats.max(1) as f64
    }

    /// The most first, and which of them it was: (name, part of the time).
    pub fn most(&self, of: &HashMap<String, u64>) -> Vec<(String, f64)> {
        let mut all: Vec<(&String, u64)> = of.iter().map(|(n, b)| (n, *b)).collect();
        all.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        all.into_iter().map(|(n, b)| (n.clone(), self.part(b))).collect()
    }
}

impl Look {
    /// The plugin is called.
    pub fn begins(&mut self) {
        self.seen = self.clock.now();
        self.asked = self.seen;
        self.deep = 0;
        self.now.clear();
    }

    fn sight(self, ticks: u32) -> Sight {
        let callers = self.callers.get().map_or(&[][..], |c| c);
        let longest = self.longest.map(|(what, took, places)| (what, took, Box::new(Sight::of(&places, callers))));
        Sight { times: self.times, ticks, longest, ..Sight::of(&self.places, callers) }
    }

    /// The call is over.
    pub fn ends(&mut self, what: For, took: Duration) {
        crate::plugin::times::put(&mut self.times, what, Spent { calls: 1, time: took, longest: took });
        for (place, beats) in &self.now {
            match self.places.get_mut(place) {
                Some(all) => *all += beats,
                None => _ = self.places.insert(place.clone(), *beats),
            }
        }
        if self.longest.as_ref().is_none_or(|l| l.1 < took) {
            self.longest = Some((what, took, std::mem::take(&mut self.now)));
        }
    }
}

/// The plugin is stopped by a beat of the clock.
pub fn stopped(s: &mut StoreHookState<'_, State>) {
    // (To stop is a call of the server too.)
    let served = s.data().look.as_ref().is_some_and(|l| l.deep > 1);
    note(s, served);
}

/// Note where the plugin is if the clock has beaten since the last time.
fn note(s: &mut StoreHookState<'_, State>, served: bool) {
    let Some(l) = &s.data().look else { return };
    let (now, seen) = (l.clock.now(), l.seen);
    if now == seen {
        return;
    }
    let trace = WasmBacktrace::force_capture(&*s);
    let place = |f: &wasmtime::FrameInfo| match f.func_name() {
        Some(n) => Place::Named(n.into()),
        None => Place::Numbered(f.func_index(), f.module().functions().len() as u32),
    };
    let places = trace.frames().iter().map(place).collect();
    if let Some(l) = &mut s.data_mut().look {
        *l.now.entry((served, places)).or_default() += now - seen;
        // Looking takes time too, which is nobody's.
        l.seen = l.clock.now();
        l.asked = l.seen;
    }
}

/// The plugin asks something of the server, or has its answer.
fn passing(mut s: StoreHookState<'_, State>, way: CallHook) -> wasmtime::Result<()> {
    let Some(l) = &mut s.data_mut().look else { return Ok(()) };
    match way {
        CallHook::CallingHost => {
            l.asked = l.clock.now();
            l.deep += 1;
        }
        CallHook::ReturningFromHost => {
            l.deep = l.deep.saturating_sub(1);
            // (A beat before it asked is not the server's: the plugin is stopped for it soon.)
            if l.clock.now() != l.asked {
                note(&mut s, true);
            }
        }
        _ => {}
    }
    Ok(())
}

impl Runtime {
    /// Begin to look at a plugin closely. An error when there is nothing to see.
    pub fn look_closely(&mut self, id: &str) -> Result<(), String> {
        let from = self.ticked;
        let Some(mut p) = self.plugins.iter_mut().find(|p| p.info.id == id) else { return Err(format!("There is no plugin {id}")) };
        if !p.enabled || p.failed {
            return Err(format!("{id} does not run"));
        }
        if p.store.data().look.is_some() {
            return Err(format!("Somebody is looking at {id} already"));
        }
        let callers = Arc::new(OnceLock::new());
        let first = {
            let folder = p.store.data().pool.as_ref().map(|(_, maker)| maker.folder.clone()).unwrap_or_default();
            let (file, callers) = (folder.join(&p.file), callers.clone());
            move || {
                // (One in Java has them once it is made a component.)
                let plugin = crate::files::read(&file).ok().and_then(|f| super::super::modules::component(f).ok());
                let _ = callers.set(plugin.and_then(|p| self::callers(&p).ok()).unwrap_or_default());
            }
        };
        let clock = Clock::start(p.store.engine(), first);
        p.store.call_hook(passing);
        p.store.data_mut().look = Some(Box::new(Look {
            clock,
            seen: 0,
            asked: 0,
            deep: 0,
            from,
            times: Vec::new(),
            now: Places::new(),
            places: Places::new(),
            longest: None,
            callers,
        }));
        Ok(())
    }

    /// End a look, and what came of it. None when the plugin is gone, or was started anew.
    pub fn looked(&mut self, id: &str) -> Option<Sight> {
        let mut p = self.plugins.iter_mut().find(|p| p.info.id == id)?;
        let look = p.store.data_mut().look.take()?;
        let ticks = (self.ticked - look.from) as u32;
        Some(look.sight(ticks))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn functions_have_the_names_authors_know() {
        let asked = |n: &str| asked_of_server(n).unwrap_or_default();
        assert_eq!(asked("indirect-flint:plugin/server@0.127.0-read-chunk"), "read_chunk");
        assert_eq!(asked("indirect-wasi:filesystem/types@0.2.6-[method]descriptor.write"), "types descriptor.write");
        assert_eq!(asked("_ZN4maps4scan5Chunk6column17h0123456789abcdefE"), "");
        assert_eq!(own_name("_ZN4maps4scan5Chunk6column17h0123456789abcdefE"), "maps::scan::Chunk::column");
        assert_eq!(own_name("shop.Shop::open"), "shop.Shop::open");
    }

    #[test]
    fn files_tell_what_is_asked_of_the_server() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/plugin-sdk/target/wasm32-wasip2/release/misbehave.wasm");
        let Ok(plugin) = std::fs::read(file) else { return };
        let all: Vec<_> = callers(&plugin).unwrap().iter().map(|n| asked_of_server(n).unwrap()).collect();
        assert!(all.len() > 50 && ["run_quietly", "reply", "db_query"].iter().all(|n| all.contains(&n.to_string())), "{all:?}");
        assert!(callers(b"nothing").is_err());
    }

    #[test]
    fn beats_are_put_where_they_belong() {
        let mut f = Sight::default();
        const READ: &str = "indirect-flint:plugin/server@0.127.0-read-chunk";
        let mut add = |beats, served, stack: &[&'static str]| f.add(beats, served, stack.iter().map(|n| Some(*n).filter(|n| !n.is_empty())));
        add(6, false, &["a::column", "a::draw", "flint_plugin::x", "a::on_timer"]);
        // Asked by `a::draw`, and while the plugin finds room for the answer.
        add(1, true, &[READ, "a::draw", "a::on_timer"]);
        add(1, false, &["cabi_realloc", READ, "a::draw", "a::on_timer"]);
        // Something small, and a function without a name.
        const LOADED: &str = "_ZN12flint_plugin8bindings5flint6plugin6server9is_loaded17h0123456789abcdefE";
        add(1, true, &[LOADED, "a::on_timer"]);
        add(1, true, &["a::on_timer"]);
        add(1, false, &["", "a::on_timer"]);
        assert!(f.named && f.beats == 11);
        let most = |of: &HashMap<String, u64>| f.most(of).into_iter().map(|(n, p)| (n, (p * 11.0).round() as u32)).collect::<Vec<_>>();
        let said = |all: &[(&str, u32)]| all.iter().map(|(n, p)| (n.to_string(), *p)).collect::<Vec<_>>();
        assert_eq!(most(&f.server), said(&[("read_chunk", 2), ("", 1), ("is_loaded", 1)]));
        assert_eq!(most(&f.own), said(&[("a::column", 6), ("", 1)]));
        assert_eq!(most(&f.within), said(&[("a::on_timer", 11), ("a::draw", 8), ("a::column", 6)]));
        assert_eq!((f.server_part() * 11.0).round(), 4.0);
    }
}
