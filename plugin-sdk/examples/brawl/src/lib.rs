//! Fights that end with a helping hand, and rules of their own for the ring.
//!
//! - Whoever would die is knocked out instead (`on_dying`). They cannot move for half a minute, and see
//!   how long they still have. A friend who uses them (on a phone the button says "Help up") has them
//!   back on their feet, with golden hearts to get away. If nobody comes, or another blow does, they
//!   die after all. A totem of undying saves whoever holds one, as ever.
//! - Somebody who is knocked out is not thrown about, catches no fire and does not drown, and potions
//!   do nothing to them, whoever else they reach.
//! - A pet that would die is back with its owner instead, if they are there.
//! - `/brawl combos`: every blow counts, as fast as they come, and throws only half as far. What burns
//!   from one burns half as long.
//! - `/brawl sumo`: blows do next to no harm and set nobody alight, but they throw twice as far.
//! - `/brawl final`: whoever falls is out. Nobody is helped up, and no totem saves anybody.
//! - `/brawl normal`: the game's own rules.

use flint_plugin::color;
use flint_plugin::prelude::*;
use std::collections::BTreeMap;

/// How long somebody lies there, in seconds, with how much health, and what they get back.
const DOWN: u32 = 30;
const FAINT: f32 = 2.0;
const HEALTH: f32 = 8.0;
const GOLD: f32 = 8.0;
/// How near a friend has to be.
const REACH: f64 = 4.0;

#[derive(Clone, Copy, Default, PartialEq)]
enum Rules {
    #[default]
    Normal,
    Combos,
    Sumo,
    Final,
}

impl Rules {
    fn say(self) -> &'static str {
        match self {
            Rules::Normal => "Blows are as ever",
            Rules::Combos => "Every blow counts",
            Rules::Sumo => "Blows do no harm, but mind the edge",
            Rules::Final => "Whoever falls is out",
        }
    }

    fn hold_for(self, p: &Player) -> Result<(), String> {
        p.set_rest_after_hurt((self == Rules::Combos).then_some(0))
    }
}

#[derive(Default)]
struct Brawl {
    rules: Rules,
    /// Who is knocked out, and for how many seconds more.
    down: BTreeMap<i32, u32>,
}

impl Brawl {
    fn is_down(&self, id: i32) -> bool {
        self.down.contains_key(&id)
    }

    fn falls(&mut self, id: i32) {
        self.down.insert(id, DOWN);
        let Some(p) = server::get_player(id) else { return };
        p.hold_still(true);
        _ = p.set_touch_button(Some("Help up"));
        p.send_title(&format!("{}Knocked out", color::RED), "Somebody can help you up");
        p.send_action_bar(&format!("{DOWN} s"));
        server::broadcast(&format!("{}{} is knocked out", color::GOLD, p.name));
    }

    /// They are no longer knocked out, whatever becomes of them.
    fn over(&mut self, p: &Player) -> bool {
        if self.down.remove(&p.id).is_none() {
            return false;
        }
        p.hold_still(false);
        _ = p.set_touch_button(None);
        true
    }

    fn help_up(&mut self, friend: &Player, p: &Player) {
        if !self.over(p) {
            return;
        }
        p.set_health(HEALTH);
        _ = p.set_absorption(GOLD);
        p.send_title("", &format!("{} helped you up", friend.name));
        p.play_sound("minecraft:item.totem.use");
        friend.send_action_bar(&format!("{}{} is on their feet again", color::GREEN, p.name));
    }
}

impl Plugin for Brawl {
    fn enable() -> Result<Self, String> {
        Command::new("brawl")
            .description("Rules for a fight")
            .op_level(2)
            .permission("brawl.rules")
            .form([part::word("normal")])
            .form([part::word("combos")])
            .form([part::word("sumo")])
            .form([part::word("final")])
            .register()?;
        server::schedule(20, 20);
        Ok(Brawl::default())
    }

    fn on_command(&mut self, _sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        let given = Command::given();
        self.rules = match () {
            _ if given.has("combos") => Rules::Combos,
            _ if given.has("sumo") => Rules::Sumo,
            _ if given.has("final") => Rules::Final,
            _ => Rules::Normal,
        };
        for p in server::online_players() {
            _ = self.rules.hold_for(&p);
        }
        server::broadcast(&format!("{}{}", color::GOLD, self.rules.say()));
        Outcome::Allow
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        _ = self.rules.hold_for(&player);
        Outcome::Allow
    }

