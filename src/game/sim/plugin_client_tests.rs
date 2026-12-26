//! What plugins hear of who plays (`get-client`, `idle-time`), whom selectors find, blocks' turns by
//! lot, and the server's menu, with the example plugin `afk`.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim, st};
use super::update::*;
use super::*;
use crate::game::form::{Form, Raw};
use crate::game::player::PlayedOn;
use crate::plugin::{self as pl, Host};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn at(x: f64, z: f64) -> pl::Location {
    pl::Location { dimension: pl::Dimension::Overworld, x, y: -60.0, z, yaw: 0.0, pitch: 0.0 }
}

fn events(rx: &mut Rx) -> Vec<Arc<Event>> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

fn said(rx: &mut Rx) -> Vec<String> {
    let line = |e: &Arc<Event>| match &**e {
        Event::Message { text, .. } => Some(plugins::strip_codes(&text.to_plain())),
        Event::Chat(line) => Some(plugins::strip_codes(line)),
        _ => None,
    };
    events(rx).iter().filter_map(line).collect()
}

#[test]
fn what_a_player_plays_with() {
    let mut s = sim("client-what");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let uuid = s.players[&id].snap.uuid;
    let on = |version: &str, controls| Arc::new(PlayedOn { version: version.into(), device: "Android".into(), controls, ..Default::default() });
    s.handle(ToGame::PlaysOn { uuid, game: on("1.26.71", pl::Controls::Touch) });
    let c = s.client(id).unwrap();
    assert_eq!((&*c.version, &*c.device, c.controls), ("1.26.71", "Android", pl::Controls::Touch));
    // They took a controller.
    s.handle(ToGame::PlaysOn { uuid, game: on("1.26.71", pl::Controls::Controller) });
    assert_eq!(s.client(id).unwrap().controls, pl::Controls::Controller);
    assert!(s.client(9).is_none());
    // Of one who is about to join it is kept until then, once.
    let other = uuid::Uuid::from_u128(77);
    s.handle(ToGame::PlaysOn { uuid: other, game: on("1.26.70", pl::Controls::Touch) });
    assert_eq!(s.game_of(other).version, "1.26.70");
    assert_eq!(*s.game_of(other), PlayedOn::default());
}

#[test]
fn how_long_a_player_does_nothing() {
    let mut s = sim("client-idle");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let pos = s.players[&id].snap.pos;
    s.handle(ToGame::SelectSlot { id, slot: 3 });
    let wait = |s: &mut TestSim, msg: ToGame| {
        s.tick += 200;
        assert_eq!(s.idle_time(id), 10);
        s.handle(msg);
        s.idle_time(id)
    };
    // Where they are is told again and again, and is no sign of life.
    assert_eq!(wait(&mut s, ToGame::Move { id, pos, placed: 0, turns: true }), 10);
    s.tick -= 200;
    assert_eq!(wait(&mut s, ToGame::Move { id, pos: Pos { yaw: 30.0, ..pos }, placed: 0, turns: true }), 0);
    assert_eq!(wait(&mut s, ToGame::Command { id, line: "list".into(), signed: None }), 0);
    assert_eq!(wait(&mut s, ToGame::Chat { id, msg: "hi".into(), signed: None }), 0);
}

#[test]
fn selectors_find_whom_a_command_would() {
    let mut s = sim("client-select");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    for line in ["summon pig 3 -60 0", "summon pig 30 -60 0", "summon cow 4 -60 0"] {
        s.console_command(line, false);
    }
    let kinds = |s: &mut Sim, sel: &str, by| Host::select(s, sel, at(0.5, 0.5), by).map(|l| l.into_iter().map(|e| e.kind).collect::<Vec<_>>());
    assert_eq!(kinds(&mut s, "@e[type=pig,distance=..10]", None).unwrap(), ["minecraft:pig"]);
    assert_eq!(kinds(&mut s, "@e[type=pig]", None).unwrap().len(), 2);
    assert_eq!(kinds(&mut s, "@e[type=!player,sort=nearest,limit=2]", None).unwrap(), ["minecraft:pig", "minecraft:cow"]);
    assert_eq!(kinds(&mut s, "@s", Some(id)).unwrap(), ["minecraft:player"]);
    assert_eq!(kinds(&mut s, "p1000", None).unwrap(), ["minecraft:player"]);
    // Nobody is nobody, and no mistake.
    assert!(kinds(&mut s, "@s", None).unwrap().is_empty());
    assert!(kinds(&mut s, "@e[type=zombie]", None).unwrap().is_empty());
    for wrong in ["@x", "@e[type=pig", "@e[type=nothing]", "@a b", ""] {
        assert!(kinds(&mut s, wrong, None).is_err(), "{wrong}");
    }
}

