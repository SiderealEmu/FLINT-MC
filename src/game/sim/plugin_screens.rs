//! What players do on the game's own screens, what comes out of grids and work blocks, and what
//! hoppers move: plugins are asked first (plugin API 0.72).
//!
//! What a click will move is found out by doing it on a copy, as with a plugin's own menus
//! (plugin_slots.rs). Results are asked about after the click that made them come up: see
//! menu/judge.rs.

use super::plugin_drops::Told;
use super::plugins::{api_pos, api_stack};
use super::*;
use crate::game::inventory::{self, Drops};
use crate::game::menu::judge::{ASK, Question};
use crate::game::menu::{MenuKind, Store, View};
use crate::plugin::{self as pl, DataHolder, Ev, ScreenSlot, Verdict};

/// The most levels an anvil takes, whatever a plugin says.
const MOST_LEVELS: u32 = 1000;

/// How often one thing done on a screen waits for a plugin.
const ROUNDS: usize = 4;

/// What was done on a screen.
pub(super) trait Deed {
    /// What it threw out into the world.
    fn thrown(&self) -> &[ItemStack] {
        &[]
    }
    /// The same, taken away to be thrown.
    fn let_go(&mut self) -> Drops {
        Drops::new()
    }
    /// Whether it could not be done before plugins have said what comes out.
    fn waits(&self) -> bool {
        false
    }
}

impl Deed for () {}
impl Deed for bool {}

impl Deed for Drops {
    fn thrown(&self) -> &[ItemStack] {
        self
    }
    fn let_go(&mut self) -> Drops {
        std::mem::take(self)
    }
}

impl Deed for (bool, Drops) {
    fn thrown(&self) -> &[ItemStack] {
        &self.1
    }
    fn let_go(&mut self) -> Drops {
        std::mem::take(&mut self.1)
    }
}

impl<T> Deed for Result<(T, Drops), &'static str> {
    fn thrown(&self) -> &[ItemStack] {
        self.as_ref().map_or(&[], |(_, d)| d)
    }
    fn let_go(&mut self) -> Drops {
        self.as_mut().map_or(Drops::new(), |(_, d)| std::mem::take(d))
    }
    fn waits(&self) -> bool {
        matches!(self, Err(ASK))
    }
}

/// What something done on a screen would come to.
struct Rehearsal {
    changes: Vec<(ScreenSlot, ItemStack, ItemStack)>,
    thrown: Vec<ItemStack>,
    waits: Option<Question>,
}

impl Rehearsal {
    fn moves(&self) -> bool {
        !self.changes.is_empty() || !self.thrown.is_empty()
    }

    fn same(&self, o: &Rehearsal) -> bool {
        let what = |r: &Rehearsal| r.changes.iter().map(|(_, a, b)| (a.clone(), b.clone())).collect::<Vec<_>>();
        self.thrown == o.thrown && o.waits.is_none() && what(self) == what(o)
    }
}

/// Everything there is on a screen, in the player's inventory and on their pointer.
fn lying(v: &View) -> Vec<(ScreenSlot, ItemStack)> {
    let mine = v.inv.slots[..inventory::CRAFT].iter().cloned().enumerate().map(|(i, s)| (ScreenSlot::Inventory(i as u32), s));
    let theirs = v.screen_items().into_iter().map(|(i, s)| (ScreenSlot::Screen(i as u32), s));
    mine.chain(theirs).chain([(ScreenSlot::Cursor, v.inv.cursor.clone())]).collect()
}

impl Sim {
    // ---------- what players move ----------

