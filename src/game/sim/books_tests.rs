//! Books and lecterns on the flat test world (grass top at y = -61).

use super::interact_tests::*;
use super::update::*;
use super::*;
use crate::game::blockfx::{BookEdit, Fx};
use crate::nbt::{Compound, Tag};

fn stack(name: &str, n: u8) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), n)
}

/// The raw text of each page of the held book.
fn pages(s: &Sim, id: i32) -> Vec<String> {
    let book = s.players[&id].inv.held();
    let content = book.component("written_book_content").or_else(|| book.component("writable_book_content"));
    content
        .map(|c| crate::game::blockfx::components::book_pages(c).iter().map(|p| crate::text::Text(crate::game::blockfx::components::filterable(p).0.clone()).to_plain()).collect())
        .unwrap_or_default()
}

fn slot(s: &Sim, id: i32) -> i32 {
    s.players[&id].inv.selected as i32
}

/// A book and quill with these pages.
fn quill(texts: &[&str]) -> ItemStack {
    let mut b = stack("writable_book", 1);
    let mut c = Compound::new();
    c.insert("pages", Tag::List(8, texts.iter().map(|t| Tag::String(t.to_string())).collect()));
    b.set_component("writable_book_content", Tag::Compound(c));
    b
}

fn hold(s: &mut Sim, id: i32, stack: ItemStack) {
    let p = s.players.get_mut(&id).unwrap();
    let sel = p.inv.selected;
    p.inv.set(sel, stack);
}

fn saved(s: &Sim, p: P) -> Compound {
    s.world.block_entity(p[0], p[1], p[2]).unwrap_or_default()
}

fn analog(s: &mut Sim, p: P) -> i32 {
    let st = s.bs(p);
    s.analog_signal(st, p)
}

fn lectern_screens(evs: &[Arc<Event>]) -> Vec<(u8, &'static str, i32)> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::Fx(Fx::OpenLectern { window, book, page }) => Some((*window, book.info().name, *page)),
            _ => None,
        })
        .collect()
}

fn page_updates(evs: &[Arc<Event>]) -> Vec<(u8, i32)> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::Fx(Fx::LecternPage { window, page }) => Some((*window, *page)),
            _ => None,
        })
        .collect()
}

fn closed(evs: &[Arc<Event>]) -> Vec<u8> {
    evs.iter()
        .filter_map(|e| match &**e {
            Event::ScreenClosed { window } => Some(*window),
            _ => None,
        })
        .collect()
}

// ---------- books ----------

#[test]
fn a_book_and_quill_takes_its_pages_and_is_signed() {
    let (mut s, id, _rx) = with_player("book_write", "stone");
    give(&mut s, id, "writable_book", 1);
    let slot = slot(&s, id);
    s.book_edit(id, slot, vec!["one".into(), "two".into()], None);
    assert_eq!(held(&s, id), ("writable_book", 1));
    assert_eq!(pages(&s, id), ["one", "two"]);
    // Saved the way vanilla saves a filterable string.
    let saved = s.players[&id].inv.held().component("writable_book_content").cloned().unwrap();
    assert_eq!(crate::game::blockfx::components::book_pages(&saved)[0].as_compound().and_then(|c| c.str("raw")), Some("one"));
    // Slots that are neither on the hotbar nor the off hand, pages that are too long and
    // too many pages change nothing.
    s.book_edit(id, 20, vec!["x".into()], None);
    s.book_edit(id, slot, vec!["y".repeat(1025)], None);
    s.book_edit(id, slot, vec!["z".into(); 101], None);
    assert_eq!(pages(&s, id), ["one", "two"]);
    // Signing: a written book by the player, with whatever else the stack carried.
    let mut named = s.players[&id].inv.held().clone();
    named.set_component("custom_name", Tag::String("Diary".into()));
    hold(&mut s, id, named);
    s.book_edit(id, slot, vec!["first".into(), "second".into()], Some("My title".into()));
    assert_eq!(held(&s, id), ("written_book", 1));
    let book = s.players[&id].inv.held().clone();
    let content = book.component("written_book_content").and_then(Tag::as_compound).unwrap();
    assert_eq!(content.compound("title").and_then(|t| t.str("raw")), Some("My title"));
    assert_eq!(content.str("author"), Some(&*s.players[&id].snap.name));
    assert_eq!(content.int("generation"), None, "an original");
    assert_eq!(content.int("resolved"), Some(1));
    assert_eq!(pages(&s, id), ["first", "second"]);
    assert!(book.component("writable_book_content").is_none());
    assert_eq!(book.component("custom_name"), Some(&Tag::String("Diary".into())));
    // A written book cannot be written in again.
    s.book_edit(id, slot, vec!["again".into()], None);
    assert_eq!(pages(&s, id), ["first", "second"]);
    // Emptied, it is a fresh book again. A written book has its own stack size by itself.
    let mut many = stack("writable_book", 5);
    many.set_component("max_stack_size", Tag::Int(16));
    hold(&mut s, id, many);
    s.book_edit(id, slot, vec!["x".into()], None);
    s.book_edit(id, slot, vec![], None);
    let kept = |s: &Sim| s.players[&id].inv.held().components.as_ref().map(|c| c.0.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>());
    assert_eq!(kept(&s), Some(vec!["minecraft:max_stack_size".to_string()]));
    s.book_edit(id, slot, vec!["x".into()], Some("Five".into()));
    assert_eq!(kept(&s), Some(vec!["minecraft:written_book_content".to_string()]));
    // The off hand is slot 40.
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, stack("writable_book", 1));
    s.book_edit(id, 40, vec!["left".into()], Some("L".into()));
    assert_eq!(s.players[&id].inv.slots[inventory::OFFHAND].info().name, "written_book");
    // Any other item is left alone.
    give(&mut s, id, "book", 1);
    s.book_edit(id, slot, vec!["no".into()], None);
    assert!(s.players[&id].inv.held().components.is_none());
}

