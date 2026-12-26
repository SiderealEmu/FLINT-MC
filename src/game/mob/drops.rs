//! What mobs roll from loot tables: what a killed one leaves behind, wool, gifts, a piglin's
//! answer to gold. Vanilla's own tables ask for little and are rolled on the spot. A table of a
//! data pack or a plugin may ask for anything in the world, which a mob does not see while it is
//! ticked: the simulation rolls those as soon as the mob is done (`Action::Roll`,
//! sim/mob_loot.rs).

use super::{Action, Cx, Damage, Mob, combat};
use crate::game::ItemStack;
use crate::game::loot::{self, Ctx};
use uuid::Uuid;

/// What a table is rolled for (vanilla's `LootContextParamSets`).
#[derive(Debug)]
pub enum About {
    /// `dropFromGiftLootTable`: what it gives by itself.
    Gift,
    /// `dropFromShearingLootTable`.
    Shearing(ItemStack),
    /// `dropFromEntityInteractLootTable`: what comes off it when somebody uses a tool on it.
    Interact { tool: ItemStack, by: Option<i32> },
    /// `PiglinAi.getBarterResponseItems`.
    Barter,
    /// `LivingEntity.dropFromLootTable`: it was killed. `killer`: the player who hurt it lately, if
    /// they are still around.
    Death { damage: Damage, killer: Option<Uuid>, seed: i64 },
    /// The block an enderman carried, mined with a tool.
    Held(u16, ItemStack),
}

/// A roll that waits for the simulation.
#[derive(Debug)]
pub struct Roll {
    pub id: i32,
    pub table: String,
    pub about: About,
    pub then: Then,
}

/// What the mob does with what it got.
pub struct Then(pub Box<dyn FnOnce(&mut Mob, &mut Cx, Vec<ItemStack>) + Send>);

impl std::fmt::Debug for Then {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Then")
    }
}

/// Roll a table for a mob, and do `then` with what it gives: at once for vanilla's own tables.
pub fn roll(m: &mut Mob, cx: &mut Cx, table: &str, about: About, then: impl FnOnce(&mut Mob, &mut Cx, Vec<ItemStack>) + Send + 'static) {
    // (Whether a player who is not in sight is anywhere at all is for the simulation to say.)
    let unsure = matches!(&about, About::Death { killer: Some(u), .. } if !cx.scene.player_by_uuid(*u).is_some_and(|p| p.alive()));
    if unsure || loot::from_outside(table) {
        cx.push(Action::Roll(Box::new(Roll { id: m.id, table: table.to_string(), about, then: Then(Box::new(then)) })));
        return;
    }
    let got = at_once(m, cx, table, &about);
    then(m, cx, got);
}

/// The same, with everything it gives dropped at the mob's feet.
pub fn drop(m: &mut Mob, cx: &mut Cx, table: &str, about: About) {
    roll(m, cx, table, about, |m, cx, got| {
        for s in got {
            combat::drop_item(m, cx, s);
        }
    });
}

/// With what vanilla's own tables ask for.
fn at_once(m: &Mob, cx: &Cx, table: &str, about: &About) -> Vec<ItemStack> {
    let raided = m.raider.is_some() && super::kinds::raider::has_raid(m, cx);
    let this = combat::loot_view(m, m.vehicle.and_then(|v| cx.scene.get(v)).map(|v| v.ty), raided);
    let ctx = Ctx { origin: Some(m.pos), this: Some(&this), random: cx.scene.loot_dice(0), ..Default::default() };
    match about {
        About::Gift | About::Barter => loot::roll(table, &ctx),
        About::Shearing(tool) | About::Interact { tool, .. } => loot::roll(table, &Ctx { tool: Some(tool), ..ctx }),
        About::Held(state, tool) => loot::roll(table, &Ctx { tool: Some(tool), block_state: Some(*state), ..ctx }),
        About::Death { damage: d, killer, seed } => {
            let direct = d.direct.filter(|_| d.direct != d.attacker).and_then(|a| cx.scene.get(a));
            let (attacker, direct) = (cx.doer(d).map(combat::attacker_view), direct.map(combat::attacker_view));
            let ctx = Ctx {
                killed_by_player: killer.is_some(),
                looting: cx.doer(d).map_or(0, |e| e.looting),
                attacker: attacker.as_ref(),
                direct: if d.direct == d.attacker { attacker.as_ref() } else { direct.as_ref() },
                damage: Some(d.kind),
                random: cx.scene.loot_dice(*seed),
                ..ctx
            };
            loot::roll(table, &ctx)
        }
    }
}
