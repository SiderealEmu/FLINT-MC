//! Some plugins start anew while the others go on. Which ones follows from what has changed in the
//! folder and from who needs whom. One that goes on is not touched: it keeps what is in its
//! memory, its timers and lines, and what players have of it before them.

use super::*;

/// Which plugins a reload is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Again {
    /// All of them, as if the server started.
    All,
    /// What changed: files that are new, others or gone, plugins that were switched on or off,
    /// and those that had stopped.
    Changed,
    /// This one in any case, and what changed.
    One(String),
    /// These, which stopped by themselves, and nothing else, whatever is in the folder by now.
    Only(BTreeSet<String>),
}

/// What a reload does to the plugins there are.
#[derive(Debug, Default, PartialEq)]
pub struct Renewal {
    /// The ones that ran and stop, and what becomes of them.
    pub stops: BTreeMap<String, PluginEnd>,
    /// The ones that start, in that order: for the first time, or again.
    pub starts: Vec<String>,
    /// Those that only stop or start again because of another one, which they need or use.
    pub along: BTreeMap<String, String>,
    /// The ones that go on.
    pub stay: BTreeSet<String>,
}

/// Plugins that are ready to take the place of those there are, which run on until then.
pub struct Fresh {
    pub ready: Ready,
    pub rt: Box<Runtime>,
    /// They add other things to the game than it has, which takes a restart.
    pub restart: bool,
    /// Their data pack files.
    pub packs: Vec<PluginPack>,
    /// How long it took.
    pub took: Duration,
}

impl Fresh {
    /// Make the plugins in the folder ready, on any thread. None when there are none. (`engine`:
    /// what the ones there are run in.)
    pub fn make(s: &Settings, engine: Option<Engine>) -> Option<Fresh> {
        let started = Instant::now();
        let ready = Ready::make_for(s, engine)?;
        ready.make_databases(s);
        let mut rt = Box::new(Runtime::assemble(s, &ready));
        let Differs { restart, packs } = content_differs(&mut rt);
        Some(Fresh { ready, rt, restart, packs, took: started.elapsed() })
    }
}

impl Runtime {
    /// What these plugins run in.
    pub fn engine(&self) -> Option<Engine> {
        Some(self.plugins.iter().next()?.store.engine().clone())
    }

    /// What becomes of the plugins there are (`self`) when `new` ones take their place.
    pub fn renewal(&self, new: &Runtime, again: &Again) -> Renewal {
        let now: Vec<_> = self.plugins.iter().filter(|p| p.enabled && !p.failed).collect();
        let next: Vec<_> = new.start.iter().map(|&i| new.plugins.at(i)).collect();
        let runs = |id: &str| now.iter().find(|p| p.info.id == id);
        let only = matches!(again, Again::Only(_));
        let same = |p: &Loaded| only || runs(&p.info.id).is_some_and(|n| n.info.version == p.info.version && n.modified == p.modified);
        let asked = |id: &str| match again {
            Again::All => true,
            Again::Changed => false,
            Again::One(one) => one == id,
            Again::Only(these) => these.contains(id),
        };
        // Whoever comes, goes or starts again.
        let mut moved: Vec<(&PluginInfo, bool)> = Vec::new();
        let gone = |p: &Loaded| !next.iter().any(|n| n.info.id == p.info.id);
        moved.extend(now.iter().filter(|p| gone(p)).map(|p| (&p.info, false)));
        moved.extend(next.iter().filter(|p| !same(p) || asked(&p.info.id)).map(|p| (&p.info, true)));
        let mut along = BTreeMap::new();
        // Who needs one of them goes along, and who needs that one, and so on.
        let mut at = 0;
        while let Some(&(m, _)) = moved.get(at) {
            at += 1;
            for p in next.iter().filter(|p| !only || runs(&p.info.id).is_some()) {
                let uses = p.info.needs.iter().any(|n| stands_for(m, &n.id) || runs(&m.id).is_some_and(|was| stands_for(&was.info, &n.id)));
                if uses && !moved.iter().any(|(o, _)| o.id == p.info.id) {
                    along.insert(p.info.id.clone(), m.id.clone());
                    moved.push((&p.info, true));
                }
            }
        }
        // Who cannot run without one that is gone: its own file is still there and may run.
        for (m, _) in moved.iter().filter(|(_, starts)| !starts) {
            let there = new.plugins.iter().any(|p| p.info.id == m.id && !p.off);
            let gone = |n: &PluginNeed| moved.iter().find(|(o, starts)| !starts && o.id != m.id && stands_for(o, &n.id));
            if let Some((of, _)) = m.needs.iter().filter(|n| there && !n.optional).find_map(gone) {
                along.insert(m.id.clone(), of.id.clone());
            }
        }
        let starts = |id: &str| moved.iter().any(|(m, starts)| *starts && m.id == id);
        let ids = |of: &dyn Fn(&str) -> bool| next.iter().map(|p| p.info.id.clone()).filter(|id| of(id)).collect::<Vec<_>>();
        Renewal {
            stops: moved
                .iter()
                .filter(|(m, _)| runs(&m.id).is_some())
                .map(|(m, starts)| (m.id.clone(), if *starts { PluginEnd::Restarts } else { PluginEnd::Gone }))
                .collect(),
            starts: ids(&starts),
            stay: ids(&|id| !starts(id)).into_iter().collect(),
            along,
        }
    }