#[test]
fn bedrock_writes_a_book_change_by_change() {
    let (mut s, id, _rx) = with_player("book_bedrock", "stone");
    give(&mut s, id, "writable_book", 1);
    let slot = slot(&s, id);
    // Writing on the third page of an empty book makes the two before it.
    s.book_edit_bedrock(id, slot, BookEdit::Replace { page: 2, text: "c".into() });
    assert_eq!(pages(&s, id), ["", "", "c"]);
    s.book_edit_bedrock(id, slot, BookEdit::Replace { page: 0, text: "a".into() });
    s.book_edit_bedrock(id, slot, BookEdit::Add { page: 1, text: "new".into() });
    assert_eq!(pages(&s, id), ["a", "new", "", "c"]);
    s.book_edit_bedrock(id, slot, BookEdit::Delete { page: 2 });
    assert_eq!(pages(&s, id), ["a", "new", "c"]);
    s.book_edit_bedrock(id, slot, BookEdit::Swap { a: 0, b: 2 });
    assert_eq!(pages(&s, id), ["c", "new", "a"]);
    // Pages that are not there, and pages past a Bedrock book's fifty, are refused.
    s.book_edit_bedrock(id, slot, BookEdit::Delete { page: 7 });
    s.book_edit_bedrock(id, slot, BookEdit::Add { page: 9, text: "far".into() });
    s.book_edit_bedrock(id, slot, BookEdit::Replace { page: 50, text: "over".into() });
    s.book_edit_bedrock(id, slot, BookEdit::Replace { page: -1, text: "under".into() });
    assert_eq!(pages(&s, id), ["c", "new", "a"]);
    s.book_edit_bedrock(id, slot, BookEdit::Sign { title: "Notes".into() });
    assert_eq!(held(&s, id), ("written_book", 1));
    assert_eq!(pages(&s, id), ["c", "new", "a"]);
    let book = s.players[&id].inv.held().clone();
    let content = book.component("written_book_content").and_then(Tag::as_compound).unwrap();
    assert_eq!(content.str("author"), Some(&*s.players[&id].snap.name), "the server names the author");
    // Bedrock is sent the book with its pages, title and author in the item data.
    let item = crate::bedrock::item_disk_nbt(&book).unwrap();
    let tag = item.compound("tag").unwrap();
    assert_eq!(tag.str("title"), Some("Notes"));
    assert_eq!(tag.str("author"), Some(&*s.players[&id].snap.name));
    assert_eq!(tag.int("generation"), Some(0));
    let texts: Vec<&str> = tag.list("pages").unwrap().iter().filter_map(|p| p.as_compound()?.str("text")).collect();
    assert_eq!(texts, ["c", "new", "a"]);
    // And a book and quill with what was written so far.
    let item = crate::bedrock::item_disk_nbt(&quill(&["draft"])).unwrap();
    let texts: Vec<&str> = item.compound("tag").unwrap().list("pages").unwrap().iter().filter_map(|p| p.as_compound()?.str("text")).collect();
    assert_eq!(texts, ["draft"]);
}

