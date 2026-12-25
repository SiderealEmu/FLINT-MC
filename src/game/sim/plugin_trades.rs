//! Trading for plugins (plugin API 0.66): a trade screen with offers of a plugin's own, and what
//! villagers and wandering traders sell. The trading itself is trading.rs and menu/work.rs.

use super::plugins::{api_stack, game_stack};
use super::*;
use crate::game::menu::Trade;
use crate::game::mob::kinds::villager;
use crate::game::mob::types_gen::id as ty;
use crate::game::trade::{self, Cost, Offer};
use crate::nbt::Tag;
use crate::plugin::{self as pl, Ev, News};

/// The most offers one merchant has.
const OFFERS_MAX: usize = 128;

fn game_cost(s: &pl::ItemStack) -> Result<Cost, String> {
    let s = whole(s)?;
    Ok(Cost { item: s.id, count: s.count as i32, components: s.components })
}

/// An item, at least one and at most a stack of it.
fn whole(s: &pl::ItemStack) -> Result<ItemStack, String> {
    let stack = game_stack(s)?;
    let most = stack.max_stack();
    if !(1..=most).contains(&s.count) {
        return Err(format!("{} times {}: it is 1 to {most} in an offer", s.count, s.id));
    }
    Ok(stack)
}

fn game_offer(o: &pl::TradeOffer) -> Result<Offer, String> {
    let int = |v: u32| v.min(i32::MAX as u32) as i32;
    if !o.price_multiplier.is_finite() || o.price_multiplier < 0.0 {
        return Err(format!("a price multiplier of {}", o.price_multiplier));
    }
    let buy_b = o.also.as_ref().map(game_cost).transpose()?;
    let mut offer = Offer::new(game_cost(&o.wants)?, buy_b, whole(&o.gives)?, o.max_uses.map_or(i32::MAX, int), int(o.villager_experience), o.price_multiplier);
    offer.uses = int(o.uses).min(offer.max_uses);
    offer.reward_exp = o.experience;
    Ok(offer)
}

fn game_offers(offers: &[pl::TradeOffer]) -> Result<Vec<Offer>, String> {
    if offers.len() > OFFERS_MAX {
        return Err(format!("{} offers: {OFFERS_MAX} is the most", offers.len()));
    }
    offers.iter().map(game_offer).collect()
}

fn api_offer(o: &Offer) -> Option<pl::TradeOffer> {
    Some(pl::TradeOffer {
        wants: api_stack(&o.base_cost_a())?,
        also: api_stack(&o.cost_b()),
        gives: api_stack(&o.sell)?,
        uses: o.uses.max(0) as u32,
        max_uses: (o.max_uses != i32::MAX).then_some(o.max_uses.max(0) as u32),
        experience: o.reward_exp,
        villager_experience: o.xp.max(0) as u32,
        price_multiplier: o.price_multiplier,
    })
}

impl Sim {
    /// Whether what a player looks at is a plugin's trade screen.
    pub(super) fn plugin_shop(&self, id: i32) -> bool {
        self.trading_with(id) == Some(trade::NOBODY)
    }

    pub(super) fn plug_open_trades(&mut self, plugin: &str, id: i32, title: &str, offers: &[pl::TradeOffer]) -> Result<u32, String> {
        let offers = game_offers(offers)?;
        let gone = || "that player is not online".to_string();
        if self.players.get(&id).ok_or_else(gone)?.dead {
            return Err("that player is dead".into());
        }
        // One screen at a time, as with item menus.
        self.close_screen(id, true);
        self.plugins.screens.next += 1;
        let number = self.plugins.screens.next;
        let p = self.players.get_mut(&id).ok_or_else(gone)?;
        let window = p.next_window();
        let mut menu = menu::Menu::work_screen(MenuKind::Merchant, window, [0; 3]);
        menu.block = None;
        menu.work.trade = Some(Box::new(Trade { merchant: trade::NOBODY, offers, level: 1, ..Default::default() }));
        p.menu = menu;
        p.using = None;
        let title = Tag::String(title.to_string());
        p.send(Event::OpenScreen { window, kind: MenuKind::Merchant, block: None, title: Some(title.clone()), entity: None });
        self.plugins.screens.menus.insert(id, pl::OpenMenu { number, plugin: plugin.to_string(), window, hand_over: false, title });
        self.send_shop(id);
        self.resync(id);
        Ok(number)
    }

    pub(super) fn plug_set_trades(&mut self, plugin: &str, id: i32, offers: &[pl::TradeOffer]) -> Result<(), String> {
        let offers = game_offers(offers)?;
        let theirs = self.plugin_menu(id).is_some_and(|(_, by)| by == plugin) && self.plugin_shop(id);
        let Some(t) = self.players.get_mut(&id).filter(|_| theirs).and_then(|p| p.menu.work.trade.as_mut()) else {
            return Err("that player has no trade screen of this plugin's open".into());
        };
        t.offers = offers;
        self.with_view(id, |v| v.update_sell_item());
        self.send_shop(id);
        Ok(())
    }

