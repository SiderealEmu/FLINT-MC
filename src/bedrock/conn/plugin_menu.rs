//! A plugin's item menu on a Bedrock client, and the workstations and books plugins open.
//!
//! A Bedrock game opens a chest screen only on a chest it can see, and a plugin's menu
//! has no block behind it (nor has an anvil or a loom a plugin opens). So this client
//! alone is told that the block above the player's head is a chest carrying the menu's
//! title (two chests side by side for a menu of more than three rows), the screen opens
//! on it, and the block the world really has there is shown again when the screen
//! closes. Other players never see the chest. This is the way Geyser shows Java's chest
//! menus to Bedrock players.
//!
//! Who stands on something that moves (a ship of blocks) would leave that chest behind: the game closes the
//! screen, and the chest hangs in the air where they were. So theirs is the chest of a cart, unseen, that goes along with
//! them as the passenger of their body (`mobs::chest_along`).
//!
//! A book is read the same way, on a lectern: a Bedrock game opens one by itself only from the player's own hand. The
//! pages lie in what the client is told of the lectern, and as the player turns them it asks for the page.
//!
//! The game needs a moment between hearing of the chest and opening it (two chests
//! have to find each other first), so the screen opens once the client has answered a
//! latency probe sent after the chest, or after `PATIENCE` when it does not answer.
//!
//! A game that is busy with another screen refuses: the chat takes about half a second to
//! go after a command is sent, so this is what `/menu` meets every time. It answers a
//! chest with a close for window 255, and a form with the reason "busy". Neither is the
//! player's doing, so both are shown again a little later (`AGAIN`). And after the server
//! closes a screen, the game takes nothing new until it has answered that close, about as
//! long; a chest or a form waits for the answer (`CLOSING`).

use super::*;
use crate::bedrock::mobs;
use crate::data::blocks::registry;
use crate::game::ItemStack;
use crate::game::blockfx::components::book_pages;
use crate::game::menu::MenuKind;
use crate::nbt::{Compound, Tag};
use crate::plugin::menu_pictures;

/// How long the screen waits for the client's answer before it opens anyway.
const PATIENCE: Duration = Duration::from_millis(1000);

/// How long to wait before a refused screen is shown again, time after time. After the last
/// one the screen counts as closed.
const AGAIN: [Duration; 6] = [ms(300), ms(300), ms(500), ms(500), ms(1000), ms(2000)];

/// A refusal comes at once: a close for window 255 this long after the screen is none.
const REFUSAL: Duration = ms(2000);

/// How long a new chest or form waits for the client to answer the close of the screen before.
const CLOSING: Duration = ms(700);

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A player so far from the block of a screen closed it by going away: the game is not busy.
const LEFT: f64 = 4.0;

/// The window a client names when it refuses a screen.
const NO_WINDOW: u8 = 255;

/// The block a screen of this kind opens on, for the kinds plugins open without one.
pub(super) fn fake_block(kind: MenuKind) -> Option<&'static str> {
    Some(match kind {
        MenuKind::Chest(_) => "chest",
        MenuKind::EnderChest => "ender_chest",
        MenuKind::Crafting => "crafting_table",
        MenuKind::Anvil => "anvil",
        MenuKind::Grindstone => "grindstone",
        MenuKind::Cartography => "cartography_table",
        MenuKind::Loom => "loom",
        MenuKind::Smithing => "smithing_table",
        MenuKind::Stonecutter => "stonecutter",
        _ => return None,
    })
}

/// The chest this client was shown for a plugin's menu.
pub(super) struct FakeChest {
    /// Where the client sees a chest (two for a menu of six rows).
    blocks: Vec<[i32; 3]>,
    /// The cart that has the chest instead: there is no such block then.
    cart: Option<i32>,
    window: u8,
    /// The container type its screen has.
    ty: u8,
    /// It is a lectern with a book: what Java would keep of it, with the page, and how many pages there are.
    book: Option<(Compound, i32)>,
    /// Not open yet: what the screen is waiting for.
    waiting: Option<Waiting>,
    /// What is in it, for when it is shown (again).
    content: Option<Vec<ItemStack>>,
    shown: Option<Instant>,
    /// How often the client refused it.
    refused: usize,
}

struct Waiting {
    /// The screen opens then, whatever comes.
    until: Instant,
    /// The answer to the latency probe sent with the chest opens it before that: how many
    /// answers to earlier probes come first.
    skip: Option<u8>,
}

