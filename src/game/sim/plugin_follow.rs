//! Blocks that plugins follow (`follow-blocks`), wherever they are and whatever put them there.

use super::plugins::{api_pos, state_string};
use super::*;
use crate::data::blocks::flag;
use crate::plugin::follow::{MOST, Told};
use crate::plugin::{self as pl, BlockNews};
use crate::world::follow::{States, find};
use std::collections::BTreeSet;

/// So many blocks are told of in one call.
const AT_ONCE: usize = 4096;

/// All states of these kinds of blocks, given by id or by tag.
fn states_of(kinds: &[String]) -> Result<States, String> {
    let r = registry();
    let mut states = States::default();
    let mut add = |id: &str| {
        let block = r.block(id.strip_prefix("minecraft:").unwrap_or(id)).ok_or_else(|| format!("there is no block {id}"))?;
        if r.info(block.default).has(flag::AIR) {
            return Err(format!("{id} is nothing to follow"));
        }
        // (Of one that takes several places, the first.)
        (block.base..block.base + block.state_count()).filter(|&s| !crate::data::places::is_other(s)).for_each(|s| states.add(s));
        Ok(())
    };
    for kind in kinds {
        match kind.strip_prefix('#') {
            None => add(kind)?,
            Some(tag) => {
                let tag = if tag.contains(':') { tag.to_string() } else { format!("minecraft:{tag}") };
                let members = crate::game::predicate::tag_members("block", &tag).ok_or_else(|| format!("there is no block tag #{tag}"))?;
                members.iter().try_for_each(|id| add(id))?;
            }
        }
    }
    Ok(states)
}

impl Sim {
    pub(super) fn plug_follow_blocks(&mut self, plugin: &str, kinds: &[String], turns: bool) -> Result<(), String> {
        let states = states_of(kinds)?;
        self.plugins.follows.follow(plugin, states, turns);
        Ok(())
    }

    /// Tell the plugins of the blocks they follow: what changed since the last tick.
    pub(super) fn plugin_follow_tick(&mut self) {
        if !self.world.follow.any() && !self.plugins.follows.anew {
            return;
        }
        for (plugin, news) in self.followed_news() {
            self.tell_of_followed(&plugin, &news);
        }
        self.flush();
    }

    pub(super) fn followed_news(&mut self) -> Vec<(String, Vec<Told>)> {
        let anew = std::mem::take(&mut self.plugins.follows.anew);
        if anew {
            let all = self.plugins.follows.all();
            self.world.follow.follow(&all);
        }
        let back = self.dim();
        let open = self.open_levels();
        self.plugins.follows.elsewhere(&open).into_iter().for_each(|at| self.plugins.follows.away(at));
        for dim in open {
            // (Most of the time there is nothing new, and no level to go to.)
            if !anew && dim != self.dim() && !self.worlds.opened(dim).is_some_and(|w| w.follow.some()) {
                continue;
            }
            self.enter(dim);
            self.follow_in_level(anew);
        }
        self.enter(back);
        self.plugins.follows.news()
    }

    /// Bring what is known of this level's followed blocks up to date: what was noted, or everything.
    fn follow_in_level(&mut self, anew: bool) {
        let dim = self.dim();
        let noted = self.world.follow.take();
        if !self.plugins.follows.any() {
            return;
        }
        let mut chunks: BTreeSet<(i32, i32)> = noted.chunks.into_iter().collect();
        if anew {
            chunks.extend(self.mobs.chunks_in_play());
        }
        let all = self.plugins.follows.all_states();
        for (x, z) in chunks {
            let found = self.world.with_loaded_chunk(ChunkPos { x, z }, |c| find(c, [x, z], &all, MOST));
            match found.filter(|_| self.mobs.in_play((x, z))) {
                Some(found) => self.plugins.follows.chunk((dim, x, z), found),
                None => self.plugins.follows.away((dim, x, z)),
            }
            if self.too_much_to_follow() {
                return;
            }
        }
        for p in noted.places {
            if self.mobs.in_play((p[0] >> 4, p[2] >> 4)) {
                let state = Some(self.bs(p)).filter(|&s| all.has(s));
                self.plugins.follows.place(dim, p, state);
            }
        }
        self.too_much_to_follow();
    }

    /// Whoever follows more than anybody may is told of nothing any more. The others go on, with
    /// the next tick.
    fn too_much_to_follow(&mut self) -> bool {
        let Some((plugin, _)) = self.plugins.follows.too_many() else { return false };
        let kind = self.plugins.follows.most(&plugin).unwrap_or_default();
        log::error!("plugin {plugin} follows more than {MOST} blocks, most of them {kind}: it is not told of any from now on");
        self.plugins.follows.follow(&plugin, States::default(), false);
        true
    }

    fn tell_of_followed(&mut self, plugin: &str, news: &[Told]) {
        for some in news.chunks(AT_ONCE) {
            let mut last: Option<(u16, String)> = None;
            let list: Vec<pl::FollowedBlock> = some
                .iter()
                .map(|t| {
                    let block = match &last {
                        Some((state, block)) if *state == t.state => block.clone(),
                        _ => last.insert((t.state, state_string(t.state))).1.clone(),
                    };
                    pl::FollowedBlock { pos: api_pos(t.pos, t.dim), block, news: t.news }
                })
                .collect();
            self.with_plugins(|rt, h| rt.on_followed_blocks(h, plugin, &list));
        }
    }
}
