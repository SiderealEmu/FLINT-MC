//! What plugins say about the results of crafting grids and work blocks (plugin API 0.72).
//!
//! A screen works out its result in the middle of a click, where nobody can be asked. So a
//! result nobody has judged yet stays away: the slot is empty, and the question waits in
//! `Judge::open` until the click is done. The game loop asks (sim/plugin_screens.rs), puts the
//! answer into `Judge::said` and has the screen look again.

use super::*;

/// What an unanswered question makes of a Bedrock request: it is done again after the answer.
pub const ASK: &str = "plugins have not judged that result yet";

/// More answers than this are not kept: the oldest goes.
const KEPT: usize = 32;

/// A result, and what it would be made of.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// The grid's slots, or the work block's.
    pub inputs: Vec<ItemStack>,
    pub result: ItemStack,
    /// Levels an anvil takes for it (0 elsewhere).
    pub cost: i32,
}

impl Question {
    /// Whether an answer to this one goes for the other: how many of each thing lie there is
    /// not looked at, or each craft of a stack would be asked for.
    fn same(&self, q: &Question) -> bool {
        let alike = |(a, b): (&ItemStack, &ItemStack)| a.is_empty() == b.is_empty() && (a.is_empty() || a.stacks_with(b));
        (&self.result, self.cost) == (&q.result, q.cost) && self.inputs.len() == q.inputs.len() && self.inputs.iter().zip(&q.inputs).all(alike)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Judge {
    /// The answers in this screen: what comes out for how many levels (None: nothing does).
    said: Vec<(Question, Option<(ItemStack, i32)>)>,
    /// What is still to be asked.
    pub open: Option<Question>,
    /// A Bedrock player got something else than their client worked out.
    pub surprise: bool,
}

impl Judge {
    /// Something else is about to be done on the screen: only what is said of the result that
    /// lies there still counts.
    pub fn go_on(&mut self, there: &ItemStack) {
        self.said.retain(|(_, a)| a.as_ref().is_some_and(|(s, _)| s == there));
        self.open = None;
    }

    pub fn answer(&mut self, q: Question, a: Option<(ItemStack, i32)>) {
        self.open = None;
        self.said.retain(|(k, _)| !k.same(&q));
        if self.said.len() >= KEPT {
            self.said.remove(0);
        }
        self.said.push((q, a));
    }
}

/// What one button of an enchanting table offers: for which level (0: nothing), and what.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offer {
    pub level: i32,
    pub list: Vec<(u16, i32)>,
}

/// What lies in an enchanting table where plugins have a say (plugin API 0.73), and what they made
/// of it: nothing is offered before they were asked.
#[derive(Clone, Debug)]
pub struct Table {
    pub item: ItemStack,
    pub seed: i32,
    pub bookcases: i32,
    /// The buttons, and the screen's numbers for them (`Work::offers`).
    pub says: Option<([Offer; 3], [i32; 10])>,
}

/// The numbers of an enchanting table that offers nothing.
pub fn no_offers(seed: i32) -> [i32; 10] {
    [0, 0, 0, seed, -1, -1, -1, -1, -1, -1]
}

impl work::Work {
    /// The enchanting table's numbers for an item.
    pub(super) fn offers_for(&mut self, item: &ItemStack) -> [i32; 10] {
        if !self.table_asks || item.is_empty() {
            self.table = None;
            return usual_offers(self.seed, self.bookcases, item);
        }
        let same = |t: &Table| t.item == *item && (t.seed, t.bookcases) == (self.seed, self.bookcases);
        if !self.table.as_deref().is_some_and(same) {
            self.table = Some(Box::new(Table { item: item.clone(), seed: self.seed, bookcases: self.bookcases, says: None }));
        }
        self.table.as_ref().and_then(|t| t.says.as_ref()).map_or(no_offers(self.seed), |(_, numbers)| *numbers)
    }

    /// What button `i` of the enchanting table gives.
    pub fn offered(&self, i: usize, item: &ItemStack) -> Vec<(u16, i32)> {
        match self.table.as_deref() {
            Some(t) => t.says.as_ref().map(|(offers, _)| offers[i].list.clone()).unwrap_or_default(),
            None => crate::game::enchant::table_list(self.seed, item, i, self.offers[i]),
        }
    }
}

/// What the game itself offers for an item.
pub fn usual_offers(seed: i32, bookcases: i32, item: &ItemStack) -> [i32; 10] {
    let o = crate::game::enchant::offers(seed, bookcases, item);
    [o.costs[0], o.costs[1], o.costs[2], seed, o.clue[0], o.clue[1], o.clue[2], o.level[0], o.level[1], o.level[2]]
}

impl Menu {
    /// Whether plugins judge what comes out of this screen from now on.
    pub fn set_judged(&mut self, on: bool) {
        match (&self.judge, on) {
            (None, true) => self.judge = Some(Box::default()),
            (Some(_), false) => self.judge = None,
            _ => {}
        }
    }