#[test]
fn a_written_book_opens_and_fills_in_its_selectors_once() {
    let (mut s, id, mut rx) = with_player("book_open", "stone");
    let name = s.players[&id].snap.name.to_string();
    let mut book = stack("written_book", 1);
    let mut selector = Compound::new();
    selector.insert("selector", Tag::String("@s".into()));
    let mut c = Compound::new();
    c.insert("title", Tag::String("T".into()));
    c.insert("author", Tag::String("A".into()));
    c.insert("pages", Tag::List(10, vec![Tag::Compound(selector)]));
    book.set_component("written_book_content", Tag::Compound(c));
    hold(&mut s, id, book);
    drain(&mut rx);
    s.use_item(id, 0);
    let opened = drain(&mut rx).iter().any(|e| matches!(&**e, Event::Fx(Fx::OpenBook { offhand: false })));
    assert!(opened, "the Java client is told to open the book in the main hand");
    let content = s.players[&id].inv.held().component("written_book_content").and_then(Tag::as_compound).cloned().unwrap();
    assert_eq!(content.int("resolved"), Some(1));
    assert_eq!(pages(&s, id), [name], "the selector became the reader's name");
    let used = crate::game::stats::Stat::item(crate::game::stats::USED, items::item_id("written_book").unwrap());
    assert_eq!(s.stat_value(id, used), 1);
    // A written book without content opens nothing; a book and quill opens on the client.
    for item in ["written_book", "writable_book"] {
        give(&mut s, id, item, 1);
        drain(&mut rx);
        s.use_item(id, 0);
        assert!(!drain(&mut rx).iter().any(|e| matches!(&**e, Event::Fx(Fx::OpenBook { .. }))), "{item}");
    }
}

// ---------- lecterns ----------

#[test]
fn a_book_goes_on_a_lectern() {
    let (mut s, id, mut rx) = with_player("lectern_put", "lectern");
    // Nothing happens with an empty hand; another item takes the click and stays.
    click(&mut s, id, B);
    give(&mut s, id, "stone", 2);
    click(&mut s, id, B);
    assert_eq!(held(&s, id), ("stone", 2));
    assert_eq!(block(&s, [0, -59, 0]), "air", "no block was placed against it");
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=false,powered=false]");
    assert_eq!(analog(&mut s, B), 0);
    hold(&mut s, id, quill(&["a", "b", "c"]));
    drain(&mut rx);
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=true,powered=false]");
    assert_eq!(held(&s, id), ("air", 0));
    let evs = drain(&mut rx);
    assert_eq!(sounds(&evs), ["item.book.put"]);
    assert!(lectern_screens(&evs).is_empty(), "putting the book down does not open it");
    // Saved the way vanilla saves it.
    let be = saved(&s, B);
    assert_eq!(be.compound("Book").and_then(|b| b.str("id")), Some("minecraft:writable_book"));
    assert_eq!(be.int("Page"), Some(0));
    // The first of three pages reads 1.
    assert_eq!(analog(&mut s, B), 1);
    // A second book does not go on; the click opens the one that is there.
    give(&mut s, id, "writable_book", 1);
    click(&mut s, id, B);
    assert_eq!(held(&s, id), ("writable_book", 1));
    assert_eq!(lectern_screens(&drain(&mut rx)).len(), 1);
    let lectern = crate::game::stats::Stat::custom(crate::game::stats::custom::INTERACT_WITH_LECTERN);
    assert_eq!(s.stat_value(id, lectern), 1, "reading counts, putting the book down does not");
}

#[test]
fn a_creative_player_keeps_the_book() {
    let (mut s, id, _rx) = with_player("lectern_creative", "lectern");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    hold(&mut s, id, quill(&["a"]));
    click(&mut s, id, B);
    assert_eq!(held(&s, id), ("writable_book", 1));
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=true,powered=false]");
    // A single page reads full.
    assert_eq!(analog(&mut s, B), 15);
}

