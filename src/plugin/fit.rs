//! How the plugins in the folder go together: which of them can run, in which order they
//! start, and who is asked first about what happens in the game. Nobody sets a load order:
//! each plugin says what it needs, what it does not go with and when it wants to be asked
//! (its `info`), and the rest follows from all of them together.
//!
//! A plugin that cannot run is held back and the reason is kept, in words that say what to
//! do about it; every other plugin runs. The result depends on the plugins alone, never on
//! file names or the order of a folder.

use super::{Asked, PluginInfo};
use semver::{Comparator, Op, Prerelease, Version, VersionReq};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

/// A plugin file that can be loaded.
pub struct Found {
    /// The file's name in the plugins folder.
    pub file: String,
    pub modified: Option<SystemTime>,
    /// The version of the plugin API it was built for, when that is an older one.
    pub older: Option<String>,
    pub info: PluginInfo,
    /// What it may ask for beyond the game itself. None: its file does not tell.
    pub wants: Option<super::powers::Powers>,
    /// How heavy its author says it is, from 1 to 10.
    pub impact: Option<u8>,
}

/// Why a plugin that could be loaded does not run.
#[derive(Clone, Debug, PartialEq)]
pub enum Held {
    /// Another file has a newer version of it, or the same one: this one is not used at all.
    Copy(String),
    /// The owner switched it off (`/plugins off`).
    Off,
    /// It cannot run as things are.
    Unfit(String),
}

/// What to do with the plugins that were found, by their places in that list.
#[derive(Debug, Default)]
pub struct Plan {
    /// The ones that run, in the order they start: whatever a plugin needs comes before it.
    pub start: Vec<usize>,
    /// The same ones, in the order they are asked about events.
    pub asked: Vec<usize>,
    pub held: BTreeMap<usize, Held>,
    /// What the owner may want to know, though everything runs.
    pub notes: Vec<String>,
}

/// A version as its plugin writes it, read as a semantic version: `1.2`, `v2` and
/// `1.2.0-beta` are fine too.
pub fn version(s: &str) -> Option<Version> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let end = s.find(['-', '+']).unwrap_or(s.len());
    let (numbers, rest) = s.split_at(end);
    let missing = 2usize.checked_sub(numbers.matches('.').count())?;
    Version::parse(&format!("{numbers}{}{rest}", ".0".repeat(missing))).ok()
}

/// The versions a plugin asks for: `1.2` (that or newer, up to the next one that may break
/// things), `>=1.2, <3`, `*`.
pub fn versions(s: &str) -> Result<VersionReq, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(VersionReq::STAR);
    }
    VersionReq::parse(s).map_err(|e| format!("\"{s}\" does not name versions: {e}"))
}

/// Whether a plugin's version is among these. A version nobody can read is, since nothing
/// speaks against it, and a beta counts as the version it leads up to.
fn matches(asked: &VersionReq, have: &str) -> bool {
    version(have).is_none_or(|v| asked.matches(&Version { pre: Prerelease::EMPTY, ..v }))
}

/// Versions in words: ` 1.2 or newer (before 2)`. Empty when any will do.
fn said(asked: &VersionReq) -> String {
    let short = |c: &Comparator| [Some(c.major), c.minor, c.patch].into_iter().map_while(|n| n.map(|n| n.to_string())).collect::<Vec<_>>().join(".");
    match asked.comparators.as_slice() {
        [] => String::new(),
        [c] if c.op == Op::Caret && c.major > 0 => format!(" {} or newer (before {})", short(c), c.major + 1),
        [c] if c.op == Op::Caret && c.minor.is_some_and(|m| m > 0) => format!(" {} or newer (before 0.{})", short(c), c.minor.unwrap_or(0) + 1),
        [c] if c.op == Op::GreaterEq => format!(" {} or newer", short(c)),
        [c] if c.op == Op::Less => format!(" older than {}", short(c)),
        [c] if c.op == Op::Exact => format!(" {}", short(c)),
        _ => format!(" {asked}"),
    }
}

/// How a file may be named for a plugin: `gems.wasm`, `gems-1.2.wasm`, `gems_v2.wasm`.
fn may_be(file: &str, id: &str) -> bool {
    let plain = |s: &str| s.to_ascii_lowercase().replace('_', "-");
    let (file, id) = (plain(file), plain(id));
    file.strip_prefix(&id).is_some_and(|rest| {
        rest.starts_with('.') || rest.strip_prefix('-').is_some_and(|r| r.trim_start_matches('v').starts_with(|c: char| c.is_ascii_digit()))
    })
}

