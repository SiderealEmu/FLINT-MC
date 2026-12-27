//! Jukeboxes (vanilla 26.4.1 `JukeboxBlock`, `JukeboxBlockEntity`, `JukeboxSongPlayer` and
//! `JukeboxPlayable`): a disc goes in and its song starts for everyone within 64 blocks; a
//! click pops the disc out. While a song plays the jukebox powers the blocks around it (so
//! a hopper below waits for the song to end before it takes the disc), and a comparator
//! reads the disc. With a single chest on top the jukebox is in playlist mode: when a song
//! ends it takes the next disc out of the chest and leaves the one that played in its place.
//!
//! The disc and the song time are the jukebox's live inventory (container.rs: one slot and
//! `Machine::Jukebox`), so they are saved, let go and read back like any other container.

use super::interact::Use;
use super::update::{P, fl};
use super::*;
use crate::game::blockfx::tables::{song, song_of};
use crate::game::blockfx::{Fx, playlist_chest};
use crate::game::container::BlockInv;
use crate::game::machine::{Jukebox, Machine};
use crate::nbt::Compound;

/// Farther than any client sees: Bedrock players are told of a jukebox's music as long as they
/// have its chunk (their connection knows), and their game makes it fainter with the distance.
const IN_VIEW: f64 = 2048.0;

/// Block entity types whose items a playlist can come from (vanilla: any `Container` on
/// top; a jukebox only gets into playlist mode under a chest).
const CONTAINERS: [&str; 12] = ["chest", "trapped_chest", "barrel", "shulker_box", "dispenser", "dropper", "hopper", "furnace", "blast_furnace", "smoker", "brewing_stand", "crafter"];

fn has_record(state: u16) -> bool {
    kind::get_bool(state, "has_record")
}

fn above(pos: P) -> P {
    [pos[0], pos[1] + 1, pos[2]]
}

/// `JukeboxBlockEntity.findNextPlaylistPosition`: the first slot after `start` that holds a
/// disc, going round once.
fn next_in_playlist(items: &[ItemStack], start: i32) -> Option<i32> {
    let size = items.len() as i64;
    let first = (start as i64).clamp(-1, size);
    (1..=size).map(|offset| (first + offset) % size).find(|&slot| song_of(&items[slot as usize]).is_some()).map(|slot| slot as i32)
}

/// The data slot of the screen of a chest on a jukebox (`JukeboxBlockEntity.dataAccess`):
/// the playlist slot, -1 for none.
pub(super) fn playlist_data(containers: &super::Containers, jukebox: P) -> [i32; 10] {
    let mut d = [0; 10];
    d[0] = match containers.get(&jukebox).and_then(|c| c.machine.as_ref()) {
        Some(m @ Machine::Jukebox(_)) => m.data()[0],
        _ => -1,
    };
    d
}

/// The song a jukebox plays, by its saved data.
fn playing(inv: &BlockInv) -> Option<u16> {
    match &inv.machine {
        Some(Machine::Jukebox(j)) => j.song,
        _ => None,
    }
}

impl Sim {
    /// The live inventory of the jukebox at `pos`, read from its block entity on first use.
    fn juke(&mut self, pos: P) -> Option<&mut BlockInv> {
        if !self.containers.contains_key(&pos) {
            if kind::of(self.bs(pos)) != Kind::Jukebox {
                return None;
            }
            self.load_container(pos);
        }
        self.containers.get_mut(&pos).filter(|c| c.ty == "jukebox")
    }

    /// The song player and playlist slot of the jukebox at `pos`.
    fn juke_state(&mut self, pos: P) -> Option<&mut Jukebox> {
        match &mut self.juke(pos)?.machine {
            Some(Machine::Jukebox(j)) => Some(j),
            _ => None,
        }
    }

    /// `JukeboxBlockEntity.isInPlaylistMode`.
    fn jukebox_playlist_mode(&self, pos: P) -> bool {
        playlist_chest(self.bs(above(pos)))
    }

