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

fn stack(id: &str) -> pl::ItemStack {
    pl::ItemStack { id: id.into(), count: 1, name: None, lore: vec![], enchantments: vec![], damage: 0, components: None }
}

/// The screen events of an item menu, in short: what opened, the names of the items in
/// the menu's own slots, single slot changes, what closed.
fn screens(evs: &[Arc<Event>], own: usize) -> Vec<String> {
    let name = |s: &ItemStack| if s.is_empty() { "-".to_string() } else { format!("{}x{}", s.info().name, s.count) };
    evs.iter()
        .filter_map(|e| match &**e {
            Event::OpenScreen { kind, block, entity, title, .. } => {
                Some(format!("open {kind:?} {block:?} {entity:?} {}", title.as_ref().and_then(|t| t.as_str()).unwrap_or("?")))
            }
            Event::ScreenContent { slots, cursor, .. } => {
                let shown: Vec<String> = slots[..own].iter().enumerate().filter(|(_, s)| !s.is_empty()).map(|(i, s)| format!("{i}:{}", name(s))).collect();
                Some(format!("content {} slots [{}] cursor {}", slots.len(), shown.join(" "), name(cursor)))
            }
            Event::ScreenSlots { slots, .. } => Some(format!("slots {}", slots.iter().map(|(i, s)| format!("{i}:{}", name(s))).collect::<Vec<_>>().join(" "))),
            Event::ScreenClosed { .. } => Some("closed".into()),
            Event::StackResponse { req, ok, slots } => Some(format!("response {req} {ok} {}", slots.len())),
            _ => None,
        })
        .collect()
}

#[test]
fn an_item_menu_shows_items_that_nobody_can_take() {
    use inventory::{ReqSlot, StackAction};
    let mut s = sim("plugin_item_menu");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.run_tick();
    drain(&mut rx);
    let shop = |title: &str| pl::ItemMenu {
        title: title.into(),
        rows: 2,
        items: vec![
            pl::MenuItem { slot: 4, item: pl::ItemStack { count: 5, ..stack("minecraft:bread") } },
            pl::MenuItem { slot: 17, item: stack("minecraft:barrier") },
        ],
    };

    // It opens as a chest of its rows with no block behind it, and its items follow.
    assert_eq!(s.show_menu("menus", id, shop("Shop")), Ok(1));
    assert_eq!(screens(&drain(&mut rx), 18), ["open Chest(2) None None Shop", "content 54 slots [4:breadx5 17:barrierx1] cursor -"]);
    assert_eq!(s.plugin_menu(id), Some((1, "menus")));
    let window = s.players[&id].menu.window;

    // A Java click moves nothing: the client's guess is put right with the whole screen.
    for (slot, button, mode) in [(4, 0, 0), (4, 1, 0), (4, 0, 1), (17, 3, 2), (4, 0, 4), (20, 0, 0), (-999, 0, 0)] {
        s.handle(ToGame::Click { id, window, state_id: 0, slot, button, mode });
        assert_eq!(screens(&drain(&mut rx), 18), ["content 54 slots [4:breadx5 17:barrierx1] cursor -"], "click {slot} {button} {mode}");
    }
    // A Bedrock request is refused, whatever it reaches for.
    for (req, action) in [
        (1, StackAction::Move { count: 5, from: ReqSlot::Menu(4), to: ReqSlot::Cursor }),
        (2, StackAction::Move { count: 2, from: ReqSlot::Menu(4), to: ReqSlot::Slot(0) }),
        (3, StackAction::Drop { count: 1, from: ReqSlot::Menu(17) }),
        (4, StackAction::Swap { a: ReqSlot::Slot(0), b: ReqSlot::Slot(1) }),
    ] {
        s.handle(ToGame::StackRequest { id, req, actions: vec![action] });
        assert_eq!(screens(&drain(&mut rx), 18), [format!("response {req} false 0")]);
    }
    let p = &s.players[&id];
    assert!(p.inv.slots.iter().all(|i| i.is_empty()) && p.inv.cursor.is_empty(), "nothing was taken");

    // The plugin changes a slot while the menu is open (another plugin cannot).
    s.set_menu_item("menus", id, 5, Some(stack("minecraft:torch")));
    s.set_menu_item("other", id, 6, Some(stack("minecraft:torch")));
    s.set_menu_item("menus", id, 99, Some(stack("minecraft:torch")));
    s.run_tick();
    assert_eq!(screens(&drain(&mut rx), 18), ["slots 5:torchx1"]);
    s.set_menu_item("menus", id, 5, None);
    s.run_tick();
    assert_eq!(screens(&drain(&mut rx), 18), ["slots 5:-"]);

    // The player closes it: the menu's items go nowhere.
    s.handle(ToGame::CloseScreen { id });
    assert!(s.plugins.screens.menus.is_empty() && s.plugin_menu(id).is_none());
    assert!(s.players[&id].inv.slots.iter().all(|i| i.is_empty()));
    assert!(screens(&drain(&mut rx), 18).is_empty());

    // A second menu takes the place of the first; only the plugin that shows a menu
    // closes it.
    assert_eq!(s.show_menu("menus", id, shop("One")), Ok(2));
    assert_eq!(s.show_menu("other", id, shop("Two")), Ok(3));
    assert_eq!(
        screens(&drain(&mut rx), 18),
        [
            "open Chest(2) None None One",
            "content 54 slots [4:breadx5 17:barrierx1] cursor -",
            "closed",
            "open Chest(2) None None Two",
            "content 54 slots [4:breadx5 17:barrierx1] cursor -"
        ]
    );
    assert_eq!(s.plugin_menu(id), Some((3, "other")));
    s.close_menu("menus", id);
    assert!(screens(&drain(&mut rx), 18).is_empty() && s.plugin_menu(id).is_some());
    s.close_menu("other", id);
    assert_eq!(screens(&drain(&mut rx), 18), ["closed"]);
    assert!(s.plugins.screens.menus.is_empty());

    // A menu with a mistake is refused with the reason.
    let with = |rows: u8, slot: u32, item: &str| pl::ItemMenu { title: "t".into(), rows, items: vec![pl::MenuItem { slot, item: stack(item) }] };
    assert_eq!(s.show_menu("menus", id, with(0, 0, "minecraft:bread")), Err("an item menu has 1 to 6 rows, not 0".into()));
    assert_eq!(s.show_menu("menus", id, with(7, 0, "minecraft:bread")), Err("an item menu has 1 to 6 rows, not 7".into()));
    assert_eq!(s.show_menu("menus", id, with(1, 9, "minecraft:bread")), Err("slot 9 is outside a menu of 1 rows (slots 0 to 8)".into()));
    assert!(s.show_menu("menus", id, with(1, 0, "minecraft:no_such_item")).is_err());
    assert_eq!(s.show_menu("menus", id + 50, with(1, 0, "minecraft:bread")), Err("that player is not online".into()));
    assert!(screens(&drain(&mut rx), 18).is_empty());

    // Stopping the plugins closes the menu.
    assert_eq!(s.show_menu("menus", id, with(6, 53, "minecraft:bread")), Ok(4));
    assert_eq!(screens(&drain(&mut rx), 54), ["open Chest(6) None None t", "content 90 slots [53:breadx1] cursor -"]);
    s.plugin_screens_clear();
    assert_eq!(screens(&drain(&mut rx), 54), ["closed"]);
    assert!(s.plugins.screens.menus.is_empty() && s.players[&id].menu.kind == MenuKind::Inventory);
}
