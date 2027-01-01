//! Showing the world to who joins before their game has asked for it.
//!
//! Mojang's server starts the game (StartGame and what belongs to it), waits until the client says
//! how far it wants to see (RequestChunkRadius), and only then sends land. The question comes when
//! the client has read all of that, a trip there and back later, and meanwhile nothing moves.
//!
//! A client does not need to be asked: it takes land, and the word that it may show itself
//! (PlayStatus), right behind StartGame. Geyser, through which real games of every device join
//! Java servers, has always done it so. How far it sees is known from the last visit; else it gets
//! the land that every device shows, and the rest when it has asked. Its question is answered as ever.
//!
//! What came before (the login and the resource packs) goes on step by step: no server is known
//! to do that otherwise, and there is nothing to tell what a real game makes of it.
//!
//! An address whose connection ends before its game is in is not shown anything ahead from then
//! on.

use super::*;

/// The least view distance a Bedrock game (and Mojang's server) can be set to.
const LEAST: i32 = 5;
/// The land that goes ahead of the recipes, in chunks around the player,
const NEAR: i32 = 4;
/// and how long they wait for it: it may have to be made first.
const RECIPES_WAIT: Duration = Duration::from_secs(1);

/// Who is shown the world ahead, and the view distance their games asked for last (`chunk_radius_request`).
pub(super) type Ahead = crate::net::ahead::Ahead<(i32, i32)>;

impl Conn {
    /// The game has just been started: on with the world.
    pub(super) fn show_ahead(&mut self) {
        // (A proxy has an order of its own in which it takes a player from server to server.)
        if self.through_proxy() || !self.shared.ahead.takes(self.ip()) {
            return;
        }
        let _reader = crate::text::read_by(self.reads.as_ref());
        self.ahead = true;
        let (want, max) = self.shared.ahead.visit(self.own_id).unwrap_or((LEAST, 0));
        self.expect_radius(want, max);
        self.recipes_due = Some(Instant::now());
    }

    /// The word that the client may show itself comes after what the game says of the player
    /// (attributes, commands, inventory), as from Mojang's server. The recipes, 70 kB of them, let
    /// the land around the player go first: it is what the client waits for, and nobody crafts
    /// before. (Geyser sends them whenever the Java server does.)
    pub(super) fn recipes_turn(&mut self) {
        let Some(since) = self.recipes_due else { return };
        let late = since.elapsed() >= RECIPES_WAIT;
        if !self.spawn_sent {
            if !self.told && !late {
                return;
            }
            self.spawn_words();
        }
        if self.stage == Stage::Playing || late || self.has_land() {
            self.recipe_words();
        }
    }

    pub(super) fn recipes_deadline(&self) -> Option<Instant> {
        self.recipes_due.map(|since| since + RECIPES_WAIT)
    }

    /// All that is within `NEAR` chunks is on its way.
    fn has_land(&self) -> bool {
        let r = NEAR.min(self.radius);
        self.center.is_some_and(|c| (-r..=r).all(|dz| (-r..=r).all(|dx| dx * dx + dz * dz > r * r || !self.wants_chunk(c, ChunkPos { x: c.x + dx, z: c.z + dz }))))
    }

    /// The client is in the world.
    pub(super) fn took_it(&mut self) {
        if std::mem::take(&mut self.ahead) {
            self.shared.ahead.went(self.ip(), true);
        }
    }

    /// The connection is over (and not because the player was sent away).
    pub(super) fn broke_off(&self) {
        if self.ahead && !self.view.kicked {
            self.shared.ahead.went(self.ip(), false);
        }
    }
}
