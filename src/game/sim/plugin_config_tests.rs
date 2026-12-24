//! `/plugins settings` as operators use it (`plugin_config.rs`): what is typed, the forms of both
//! editions, and what the plugin hears of it. The example plugins `votes`, `hub` and `bank` have
//! settings. (Their own tests go through the forms, too.)

use super::brain_tests::calm;
use super::environment_tests::join;
use super::plugins::strip_codes;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::form::{Field, Form};
use crate::plugin::{self as pl, FormResponse, FormValue};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A flat world with these plugins and an operator (None: the example plugins are not built).
fn world(name: &str, plugins: &[&str]) -> Option<(TestSim, i32, Rx)> {
    let mut s = sim(name);
    calm(&mut s);
    let (id, rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (uuid, called) = (s.players[&id].snap.uuid, s.players[&id].snap.name.to_string());
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid, name: called, level: 4, bypasses_limit: false });
    let rt = pl::runtime_tests::load(name, plugins)?;
    s.plugins.replace(Some(rt));
    s.plugins.enabled = true;
    s.with_plugins(|rt, h| rt.enable_all(h));
    Some((s, id, rx))
}

fn console(s: &mut Sim, line: &str) -> String {
    strip_codes(&s.console_command(line, false).join("\n"))
}

/// What a player reads after they typed a command.
fn typed(s: &mut Sim, id: i32, rx: &mut Rx, line: &str) -> String {
    while rx.try_recv().is_ok() {}
    s.handle(ToGame::Command { id, line: line.into(), signed: None });
    read(rx)
}

fn read(rx: &mut Rx) -> String {
    let said = |e: Arc<Event>| if let Event::Message { text, overlay: false } = &*e { Some(strip_codes(&text.to_plain())) } else { None };
    std::iter::from_fn(|| rx.try_recv().ok()).filter_map(said).collect::<Vec<_>>().join("\n")
}

/// The form before a player: its title and its lines.
fn form(s: &Sim, id: i32) -> Vec<String> {
    let Some(open) = s.plugins.screens.forms.get(&id) else { return Vec::new() };
    let lines: Vec<String> = match &*open.form {
        Form::Buttons { title, buttons, .. } => [title].into_iter().chain(buttons).cloned().collect(),
        Form::Input { title, fields, .. } => {
            let field = |f: &Field| match f {
                Field::Label(t) => format!("({t})"),
                Field::Text { label, initial, .. } => format!("{label}: {initial}"),
                Field::Toggle { label, initial } => format!("{label}: {initial}"),
                Field::Slider { label, min, max, initial, .. } => format!("{label}: {initial} of {min} to {max}"),
                Field::Dropdown { label, options, initial } => format!("{label}: {} of {options:?}", options[*initial as usize]),
            };
            [title.clone()].into_iter().chain(fields.iter().map(field)).collect()
        }
        _ => vec!["another form".into()],
    };
    lines.iter().map(|l| strip_codes(l)).collect()
}

fn text(t: &str) -> FormValue {
    FormValue::Text(t.into())
}

/// A line of a form that asks for nothing.
fn label() -> FormValue {
    FormValue::Empty
}

#[test]
fn settings_on_the_console() {
    let Some((mut s, ..)) = world("settings-console", &["votes", "hub", "claims", "bank"]) else { return };
    assert_eq!(console(&mut s, "plugins settings"), "Plugins with settings: bank, hub, votes");
    let all = console(&mut s, "plugins settings votes");
    assert!(all.starts_with("Settings of votes (plugins/votes/config.toml):\n  port = 8192 The port"), "{all}");
    assert!(all.contains("rewards = \"give @s diamond 1\", \"experience add @s 50 points\" The commands"), "{all}");
    for (line, answer) in [
        ("votes port 0", "port takes a whole number, 1 to 65535, not 0"),
        ("votes port 8193", "votes: port is 8193 now"),
        ("votes port 8193", "votes: port is 8193 already"),
        ("votes prot", "votes has no setting prot, only port, rewards, say"),
        ("claims", "claims has no settings that Flint knows of (its folder may have a file for them)"),
        ("nobody", "There is no plugin nobody"),
        ("hub servers + moon moon.example.org", "hub: servers is moon \"moon.example.org\" now"),
        ("hub servers - moon", "hub: servers is none now"),
    ] {
        assert_eq!(console(&mut s, &format!("plugins settings {line}")), answer, "{line}");
    }
    assert_eq!(s.config_unseen("plugins settings bank webhook https://example.com/key"), "plugins settings bank webhook (secret)");
    assert_eq!(s.config_unseen("plugins settings bank start 5"), "plugins settings bank start 5");
    assert_eq!(console(&mut s, "plugins settings bank webhook https://example.com/key"), "bank: webhook is (secret) now");
    assert!(console(&mut s, "plugins settings bank").contains("webhook = (secret)"));
    assert!(console(&mut s, "plugins votes").contains("Settings: port, rewards, say (/plugins settings votes)"));
    assert!(!console(&mut s, "plugins claims").contains("Settings:"));
}

