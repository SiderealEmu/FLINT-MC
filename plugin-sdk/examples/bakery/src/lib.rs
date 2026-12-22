//! Bread for coins: a plugin that needs another one.
//!
//! `/bread [loaves]` buys bread. The coins are not the bakery's business: it needs a plugin
//! that offers `economy` (the bank example does) and says so in `info`. Flint starts that one
//! first, and without one the bakery stays out and the server's owner is told why.
//!
//! The two talk in messages. The bakery publishes `economy/take` with
//! `<order> <player's uuid> <coins> <what for>`; the bank answers `economy/taken` with
//! `<order> ok` or `<order> no <why>`.

use flint_plugin::color;
use flint_plugin::prelude::*;
use std::collections::HashMap;

/// Coins for a loaf.
const PRICE: u32 = 3;

struct Bakery {
    /// Orders waiting for the bank: whose, and how many loaves.
    orders: HashMap<u32, (i32, u32)>,
    next: u32,
}

impl Plugin for Bakery {
    fn info(info: PluginInfo) -> PluginInfo {
        info.needs("economy", "*")
    }

    fn enable() -> Result<Self, String> {
        Command::new("bread").description("Buy bread").usage("/bread [loaves]").register()?;
        Ok(Bakery { orders: HashMap::new(), next: 1 })
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let Some(p) = sender.player() else {
            server::reply("Only players eat bread");
            return Outcome::Allow;
        };
        let loaves = args.first().map_or(Some(1), |n| n.parse().ok().filter(|n| (1..=64).contains(n)));
        let Some(loaves) = loaves else { return Outcome::Cancel };
        let order = self.next;
        self.next += 1;
        self.orders.insert(order, (p.id, loaves));
        server::publish("economy/take", &format!("{order} {} {} {loaves} bread", p.uuid, loaves * PRICE));
        Outcome::Allow
    }

    fn on_message(&mut self, _from: String, topic: String, payload: String) -> Outcome {
        if topic != "economy/taken" {
            return Outcome::Allow;
        }
        let (order, answer) = payload.split_once(' ').unwrap_or((&payload, ""));
        let Some((player, loaves)) = order.parse().ok().and_then(|n: u32| self.orders.remove(&n)) else { return Outcome::Allow };
        let Some(p) = server::get_player(player) else { return Outcome::Allow };
        match answer.strip_prefix("no ") {
            Some(why) => p.send_message(&format!("{}{why}", color::RED)),
            None => {
                let given = p.give_stack(&ItemStack::new("minecraft:bread", loaves as u8));
                match given {
                    Ok(()) => p.send_message(&format!("{}{loaves} bread for {} coins. Enjoy!", color::GREEN, loaves * PRICE)),
                    Err(e) => flint_plugin::warn!("cannot hand out bread: {e}"),
                }
            }
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Bakery);