    /// Whether this plugin ran until it stopped by a mistake of its own.
    pub fn has_fallen(&self, id: &str) -> bool {
        self.plugins.iter().any(|p| p.info.id == id && p.enabled && p.failed)
    }

    /// Why these cannot start again out of `new`, what is in the folder by now, with nothing else changed.
    pub fn cannot_return(&self, new: &Runtime, these: &BTreeSet<String>) -> Option<String> {
        let there = |id: &str| new.start.iter().any(|&i| new.plugins.at(i).info.id == id);
        if let Some(id) = these.iter().find(|id| !there(id)) {
            return Some(format!("{id} is not in the plugins folder any more, or cannot start as it is there"));
        }
        let gone = self.plugins.iter().find(|p| p.enabled && !p.failed && !there(&p.info.id)).map(|p| p.info.id.clone());
        gone.map(|id| format!("{id}, which runs, is not in the plugins folder any more"))
    }

    /// What did not start before, or is new in the folder, does not start with those that return.
    pub fn leave_out_others(&mut self, old: &Runtime) {
        for mut p in self.plugins.iter_mut().filter(|p| p.why.is_none() && !p.off) {
            p.why = match old.plugins.iter().find(|o| o.info.id == p.info.id) {
                None => Some("it is new in the folder: /plugins reload changed starts it".into()),
                Some(was) if !was.enabled => was.why.clone(),
                Some(_) => None,
            };
        }
        let plugins = &self.plugins;
        self.start.retain(|&i| plugins.at(i).why.is_none());
    }

    /// The plugins that `stay` go over from the runtime there was, which these take the place of,
    /// as they are. The others of it have been stopped.
    pub fn take_in(&mut self, old: Runtime, stay: &BTreeSet<String>) {
        let Runtime { plugins, pool, content_notes, pack_troubles, stopped, ticks, .. } = old;
        (self.pool, self.content_notes, self.pack_troubles, self.stopped, self.ticks) = (pool, content_notes, pack_troubles, stopped, ticks);
        let shelf = Arc::into_inner(plugins).expect("a runtime's shelf is its own");
        let mut had: BTreeMap<String, Loaded> = shelf.all.into_iter().map(RefCell::into_inner).map(|p| (p.info.id.clone(), p)).collect();
        for mut p in self.plugins.iter_mut() {
            let new = &mut *p;
            if let Some((_, mut kept)) = had.remove_entry(&new.info.id).filter(|(id, _)| stay.contains(id)) {
                let st = kept.store.data_mut();
                (st.shelf, st.forbidden) = (Arc::downgrade(&self.plugins), new.store.data().forbidden);
                // (Its file may have another name now.)
                kept.file = std::mem::take(&mut new.file);
                *new = kept;
            } else if let Some((pool, _)) = &mut new.store.data_mut().pool {
                *pool = self.pool.clone();
            }
        }
        self.commands_dirty = true;
        self.tell_peers();
    }

    /// Another plugin does not run any more, and why.
    pub fn on_plugin_stop(&mut self, host: &mut (dyn Host + 'static), id: &str, why: PluginEnd) {
        self.each(host, Ev::PluginStop, |b, s| b.flint_plugin_events().call_on_plugin_stop(s, id, why), |o| answer(*o));
    }

    /// Call `disable` of the running plugins with these ids, what they need last.
    pub fn disable_some(&mut self, host: &mut (dyn Host + 'static), which: impl Fn(&str) -> bool) {
        for i in self.start.clone().into_iter().rev() {
            let mut p = self.plugins.at_mut(i);
            let p = &mut *p;
            if !which(&p.info.id) {
                continue;
            }
            if p.enabled && !p.failed {
                call(p, host, For::Itself, None, |b, s| b.call_disable(s));
                p.enabled = false;
                p.store.data_mut().sockets = Default::default();
                p.store.data_mut().lines = Default::default();
            }
            p.store.data_mut().jobs.stop_all();
            web::site(&p.info.id).clear();
            p.store.data_mut().save_storage(true);
        }
        // (Their jobs may be writing in the plugins' folders.)
        self.pool.part(which);
    }
}
