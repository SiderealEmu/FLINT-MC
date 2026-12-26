//! Trading with villagers on Bedrock. The client draws the trading screen itself from
//! UpdateTrade (the offers as NBT), pays through the trade ingredient containers and buys
//! with a craft recipe action naming the offer's `netId` (see `survival.rs`).
//!
//! Matched against what BDS 1.26.71 sends (UpdateTrade window type 15, the villager's
//! unique id, `entity.villager.<profession>` as the name, new trade UI and demand-based
//! prices on), with Geyser's choices where Flint holds Java's offers: only the unlocked
//! offers, all at the villager's tier, `netId` = index + 1, and a hidden trade at tier 5
//! below the top level so the experience bar shows.

use super::*;
use crate::bedrock::{item, mobs};
use crate::game::menu::MenuKind;
use crate::game::trade::Offer;
use crate::nbt::{Compound, Tag};

/// The experience each villager tier starts at (`TierExpRequirements`).
const TIER_XP: [i32; 5] = [0, 10, 70, 150, 250];

impl Conn {
    /// The trading screen's offers (Java `ClientboundMerchantOffersPacket`): on Bedrock
    /// they open the screen, and sent again they refresh it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn merchant_offers_event(&mut self, window: u8, merchant: i32, title: &Tag, offers: &[Offer], level: i32, show_progress: bool) {
        if self.screen != Some((window, MenuKind::Merchant)) {
            return;
        }
        // (One who looks like a person is a player to this client, and players sell nothing.)
        let unseen = merchant == crate::game::trade::NOBODY || self.mannequins.contains_key(&merchant);
        let merchant = if unseen { self.shopkeeper() } else { merchant };
        let tier = if show_progress { (level - 1).max(0) } else { 0 };
        let mut nbt = Vec::new();
        crate::nbt::write_bedrock_network(&offers_nbt(offers, tier, show_progress && level < 5, show_progress), &mut nbt);
        let name = display_name(title);
        self.send(UPDATE_TRADE, |b| {
            b.u8(window);
            b.u8(super::survival::container_type(MenuKind::Merchant));
            b.zz32(0); // size
            b.zz32(tier);
            b.zz64(merchant as i64);
            b.zz64(-1); // BDS leaves the player's id out
            b.str(&name);
            b.bool(true); // new trade UI
            b.bool(true); // demand-based prices
            b.bytes(&nbt);
        });
    }
}

impl Conn {
    /// The unseen villager behind a trade screen of a plugin's, or of a merchant who is no villager here; it comes with the first
    /// offers.
    fn shopkeeper(&mut self) -> i32 {
        let (player, actor) = (self.id, mobs::tag_actor(self.id));
        if !std::mem::replace(&mut self.shopkeeper, true) {
            let (add, link) = mobs::shopkeeper(actor, player, [self.pos.x as f32, self.pos.y as f32, self.pos.z as f32]);
            self.send(ADD_ACTOR, |b| b.extend_from_slice(&add));
            self.send(SET_ACTOR_LINK, |b| b.extend_from_slice(&link));
        }
        actor
    }

    /// The screen is closed: the villager goes.
    pub(super) fn shopkeeper_gone(&mut self) {
        if std::mem::take(&mut self.shopkeeper) {
            let (id, body) = mobs::remove(mobs::tag_actor(self.id));
            self.send(id, |b| b.extend_from_slice(&body));
        }
    }
}