struct Fit<'a> {
    found: &'a [Found],
    /// Files that cannot be loaded, and why.
    broken: &'a [(String, String)],
    /// Those that run as far as we know, by id.
    runs: BTreeMap<&'a str, usize>,
    held: BTreeMap<usize, Held>,
}

impl Fit<'_> {
    /// Who can stand for a name in `needs`: the plugin with that id, else those that offer
    /// it, by id.
    fn who(&self, name: &str) -> Vec<usize> {
        match self.runs.get(name) {
            Some(&i) => vec![i],
            None => self.runs.values().copied().filter(|&i| self.found[i].info.offers.iter().any(|o| o == name)).collect(),
        }
    }

    /// Why nothing that runs is what a plugin needs, or None when something is.
    fn lacks(&self, name: &str, asked: &VersionReq) -> Option<String> {
        let who = self.who(name);
        if who.iter().any(|&i| matches(asked, &self.found[i].info.version)) {
            return None;
        }
        let want = format!("it needs {name}{}", said(asked));
        if let Some(&i) = who.first() {
            let has = &self.found[i].info;
            return Some(format!("{want}, and {} {} is here. Get another version of {}", has.id, has.version, has.id));
        }
        // Not running. Is it here at all?
        let here = |i: &usize| self.found[*i].info.id == name || self.found[*i].info.offers.iter().any(|o| o == name);
        if let Some((&i, why)) = self.held.iter().find(|(i, h)| here(i) && !matches!(h, Held::Copy(_))) {
            let id = &self.found[i].info.id;
            return Some(match why {
                Held::Off => format!("{want}, and {id} is switched off. Switch it on with /plugins on {id}"),
                Held::Unfit(why) => format!("{want}, and {id} does not run itself: {why}"),
                Held::Copy(_) => unreachable!("left out above"),
            });
        }
        if let Some((file, why)) = self.broken.iter().find(|(f, _)| may_be(f, name)) {
            return Some(format!("{want}, and {file} cannot be loaded: {why}"));
        }
        Some(format!("{want}. Put it into the plugins folder"))
    }

    fn hold(&mut self, i: usize, why: Held) {
        self.runs.remove(self.found[i].info.id.as_str());
        self.held.insert(i, why);
    }
}

