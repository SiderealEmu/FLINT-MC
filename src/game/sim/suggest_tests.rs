//! Tab completion: what a player is told about how a command could go on. Every answer here is
//! vanilla's own.

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// Ask one question as a player, a tick after the one before.
fn ask(s: &mut Sim, id: i32, rx: &mut Rx, text: &str) -> (u32, u32, Vec<String>) {
    s.run_tick();
    while rx.try_recv().is_ok() {}
    s.suggest(id, 7, text.to_string());
    told(rx).unwrap_or_else(|| panic!("no answer to {text}"))
}

fn told(rx: &mut Rx) -> Option<(u32, u32, Vec<String>)> {
    std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| match &*e {
        Event::Suggestions { transaction: 7, start, len, list } => Some((*start, *len, list.iter().map(|x| x.0.clone()).collect())),
        _ => None,
    })
}

fn run(s: &mut Sim, c: &str) {
    s.console_command(c, false);
}

#[test]
fn commands_are_completed_like_vanilla_s() {
    let mut s = sim("suggest");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let name = s.players.get(&id).unwrap().snap.name.to_string();
    run(&mut s, &format!("op {name}"));
    for c in ["scoreboard objectives add one dummy", "scoreboard objectives add two trigger", "team add red", "tag @a add new", "bossbar add b:x \"x\"", "data modify storage s:a v set value 1", "summon pig 2 -60 2 {Tags:[there]}"] {
        run(&mut s, c);
    }
    let mut check = |text: &str, start: u32, want: &[&str]| {
        let (from, len, list) = ask(&mut s, id, &mut rx, text);
        assert_eq!(list, want, "{text}");
        if !want.is_empty() {
            assert_eq!((from, from + len), (start, text.encode_utf16().count() as u32), "{text}");
        }
    };
    // Words, however they are typed, and not one that is there already.
    check("/scoreboard pl", 12, &["players"]);
    check("/SCOREBOARD pl", 0, &[]);
    check("/scoreboard PL", 12, &["players"]);
    check("/gamemode s", 10, &["spectator", "survival"]);
    check("/gamemode survival", 0, &[]);
    // What the world has.
    check("/scoreboard players set @s ", 27, &["one", "two"]);
    check("/scoreboard players enable @s ", 30, &["two"]);
    check("/team join ", 11, &["red"]);
    check("/tag @s remove ", 15, &["new"]);
    check("/tag @e[tag=there] remove ", 26, &["there"]);
    check("/bossbar get x", 13, &["b:x"]);
    check("/data get storage ", 18, &["s:a"]);
    // Selectors, by where in them the typing stopped.
    check("/tag @", 5, &["@a", "@e", "@n", "@p", "@r", "@s"]);
    check("/tag @e", 7, &["["]);
    check("/tag @e[so", 8, &["sort="]);
    check("/tag @e[sort=", 13, &["arbitrary", "furthest", "nearest", "random"]);
    check("/tag @e[limit=1", 15, &[",", "]"]);
    check("/tag @e[gamemode=!creative,gamemode=", 36, &["!adventure", "!creative", "!spectator", "!survival"]);
    // Places count in UTF-16.
    check("/execute as \"\u{1F600}\" run team join ", 31, &["red"]);
    // No command at all.
    check("/nothing ", 0, &[]);
}

/// The names of commands somebody may not use stay with the server.
#[test]
fn only_what_somebody_may_do_is_completed() {
    let mut s = sim("suggest-rights");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    assert!(ask(&mut s, id, &mut rx, "/gam").2.is_empty());
    assert_eq!(ask(&mut s, id, &mut rx, "/tel").2, ["tell"]);
}

/// One answer a tick, to the question that was asked last.
#[test]
fn one_question_is_answered_each_tick() {
    let mut s = sim("suggest-often");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.run_tick();
    while rx.try_recv().is_ok() {}
    for text in ["/tel", "/m", "/he"] {
        s.suggest(id, 7, text.to_string());
    }
    assert_eq!(told(&mut rx).map(|t| t.2), Some(vec!["tell".to_string()]));
    assert_eq!(told(&mut rx), None);
    s.run_tick();
    assert_eq!(told(&mut rx).map(|t| t.2), Some(vec!["help".to_string()]));
    s.run_tick();
    assert_eq!(told(&mut rx), None);
}