    /// The question that came up, if one did.
    pub fn question(&self) -> Option<&Question> {
        self.judge.as_ref()?.open.as_ref()
    }

    /// A drag that a plugin does not let end is over.
    pub fn end_drag(&mut self) {
        self.drag = Drag::default();
    }
}

impl View<'_> {
    /// Something is about to be done on this screen.
    pub fn judge_anew(&mut self) {
        if self.menu.judge.is_none() {
            return;
        }
        let there = match (self.menu.grid(), work::result_slot(self.menu.kind)) {
            (Some((_, _, res)), _) => self.at(res).clone(),
            (_, Some(o)) => self.own(o),
            _ => return,
        };
        if let Some(j) = &mut self.menu.judge {
            j.go_on(&there);
        }
    }

    /// Every slot of a screen as its window numbers them: what is in it, and which of the
    /// player's own slots it is, if it is one.
    pub fn window(&self) -> Vec<(ItemStack, Option<usize>)> {
        self.menu.slots.iter().map(|s| (self.at(s.at).clone(), if let At::Inv(n) = s.at { Some(n) } else { None })).collect()
    }

    /// The slots of a screen that hold things of their own, by their number in `cont` or `own`:
    /// what is in them, leaving out the preview of a result.
    pub fn screen_items(&self) -> Vec<(usize, ItemStack)> {
        let small = if self.menu.kind == MenuKind::Inventory { CRAFT..RESULT } else { 0..0 };
        let preview = match (self.menu.grid(), self.menu.kind) {
            (Some((_, _, At::Own(o))), _) => Some(o),
            (_, k) => work::result_slot(k),
        };
        if !self.cont.is_empty() {
            return self.cont.iter().cloned().enumerate().collect();
        }
        let own = self.menu.own.iter().cloned().enumerate().filter(|(i, _)| Some(*i) != preview);
        small.map(|i| (i - CRAFT, self.inv.slots[i].clone())).chain(own).collect()
    }

    /// What plugins make of a result, and of the levels it costs. Nothing, if they do not want
    /// it or have not been asked.
    pub(super) fn judged(&mut self, inputs: Vec<ItemStack>, result: ItemStack, cost: i32) -> (ItemStack, i32) {
        let Some(j) = self.menu.judge.as_deref_mut().filter(|_| !result.is_empty()) else { return (result, cost) };
        let q = Question { inputs, result, cost };
        match j.said.iter().find(|(k, _)| k.same(&q)) {
            Some((_, a)) => a.clone().unwrap_or_default(),
            None => {
                j.open.get_or_insert(q);
                Default::default()
            }
        }
    }

    /// The same inside a Bedrock request, which fails without a result.
    pub(super) fn judged_now(&mut self, inputs: Vec<ItemStack>, result: ItemStack) -> Result<ItemStack, &'static str> {
        let was = result.clone();
        let (out, _) = self.judged(inputs, result, 0);
        if out.is_empty() && !was.is_empty() {
            return Err(if self.menu.question().is_some() { ASK } else { "a plugin does not let them make that" });
        }
        self.surprised(&was, &out);
        Ok(out)
    }

    /// The client worked out `was` and gets `out`.
    pub(super) fn surprised(&mut self, was: &ItemStack, out: &ItemStack) {
        if was != out
            && let Some(j) = self.menu.judge.as_deref_mut()
        {
            j.surprise = true;
        }
    }

    pub(super) fn surprise(&self) -> bool {
        self.menu.judge.as_ref().is_some_and(|j| j.surprise)
    }

    /// Work out the result again: a question about it has been answered.
    pub fn judge_again(&mut self) {
        self.update_result();
        match self.menu.kind {
            // (These two only look at their input again when it is another one.)
            MenuKind::Stonecutter => self.stonecutter_result(),
            k if k.is_work() && k != MenuKind::Merchant => self.work_changed(),
            _ => {}
        }
    }
}
