//! `/plugins menu` as operators use it (`plugin_menu.rs`), button by button.

use super::environment_tests::join;
use super::plugins::strip_codes;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::form::{Answer, Field, Form, Value};
use crate::plugin as pl;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A world with these plugins in a folder of their own, and an operator (None: the example
/// plugins are not built).
fn world(name: &str, plugins: &[&str]) -> Option<(TestSim, pl::Settings, i32, Rx)> {
    let mut s = sim(name);
    let settings = pl::runtime_tests::settings_with(name, plugins)?;
    s.start_plugins(&settings);
    let (id, rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (uuid, called) = (s.players[&id].snap.uuid, s.players[&id].snap.name.to_string());
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid, name: called, level: 4, bypasses_limit: false });
    Some((s, settings, id, rx))
}

/// The form before a player: its title, the text on it, and what there is to press or fill in.
fn seen(s: &Sim, id: i32) -> (String, String, Vec<String>) {
    let Some(open) = s.plugins.screens.forms.get(&id) else { return Default::default() };
    let (title, body, rest) = match &*open.form {
        Form::Buttons { title, body, buttons, .. } => (title, body.clone(), buttons.clone()),
        Form::Confirm { title, body, yes, no } => (title, body.clone(), vec![yes.clone(), no.clone()]),
        Form::Input { title, fields, .. } => {
            let field = |f: &Field| match f {
                Field::Toggle { label, initial } => format!("{label}: {initial}"),
                f => f.label().to_string(),
            };
            (title, fields[0].label().to_string(), fields[1..].iter().map(field).collect())
        }
    };
    (title.clone(), strip_codes(&body), rest.iter().map(|b| strip_codes(b)).collect())
}

/// Answer the form as the player's game does.
fn answer(s: &mut Sim, id: i32, with: Answer) {
    let open = &s.plugins.screens.forms[&id];
    let (number, raw) = (open.number, open.form.reply(open.number, crate::game::Edition::Java, &with));
    s.plugin_form_answer(id, number, raw);
}

/// Press the button that says so, and wait for what comes of it.
fn press(s: &mut Sim, id: i32, button: &str) -> (String, String, Vec<String>) {
    let now = seen(s, id);
    let b = now.2.iter().position(|b| b == button).unwrap_or_else(|| panic!("no button {button:?} in {now:?}"));
    let asks = matches!(&*s.plugins.screens.forms[&id].form, Form::Confirm { .. });
    answer(s, id, if asks { Answer::Confirmed(b == 0) } else { Answer::Button(b as u32) });
    wait(s);
    seen(s, id)
}

