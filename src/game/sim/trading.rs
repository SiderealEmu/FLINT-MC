//! Trading with villagers, the sim side: vanilla `Villager.mobInteract` past the villager's
//! own checks, `getOffers`/`updateTrades` (drawing offers from the profession's trade set),
//! `startTrading`, `updateSpecialPrices`, `MerchantResultSlot.onTake` with `notifyTrade` and
//! `rewardTradeXp`, and `MerchantMenu.stillValid`/`removed`. Wandering traders trade here
//! too (`WanderingTrader.mobInteract`, `updateTrades`): no prices of their own for anyone,
//! no levels or experience bar, no restocks. The offers themselves are trade.rs; the
//! screen's slots and picking a trade are menu/work.rs; what the villager does itself is
//! kinds/villager.rs (kinds/wandering_trader.rs for the trader).

use super::*;
use crate::game::menu::{Fx, Trade};
use crate::game::mob::kinds::{villager, wandering_trader};
use crate::game::mob::Mob;
use crate::game::mob::types_gen::id as ty;
use crate::game::stats::custom;
use crate::game::{effect, trade};

impl Sim {
    /// `Villager.mobInteract` after the villager's own checks (alive, not trading, not
    /// asleep, grown): with no offers it shakes its head; otherwise its trading screen opens.
    /// A wandering trader with nothing to sell does nothing.
    pub(super) fn villager_trade_click(&mut self, villager: i32, player: i32, main_hand: bool) {
        if !self.players.get(&player).is_some_and(|p| p.alive()) {
            return;
        }
        // Two clicks in one tick: the first one trades.
        if self.mobs.list.get(&villager).is_none_or(|m| villager::trading(m).is_some()) {
            return;
        }
        self.ensure_offers(villager);
        let none = self.mobs.list.get(&villager).is_none_or(|m| villager::offers(m).is_empty());
        if main_hand {
            if none && !self.is_wandering_trader(villager) {
                self.with_mob(villager, villager::set_unhappy);
            }
            self.award_custom(player, custom::TALKED_TO_VILLAGER, 1);
        }
        if !none {
            self.start_trading(villager, player);
        }
    }

    /// Whether a merchant is a wandering trader (else a villager).
    fn is_wandering_trader(&self, id: i32) -> bool {
        self.mobs.list.get(&id).is_some_and(|m| m.ty == ty::WANDERING_TRADER)
    }

    /// `AbstractVillager.getOffers`: the first time anyone wants them, a villager draws its
    /// offers from its profession's trade set for its level.
    pub(super) fn ensure_offers(&mut self, villager: i32) {
        let Some(m) = self.mobs.list.get_mut(&villager) else { return };
        if !matches!(m.kind, mob::kinds::Kind::Villager(_)) || villager::state(m).is_some_and(|s| s.offers.is_some()) {
            return;
        }
        villager::st(m).offers = Some(Vec::new());
        self.update_trades(villager);
        if let Some(m) = self.mobs.list.get_mut(&villager) {
            villager::pay_owed_demand(m);
        }
    }

    /// `Zombie.convertVillagerToZombieVillager`: the zombie keeps what `getOffers` gives,
    /// which draws the offers of a villager nobody has traded with yet.
    pub(super) fn turned_villager_offers(&mut self, villager: i32, zombie: &mut Mob) {
        if zombie.ty == ty::ZOMBIE_VILLAGER && self.mobs.list.get(&villager).is_some_and(|m| m.ty == ty::VILLAGER && villager::offers_tag(m).is_none()) {
            self.ensure_offers(villager);
            mob::kinds::zombie_villager::set_offers(zombie, self.mobs.list.get(&villager).and_then(|m| villager::offers_tag(m)));
        }
    }

