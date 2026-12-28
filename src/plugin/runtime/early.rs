//! What a script does at the top of its file, outside of its functions: `storage.wins ??= {}`,
//! `db.run('CREATE TABLE IF NOT EXISTS homes ...')`. That runs each time a copy of the script is made: the
//! first one says who the script is, the next one what it adds to the game, and others do its jobs
//! and make its land. None of them is the plugin that keeps things. (While the server says so, the
//! one before it may still be running, too: a live update.) So they have a store and a database of their
//! own that are gone with them, and a script that asked for one of the two is read once more as it is
//! enabled, now with the real ones.

use super::*;

/// Whether a script's own lines are running, and what they do with the store and the database.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Early {
    /// They are running now.
    now: bool,
    /// They asked for one of the two.
    asked: bool,
    /// This is the copy that is about to be enabled: what it keeps stays.
    real: bool,
}

impl State {
    /// A script's own lines begin to run, or have come to their end.
    pub(super) fn reads_script(&mut self, begins: bool) {
        self.early.now = begins;
        if !begins && !self.early.real && self.early.asked {
            self.db = None;
        }
    }

    /// Whether what somebody keeps now is only for show.
    pub(super) fn pretends(&mut self) -> bool {
        let is = self.early.now && !self.early.real;
        self.early.asked |= is;
        is
    }

    /// `new`, as a state that knows what this one was told about the plugin and the others.
    fn handed_on(&self, new: State) -> State {
        State {
            timeout: self.timeout,
            net_policy: self.net_policy.clone(),
            storage_file: self.storage_file.clone(),
            pool: self.pool.clone(),
            forbidden: self.forbidden,
            older: self.older,
            shelf: self.shelf.clone(),
            texts: self.texts.clone(),
            peers: self.peers.clone(),
            folder: self.folder.clone(),
            ..new
        }
    }
}

impl Loaded {
    /// The plugin is about to be enabled: a script that asked for what it keeps as it was read is read again then.
    pub(super) fn reads_again(&mut self) -> Result<(), String> {
        let old = self.store.data();
        if let Some((_, maker)) = old.pool.clone().filter(|_| old.early.asked) {
            let state = old.handed_on(maker.state()?);
            let (made, memories) = memories::of(|| maker.make(state));
            (self.store, self.bindings) = made?;
            self.memories = memories;
        }
        self.store.data_mut().early.real = true;
        Ok(())
    }
}
