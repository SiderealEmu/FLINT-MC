//! Guards for a town, and people for them to look after.
//!
//! - `/guard sword` and `/guard bow`: a guard stands where you are, fights the monsters they see
//!   and whoever hurts them. The archer shoots from where they stand.
//! - `/guard follow`: the guard nearest to you comes with you, and fights whoever hurts you.
//! - `/guard mark`, at two places or more, then `/guard round`: they walk from one to the next and
//!   back, and say when they are through.
//! - `/guard here`: they stand where you are. `/guard dismiss`: they go home.
//! - `/guard baker`: somebody who lives here, strolls about and runs from monsters.
//!
//! What they are at is saved with them, and goes on without the plugin.

use flint_plugin::color;
use flint_plugin::prelude::*;
use std::collections::HashMap;

/// How far a command reaches, and a voice.
const NEAR: f64 = 32.0;
const EARSHOT: f64 = 16.0;
/// How long a guard looks about at each place of a round, in ticks.
const REST: u32 = 40;
/// What is kept with the people of this plugin: what they are.
const JOB: &str = "job";

#[derive(Default)]
struct Garrison {
    /// The places players have marked for a round, by UUID.
    marks: HashMap<String, Vec<Vec3>>,
}

fn job(e: &Entity) -> Option<String> {
    e.data(JOB)
}

/// Somebody new, at a place, who does this.
fn hire(name: &str, job: &str, at: Location, hand: &str) -> Result<Entity, String> {
    let who = Npc::new(name).movable().vulnerable().watching(6.0).spawn(at)?;
    who.set_data(JOB, job)?;
    who.set_equipment(EquipmentSlot::MainHand, Some(&ItemStack::new(hand, 1)))?;
    Ok(who)
}

/// Whom guards fight. One with a bow hits harder than one with a sword, and less often.
fn orders(job: &str) -> Fighter {
    let all = Fighter::against(["#flint:monsters", "#minecraft:raiders"]).striking_back();
    match job {
        "archer" => all.seeing(20.0).arrows(6.0).every(30),
        _ => all.blows(5.0).at_speed(1.2),
    }
}

fn guard(p: &Player, job: &str) -> Result<String, String> {
    let (name, hand) = if job == "archer" { ("Archer", "minecraft:bow") } else { ("Guard", "minecraft:iron_sword") };
    let who = hire(name, job, p.location, hand)?;
    who.set_fighter(Some(&orders(job)))?;
    who.set_task(StayTask::near(p.location, 0.0))?;
    Ok(format!("{name} on duty"))
}

fn baker(p: &Player) -> Result<String, String> {
    let who = hire("Baker", "baker", p.location, "minecraft:bread")?;
    who.set_task(AvoidTask::from(["#flint:monsters"], 10.0).at_speed(1.3))?;
    Ok("The bakery is open".into())
}

/// The guard nearest to a player.
fn nearest(p: &Player) -> Result<Entity, String> {
    let from = p.location;
    let away = |e: &Entity| (e.location.x - from.x).powi(2) + (e.location.y - from.y).powi(2) + (e.location.z - from.z).powi(2);
    let guards = server::entities_near(from, NEAR).into_iter().filter(|e| job(e).is_some_and(|j| j != "baker"));
    guards.min_by(|a, b| away(a).total_cmp(&away(b))).ok_or_else(|| "There is no guard near".into())
}

/// What somebody says, to those who hear it.
fn say(who: &Entity, line: &str) {
    for p in server::entities_near(who.location, EARSHOT).iter().filter_map(|e| server::get_player(e.id)) {
        p.send_message(&format!("{}{}: {}{line}", color::GRAY, who.name.as_deref().unwrap_or("Guard"), color::WHITE));
    }
}

impl Garrison {
    fn order(&mut self, p: &Player, given: &Given) -> Result<String, String> {
        if given.has("sword") {
            return guard(p, "guard");
        }
        if given.has("bow") {
            return guard(p, "archer");
        }
        if given.has("baker") {
            return baker(p);
        }
        if given.has("mark") {
            let places = self.marks.entry(p.uuid.clone()).or_default();
            places.push(p.location.into());
            return Ok(format!("Place {} of the round", places.len()));
        }
        let who = nearest(p)?;
        let job = job(&who).unwrap_or_default();
        if given.has("dismiss") {
            who.remove();
            return Ok("Dismissed".into());
        }
        if given.has("follow") {
            who.set_task(FollowTask::after(&p.uuid).jumping(24.0).at_speed(1.2))?;
            who.set_fighter(Some(&orders(&job).guarding(&p.uuid)))?;
            return Ok("They are with you".into());
        }
        who.set_fighter(Some(&orders(&job)))?;
        if given.has("round") {
            let places = self.marks.get(&p.uuid).filter(|m| m.len() > 1).ok_or("Mark two places first, with /guard mark")?;
            who.set_task(PatrolTask::back_and_forth(places.iter().copied()).resting(REST))?;
            self.marks.remove(&p.uuid);
            return Ok("They are on their round".into());
        }
        who.set_task(StayTask::near(p.location, 0.0))?;
        Ok("They stand here".into())
    }
}

impl Plugin for Garrison {
    fn enable() -> Result<Self, String> {
        let mut command = Command::new("guard").description("Guards for your town").op_level(2);
        for word in ["sword", "bow", "baker", "mark", "round", "follow", "here", "dismiss"] {
            command = command.form([part::word(word)]);
        }
        command.register()?;
        Ok(Garrison::default())
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, _args: Vec<String>) -> Outcome {
        let done = match sender.player() {
            Some(p) => self.order(p, &Command::given()),
            None => Err("Only players hire guards".into()),
        };
        match done {
            Ok(done) => server::reply(&format!("{}{done}", color::GREEN)),
            Err(why) => server::refuse(&why),
        }
        Outcome::Allow
    }

    fn on_target(&mut self, mob: Entity, target: Entity) -> Outcome {
        if job(&mob).is_some() {
            say(&mob, &format!("Halt, {}!", target.kind.trim_start_matches("minecraft:").replace('_', " ")));
        }
        Outcome::Allow
    }

    fn on_arrive(&mut self, mob: Entity, place: Vec3, there: bool) -> Outcome {
        if let Some(MobTask::Patrol(round)) = mob.task().filter(|_| job(&mob).is_some()) {
            if !there {
                say(&mob, "I can't get through");
            } else if round.places.first() == Some(&place) {
                say(&mob, "All is quiet");
            }
        }
        Outcome::Allow
    }
}

flint_plugin::export!(Garrison);
