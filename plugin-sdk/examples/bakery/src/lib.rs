//! Bread for coins: a plugin that needs another one.
//!
//! `/bread [loaves]` buys bread, and `/bread order <loaves>` has as much as you like baked for you,
//! which takes a moment. The coins are not the bakery's business: it needs a plugin
//! that offers `economy` (the bank example does) and says so in `info`. Flint starts that one
//! first, and without one the bakery stays out and the server's owner is told why.
//!
//! It asks whoever that is (`server::ask`) to take the coins, and has the answer at once. For an
//! order they are only set aside until the bread is done: should the bakery be gone by then, nobody
//! has paid for nothing.

use flint_plugin::color;
use flint_plugin::prelude::*;
use std::collections::HashMap;

/// Coins for a loaf.
const PRICE: u32 = 3;
/// How long an order takes, in ticks.
const BAKING: u32 = 100;

struct Bakery {
    /// The orders in the oven, by the numbers of their timers: whose, and how many loaves.
    oven: HashMap<u32, (i32, u32)>,
}

/// A question to the economy, whichever plugin that is.
fn economy(question: &str, details: &str) -> Result<String, String> {
    server::ask("economy", question, details)?.ok_or_else(|| "There is no bank to pay with".into())
}

fn buy(p: &Player, loaves: u32) -> Result<String, String> {
    let price = economy("show", &(loaves * PRICE).to_string())?;
    let left = economy("take", &format!("{} {} {loaves} bread", p.uuid, loaves * PRICE))?;
    if let Err(e) = give(p, loaves) {
        economy("give", &format!("{} {}", p.uuid, loaves * PRICE))?;
        return Err(format!("No bread today: {e}"));
    }
    Ok(format!("{loaves} bread for {price}, {left} are left. Enjoy!"))
}

fn give(p: &Player, loaves: u32) -> Result<(), String> {
    for left in (0..loaves).step_by(64) {
        p.give_stack(&ItemStack::new("minecraft:bread", (loaves - left).min(64) as u8))?;
    }
    Ok(())
}

impl Bakery {
    fn order(&mut self, p: &Player, loaves: u32) -> Result<String, String> {
        let price = economy("show", &(loaves * PRICE).to_string())?;
        economy("hold", &format!("{} {} {loaves} bread", p.uuid, loaves * PRICE))?;
        self.oven.insert(server::schedule(BAKING, 0), (p.id, loaves));
        Ok(format!("{loaves} bread are in the oven. You pay {price} when they are done"))
    }

    /// The bread is done.
    fn hand_over(&mut self, p: &Player, loaves: u32) -> Result<String, String> {
        economy("release", &p.uuid)?;
        // (They may have ordered more.)
        for (_, more) in self.oven.values().filter(|(id, _)| *id == p.id) {
            economy("hold", &format!("{} {}", p.uuid, more * PRICE))?;
        }
        buy(p, loaves)
    }
}

impl Plugin for Bakery {
    fn info(info: PluginInfo) -> PluginInfo {
        info.needs("economy", "*")
    }

    fn enable() -> Result<Self, String> {
        Command::new("bread").description("Buy bread").usage("/bread [[order] <loaves>]").register()?;
        Ok(Bakery { oven: HashMap::new() })
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players eat bread");
            return Outcome::Allow;
        };
        let number = |n: &str, most: u32| n.parse().ok().filter(|n| (1..=most).contains(n));
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        let done = match words[..] {
            [] => buy(p, 1),
            ["order", n] => number(n, 1000).map_or(Err("We bake up to 1000 loaves at a time".into()), |loaves| self.order(p, loaves)),
            [n] if number(n, 64).is_some() => buy(p, number(n, 64).unwrap_or(1)),
            _ => return Outcome::Cancel,
        };
        match done {
            Ok(done) => server::reply(&format!("{}{done}", color::GREEN)),
            Err(why) => server::reply(&format!("{}{why}", color::RED)),
        }
        Outcome::Allow
    }

    fn on_timer(&mut self, task: u32) -> Outcome {
        // (Whoever has left meanwhile pays for nothing: see `on_quit`.)
        if let Some((p, loaves)) = self.oven.remove(&task).and_then(|(id, loaves)| Some((server::get_player(id)?, loaves))) {
            match self.hand_over(&p, loaves) {
                Ok(done) => p.send_message(&format!("{}Your order is ready: {done}", color::GREEN)),
                Err(why) => p.send_message(&format!("{}{why}", color::RED)),
            }
        }
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.oven.retain(|_, (id, _)| *id != player.id);
        let _ = economy("release", &player.uuid);
        Outcome::Allow
    }
}

flint_plugin::export!(Bakery);