/// The form a client was sent last, until it has answered.
pub(super) struct SentForm {
    id: u32,
    json: String,
    refused: usize,
    /// When it is sent (again), if it waits for that.
    again: Option<Instant>,
}

impl Conn {
    /// Open a screen that has no block behind it.
    /// `along`: the player is on the move.
    pub(super) fn fake_chest_open(&mut self, window: u8, kind: MenuKind, title: Option<&Tag>, pictures: Option<menu_pictures::Shown>, along: bool) {
        self.fake_chest_restore();
        let Some(block) = fake_block(kind) else { return };
        let rows = if let MenuKind::Chest(rows) = kind { rows } else { 0 };
        let [x, y, z] = self.out_of_sight();
        let blocks: Vec<[i32; 3]> = if rows > 3 { vec![[x, y, z], [x + 1, y, z]] } else { vec![[x, y, z]] };
        let Some(state) = registry().state(block, |p| (p == "facing").then_some("north")) else { return };
        let name = match title {
            Some(Tag::String(s)) => s.clone(),
            _ => String::new(),
        };
        let name = pictures.map_or_else(|| name.clone(), |shown| menu_pictures::bedrock_title(&name, rows, &shown));
        if along && rows > 0 {
            let cart = mobs::menu_actor(self.id);
            let pos = [self.pos.x as f32, self.pos.y as f32, self.pos.z as f32];
            let (add, link) = mobs::chest_along(cart, self.id, pos, rows as i32 * 9, &name);
            self.send(ADD_ACTOR, |b| b.bytes(&add));
            self.send(SET_ACTOR_LINK, |b| b.bytes(&link));
            self.screen_block = [x, y, z];
            self.fake_chest_waits(vec![[x, y, z]], window, survival::container_type(kind), None);
            self.fake_chest.iter_mut().for_each(|f| f.cart = Some(cart));
            return;
        }
        for (i, &[bx, by, bz]) in blocks.iter().enumerate() {
            // Both layers: a chest put where water was would look flooded.
            self.update_block(bx, by, bz, state, true);
            let actor = match kind {
                MenuKind::Chest(_) => "Chest",
                MenuKind::EnderChest => "EnderChest",
                _ => continue,
            };
            let mut c = Compound::new();
            c.insert("id", Tag::String(actor.into()));
            c.insert("x", Tag::Int(bx));
            c.insert("y", Tag::Int(by));
            c.insert("z", Tag::Int(bz));
            if let Some(other) = blocks.get(1 - i).filter(|_| blocks.len() == 2) {
                c.insert("pairx", Tag::Int(other[0]));
                c.insert("pairz", Tag::Int(other[2]));
            }
            c.insert("CustomName", Tag::String(name.clone()));
            self.send(BLOCK_ACTOR_DATA, |b| {
                b.block_pos(bx, by, bz);
                crate::nbt::write_bedrock_network(&c, b);
            });
        }
        self.screen_block = blocks[0];
        self.fake_chest_waits(blocks, window, survival::container_type(kind), None);
    }

    /// The cart whose chest is open, if a plugin's menu has one.
    pub(super) fn menu_cart(&self) -> Option<i32> {
        self.fake_chest.as_ref()?.cart
    }

    /// Where a block is told of that only this client sees: above the head, or under the feet at the top of the world.
    fn out_of_sight(&self) -> [i32; 3] {
        let (x, feet, z) = (self.pos.x.floor() as i32, self.pos.y.floor() as i32, self.pos.z.floor() as i32);
        let top = self.dim.min_y() + self.dim.height() - 1;
        [x, if feet + 2 <= top { feet + 2 } else { (feet - 2).clamp(self.dim.min_y(), top) }, z]
    }

    /// The screen opens once the client has heard of its block.
    fn fake_chest_waits(&mut self, blocks: Vec<[i32; 3]>, window: u8, ty: u8, book: Option<(Compound, i32)>) {
        let skip = self.tune.probe_out() as u8;
        self.ask_latency(Asked::Latency);
        let waiting = Some(Waiting { until: Instant::now() + PATIENCE, skip: Some(skip) });
        self.fake_chest = Some(FakeChest { blocks, cart: None, window, ty, book, waiting, content: None, shown: None, refused: 0 });
    }