    /// `Villager.updateTrades`: the offers of the trade set for its profession and level join
    /// the ones it has (`addOffersFromTradeSet`, with the villager as "this" and additional
    /// trade costs allowed); the trading player sees the new list. A wandering trader
    /// draws from its three sets in turn (`WanderingTrader.updateTrades`).
    fn update_trades(&mut self, villager: i32) {
        let Some(m) = self.mobs.list.get(&villager) else { return };
        let level = villager::get(m).level;
        let sets = if trade::has_own(m) {
            // (One of a plugin's own, with sets of its own.)
            trade::own_set(m, level).into_iter().collect()
        } else if m.ty == ty::WANDERING_TRADER {
            let sets = ["wandering_trader/buying", "wandering_trader/uncommon", "wandering_trader/common"];
            sets.map(String::from).to_vec()
        } else {
            let d = villager::get(m);
            let Some(set) = villager::PROFESSIONS.get(d.profession as usize).and_then(|p| trade::profession_set(p, d.level)) else { return };
            vec![set]
        };
        let origin = Some(m.pos);
        let trading = villager::trading(m);
        let mut offers = villager::offers(m).to_vec();
        let known = offers.len();
        let at = LootCtx { this: Some(villager), origin, additional_cost: true, random: self.sequences.dice(), ..Default::default() };
        self.with_loot(at, |ctx| {
            for set in &sets {
                trade::roll_set(set, ctx, &mut offers);
            }
        });
        let new = offers.split_off(known.min(offers.len()));
        let new = self.plugin_offers(villager, new);
        if let Some(m) = self.mobs.list.get_mut(&villager) {
            // (Plugins may have given it others meanwhile.)
            villager::st(m).offers.get_or_insert_default().extend(new);
        }
        if let Some(p) = trading {
            self.update_special_prices(villager, p);
        }
    }

    /// `Villager.updateSpecialPrices`: prices for this player. What the villager's gossip
    /// says about them takes `reputation * priceMultiplier` off each price, Hero of the
    /// Village 30% (and 6.25% a level more) of the base price, at least one. The trading
    /// player sees the new prices. Wandering traders have one price for everyone.
    fn update_special_prices(&mut self, villager: i32, player: i32) {
        if self.is_wandering_trader(villager) {
            self.send_offers(villager);
            return;
        }
        let Some(p) = self.players.get(&player) else { return };
        let who = p.snap.uuid;
        let hero = p.effect(effect::HERO_OF_THE_VILLAGE).map_or(0.0, |e| (0.3f32 + 0.0625f32 * e.amplifier as f32) as f64);
        let Some(m) = self.mobs.list.get_mut(&villager) else { return };
        let reputation = villager::reputation(m, who);
        for o in villager::st(m).offers.iter_mut().flatten() {
            o.special_price = 0;
            if reputation != 0 {
                o.special_price -= (reputation as f32 * o.price_multiplier).floor() as i32;
            }
            if hero > 0.0 {
                let off = (hero * o.buy.count as f64).floor() as i32;
                o.special_price -= off.max(1);
            }
        }
        if !villager::offers(m).is_empty() {
            self.send_offers(villager);
        }
    }

    /// `startTrading`: prices for this player, then the screen (`openTradingScreen`: the
    /// villager's name as its title, then its offers with its level and experience; a
    /// wandering trader's are level 1 with no experience).
    fn start_trading(&mut self, villager: i32, player: i32) {
        self.update_special_prices(villager, player);
        if let Some(m) = self.mobs.list.get_mut(&villager) {
            villager::st(m).trading = Some(player);
            villager::sync_trade(m);
        }
        let title = self.display_name(villager).0;
        if !self.plugin_open(player, MenuKind::Merchant, None, Some(villager)) {
            if let Some(m) = self.mobs.list.get_mut(&villager) {
                villager::st(m).trading = None;
            }
            return;
        }
        self.close_for_next(player);
        let Some(m) = self.mobs.list.get(&villager) else { return };
        let (offers, level, xp) = (villager::offers(m).to_vec(), villager::get(m).level, villager::xp(m));
        let Some(p) = self.players.get_mut(&player) else { return };
        let window = p.next_window();
        let mut menu = menu::Menu::work_screen(MenuKind::Merchant, window, [0; 3]);
        menu.block = None;
        menu.work.trade = Some(Box::new(Trade { merchant: villager, offers, level, xp, ..Default::default() }));
        p.menu = menu;
        p.using = None;
        p.send(Event::OpenScreen { window, kind: MenuKind::Merchant, block: None, title: Some(title), entity: Some(villager) });
        self.send_offers(villager);
        self.screen_begins(player);
    }

