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

/// Bedrock clients never ask: they are told the names of this world beforehand, and again when
/// some of them change.
#[test]
fn bedrock_clients_are_told_the_names_of_the_world() {
    use crate::command::live::{Lists, Live};
    let mut s = sim("suggest-bedrock");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    let name = s.players.get(&id).unwrap().snap.name.to_string();
    let told = |s: &mut Sim, rx: &mut Rx, ticks: usize| -> Vec<Arc<Lists>> {
        for _ in 0..ticks {
            s.run_tick();
        }
        let news = std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| match &*e {
            Event::Commands { lists, .. } => lists.clone(),
            Event::CommandLists(lists) => Some(lists.clone()),
            _ => None,
        });
        news.collect()
    };
    for c in ["scoreboard objectives add one dummy", "scoreboard objectives add two trigger", "scoreboard players enable @a two", "team add red", "bossbar add b:x \"x\"", "data modify storage s:a v set value 1"] {
        run(&mut s, c);
    }
    // Whoever may not use those commands hears of what they may trigger alone.
    let now = told(&mut s, &mut rx, 41).pop().unwrap();
    assert_eq!((now.get(Live::OpenTriggers).as_slice(), now.get(Live::Objectives).len()), (&["two".to_string()][..], 0));
    run(&mut s, &format!("op {name}"));
    let now = told(&mut s, &mut rx, 1).pop().unwrap();
    for (list, want) in [(Live::Objectives, "one two"), (Live::Triggers, "two"), (Live::Teams, "red"), (Live::BossBars, "b:x"), (Live::Storage, "s:a"), (Live::Whitelist, ""), (Live::Operators, &*name)] {
        assert_eq!(now.get(list).join(" "), want, "{list:?}");
    }
    assert!(now.get(Live::TimeMarkers).contains(&"minecraft:day".to_string()) && now.get(Live::Templates).len() > 500);
    // Nothing new: nothing is sent.
    assert!(told(&mut s, &mut rx, 80).is_empty());
    run(&mut s, "team add blue");
    let news = told(&mut s, &mut rx, 80);
    assert_eq!((news.len(), news[0].get(Live::Teams).join(" ")), (1, "blue red".to_string()));
    // The names in data packs are not gathered again, they come with /reload.
    assert!(Arc::ptr_eq(now.get(Live::Templates), news[0].get(Live::Templates)));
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

/// On the console nobody's game completes what every world has: the server does it all.
#[test]
fn the_console_is_completed_too() {
    let mut s = sim("suggest-console");
    let (_, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let mut check = |line: &str, start: usize, words: &[&str]| assert_eq!(s.complete(line), (start, words.iter().map(|w| w.to_string()).collect()), "{line}");
    check("gamem", 0, &["gamemode"]);
    check(" /gamem", 2, &["gamemode"]);
    check("give @a diamond_sw", 8, &["minecraft:diamond_sword"]);
    check("setblock ~ ~ ~ minecraft:sandstone_w", 15, &["minecraft:sandstone_wall"]);
    check("clear @a #minecraft:bed", 9, &["#minecraft:beds"]);
    check("particle happy_v", 9, &["minecraft:happy_villager"]);
    check("playsound entity.cow.mi", 10, &["minecraft:entity.cow.milk"]);
    // Flint's own, and what is not in the game's tree.
    check("upg", 0, &["upgrade"]);
    check("upgrade ", 0, &[]);
    check("crosssave li", 10, &["link", "list"]);
    check("replay sp", 7, &["speed"]);
    check("nothing ", 0, &[]);
    assert!(s.complete("").1.is_sorted());
}