    /// `shouldLoop`: a disc is in, and a chest on top keeps the music going.
    fn jukebox_should_loop(&mut self, pos: P) -> bool {
        self.jukebox_playlist_mode(pos) && self.juke(pos).is_some_and(|c| song_of(&c.items[0]).is_some())
    }

    // ---------- clicks ----------

    /// `JukeboxBlock.useItemOn`, then `useWithoutItem` for the main hand: a disc goes into
    /// an empty jukebox; any click on a full one pops its disc out.
    pub(super) fn jukebox_use(&mut self, id: i32, hand: u8, slot: usize, pos: P, state: u16) -> Use {
        let has = has_record(state);
        if !has {
            // `JukeboxPlayable.tryInsertIntoJukebox`.
            let Some(p) = self.players.get(&id) else { return Use::Pass };
            let stack = p.inv.slots[slot].clone();
            if song_of(&stack).is_some() {
                self.consume_one(id, slot);
                let song = song_of(&stack);
                self.jukebox_set(pos, stack.with_count(1));
                if let (Some(p), Some(song)) = (self.players.get(&id), song) {
                    p.send(Event::Fx(Fx::NowPlaying { song }));
                }
                self.game_event_at(GameEvent::BlockChange, pos, GameCtx::by_block(Some(id), state));
                self.award_custom(id, crate::game::stats::custom::PLAY_RECORD, 1);
                self.swing(id);
                return Use::Done;
            }
        }
        if hand != 0 || !has {
            return Use::Pass;
        }
        self.jukebox_pop(pos);
        self.swing(id);
        Use::Bare
    }

    /// `setPlacedBy`: a jukebox item that carries a disc in its block entity data is placed
    /// holding it.
    pub(super) fn jukebox_placed(&mut self, pos: P, stack: &ItemStack) {
        let carries = matches!(stack.component("block_entity_data"), Some(crate::nbt::Tag::Compound(c)) if c.get("RecordItem").is_some());
        if carries {
            let state = self.bs(pos);
            self.set_block_flags(pos, kind::set_bool(state, "has_record", true), fl::CLIENTS);
        }
    }

    // ---------- the disc ----------

    /// `setTheItem`: the jukebox's item is replaced. A disc starts its song; anything else
    /// (nothing, too) stops the music.
    pub(super) fn jukebox_set(&mut self, pos: P, stack: ItemStack) {
        let inserted = !stack.is_empty();
        let plays = song_of(&stack);
        let Some(c) = self.juke(pos) else { return };
        c.items[0] = if inserted { stack } else { ItemStack::EMPTY };
        c.version = c.version.wrapping_add(1);
        // `notifyItemChangedInJukebox`.
        let state = self.bs(pos);
        if kind::of(state) == Kind::Jukebox {
            self.set_block_flags(pos, kind::set_bool(state, "has_record", inserted), fl::CLIENTS);
            if !inserted || !self.jukebox_playlist_mode(pos) {
                self.game_event_at(GameEvent::BlockChange, pos, GameCtx::block(self.bs(pos)));
            }
        }
        match plays {
            Some(id) => self.jukebox_play(pos, id),
            None => self.jukebox_stop(pos, state),
        }
    }

    /// `loadAdditional`: data typed for a jukebox that is there. The music of its disc goes on where the data
    /// says nothing of it, and stops if another disc comes, or none.
    pub(super) fn jukebox_read(&mut self, pos: P, c: &mut crate::nbt::Compound) {
        let Some(had) = self.juke(pos).map(|c| c.items[0].clone()).filter(|s| !s.is_empty()) else { return };
        let now = c.compound("RecordItem").map(ItemStack::from_nbt).unwrap_or_default();
        if !had.stacks_with(&now) {
            return self.jukebox_stop(pos, self.bs(pos));
        }
        let plays = self.juke_state(pos).filter(|j| j.song.is_some()).map(|j| j.ticks);
        if let Some(ticks) = plays.filter(|_| c.get("ticks_since_song_started").is_none()) {
            c.insert("ticks_since_song_started", crate::nbt::Tag::Long(ticks));
        }
    }