    /// Open a written book to read.
    pub(super) fn book_open(&mut self, window: u8, book: &ItemStack) {
        self.fake_chest_restore();
        let at @ [x, y, z] = self.out_of_sight();
        let state = registry().state("lectern", |p| match p {
            "facing" => Some("north"),
            "has_book" => Some("true"),
            _ => None,
        });
        let Some(state) = state else { return };
        self.update_block(x, y, z, state, true);
        let mut lies = Compound::new();
        lies.insert("Book", Tag::Compound(book.to_nbt()));
        self.lectern_told(at, &lies);
        self.lectern = Some(window);
        let pages = book.component("written_book_content").map_or(0, |v| book_pages(v).len() as i32);
        self.fake_chest_waits(vec![at], window, super::blockfx::CONTAINER_LECTERN, Some((lies, pages)));
    }

    /// The player turned to a page. False: not of a book that a plugin shows.
    pub(super) fn book_turned(&mut self, at: [i32; 3], page: i32) -> bool {
        let Some(f) = self.fake_chest.as_mut().filter(|f| f.blocks[0] == at) else { return false };
        let Some((lies, pages)) = f.book.as_mut() else { return false };
        lies.insert("Page", Tag::Int(page.min(*pages - 1).max(0)));
        let lies = lies.clone();
        self.lectern_told(at, &lies);
        true
    }

    /// What the client hears of a lectern with a book on it.
    fn lectern_told(&mut self, [x, y, z]: [i32; 3], lies: &Compound) {
        let Some(actor) = crate::game::blockfx::bedrock_actor("lectern", x, y, z, Some(lies)) else { return };
        self.send(BLOCK_ACTOR_DATA, |b| {
            b.block_pos(x, y, z);
            crate::nbt::write_bedrock_network(&actor, b);
        });
    }

    /// The client answered a latency probe. True when it was the one sent with a chest:
    /// the screen opens now.
    pub(super) fn fake_chest_answer(&mut self) -> bool {
        let Some(w) = self.fake_chest.as_mut().and_then(|f| f.waiting.as_mut()) else { return false };
        match &mut w.skip {
            None => return false,
            Some(0) => {}
            Some(n) => {
                *n -= 1;
                return false;
            }
        }
        match self.closing {
            Some((_, since)) if since.elapsed() < CLOSING => *w = Waiting { until: since + CLOSING, skip: None },
            _ => self.fake_chest_show(),
        }
        true
    }

    /// When a screen or a form has waited long enough, or a picture is due.
    pub(super) fn screens_deadline(&self) -> Option<Instant> {
        let chest = self.fake_chest.as_ref().and_then(|f| f.waiting.as_ref()).map(|w| w.until);
        let form = self.sent_form.as_ref().and_then(|f| f.again);
        chest.into_iter().chain(form).chain(self.pictures_deadline()).min()
    }

    /// Runs after every turn of the connection's loop: a client that does not answer
    /// gets its screen all the same, and one that was busy gets it again.
    pub(super) fn screens_turn(&mut self) {
        let now = Instant::now();
        if self.fake_chest.as_ref().and_then(|f| f.waiting.as_ref()).is_some_and(|w| w.until <= now) {
            self.fake_chest_show();
        }
        if self.sent_form.as_ref().and_then(|f| f.again).is_some_and(|at| at <= now) {
            self.form_send();
        }
    }

    /// The client closed a window, or says it did. True when that changes nothing for the
    /// player: it answers the server's own close, or refuses the chest, which then is shown
    /// again soon.
    pub(super) fn close_is_an_answer(&mut self, window: u8) -> bool {
        let open = self.screen.map(|(w, _)| w);
        if self.closing.is_some_and(|(w, _)| w == window) && open != Some(window) {
            self.closing = None;
            // (A chest that has only waited for this.)
            if self.fake_chest.as_ref().and_then(|f| f.waiting.as_ref()).is_some_and(|w| w.skip.is_none()) && self.fake_chest.as_ref().is_some_and(|f| f.refused == 0) {
                self.fake_chest_show();
            }
            if self.sent_form.as_ref().is_some_and(|f| f.again.is_some() && f.refused == 0) {
                self.form_send();
            }
            return true;
        }
        let Some(f) = self.fake_chest.as_mut().filter(|_| window == NO_WINDOW) else { return false };
        if f.waiting.is_some() {
            return true;
        }
        let [x, y, z] = f.blocks[0].map(|c| c as f64 + 0.5);
        let left = f.cart.is_none() && (self.pos.x - x).abs().max((self.pos.y - y).abs()).max((self.pos.z - z).abs()) > LEFT;
        if left || f.shown.is_none_or(|t| t.elapsed() > REFUSAL) {
            return false;
        }
        let Some(&wait) = AGAIN.get(f.refused) else { return false };
        f.refused += 1;
        f.waiting = Some(Waiting { until: Instant::now() + wait, skip: None });
        true
    }

