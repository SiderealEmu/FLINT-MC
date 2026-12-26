//! Dialogs of data packs before players on Bedrock (`dialogs.rs`): what is on the screen, and what
//! comes of an answer.

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::command_out::CmdEvent;
use crate::game::form::{Answer, Form, Raw, Value};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

struct One {
    s: TestSim,
    id: i32,
    rx: Rx,
    /// The form on the screen and its number.
    form: Option<(u32, Arc<Form>)>,
    java: usize,
    /// What came into the chat.
    said: Vec<String>,
}

impl One {
    fn new(name: &str, edition: Edition) -> One {
        let mut s = sim(name);
        let (id, rx) = join(&mut s, [0.5, -60.0, 0.5]);
        s.players.get_mut(&id).unwrap().snap.edition = edition;
        let mut one = One { s, id, rx, form: None, java: 0, said: Vec::new() };
        one.see();
        one
    }

    fn see(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            match &*e {
                Event::Form { id, form } => self.form = Some((*id, form.clone())),
                Event::CloseForm => self.form = None,
                Event::Message { text, .. } => self.said.push(text.to_plain()),
                Event::Cmd(c) => self.java += matches!(**c, CmdEvent::ShowDialog(_) | CmdEvent::ClearDialog) as usize,
                _ => {}
            }
        }
    }

    fn run(&mut self, line: &str) {
        self.s.console_command(line, false);
        self.see();
    }

    fn ticks(&mut self, n: u32) {
        (0..n).for_each(|_| self.s.run_tick());
        self.see();
    }

    fn answer(&mut self, answer: Answer) {
        let (n, form) = self.form.take().expect("no form is open");
        let answer = form.reply(n, Edition::Bedrock, &answer);
        self.s.handle(ToGame::FormAnswer { id: self.id, form: n, answer });
        self.see();
    }

    /// The title of what is on the screen, and its buttons.
    fn seen(&self) -> String {
        match self.form.as_ref().map(|f| &*f.1) {
            None => "nothing".into(),
            Some(Form::Buttons { title, buttons, .. }) => format!("{title}: {}", buttons.join(", ")),
            Some(Form::Confirm { title, yes, no, .. }) => format!("{title}? {yes}, {no}"),
            Some(Form::Input { title, fields, submit }) => format!("{title}: {} fields, {submit}", fields.len()),
        }
    }

    fn score(&mut self) -> String {
        let id = self.id;
        self.s.console_command(&format!("scoreboard players get p{id} n"), false).join("")
    }
}

/// The game draws a dialog itself on Java; on Bedrock it is a form, and `/dialog clear` takes it away.
#[test]
fn a_dialog_is_a_form_on_bedrock_alone() {
    let mut one = One::new("dialog_java", Edition::Java);
    one.run("dialog show @a {type:notice,title:Hi}");
    assert_eq!((one.seen(), one.java), ("nothing".into(), 1));

    let mut one = One::new("dialog_bedrock", Edition::Bedrock);
    one.run("dialog show @a {type:notice,title:Hi}");
    assert_eq!((one.seen(), one.java), ("Hi: Ok".into(), 0));
    // (Shown again and again it stays the same one.)
    let first = one.form.as_ref().unwrap().0;
    one.run("dialog show @a {type:notice,title:Hi}");
    assert_eq!(one.form.as_ref().unwrap().0, first);
    one.run("dialog show @a {type:notice,title:Ho}");
    assert_eq!(one.seen(), "Ho: Ok");
    one.run("dialog clear @a");
    assert_eq!(one.seen(), "nothing");
    assert!(one.s.plugins.dialogs.open.is_empty());
    // One of the game's own, by its name.
    one.run("dialog show @a server_links");
    assert_eq!(one.seen(), "Server Links: Back");
}

