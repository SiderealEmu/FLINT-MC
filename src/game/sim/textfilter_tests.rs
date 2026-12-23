//! What the chat filter's answers do to chat, signs and books, with a stand-in for the service.

use super::environment_tests::join;
use super::interact_tests::{Rx, click, drain, give, survival};
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::blockfx::BookEdit;
use crate::nbt::Tag;
use crate::textfilter::tests::Service;
use crate::textfilter::{Mask, TextFilter};
use std::sync::mpsc;
use std::time::Duration;

const SIGN: [i32; 3] = [0, -60, 0];

struct Filtered {
    s: TestSim,
    service: Service,
    answers: mpsc::Receiver<(u64, Vec<Mask>)>,
}

fn filtered(name: &str) -> Filtered {
    let mut s = sim(name);
    let service = Service::words();
    let f = TextFilter::from_config(&service.config(), 0).unwrap().unwrap();
    let (tx, answers) = mpsc::channel();
    let tx = std::sync::Mutex::new(tx);
    f.answers_to(move |ticket, masks| drop(tx.lock().unwrap().send((ticket, masks))));
    s.s.text_filter = Some(f);
    Filtered { s, service, answers }
}

impl Filtered {
    fn player(&mut self, x: f64) -> (i32, Rx) {
        let (id, rx) = join(&mut self.s, [x, -60.0, 2.5]);
        survival(&mut self.s, id);
        (id, rx)
    }

    /// The next `n` answers of the service.
    fn hear(&mut self, n: usize) {
        for _ in 0..n {
            let (ticket, masks) = self.answers.recv_timeout(Duration::from_secs(20)).expect("an answer");
            self.s.handle(ToGame::Filtered { ticket, masks });
        }
    }

    fn says(&mut self, id: i32, msg: &str) {
        self.s.handle(ToGame::Chat { id, msg: msg.into(), signed: None });
    }

    fn filters(&mut self, id: i32, on: bool) {
        self.s.handle(ToGame::TextFiltering { id, on });
    }
}

/// The chat and messages someone got, as they look, and whether a mask went with them.
fn chat(rx: &mut Rx) -> Vec<(String, bool)> {
    drain(rx)
        .iter()
        .filter_map(|e| match &**e {
            Event::ChatLine(l) => Some((l.text().to_plain(), !l.mask.is_pass())),
            Event::Message { text, .. } => Some((text.to_plain(), false)),
            _ => None,
        })
        .collect()
}

fn line(s: &str, masked: bool) -> (String, bool) {
    (s.to_string(), masked)
}

#[test]
fn chat_is_masked_for_those_who_filter() {
    let mut f = filtered("filter_chat");
    let ((a, mut ra), (b, mut rb), (_, mut rc)) = (f.player(0.5), f.player(3.5), f.player(6.5));
    f.filters(b, true);
    for rx in [&mut ra, &mut rb, &mut rc] {
        drain(rx);
    }
    f.says(a, "so bad");
    assert!(chat(&mut rc).is_empty(), "nothing is said before the answer");
    f.hear(1);
    let whole = || vec![line("<p1000> so bad", false)];
    assert_eq!((chat(&mut ra), chat(&mut rb), chat(&mut rc)), (whole(), vec![line("<p1000> so ###", true)], whole()));

    // All of it is hidden, and the sender hears that.
    f.says(a, "awful");
    f.hear(1);
    let told = crate::text::Text::key("chat.filtered_full").to_plain();
    assert_eq!((chat(&mut ra), chat(&mut rb), chat(&mut rc)), (vec![line("<p1000> awful", false), line(&told, false)], vec![], vec![line("<p1000> awful", false)]));

    // Who filters has their own words filtered for everybody else.
    f.says(b, "bad!");
    f.hear(1);
    let hidden = || vec![line("<p1001> ###!", true)];
    assert_eq!((chat(&mut ra), chat(&mut rb), chat(&mut rc)), (hidden(), vec![line("<p1001> bad!", false)], hidden()));
    f.filters(b, false);
    f.says(b, "bad!");
    f.hear(1);
    assert_eq!(chat(&mut ra), [line("<p1001> bad!", false)]);
}