    /// `popOutTheItem`: the disc leaves the jukebox as an item above it.
    pub(super) fn jukebox_pop(&mut self, pos: P) {
        let Some(disc) = self.juke(pos).map(|c| c.items[0].clone()).filter(|s| !s.is_empty()) else { return };
        self.jukebox_set(pos, ItemStack::EMPTY);
        self.jukebox_drop(pos, disc);
        self.jukebox_song_changed(pos);
    }

    /// The popped disc: over the jukebox, or over the chest on top of it.
    fn jukebox_drop(&mut self, pos: P, disc: ItemStack) {
        let [x, y, z] = pos.map(|v| v as f64);
        let at = if self.jukebox_playlist_mode(pos) {
            [x + 0.5, y + 2.2f32 as f64, z + 0.5]
        } else {
            // `offsetRandomXZ(random, 0.7F)`.
            [x + 0.5 + ((fastrand::f32() - 0.5) * 0.7) as f64, y + 1.01, z + 0.5 + ((fastrand::f32() - 0.5) * 0.7) as f64]
        };
        let vel = [fastrand::f64() * 0.2 - 0.1, 0.2, fastrand::f64() * 0.2 - 0.1];
        self.spawn_entity(at, vel, Body::Item { stack: disc, pickup_delay: 10 });
    }

    // ---------- the song ----------

    /// `JukeboxSongPlayer.play`: the song starts for everyone within 64 blocks.
    fn jukebox_play(&mut self, pos: P, id: u16) {
        let Some(j) = self.juke_state(pos) else { return };
        (j.song, j.ticks) = (Some(id), 0);
        let [x, y, z] = pos;
        let corner = pos.map(|v| v as f64);
        self.broadcast_near(corner, 64.0, Event::LevelEvent { x, y, z, java: 1010, bedrock: 0, data: id as i32 });
        self.broadcast_near(corner, IN_VIEW, Event::Fx(Fx::Record { pos, song: id }));
        self.jukebox_shown(pos);
        self.jukebox_song_changed(pos);
    }

    /// Bedrock players see by its block actor what the jukebox holds and that it plays.
    fn jukebox_shown(&mut self, pos: P) {
        if let Some(c) = self.containers.get_mut(&pos) {
            c.machine_dirty = true;
        }
        self.store_container(pos, false);
        if let Some(shown) = self.jukebox_actor_event(pos, self.bs(pos)) {
            self.broadcast_near(pos.map(|v| v as f64), IN_VIEW, shown);
        }
    }

    pub(super) fn jukebox_actor_event(&self, pos: P, state: u16) -> Option<Event> {
        let data = Arc::new(self.world.block_entity(pos[0], pos[1], pos[2])?);
        Some(Event::Fx(Fx::BlockActor { pos, state, data }))
    }

    /// `JukeboxSongPlayer.stop`.
    fn jukebox_stop(&mut self, pos: P, state: u16) {
        let Some(j) = self.juke_state(pos) else { return };
        let Some(song) = j.song.take() else { return };
        j.ticks = 0;
        self.jukebox_silence(pos, state, Some(song));
        self.jukebox_shown(pos);
        self.jukebox_song_changed(pos);
    }

    /// The music of the jukebox at `pos` stops for everyone near (and is heard to stop).
    /// `song`: what it played, if it is known to have.
    fn jukebox_silence(&mut self, pos: P, state: u16, song: Option<u16>) {
        self.game_event_at(GameEvent::JukeboxStopPlay, pos, GameCtx::block(state));
        let [x, y, z] = pos;
        let corner = pos.map(|v| v as f64);
        self.broadcast_near(corner, 64.0, Event::LevelEvent { x, y, z, java: 1011, bedrock: 0, data: 0 });
        self.broadcast_near(corner, IN_VIEW, Event::Fx(Fx::RecordEnds { pos, song }));
    }