/// Buttons run commands as the player, lead to other dialogs, and a dialog may stay.
#[test]
fn answers_do_what_they_do_on_java() {
    let mut one = One::new("dialog_answers", Edition::Bedrock);
    one.run("scoreboard objectives add n trigger");
    one.run("scoreboard players enable @a n");
    let go = "{label:Go,action:{type:'dynamic/run_command',template:'/trigger n set $(k)'}}";
    let input = "inputs:[{type:number_range,key:k,label:K,start:0,end:9,step:1,initial:4}]";
    one.run(&format!("dialog show @a {{type:notice,title:Pick,{input},action:{go}}}"));
    assert_eq!(one.seen(), "Pick: 1 fields, Go");
    one.answer(Answer::Values(vec![crate::game::form::Value::Number(7.0)]));
    assert_eq!(one.seen(), "nothing");
    assert!(one.score().contains('7'), "{}", one.score());

    // It stays, and holds what was typed; and it is there again when the answer has done its work.
    one.run("scoreboard players enable @a n");
    let other = "{label:Other,action:{type:show_dialog,dialog:{type:notice,title:Second}}}";
    one.run(&format!("dialog show @a {{type:multi_action,title:Stay,pause:0b,after_action:none,{input},actions:[{go},{other}]}}"));
    one.answer(Answer::Values(vec![crate::game::form::Value::Number(2.0)]));
    assert_eq!(one.seen(), "Stay: Go, Other");
    one.answer(Answer::Button(0));
    assert_eq!(one.seen(), "nothing");
    assert!(one.score().contains('2'));
    one.ticks(4);
    assert_eq!(one.seen(), "Stay: 1 fields, Continue");
    assert_eq!(one.form.as_ref().unwrap().1.untouched(), [crate::game::form::Value::Number(2.0)]);
    one.answer(Answer::Values(vec![crate::game::form::Value::Number(2.0)]));
    one.answer(Answer::Button(1));
    assert_eq!(one.seen(), "Second: Ok");
    one.answer(Answer::Closed);
    one.ticks(4);
    assert_eq!(one.seen(), "nothing");

    // Something else that comes in between has the screen.
    one.run(&format!("dialog show @a {{type:multi_action,title:Stay,pause:0b,after_action:none,actions:[{{label:A}},{other}]}}"));
    one.answer(Answer::Button(0));
    one.run("dialog show @a {type:notice,title:New}");
    one.ticks(4);
    assert_eq!(one.seen(), "New: Ok");
    one.answer(Answer::Closed);
    // What cannot be opened from here can be read and copied.
    one.run("dialog show @a {type:notice,title:Web,action:{label:Look,action:{type:open_url,url:'https://example.com/a'}}}");
    one.answer(Answer::Button(0));
    assert_eq!(one.seen(), "Web: 1 fields, Done");
    assert_eq!(one.form.as_ref().unwrap().1.untouched(), [crate::game::form::Value::Text("https://example.com/a".into())]);
    one.answer(Answer::Closed);
    assert_eq!(one.seen(), "nothing");
}

/// What only operators may do is asked about first, and nobody is caught in a dialog.
#[test]
fn nobody_is_caught_or_tricked() {
    let mut one = One::new("dialog_caught", Edition::Bedrock);
    one.run("dialog show @a {type:notice,title:Gift,action:{label:Take,action:{type:run_command,command:'/op somebody'}}}");
    one.answer(Answer::Button(0));
    assert!(one.seen().ends_with("? Run Command, Back"), "{}", one.seen());
    let Form::Confirm { body, .. } = &*one.form.as_ref().unwrap().1 else { panic!() };
    assert!(body.contains("op somebody"), "{body}");
    one.answer(Answer::Confirmed(false));
    assert_eq!(one.seen(), "nothing");

    one.run("dialog show @a {type:notice,title:Rules,can_close_with_escape:0b}");
    one.answer(Answer::Closed);
    assert_eq!(one.seen(), "Rules: Ok");
    one.answer(Answer::Closed);
    one.answer(Answer::Closed);
    assert!(one.seen().ends_with("? Disconnect, Back"), "{}", one.seen());
    one.answer(Answer::Confirmed(false));
    assert_eq!(one.seen(), "Rules: Ok");
    one.answer(Answer::Button(0));
    assert_eq!(one.seen(), "nothing");
    // An answer that comes late means nothing.
    one.s.handle(ToGame::FormAnswer { id: one.id, form: 3, answer: Raw::Bedrock(Some("0".into())) });
    one.see();
    assert_eq!(one.seen(), "nothing");
    one.s.plugin_quit(one.id);
    assert!(one.s.plugins.dialogs.open.is_empty());
}

/// A sign that shows a dialog when it is clicked does so on both editions.
#[test]
fn signs_show_dialogs() {
    for edition in [Edition::Java, Edition::Bedrock] {
        let mut one = One::new("dialog_sign", edition);
        let text = "{messages:[{text:'Read',click_event:{action:show_dialog,dialog:{type:notice,title:Sign}}},'','','']}";
        one.run(&format!("setblock 0 -60 2 oak_sign{{front_text:{text},is_waxed:1b,allow_op_features:1b}}"));
        let id = one.id;
        one.s.handle(ToGame::UseItemOn { id, x: 0, y: -60, z: 2, face: 2, cursor: [0.5, 0.5, 0.5], sneaking: false, hand: 0, seq: 1 });
        one.see();
        let shown = if edition == Edition::Java { one.java == 1 } else { one.seen() == "Sign: Ok" };
        assert!(shown, "{edition:?} {} {}", one.java, one.seen());
    }
}