#[test]
fn a_players_words_keep_their_order() {
    let mut f = filtered("filter_order");
    let ((a, mut ra), (b, _rb)) = (f.player(0.5), f.player(3.5));
    drain(&mut ra);
    for msg in ["one", "two", ""] {
        f.says(a, msg);
    }
    // An empty message needs no answer, but waits for the others. The answers may come in any
    // order.
    let mut late: Vec<_> = (0..2).map(|_| f.answers.recv_timeout(Duration::from_secs(20)).unwrap()).collect();
    late.reverse();
    f.s.handle(ToGame::Filtered { ticket: late[0].0, masks: late[0].1.clone() });
    assert!(chat(&mut ra).is_empty());
    f.s.handle(ToGame::Filtered { ticket: late[1].0, masks: late[1].1.clone() });
    assert_eq!(chat(&mut ra), ["<p1000> one", "<p1000> two", "<p1000> "].map(|t| line(t, false)));

    // What someone said who left meanwhile is not sent any more.
    let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _in = rt.enter();
    f.says(b, "bye");
    f.s.handle(ToGame::Leave { id: b });
    f.hear(1);
    assert!(!chat(&mut ra).iter().any(|(t, _)| t.contains("bye")));
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while f.service.heard().last().is_none_or(|r| r.path != "/v1/leave") {
        assert!(std::time::Instant::now() < end, "the service hears who leaves");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn messages_in_commands_are_filtered() {
    let mut f = filtered("filter_msg");
    let ((a, mut ra), (b, mut rb)) = (f.player(0.5), f.player(3.5));
    f.filters(b, true);
    drain(&mut ra);
    drain(&mut rb);
    let uuid = f.s.players.get(&a).unwrap().snap.uuid;
    let run = |f: &mut Filtered, line: &str, body: &str, signed: bool| {
        let mut words = crate::game::chat::Signed::unsigned(uuid, body.into(), 0);
        words.signature = signed.then(|| Box::new([1; 256]).into());
        f.s.handle(ToGame::Command { id: a, line: line.into(), signed: Some(vec![("message".into(), words.clone()), ("action".into(), words)]) });
        f.s.flush_chat();
    };
    run(&mut f, "msg p1001 so bad", "so bad", true);
    assert!(chat(&mut rb).is_empty());
    f.hear(1);
    assert_eq!(chat(&mut ra), [line("You whisper to p1001: so bad", false)]);
    assert_eq!(chat(&mut rb), [line("p1000 whispers to you: so ###", true)]);
    run(&mut f, "me is awful", "is awful", true);
    f.hear(1);
    assert_eq!(chat(&mut ra).len(), 2, "the sender is told that it was hidden");
    assert!(chat(&mut rb).is_empty());
    // Vanilla lets words without a signature through.
    run(&mut f, "me is awful", "is awful", false);
    assert_eq!(chat(&mut rb), [line("* p1000 is awful", false)]);
    // So does it with what the console says.
    f.s.console_command("say bad", false);
    f.s.flush_chat();
    assert_eq!(chat(&mut rb), [line("[Server] bad", false)]);

    // Bedrock's clients sign nothing: their players' own words are checked.
    f.s.players.get_mut(&a).unwrap().snap.edition = Edition::Bedrock;
    f.s.handle(ToGame::Command { id: a, line: "me is bad".into(), signed: None });
    f.hear(1);
    assert_eq!(chat(&mut rb), [line("* p1000 is ###", true)]);
}

#[test]
fn signs_keep_both_texts() {
    let mut f = filtered("filter_sign");
    f.s.command_setblock(SIGN, "oak_sign[rotation=0]");
    let (a, _ra) = f.player(0.5);
    let text = |f: &Filtered, key: &str| -> Option<Vec<String>> {
        let be = f.s.world.block_entity(SIGN[0], SIGN[1], SIGN[2])?;
        let list = be.compound("front_text")?.list(key)?.to_vec();
        Some(list.into_iter().map(|t| crate::text::Text(t).to_plain()).collect())
    };
    let write = |f: &mut Filtered, lines: [&str; 4]| {
        click(&mut f.s, a, SIGN);
        f.s.sign_update(a, SIGN, true, lines.map(String::from));
        f.hear(1);
    };
    write(&mut f, ["\u{a7}cso bad", "awful", "", "good"]);
    assert_eq!(text(&f, "messages").unwrap(), ["so bad", "awful", "", "good"]);
    assert_eq!(text(&f, "filtered_messages").unwrap(), ["so ###", "", "", "good"]);
    write(&mut f, ["good", "", "", ""]);
    assert_eq!((text(&f, "messages").unwrap()[0].clone(), text(&f, "filtered_messages")), ("good".to_string(), None));
    // Who filters writes only what is left.
    f.filters(a, true);
    write(&mut f, ["so bad", "", "", ""]);
    assert_eq!((text(&f, "messages").unwrap()[0].clone(), text(&f, "filtered_messages")), ("so ###".to_string(), None));
}

#[test]
fn books_keep_both_texts() {
    let mut f = filtered("filter_book");
    let (a, _ra) = f.player(0.5);
    let held = |f: &Filtered, component: &str| {
        let p = f.s.players.get(&a).unwrap();
        p.inv.slots[p.inv.selected].component(component).cloned().and_then(|t| if let Tag::Compound(c) = t { Some(c) } else { None }).expect("a book")
    };
    let both = |t: &Tag| {
        let (raw, filtered) = crate::game::blockfx::components::filterable(t);
        (raw.as_str().unwrap().to_string(), filtered.and_then(Tag::as_str).map(String::from))
    };
    let pages = |c: &crate::nbt::Compound| c.list("pages").unwrap().iter().map(both).collect::<Vec<_>>();
    let said = |raw: &str, filtered: Option<&str>| (raw.to_string(), filtered.map(String::from));

    give(&mut f.s, a, "writable_book", 1);
    let slot = f.s.players.get(&a).unwrap().inv.selected as i32;
    f.s.book_edit(a, slot, vec!["so bad".into(), "good".into()], None);
    f.hear(1);
    assert_eq!(pages(&held(&f, "writable_book_content")), [said("so bad", Some("so ###")), said("good", None)]);
    f.s.book_edit(a, slot, vec!["so bad".into(), "awful".into()], Some("bad".into()));
    f.hear(1);
    let book = held(&f, "written_book_content");
    assert_eq!(both(book.get("title").unwrap()), said("bad", Some("###")));
    assert_eq!(pages(&book), [said("so bad", Some("so ###")), said("awful", Some(""))]);

    // Bedrock sends one change after the other.
    give(&mut f.s, a, "writable_book", 1);
    f.s.book_edit_bedrock(a, slot, BookEdit::Replace { page: 0, text: "bad".into() });
    f.s.book_edit_bedrock(a, slot, BookEdit::Add { page: 1, text: "good".into() });
    f.s.book_edit_bedrock(a, slot, BookEdit::Swap { a: 0, b: 1 });
    f.s.book_edit_bedrock(a, slot, BookEdit::Sign { title: "bad".into() });
    f.hear(4);
    let book = held(&f, "written_book_content");
    assert_eq!(both(book.get("title").unwrap()), said("bad", Some("###")));
    assert_eq!(pages(&book), [said("good", None), said("bad", Some("###"))]);

    // Who filters writes only what is left.
    f.filters(a, true);
    give(&mut f.s, a, "writable_book", 1);
    f.s.book_edit(a, slot, vec!["so bad".into()], None);
    f.hear(1);
    assert_eq!(pages(&held(&f, "writable_book_content")), [said("so ###", None)]);
}