#[test]
fn only_operators_and_what_completes() {
    let Some((mut s, id, mut rx)) = world("settings-players", &["votes", "hub"]) else { return };
    let words = |s: &mut TestSim, line: &str| s.plugin_suggestions(id, line).unwrap().1.into_iter().map(|n| n.0).collect::<Vec<_>>();
    assert_eq!(words(&mut s, "plugins settings "), ["hub", "votes"]);
    assert_eq!(words(&mut s, "plugins settings votes "), ["port", "rewards", "say"]);
    assert_eq!(words(&mut s, "plugins set"), ["settings"]);
    // Whoever is no operator gets neither the words nor the forms.
    s.cmd.admin.ops.clear();
    assert_eq!(words(&mut s, "plugins settings votes "), Vec::<String>::new());
    typed(&mut s, id, &mut rx, "plugins settings votes");
    assert_eq!(form(&s, id), Vec::<String>::new());
    typed(&mut s, id, &mut rx, "plugins settings votes port 99");
    assert!(console(&mut s, "plugins settings votes port").starts_with("port = 8192"));
}

#[test]
fn forms_for_all_of_them() {
    let Some((mut s, id, mut rx)) = world("settings-forms", &["votes", "hub"]) else { return };
    typed(&mut s, id, &mut rx, "plugins settings");
    assert_eq!(form(&s, id), ["Settings of plugins", "hub", "votes"]);
    s.config_answered(id, FormResponse::Button(1));
    assert_eq!(form(&s, id), ["Settings of votes", "General", "Rewards (2)"]);
    s.config_answered(id, FormResponse::Button(0));
    let shown = form(&s, id);
    assert_eq!((shown.len(), &*shown[0], &*shown[2]), (5, "votes", "Port: 8192"), "{shown:?}");
    // One is right and one is not: the first counts, and the other is asked for again as it was typed.
    s.config_answered(id, FormResponse::Values(vec![label(), text("many"), label(), text("Thanks")]));
    assert_eq!(read(&mut rx), "votes: say is \"Thanks\" now");
    let shown = form(&s, id);
    assert!(shown[1].contains("Port takes a whole number, 1 to 65535, not \"many\""), "{shown:?}");
    assert_eq!((&*shown[3], &*shown[5]), ("Port: many", "Say: Thanks"));
    s.config_answered(id, FormResponse::Values(vec![label(), label(), text("9000"), label(), text("Thanks")]));
    assert_eq!(read(&mut rx), "votes: port is 9000 now");
    assert!(console(&mut s, "plugins settings votes port").starts_with("port = 9000"));
    // Back at the parts. The list: one is changed, one goes, one comes.
    assert_eq!(form(&s, id)[0], "Settings of votes");
    s.config_answered(id, FormResponse::Button(1));
    assert_eq!(form(&s, id), ["votes: Rewards", "give @s diamond 1", "experience add @s 50 points", "+ Another one", "Back"]);
    s.config_answered(id, FormResponse::Button(0));
    assert_eq!(form(&s, id)[2..], ["Text: give @s diamond 1", "Take it away: false"]);
    s.config_answered(id, FormResponse::Values(vec![label(), text("give @s dirt"), FormValue::Toggle(false)]));
    s.config_answered(id, FormResponse::Button(1));
    s.config_answered(id, FormResponse::Values(vec![label(), text(""), FormValue::Toggle(true)]));
    s.config_answered(id, FormResponse::Button(1));
    s.config_answered(id, FormResponse::Values(vec![label(), text("")]));
    assert!(form(&s, id)[1].contains("Type something first"));
    s.config_answered(id, FormResponse::Values(vec![label(), text("say hi")]));
    assert_eq!(form(&s, id)[1..3], ["give @s dirt", "say hi"]);
    s.config_answered(id, FormResponse::Button(3));
    assert_eq!(form(&s, id)[0], "Settings of votes");
    // Closing one ends it, and an answer to no form is none.
    s.config_answered(id, FormResponse::Closed);
    s.plugins.screens.forms.clear();
    s.config_answered(id, FormResponse::Button(1));
    assert_eq!(form(&s, id), Vec::<String>::new());
    // Nothing of an operator whose rights were taken while they looked at it counts.
    typed(&mut s, id, &mut rx, "plugins settings hub");
    assert_eq!(form(&s, id), ["hub: Servers", "+ Another one", "Done"]);
    s.config_answered(id, FormResponse::Button(0));
    s.cmd.admin.ops.clear();
    s.config_answered(id, FormResponse::Values(vec![label(), text("moon"), text("moon.example.org")]));
    assert!(console(&mut s, "plugins settings hub servers").starts_with("servers = none"));
}

#[test]
fn the_file_counts_as_soon_as_it_is_saved() {
    let Some((mut s, ..)) = world("settings-file", &["votes"]) else { return };
    let file = s.plugins.runtime().unwrap().configs()[0].1.file().to_path_buf();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\nport = 8192\n"), "{text}");
    std::fs::write(&file, text.replace("port = 8192", "port = 8200")).unwrap();
    // (The watcher looks twice a second, and waits until a file is whole.)
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !console(&mut s, "plugins settings votes port").starts_with("port = 8200") {
        assert!(std::time::Instant::now() < until, "nobody noticed");
        std::thread::sleep(std::time::Duration::from_millis(50));
        s.config_changes();
    }
    // The plugin heard of it: it listens there now, or says why it cannot.
    let said = console(&mut s, "votes");
    assert!(said.contains("8200") || said.contains("No votes come in"), "{said}");
}