    /// The client gets the offers of the plugin's trade screen it shows, as they are now.
    fn send_shop(&self, id: i32) {
        let (Some(p), Some(open)) = (self.players.get(&id), self.plugins.screens.menus.get(&id)) else { return };
        let Some(t) = p.menu.work.trade.as_ref() else { return };
        p.send(Event::MerchantOffers {
            window: open.window,
            merchant: trade::NOBODY,
            title: open.title.clone(),
            offers: Arc::new(t.offers.clone()),
            level: t.level,
            xp: 0,
            show_progress: false,
            can_restock: false,
        });
    }

    /// A player took an offer of the plugin's trade screen they look at: its plugin hears.
    pub(super) fn plugin_offer_taken(&mut self, id: i32, index: usize) {
        let Some((number, plugin)) = self.plugin_menu(id).map(|(n, p)| (n, p.to_string())) else { return };
        let Some(p) = self.players.get(&id) else { return };
        let reward = p.menu.work.trade.as_ref().and_then(|t| t.offers.get(index)).is_some_and(|o| o.reward_exp);
        if reward {
            // As much as a villager gives.
            let at = [p.snap.pos.x, p.snap.pos.y + 0.5, p.snap.pos.z];
            let vel = [(fastrand::f64() * 0.2 - 0.1) * 2.0, fastrand::f64() * 0.2 * 2.0, (fastrand::f64() * 0.2 - 0.1) * 2.0];
            self.spawn_entity(at, vel, Body::Xp { value: fastrand::i16(3..=6), count: 1 });
        }
        if let Some(p) = self.api_player(id) {
            self.plugins.news.push(News::Offer(p, plugin, number, index as u32));
        }
    }

    /// Trade screen `number` is about to be told closed: what was bought on it comes first.
    pub(super) fn offers_told(&mut self, number: u32) {
        let mine = |n: &News| matches!(n, News::Offer(_, _, m, _) if *m == number);
        if !self.plugins.news.iter().any(mine) {
            return;
        }
        let (told, rest) = std::mem::take(&mut self.plugins.news).into_iter().partition(mine);
        self.plugins.news = rest;
        for n in told {
            if let News::Offer(p, plugin, number, offer) = n {
                self.with_plugins(|rt, h| rt.on_offer_taken(h, &plugin, &p, number, offer));
            }
        }
    }

    // ---------- villagers ----------

    /// A villager or a wandering trader, with what they sell made up.
    fn plug_merchant(&mut self, id: i32) -> Result<&mut mob::Mob, String> {
        if !self.plug_find(id) {
            return Err("no such entity".into());
        }
        self.ensure_offers(id);
        match self.mobs.list.get_mut(&id) {
            Some(m) if matches!(m.ty, ty::VILLAGER | ty::WANDERING_TRADER) && m.alive() => Ok(m),
            _ => Err("that is no villager or wandering trader".into()),
        }
    }

    /// What a merchant has to sell from now on, after plugins had their say.
    pub(super) fn plugin_offers(&mut self, id: i32, offers: Vec<Offer>) -> Vec<Offer> {
        if offers.is_empty() || !self.plugins.wants(Ev::Offers) {
            return offers;
        }
        let Some(v) = self.api_entity(id) else { return offers };
        let told: Vec<_> = offers.iter().filter_map(api_offer).collect();
        let Some(now) = self.with_plugins(|rt, h| rt.on_offers(h, &v, told)).flatten() else { return offers };
        now.iter().take(OFFERS_MAX).map(game_offer).filter_map(|o| o.inspect_err(|e| log::warn!("a plugin has {} sell something it cannot: {e}", v.kind)).ok()).collect()
    }

    pub(super) fn plug_villager_trades(&mut self, id: i32) -> Result<Vec<pl::TradeOffer>, String> {
        Ok(villager::offers(self.plug_merchant(id)?).iter().filter_map(api_offer).collect())
    }

    pub(super) fn plug_set_villager_trades(&mut self, id: i32, offers: &[pl::TradeOffer]) -> Result<(), String> {
        let mut offers = game_offers(offers)?;
        let m = self.plug_merchant(id)?;
        // An offer that stays keeps how much it is in demand.
        for o in &mut offers {
            let same = |w: &&Offer| w.buy == o.buy && w.buy_b == o.buy_b && w.sell == o.sell;
            o.demand = villager::offers(m).iter().find(same).map_or(0, |w| w.demand);
        }
        let none = offers.is_empty();
        villager::st(m).offers = Some(offers);
        if none {
            self.stop_trading(id);
        } else {
            self.trades_changed(id);
        }
        Ok(())
    }
}
