//! The plugins in the folder take the place of those that run: all of them, or only those that
//! have changed and those that need them, while the others go on as if nothing happened.

use super::*;
use crate::game::plugin_packs::{self, Fits};
use crate::plugin::{Again, AskedBy, Fresh, PluginEnd, Renewal};
use std::collections::BTreeSet;

/// So many plugins are named in one breath.
const NAMED: usize = 8;

impl Sim {
    /// Put plugins that were made ready in the place of the ones there are (the end of
    /// `/plugins reload`), and tell the player who asked for it and the log. Nobody asked
    /// when a file changed by itself: the owners who are here hear of it then.
    pub(super) fn reload_plugins(&mut self, mut made: Option<Fresh>, by: AskedBy, again: &Again) {
        if let Again::Only(these) = again {
            return self.let_return(made, these);
        }
        self.plugins.returns = Default::default();
        let ask: Vec<i32> = match by {
            AskedBy::Player(id) => vec![id],
            AskedBy::Console => Vec::new(),
            AskedBy::Folder => self.players.all_ids().copied().filter(|id| self.level_of(*id) >= 4).collect(),
        };
        let tell = |s: &mut Sim, what: String| ask.iter().for_each(|id| s.tell_who_asked(AskedBy::Player(*id), what.clone()));
        let restart = made.as_ref().is_some_and(|m| m.restart);
        // (They are there when the first of the new plugins runs.)
        let packs = plugin_packs::fit(made.as_mut().map(|m| std::mem::take(&mut m.packs)).unwrap_or_default());
        let wait = data_packs_wait(&packs);
        let read = self.put_plugin_packs(packs);
        let some = match (&made, self.plugins.runtime()) {
            (Some(made), Some(rt)) if *again != Again::All => Some(rt.renewal(&made.rt, again)),
            _ => None,
        };
        let said = match (made, some) {
            (Some(made), Some(which)) => {
                self.renew_some(made, &which);
                told(&which, true)
            }
            (made, _) => {
                self.renew_all(made);
                let n = self.plugins.list().iter().filter(|(.., runs)| *runs).count();
                format!("Reloaded {n} plugin(s)")
            }
        };
        if restart {
            // What plugins add to the game is fixed when the server starts.
            let note = "What plugins add to the game (items, blocks, sounds, recipes, loot, ores, land) has changed: restart the server to apply that. Until then it keeps what it started with";
            log::warn!("{note}");
            tell(self, format!("§e{note}"));
        }
        if let Some(wait) = wait {
            log::warn!("{wait}");
            tell(self, format!("§e{wait}"));
        }
        if read == Some(false) {
            tell(self, "§cThe data packs cannot be read (the log says why): what they said before still counts".into());
        }
        if read.is_some() {
            self.plugin_packs_left_out();
        }
        self.plugins_renewed(read.is_some());
        log::info!("{said}");
        tell(self, format!("§a{said}"));
        for t in self.plugins.troubles() {
            tell(self, format!("§c{t}"));
        }
        self.menu_done(by);
    }

    /// Plugins that stopped by themselves start again. Nothing else changes, whatever is in the folder by now:
    /// nobody has asked for that yet.
    fn let_return(&mut self, made: Option<Fresh>, these: &BTreeSet<String>) {
        let names = these.iter().cloned().collect::<Vec<_>>().join(", ");
        let cannot = match (&made, self.plugins.runtime()) {
            (Some(made), Some(rt)) => rt.cannot_return(&made.rt, these),
            _ => Some("there are no plugins in the folder any more".into()),
        };
        let said = match (made, self.plugins.runtime(), cannot) {
            (Some(mut made), Some(rt), None) => {
                let mut which = rt.renewal(&made.rt, &Again::Only(these.clone()));
                made.rt.leave_out_others(rt);
                self.renew_some(made, &which);
                self.plugins_renewed(false);
                // (Others that do not run are not worth a word here.)
                let run: BTreeSet<String> = self.plugins.runtime().iter().flat_map(|r| r.standings()).filter(|p| p.runs).map(|p| p.info.id).collect();
                which.stay.retain(|id| run.contains(id));
                format!("§eAfter it had stopped by itself: {}", told(&which, true))
            }
            (.., why) => format!("§c{names} does not start again by itself: {}. /plugins reload says and does what is new", why.unwrap_or_default()),
        };
        self.tell_who_asked(AskedBy::Console, said.clone());
        self.tell_plugin_owners(&said);
    }