#[test]
fn pages_turn_with_a_redstone_pulse() {
    let (mut s, id, mut rx) = with_player("lectern_pages", "lectern");
    // A lamp below the block the lectern stands on: only strong power reaches it.
    s.command_setblock([0, -62, 0], "redstone_lamp");
    hold(&mut s, id, quill(&["a", "b", "c"]));
    click(&mut s, id, B);
    drain(&mut rx);
    click(&mut s, id, B);
    let screens = lectern_screens(&drain(&mut rx));
    assert_eq!(screens.len(), 1);
    let (window, book, page) = screens[0];
    assert_eq!((book, page), ("writable_book", 0));
    // The next page.
    assert!(s.lectern_button(id, window, 2));
    let evs = drain(&mut rx);
    assert_eq!(page_updates(&evs), [(window, 1)]);
    assert_eq!(level_events(&evs), [(1043, 0)]);
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=true,powered=true]");
    assert_eq!(block(&s, [0, -62, 0]), "redstone_lamp[lit=true]");
    assert_eq!(saved(&s, B).int("Page"), Some(1));
    assert_eq!(analog(&mut s, B), 8, "the middle of three pages");
    // Two ticks later the pulse is over.
    s.run_tick();
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=true,powered=true]");
    s.run_tick();
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=true,powered=false]");
    // Past the last page nothing happens; back and jumps work.
    s.lectern_button(id, window, 2);
    assert_eq!(analog(&mut s, B), 15);
    drain(&mut rx);
    s.lectern_button(id, window, 2);
    assert!(page_updates(&drain(&mut rx)).is_empty());
    s.lectern_button(id, window, 1);
    assert_eq!(page_updates(&drain(&mut rx)), [(window, 1)]);
    s.lectern_button(id, window, 100);
    assert_eq!(page_updates(&drain(&mut rx)), [(window, 0)]);
    s.lectern_button(id, window, 150);
    assert_eq!(page_updates(&drain(&mut rx)), [(window, 2)], "a jump past the end stops at the last page");
    // A button on another window is not the lectern's.
    assert!(!s.lectern_button(id, window.wrapping_add(1), 1));
    // A spectator reads and cannot turn pages.
    s.players.get_mut(&id).unwrap().gamemode = 3;
    assert!(s.lectern_button(id, window, 1));
    assert_eq!(saved(&s, B).int("Page"), Some(2));
}

#[test]
fn the_book_is_taken_with_the_screens_button() {
    let (mut s, id, mut rx) = with_player("lectern_take", "lectern");
    let (other, mut rx2) = super::environment_tests::join(&mut s, [1.5, -60.0, 2.5]);
    hold(&mut s, id, quill(&["a", "b"]));
    click(&mut s, id, B);
    click(&mut s, id, B);
    click(&mut s, other, B);
    let window = lectern_screens(&drain(&mut rx))[0].0;
    let window2 = lectern_screens(&drain(&mut rx2))[0].0;
    // Both read the same lectern: a page turned by one is turned for the other.
    s.lectern_button(other, window2, 2);
    assert_eq!(page_updates(&drain(&mut rx)), [(window, 1)]);
    assert_eq!(page_updates(&drain(&mut rx2)), [(window2, 1)]);
    // An adventure player may not take the book.
    s.players.get_mut(&id).unwrap().gamemode = 2;
    s.lectern_button(id, window, 3);
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=true,powered=true]");
    s.players.get_mut(&id).unwrap().gamemode = 0;
    s.lectern_button(id, window, 3);
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=false,powered=false]");
    assert_eq!(held(&s, id), ("writable_book", 1));
    assert_eq!(pages(&s, id), ["a", "b"]);
    assert!(saved(&s, B).get("Book").is_none() && saved(&s, B).get("Page").is_none());
    assert_eq!(analog(&mut s, B), 0);
    // Both screens close.
    let told = drain(&mut rx);
    assert!(told.iter().any(|e| matches!(&**e, Event::ScreenSlots { window: w, slots, .. } if *w == window && slots[0].1.is_empty())));
    assert_eq!(closed(&told), [window]);
    assert_eq!(closed(&drain(&mut rx2)), [window2]);
    assert!(s.bx.lectern_viewers.is_empty());
    // The lectern takes a book again.
    click(&mut s, id, B);
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=true,powered=false]");
    assert_eq!(saved(&s, B).int("Page"), Some(0));
}

