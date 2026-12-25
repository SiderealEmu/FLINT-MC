//! What the game is about to do by itself, and what plugins make of it (plugin API 0.73): what
//! machines make and enchanting tables offer, things that wear down, mobs that turn into others
//! and dropped items that vanish.

use super::plugin_drops::Told;
use super::plugins::{api_pos, api_stack, state_string};
use super::*;
use crate::data::start_files::full;
use crate::game::enchant;
use crate::game::menu::judge::{self, Offer};
use crate::game::mob::Mob;
use crate::plugin::{self as pl, Ev, Say};
use crate::world::is_nether_portal;

/// The most levels a button of an enchanting table asks for: the client reads a short.
const MOST_LEVELS: u32 = i16::MAX as u32;

/// How many ticks a mob that a plugin kept from changing stays what it is.
const KEPT: u64 = 100;

impl Sim {
    // ---------- machines ----------

    /// What comes out of a furnace or a brewing stand in this tick, if one is done.
    pub(super) fn machine_says(&mut self, pos: [i32; 3], fuel: Option<i32>) -> Say<Vec<ItemStack>> {
        if !self.plugins.wants(Ev::PrepareMake) {
            return Say::Usual;
        }
        match self.containers.get(&pos).and_then(|c| c.machine.as_ref()?.makes_next(&c.items, fuel)) {
            Some((used, made)) => self.plugins_make(pos, &used, &made),
            None => Say::Usual,
        }
    }

    /// The same for each place on a campfire.
    pub(super) fn campfire_says(&mut self, pos: [i32; 3], lit: bool) -> [Say<Vec<ItemStack>>; 4] {
        let mut says = [const { Say::Usual }; 4];
        if !lit || !self.plugins.wants(Ev::PrepareMake) {
            return says;
        }
        for (i, say) in says.iter_mut().enumerate() {
            let done = |c: &BlockInv| match &c.machine {
                Some(crate::game::machine::Machine::Campfire(f)) => f.progress[i] + 1 >= f.total[i] && !c.items[i].is_empty(),
                _ => false,
            };
            if let Some(raw) = self.containers.get(&pos).filter(|c| done(c)).map(|c| c.items[i].clone()) {
                let made = campfire::cooks_to(&raw);
                *say = self.plugins_make(pos, &[raw], &[made]);
            }
        }
        says
    }

    /// What plugins have a machine make of what it uses. (Something they name that is no item
    /// is nothing.)
    pub(super) fn plugins_make(&mut self, pos: [i32; 3], used: &[ItemStack], made: &[ItemStack]) -> Say<Vec<ItemStack>> {
        if !self.plugins.wants(Ev::PrepareMake) {
            return Say::Usual;
        }
        let told = Told::new(made.iter().cloned());
        let used: Vec<pl::ItemStack> = used.iter().filter_map(api_stack).collect();
        let (at, block) = (api_pos(pos, self.dim()), state_string(self.bs(pos)));
        match self.with_plugins(|rt, h| rt.on_prepare_make(h, at, &block, &used, told.list())) {
            None | Some(Say::Usual) => Say::Usual,
            Some(Say::Nothing) => Say::Nothing,
            Some(Say::Other(list)) => {
                let mut taken = vec![false; made.len()];
                let item = |s: &pl::ItemStack| told.back(&mut taken, s).map(|(_, s)| s.with_count(s.count.min(s.max_stack()))).unwrap_or_default();
                Say::Other(list.iter().map(item).collect())
            }
        }
    }

    // ---------- enchanting tables ----------

    /// Whether plugins have a say in what an enchanting table offers a player.
    pub(super) fn table_asks(&self, id: i32) -> bool {
        self.plugins.subscribed(Ev::PrepareEnchant)
            && self.players.get(&id).is_some_and(|p| p.menu.kind == MenuKind::Enchanting)
            && self.plugin_menu(id).is_none()
    }

