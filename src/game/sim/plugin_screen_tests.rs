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
    pl::Form::Buttons(pl::ButtonForm { title: title.into(), body: "Pick".into(), buttons: vec!["A".into(), "B".into()], pictures: vec![], drawn: None })
}

/// A Bedrock game shows no form while a chest is open; Java shows it over the chest.
#[test]
fn a_form_closes_the_menu_before_it_on_bedrock() {
    let mut s = sim("plugin_form_over_menu");
    for edition in [Edition::Java, Edition::Bedrock] {
        let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.players.get_mut(&id).unwrap().snap.edition = edition;
        let shop = pl::ItemMenu { title: "Shop".into(), rows: 3, items: vec![], open: vec![], keeping: pl::MenuKeeping::GiveBack, pictures: vec![] };
        let number = s.show_menu("menus", id, shop).unwrap();
        assert_eq!(s.plugin_menu(id), Some((number, "menus")));
        drain(&mut rx);
        s.show_form("menus", id, menu("Search")).unwrap();
        let evs: Vec<&str> = drain(&mut rx)
            .iter()
            .filter_map(|e| match &**e {
                Event::ScreenClosed { .. } => Some("menu closed"),
                Event::Form { .. } => Some("form"),
                _ => None,
            })
            .collect();
        let bedrock = edition == Edition::Bedrock;
        assert_eq!(evs, if bedrock { vec!["menu closed", "form"] } else { vec!["form"] });
        assert_eq!(s.plugin_menu(id).is_none(), bedrock);
    }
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
    // An answer to one that nobody knows: whatever is still on the screen goes. (A drawn one from before a live update is.)
    s.plugin_form_answer(id, 1, Raw::Bedrock(Some("1".into())));
    assert_eq!(forms(&drain(&mut rx)), ["close"]);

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
    let empty = pl::Form::Buttons(pl::ButtonForm { title: "t".into(), body: String::new(), buttons: vec![], pictures: vec![], drawn: None });
    assert_eq!(s.show_form("menus", id, empty), Err("a form has 1 to 128 buttons, not 0".into()));
    assert_eq!(s.show_form("menus", id + 50, menu("x")), Err("that player is not online".into()));
    assert!(forms(&drain(&mut rx)).is_empty());

    // The Java answer of the same form reads the same.
    assert_eq!(s.show_form("menus", id, menu("Fourth")), Ok(4));
    let payload = crate::nbt::Tag::Compound(crate::nbt::Compound::of(vec![("form".into(), crate::nbt::Tag::Int(4)), ("button".into(), crate::nbt::Tag::Int(0))]));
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
    // Two plugins with one each: the later one is over the other, which goes on below it and comes back.
    s.set_sidebar("menus", id, "Flint", &lines(&["one", "2"]));
    s.set_sidebar("other", id, "Theirs", &lines(&["a", "2"]));
    drain(&mut rx);
    s.set_sidebar("menus", id, "Flint", &lines(&["1", "2", "3"]));
    assert!(hud(&drain(&mut rx)).is_empty());
    s.set_sidebar("other", id, "Theirs", &lines(&["b", "2"]));
    assert_eq!(hud(&drain(&mut rx)), ["score flint.line.00 2 b", "display 1 flint.sidebar"]);
    s.clear_sidebar("other", id);
    assert_eq!(
        hud(&drain(&mut rx)),
        ["objective flint.sidebar 2 Flint blank", "score flint.line.00 3 1", "score flint.line.01 2 2", "score flint.line.02 1 3", "display 1 flint.sidebar"]
    );
    // One that goes while it is below is not seen again.
    s.set_sidebar("other", id, "Theirs", &lines(&["a"]));
    s.clear_sidebar("menus", id);
    drain(&mut rx);
    s.clear_sidebar("other", id);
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
        open: Vec::new(),
        keeping: pl::MenuKeeping::GiveBack,
        pictures: vec![],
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

    // A second menu takes the place of the first (on Java without a word, so that the mouse stays
    // where it is); only the plugin that shows a menu closes it.
    assert_eq!(s.show_menu("menus", id, shop("One")), Ok(2));
    assert_eq!(s.show_menu("other", id, shop("Two")), Ok(3));
    assert_eq!(
        screens(&drain(&mut rx), 18),
        [
            "open Chest(2) None None One",
            "content 54 slots [4:breadx5 17:barrierx1] cursor -",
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
    let with = |rows: u8, slot: u32, item: &str| pl::ItemMenu {
        title: "t".into(),
        rows,
        items: vec![pl::MenuItem { slot, item: stack(item) }],
        open: Vec::new(),
        keeping: pl::MenuKeeping::GiveBack,
        pictures: vec![],
    };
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

/// A toast is the same event for everyone; a book reaches a Java player as a written
/// book their hand is shown for a moment, and a Bedrock player as pages for a window.
#[test]
fn toasts_and_books_reach_each_edition_its_own_way() {
    use crate::game::blockfx::Fx;
    use crate::nbt::Tag;
    let _content = crate::plugin::content::tests::with_test_blocks();
    let mut s = sim("plugin_toasts_books");
    let (java, mut jrx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (bedrock, mut brx) = join(&mut s, [2.5, -60.0, 0.5]);
    s.players.get_mut(&bedrock).unwrap().snap.edition = crate::game::Edition::Bedrock;
    s.run_tick();
    drain(&mut jrx);
    drain(&mut brx);

    let toast = |title: &str, message: &str, icon: Option<&str>| pl::Toast { title: title.into(), message: message.into(), icon: icon.map(String::from) };
    let toasts = |rx: &mut Rx| -> Vec<String> {
        drain(rx)
            .iter()
            .filter_map(|e| match &**e {
                Event::Toast { title, message, icon } => {
                    let own = crate::plugin::content::get().and_then(|c| c.of(icon)).map(|i| i.id.clone());
                    Some(format!("{title} | {message} | {}", own.unwrap_or_else(|| icon.info().name.to_string())))
                }
                _ => None,
            })
            .collect()
    };
    // The text, and the item to picture: a vanilla one, a plugin's own, or a bell.
    assert_eq!(s.show_toast(java, &toast("§6Kit ready", "Type /kits", Some("minecraft:chest"))), Ok(()));
    assert_eq!(s.show_toast(java, &toast("Shard found", "", Some("flint_test:shard"))), Ok(()));
    assert_eq!(s.show_toast(bedrock, &toast("Hello", "", None)), Ok(()));
    assert_eq!(toasts(&mut jrx), ["§6Kit ready | Type /kits | chest", "Shard found |  | flint_test:shard"]);
    assert_eq!(toasts(&mut brx), ["Hello |  | bell"]);
    // What is wrong with a toast is said, and nothing is shown.
    assert_eq!(s.show_toast(java, &toast(" ", "", None)), Err("a toast needs a title".into()));
    assert_eq!(s.show_toast(java, &toast("a\nb", "", None)), Err("a toast's title is one line of at most 256 characters".into()));
    assert_eq!(s.show_toast(java, &toast("a", &"x".repeat(257), None)), Err("a toast's message is one line of at most 256 characters".into()));
    assert_eq!(s.show_toast(java, &toast("a", "", Some("minecraft:nothing"))), Err("unknown item minecraft:nothing".into()));
    assert_eq!(s.show_toast(java + 50, &toast("a", "", None)), Err("that player is not online".into()));
    assert!(toasts(&mut jrx).is_empty());

    // A book for a Java player: the hand shows a written book with the pages, the
    // client is told to open it, and the hand shows again what it holds. The inventory
    // itself never changes.
    let stone = ItemStack::new(crate::data::items::item_id("stone").unwrap(), 3);
    let selected = s.players[&java].inv.selected;
    s.players.get_mut(&java).unwrap().inv.set(selected, stone.clone());
    s.run_tick();
    drain(&mut jrx);
    let book = |pages: &[&str]| pl::Book { title: "Rules".into(), author: "Flint".into(), pages: pages.iter().map(|p| p.to_string()).collect() };
    assert_eq!(s.show_book(java, &book(&["One", "§lTwo§r\nlines"])), Ok(()));
    let shown: Vec<String> = drain(&mut jrx)
        .iter()
        .filter_map(|e| match &**e {
            Event::Inventory { slots, cursor: None, .. } if slots.len() == 1 && slots[0].0 as usize == selected => {
                let s = &slots[0].1;
                Some(match s.component("written_book_content") {
                    Some(Tag::Compound(c)) => {
                        let pages: Vec<String> = match c.get("pages") {
                            Some(Tag::List(_, l)) => l.iter().map(|p| crate::command::snbt::to_snbt(p)).collect(),
                            _ => Vec::new(),
                        };
                        format!(
                            "hand {}x{} {} by {} resolved {} pages {}",
                            s.info().name,
                            s.count,
                            crate::command::snbt::to_snbt(c.get("title").unwrap()),
                            c.str("author").unwrap_or(""),
                            c.int("resolved").unwrap_or(0),
                            pages.join(" ")
                        )
                    }
                    _ => format!("hand {}x{}", s.info().name, s.count),
                })
            }
            Event::Fx(Fx::OpenBook { offhand }) => Some(format!("open book offhand {offhand}")),
            Event::Book { .. } => Some("pages".into()),
            _ => None,
        })
        .collect();
    assert_eq!(
        shown,
        ["hand written_bookx1 {raw:\"Rules\"} by Flint resolved 1 pages {raw:\"One\"} {raw:\"§lTwo§r\\nlines\"}", "open book offhand false", "hand stonex3"]
    );
    assert!(s.players[&java].inv.slots[selected].stacks_with(&stone) && s.players[&java].inv.slots[selected].count == 3);

    // A Bedrock player's game gets the book itself, and nothing changes in its hands.
    assert_eq!(s.show_book(bedrock, &book(&["One", "Two"])), Ok(()));
    let got: Vec<String> = drain(&mut brx)
        .iter()
        .filter_map(|e| match &**e {
            Event::Book { book, .. } => {
                let mut shown = crate::nbt::Compound::new();
                crate::game::blockfx::bedrock_item_nbt(book, &mut shown);
                let pages: Vec<&str> = shown.list("pages").unwrap_or(&[]).iter().filter_map(|p| p.as_compound()?.str("text")).collect();
                Some(format!("{}: {}", shown.str("title").unwrap_or(""), pages.join(" / ")))
            }
            Event::Inventory { .. } => Some("inventory".into()),
            Event::Fx(Fx::OpenBook { .. }) => Some("open book".into()),
            _ => None,
        })
        .collect();
    assert_eq!(got, ["Rules: One / Two"]);
    // It is a screen like others: it stays open until the player closes it, or something else opens.
    s.run_tick();
    assert!(s.reads_lectern(bedrock));
    s.handle(ToGame::CloseScreen { id: bedrock });
    assert!(!s.reads_lectern(bedrock));
    assert_eq!(s.show_book(bedrock, &book(&["One"])), Ok(()));
    drain(&mut brx);
    assert_eq!(s.show_form("menus", bedrock, menu("Open")), Ok(1));
    assert!(!s.reads_lectern(bedrock) && drain(&mut brx).iter().any(|e| matches!(&**e, Event::ScreenClosed { .. })));
    s.plugin_form_close(bedrock, None);
    drain(&mut brx);

    // A book takes the screen: a form that was open is closed and answered so, and a
    // menu closes.
    assert_eq!(s.show_form("menus", java, menu("Open")), Ok(2));
    assert_eq!(s.show_book(java, &book(&["One"])), Ok(()));
    assert!(s.plugins.screens.forms.is_empty());
    assert_eq!(forms(&drain(&mut jrx)), ["form 2 Open", "close"]);
    let shop = pl::ItemMenu {
        title: "Shop".into(),
        rows: 1,
        items: vec![pl::MenuItem { slot: 0, item: stack("minecraft:bread") }],
        open: Vec::new(),
        keeping: pl::MenuKeeping::GiveBack,
        pictures: vec![],
    };
    assert_eq!(s.show_menu("menus", bedrock, shop), Ok(3));
    assert!(s.plugin_menu(bedrock).is_some());
    assert_eq!(s.show_book(bedrock, &book(&["One"])), Ok(()));
    assert!(s.plugin_menu(bedrock).is_none());
    assert!(drain(&mut brx).iter().any(|e| matches!(&**e, Event::ScreenClosed { .. })));

    // What is wrong with a book is said.
    assert_eq!(s.show_book(java, &book(&[])), Err("a book has 1 to 100 pages, not 0".into()));
    assert_eq!(s.show_book(java, &book(&["x"; 101])), Err("a book has 1 to 100 pages, not 101".into()));
    assert_eq!(s.show_book(java, &book(&["ok", &"x".repeat(1025)])), Err("page 2 is longer than 1024 characters".into()));
    let long = pl::Book { title: "t".repeat(33), ..book(&["x"]) };
    assert_eq!(s.show_book(java, &long), Err("a book's title is one line of at most 32 characters".into()));
    assert_eq!(s.show_book(java + 50, &book(&["x"])), Err("that player is not online".into()));
    s.players.get_mut(&java).unwrap().dead = true;
    assert_eq!(s.show_book(java, &book(&["x"])), Err("that player is dead".into()));
}

/// A player's connection is told of all pictures at once, each time one changes.
#[test]
fn a_bedrock_player_is_told_of_the_pictures_themselves() {
    use crate::plugin::content;
    let mut s = sim("plugin_pictures_bedrock");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    let _content = content::tests::with_pictures();
    assert!(!s.can_show_pictures(id), "no pack");
    s.players.get_mut(&id).unwrap().has_pack = true;
    drain(&mut rx);
    let red = pl::ScreenPicture { width: 1, height: 1, pixels: vec![0xffff_0000], corner: pl::ScreenCorner::TopRight, x: 4, y: 4 };
    let told = |rx: &mut Rx| -> Vec<Vec<u8>> {
        let events = drain(rx);
        let cmds = events.iter().filter_map(|e| if let Event::Cmd(c) = &**e { Some(&**c) } else { None });
        cmds.filter_map(|c| match c {
            CmdEvent::Pictures(list) => Some(list.iter().map(|p| p.y).collect()),
            CmdEvent::BossBar { .. } => panic!("no bar"),
            _ => None,
        })
        .collect()
    };
    s.show_picture("maps", id, "map", &red).unwrap();
    s.show_picture("maps", id, "map", &red).unwrap();
    s.show_picture("maps", id, "other", &pl::ScreenPicture { y: 9, ..red.clone() }).unwrap();
    s.hide_picture("maps", id, "map");
    assert_eq!(told(&mut rx), [vec![4], vec![4, 9], vec![9]]);
    s.plugin_screens_clear();
    assert_eq!(told(&mut rx), [Vec::<u8>::new()]);
}

/// Pictures ride on a boss bar, only for clients that loaded a pack that draws them.
#[test]
fn pictures_need_the_pack_and_change_in_place() {
    use crate::plugin::{content, pictures};
    let mut s = sim("plugin_pictures");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    drain(&mut rx);
    let red = pl::ScreenPicture { width: 2, height: 1, pixels: vec![0xffff_0000; 2], corner: pl::ScreenCorner::TopRight, x: 4, y: 4 };
    let blue = pl::ScreenPicture { pixels: vec![0xff00_00ff; 2], ..red.clone() };
    assert!(s.show_picture("maps", id, "map", &red).is_err(), "no pack");
    let _content = content::tests::with_pictures();
    assert!(!s.can_show_pictures(id));
    s.players.get_mut(&id).unwrap().has_pack = true;
    assert!(s.can_show_pictures(id));

    // What the connection makes of them.
    let mut there = false;
    let mut bars = |rx: &mut Rx| -> Vec<(Uuid, String)> {
        drain(rx)
            .iter()
            .filter_map(|e| match &**e {
                Event::Cmd(c) => match &**c {
                    CmdEvent::Pictures(list) => {
                        let op = pictures::change(list, there)?;
                        there = !list.is_empty();
                        let told = match &op {
                            BossOp::Add { name, color, .. } => format!("add {color} {:?}", pictures::tests::draw(name).0),
                            BossOp::Name(name) => format!("name {:?}", pictures::tests::draw(name).0),
                            BossOp::Remove => "remove".into(),
                            _ => "other".into(),
                        };
                        Some((pictures::BAR, told))
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect()
    };
    s.show_picture("maps", id, "map", &red).unwrap();
    let seen = bars(&mut rx);
    assert_eq!(seen[0].1, "add 4 {(205, 4): 16711680, (206, 4): 16711680}");
    assert!(pictures::is_picture(&seen[0].0));
    s.show_picture("maps", id, "map", &red).unwrap();
    assert!(bars(&mut rx).is_empty(), "the same picture is not sent again");
    s.show_picture("maps", id, "map", &blue).unwrap();
    assert_eq!(bars(&mut rx), [(seen[0].0, "name {(205, 4): 255, (206, 4): 255}".to_string())]);
    s.hide_picture("other", id, "map");
    assert!(bars(&mut rx).is_empty());
    s.hide_picture("maps", id, "map");
    assert_eq!(bars(&mut rx), [(seen[0].0, "remove".to_string())]);
    // Several share the one bar, which stays until the last is gone.
    let low = pl::ScreenPicture { y: 9, ..blue.clone() };
    s.show_picture("maps", id, "0", &red).unwrap();
    s.show_picture("other", id, "0", &low).unwrap();
    s.hide_picture("maps", id, "0");
    let both = "name {(205, 4): 16711680, (205, 9): 255, (206, 4): 16711680, (206, 9): 255}";
    let want = ["add 4 {(205, 4): 16711680, (206, 4): 16711680}", both, "name {(205, 9): 255, (206, 9): 255}"];
    assert_eq!(bars(&mut rx), want.map(|w| (pictures::BAR, w.to_string())));
    s.hide_picture("other", id, "0");
    for n in 0..4 {
        s.show_picture("maps", id, &n.to_string(), &pl::ScreenPicture { y: n * 2, ..red.clone() }).unwrap();
    }
    assert!(s.show_picture("maps", id, "5", &red).is_err());
    bars(&mut rx);
    s.plugin_screens_clear();
    assert_eq!(bars(&mut rx), [(pictures::BAR, "remove".to_string())], "all go with the plugins");
}

/// One plugin at a time fills a player's screen.
#[test]
fn a_full_picture_is_one_plugins() {
    use crate::plugin::content;
    let mut s = sim("plugin_full_picture");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let p = pl::FullPicture { width: 4, height: 4, scale: 1, pixels: vec![0xff_0000; 16] };
    assert!(s.show_full_picture("maps", id, p.clone()).is_err(), "no pack");
    let _content = content::tests::with_pictures();
    s.players.get_mut(&id).unwrap().has_pack = true;
    drain(&mut rx);
    let told = |rx: &mut Rx| -> Vec<&'static str> {
        let events = drain(rx);
        let cmds = events.iter().filter_map(|e| if let Event::Cmd(c) = &**e { Some(&**c) } else { None });
        cmds.filter_map(|c| match c {
            CmdEvent::FullPicture(p) => Some(if p.is_some() { "shown" } else { "gone" }),
            _ => None,
        })
        .collect()
    };
    s.show_full_picture("maps", id, p.clone()).unwrap();
    s.show_full_picture("maps", id, p.clone()).unwrap();
    assert!(s.show_full_picture("other", id, p.clone()).is_err());
    s.hide_full_picture("other", id);
    s.hide_full_picture("maps", id);
    s.hide_full_picture("maps", id);
    s.show_full_picture("other", id, p.clone()).unwrap();
    s.plugin_screens_clear();
    assert_eq!(told(&mut rx), ["shown", "shown", "gone", "shown", "gone"]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    assert!(s.show_full_picture("maps", id, p.clone()).is_err(), "a pixel is two of Bedrock's at least");
    s.show_full_picture("maps", id, pl::FullPicture { scale: 2, ..p }).unwrap();
    s.hide_full_picture("maps", id);
    assert_eq!(told(&mut rx), ["shown", "gone"]);
}

/// What a plugin draws stays on a Java screen after a click, so the server takes it away, but not
/// when the plugin showed the next page.
#[test]
fn a_drawn_screen_goes_when_it_was_answered() {
    let mut s = sim("plugin_drawn");
    let page = |title: &str| {
        let pl::Form::Buttons(mut b) = menu(title) else { panic!() };
        let piece = pl::DrawnPiece { text: "A".into(), font: None, color: None, button: Some(0), hint: None };
        b.drawn = Some(pl::DrawnText { width: 100, pieces: vec![piece], close: vec![], close_width: 100, over: None });
        pl::Form::Buttons(b)
    };
    let press = |form: u32, what: &str| {
        let payload = [("form", crate::nbt::Tag::Int(form as i32)), (what, crate::nbt::Tag::Int(0))];
        Raw::Java(Some(crate::nbt::Tag::Compound(crate::nbt::Compound::of(payload.into_iter().map(|(k, v)| (k.to_string(), v)).collect()))))
    };
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let first = s.show_form("menus", id, page("First")).unwrap();
    s.plugin_form_answer(id, first, press(first, "button"));
    assert_eq!(forms(&drain(&mut rx)), [format!("form {first} First"), "close".into()]);
    // The next page before that: only the page before is closed, once.
    let second = s.show_form("menus", id, page("Second")).unwrap();
    let third = s.show_form("menus", id, menu("Third")).unwrap();
    s.plugin_form_answer(id, third, press(third, "closed"));
    assert_eq!(forms(&drain(&mut rx)), [format!("form {second} Second"), "close".into(), format!("form {third} Third")]);
    // Bedrock's game closes its forms by itself.
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    let fourth = s.show_form("menus", id, page("Fourth")).unwrap();
    s.plugin_form_answer(id, fourth, Raw::Bedrock(Some("0".into())));
    assert_eq!(forms(&drain(&mut rx)), [format!("form {fourth} Fourth")]);
}