    /// The trading player's screen takes the villager's offers, level and experience as
    /// they are now (`updateSellItem`), and the client is sent them
    /// (`sendMerchantOffers`: the bar shows, and the offers can restock).
    fn send_offers(&mut self, villager: i32) {
        let Some(m) = self.mobs.list.get(&villager) else { return };
        let Some(player) = villager::trading(m) else { return };
        let (offers, level, xp) = (villager::offers(m).to_vec(), villager::get(m).level, villager::xp(m));
        // `showProgressBar` and `canRestock`: villagers only. (One of a plugin's own has a bar as long as
        // there is a level above.)
        let (bar, restocks) = match trade::has_own(m) {
            true => (m.ty != ty::WANDERING_TRADER && trade::own_set(m, level + 1).is_some(), trade::own_restocks(m)),
            false => (m.ty != ty::WANDERING_TRADER, m.ty != ty::WANDERING_TRADER),
        };
        let Some(p) = self.players.get_mut(&player) else { return };
        let window = p.menu.window;
        let Some(t) = p.menu.work.trade.as_mut().filter(|t| t.merchant == villager) else { return };
        t.offers = offers.clone();
        (t.level, t.xp) = (level, xp);
        let title = self.display_name(villager).0;
        self.with_view(player, |v| v.update_sell_item());
        if let Some(p) = self.players.get(&player) {
            let offers = std::sync::Arc::new(offers);
            p.send(Event::MerchantOffers { window, merchant: villager, title, offers, level, xp, show_progress: bar, can_restock: restocks });
        }
    }

    /// A command wrote other offers into a villager (`postDataManipulated`): its trading player
    /// gets them. A wandering trader's sees nothing of it, though the next choice is among those.
    pub(super) fn offers_read(&mut self, villager: i32) {
        let Some(m) = self.mobs.list.get(&villager) else { return };
        let Some(player) = villager::trading(m) else { return };
        let (offers, level, xp) = (villager::offers(m).to_vec(), villager::get(m).level, villager::xp(m));
        if let Some(t) = self.players.get_mut(&player).and_then(|p| p.menu.work.trade.as_mut()).filter(|t| t.merchant == villager) {
            (t.offers, t.level, t.xp) = (offers, level, xp);
        }
        if !self.is_wandering_trader(villager) {
            self.update_special_prices(villager, player);
        }
    }

    /// The villager's prices changed (a restock, a new day): its trading player gets them
    /// (`updateSpecialPrices` again).
    pub(super) fn trades_changed(&mut self, villager: i32) {
        if let Some(p) = self.mobs.list.get(&villager).and_then(|m| villager::trading(m)) {
            self.update_special_prices(villager, p);
        }
    }

    /// `stopTrading`: the villager has nothing left to sell, so its trading screen closes.
    pub(super) fn stop_trading(&mut self, villager: i32) {
        let Some(m) = self.mobs.list.get_mut(&villager) else { return };
        let Some(player) = villager::st(m).trading.take() else { return };
        if self.trading_with(player) == Some(villager) {
            self.close_top_screen(player, true);
        }
    }

    /// The villager a player's trading screen belongs to.
    pub(super) fn trading_with(&self, player: i32) -> Option<i32> {
        let p = self.players.get(&player)?;
        (p.menu.kind == MenuKind::Merchant).then(|| p.menu.work.trade.as_ref().map(|t| t.merchant)).flatten()
    }