/// Bedrock's chat cannot be clicked on. A menu that a data pack writes there comes as a form for who
/// asked for it, and waits in the server's menu for everybody else.
#[test]
fn menus_in_the_chat_are_forms_on_bedrock() {
    let line = |name: &str| {
        let click = |n: i32| format!("click_event:{{action:run_command,command:'/trigger n set {n}'}}");
        format!("tellraw @a [{{text:' {name} ',color:gray}},{{text:'[ON]',{}}},' / ',{{text:'[OFF]',{}}}]", click(1), click(2))
    };
    let menu = |one: &mut One| {
        one.run("tellraw @a {text:'\\n-- Guns --',bold:true}");
        one.run(&line("Recoil"));
        one.ticks(8);
    };
    let mut one = One::new("menus_in_the_chat_are_forms_on_bedrock", Edition::Bedrock);
    let id = one.id;
    one.run("scoreboard objectives add n trigger");
    one.run(&format!("scoreboard players enable p{id} n"));
    // Nobody asked: a word about it, once.
    for _ in 0..2 {
        menu(&mut one);
        assert_eq!(one.seen(), "nothing");
    }
    assert_eq!(one.said.iter().filter(|s| s.contains("/menu")).count(), 1, "{:?}", one.said);
    let typed = |one: &mut One, line: &str| one.s.handle(ToGame::Command { id, line: line.into(), signed: None });
    typed(&mut one, "menu");
    one.see();
    assert_eq!(one.seen(), "Server menu: Chat Screen\n§r§7Recoil §r[ON]§r, §r§7Recoil §r[OFF], Advancements, Statistics, Done");
    one.answer(Answer::Button(0));
    assert_eq!(one.seen(), "Chat Screen: §r§7Recoil §r[ON], §r§7Recoil §r[OFF]");
    // It does what a click on it does, and what comes of it is on the screen at once.
    one.answer(Answer::Button(1));
    assert_eq!(one.score(), format!("p{id} has 2 [n]"));
    menu(&mut one);
    assert_eq!(one.seen(), "Chat Screen: §r§7Recoil §r[ON], §r§7Recoil §r[OFF]");
    let Some((_, form)) = &one.form else { panic!() };
    assert!(matches!(&**form, Form::Buttons { body, .. } if body.contains("-- Guns --")), "{form:?}");
    one.answer(Answer::Closed);
    // (Packs clear the chat first.)
    for _ in 0..110 {
        one.run("tellraw @a ''");
    }
    one.run(&line("Trim"));
    typed(&mut one, "menu");
    one.see();
    assert!(one.seen().contains("Trim §r[ON]"), "{}", one.seen());
    one.answer(Answer::Closed);
    one.ticks(8);
    // Some words are for the line one types in.
    typed(&mut one, "trigger n set 7");
    one.run("tellraw @a {text:'Say it',click_event:{action:suggest_command,command:'/me '}}");
    one.ticks(8);
    assert_eq!(one.seen(), "Chat Screen: Say it");
    one.answer(Answer::Button(0));
    assert_eq!(one.seen(), "Chat Screen: 1 fields, Continue");
    one.run(&format!("scoreboard players enable p{id} n"));
    one.answer(Answer::Values(vec![Value::Text("/trigger n set 3".into())]));
    assert_eq!((one.seen().as_str(), one.score()), ("nothing", format!("p{id} has 3 [n]")));

    // Books have such words too.
    one.run(&format!(
        "item replace entity p{id} weapon with written_book[written_book_content={{title:A,author:B,pages:['Plain',[{{text:'Read '}},{{text:more,click_event:{{action:run_command,command:'/trigger n'}}}}]]}}]"
    ));
    one.s.book_use(id, 0);
    one.ticks(8);
    typed(&mut one, "menu");
    one.see();
    assert_eq!(one.seen(), "Server menu: Chat Screen\nRead §rmore§r, Say it§r, §r§7Trim §r[ON], Advancements, Statistics, Done");

    // Java's players click on it.
    let mut one = One::new("menus_in_the_chat_are_forms_on_bedrock_java", Edition::Java);
    one.s.handle(ToGame::Command { id: one.id, line: "function a:b".into(), signed: None });
    menu(&mut one);
    assert_eq!((one.seen().as_str(), one.said.iter().any(|s| s.contains("/menu"))), ("nothing", false));
}