/// The offers as Bedrock's `Recipes` list, with the experience each tier starts at (a
/// merchant without levels, the wandering trader, lists only the first tier, as BDS does).
fn offers_nbt(offers: &[Offer], tier: i32, hidden_extra: bool, levels: bool) -> Compound {
    let mut recipes = Vec::with_capacity(offers.len() + 1);
    for (i, o) in offers.iter().enumerate() {
        // An item Bedrock lacks cannot be shown; the other offers keep their numbers.
        let (Some(buy_a), Some(sell)) = (item::disk_nbt(&o.cost_a()), item::disk_nbt(&o.sell)) else { continue };
        let buy_b = o.buy_b.as_ref().map(|b| item::disk_nbt(&b.stack()));
        if buy_b.as_ref().is_some_and(Option::is_none) {
            continue;
        }
        let mut r = Compound::new();
        // Bedrock shows the price after demand and special prices: the count of `buyA`.
        r.insert("buyA", Tag::Compound(buy_a));
        if let Some(Some(b)) = buy_b {
            r.insert("buyB", Tag::Compound(b));
        }
        r.insert("buyCountA", Tag::Int(o.buy.count.max(0)));
        r.insert("buyCountB", Tag::Int(o.buy_b.as_ref().map_or(0, |b| b.count.max(0))));
        r.insert("demand", Tag::Int(o.demand));
        // Geyser: Bedrock takes a negative `maxUses` for unlimited, and an out-of-stock
        // offer shows its cross with no uses left.
        let uses = o.uses.max(0);
        let max_uses = if o.out_of_stock() { 0 } else { (o.max_uses as i64 - o.uses as i64 + uses as i64).clamp(0, i32::MAX as i64) as i32 };
        r.insert("maxUses", Tag::Int(max_uses));
        r.insert("netId", Tag::Int(i as i32 + 1));
        r.insert("priceMultiplierA", Tag::Float(o.price_multiplier));
        r.insert("priceMultiplierB", Tag::Float(0.0));
        r.insert("rewardExp", Tag::Byte(o.reward_exp as i8));
        r.insert("sell", Tag::Compound(sell));
        r.insert("tier", Tag::Int(tier));
        r.insert("traderExp", Tag::Int(o.xp));
        r.insert("uses", Tag::Int(uses));
        recipes.push(Tag::Compound(r));
    }
    if hidden_extra {
        // Geyser: without an offer above the villager's tier the client draws the
        // experience bar wrong.
        let mut r = Compound::new();
        for k in ["buyCountA", "buyCountB", "demand", "maxUses", "traderExp", "uses"] {
            r.insert(k, Tag::Int(0));
        }
        r.insert("priceMultiplierA", Tag::Float(0.0));
        r.insert("priceMultiplierB", Tag::Float(0.0));
        r.insert("rewardExp", Tag::Byte(0));
        r.insert("tier", Tag::Int(5));
        recipes.push(Tag::Compound(r));
    }
    let tiers = TIER_XP
        .iter()
        .take(if levels { TIER_XP.len() } else { 1 })
        .enumerate()
        .map(|(i, &xp)| {
            let mut c = Compound::new();
            c.insert(i.to_string(), Tag::Int(xp));
            Tag::Compound(c)
        })
        .collect();
    let mut c = Compound::new();
    c.insert("Recipes", Tag::List(10, recipes));
    c.insert("TierExpRequirements", Tag::List(10, tiers));
    c
}

/// The screen's title: Bedrock's own name for a villager's profession (BDS sends the
/// translation key), or the plain text of a custom name.
fn display_name(title: &Tag) -> String {
    if let Tag::Compound(c) = title
        && let Some(key) = c.str("translate")
        && let Some(k) = bedrock_key(key)
    {
        return k;
    }
    crate::text::Text(title.clone()).to_bedrock_plain()
}

/// Java's translation key of an entity (or a villager profession) -> Bedrock's.
fn bedrock_key(java: &str) -> Option<String> {
    if let Some(p) = java.strip_prefix("entity.minecraft.villager.") {
        let p = match p {
            "armorer" => "armor",
            "leatherworker" => "leather",
            "toolsmith" => "tool",
            "weaponsmith" => "weapon",
            "nitwit" => "unskilled",
            "none" => return Some("entity.villager.name".into()),
            p => p,
        };
        return Some(format!("entity.villager.{p}"));
    }
    java.strip_prefix("entity.minecraft.").map(|e| format!("entity.{e}.name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profession_names_follow_bedrock() {
        let t = |k: &str| {
            let mut c = Compound::new();
            c.insert("translate", Tag::String(k.into()));
            display_name(&Tag::Compound(c))
        };
        assert_eq!(t("entity.minecraft.villager.farmer"), "entity.villager.farmer");
        assert_eq!(t("entity.minecraft.villager.weaponsmith"), "entity.villager.weapon");
        assert_eq!(t("entity.minecraft.wandering_trader"), "entity.wandering_trader.name");
        assert_eq!(display_name(&Tag::String("Bob".into())), "Bob");
    }
}