#[test]
fn a_block_gets_a_turn_by_lot() {
    let mut s = sim("client-turn");
    let p = [3, -58, 3];
    let there = pl::BlockPos { dimension: pl::Dimension::Overworld, x: 3, y: -58, z: 3 };
    s.set_block_flags(p, st("oak_leaves", &[("distance", "7"), ("persistent", "false")]), fl::KNOWN_SHAPE);
    assert!(Host::random_tick(&mut *s, there));
    assert_eq!(s.bs(p), 0, "leaves without a tree fall at their first turn");
    s.set_block_flags(p, st("stone", &[]), fl::KNOWN_SHAPE);
    assert!(!Host::random_tick(&mut *s, there));
    assert!(!Host::random_tick(&mut *s, pl::BlockPos { x: 30_000_000, ..there }));
}

/// A flat world with one player and the plugin `afk` (None: the example plugins are not built).
fn world(name: &str) -> Option<(TestSim, i32, Rx)> {
    let mut s = sim(name);
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let rt = pl::runtime_tests::load(name, &["afk"])?;
    s.plugins.replace(Some(rt));
    s.plugins.enabled = true;
    s.with_plugins(|rt, h| rt.enable_all(h));
    events(&mut rx);
    Some((s, id, rx))
}

fn titles(menu: &[pl::server_menu::Shown]) -> Vec<&str> {
    menu.iter().map(|s| &*s.title).collect()
}

/// What a Java player's connection was told of the menu.
fn told(rx: &mut Rx) -> Vec<Vec<String>> {
    events(rx).iter().filter_map(|e| if let Event::ServerMenu(m) = &**e { Some(titles(m).into_iter().map(String::from).collect()) } else { None }).collect()
}

#[test]
fn players_find_what_plugins_have_in_the_servers_menu() {
    let mut s = sim("client-menu");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    // Without any there is no menu, and no command for it.
    assert!(s.server_menu_of(uuid::Uuid::from_u128(5), "x", "en_us").is_empty() && !s.show_server_menu(id));
    let Some(rt) = pl::runtime_tests::load("client-menu", &["afk"]) else { return };
    s.plugins.replace(Some(rt));
    s.plugins.enabled = true;
    assert!(!s.cmd.control.menu.load(Ordering::Relaxed));
    s.with_plugins(|rt, h| rt.enable_all(h));
    assert!(s.cmd.control.menu.load(Ordering::Relaxed) && s.cmd.control.plugins.load(Ordering::Relaxed));
    assert!(s.command_tree_for(id).unwrap().command("menu").is_some());
    assert_eq!(told(&mut rx).last().unwrap(), &["Take a break"]);
    let (reply, mut asked) = tokio::sync::oneshot::channel();
    s.handle(ToGame::MenuFor { uuid: uuid::Uuid::from_u128(5), name: "x".into(), language: "de_de".into(), reply });
    assert_eq!(titles(&asked.try_recv().unwrap()), ["Take a break"]);

    // Entries for whom has the permission, which can change.
    let vault = pl::MenuEntry { id: "vault".into(), title: "Vault".into(), about: String::new(), picture: None, permission: Some("afk.stay".into()) };
    s.set_menu_entry("afk", vault, Arc::default()).unwrap();
    s.plugin_tick();
    assert_eq!(told(&mut rx).last().unwrap(), &["Take a break"]);
    s.console_command("perm player p1000 add afk.stay", false);
    s.plugin_tick();
    assert_eq!(told(&mut rx).last().unwrap(), &["Take a break", "Vault"]);
    assert!(s.remove_menu_entry("afk", "vault") && !s.remove_menu_entry("afk", "vault"));
    s.plugin_tick();
    assert_eq!(told(&mut rx).last().unwrap(), &["Take a break"]);

    // Who comes now has it too. The plugin goes, and what it had there with it.
    let (tx, mut late) = tokio::sync::mpsc::unbounded_channel();
    let (reply, _in) = tokio::sync::oneshot::channel();
    let (uuid, name) = (uuid::Uuid::from_u128(6), "late".into());
    s.handle(ToGame::Join {
        uuid,
        name,
        edition: Edition::Java,
        properties: Arc::new([]),
        bedrock: None,
        skin: None,
        ip: None,
        saved: None,
        resume: None,
        tx: tx.into(),
        reply,
    });
    assert_eq!(told(&mut late), [["Take a break"]]);
    s.with_plugins(|rt, h| rt.disable_all(h));
    s.plugins.replace(None);
    s.plugin_tick();
    for rx in [&mut rx, &mut late] {
        assert_eq!(told(rx).last().unwrap(), &Vec::<String>::new());
    }
    assert!(!s.cmd.control.menu.load(Ordering::Relaxed));
    assert!(s.command_tree_for(id).is_none_or(|t| t.command("menu").is_none()));
}