#[test]
fn a_reader_who_walks_away_stops_reading() {
    let (mut s, id, mut rx) = with_player("lectern_away", "lectern");
    hold(&mut s, id, quill(&["a", "b"]));
    click(&mut s, id, B);
    click(&mut s, id, B);
    let window = lectern_screens(&drain(&mut rx))[0].0;
    s.check_screens();
    assert!(closed(&drain(&mut rx)).is_empty());
    s.players.get_mut(&id).unwrap().snap.pos.x = 20.5;
    s.check_screens();
    assert_eq!(closed(&drain(&mut rx)), [window]);
    assert!(!s.lectern_button(id, window, 2));
    // Closing the screen forgets it too.
    s.players.get_mut(&id).unwrap().snap.pos.x = 0.5;
    click(&mut s, id, B);
    let window = lectern_screens(&drain(&mut rx))[0].0;
    s.close_screen(id, false);
    assert!(!s.lectern_button(id, window, 2));
}

#[test]
fn a_lectern_that_goes_drops_its_book() {
    // Broken by a player.
    let (mut s, id, mut rx) = with_player("lectern_break", "lectern");
    hold(&mut s, id, quill(&["a"]));
    click(&mut s, id, B);
    click(&mut s, id, B);
    let window = lectern_screens(&drain(&mut rx))[0].0;
    s.destroy_block(id, B[0], B[1], B[2]);
    assert_eq!(items_on_ground(&s), [("lectern", 1), ("writable_book", 1)]);
    assert_eq!(closed(&drain(&mut rx)), [window], "the screen closes with the lectern");
    // Removed by the game (an explosion, a piston): the book drops too.
    let (mut s, id, _rx) = with_player("lectern_remove", "lectern");
    hold(&mut s, id, quill(&["a"]));
    click(&mut s, id, B);
    s.release_idle_containers();
    s.containers.remove(&B);
    s.remove_block(B, false);
    assert_eq!(items_on_ground(&s), [("writable_book", 1)]);
    // Replaced by a command: nothing drops.
    let (mut s, id, _rx) = with_player("lectern_replace", "lectern");
    hold(&mut s, id, quill(&["a"]));
    click(&mut s, id, B);
    s.command_setblock(B, "stone");
    assert_eq!(items_on_ground(&s), []);
    assert!(!s.containers.contains_key(&B));
}

#[test]
fn bedrock_reads_the_lectern_from_its_block_actor() {
    let (mut s, id, mut rx) = with_player("lectern_bedrock", "lectern");
    s.players.get_mut(&id).unwrap().snap.edition = crate::game::Edition::Bedrock;
    hold(&mut s, id, quill(&["a", "b", "c", "d"]));
    click(&mut s, id, B);
    let actor = |s: &Sim| crate::world::encode::bedrock_block_actor(B[0], B[1], B[2], s.bs(B), Some(&saved(s, B))).unwrap();
    let a = actor(&s);
    assert_eq!(a.str("id"), Some("Lectern"));
    assert_eq!((a.int("hasBook"), a.int("page"), a.int("totalPages")), (Some(1), Some(0), Some(4)));
    let book = a.compound("book").unwrap();
    assert_eq!(book.str("Name"), Some("minecraft:writable_book"));
    assert_eq!(book.compound("tag").and_then(|t| t.list("pages")).map(|p| p.len()), Some(4));
    assert!(crate::game::blockfx::in_bedrock_chunk(&a));
    // A click opens the book on the client: no Java screen, but the actor goes out.
    drain(&mut rx);
    click(&mut s, id, B);
    let evs = drain(&mut rx);
    assert!(lectern_screens(&evs).is_empty());
    // The client turns two pages at a time and says where it is.
    s.lectern_page_bedrock(id, B, 2);
    assert_eq!(saved(&s, B).int("Page"), Some(2));
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=true,powered=true]");
    s.send_block_changes();
    let sent = drain(&mut rx).iter().any(|e| matches!(&**e, Event::Fx(Fx::BlockActor { pos, data, .. }) if *pos == B && data.int("Page") == Some(2)));
    assert!(sent, "the turned page goes out with the block");
    assert_eq!(actor(&s).int("page"), Some(2));
    // An odd Java page shows as the pair of pages it is on.
    s.lectern_set_page(B, 3);
    assert_eq!(actor(&s).int("page"), Some(2));
    // A punch takes the book off.
    s.dig(id, crate::game::Dig::Start, B[0], B[1], B[2]);
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=false,powered=false]");
    assert_eq!(items_on_ground(&s), [("writable_book", 1)]);
    let a = actor(&s);
    assert_eq!((a.int("hasBook"), a.get("book").is_some()), (Some(0), false));
    // A Java player's punch leaves it where it is.
    let (mut s, id, _rx) = with_player("lectern_java_punch", "lectern");
    hold(&mut s, id, quill(&["a"]));
    click(&mut s, id, B);
    s.dig(id, crate::game::Dig::Start, B[0], B[1], B[2]);
    assert_eq!(block(&s, B), "lectern[facing=north,has_book=true,powered=false]");
}

