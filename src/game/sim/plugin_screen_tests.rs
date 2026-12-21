//! What plugins put on a player's screen (forms, boss bars, the sidebar), as the game
//! sends it out and takes the answers back. The plugins' side is tested with real
//! plugins in `plugin::tests`; here the calls come straight through the `Host` trait.

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::game::command_out::{BossOp, CmdEvent};
use crate::game::form::{self, Form, Raw};
use crate::plugin::{self as pl, Host};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

/// The events about forms, in short.
fn forms(evs: &[Arc<Event>]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::Form { id, form } => Some(format!(
                "form {id} {}",
                match &**form {
                    Form::Buttons { title, .. } | Form::Confirm { title, .. } | Form::Input { title, .. } => title.as_str(),
                }
            )),
            Event::CloseForm => Some("close".into()),
            _ => None,
        })
        .collect()
}

/// The command events (boss bars, the scoreboard), in short.
fn hud(evs: &[Arc<Event>]) -> Vec<String> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::Cmd(c) => Some(match &**c {
                CmdEvent::BossBar { op: BossOp::Add { name, progress, color, style, .. }, .. } => {
                    format!("bar add {} {progress} {color} {style}", name.to_legacy())
                }
                CmdEvent::BossBar { op: BossOp::Progress(p), .. } => format!("bar progress {p}"),
                CmdEvent::BossBar { op: BossOp::Name(n), .. } => format!("bar name {}", n.to_legacy()),
                CmdEvent::BossBar { op: BossOp::Style { color, style }, .. } => format!("bar style {color} {style}"),
                CmdEvent::BossBar { op: BossOp::Remove, .. } => "bar remove".into(),
                CmdEvent::Objective { name, method, display, format, .. } => {
                    format!("objective {name} {method} {}{}", display.to_legacy(), if format.is_some() { " blank" } else { "" })
                }
                CmdEvent::DisplayObjective { slot, name } => format!("display {slot} {name}"),
                CmdEvent::Score { holder, value, display, .. } => {
                    format!("score {holder} {value} {}", display.as_ref().map(|d| d.to_legacy()).unwrap_or_default())
                }
                CmdEvent::ResetScore { holder, .. } => format!("reset {holder}"),
                other => format!("{other:?}"),
            }),
            Event::TabList { header, footer } => Some(format!("tab {} / {}", header.to_legacy(), footer.to_legacy())),
            _ => None,
        })
        .collect()
}

fn menu(title: &str) -> pl::Form {
    pl::Form::Buttons(pl::ButtonForm { title: title.into(), body: "Pick".into(), buttons: vec!["A".into(), "B".into()] })
}

#[test]
fn a_player_has_one_form_and_only_its_answers_count() {
    let mut s = sim("plugin_forms");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    drain(&mut rx);

    assert_eq!(s.show_form("menus", id, menu("First")), Ok(1));
    assert_eq!(forms(&drain(&mut rx)), ["form 1 First"]);
    assert_eq!(s.plugins.screens.forms.get(&id).map(|f| (f.number, f.plugin.as_str())), Some((1, "menus")));

    // Not this form, not a button it has, not an answer: the form stays open.
    s.plugin_form_answer(id, 2, Raw::Bedrock(Some("0".into())));
    s.plugin_form_answer(id, 1, Raw::Bedrock(Some("2".into())));
    s.plugin_form_answer(id, 1, Raw::Java(None));
    s.plugin_form_answer(id + 1, 1, Raw::Bedrock(Some("0".into())));
    assert!(s.plugins.screens.forms.contains_key(&id));
    // A button it has: answered, and that was that.
    s.plugin_form_answer(id, 1, Raw::Bedrock(Some("1".into())));
    assert!(s.plugins.screens.forms.is_empty());
    s.plugin_form_answer(id, 1, Raw::Bedrock(Some("1".into())));

    // A new form closes the one before it on the player's screen.
    assert_eq!(s.show_form("menus", id, menu("Second")), Ok(2));
    assert_eq!(s.show_form("other", id, menu("Third")), Ok(3));
    assert_eq!(forms(&drain(&mut rx)), ["form 2 Second", "close", "form 3 Third"]);
    assert_eq!(s.plugins.screens.forms.get(&id).map(|f| (f.number, f.plugin.as_str())), Some((3, "other")));
    // Only the plugin that showed a form closes it.
    s.close_form("menus", id);
    assert!(forms(&drain(&mut rx)).is_empty() && s.plugins.screens.forms.contains_key(&id));
    s.close_form("other", id);
    assert_eq!(forms(&drain(&mut rx)), ["close"]);
    assert!(s.plugins.screens.forms.is_empty());

    // A form with a mistake is refused with the reason, and so is one for nobody.
    let empty = pl::Form::Buttons(pl::ButtonForm { title: "t".into(), body: String::new(), buttons: vec![] });
    assert_eq!(s.show_form("menus", id, empty), Err("a form has 1 to 32 buttons, not 0".into()));
    assert_eq!(s.show_form("menus", id + 50, menu("x")), Err("that player is not online".into()));
    assert!(forms(&drain(&mut rx)).is_empty());

    // The Java answer of the same form reads the same.
    assert_eq!(s.show_form("menus", id, menu("Fourth")), Ok(4));
    let payload = crate::nbt::Tag::Compound(crate::nbt::Compound(vec![("form".into(), crate::nbt::Tag::Int(4)), ("button".into(), crate::nbt::Tag::Int(0))]));
    assert_eq!(s.plugins.screens.forms[&id].form.answer(4, &Raw::Java(Some(payload.clone()))), Some(form::Answer::Button(0)));
    s.plugin_form_answer(id, 4, Raw::Java(Some(payload)));
    assert!(s.plugins.screens.forms.is_empty());

    // Stopping the plugins closes what they show; a player who leaves takes theirs along.
    assert_eq!(s.show_form("menus", id, menu("Fifth")), Ok(5));
    drain(&mut rx);
    s.plugin_screens_clear();
    assert_eq!(forms(&drain(&mut rx)), ["close"]);
    assert_eq!(s.show_form("menus", id, menu("Sixth")), Ok(6), "numbers are never used twice");
    s.plugin_quit(id);
    assert!(s.plugins.screens.forms.is_empty());
}