    /// Do something on a player's screen, if plugins let them. None: they do not, and nothing
    /// has happened.
    pub(super) fn use_screen<R: Deed>(&mut self, id: i32, act: impl Fn(&mut View) -> R) -> Option<R> {
        let asks = self.plugins.wants(Ev::MoveItems) && self.plugin_menu(id).is_none();
        if self.results_judged(id) {
            self.on_view(id, |v| v.judge_anew());
        }
        for _ in 0..ROUNDS {
            if asks {
                let will = self.rehearse(id, &act)?;
                if let Some(q) = will.waits {
                    if let Some(j) = self.players.get_mut(&id).and_then(|p| p.menu.judge.as_mut()) {
                        j.open = Some(q);
                    }
                    if self.ask_results(id) {
                        continue;
                    }
                    return None;
                }
                if will.moves() && !(self.may_move(id, &will.changes, &will.thrown) && self.rehearse(id, &act).is_some_and(|now| now.same(&will))) {
                    if let Some(p) = self.players.get_mut(&id) {
                        p.menu.end_drag();
                    }
                    return None;
                }
            }
            // (Plugins are asked about a click as a whole.)
            let by_rounds = !asks && !self.results_judged(id);
            let begin = |s: &mut Sim, by_rounds| s.players.get_mut(&id).map(|p| (p.menu.by_rounds, p.menu.again) = (by_rounds, None));
            begin(self, by_rounds);
            let mut r = self.on_view_untold(id, &act)?;
            for d in r.let_go() {
                self.toss(id, d);
            }
            // `AbstractContainerMenu.doClick`: with the shift key, once more for as long as it gives the same.
            for _ in 0..200 {
                let Some(p) = self.players.get(&id).filter(|p| p.menu.again.is_some()) else { break };
                // (These tell of each, `StonecutterMenu.quickMoveStack`.)
                if matches!(p.menu.kind, MenuKind::Stonecutter | MenuKind::Cartography) {
                    self.tell_inventory(id);
                }
                self.on_view_untold(id, &act)?;
            }
            begin(self, false);
            self.tell_inventory(id);
            if !self.ask_results(id) || !r.waits() {
                return Some(r);
            }
        }
        None
    }

    fn rehearse<R: Deed>(&self, id: i32, act: &impl Fn(&mut View) -> R) -> Option<Rehearsal> {
        let p = self.players.get(&id)?;
        let mut cont = gather(&self.containers, &self.mobs.list, &p.ender, &self.guest_items(id), &p.menu);
        let (mut inv, mut menu) = (p.inv.clone(), p.menu.clone());
        crafter_view(&self.containers, &mut menu, &cont);
        menu.work.xp_level = p.xp_level;
        menu.set_judged(self.results_judged(id));
        menu.work.table_asks = self.table_asks(id);
        let mut v = View::new(&mut inv, &mut cont, &mut menu, p.gamemode == 1);
        v.only = p.limited_crafting.then_some(&p.book.known);
        let before = lying(&v);
        let r = act(&mut v);
        let after = lying(&v);
        let changes = before.into_iter().zip(after).filter(|(a, b)| a.1 != b.1).map(|((slot, a), (_, b))| (slot, a, b)).collect();
        let waits = if r.waits() { v.menu.question().cloned() } else { None };
        Some(Rehearsal { changes, thrown: r.thrown().to_vec(), waits })
    }

    fn may_move(&mut self, id: i32, changes: &[(ScreenSlot, ItemStack, ItemStack)], thrown: &[ItemStack]) -> bool {
        let (Some(player), Some(p)) = (self.api_player(id), self.players.get(&id)) else { return false };
        let entity = p.menu.sources.iter().find_map(|s| if let Store::Entity(e) | Store::Mount(e) = s { Some(*e) } else { None });
        let place = (p.menu.block.map(|b| api_pos(b, self.dim())), entity.or_else(|| self.trading_with(id)));
        let screen = p.menu.kind.name();
        let changes: Vec<pl::SlotChange> =
            changes.iter().map(|(slot, a, b)| pl::SlotChange { slot: *slot, before: api_stack(a), after: api_stack(b) }).collect();
        let thrown: Vec<pl::ItemStack> = thrown.iter().filter_map(api_stack).collect();
        self.with_plugins(|rt, h| rt.on_move_items(h, &player, screen, place, &changes, &thrown)).unwrap_or(true) && self.players.contains_key(&id)
    }

    /// Whether plugins let a player have this out of nowhere, in a slot of their inventory or
    /// dropped (None): the creative inventory of a Java client.
    pub(super) fn creative_may(&mut self, id: i32, slot: Option<usize>, item: &ItemStack) -> bool {
        if !self.plugins.wants(Ev::MoveItems) {
            return true;
        }
        let Some(p) = self.players.get(&id) else { return false };
        let place = match slot {
            None if item.is_empty() => return true,
            None => return self.may_move(id, &[], std::slice::from_ref(item)),
            Some(i) if i < inventory::CRAFT => ScreenSlot::Inventory(i as u32),
            Some(i) if i < inventory::RESULT => ScreenSlot::Screen((i - inventory::CRAFT) as u32),
            Some(_) => return true,
        };
        let was = slot.map(|i| p.inv.slots[i].clone()).unwrap_or_default();
        was == *item || self.may_move(id, &[(place, was, item.clone())], &[])
    }