#[test]
fn a_lectern_placed_from_an_item_with_a_book_shows_it() {
    let (mut s, id, _rx) = with_player("lectern_item", "stone");
    let mut be = Compound::new();
    be.insert("id", Tag::String("minecraft:lectern".into()));
    be.insert("Book", Tag::Compound(quill(&["a", "b"]).to_nbt()));
    be.insert("Page", Tag::Int(1));
    let mut item = stack("lectern", 1);
    item.set_component("block_entity_data", Tag::Compound(be));
    // Only a creative operator's item data counts.
    hold(&mut s, id, item.clone());
    click(&mut s, id, B);
    assert_eq!(block(&s, [0, -59, 0]), "lectern[facing=north,has_book=false,powered=false]");
    s.command_setblock([0, -59, 0], "air");
    s.players.get_mut(&id).unwrap().gamemode = 1;
    let name = s.players[&id].snap.name.to_string();
    s.console_command(&format!("op {name}"), false);
    hold(&mut s, id, item);
    click(&mut s, id, B);
    assert_eq!(block(&s, [0, -59, 0]), "lectern[facing=north,has_book=true,powered=false]");
    assert_eq!(analog(&mut s, [0, -59, 0]), 15, "the second of two pages");
}

#[test]
fn a_book_typed_in_a_command_is_saved_like_vanilla_saves_it() {
    let (mut s, id, _rx) = with_player("book_command", "stone");
    let name = s.players[&id].snap.name.to_string();
    s.console_command(&format!("item replace entity {name} weapon.mainhand with writable_book[writable_book_content={{pages:[\"one\",{{raw:\"two\"}}]}}]"), false);
    let book = s.players[&id].inv.held().clone();
    let content = book.component("writable_book_content").cloned().unwrap();
    assert_eq!(crate::command::snbt::to_snbt(&content), r#"{pages:[{raw:"one"},{raw:"two"}]}"#);
    assert_eq!(pages(&s, id), ["one", "two"]);
    s.console_command(&format!("item replace entity {name} weapon.mainhand with written_book[written_book_content={{title:\"T\",author:\"A\",pages:[\"p\"]}}]"), false);
    let book = s.players[&id].inv.held().clone();
    let content = book.component("written_book_content").and_then(Tag::as_compound).cloned().unwrap();
    assert_eq!(content.get("title").and_then(Tag::as_compound).and_then(|t| t.str("raw")), Some("T"));
    assert_eq!(pages(&s, id), ["p"]);
}

/// `LecternBlockEntity.loadAdditional`: a book that comes with `/setblock` has its scores and
/// names filled in, and pages that cannot be read left out.
#[test]
fn a_typed_book_is_filled_in_on_the_lectern() {
    let (mut s, _id, _rx) = with_player("lectern_typed", "stone");
    s.console_command("scoreboard objectives add o dummy", false);
    s.console_command("scoreboard players set me o 7", false);
    let book = r#"{id:"written_book",components:{written_book_content:{title:"t",author:"a",pages:[{score:{name:me,objective:o}},{selector:"@e[limit=0]"},"b"]}}}"#;
    s.console_command(&format!("setblock {} {} {} lectern{{Book:{book},Page:9}}", B[0], B[1], B[2]), false);
    let c = saved(&s, B);
    assert_eq!(c.int("Page"), Some(1));
    assert_eq!(
        crate::command::snbt::to_snbt(c.get("Book").unwrap()),
        r#"{components:{"minecraft:written_book_content":{author:"a",pages:[{raw:"7"},{raw:"b"}],resolved:1b,title:{raw:"t"}}},count:1,id:"minecraft:written_book"}"#
    );
}