/// Work out how the plugins go together. `broken`: the files that are no use, with the
/// reasons. `off`: the ids of plugins the owner switched off.
pub fn plan(found: &[Found], broken: &[(String, String)], off: &BTreeSet<String>) -> Plan {
    let mut fit = Fit { found, broken, runs: BTreeMap::new(), held: BTreeMap::new() };
    let mut notes = Vec::new();

    // Of several files with one plugin the newest version runs.
    let mut by_id: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, f) in found.iter().enumerate() {
        by_id.entry(&f.info.id).or_default().push(i);
    }
    for (id, mut files) in by_id {
        files.sort_by_key(|&i| Reverse((version(&found[i].info.version), found[i].modified, Reverse(&found[i].file))));
        let best = files[0];
        fit.runs.insert(id, best);
        for &i in &files[1..] {
            let (older, newer) = (&found[i], &found[best]);
            let than = if older.info.version == newer.info.version { "the same version" } else { "an older version" };
            let mut why =
                format!("it is {than} of {id} ({}) as {} ({}), which is the one in use. You can delete it", older.info.version, newer.file, newer.info.version);
            if super::addons::is_one(older.file.as_ref()) {
                // (Many add-ons call their things `custom:...`.)
                why += &format!(". Or, if it is another add-on, give it a name of its own: rename the file to another_name={}", older.file);
            }
            fit.held.insert(i, Held::Copy(why));
        }
    }
    let all: Vec<usize> = fit.runs.values().copied().collect();
    for &i in &all {
        if off.contains(&found[i].info.id) {
            fit.hold(i, Held::Off);
        }
    }

    // What a plugin asks for in a way nobody can read is its author's mistake: it does not
    // count, and is said.
    let asked_for = |i: usize, name: &str, given: &str, notes: &mut Vec<String>| match versions(given) {
        Ok(v) => v,
        Err(e) => {
            notes.push(format!("{} says which versions of {name} it goes with, but {e}: any will do", found[i].info.id));
            VersionReq::STAR
        }
    };
    let needs: BTreeMap<usize, Vec<(&str, VersionReq, bool)>> = all
        .iter()
        .map(|&i| (i, found[i].info.needs.iter().map(|n| (n.id.as_str(), asked_for(i, &n.id, &n.versions, &mut notes), n.optional)).collect()))
        .collect();
    let clashes: BTreeMap<usize, Vec<(&str, VersionReq, &str)>> = all
        .iter()
        .map(|&i| (i, found[i].info.clashes.iter().map(|c| (c.id.as_str(), asked_for(i, &c.id, &c.versions, &mut notes), c.why.as_str())).collect()))
        .collect();

    // Hold back what cannot run, and then what needed that, until nothing changes.
    loop {
        let running: Vec<usize> = fit.runs.values().copied().collect();
        let lacking = running.iter().find_map(|i| {
            let why = needs[i].iter().filter(|(.., optional)| !optional).find_map(|(name, v, _)| fit.lacks(name, v))?;
            Some((*i, why))
        });
        if let Some((i, why)) = lacking {
            fit.hold(i, Held::Unfit(why));
            continue;
        }
        // The one that says it does not go with the other stays back: the other knows
        // nothing of it and may be needed by more.
        let clash = running.iter().find_map(|&i| {
            clashes[&i].iter().find_map(|(name, v, why)| {
                let other = fit.who(name).into_iter().find(|&o| o != i && matches(v, &found[o].info.version))?;
                let other = &found[other].info.id;
                let because = if why.trim().is_empty() { String::new() } else { format!(" ({})", why.trim()) };
                Some((i, format!("it does not run beside {other}{because}. To use it instead, switch the other off with /plugins off {other}")))
            })
        });
        match clash {
            Some((i, why)) => fit.hold(i, Held::Unfit(why)),
            None => break,
        }
    }

    // Everything a plugin needs, or can use, starts before it.
    let mut before: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    let mut must: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (&id, &i) in &fit.runs {
        let (all, hard) = (before.entry(i).or_default(), must.entry(i).or_default());
        for (name, v, optional) in &needs[&i] {
            let who: Vec<usize> = fit.who(name).into_iter().filter(|&o| o != i).collect();
            all.extend(&who);
            if !optional {
                hard.extend(&who);
            } else if let Some(o) = who.first().map(|&o| &found[o].info)
                && !who.iter().any(|&o| matches(v, &found[o].info.version))
            {
                notes.push(format!("{id} works together with {name}{}, and {} {} is here: they may not understand each other", said(v), o.id, o.version));
            }
        }
    }
    let mut left: BTreeMap<&str, usize> = fit.runs.clone();
    let mut start = Vec::with_capacity(left.len());
    while !left.is_empty() {
        let waits = |i: &usize, on: &BTreeMap<usize, BTreeSet<usize>>| on[i].iter().any(|o| left.values().any(|l| l == o));
        // Plugins that need each other in a ring start by name; one that can do without
        // the others goes first.
        let next = left.iter().find(|(_, i)| !waits(i, &before)).or_else(|| left.iter().find(|(_, i)| !waits(i, &must))).or_else(|| left.iter().next());
        let Some((&id, &i)) = next else { break };
        if waits(&i, &must) {
            notes.push(format!("{id} and what it needs need each other: {id} starts first"));
        }
        left.remove(id);
        start.push(i);
    }
    let mut asked = start.clone();
    asked.sort_by_key(|&i| match found[i].info.asked {
        Asked::First => 0,
        Asked::Normally => 1,
        Asked::Last => 2,
    });
    Plan { start, asked, held: fit.held, notes }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::{PluginClash, PluginNeed};

    fn found(file: &str, version: &str, more: impl FnOnce(&mut PluginInfo)) -> Found {
        let id = file.split(['.', '-']).next().unwrap().to_string();
        let mut info = PluginInfo {
            name: id.clone(),
            id,
            version: version.into(),
            description: String::new(),
            authors: vec![],
            needs: vec![],
            clashes: vec![],
            offers: vec![],
            asked: Asked::Normally,
            updates: String::new(),
            settings: Vec::new(),
        };
        more(&mut info);
        Found { file: file.into(), modified: None, older: None, info, wants: None, impact: None }
    }

    fn need(id: &str, versions: &str) -> PluginNeed {
        PluginNeed { id: id.into(), versions: versions.into(), optional: false }
    }

    fn can_use(id: &str, versions: &str) -> PluginNeed {
        PluginNeed { optional: true, ..need(id, versions) }
    }

    /// The ids in start order, and what is said about the ones held back.
    fn told(found: &[Found], broken: &[(String, String)], off: &[&str]) -> (Vec<String>, BTreeMap<String, String>, Plan) {
        let p = plan(found, broken, &off.iter().map(|s| s.to_string()).collect());
        let ids = p.start.iter().map(|&i| found[i].info.id.clone()).collect();
        let held = p
            .held
            .iter()
            .map(|(&i, h)| {
                let why = match h {
                    Held::Copy(w) | Held::Unfit(w) => w.clone(),
                    Held::Off => "off".into(),
                };
                (found[i].file.clone(), why)
            })
            .collect();
        (ids, held, p)
    }

    #[test]
    fn versions_as_people_write_them() {
        assert_eq!(version("1.2"), Version::parse("1.2.0").ok());
        assert_eq!(version("v2"), Version::parse("2.0.0").ok());
        assert_eq!(version("1.2-beta.3"), Version::parse("1.2.0-beta.3").ok());
        assert!(version("today").is_none() && version("1.2.3.4").is_none());
        let fits = |asked: &str, have: &str| matches(&versions(asked).unwrap(), have);
        assert!(fits("1.2", "1.9") && !fits("1.2", "1.1.9") && !fits("1.2", "2.0"));
        assert!(fits("0.3", "0.3.7") && !fits("0.3", "0.4"));
        assert!(fits(">=1.2, <3", "2.5") && fits("*", "0.0.1") && fits("", "9"));
        // A beta counts as its version, and a version nobody can read as any.
        assert!(fits("1.2", "1.2.0-beta") && fits("1.2", "today"));
        let words = |s: &str| said(&versions(s).unwrap());
        assert_eq!([words("1.2"), words("0.3"), words(">=2"), words("*")], [" 1.2 or newer (before 2)", " 0.3 or newer (before 0.4)", " 2 or newer", ""]);
    }

    #[test]
    fn plugins_start_after_what_they_need_whatever_their_files_are_called() {
        let list = [
            found("a.wasm", "1.0", |i| i.needs = vec![need("z", "1"), can_use("m", "*")]),
            found("m.wasm", "1.0", |i| i.needs = vec![can_use("nobody", "*")]),
            found("k.wasm", "1.0", |_| ()),
            found("z.wasm", "1.4", |_| ()),
        ];
        let (ids, held, p) = told(&list, &[], &[]);
        assert_eq!(ids, ["k", "m", "z", "a"]);
        assert!(held.is_empty() && p.notes.is_empty(), "{:?}", p.notes);
        // Any other order in the folder gives the same.
        let turned: Vec<Found> = list.into_iter().rev().collect();
        assert_eq!(told(&turned, &[], &[]).0, ["k", "m", "z", "a"]);
    }

    #[test]
    fn who_is_asked_first_does_not_change_who_starts_first() {
        let list = [
            found("claims.wasm", "1", |i| (i.asked, i.needs) = (Asked::First, vec![need("store", "*")])),
            found("audit.wasm", "1", |i| i.asked = Asked::Last),
            found("store.wasm", "1", |_| ()),
        ];
        let (ids, _, p) = told(&list, &[], &[]);
        assert_eq!(ids, ["audit", "store", "claims"]);
        assert_eq!(p.asked.iter().map(|&i| list[i].info.id.as_str()).collect::<Vec<_>>(), ["claims", "store", "audit"]);
    }

    #[test]
    fn what_is_missing_is_said_and_the_rest_runs() {
        let list = [
            found("trains.wasm", "1", |i| i.needs = vec![need("create", "2")]),
            found("create.wasm", "2.1", |i| i.needs = vec![need("physics", ">=0.5")]),
            found("shop.wasm", "1", |i| i.needs = vec![need("bank", "2")]),
            found("bank.wasm", "1.3", |_| ()),
            found("arcade.wasm", "1", |i| i.needs = vec![need("scores", "*")]),
            found("chat.wasm", "1", |i| i.needs = vec![need("names", "*")]),
            found("names.wasm", "1", |_| ()),
        ];
        let broken = [("scores-1.2.wasm".to_string(), "built for Flint plugin API 0.36.0, but this server has 0.38.0".to_string())];
        let (ids, held, _) = told(&list, &broken, &["names"]);
        assert_eq!(ids, ["bank"]);
        assert_eq!(held["create.wasm"], "it needs physics 0.5 or newer. Put it into the plugins folder");
        assert_eq!(
            held["trains.wasm"],
            "it needs create 2 or newer (before 3), and create does not run itself: it needs physics 0.5 or newer. Put it into the plugins folder"
        );
        assert_eq!(held["shop.wasm"], "it needs bank 2 or newer (before 3), and bank 1.3 is here. Get another version of bank");
        assert_eq!(held["arcade.wasm"], "it needs scores, and scores-1.2.wasm cannot be loaded: built for Flint plugin API 0.36.0, but this server has 0.38.0");
        assert_eq!(held["chat.wasm"], "it needs names, and names is switched off. Switch it on with /plugins on names");
        assert_eq!(held["names.wasm"], "off");
    }

    #[test]
    fn the_newest_of_several_copies_runs() {
        let list = [found("gems-1.9.wasm", "1.9", |_| ()), found("gems.wasm", "1.10", |_| ()), found("gems-old.wasm", "1.10.0-beta", |_| ())];
        let (ids, held, p) = told(&list, &[], &[]);
        assert_eq!((ids.len(), p.start[0]), (1, 1));
        assert_eq!(held["gems-1.9.wasm"], "it is an older version of gems (1.9) as gems.wasm (1.10), which is the one in use. You can delete it");
        assert!(held.contains_key("gems-old.wasm"));
        let two = [found("gems.mcaddon", "2", |_| ()), found("gems-b.mcaddon", "1", |_| ())];
        assert!(told(&two, &[], &[]).1["gems-b.mcaddon"].ends_with("rename the file to another_name=gems-b.mcaddon"));
        // The same version twice: the file that was written last.
        let at = |s| Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s));
        let twice = [Found { modified: at(5), ..found("gems.wasm", "1", |_| ()) }, Found { modified: at(9), ..found("gems-new.wasm", "1", |_| ()) }];
        assert_eq!(plan(&twice, &[], &BTreeSet::new()).start, [1]);
    }

    #[test]
    fn names_that_several_plugins_can_stand_for() {
        let bank = || found("bank.wasm", "3", |i| i.offers = vec!["economy".into()]);
        let shop = || found("shop.wasm", "1", |i| i.needs = vec![need("economy", "*")]);
        assert_eq!(told(&[shop(), bank()], &[], &[]).0, ["bank", "shop"]);
        let (ids, held, _) = told(&[shop(), bank()], &[], &["bank"]);
        assert!(ids.is_empty());
        assert_eq!(held["shop.wasm"], "it needs economy, and bank is switched off. Switch it on with /plugins on bank");
        assert_eq!(told(&[shop()], &[], &[]).1["shop.wasm"], "it needs economy. Put it into the plugins folder");
    }

    #[test]
    fn plugins_that_do_not_go_together() {
        let not_with = |id: &str, versions: &str| PluginClash { id: id.into(), versions: versions.into(), why: "both guard the same land".into() };
        let list = [found("claims.wasm", "2", |i| i.clashes = vec![not_with("plots", "<2")]), found("plots.wasm", "1.8", |_| ())];
        let (ids, held, _) = told(&list, &[], &[]);
        assert_eq!(ids, ["plots"]);
        assert_eq!(
            held["claims.wasm"],
            "it does not run beside plots (both guard the same land). To use it instead, switch the other off with /plugins off plots"
        );
        assert_eq!(told(&list, &[], &["plots"]).0, ["claims"]);
        let newer = [found("claims.wasm", "2", |i| i.clashes = vec![not_with("plots", "<2")]), found("plots.wasm", "2.0", |_| ())];
        assert_eq!(told(&newer, &[], &[]).0, ["claims", "plots"]);
    }

    #[test]
    fn rings_and_mistakes_stop_nobody() {
        let list = [
            found("a.wasm", "1", |i| i.needs = vec![need("b", "*")]),
            found("b.wasm", "1", |i| i.needs = vec![need("a", "*")]),
            found("c.wasm", "1", |i| i.needs = vec![can_use("d", "2"), need("c", "*")]),
            found("d.wasm", "1", |i| i.needs = vec![need("c", "about 1")]),
        ];
        let (ids, held, p) = told(&list, &[], &[]);
        assert_eq!(ids, ["c", "d", "a", "b"]);
        assert!(held.is_empty(), "{held:?}");
        assert_eq!(p.notes.len(), 3, "{:?}", p.notes);
        assert!(p.notes[0].starts_with("d says which versions of c it goes with, but \"about 1\" does not name versions"), "{:?}", p.notes);
        assert_eq!(p.notes[1], "c works together with d 2 or newer (before 3), and d 1 is here: they may not understand each other");
        assert_eq!(p.notes[2], "a and what it needs need each other: a starts first");
    }
}
