//! What is behind what happens, for plugins (plugin API 0.96): where water that crosses a border
//! comes from, who treads on the farmland, who lit the TNT. And two things more that somebody who
//! looks after land has to hear of: portals that are made, and what blasts push away.

use super::plugins::{api_dim, api_pos, named_state};
use super::update::P;
use super::*;
use crate::game::place;
use crate::plugin::{self as pl, Behind, BlockCause, Ev, PortalWay};

impl Behind {
    pub(super) fn who(id: i32) -> Behind {
        Behind { block: None, by: Some(id) }
    }
}

impl Sim {
    /// Blocks change because of `cause` from here on.
    pub(super) fn changes_by(&mut self, cause: Option<BlockCause>) {
        self.plugins.cause = cause;
        self.plugins.behind = Behind::default();
    }

    /// It is the turn of the block at `p`.
    #[inline]
    pub(super) fn turn_of_block(&mut self, p: P) {
        self.plugins.behind = Behind { block: Some((self.dim(), p)), by: None };
    }

    /// What a player's click at `p` does further away than there. (Anybody else's: that has its own
    /// cause already.)
    pub(super) fn deed_at<R>(&mut self, p: P, f: impl FnOnce(&mut Self) -> R) -> R {
        if self.plugins.cause.is_some() {
            return f(self);
        }
        let was = self.plugins.behind;
        self.plugins.cause = Some(BlockCause::Deed);
        self.plugins.behind.block = Some((self.dim(), p));
        let r = f(self);
        self.plugins.cause = None;
        self.plugins.behind = was;
        r
    }

    /// What a player does to blocks where they walk, whether that is with their own tick or when
    /// their game says that they have moved.
    pub(super) fn on_foot<R>(&mut self, id: i32, f: impl FnOnce(&mut Self) -> R) -> R {
        let was = (self.plugins.cause.replace(BlockCause::Entity), std::mem::replace(&mut self.plugins.behind, Behind::who(id)));
        let r = f(self);
        (self.plugins.cause, self.plugins.behind) = was;
        r
    }

    pub(super) fn plug_origin(&mut self) -> pl::Origin {
        let Behind { block, by } = self.plugins.behind;
        if by.is_some_and(|id| !self.stands_here(id)) {
            // (It may be in another area.)
            self.whole_for_plugins();
        }
        pl::Origin { block: block.map(|(dim, p)| api_pos(p, dim)), entity: by.and_then(|id| self.api_entity(id)) }
    }

    /// Where the rest of a block is that takes up two places.
    pub(super) fn plug_other_half(at: pl::BlockPos, block: &str) -> Option<pl::BlockPos> {
        let state = named_state(block)?;
        let r = registry();
        let beside = |d: u8| place::step(at.x, at.y, at.z, d);
        let facing = || r.prop(state, "facing").and_then(place::dir_by_name);
        let (x, y, z) = match r.block_of(state).name {
            "piston" | "sticky_piston" => beside(facing().filter(|_| r.prop(state, "extended") == Some("true"))?),
            "piston_head" => beside(facing()? ^ 1),
            _ => match place::chest_other_half(state) {
                Some(d) => beside(d),
                None => place::other_half(at.x, at.y, at.z, state)?,
            },
        };
        Some(pl::BlockPos { x, y, z, ..at })
    }

    /// `blocks` are about to become a portal, in the active level. False when a plugin forbids it.
    pub(super) fn plugin_portal_open(&mut self, way: PortalWay, blocks: impl IntoIterator<Item = P>) -> bool {
        if !self.plugins.subscribed(Ev::PortalOpen) {
            return true;
        }
        let dim = self.dim();
        let blocks: Vec<pl::BlockPos> = blocks.into_iter().map(|p| api_pos(p, dim)).collect();
        self.with_plugins(|rt, h| rt.on_portal_open(h, way, &blocks)).unwrap_or(true)
    }

    /// Something at `from` is about to add `push` to somebody's speed. False when a plugin keeps
    /// them where they are.
    pub(super) fn plugin_push(&mut self, id: i32, push: [f64; 3], from: [f64; 3]) -> bool {
        if !self.plugins.subscribed(Ev::Push) || push == [0.0; 3] {
            return true;
        }
        let Some(e) = self.api_entity(id) else { return true };
        let blast = pl::Location { dimension: api_dim(self.dim()), x: from[0], y: from[1], z: from[2], yaw: 0.0, pitch: 0.0 };
        let push = pl::Vec3 { x: push[0], y: push[1], z: push[2] };
        self.with_plugins(|rt, h| rt.on_push(h, &e, push, blast)).unwrap_or(true)
    }
}