    fn on_dying(&mut self, entity: Entity, _cause: String, _attacker: Option<i32>, totem: Option<ItemStack>) -> DyingOutcome {
        if self.rules == Rules::Final {
            return DyingOutcome::Die;
        }
        if totem.is_some() || self.is_down(entity.id) {
            return DyingOutcome::Allow;
        }
        if entity.kind == "minecraft:player" {
            self.falls(entity.id);
            return DyingOutcome::Save(FAINT);
        }
        match entity.mob().and_then(|m| m.owner).and_then(|o| server::player_by_uuid(&o)) {
            Some(owner) if owner.location.dimension == entity.location.dimension => {
                entity.teleport(owner.location);
                DyingOutcome::Save(FAINT)
            }
            _ => DyingOutcome::Allow,
        }
    }

    fn on_timer(&mut self, _task: u32) -> Outcome {
        for (id, left) in std::mem::take(&mut self.down) {
            let Some(p) = server::get_player(id) else { continue };
            self.down.insert(id, left - 1);
            if left > 1 {
                p.send_action_bar(&format!("{} s", left - 1));
                _ = p.set_breath(u32::MAX);
            } else {
                self.over(&p);
                p.set_health(0.0);
            }
        }
        Outcome::Allow
    }

    fn on_interact_entity(&mut self, player: Player, entity: Entity, _hand: Hand) -> Outcome {
        if self.is_down(player.id) {
            return Outcome::Cancel;
        }
        let Some(p) = server::get_player(entity.id).filter(|p| self.is_down(p.id)) else { return Outcome::Allow };
        if player.location.distance(&p.location) <= REACH {
            self.help_up(&player, &p);
        }
        Outcome::Cancel
    }

    fn on_damage(&mut self, _player: Player, _amount: f32, _cause: String, attacker: Option<i32>) -> DamageOutcome {
        // (Hardly any harm: a blow that did none at all would not throw them either.)
        if self.rules == Rules::Sumo && attacker.is_some() { DamageOutcome::Change(0.01) } else { DamageOutcome::Allow }
    }

    fn on_knockback(&mut self, entity: Entity, push: Vec3, cause: KnockbackCause, _by: Option<i32>) -> KnockbackOutcome {
        let times = |n: f64| KnockbackOutcome::Change(Vec3 { x: push.x * n, y: push.y, z: push.z * n });
        match self.rules {
            _ if self.is_down(entity.id) => KnockbackOutcome::Cancel,
            _ if cause == KnockbackCause::Other => KnockbackOutcome::Allow,
            Rules::Normal | Rules::Final => KnockbackOutcome::Allow,
            Rules::Combos => times(0.5),
            Rules::Sumo => times(2.0),
        }
    }

    fn on_ignite(&mut self, entity: Entity, ticks: u32, cause: FireCause, _by: Option<i32>) -> AmountOutcome {
        let blow = matches!(cause, FireCause::Blow | FireCause::Shot);
        match self.rules {
            _ if self.is_down(entity.id) => AmountOutcome::Cancel,
            Rules::Sumo if blow => AmountOutcome::Cancel,
            Rules::Combos if blow => AmountOutcome::Change(ticks / 2),
            _ => AmountOutcome::Allow,
        }
    }

    fn on_splash(&mut self, splash: Splash) -> SplashOutcome {
        splash.sparing(|id| self.is_down(id))
    }

    fn on_death(&mut self, player: Player, _message: String) -> Outcome {
        self.over(&player);
        Outcome::Allow
    }

    fn on_quit(&mut self, player: Player) -> Outcome {
        self.over(&player);
        Outcome::Allow
    }

    fn disable(&mut self) {
        for id in self.down.keys().copied().collect::<Vec<_>>() {
            if let Some(p) = server::get_player(id) {
                self.over(&p);
            }
        }
        for p in server::online_players() {
            _ = p.set_rest_after_hurt(None);
        }
    }
}

flint_plugin::export!(Brawl);
