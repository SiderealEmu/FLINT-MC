//! Blocks that plugins follow (`follow-blocks`), wherever they are and whatever put them there.

use super::plugins::{api_pos, state_string};
use super::*;
use crate::plugin::follow::{MOST, Told};
use crate::plugin::{self as pl};
use crate::world::follow::{States, find};
use std::collections::BTreeSet;

/// So many blocks are told of in one call.
const AT_ONCE: usize = 4096;

impl Sim {
    pub(super) fn plug_follow_blocks(&mut self, plugin: &str, kinds: &[String], turns: bool) -> Result<(), String> {
        let states = crate::plugin::changes::states_to_follow(kinds)?;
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
        let open = self.open_levels();
        self.plugins.follows.elsewhere(&open).into_iter().for_each(|at| self.plugins.follows.away(at));
        for dim in open {
            // (Most of the time there is nothing new. A level that is in areas stays in them.)
            if anew || self.worlds.opened(dim).is_some_and(|w| w.follow.some()) {
                self.follow_in_level(dim, anew);
            }
        }
        self.plugins.follows.news()
    }

    /// Bring what is known of a level's followed blocks up to date: what was noted, or everything.
    fn follow_in_level(&mut self, dim: Dim, anew: bool) {
        let world = self.worlds.get(dim);
        let noted = world.follow.take();
        if !self.plugins.follows.any() {
            return;
        }
        let mut chunks: BTreeSet<(i32, i32)> = noted.chunks.into_iter().collect();
        if anew {
            chunks.extend(self.mobs_of(dim).flat_map(|m| m.chunks_in_play()));
        }
        let all = self.plugins.follows.all_states();
        for (x, z) in chunks {
            let found = world.with_loaded_chunk(ChunkPos { x, z }, |c| find(c, [x, z], &all, MOST));
            match found.filter(|_| self.is_chunk_in_play(dim, (x, z))) {
                Some(found) => self.plugins.follows.chunk((dim, x, z), found),
                None => self.plugins.follows.away((dim, x, z)),
            }
            if self.too_much_to_follow() {
                return;
            }
        }
        for p in noted.places {
            if self.is_chunk_in_play(dim, (p[0] >> 4, p[2] >> 4)) {
                let state = Some(world.get_block(p[0], p[1], p[2])).filter(|&s| all.has(s));
                self.plugins.follows.place(dim, p, state);
            }
        }
        self.too_much_to_follow();
    }

    /// Whether mobs see this chunk of a level as in play, whichever area has it.
    fn is_chunk_in_play(&self, dim: Dim, chunk: (i32, i32)) -> bool {
        self.mobs_of(dim).any(|m| m.in_play(chunk))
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
