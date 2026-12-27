//! What the client is told of its own player's body, which the server's pack draws under the
//! player's eyes (`plugin::own_body`).

use super::*;
use crate::game::inventory;
use crate::plugin::helmet_view;
use crate::plugin::own_body::{Plain, Seen, TELL, latest};

/// How often a client is told again. The game keeps what it was told with the player's body, and
/// makes that anew when it likes to.
const AGAIN: Duration = Duration::from_secs(5);

/// What the client was told last by an expression, and how many different ones it got: each has its
/// number in it (`plugin::own_body::latest`).
#[derive(Default)]
pub(super) struct Told<T> {
    pub nth: u32,
    last: Option<T>,
}

impl<T: PartialEq> Told<T> {
    /// The number to tell this with: a new one unless it is what was told last.
    fn number(&mut self, now: T) -> u32 {
        if self.last.as_ref() != Some(&now) {
            self.nth += 1;
            self.last = Some(now);
        }
        self.nth
    }
}

pub(super) struct OwnBody {
    pub shown: bool,
    /// When the client is told the next time. None: at once.
    pub due: Option<Instant>,
    pub told: Told<Vec<(String, String)>>,
    /// What the player wore as it was told last: chest, legs and feet.
    worn: [ItemStack; 3],
    /// The skin `plain` was made from.
    skin: Option<Arc<BedrockProfile>>,
    plain: Option<Plain>,
}

impl Default for OwnBody {
    fn default() -> OwnBody {
        OwnBody { shown: true, due: None, told: Default::default(), worn: [ItemStack::EMPTY; 3], skin: None, plain: None }
    }
}

/// What the client was told last of its player's helmet, and when it is told the next time.
#[derive(Default)]
pub(super) struct HelmetView {
    pub due: Option<Instant>,
    pub told: Told<usize>,
    /// What is on the head, and all else that may have a picture (`WATCHED`) where packs have some.
    worn: ItemStack,
    others: [ItemStack; 5],
}

/// Where else things may be that one looks through, besides the head and the hand.
const WATCHED: [usize; 4] = [inventory::CHEST, inventory::LEGS, inventory::FEET, inventory::OFFHAND];

impl Conn {
    pub(super) fn own_body_turn(&mut self) {
        if self.stage != Stage::Playing || !crate::plugin::content::get().is_some_and(|c| c.own_body_on_bedrock) {
            return;
        }
        let worn = [inventory::CHEST, inventory::LEGS, inventory::FEET];
        let same = worn.iter().zip(&self.own_body.worn).all(|(&i, s)| self.inv[i].0 == *s);
        let now = Instant::now();
        if same && self.own_body.due.is_some_and(|due| due > now) {
            return;
        }
        self.own_body.due = Some(now + AGAIN);
        self.own_body.worn = worn.map(|i| self.inv[i].0.clone());
        let known = match (&self.own_body.skin, &self.profile) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !known {
            self.own_body.skin = self.profile.clone();
            self.own_body.plain = self.profile.as_ref().and_then(|p| super::super::skin::plain(&p.skin.encoded()));
        }
        let armour = [&self.own_body.worn[0], &self.own_body.worn[1], &self.own_body.worn[2]];
        let set = Seen { shown: self.own_body.shown, plain: self.own_body.plain, armour }.variables();
        let told = latest("v.flint_own_nth", self.own_body.told.number(set.clone()), &set);
        let (packet, body) = super::super::held::animate(self.id, TELL, &told);
        self.send(packet, |b| b.bytes(&body));
    }

    /// The same for what the player's helmet looks like from inside (`plugin::helmet_view`).
    pub(super) fn helmet_view_turn(&mut self) {
        let Some(c) = crate::plugin::content::get().filter(|c| self.stage == Stage::Playing && c.views_on_bedrock) else { return };
        let hand = self.hotbar as usize;
        let head = &self.inv[inventory::HEAD].0;
        let others = WATCHED.into_iter().chain([hand]).map(|i| &self.inv[i].0);
        let same = *head == self.helmet_view.worn && (c.views_of_packs.is_empty() || others.clone().eq(&self.helmet_view.others));
        let now = Instant::now();
        if same && self.helmet_view.due.is_some_and(|due| due > now) {
            return;
        }
        self.helmet_view.due = Some(now + AGAIN);
        self.helmet_view.worn = head.clone();
        if !c.views_of_packs.is_empty() {
            self.helmet_view.others = std::array::from_fn(|n| self.inv[WATCHED.get(n).copied().unwrap_or(hand)].0.clone());
        }
        let view = helmet_view::seen_through(|i| &self.inv[i].0, hand);
        let mut b = Vec::with_capacity(16);
        b.uvar64(self.id as u64);
        b.uvar(1);
        super::super::mobs::meta_int(&mut b, helmet_view::NUMBER, view as i32 + 1);
        b.uvar(0); // no properties
        b.uvar(0);
        b.uvar64(0); // tick
        self.send(SET_ACTOR_DATA, |p| p.bytes(&b));
        let told = helmet_view::expression(view, self.helmet_view.told.number(view));
        let (packet, body) = super::super::held::animate(self.id, helmet_view::TELL, &told);
        self.send(packet, |b| b.bytes(&body));
    }

    pub(super) fn show_own_body(&mut self, shown: bool) {
        self.own_body.shown = shown;
        self.own_body.due = None;
    }
}