    /// Other plugins run now: the game hears what it has to know of them, and they what there is.
    fn plugins_renewed(&mut self, packs_read: bool) {
        if std::mem::take(&mut self.plugins.commands_changed) || packs_read {
            self.plugin_commands_changed();
        }
        // To a plugin that just started, every chunk in play is new. (Those that went on may hear
        // of what is in them once more, as they do when a chunk comes back.)
        let back = self.place();
        for dim in self.open_levels() {
            self.enter(dim);
            let chunks = self.mobs.chunks_in_play();
            self.plugin_contents_found(chunks.into_iter());
        }
        self.go_back(back);
    }

    /// The plugins bring these data pack files now: they are read as `/reload` does it. None: there is nothing new in
    /// them. False: something cannot be read, and what there was still counts.
    fn put_plugin_packs(&mut self, Fits { packs, differ, .. }: Fits) -> Option<bool> {
        if !plugin_packs::settled() {
            return None;
        }
        let before = plugin_packs::put(packs);
        if !differ {
            return None;
        }
        let new: Vec<String> = plugin_packs::get().iter().filter(|p| !before.contains(p)).map(|p| p.id.clone()).collect();
        let recipes = crate::game::recipe::recipes();
        self.cmd.fns.commands_come();
        let read = self.cmd.fns.reload_new(None, &new);
        if read {
            self.packs_reloaded(recipes);
        } else {
            plugin_packs::put(before);
        }
        Some(read)
    }

    /// `/reload` has read these packs of plugins again.
    pub(super) fn plugin_packs_told(&mut self, changed: &[String]) {
        if changed.is_empty() {
            return;
        }
        let names: Vec<&str> = changed.iter().map(|id| &id[plugin_packs::PREFIX.len()..]).collect();
        log::info!("Read again in the plugins folder: the data pack(s) of {}", names.join(", "));
        plugin_packs::tell_waits("until then it is as it was");
        self.plugin_packs_left_out();
    }

    /// The owner hears whose data packs do not count.
    fn plugin_packs_left_out(&mut self) {
        let told = self.cmd.fns.plugins_left_out();
        self.with_plugins(|rt, _| rt.packs_left_out(told));
    }

    fn renew_all(&mut self, made: Option<Fresh>) {
        self.stop_plugins(&[]);
        let rt = made.map(|Fresh { mut rt, took, .. }| {
            rt.begin(&self.plugin_settings, took);
            if let Some(old) = self.plugins.runtime() {
                rt.take_over_from(old);
            }
            rt
        });
        self.plugins.replace(None);
        self.plugins.replace(rt);
        self.with_plugins(|rt, h| rt.enable_all(h));
    }

    /// The same for some of them.
    fn renew_some(&mut self, made: Fresh, which: &Renewal) {
        let stay: &BTreeSet<String> = &which.stay;
        self.with_plugins(|rt, h| rt.disable_some(h, |id| !stay.contains(id)));
        for id in which.stops.keys() {
            self.plugin_gone(id);
        }
        self.plugin_worlds_go(&[]);
        self.plugins.renew(made.rt, stay);
        // Those that go on let go of what they had to do with these, before they may be back.
        for (id, why) in &which.stops {
            self.plugin_stopped(id, *why);
        }
        if let Some(rt) = self.plugins.runtime() {
            rt.begin(&self.plugin_settings, made.took);
        }
        self.with_plugins(|rt, h| rt.enable_all(h));
    }

