//! Plugins that never stop setting things off: a command that runs itself, deaths that come of
//! deaths. The server goes on, and says what is wrong. (The example `misbehave` does it all.)

use super::brain_tests::calm;
use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::plugin::{self as pl, Chain};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn world(name: &str) -> Option<(TestSim, i32, Rx)> {
    let mut s = sim(name);
    calm(&mut s);
    let (id, rx) = join(&mut s, [0.5, -60.0, 0.5]);
    // (Thousands of mobs come and go here: none is to have the player's number.)
    s.next_id = id + 1;
    let rt = pl::runtime_tests::load(name, &["misbehave"])?;
    s.plugins.replace(Some(rt));
    s.plugins.enabled = true;
    s.with_plugins(|rt, h| rt.enable_all(h));
    Some((s, id, rx))
}

/// What the console reads.
fn console(s: &mut Sim, line: &str) -> String {
    s.console_command(line, false).join("\n")
}

/// How many deaths the plugin has heard of.
fn deaths(s: &mut Sim) -> u32 {
    let (loads, _) = s.plugins.runtime().unwrap().loads();
    loads[0].game.iter().find(|(what, _)| what.name() == "on_entity_death").map_or(0, |(_, spent)| spent.calls as u32)
}

#[test]
fn a_command_that_runs_itself_ends() {
    let Some((mut s, id, _rx)) = world("loops-command") else { return };
    let calls = |s: &Sim| s.plugins.runtime().unwrap().loads().0[0].game.iter().find(|(what, _)| what.name() == "on_command").map_or(0, |c| c.1.calls as u32);
    // `/pardon` of a plugin that wants the game's own runs itself, and so on.
    let said = console(&mut s, "pardon Steve");
    assert!(said.contains("pardon said: /pardon of the plugin misbehave was not run: "), "{said}");
    assert_eq!(calls(&s), Chain::COMMANDS + 1);
    s.handle(ToGame::Command { id, line: "circle".into(), signed: None });
    assert_eq!(calls(&s), 2 * (Chain::COMMANDS + 1));
    // One that runs itself three times over would never be through.
    console(&mut s, "circle 3");
    let n = calls(&s);
    assert!(n > Chain::COMMANDS_AT_ONCE && n < 2 * Chain::COMMANDS_AT_ONCE, "{n}");
    // The next command knows nothing of all this.
    assert_eq!(console(&mut s, "files"), "files ok");
    assert_eq!(console(&mut s, "pardon Steve"), said);
}

#[test]
fn deaths_that_come_of_deaths_take_turns_with_the_game() {
    let Some((mut s, ..)) = world("loops-deaths") else { return };
    console(&mut s, "litter 1");
    assert_eq!(deaths(&mut s), Chain::EVENTS);
    // The rest has not been forgotten.
    s.run_tick();
    let after = deaths(&mut s);
    assert!((2 * Chain::EVENTS - 1..=2 * Chain::EVENTS + 1).contains(&after), "{after}");
    console(&mut s, "litter 0");
    for _ in 0..3 {
        s.run_tick();
    }
    let end = deaths(&mut s);
    s.run_tick();
    assert_eq!(deaths(&mut s), end, "it is over");
}

#[test]
fn a_player_sent_to_and_fro_is_somewhere_in_the_end() {
    let Some((mut s, id, _rx)) = world("loops-journeys") else { return };
    s.handle(ToGame::Command { id, line: "pingpong".into(), signed: None });
    for _ in 0..5 {
        s.run_tick();
    }
    assert!(s.players.get(&id).is_some());
    s.console_command("pingpong", false);
    for _ in 0..5 {
        s.run_tick();
    }
    assert!(s.players.get(&id).is_some());
}
