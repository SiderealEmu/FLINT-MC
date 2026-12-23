//! Bread for coins: a plugin that needs another one.
//!
//! `/bread [loaves]` buys bread. The coins are not the bakery's business: it needs a plugin
//! that offers `economy` (the bank example does) and says so in `info`. Flint starts that one
//! first, and without one the bakery stays out and the server's owner is told why.
//!
//! It asks whoever that is (`server::ask`) to take the coins, and has the answer at once.

use flint_plugin::color;
use flint_plugin::prelude::*;

/// Coins for a loaf.
const PRICE: u32 = 3;

struct Bakery;

/// A question to the economy, whichever plugin that is.
fn economy(question: &str, details: &str) -> Result<String, String> {
    server::ask("economy", question, details)?.ok_or_else(|| "There is no bank to pay with".into())
}

fn buy(p: &Player, loaves: u32) -> Result<String, String> {
    let price = economy("show", &(loaves * PRICE).to_string())?;
    let left = economy("take", &format!("{} {} {loaves} bread", p.uuid, loaves * PRICE))?;
    if let Err(e) = p.give_stack(&ItemStack::new("minecraft:bread", loaves as u8)) {
        economy("give", &format!("{} {}", p.uuid, loaves * PRICE))?;
        return Err(format!("No bread today: {e}"));
    }
    Ok(format!("{loaves} bread for {price}, {left} are left. Enjoy!"))
}

impl Plugin for Bakery {
    fn info(info: PluginInfo) -> PluginInfo {
        info.needs("economy", "*")
    }

    fn enable() -> Result<Self, String> {
        Command::new("bread").description("Buy bread").usage("/bread [loaves]").register()?;
        Ok(Bakery)
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players eat bread");
            return Outcome::Allow;
        };
        let loaves = args.first().map_or(Some(1), |n| n.parse().ok().filter(|n| (1..=64).contains(n)));
        let Some(loaves) = loaves else { return Outcome::Cancel };
        match buy(p, loaves) {
            Ok(done) => server::reply(&format!("{}{done}", color::GREEN)),
            Err(why) => server::reply(&format!("{}{why}", color::RED)),
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Bakery);
