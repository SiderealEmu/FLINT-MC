//! A market: things to buy on the game's own trade screen, and stalls to put up.
//!
//! - `/market`: a trade screen with this plugin's offers (`Player::open_trades`). The game takes
//!   the payment and hands over the goods; the plugin hears of it and counts. The sword is there
//!   twice for all players together, until the market has new ones;
//! - `/market clerk`: the villager you look at takes the market's coins from now on, besides
//!   whatever they sell (`Entity::set_trades`);
//! - `/market save`: the five by four by five blocks in front of you are the market's stall from
//!   now on (`template::save`), whatever lives in it included;
//! - `/market show [right|around|left]`: how a stall would look here, for your eyes only;
//! - `/market build [right|around|left]`: put one up; `/market build ruin`: what is left of one;
//! - `/market garden`: a cherry tree where you stand, or bone meal for what grows there.

use flint_plugin::color;
use flint_plugin::prelude::*;
use std::collections::HashMap;

const COIN: &str = "market:coin";
const STALL: &str = "market:stall";
/// Where the sword is in the list of offers, and how many there are at a time.
const SWORD: u32 = 2;
const SWORDS: u32 = 2;

#[derive(Default)]
struct Market {
    swords_sold: u32,
    /// Who has the trade screen open, by its number.
    customers: HashMap<u32, Player>,
}

impl Market {
    fn offers(&self) -> Vec<TradeOffer> {
        let item = ItemStack::new;
        let sword = item("minecraft:iron_sword", 1).named("§6Market Sword").enchant("minecraft:sharpness", 2);
        let mut sword = TradeOffer::new(item(COIN, 12), sword).and(item("minecraft:stick", 1)).times(SWORDS).experience();
        sword.uses = self.swords_sold;
        vec![TradeOffer::new(item("minecraft:emerald", 1), item(COIN, 4)), TradeOffer::new(item(COIN, 3), item("minecraft:bread", 6)), sword]
    }

    fn open(&mut self, p: &Player) -> Result<String, String> {
        let menu = p.open_trades("The Market", &self.offers())?;
        self.customers.insert(menu, p.clone());
        Ok(format!("{} swords are left today", SWORDS.saturating_sub(self.swords_sold)))
    }
}

/// The villager a player looks at.
fn clerk(p: &Player) -> Result<String, String> {
    let RayTarget::Entity(who) = p.looking_at(5.0).ok_or("Look at a villager")?.target else { return Err("Look at a villager".into()) };
    let mut trades = who.trades()?;
    if trades.iter().any(|t| t.wants.id == COIN) {
        return Err("They take the coins already".into());
    }
    trades.insert(0, TradeOffer::new(ItemStack::new(COIN, 5), ItemStack::new("minecraft:emerald", 1)).times(8).villager(2, 0.05));
    who.set_trades(&trades)?;
    Ok(format!("They take the market's coins from now on ({} offers)", trades.len()))
}

/// The corner of the stall in front of a player: two blocks before them, to their left.
fn corner(p: &Player) -> BlockPos {
    p.block_pos().offset(-2, 0, 2)
}

fn how(word: Option<&str>) -> Option<TemplatePlacing> {
    Some(match word {
        None => TemplatePlacing::default(),
        Some("right") => TemplatePlacing::turned(TemplateTurn::Right),
        Some("around") => TemplatePlacing::turned(TemplateTurn::Around),
        Some("left") => TemplatePlacing::turned(TemplateTurn::Left),
        Some("ruin") => TemplatePlacing::default().integrity(0.4).without_entities(),
        Some(_) => return None,
    })
}

impl Plugin for Market {
    fn content() -> Content {
        Content::new().item(CustomItem::new("coin", "Market Coin", include_bytes!("../assets/coin.png")))
    }

    fn enable() -> Result<Self, String> {
        Command::new("market").description("Trade with the market, or put up a stall").usage("/market [clerk|save|show|build|garden|restock]").register()?;
        Ok(Market::default())
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players trade");
            return Outcome::Allow;
        };
        let word = args.get(1).map(String::as_str);
        let at = corner(p);
        let done = match (args.first().map(String::as_str), how(word)) {
            (None, _) => self.open(p),
            (Some("clerk"), _) => clerk(p),
            (Some("save"), _) => template::save("stall", at, at.offset(4, 3, 4), true).map(|_| "That is what a stall looks like".into()),
            (Some("show"), Some(how)) => {
                p.show_real_blocks();
                template::show(p, STALL, at, how).map(|_| "Like this? /market build".into())
            }
            (Some("build"), Some(how)) => {
                p.show_real_blocks();
                template::place(STALL, at, how).map(|_| "A new stall is open".into())
            }
            (Some("garden"), _) => {
                let here = p.block_pos();
                if here.bone_meal() { Ok("It grows".into()) } else { here.place_feature("minecraft:cherry").map(|_| "A tree for the market".into()) }
            }
            (Some("restock"), _) => {
                self.swords_sold = 0;
                let offers = self.offers();
                self.customers.values().for_each(|c| _ = c.set_trades(&offers));
                Ok("New swords are here".into())
            }
            _ => return Outcome::Cancel,
        };
        match done {
            Ok(done) => server::reply(&format!("{}{done}", color::GREEN)),
            Err(why) => server::reply(&format!("{}{why}", color::RED)),
        }
        Outcome::Allow
    }

    fn on_offer_taken(&mut self, player: Player, menu: u32, offer: u32) -> Outcome {
        if offer == SWORD {
            self.swords_sold += 1;
            server::broadcast(&format!("{} bought one of the market's swords", player.name));
            // Whoever else looks at the offers sees that there is one less.
            let offers = self.offers();
            self.customers.iter().filter(|(m, _)| **m != menu).for_each(|(_, c)| _ = c.set_trades(&offers));
        }
        Outcome::Allow
    }

    fn on_menu_close(&mut self, _player: Player, menu: u32, _items: Vec<MenuItem>) -> Outcome {
        self.customers.remove(&menu);
        Outcome::Allow
    }
}

flint_plugin::export!(Market);