    /// Ask plugins what the enchanting table on a player's screen offers for what lies in it, if
    /// they were not asked yet. Whether they were now.
    pub(super) fn ask_table(&mut self, id: i32) -> bool {
        let open = |p: &Player| Some((p.menu.work.table.as_deref().filter(|t| t.says.is_none())?.clone(), p.menu.block));
        let Some((t, block)) = self.players.get(&id).and_then(open) else { return false };
        let (Some(player), Some(item)) = (self.api_player(id), api_stack(&t.item)) else { return false };
        let usual = judge::usual_offers(t.seed, t.bookcases, &t.item);
        let mut numbers = judge::no_offers(t.seed);
        let mut offers: [Offer; 3] = std::array::from_fn(|i| {
            let list = if usual[i] > 0 { enchant::table_list(t.seed, &t.item, i, usual[i]) } else { Vec::new() };
            Offer { level: usual[i], list }
        });
        // (The enchantment the button's tooltip names comes first.)
        let told: Vec<pl::EnchantOffer> = offers.iter().enumerate().map(|(i, o)| api_offer(o, usual[4 + i])).collect();
        let at = block.map(|b| api_pos(b, self.dim()));
        let shelves = t.bookcases.max(0) as u32;
        let Some(says) = self.with_plugins(|rt, h| rt.on_prepare_enchant(h, &player, at, &item, shelves, told.clone())) else { return false };
        match says {
            Say::Usual => numbers = usual,
            Say::Nothing => offers = Default::default(),
            Say::Other(list) => {
                for (i, offer) in offers.iter_mut().enumerate() {
                    let other = list.get(i);
                    if other.is_some_and(|o| same_offer(o, &told[i])) {
                        [numbers[i], numbers[4 + i], numbers[7 + i]] = [usual[i], usual[4 + i], usual[7 + i]];
                        continue;
                    }
                    *offer = other.map(game_offer).unwrap_or_default();
                    if let Some(&(named, level)) = offer.list.first() {
                        [numbers[i], numbers[4 + i], numbers[7 + i]] = [offer.level, named as i32, level];
                    }
                }
            }
        }
        // (The plugin may have closed the screen, or taken the item out of it.)
        let same = |k: &judge::Table| k.says.is_none() && k.item == t.item && (k.seed, k.bookcases) == (t.seed, t.bookcases);
        let Some(k) = self.players.get_mut(&id).and_then(|p| p.menu.work.table.as_deref_mut()).filter(|k| same(k)) else { return false };
        k.says = Some((offers, numbers));
        self.on_view(id, |v| v.judge_again());
        true
    }

    // ---------- things that wear down ----------

    /// What a player's things are to wear by since their last tick, once plugins had their say.
    pub(super) fn plugin_item_wear(&mut self, id: i32) {
        let asks = self.plugins.subscribed(Ev::ItemWear);
        let Some(p) = self.players.get_mut(&id) else { return };
        p.wear_asks = asks;
        if p.wear_asked.is_empty() {
            return;
        }
        let mut all: Vec<(usize, ItemStack, i32)> = Vec::new();
        for (slot, item, n) in std::mem::take(&mut p.wear_asked) {
            match all.iter_mut().find(|(s, i, _)| *s == slot && *i == item) {
                Some((.., sum)) => *sum += n,
                None => all.push((slot, item, n)),
            }
        }
        for (slot, item, n) in all {
            // (Where it was, or wherever they put it since.)
            let place = |p: &Player| [slot].into_iter().chain(0..p.inv.slots.len()).find(|&i| p.inv.slots[i] == item);
            let Some(slot) = self.players.get(&id).and_then(place) else { continue };
            let left = (item.max_damage() as u32).saturating_sub(item.damage() as u32);
            let told = self.api_player(id).zip(api_stack(&item));
            let says = told.and_then(|(p, item)| self.with_plugins(|rt, h| rt.on_item_wear(h, &p, &item, n as u32, left)));
            let n = match says {
                None | Some(Say::Usual) => n,
                Some(Say::Nothing) => 0,
                Some(Say::Other(n)) => n.min(u16::MAX as u32) as i32,
            };
            if n > 0
                && let Some(p) = self.players.get_mut(&id).filter(|p| p.inv.slots[slot] == item)
            {
                wear_by(p, slot, n);
            }
        }
    }

    // ---------- mobs that change ----------

    /// Whether a mob may turn into another, which has everything that was its own by now. If not,
    /// it gets that back and stays, for a while without being asked again.
    pub(super) fn plugin_transform(&mut self, from: i32, into: &mut Mob) -> bool {
        // (Slimes that split are not told.)
        if !self.plugins.wants(Ev::Transform) || self.mobs.list.get(&from).is_none_or(|m| m.ty == into.ty) {
            return true;
        }
        let Some(mob) = self.api_entity(from) else { return true };
        let what = full(into.t.name);
        if self.with_plugins(|rt, h| rt.on_transform(h, &mob, &what)).unwrap_or(true) {
            return true;
        }
        let now = self.world.game_time();
        let Some(m) = self.mobs.list.get_mut(&from) else { return false };
        for (mine, theirs) in m.equipment.iter_mut().zip(&mut into.equipment) {
            if mine.is_empty() {
                *mine = std::mem::take(theirs);
            }
        }
        m.equipment_dirty = true;
        if let Some(l) = into.rare_mut().and_then(|r| r.leash.take()) {
            mob::leash::attach(m, l);
        }
        m.removed = false;
        // (Who has its tags may have forgotten it meanwhile.)
        m.tags.names_mut();
        m.stays_until = now + KEPT;
        if m.dead || m.health <= 0.0 {
            self.with_mob(from, |m, cx| mob::combat::falls_dead(m, cx));
        }
        false
    }