#[test]
fn boss_bars_and_the_sidebar_send_only_what_changed() {
    let mut s = sim("plugin_hud");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    drain(&mut rx);
    let bar = |title: &str, progress: f32| pl::BossBar { title: title.into(), progress, color: pl::BarColor::Blue, style: pl::BarStyle::Notched10 };

    s.set_boss_bar("menus", id, "charge", &bar("Charging", 0.25));
    assert_eq!(hud(&drain(&mut rx)), ["bar add Charging 0.25 1 2"]);
    s.set_boss_bar("menus", id, "charge", &bar("Charging", 0.5));
    assert_eq!(hud(&drain(&mut rx)), ["bar progress 0.5"]);
    s.set_boss_bar("menus", id, "charge", &bar("Charging", 0.5));
    assert!(hud(&drain(&mut rx)).is_empty(), "nothing changed, nothing sent");
    s.set_boss_bar("menus", id, "charge", &pl::BossBar { title: "Done".into(), progress: 7.0, color: pl::BarColor::Green, style: pl::BarStyle::Solid });
    assert_eq!(hud(&drain(&mut rx)), ["bar name Done", "bar progress 1", "bar style 3 0"]);
    // Another plugin's bar of the same name is another bar.
    s.set_boss_bar("other", id, "charge", &bar("Theirs", 0.0));
    assert_eq!(hud(&drain(&mut rx)), ["bar add Theirs 0 1 2"]);
    let ids: Vec<uuid::Uuid> = s.plugins.screens.bars[&id].values().map(|(u, _)| *u).collect();
    assert!(ids.len() == 2 && ids[0] != ids[1]);
    s.remove_boss_bar("menus", id, "charge");
    s.remove_boss_bar("menus", id, "charge");
    assert_eq!(hud(&drain(&mut rx)), ["bar remove"]);

    // The sidebar: an objective of its own, one score a line (the first line highest),
    // shown without numbers on Java.
    let lines = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    s.set_sidebar("menus", id, "§6Flint", &lines(&["one", "two", "three"]));
    assert_eq!(
        hud(&drain(&mut rx)),
        [
            "objective flint.sidebar 0 §6Flint blank",
            "score flint.line.00 3 one",
            "score flint.line.01 2 two",
            "score flint.line.02 1 three",
            "display 1 flint.sidebar"
        ]
    );
    // One line changes: one score goes out (and the slot is claimed again).
    s.set_sidebar("menus", id, "§6Flint", &lines(&["one", "2", "three"]));
    assert_eq!(hud(&drain(&mut rx)), ["score flint.line.01 2 2", "display 1 flint.sidebar"]);
    // Fewer lines and a new title: the title, the lines renumbered, the last one gone.
    s.set_sidebar("menus", id, "Flint", &lines(&["one", "2"]));
    assert_eq!(
        hud(&drain(&mut rx)),
        ["objective flint.sidebar 2 Flint blank", "score flint.line.00 2 one", "score flint.line.01 1 2", "reset flint.line.02", "display 1 flint.sidebar"]
    );
    // Only the plugin that showed it clears it.
    s.clear_sidebar("other", id);
    assert!(hud(&drain(&mut rx)).is_empty());
    s.clear_sidebar("menus", id);
    assert_eq!(hud(&drain(&mut rx)), ["objective flint.sidebar 1 "]);
    // With a sidebar of the scoreboard's own, that one is back afterwards.
    s.console_command("scoreboard objectives add kills dummy", false);
    s.console_command("scoreboard objectives setdisplay sidebar kills", false);
    s.set_sidebar("menus", id, "Flint", &lines(&["one"]));
    drain(&mut rx);
    s.clear_sidebar("menus", id);
    assert_eq!(hud(&drain(&mut rx)), ["objective flint.sidebar 1 ", "display 1 kills"]);

    // The text around the player list.
    s.set_tab_list(id, "§6Top", "Bottom");
    assert_eq!(hud(&drain(&mut rx)), ["tab §6Top / Bottom"]);

    // Stopping the plugins takes everything off the screen.
    s.set_sidebar("menus", id, "Flint", &lines(&["one"]));
    drain(&mut rx);
    s.plugin_screens_clear();
    assert_eq!(hud(&drain(&mut rx)), ["bar remove", "objective flint.sidebar 1 ", "display 1 kills"]);
    assert!(s.plugins.screens.bars.is_empty() && s.plugins.screens.sidebars.is_empty());
}