fn wait(s: &mut Sim) {
    for _ in 0..6000 {
        if s.plugins.reloading.is_none() && s.plugins.fetching.is_none() {
            return;
        }
        s.plugin_tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the plugins are never ready");
}

fn told(rx: &mut Rx) -> Vec<String> {
    let said = |e: Arc<Event>| if let Event::Message { text, .. } = &*e { Some(strip_codes(&text.to_plain())) } else { None };
    std::iter::from_fn(|| rx.try_recv().ok()).filter_map(said).collect()
}

fn runs(s: &Sim, name: &str) -> bool {
    s.plugins.list().iter().any(|(n, _, runs)| n == name && *runs)
}

fn done(mut s: TestSim, settings: pl::Settings) {
    // (Windows does not delete what is in use.)
    s.stop_plugins(&[]);
    s.plugins.replace(None);
    let _ = std::fs::remove_dir_all(settings.folder);
}

#[test]
fn plugins_are_looked_after_with_buttons() {
    let Some((mut s, settings, id, mut rx)) = world("menu-care", &["bakery", "bank", "showcase"]) else { return };
    let ops = std::mem::take(&mut s.cmd.admin.ops);
    s.player_command(id, "plugins menu");
    assert_eq!((told(&mut rx), seen(&s, id).0), (vec!["Usage: /plugins".to_string()], String::new()), "not for everyone");
    s.cmd.admin.ops = ops;
    assert!(s.console_command("plugins menu", false)[0].contains("for players in the game"));
    s.player_command(id, "plugins");
    assert!(told(&mut rx).last().unwrap().starts_with("/plugins menu "));

    s.player_command(id, "plugins menu");
    let tools = ["Look for newer versions", "Get all newer versions", "Find new plugins", "Load what has changed", "Restart them all", "What they stopped and add"];
    let (title, body, buttons) = seen(&s, id);
    assert_eq!((&*title, &*body), ("Plugins (3)", ""));
    assert_eq!(buttons, [&["bakery 0.1.0", "bank 0.1.0", "showcase 0.1.0"], &tools[..]].concat());
    let (title, body, buttons) = press(&mut s, id, "bakery 0.1.0");
    assert_eq!(title, "bakery");
    assert!(body.contains("\nIt runs\nNeeds: economy (bank 0.1.0 is here)\n"), "{body}");
    assert_eq!(buttons, ["Restart it", "Switch it off", "Remove it", "Back"], "it can do nothing beyond the game, and has no settings");
    press(&mut s, id, "Back");

    let (title, body, _) = press(&mut s, id, "What they stopped and add");
    // (What they cost is told on the console alone.)
    assert!(!body.contains(" ms") && title == "What plugins stopped and add" && body.contains("No plugin has kept anything from happening"), "{body}");
    press(&mut s, id, "Back");

    // Another one needs it: they are asked first.
    let (title, body, buttons) = press(&mut s, id, "bank 0.1.0");
    assert!(title == "bank" && !body.contains("/plugins"), "{body}");
    assert_eq!(buttons, ["Settings", "What it may do", "Restart it", "Switch it off", "Remove it", "Back"]);
    let asked = press(&mut s, id, "Switch it off");
    assert_eq!(asked, ("Switch bank off?".into(), "bakery needs bank: it stops too.".into(), vec!["Switch it off".into(), "Leave it on".into()]));
    assert_eq!(press(&mut s, id, "Leave it on").0, "bank");
    press(&mut s, id, "Switch it off");
    let (title, body, buttons) = press(&mut s, id, "Switch it off");
    assert!(
        title == "bank" && body.starts_with("Stopped bank and bakery (it uses bank). 1 other went on\n") && body.contains("\nIt is switched off\n"),
        "{body}"
    );
    assert!(!runs(&s, "bank") && !runs(&s, "bakery") && runs(&s, "showcase") && buttons.contains(&"Switch it on".to_string()));
    assert_eq!(told(&mut rx), Vec::<String>::new(), "the form said it");
    let (_, body, buttons) = press(&mut s, id, "Back");
    assert_eq!(buttons, [&["bakery 0.1.0 (does not run)", "showcase 0.1.0", "bank 0.1.0 (off)"], &tools[..]].concat());
    assert!(body.starts_with("bakery does not run: it needs economy, and bank is switched off"), "{body}");
    press(&mut s, id, "bank 0.1.0 (off)");
    press(&mut s, id, "Switch it on");
    assert!(runs(&s, "bank") && runs(&s, "bakery"));

    // Whoever does not wait reads it in the chat.
    s.player_command(id, "plugins menu");
    told(&mut rx);
    let reload = seen(&s, id).2.iter().position(|b| b == "Restart them all").unwrap();
    answer(&mut s, id, Answer::Button(reload as u32));
    assert_eq!(seen(&s, id), ("Plugins".into(), "Restarting the plugins...".into(), vec!["Do not wait for it".into()]));
    answer(&mut s, id, Answer::Button(0));
    wait(&mut s);
    assert_eq!((told(&mut rx), seen(&s, id).0), (vec!["Reloaded 3 plugin(s)".to_string()], String::new()));

    // Out of the folder, once they are sure.
    s.player_command(id, "plugins menu bank");
    let (title, body, _) = press(&mut s, id, "Remove it");
    assert!(title == "Remove bank?" && body.ends_with(" bakery cannot do without it and will stop."), "{title} {body}");
    press(&mut s, id, "Remove it");
    wait(&mut s);
    assert!(!runs(&s, "bank") && !settings.folder.join("bank.wasm").exists() && seen(&s, id).0.starts_with("Plugins"), "{:?}", seen(&s, id));
    s.console_command("plugins back bank", false);
    wait(&mut s);
    assert!(runs(&s, "bank") && runs(&s, "bakery"));

    // Their level is taken while they look at it.
    s.player_command(id, "plugins menu showcase");
    assert_eq!(seen(&s, id).0, "showcase");
    s.cmd.admin.ops.clear();
    press(&mut s, id, "Switch it off");
    assert!(runs(&s, "showcase") && seen(&s, id).0.is_empty());
    done(s, settings);
}

#[test]
fn the_menu_says_how_heavy_a_plugin_is() {
    let Some((mut s, settings, id, _rx)) = world("menu-impact", &["gems", "bank"]) else { return };
    s.player_command(id, "plugins menu gems");
    assert!(seen(&s, id).1.contains("\nIt runs\nImpact on the server: 1 of 10\n"), "{:?}", seen(&s, id));
    assert!(s.console_command("plugins gems", false).contains(&"Impact on the server: 1 of 10".to_string()));
    s.player_command(id, "plugins menu bank");
    assert!(!seen(&s, id).1.contains("Impact"), "its author says nothing");
    done(s, settings);
}

#[test]
fn settings_and_powers_from_the_menu() {
    let Some((mut s, settings, id, mut rx)) = world("menu-powers", &["bank", "sheriff"]) else { return };
    s.player_command(id, "plugins menu sheriff");
    let (_, what, powers) = press(&mut s, id, "What it may do");
    assert_eq!(what, "What sheriff may do beyond the game itself:");
    assert_eq!(powers, ["Kick and ban players and change the allow list: true", "Change server settings and game rules: true"]);
    answer(&mut s, id, Answer::Values(vec![Value::Empty, Value::Toggle(true), Value::Toggle(false)]));
    let (title, body, _) = seen(&s, id);
    assert!(title == "sheriff" && body.starts_with("sheriff may not change server settings and game rules\n"), "{body}");
    assert!(std::fs::read_to_string(settings.folder.join("forbidden.txt")).unwrap().ends_with("\nforbid sheriff settings\n"));
    assert_eq!(press(&mut s, id, "What it may do").2[1], "Change server settings and game rules: false");
    // Closing it leads back, and changes nothing.
    answer(&mut s, id, Answer::Closed);
    assert_eq!(seen(&s, id).0, "sheriff");

    // From the settings one comes back to the plugin.
    s.player_command(id, "plugins menu bank");
    let (title, ..) = press(&mut s, id, "Settings");
    assert!(s.plugins.screens.menu.is_empty() && title.contains("bank"), "{title}");
    answer(&mut s, id, Answer::Closed);
    assert_eq!((seen(&s, id).0.as_str(), s.plugins.screens.settings_back.len()), ("bank", 0));
    // But not from those that were asked for in words.
    s.player_command(id, "plugins settings bank");
    answer(&mut s, id, Answer::Closed);
    assert_eq!(seen(&s, id).0, "");
    // A plugin's form takes the place of the settings: that leads nowhere.
    s.player_command(id, "plugins menu bank");
    press(&mut s, id, "Settings");
    let form = Form::Confirm { title: "Other".into(), body: String::new(), yes: "Y".into(), no: "N".into() };
    s.open_form("other", id, Arc::new(form));
    assert_eq!((seen(&s, id).0.as_str(), s.plugins.screens.settings_back.len(), s.plugins.screens.menu.len()), ("Other", 0, 0));
    told(&mut rx);
    done(s, settings);
}

#[test]
fn newer_versions_from_the_menu() {
    let Some((mut s, settings, id, _rx)) = world("menu-updates", &["bank", "bakery"]) else { return };
    let bakery = std::fs::read(settings.folder.join("bakery.wasm")).unwrap();
    let mut newer = std::fs::read(settings.folder.join("bank.wasm")).unwrap();
    let at: Vec<usize> = newer.windows(5).enumerate().filter(|(_, w)| *w == b"0.1.0").map(|(i, _)| i).collect();
    at.iter().for_each(|i| newer[*i..*i + 5].copy_from_slice(b"0.2.0"));
    let list = serde_json::json!({"version": "0.2.0", "file": "files/bank.wasm"}).to_string();
    let site = pl::updates::tests::site(vec![("/bank.json", list.into()), ("/files/bank.wasm", newer), ("/bakery.wasm", bakery)]);
    std::fs::write(settings.folder.join("sources.txt"), format!("bank {site}/bank.json\n")).unwrap();

    s.player_command(id, "plugins menu");
    let (title, body, _) = press(&mut s, id, "Look for newer versions");
    assert!(title == "Plugins (2)" && body.starts_with("bank 0.2.0 is there, you have 0.1.0: "), "{body}");
    press(&mut s, id, "bank 0.1.0");
    let (_, body, buttons) = press(&mut s, id, "Get the newest version");
    assert!(body.starts_with("bank goes from 0.1.0 to 0.2.0 (/plugins back bank undoes that)\nRestarted bank and bakery (it uses bank)\n"), "{body}");
    assert!(buttons.contains(&"Put the version from before back".to_string()));
    let (_, body, _) = press(&mut s, id, "Put the version from before back");
    assert!(body.contains("\nbank 0.1.0 by "), "{body}");

    // Looking for new ones is for every operator...
    let (_, _, buttons) = press(&mut s, id, "Back");
    assert!(buttons.contains(&"Find new plugins".to_string()) && !buttons.contains(&"Get a new plugin".to_string()));
    let look = |s: &mut Sim, what: &str| {
        s.player_command(id, "plugins menu");
        press(s, id, "Find new plugins");
        answer(s, id, Answer::Values(vec![Value::Empty, Value::Text(what.into())]));
        wait(s);
        seen(s, id)
    };
    let (title, body, _) = look(&mut s, &format!("{site}/nothing.json"));
    assert!(title == "Find new plugins" && body.starts_with(&format!("there is nothing at {site}/nothing.json")), "{title}: {body}");
    let (_, body, buttons) = look(&mut s, &format!(" {site}/bank.json "));
    assert_eq!((body.as_str(), &buttons[0]), ("bank 0.2.0 (you have 0.1.0)", &"bank 0.2.0".to_string()));
    let (_, body, _) = press(&mut s, id, "bank 0.2.0");
    assert!(body.contains(&format!("\nplugins get {site}/bank.json")), "{body}");
    press(&mut s, id, "Close");
    // ... getting them only where the owner lets operators.
    s.plugin_settings.downloads = pl::Downloads::Operators;
    s.player_command(id, "plugins menu");
    press(&mut s, id, "Get a new plugin");
    answer(&mut s, id, Answer::Values(vec![Value::Empty, Value::Text("shop".into())]));
    let (title, body, _) = seen(&s, id);
    assert!(title == "Get a new plugin" && body.starts_with("shop is no address: "), "{body}");
    answer(&mut s, id, Answer::Values(vec![Value::Empty, Value::Text(format!(" {site}/bakery.wasm "))]));
    wait(&mut s);
    assert!(seen(&s, id).1.starts_with("bakery 0.1.0 is installed anew\nRestarted bakery. 1 other went on"), "{:?}", seen(&s, id));
    look(&mut s, &format!("{site}/bank.json"));
    let (title, body, _) = press(&mut s, id, "bank 0.2.0");
    assert!(title == "Install the plugin there?" && body.starts_with(&format!("From {site}/bank.json. ")), "{title}: {body}");
    answer(&mut s, id, Answer::Confirmed(true));
    wait(&mut s);
    assert!(seen(&s, id).1.starts_with("bank goes from 0.1.0 to 0.2.0 "), "{:?}", seen(&s, id));
    s.plugin_settings.downloads = pl::Downloads::Nobody;
    s.player_command(id, "plugins menu");
    assert_eq!(seen(&s, id).2, ["bakery 0.1.0", "bank 0.2.0", "Load what has changed", "Restart them all", "What they stopped and add"]);
    done(s, settings);
}