    /// `onSongChanged`: a playlist moves on when the music stops; the blocks around hear
    /// about the redstone signal, comparators about the disc.
    fn jukebox_song_changed(&mut self, pos: P) {
        let plays = self.juke_state(pos).is_some_and(|j| j.song.is_some());
        if !plays && self.jukebox_should_loop(pos) {
            self.jukebox_advance(pos, true);
        }
        if let Some(b) = registry().block("jukebox") {
            self.update_neighbors_at(pos, kind::block(b.default));
        }
        // `setChanged`.
        if let Some(c) = self.containers.get_mut(&pos) {
            c.machine_dirty = true;
        }
        self.contents_changed(pos);
    }

    /// `tryToAdvancePlaylist`: the next disc of the container on top goes into the jukebox
    /// and the one that was in takes its slot. With no other disc up there the one in the
    /// jukebox plays again (`replay`), or nothing happens.
    fn jukebox_advance(&mut self, pos: P, replay: bool) {
        let chest = above(pos);
        let name = registry().block_of(self.bs(chest)).name;
        if !crate::data::block_entities::of_block(name).is_some_and(|ty| CONTAINERS.contains(&ty)) {
            return;
        }
        self.load_container(chest);
        // Looking into a loot chest fills it (`unpackLootTable`).
        self.unpack_loot(chest, None);
        if !self.ticking.contains(&chest) {
            self.hopper_used.insert(chest, self.tick);
        }
        let Some(start) = self.juke_state(pos).map(|j| j.playlist.unwrap_or(-1)) else { return };
        let Some(next) = self.containers.get(&chest).map(|c| next_in_playlist(&c.items, start)) else { return };
        let mine = match self.containers.get_mut(&pos) {
            Some(c) => {
                if let Some(Machine::Jukebox(j)) = &mut c.machine {
                    if j.playlist != next {
                        j.playlist = next;
                        c.machine_dirty = true;
                    }
                }
                c.items[0].clone()
            }
            None => return,
        };
        match next {
            Some(slot) => {
                // `advancePlaylist`.
                let Some(c) = self.containers.get_mut(&chest) else { return };
                let disc = std::mem::replace(&mut c.items[slot as usize], mine.clone());
                if let Some(m) = &mut c.machine {
                    m.slot_set(slot as usize, &disc, &mine);
                    c.machine_dirty = true;
                }
                c.version = c.version.wrapping_add(1);
                self.contents_changed(chest);
                self.jukebox_set(pos, disc);
            }
            // `replayCurrentSong`.
            None if replay => self.jukebox_set(pos, mine),
            None => {}
        }
    }

    /// One tick of a jukebox (`tickWithRecord`, `tickWithoutRecord`).
    pub(super) fn tick_jukebox(&mut self, pos: P) {
        let state = self.bs(pos);
        if kind::of(state) != Kind::Jukebox {
            return;
        }
        if !has_record(state) {
            if kind::get_bool(state, "playlist_mode") {
                self.jukebox_advance(pos, false);
            }
            return;
        }
        let Some(c) = self.containers.get_mut(&pos) else { return };
        let Some(Machine::Jukebox(j)) = &mut c.machine else { return };
        let Some(id) = j.song else {
            // A silent disc under a chest starts over (or the chest's next disc does).
            if self.jukebox_should_loop(pos) {
                self.jukebox_advance(pos, true);
            }
            return;
        };
        // `JukeboxSongPlayer.tick`.
        if song(id).is_none_or(|s| s.finished(j.ticks)) {
            self.jukebox_stop(pos, state);
            return;
        }
        let (beat, ticks) = (j.ticks % 20 == 0, j.ticks);
        j.ticks += 1;
        c.machine_dirty = true;
        if beat {
            // Once a second the music is heard, and a note floats up.
            self.game_event_at(GameEvent::JukeboxPlay, pos, GameCtx::block(state));
            let y = 1.2f32 + if self.jukebox_should_loop(pos) { 1.0 } else { 0.0 };
            let at = [pos[0] as f64 + 0.5, pos[1] as f64 + y as f64, pos[2] as f64 + 0.5];
            let colour = (fastrand::i32(0..4) as f32 / 24.0) as f64;
            self.java_specks("minecraft:note", at, 0, [colour, 0.0, 0.0], 1.0);
            // (Bedrock's game makes its notes by itself.)
            self.broadcast_near(pos.map(|v| v as f64), IN_VIEW, Event::Fx(Fx::RecordGoes { pos, song: id, ticks }));
        }
    }

