//! Plugins' commands as they are used (`plugin_commands.rs`): by players of any level, by the
//! console, by command blocks and functions, and behind `/execute`. The example plugin `warps`
//! says how its commands are written, `hello` does not.

use super::brain_tests::calm;
use super::environment_tests::join;
use super::growing_tests::summon;
use super::plugins::strip_codes;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::command::live::Live;
use crate::command::tree::ROOT;
use crate::plugin as pl;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A flat world with these plugins and a player who is an operator (None: the example plugins are
/// not built).
fn world(name: &str, plugins: &[&str]) -> Option<(TestSim, i32, Rx)> {
    let mut s = sim(name);
    calm(&mut s);
    let (id, rx) = join(&mut s, [0.5, -60.0, 0.5]);
    make_operator(&mut s, id);
    let rt = pl::runtime_tests::load(name, plugins)?;
    s.plugins.replace(Some(rt));
    s.plugins.enabled = true;
    s.with_plugins(|rt, h| rt.enable_all(h));
    Some((s, id, rx))
}

fn make_operator(s: &mut Sim, id: i32) {
    let (uuid, name) = (s.players[&id].snap.uuid, s.players[&id].snap.name.to_string());
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid, name, level: 4, bypasses_limit: false });
}

fn console(s: &mut Sim, line: &str) -> String {
    s.console_command(line, false).join("\n")
}

/// What a player reads after they typed a command.
fn typed(s: &mut Sim, id: i32, rx: &mut Rx, line: &str) -> String {
    while rx.try_recv().is_ok() {}
    s.handle(ToGame::Command { id, line: line.into(), signed: None });
    let said = |e: Arc<Event>| if let Event::Message { text, overlay: false } = &*e { Some(strip_codes(&text.to_plain())) } else { None };
    std::iter::from_fn(|| rx.try_recv().ok()).filter_map(said).collect::<Vec<_>>().join("\n")
}