    // ---------- dropped items ----------

    /// A mob is about to pick up an item: false when a plugin has it leave that, or did a moment ago.
    pub(super) fn plugin_mob_pickup(&mut self, mob: i32, item: i32) -> bool {
        let now = self.worlds.overworld.game_time();
        if self.plugins.left_lying.get(&(mob, item)).is_some_and(|&until| now < until) {
            return false;
        }
        let Some(stack) = self.entities.get(&item).and_then(|e| if let super::Body::Item { stack, .. } = &e.body { api_stack(stack) } else { None }) else {
            return true;
        };
        let Some(m) = self.api_entity(mob) else { return true };
        let takes = self.with_plugins(|rt, h| rt.on_mob_pickup(h, &m, &stack, item)).unwrap_or(true);
        if !takes {
            self.plugins.left_lying.retain(|_, until| now < *until);
            self.plugins.left_lying.insert((mob, item), now + 100);
        }
        takes
    }

    /// Whether a dropped item that has lain there long enough vanishes.
    pub(super) fn plugin_despawn(&mut self, id: i32) -> bool {
        if !self.plugins.wants(Ev::ItemDespawn) {
            return true;
        }
        let Some(item) = self.api_entity(id) else { return true };
        self.with_plugins(|rt, h| rt.on_item_despawn(h, &item)).unwrap_or(true)
    }

    // ---------- portals ----------

    pub(super) fn plug_portal_exit(&mut self, pos: pl::BlockPos) -> Result<Option<pl::BlockPos>, String> {
        self.plug_enter(pos.dimension)?;
        let from = self.dim();
        let to = if from == Dim::Nether { Dim::Overworld } else { Dim::Nether };
        if !to.there() || !matches!(from, Dim::Nether | Dim::Overworld) {
            return Ok(None);
        }
        let approx = self.approximate_exit([pos.x as f64 + 0.5, pos.y as f64, pos.z as f64 + 0.5], from, to);
        self.enter(to);
        // (The nearest block may be one further up.)
        let foot = |mut p: [i32; 3]| {
            while is_nether_portal(self.bs([p[0], p[1] - 1, p[2]])) {
                p[1] -= 1;
            }
            p
        };
        let found = self.find_exit_portal(to, approx).map(foot);
        self.enter(from);
        Ok(found.map(|p| api_pos(p, to)))
    }
}

/// An offer as plugins are told it, with this enchantment first.
fn api_offer(o: &Offer, first: i32) -> pl::EnchantOffer {
    let (named, rest): (Vec<_>, Vec<_>) = o.list.iter().partition(|(e, _)| *e as i32 == first);
    let api = |(e, level): (u16, i32)| pl::Enchantment { id: full(enchant::all()[e as usize].key), level: level.clamp(1, 255) as u8 };
    pl::EnchantOffer { level: o.level.max(0) as u32, enchantments: named.into_iter().chain(rest).map(api).collect() }
}

fn same_offer(a: &pl::EnchantOffer, b: &pl::EnchantOffer) -> bool {
    let list = |o: &pl::EnchantOffer| o.enchantments.iter().map(|e| (e.id.clone(), e.level)).collect::<Vec<_>>();
    a.level == b.level && list(a) == list(b)
}

/// What a plugin offers, without enchantments that do not exist.
fn game_offer(o: &pl::EnchantOffer) -> Offer {
    let known = |e: &pl::Enchantment| {
        let found = enchant::by_key(&e.id);
        if found.is_none() {
            log::warn!("a plugin offers an enchantment that does not exist: {}", e.id);
        }
        Some((found?.id, e.level.max(1) as i32))
    };
    let list: Vec<(u16, i32)> = if o.level == 0 { Vec::new() } else { o.enchantments.iter().filter_map(known).collect() };
    Offer { level: if list.is_empty() { 0 } else { o.level.min(MOST_LEVELS) as i32 }, list }
}