    // ---------- what comes out ----------

    /// Whether plugins judge the results on a player's screen.
    pub(super) fn results_judged(&self, id: i32) -> bool {
        self.plugins.subscribed(Ev::PrepareResult) && self.plugin_menu(id).is_none() && self.players.get(&id).is_some_and(|p| p.menu.kind != MenuKind::Merchant)
    }

    /// Ask plugins about the result that came up on a player's screen, and show what they say.
    /// Whether there was one to ask about, and somebody to ask.
    pub(super) fn ask_results(&mut self, id: i32) -> bool {
        let mut asked = self.ask_table(id);
        for _ in 0..ROUNDS {
            let Some((q, kind, block)) = self.players.get(&id).and_then(|p| Some((p.menu.question()?.clone(), p.menu.kind, p.menu.block))) else { break };
            let told = Told::new([q.result.clone()]);
            let (Some(player), Some(item)) = (self.api_player(id), told.list().pop()) else { break };
            let at = block.map(|b| api_pos(b, self.dim()));
            let inputs: Vec<Option<pl::ItemStack>> = q.inputs.iter().map(api_stack).collect();
            let made = pl::Made { item, levels: q.cost.max(0) as u32 };
            let Some(verdict) = self.with_plugins(|rt, h| rt.on_prepare_result(h, &player, kind.name(), at, &inputs, made)) else { break };
            let answer = match verdict {
                Verdict::Usual => Some((q.result.clone(), q.cost)),
                Verdict::Nothing => None,
                Verdict::Other(m) => told.back(&mut [false], &m.item).map(|(_, s)| {
                    let levels = if kind == MenuKind::Anvil { m.levels.clamp(1, MOST_LEVELS) } else { 0 };
                    (s.with_count(s.count.min(s.max_stack())), levels as i32)
                }),
            };
            // (The plugin may have closed the screen, or taken something away from it.)
            let Some(p) = self.players.get_mut(&id).filter(|p| p.menu.question() == Some(&q)) else { break };
            if let Some(j) = &mut p.menu.judge {
                j.answer(q, answer);
            }
            self.on_view(id, |v| v.judge_again());
            asked = true;
        }
        asked
    }

    /// A Bedrock client worked out something else than what came out of its request.
    pub(super) fn screen_surprise(&mut self, id: i32) {
        let Some(p) = self.players.get_mut(&id) else { return };
        if p.menu.judge.as_mut().is_some_and(|j| std::mem::take(&mut j.surprise)) {
            // (The screen alone would leave out their own slots.)
            p.inv.all_dirty();
            self.resync(id);
        }
    }

    /// Results that came up while no plugin could be asked, in the middle of a plugin's call.
    pub(super) fn ask_late_results(&mut self) {
        if !self.plugins.subscribed(Ev::PrepareResult) && !self.plugins.subscribed(Ev::PrepareEnchant) {
            return;
        }
        let waits = |p: &&Player| p.menu.question().is_some() || p.menu.work.table.as_ref().is_some_and(|t| t.says.is_none());
        let late: Vec<i32> = self.players.all().filter(waits).map(|p| p.snap.id).collect();
        if late.is_empty() {
            return;
        }
        let here = self.dim();
        for id in late {
            self.enter_player(id);
            self.ask_results(id);
        }
        self.enter(here);
    }

    // ---------- hoppers ----------

    /// Whether plugins let an item go from one place into another.
    pub(super) fn hopper_may(&mut self, from: DataHolder, to: DataHolder, item: &ItemStack) -> bool {
        let Some(item) = api_stack(item) else { return true };
        let may = self.with_plugins(|rt, h| rt.on_hopper_move(h, from, to, &item)).unwrap_or(true);
        self.plugins.hopper_kept |= !may;
        may
    }

    /// Whether a cart with a hopper was kept from what it takes a moment ago: it has no pause of
    /// its own between two tries, and would ask in every tick.
    pub(super) fn cart_rests(&self, id: i32) -> bool {
        self.plugins.cart_rests.get(&id).is_some_and(|until| self.tick < *until)
    }

    /// A cart had its turn.
    pub(super) fn cart_had_turn(&mut self, id: i32, pause: u64) {
        if std::mem::take(&mut self.plugins.hopper_kept) {
            let now = self.tick;
            self.plugins.cart_rests.retain(|_, until| now < *until);
            self.plugins.cart_rests.insert(id, now + pause);
        }
    }
}