    // ---------- redstone ----------

    /// `ownSignal`: full power while a song plays.
    pub(super) fn jukebox_signal(&self, pos: P) -> i32 {
        let plays = match self.containers.get(&pos) {
            Some(c) => playing(c).is_some(),
            // Out of everyone's range: as saved.
            None => self.world.block_entity(pos[0], pos[1], pos[2]).is_some_and(|be| playing(&BlockInv::load(Some(be), "jukebox")).is_some()),
        };
        if plays { 15 } else { 0 }
    }

    /// `getComparatorOutput`: the number of the disc inside.
    pub(super) fn jukebox_comparator(&self, pos: P) -> i32 {
        let disc = match self.containers.get(&pos) {
            Some(c) => c.items.first().cloned(),
            None => self.world.block_entity(pos[0], pos[1], pos[2]).and_then(|be| be.compound("RecordItem").map(ItemStack::from_nbt)),
        };
        disc.and_then(|d| song_of(&d)).and_then(song).map_or(0, |s| s.comparator as i32)
    }

    /// `withUpdatedPlaylistMode` (`updateShape`): the state follows the block on top.
    pub(super) fn jukebox_shape(&self, state: u16, pos: P) -> u16 {
        kind::set_bool(state, "playlist_mode", self.jukebox_playlist_mode(pos))
    }

    /// `neighborChanged`.
    pub(super) fn jukebox_neighbor_changed(&mut self, state: u16, pos: P) {
        let new = self.jukebox_shape(state, pos);
        if new != state {
            self.set_block_flags(pos, new, fl::CLIENTS);
        }
    }

    // ---------- removal ----------

    /// A block is about to be removed with its side effects (`removeBlock`, `destroyBlock`):
    /// a jukebox's disc must be at hand to pop out, also when nobody was near enough to
    /// keep the jukebox ticking.
    #[inline]
    pub(super) fn jukebox_leaving(&mut self, state: u16, pos: P) {
        if kind::of(state) == Kind::Jukebox {
            self.load_container(pos);
        }
    }

    /// A jukebox's block was replaced by another block (from `set_block`, the new block is
    /// in the world already): `preRemoveSideEffects` pops the disc out unless the change
    /// skips such effects, and `setRemoved` stops the music for everyone near.
    pub(super) fn jukebox_replaced(&mut self, pos: P, old: u16, new: u16, flags: u32) {
        if kind::block(old) == kind::block(new) {
            return;
        }
        if flags & fl::SKIP_BE_SIDE_EFFECTS == 0 {
            if let Some(c) = self.containers.get_mut(&pos).filter(|c| c.ty == "jukebox") {
                let disc = std::mem::take(&mut c.items[0]);
                let plays = playing(c);
                self.jukebox_left(pos, old, disc, plays);
            }
        }
        self.jukebox_silence(pos, old, None);
    }

    /// What a broken jukebox's saved data leaves behind, for the ways of breaking that take
    /// the block entity before the block goes (a player's break, an explosion).
    pub(super) fn jukebox_spill(&mut self, pos: P, state: u16, be: &Compound) {
        let mut inv = BlockInv::load(Some(be.clone()), "jukebox");
        let plays = playing(&inv);
        self.jukebox_left(pos, state, std::mem::take(&mut inv.items[0]), plays);
    }

    /// `popOutTheItem` of a jukebox that is going away: the music stops, the disc drops.
    fn jukebox_left(&mut self, pos: P, state: u16, disc: ItemStack, plays: Option<u16>) {
        if disc.is_empty() {
            return;
        }
        if plays.is_some() {
            self.jukebox_silence(pos, state, plays);
            self.update_neighbors_at(pos, kind::block(state));
        }
        self.jukebox_drop(pos, disc);
        self.update_neighbors_at(pos, kind::block(state));
    }
}