    /// Whether the client has the screen of this window, so that it answers its close.
    pub(super) fn screen_shown(&self) -> bool {
        self.fake_chest.as_ref().is_none_or(|f| f.waiting.is_none())
    }

    /// Show a form, once the client is done with the screen that just closed.
    pub(super) fn form_open(&mut self, id: u32, json: String) {
        let again = self.closing.map(|(_, since)| since + CLOSING).filter(|&at| at > Instant::now());
        self.sent_form = Some(SentForm { id, json, refused: 0, again });
        if again.is_none() {
            self.form_send();
        }
    }

    fn form_send(&mut self) {
        let Some(f) = self.sent_form.as_mut() else { return };
        f.again = None;
        let (id, json) = (f.id, f.json.clone());
        self.send(MODAL_FORM_REQUEST, |b| {
            b.uvar(id);
            b.str(&json);
        });
    }

    /// A form was answered; `busy`: not by the player, the game had another screen up. True
    /// when it is shown again soon, and so has no answer yet.
    pub(super) fn form_refused(&mut self, id: u32, busy: bool) -> bool {
        let Some(f) = self.sent_form.as_mut().filter(|f| f.id == id) else { return false };
        match AGAIN.get(f.refused).filter(|_| busy) {
            Some(&wait) => {
                f.refused += 1;
                f.again = Some(Instant::now() + wait);
                true
            }
            None => {
                self.sent_form = None;
                false
            }
        }
    }

    fn fake_chest_show(&mut self) {
        let Some(f) = self.fake_chest.as_mut() else { return };
        if f.waiting.take().is_none() {
            return;
        }
        f.shown = Some(Instant::now());
        let content = f.content.clone();
        let (window, ty, [x, y, z], actor) = (f.window, f.ty, f.blocks[0], f.cart.map_or(-1, i64::from));
        self.send(CONTAINER_OPEN, |b| {
            b.u8(window);
            b.u8(ty);
            b.block_pos(x, y, z);
            b.zz64(actor);
        });
        if let Some(content) = content {
            self.screen_content_event(window, &content);
        }
    }

    /// Notes what is in the chest. True when it is not open yet, so that the contents are
    /// sent when it is.
    pub(super) fn fake_chest_keeps(&mut self, window: u8, content: &[ItemStack]) -> bool {
        let Some(f) = self.fake_chest.as_mut().filter(|f| f.window == window) else { return false };
        f.content = Some(content.to_vec());
        f.waiting.is_some()
    }

    /// The same for single slots.
    pub(super) fn fake_chest_keeps_slots(&mut self, window: u8, slots: &[(i16, ItemStack)]) -> bool {
        let Some(f) = self.fake_chest.as_mut().filter(|f| f.window == window) else { return false };
        if let Some(content) = f.content.as_mut() {
            for (i, s) in slots {
                if let Some(slot) = content.get_mut(*i as usize) {
                    *slot = s.clone();
                }
            }
        }
        f.waiting.is_some()
    }

    /// The screen is gone: the client sees the world's own blocks again.
    pub(super) fn fake_chest_restore(&mut self) {
        let Some(f) = self.fake_chest.take() else { return };
        if let Some(cart) = f.cart {
            let (id, body) = mobs::remove(cart);
            return self.send(id, |b| b.bytes(&body));
        }
        for [x, y, z] in f.blocks {
            if !self.loaded.contains(&ChunkPos::of_block(x, z)) {
                continue;
            }
            let state = self.world.get_block(x, y, z);
            self.update_block(x, y, z, state, true);
            if let Some(a) = crate::world::encode::bedrock_block_actor(x, y, z, state, self.world.block_entity(x, y, z).as_ref()) {
                self.send(BLOCK_ACTOR_DATA, |b| {
                    b.block_pos(x, y, z);
                    crate::nbt::write_bedrock_network(&a, b);
                });
            }
        }
    }
}