    /// `MerchantMenu.removed`: the villager no longer trades with whoever closed its screen.
    pub(super) fn trading_screen_closed(&mut self, player: i32, villager: i32) {
        if let Some(m) = self.mobs.list.get_mut(&villager)
            && villager::trading(m) == Some(player)
        {
            villager::st(m).trading = None;
            villager::sync_trade(m);
        }
    }

    /// `AbstractVillager.stillValid`: the villager trades with this player, is alive, and
    /// is within the player's reach of entities plus four blocks (from the eyes to its box).
    pub(super) fn merchant_still_valid(&self, player: i32) -> bool {
        let Some(p) = self.players.get(&player) else { return false };
        let Some(v) = self.trading_with(player) else { return false };
        if v == trade::NOBODY {
            return !p.dead && self.plugin_menu(player).is_some();
        }
        let Some(m) = self.mobs.list.get(&v).filter(|m| !m.removed && m.health > 0.0) else { return false };
        if villager::trading(m) != Some(player) || p.dead && p.snap.edition == Edition::Bedrock {
            return false;
        }
        p.reaches_entity(&m.bb(), 4.0)
    }

    /// `ServerboundSelectTradePacket`: the player picked a trade in the list; its price
    /// moves into the payment slots.
    pub(super) fn select_trade(&mut self, player: i32, item: i32) {
        if !self.merchant_still_valid(player) {
            return;
        }
        if self.use_screen(player, |v| v.select_trade(item)).is_none() {
            self.resync(player);
        }
    }

    /// What the trading screen did outside itself: a trade (`MerchantResultSlot.onTake`:
    /// `notifyTrade` on the villager, then the stat) or new payment (`notifyTradeUpdated`).
    pub(super) fn trade_fx(&mut self, player: i32, fx: Fx) {
        let Some(villager) = self.trading_with(player) else { return };
        if villager == trade::NOBODY {
            if let Fx::Trade(index) = fx {
                self.plugin_offer_taken(player, index);
            }
            return;
        }
        match fx {
            Fx::Trade(index) => {
                let sell = self.mobs.list.get(&villager).and_then(|m| villager::offers(m).get(index as usize).map(|o| o.sell.clone()));
                let Some(who) = self.players.get(&player).map(|p| p.snap.uuid) else { return };
                let trader = self.is_wandering_trader(villager);
                let notify = |m: &mut mob::Mob, cx: &mut mob::Cx| {
                    if trader { (false, wandering_trader::notify_trade(m, cx, index)) } else { villager::notify_trade(m, cx, index, who) }
                };
                let Some((level_up, orb)) = self.with_mob(villager, notify) else { return };
                if level_up {
                    self.update_trades(villager);
                }
                if let Some(value) = orb
                    && let Some(m) = self.mobs.list.get(&villager)
                {
                    let at = [m.pos[0], m.pos[1] + 0.5, m.pos[2]];
                    let vel = [(fastrand::f64() * 0.2 - 0.1) * 2.0, fastrand::f64() * 0.2 * 2.0, (fastrand::f64() * 0.2 - 0.1) * 2.0];
                    self.spawn_entity(at, vel, Body::Xp { value: value as i16, count: 1 });
                }
                // `notifyTrade`: the trade trigger sees the offer's result, the statistic comes last.
                if let Some(sell) = &sell {
                    self.adv_trade(player, villager, sell);
                }
                self.award_custom(player, custom::TRADED_WITH_VILLAGER, 1);
                if let Some(sell) = &sell {
                    self.plugin_trade(player, villager, sell);
                }
                // The screen's copy keeps the villager's experience for the bar.
                if let Some(m) = self.mobs.list.get(&villager) {
                    let (level, xp) = (villager::get(m).level, villager::xp(m));
                    if let Some(t) = self.players.get_mut(&player).and_then(|p| p.menu.work.trade.as_mut()) {
                        (t.level, t.xp) = (level, xp);
                    }
                }
            }
            Fx::TradeUpdated(valid) => {
                self.with_mob(villager, |m, cx| villager::trade_updated(m, cx, valid));
            }
            _ => {}
        }
    }
}
