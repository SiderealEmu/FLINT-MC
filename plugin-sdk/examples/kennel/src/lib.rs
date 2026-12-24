//! Pets that are safe, and that do as they are told.
//!
//! - Nobody but its owner hurts a pet or a horse, leads it away, gets on it or looks into its bags,
//!   whichever way they try, and no lightning strikes where one is near.
//! - `/pets`: whose the pet is that you look at, and how old.
//! - `/pets stay` and `/pets come`: all of yours near you sit down, or get up and are with you.
//! - `/pets give <player>` and `/pets free`: the one you look at belongs to somebody else, or to nobody.

use flint_plugin::color;
use flint_plugin::prelude::*;

/// How far one sees one's pet, how far they hear, and how far they keep lightning away.
const LOOK: f64 = 8.0;
const CALL: f64 = 48.0;
const SAFE: f64 = 16.0;
/// Ticks of a Minecraft minute that a player would call one.
const MINUTE: u32 = 20 * 60;

struct Kennel;

/// Whether somebody has to do with a pet what they please. If not, they are told whose it is.
fn may(player: &Player, pet: &Entity) -> bool {
    let Some(owner) = pet.mob().and_then(|m| m.owner).filter(|o| *o != player.uuid) else { return true };
    player.send_action_bar(&format!("{}This is {}'s", color::GOLD, name_of(&owner)));
    false
}

fn name_of(uuid: &str) -> String {
    server::get_known_player(uuid).map_or_else(|| "somebody else".into(), |p| p.name)
}

/// "wolf" of `minecraft:wolf`.
fn kind(e: &Entity) -> String {
    e.kind.trim_start_matches("minecraft:").replace('_', " ")
}

/// The pet of theirs that a player looks at.
fn looked_at(p: &Player) -> Result<Entity, String> {
    let pet = p.target_entity(LOOK).ok_or("Look at a pet of yours")?;
    if pet.belongs_to(p) { Ok(pet) } else { Err(format!("This {} is not yours", kind(&pet))) }
}

fn about(p: &Player) -> Result<String, String> {
    let pet = p.target_entity(LOOK).ok_or("Look at a pet")?;
    let state = pet.mob().ok_or("This is no pet")?;
    let whose = state.owner.as_deref().map_or("nobody's".into(), |o| format!("{}'s", name_of(o)));
    let age = match state.grows_in {
        Some(ticks) => format!(", grown up in {} minutes", ticks.div_ceil(MINUTE)),
        None if state.baby => ", and stays small".into(),
        None => String::new(),
    };
    let lead = if state.lead.is_some() { ", on a lead" } else { "" };
    Ok(format!("This {} is {whose}{age}{lead}", kind(&pet)))
}

/// Have all pets that sit when told to do so, or get up and come.
fn call(p: &Player, come: bool) -> Result<String, String> {
    let mut heard = 0;
    for pet in server::entities_near(p.location, CALL) {
        // (A horse belongs to somebody too, but does not sit.)
        if !pet.belongs_to(p) || pet.set_sitting(!come).is_err() {
            continue;
        }
        heard += 1;
        if come && pet.mob().is_some_and(|m| m.lead.is_none()) {
            pet.teleport(p.location);
        }
    }
    match (heard, come) {
        (0, _) => Err("None of your pets is near".into()),
        (n, true) => Ok(format!("{n} came to you")),
        (n, false) => Ok(format!("{n} stay where they are")),
    }
}

fn give(p: &Player, name: &str) -> Result<String, String> {
    let pet = looked_at(p)?;
    let to = server::get_known_player(name).ok_or(format!("Nobody called {name} has been here"))?;
    pet.set_owner(Some(&to.uuid))?;
    if let Some(they) = server::player_by_uuid(&to.uuid) {
        they.send_message(&format!("{}{} gave you a {}", color::GOLD, p.name, kind(&pet)));
    }
    Ok(format!("This {} is {}'s now", kind(&pet), to.name))
}

fn free(p: &Player) -> Result<String, String> {
    let pet = looked_at(p)?;
    pet.set_lead(None)?;
    pet.set_owner(None)?;
    Ok(format!("This {} is nobody's now", kind(&pet)))
}

impl Plugin for Kennel {
    fn enable() -> Result<Self, String> {
        Command::new("pets")
            .description("Your pets")
            .form([])
            .form([part::word("stay")])
            .form([part::word("come")])
            .form([part::word("free")])
            .form([part::word("give"), part::text("player")])
            .register()?;
        Ok(Kennel)
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        let given = Command::given();
        let done = sender.player().ok_or("Only players have pets".to_string()).and_then(|p| {
            if let Some(name) = given.text("player") {
                give(p, name)
            } else if given.has("free") {
                free(p)
            } else if given.has("stay") || given.has("come") {
                call(p, given.has("come"))
            } else {
                about(p)
            }
        });
        match done {
            Ok(done) => server::reply(&format!("{}{done}", color::GREEN)),
            Err(why) => server::refuse(&why),
        }
        Outcome::Allow
    }

    fn on_interact_entity(&mut self, player: Player, entity: Entity, _hand: Hand) -> Outcome {
        Outcome::allow_if(may(&player, &entity))
    }
    fn on_mount(&mut self, rider: Entity, vehicle: Entity) -> Outcome {
        Outcome::allow_if(server::get_player(rider.id).is_none_or(|p| may(&p, &vehicle)))
    }
    fn on_lead(&mut self, player: Player, entity: Entity, _to: Option<LeadEnd>) -> Outcome {
        Outcome::allow_if(may(&player, &entity))
    }
    fn on_entity_damage(&mut self, entity: Entity, _amount: f32, _cause: String, attacker: Option<i32>) -> DamageOutcome {
        // Who shot, threw or lit it, if it was no blow. A dog that bites a dog is a matter of dogs.
        let who = attacker.or_else(|| server::get_origin().entity.map(|e| e.id)).and_then(server::get_player);
        if who.is_none_or(|p| may(&p, &entity)) { DamageOutcome::Allow } else { DamageOutcome::Cancel }
    }
    fn on_lightning(&mut self, at: Location, _cause: BoltCause, _by: Option<Entity>) -> Outcome {
        Outcome::allow_if(!server::entities_near(at, SAFE).iter().any(|e| e.mob().is_some_and(|m| m.owner.is_some())))
    }
}

flint_plugin::export!(Kennel);