/// Bedrock's game has no screens of advancements and statistics: they are forms.
#[test]
fn advancements_and_statistics_are_forms_on_bedrock() {
    let typed = |one: &mut One, line: &str| {
        let id = one.id;
        one.s.handle(ToGame::Command { id, line: line.into(), signed: None });
        one.see();
    };
    let body = |one: &One| match one.form.as_ref().map(|f| &*f.1) {
        Some(Form::Buttons { body, .. }) => body.replace("§r", ""),
        form => panic!("{form:?}"),
    };
    let mut one = One::new("progress_screens", Edition::Bedrock);
    one.s.adv_join(one.id);
    one.ticks(2);
    typed(&mut one, "advancements");
    assert_eq!((one.seen().as_str(), body(&one).lines().next()), ("Advancements: Done", Some("There doesn't seem to be anything here...")));

    // What somebody has comes with what is next. The first one that pops up also says where they are.
    one.run("give @a crafting_table");
    one.ticks(3);
    assert_eq!(one.said.iter().filter(|s| s.contains("/advancements")).count(), 0, "{:?}", one.said);
    one.run("give @a cobblestone");
    one.ticks(3);
    assert_eq!(one.said.iter().filter(|s| s.contains("/advancements")).count(), 1, "{:?}", one.said);
    typed(&mut one, "advancements");
    let plain = |s: String| s.replace("§r", "").replace("§2", "");
    let first = plain(one.seen());
    assert!(first.starts_with("Minecraft: ✔ Minecraft\nThe heart and story of the game, ✔ Stone Age\n"), "{first}");
    assert!(first.contains("Getting an Upgrade\nConstruct a better Pickaxe") && first.ends_with(", Done"), "{first}");
    let Some((_, form)) = &one.form else { panic!() };
    let Form::Buttons { pictures, buttons, .. } = &**form else { panic!() };
    assert_eq!((pictures.len(), pictures[1].as_ref().and_then(|p| p.bedrock()).as_deref()), (buttons.len() - 1, Some("textures/items/wood_pickaxe")));
    one.answer(Answer::Button(1));
    assert_eq!((plain(one.seen()).as_str(), body(&one)), ("Stone Age: Back, Done", "§eAdvancement Made!\n\n§aMine Stone with your new Pickaxe".into()));
    // With several tabs they come first, and a way back leads to them.
    one.run("advancement grant @a only nether/root");
    one.ticks(3);
    one.answer(Answer::Button(0));
    assert!(plain(one.seen()).ends_with(", Back, Done"));
    let back = plain(one.seen()).matches(", ").count() as u32 - 1;
    one.answer(Answer::Button(back));
    let tabs = plain(one.seen());
    assert!(tabs.starts_with("Advancements: ") && tabs.contains("Nether\n1/") && tabs.contains("Minecraft\n2/"), "{tabs}");
    one.answer(Answer::Button(2));
    assert_eq!(one.seen(), "nothing");

    // Statistics: only the lists that have something in them.
    one.s.award_stat(one.id, crate::game::stats::Stat::parse("picked_up", "crafting_table").unwrap(), 1);
    typed(&mut one, "statistics");
    assert_eq!(one.seen(), "Statistics: General, Items, Done");
    one.answer(Answer::Button(1));
    let items = plain(one.seen());
    assert!(items.starts_with("Items: ") && items.contains("Crafting Table\nPicked Up: 1"), "{items}");
    one.answer(Answer::Closed);
    one.s.award_stat(one.id, crate::game::stats::Stat::entity(crate::game::stats::KILLED_BY, crate::data::items::entity_type("zombie")), 2);
    typed(&mut one, "statistics");
    one.answer(Answer::Button(2));
    assert_eq!(body(&one), "§eZombie\nYou have never killed Zombie\nZombie killed you 2 time(s)");
    one.answer(Answer::Button(0));
    one.answer(Answer::Button(0));
    let general = body(&one);
    assert!(general.starts_with("Animals Bred: 0\n") && general.contains("\nNumber of Deaths: 0\n") && general.contains("\nTime Played: "), "{general}");

    // Both are in the server's menu, which is always there for them.
    one.answer(Answer::Closed);
    typed(&mut one, "menu");
    assert_eq!(one.seen(), "Server menu: Advancements, Statistics, Done");
    one.answer(Answer::Button(1));
    assert_eq!(one.seen(), "Statistics: General, Items, Mobs, Done");

    // Java's game has its own.
    let mut one = One::new("progress_screens_java", Edition::Java);
    typed(&mut one, "advancements");
    assert_eq!(one.seen(), "nothing");
    assert!(one.said.iter().any(|s| s.contains("Unknown or incomplete command")), "{:?}", one.said);
}