#[test]
fn a_pick_reaches_its_plugin() {
    let Some((mut s, id, mut rx)) = world("client-pick") else { return };
    // From the pause screen of a Java game.
    s.handle(ToGame::MenuPick { id, entry: Some("afk:break".into()) });
    assert!(said(&mut rx).contains(&"p1000 is away: taking a break".to_string()));
    s.handle(ToGame::Command { id, line: "afk".into(), signed: None });
    assert!(said(&mut rx).contains(&"p1000 is back".to_string()));

    // From one that is out of date: they see what there is now.
    let form = |rx: &mut Rx| events(rx).iter().find_map(|e| if let Event::Form { id, form } = &**e { Some((*id, form.clone())) } else { None });
    for entry in [None, Some("afk:gone"), Some("nonsense")] {
        s.handle(ToGame::MenuPick { id, entry: entry.map(String::from) });
        let (_, f) = form(&mut rx).expect("the menu");
        let Form::Buttons { buttons, .. } = &*f else { panic!() };
        assert_eq!(buttons, &["Take a break\nTell the others that you are away", "Done"]);
    }
    // And from there.
    s.handle(ToGame::Command { id, line: "menu".into(), signed: None });
    let (number, f) = form(&mut rx).expect("the menu");
    s.handle(ToGame::FormAnswer { id, form: number, answer: f.reply(number, Edition::Java, &form::Answer::Button(0)) });
    assert!(said(&mut rx).contains(&"p1000 is away: taking a break".to_string()));
}

/// Bedrock's settings have a page of the server's, where one of a list can be picked.
#[test]
fn a_page_in_the_games_settings() {
    let Some((mut s, id, mut rx)) = world("client-page") else { return };
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    s.handle(ToGame::MenuPage { id });
    let page = events(&mut rx).iter().find_map(|e| if let Event::SettingsPage { id, form } = &**e { Some((*id, form.bedrock())) } else { None });
    let (number, json) = page.unwrap();
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["type"], "custom_form");
    assert_eq!(json["content"][1]["options"], serde_json::json!(["-", "Take a break", "Advancements", "Statistics"]));
    let mut answer = |s: &mut TestSim, data: &str| {
        s.handle(ToGame::FormAnswer { id, form: number, answer: Raw::Bedrock(Some(data.into())) });
        said(&mut rx)
    };
    assert!(answer(&mut s, "[null, 0]").is_empty());
    assert!(answer(&mut s, "[null, 7]").is_empty());
    assert_eq!(answer(&mut s, "[null, 1]"), ["p1000 is away: taking a break"]);
}