    /// Tell the plugins that run that another one has stopped.
    pub(super) fn plugin_stopped(&mut self, id: &str, why: PluginEnd) {
        self.with_plugins(|rt, h| rt.on_plugin_stop(h, id, why));
    }
}

/// The owner is told which data packs count from the next start of the server on, and why.
pub(super) fn data_packs_wait(packs: &Fits) -> Option<String> {
    let of = |(id, what): &(String, BTreeSet<&str>)| format!("{id} ({})", what.iter().copied().collect::<Vec<_>>().join(", "));
    let mut all: Vec<String> = packs.wait.iter().take(NAMED).map(of).collect();
    if packs.wait.len() > NAMED {
        all.push(format!("{} others", packs.wait.len() - NAMED));
    }
    let what = "count from the next start of the server on, for they have files that are only read then";
    (!all.is_empty()).then(|| format!("These data packs {what}: {}", all.join(", ")))
}

/// What such a reload did (`done`) or would do, in words.
pub(super) fn told(r: &Renewal, done: bool) -> String {
    let way = |did, does| if done { did } else { does };
    let others = |n: usize| if n == 1 { "1 other".to_string() } else { format!("{n} others") };
    let list = |ids: Vec<&String>| {
        let one = |id: &&String| match r.along.get(*id) {
            Some(of) => format!("{id} (it uses {of})"),
            None => id.to_string(),
        };
        let mut named: Vec<String> = ids.iter().take(NAMED).map(one).collect();
        if ids.len() > NAMED {
            named.push(others(ids.len() - NAMED));
        }
        let last = named.pop().unwrap_or_default();
        if named.is_empty() { last } else { format!("{} and {last}", named.join(", ")) }
    };
    let (again, new): (Vec<_>, Vec<_>) = r.starts.iter().partition(|id| r.stops.contains_key(*id));
    let mut gone: Vec<_> = r.stops.iter().filter(|(_, why)| **why == PluginEnd::Gone).map(|(id, _)| id).collect();
    gone.sort_by_key(|id| r.along.contains_key(*id));
    let mut said: Vec<String> = [(way("Started", "start"), new), (way("Restarted", "restart"), again), (way("Stopped", "stop"), gone)]
        .into_iter()
        .filter(|(_, ids)| !ids.is_empty())
        .map(|(did, ids)| format!("{did} {}", list(ids)))
        .collect();
    match (said.is_empty(), r.stay.len()) {
        (true, 0) => return way("Nothing has changed: no plugin runs", "nothing").into(),
        (true, 1) => return way("Nothing has changed: the plugin goes on", "nothing").into(),
        (true, _) if !done => return "nothing".into(),
        (true, n) => return format!("Nothing has changed: all {n} plugins go on"),
        (false, 0) => {}
        (false, n) => said.push(format!("{} {}", others(n), way("went on", "would go on"))),
    }
    said.join(way(". ", "; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_reload_did() {
        let ids = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        let mut r = Renewal { stay: ids("a b").into_iter().collect(), ..Default::default() };
        assert_eq!((told(&r, true).as_str(), told(&r, false).as_str()), ("Nothing has changed: all 2 plugins go on", "nothing"));
        r.starts = ids("bank shop new");
        r.stops = [("bank", PluginEnd::Restarts), ("shop", PluginEnd::Restarts), ("old", PluginEnd::Gone)].map(|(id, why)| (id.into(), why)).into();
        r.along.insert("shop".into(), "bank".into());
        assert_eq!(told(&r, true), "Started new. Restarted bank and shop (it uses bank). Stopped old. 2 others went on");
        assert_eq!(told(&r, false), "start new; restart bank and shop (it uses bank); stop old; 2 others would go on");
        r = Renewal { starts: ids("a b c d e f g h i j"), ..Default::default() };
        assert_eq!(told(&r, true), "Started a, b, c, d, e, f, g, h and 2 others");
    }
}