/// A command that a plugin runs quietly: operators read nothing of it, and the plugin knows how it went.
#[test]
fn a_command_run_quietly() {
    let Some((mut s, id, mut rx)) = world("quietly", &["misbehave"]) else { return };
    let mut run = |line: &str| {
        let said = console(&mut s, &format!("quietly {line}"));
        let read = std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(&**e, Event::Message { .. })).count();
        assert_eq!(read, 0, "{line}: the operator reads of it");
        said
    };
    assert_eq!(run("setblock 1 -60 1 stone"), r#"Ok(["Changed the block at 1, -60, 1"])"#);
    assert_eq!(run("setblock 1 -60 1 stone"), r#"Err(Error { kind: ErrorKind::Other, message: "Could not set the block" })"#);
    assert_eq!(run("execute if block 1 -60 1 stone"), r#"Ok(["Test passed"])"#);
    assert_eq!(run("execute if block 1 -60 1 dirt"), r#"Err(Error { kind: ErrorKind::Other, message: "Test failed" })"#);
    assert!(run("nonsense").starts_with(r#"Err(Error { kind: ErrorKind::Other, message: "Unknown or incomplete command"#));
    // The game says nothing of what goes wrong behind `execute as`, but the plugin should know.
    assert_eq!(run("execute as @a at @s run setblock 1 -60 1 stone"), r#"Err(Error { kind: ErrorKind::Other, message: "Could not set the block" })"#);
    assert_eq!(run("execute as @a at @s run setblock 2 -60 1 stone"), r#"Ok(["Changed the block at 2, -60, 1"])"#);
    assert_eq!(run("execute as @e[type=cow] run say moo"), r#"Err(Error { kind: ErrorKind::Other, message: "nothing came of it" })"#);
    // Commands of plugins run once this call is over, those of the server at once.
    assert_eq!(run("circle 1"), "Ok([])");
    // One that is not quiet is told to operators as ever, also after a quiet one.
    console(&mut s, "setblock 3 -60 1 stone");
    let read = std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(&**e, Event::Message { .. })).count();
    assert_eq!(read, 1);
    assert!(s.players.contains_key(&id) && s.cmd.asked.is_none());
}

/// Things a plugin puts into the world by way of `/summon` are not told to operators either.
#[test]
fn what_a_plugin_spawns_is_not_told() {
    let mut s = sim("spawns-quietly");
    calm(&mut s);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    make_operator(&mut s, id);
    while rx.try_recv().is_ok() {}
    let at = pl::Location { dimension: pl::Dimension::Overworld, x: 4.5, y: -50.0, z: 0.5, yaw: 0.0, pitch: 0.0 };
    for (kind, data) in [("falling_block", "{BlockState:{Name:\"minecraft:sand\"},Time:1}"), ("experience_orb", "{Value:3s}"), ("tnt", "{fuse:60s}"), ("item", "{Item:{id:\"minecraft:stone\",count:1}}")] {
        let made = pl::Host::spawn_entity(&mut *s, &format!("minecraft:{kind}"), at.clone(), Some(data));
        assert!(made.is_ok_and(|e| s.entities.contains_key(&e)), "{kind}");
    }
    let read = std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(&**e, Event::Message { .. })).count();
    assert_eq!(read, 0, "the operator reads of them");
}

/// Neither are game rules, and a plugin that asks for what a rule cannot be is told so.
#[test]
fn what_a_plugin_makes_a_rule_is_not_told() {
    let mut s = sim("rules-quietly");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    make_operator(&mut s, id);
    while rx.try_recv().is_ok() {}
    pl::Host::set_game_rule(&mut *s, "random_tick_speed", Some("7"), None).unwrap();
    pl::Host::set_game_rule(&mut *s, "minecraft:keep_inventory", Some("true"), None).unwrap();
    // The names of older versions do as well, where the value means the same.
    pl::Host::set_game_rule(&mut *s, "doDaylightCycle", Some("false"), None).unwrap();
    assert_eq!(["doDaylightCycle", "advance_time", "disableRaids"].map(|r| pl::Host::game_rule(&*s, r, None)), [Some("false".into()), Some("false".into()), None]);
    assert!(pl::Host::set_game_rule(&mut *s, "disableRaids", Some("true"), None).is_err_and(|e| e.contains("raids now")));
    assert_eq!((s.rules.get("random_tick_speed"), s.rules.get("keep_inventory")), (7, 1));
    assert!(pl::Host::set_game_rule(&mut *s, "random_tick_speed", Some("-7"), None).is_err_and(|e| !e.is_empty()));
    assert_eq!(s.rules.get("random_tick_speed"), 7);
    let read = std::iter::from_fn(|| rx.try_recv().ok()).filter(|e| matches!(&**e, Event::Message { .. })).count();
    assert_eq!(read, 0, "the operator reads of them");
}

/// `minecraft:pardon` is the game's own `/pardon` where a plugin has one of that name.
#[test]
fn the_games_own_command_beside_a_plugins() {
    let Some((mut s, id, mut rx)) = world("games-own", &["misbehave"]) else { return };
    let name = s.players[&id].snap.name.to_string();
    let vanilla = "Nothing changed. The player isn't banned";
    let unknown = "Unknown or incomplete command. See below for error";
    assert!(console(&mut s, &format!("pardon {name}")).starts_with("pardon said: "));
    assert_eq!(console(&mut s, &format!("minecraft:pardon {name}")), vanilla);
    assert_eq!(console(&mut s, &format!("execute run minecraft:pardon {name}")), vanilla);
    assert_eq!(console(&mut s, &format!("unban {name}")), vanilla);
    // Names that lead to another, and what neither has.
    assert_eq!(console(&mut s, "minecraft:whitelist list"), "There are no whitelisted players");
    assert!(console(&mut s, "minecraft:circle 1").starts_with(unknown), "a plugin's");
    assert!(console(&mut s, "minecraft:plugins").starts_with(unknown), "the server's");
    assert!(console(&mut s, &format!("minecraft:minecraft:pardon {name}")).starts_with(unknown));
    // An operator may type it. (No list of commands has the game's own a second time.)
    assert_eq!(typed(&mut s, id, &mut rx, &format!("minecraft:pardon {name}")), vanilla);
    let tree = s.command_tree_for(id).unwrap();
    assert!(tree.node(ROOT).children.iter().all(|&c| !tree.node(c).name.starts_with("minecraft:")));
    // Other players would get round a plugin's command with it, but a plugin may run it as them.
    s.cmd.admin.ops.clear();
    assert!(typed(&mut s, id, &mut rx, "minecraft:list").starts_with(unknown));
    assert!(typed(&mut s, id, &mut rx, "as minecraft:list").starts_with("There are 1 of a max of "));
    assert!(typed(&mut s, id, &mut rx, &format!("as minecraft:pardon {name}")).starts_with(unknown), "it is no way to more rights");
    // Command blocks and functions have the game's own under its own name.
    let src = s.server_source(commands::Origin::Block);
    assert!(!s.may_ask_the_game(&src));
    // Without plugins there is no such name, as in vanilla.
    s.plugins.replace(None);
    assert!(console(&mut s, &format!("minecraft:pardon {name}")).starts_with(unknown));
    assert_eq!(console(&mut s, &format!("pardon {name}")), vanilla);
}

fn place(s: &Sim, id: i32) -> [i32; 3] {
    let at = s.players[&id].snap.pos;
    [at.x, at.y, at.z].map(|c| c.floor() as i32)
}

fn completed(s: &mut Sim, id: i32, line: &str) -> Vec<String> {
    let src = s.player_source(id).unwrap();
    let mut names: Vec<String> = s.suggestions(&src, line).1.into_iter().map(|n| n.0).collect();
    names.sort_by_key(|n| n.trim_matches('"').to_string());
    names
}

#[test]
fn what_is_typed_reaches_the_plugin_worked_out() {
    let Some((mut s, id, mut rx)) = world("commands-parts", &["warps"]) else { return };
    summon(&mut s, "cow", [3.5, -60.0, 0.5], "Tags:[\"it\"]");
    let me = s.players[&id].snap.name.to_string();
    let mut what = |line: &str| typed(&mut s, id, &mut rx, format!("parts {line}").trim());
    for (line, answer) in [
        ("choice red", "choice: the text \"red\"".to_string()),
        ("yes-no true", "yes-no: true".into()),
        ("whole 64", "whole: 64".into()),
        ("number 0.25", "number: 0.25".into()),
        ("time 2s", "time: 40".into()),
        ("player @s", format!("player: the player {me}")),
        ("players @a", format!("players: players: {me}")),
        ("entity @n[type=cow]", "entity: a minecraft:cow".into()),
        ("entities @e[type=!player]", "entities: entities: minecraft:cow".into()),
        ("position ~ ~1 ~-2.5", "position: 0.50 -59.00 -2.00 in minecraft:overworld".into()),
        ("position 5 -60 7", "position: 5.50 -60.00 7.50 in minecraft:overworld".into()),
        ("block-position ~ ~-1 ~", "block-position: the block at 0 -61 0".into()),
        ("item diamond_pickaxe[damage=7]", "item: minecraft:diamond_pickaxe, damaged by 7".into()),
        ("block oak_stairs[facing=east]", "block: the block minecraft:oak_stairs[facing=east]".into()),
        ("dimension the_nether", "dimension: minecraft:the_nether".into()),
        ("text \"good morning\" dear all", "text: the text \"good morning\" and the text \"dear all\"".into()),
        ("value red", "value: the text \"red\"".into()),
        ("here", format!("{me} is at 0.50 -60.00 0.50 in minecraft:overworld")),
    ] {
        assert_eq!(what(line), answer, "/parts {line}");
    }
    // What fits no form is the game's to say, and the plugin hears nothing of it.
    for (line, why) in [
        ("choice pink", "pink"),
        ("whole 65", "Integer must not be more than 64"),
        ("number -1", "must not be less than 0"),
        ("player nobody", "No player was found"),
        ("entities @e[type=pig]", "No entity was found"),
        ("block no_such_block", "Unknown block type 'minecraft:no_such_block'"),
        ("dimension nowhere", "Unknown dimension 'minecraft:nowhere'"),
        ("everything", "Incorrect argument for command"),
        ("", "Unknown or incomplete command"),
    ] {
        let said = what(line);
        assert!(said.contains(why), "/parts {line}: {said}");
    }
}

#[test]
fn a_warp_is_reached_from_everywhere_commands_run() {
    let Some((mut s, id, mut rx)) = world("commands-warps", &["warps"]) else { return };
    let (guest, mut guests) = join(&mut s, [2.5, -60.0, 0.5]);
    let guest_name = s.players[&guest].snap.name.to_string();
    assert_eq!(typed(&mut s, id, &mut rx, "warps"), "There are no warps");
    assert_eq!(typed(&mut s, id, &mut rx, "setwarp home 5 -60 9"), "home is at 5.5 -60.0 9.5 now");
    assert_eq!(console(&mut s, "setwarp \"Old town\" -4 -60 -4"), "Old town is at -3.5 -60.0 -3.5 now");
    assert_eq!(typed(&mut s, id, &mut rx, "warp home"), format!("{} is at home now", s.players[&id].snap.name));
    assert_eq!(place(&s, id), [5, -60, 9]);
    // `~ ~ ~` and no place at all are where the command is run, not where its user stands.
    typed(&mut s, id, &mut rx, "execute positioned 12 -60 12 run setwarp there");
    typed(&mut s, id, &mut rx, "execute positioned 1 -60 1 run setwarp near ~2 ~ ~");
    typed(&mut s, id, &mut rx, "warp there");
    assert_eq!(place(&s, id), [12, -60, 12]);
    typed(&mut s, id, &mut rx, "warp near");
    assert_eq!(place(&s, id), [3, -60, 1]);

    // A guest may go, not make places, and not send others.
    assert_eq!(typed(&mut s, guest, &mut guests, "warp \"old town\""), format!("{guest_name} is at old town now"));
    assert_eq!(place(&s, guest), [-4, -60, -4]);
    assert!(typed(&mut s, guest, &mut guests, "setwarp mine").contains("Unknown or incomplete command"));
    let name = s.players[&id].snap.name.to_string();
    assert_eq!(typed(&mut s, guest, &mut guests, &format!("warp home {name}")), "You may only go there yourself");
    console(&mut s, &format!("perm player {guest_name} add warps.send"));
    console(&mut s, &format!("perm player {guest_name} add warps.edit"));
    assert_eq!(typed(&mut s, guest, &mut guests, &format!("warp home {name}")), format!("{name} is at home now"));
    assert_eq!(typed(&mut s, guest, &mut guests, "setwarp mine 0 -60 0"), "mine is at 0.5 -60.0 0.5 now");

    // As somebody else: the plugin has the player it is run as, the answer goes to who typed it.
    assert_eq!(typed(&mut s, id, &mut rx, &format!("execute as {guest_name} run warp home")), format!("{guest_name} is at home now"));
    assert_eq!(place(&s, guest), [5, -60, 9]);
    assert_eq!(console(&mut s, "execute as @a run warp mine").lines().count(), 2);
    assert_eq!((place(&s, id), place(&s, guest)), ([0, -60, 0], [0, -60, 0]));
    assert_eq!(console(&mut s, "warp home"), "Say who is to go there");

    // What a plugin refuses has failed.
    console(&mut s, "scoreboard objectives add t dummy");
    let mut worked = |line: &str| {
        console(&mut s, &format!("execute store success score x t run {line}"));
        console(&mut s, "scoreboard players get x t").contains("has 1 ")
    };
    assert!(worked("warp home @a"));
    assert!(!worked("warp nowhere @a"));
    assert!(!worked("warp home"));

    // Longer names: the plugin's own always work.
    assert_eq!(typed(&mut s, guest, &mut guests, "warps:warp home"), format!("{guest_name} is at home now"));
    assert!(typed(&mut s, id, &mut rx, "delwarp home").contains("no home any more"));
    assert_eq!(typed(&mut s, id, &mut rx, "warp home"), "There is no warp called home: /warps lists them");
}

#[test]
fn command_blocks_and_functions_use_plugins_commands() {
    let Some((mut s, id, mut rx)) = world("commands-blocks", &["warps"]) else { return };
    console(&mut s, "setwarp home 5 -60 9");
    console(&mut s, "scoreboard objectives add t dummy");
    let block = |s: &mut TestSim, line: &str| {
        console(s, "setblock 0 -60 5 air");
        console(s, &format!("setblock 0 -60 5 command_block{{Command:\"{line}\",auto:1b}}"));
        s.run(3);
        let last = console(s, "data get block 0 -60 5 LastOutput");
        (console(s, "data get block 0 -60 5 SuccessCount").ends_with(": 1"), last)
    };
    let (worked, last) = block(&mut s, "warp home @p");
    assert!(worked && last.contains("is at home now"), "{last}");
    assert_eq!(place(&s, id), [5, -60, 9]);
    let (worked, last) = block(&mut s, "warp nowhere @p");
    assert!(!worked && last.contains("There is no warp called nowhere"), "{last}");
    // The place is the block's.
    let (worked, last) = block(&mut s, "setwarp gate");
    assert!(worked && last.contains("gate is at 0.5 -59.5 5.5 now"), "{last}");
    // Nobody gets the console's rights through one.
    for line in ["plugins", "plugins off warps", "perm player p1000 add minecraft.command.stop"] {
        let (worked, last) = block(&mut s, line);
        assert!(!worked, "{line}: {last}");
    }
    assert!(typed(&mut s, id, &mut rx, "execute run plugins").contains("warps"));

    // Functions, with parts that are filled in, and one that a pack brings before the plugin.
    let write = |s: &TestSim, files: &[(&str, &str)]| {
        let root = s.dir.join("datapacks/p");
        std::fs::create_dir_all(root.join("data/t/function")).unwrap();
        for (name, text) in files {
            std::fs::write(root.join(format!("data/t/function/{name}.mcfunction")), text).unwrap();
        }
        std::fs::write(root.join("pack.mcmeta"), r#"{"pack": {"min_format": 129, "max_format": 129, "description": "test"}}"#).unwrap();
    };
    write(&s, &[("go", "warp gate @a\n"), ("to", "$warp $(to) @a\n"), ("odd", "warp\n"), ("typed", "parts whole 3\nsay done\n")]);
    console(&mut s, "reload");
    console(&mut s, "datapack enable \"file/p\"");
    console(&mut s, "function t:go");
    assert_eq!(place(&s, id), [0, -60, 5]);
    console(&mut s, "function t:to {to: \"home\"}");
    assert_eq!(place(&s, id), [5, -60, 9]);
    assert!(console(&mut s, "function t:odd").contains("Unknown function"), "a line that fits no form is no function");
    // (What plugins say in a function nobody reads, as with the game's own commands.)
    assert!(!typed(&mut s, id, &mut rx, "function t:typed").contains("whole: 3"));

    // Without the plugin its commands are gone, for functions too; with it they are back.
    s.plugins.replace(None);
    s.plugin_commands_changed();
    console(&mut s, "function t:go");
    assert_eq!(place(&s, id), [5, -60, 9], "nobody went anywhere");
    console(&mut s, "reload");
    assert!(console(&mut s, "function t:go").contains("Unknown function"));
    let rt = pl::runtime_tests::load("commands-blocks-again", &["warps"]).unwrap();
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    console(&mut s, "setwarp gate 1 -60 1");
    console(&mut s, "function t:go");
    assert_eq!(place(&s, id), [1, -60, 1], "the function was read when the plugin came");
}

#[test]
fn both_editions_are_shown_how_commands_go_on() {
    let Some((mut s, id, mut rx)) = world("commands-lists", &["warps"]) else { return };
    let (guest, _g) = join(&mut s, [2.5, -60.0, 0.5]);
    console(&mut s, "setwarp home 5 -60 9");
    console(&mut s, "setwarp \"Old town\" 5 -60 9");
    assert_eq!(completed(&mut s, id, "warp "), ["home", "\"old town\""]);
    assert_eq!(completed(&mut s, id, "warp ho"), ["home"]);
    assert_eq!(completed(&mut s, guest, "warp "), ["home", "\"old town\""]);
    assert!(completed(&mut s, id, "warp home ").contains(&"@a".to_string()));
    assert_eq!(completed(&mut s, id, "parts choice "), ["blue", "green", "red"]);
    assert_eq!(completed(&mut s, id, "parts yes-no "), ["false", "true"]);
    assert_eq!(completed(&mut s, id, "parts text "), ["\"good morning\"", "hello"]);
    assert_eq!(completed(&mut s, id, "parts text hello all m"), ["moon"]);
    assert_eq!(completed(&mut s, id, "execute as @a run warp h"), ["home"]);
    assert!(completed(&mut s, id, "parts ").contains(&"block-position".to_string()));

    // The tree Java players are sent, and the lists Bedrock players are told.
    while rx.try_recv().is_ok() {}
    s.send_commands(id);
    let sent = std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| if let Event::Commands { tree, .. } = &*e { tree.clone() } else { None });
    let tree = sent.unwrap();
    let node = |path: &[&str]| {
        path.iter().fold(ROOT, |at, name| *tree.node(at).children.iter().find(|&&c| &*tree.node(c).name == *name).unwrap_or_else(|| panic!("no {name}")))
    };
    assert!(tree.node(node(&["warp", "name"])).executable && tree.node(node(&["warp", "name", "who"])).executable);
    assert!(!tree.node(node(&["parts", "whole"])).executable);
    s.players.get_mut(&guest).unwrap().snap.edition = Edition::Bedrock;
    assert_eq!(**s.command_lists(guest, None).unwrap().get(Live::Own("warps:places")), ["home", "\"old town\""]);
    console(&mut s, "delwarp home");
    assert_eq!(completed(&mut s, id, "warp "), ["\"old town\""]);
    // A guest's has neither what they may not use nor the long names.
    let theirs = s.command_tree_for(guest).unwrap();
    let names: Vec<&str> = theirs.node(ROOT).children.iter().map(|&c| theirs.node(c)).filter(|n| n.level == 0 && !n.hidden).map(|n| &*n.name).collect();
    assert!(names.contains(&"warp") && !names.contains(&"setwarp") && !names.contains(&"warps:warp"), "{names:?}");
}

/// The commands a plugin may list: everybody's or one player's, each once with its other names.
#[test]
fn plugins_can_list_the_commands() {
    let Some((mut s, id, _rx)) = world("commands-listed", &["warps", "hello"]) else { return };
    let (guest, _g) = join(&mut s, [2.5, -60.0, 0.5]);
    let all = pl::Host::known_commands(&mut *s, None);
    let named = |list: &[pl::KnownCommand], name: &str| list.iter().find(|c| c.name == name).cloned();
    let teleport = named(&all, "teleport").unwrap();
    assert!(teleport.aliases == ["tp"] && teleport.plugin.is_none() && teleport.description.is_empty() && teleport.usage.len() > 1, "{teleport:?}");
    assert!(teleport.usage.iter().all(|u| u.starts_with("/teleport ")) && named(&all, "tp").is_none());
    assert_eq!(named(&all, "seed").unwrap().usage, ["/seed"]);
    let warp = named(&all, "warp").unwrap();
    assert!(warp.plugin.as_deref() == Some("warps") && !warp.description.is_empty() && warp.usage[0].starts_with("/warp <name>"), "{warp:?}");
    assert!(named(&all, "warps:warp").is_none() && all.is_sorted_by(|a, b| a.name < b.name));
    assert!(named(&all, "plugins").is_some_and(|c| c.plugin.is_none() && !c.description.is_empty()));
    // What a guest may use, and what an operator.
    let theirs = pl::Host::known_commands(&mut *s, Some(guest));
    assert!(named(&theirs, "warp").is_some() && named(&theirs, "setwarp").is_none() && named(&theirs, "teleport").is_none() && named(&theirs, "help").is_some());
    let own = pl::Host::known_commands(&mut *s, Some(id));
    assert!(named(&own, "setwarp").is_some() && named(&own, "teleport").is_some_and(|c| c.usage == teleport.usage));
    assert!(pl::Host::known_commands(&mut *s, Some(-5)).is_empty());
}

/// Commands without forms take any words, as they always did, and run wherever commands do.
#[test]
fn commands_of_any_words_run_everywhere_too() {
    let Some((mut s, id, mut rx)) = world("commands-words", &["hello"]) else { return };
    let me = s.players[&id].snap.name.to_string();
    let hello = typed(&mut s, id, &mut rx, "hello");
    assert!(hello.contains(&me), "{hello}");
    assert_eq!(typed(&mut s, id, &mut rx, "execute run hello"), hello);
    assert_eq!(console(&mut s, &format!("execute as {me} run hello")), hello);
}

/// `/plugins` and `/perm` are told of word by word like the plugins' own: all of them to who may
/// use them, and the list of plugins to everybody.
#[test]
fn owners_commands_are_completed_too() {
    let Some((mut s, id, mut rx)) = world("commands-owners", &["warps", "hello"]) else { return };
    let (guest, mut g) = join(&mut s, [2.5, -60.0, 0.5]);
    let me = s.players[&id].snap.name.to_string();
    let plugins = completed(&mut s, id, "plugins ");
    assert!(["get", "warps", "hello", "room"].iter().all(|w| plugins.contains(&w.to_string())), "{plugins:?}");
    // Figures of what plugins cost are for the server's console.
    assert!(!plugins.contains(&"times".to_string()));
    for line in ["plugins times", "plugins times warps", "plugins times warps 5", "execute run plugins times"] {
        assert_eq!(typed(&mut s, id, &mut rx, line).trim(), "What plugins take is told on the server's console: plugins times", "{line}");
    }
    assert!(s.console_command("plugins times", false)[0].contains(" ms"));
    assert_eq!(completed(&mut s, id, "execute as @a run plugins off w"), ["warps"]);
    assert_eq!(completed(&mut s, id, "perm player nobody group add "), ["default"]);
    assert_eq!(completed(&mut s, id, "perm group default add warps."), ["warps.edit", "warps.send"]);
    assert!(completed(&mut s, id, "perm check ").contains(&me));
    assert!(typed(&mut s, id, &mut rx, "perm group helpers add warps.edit").contains("warps.edit"));
    assert_eq!(completed(&mut s, id, "perm player nobody group add h"), ["helpers"]);
    assert!(completed(&mut s, guest, "perm ").is_empty());

    // Each way they are written is read, behind /execute as well.
    for line in ["plugins", "plugins list", "plugins stopped", "plugins room", "plugins warps"] {
        let said = typed(&mut s, id, &mut rx, &format!("execute run {line}"));
        assert!(!said.is_empty() && !said.contains("Unknown") && !said.contains("Usage"), "{line}: {said}");
    }
    for line in [
        "groups",
        "nodes",
        &format!("player {me}"),
        "group helpers",
        &format!("player {me} add -warps.send"),
        &format!("player {me} remove -warps.send"),
        &format!("player {me} group add helpers"),
        "group helpers parent add default",
        "group helpers remove warps.edit",
        &format!("check {me} warps.edit"),
    ] {
        let said = typed(&mut s, id, &mut rx, &format!("execute run perm {line}"));
        assert!(!said.is_empty() && !said.contains("Unknown") && !said.contains("Usage"), "{line}: {said}");
    }
    assert!(typed(&mut s, guest, &mut g, "plugins").contains("Plugins (2)"));

    // Guests are not told of what is for owners, nor who the plugins are they do not see.
    let level = |s: &mut Sim, id: i32, line: &[&str]| {
        let tree = s.command_tree_for(id).unwrap();
        let next = |at: u32, name: &str| tree.node(at).children.iter().copied().find(|&c| &*tree.node(c).name == name).unwrap_or_else(|| panic!("no {name}"));
        tree.node(line.iter().fold(ROOT, |at, name| next(at, name))).level
    };
    assert_eq!([level(&mut s, guest, &["plugins"]), level(&mut s, guest, &["plugins", "list"])], [0, 0]);
    assert_eq!([level(&mut s, guest, &["plugins", "on"]), level(&mut s, guest, &["plugins", "plugin"]), level(&mut s, guest, &["perm"])], [4, 4, 4]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    let lists = s.command_lists(id, None).unwrap();
    assert_eq!(**lists.get(Live::Own(pl::typed::PLUGINS)), ["hello", "warps"]);
    assert_eq!(**lists.get(Live::Own(pl::typed::GROUPS)), ["default", "helpers"]);
}
