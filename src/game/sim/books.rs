//! Books (vanilla `ServerGamePacketListenerImpl.handleEditBook`, `WritableBookItem`,
//! `WrittenBookItem` and `WrittenBookContent`). A book and quill keeps its pages in the
//! `writable_book_content` component; signing turns it into a written book whose
//! `written_book_content` holds the title, the author, the generation and the pages as text.
//! Java sends all pages at once when its editor closes; Bedrock sends each change (a page
//! replaced, added, deleted, two swapped, the signing) as it happens.

use super::commands::Source;
use super::textfilter::Writing;
use super::*;
use crate::game::blockfx::components::{BOOK_PAGES, PAGE_CHARS, TITLE_CHARS, book_pages, filterable, filterable_tag};
use crate::game::blockfx::{BookEdit, Fx};
use crate::nbt::{Compound, Tag};
use crate::textfilter::Mask;

/// Pages a Bedrock book and quill can have.
const BEDROCK_PAGES: usize = 50;
/// The longest text of a page once selectors and scores are filled in, as JSON.
const RESOLVED_PAGE: usize = 32767;

/// Vanilla counts a string's length in UTF-16 units.
fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Whether a stack has a component, its item's own ones included: a fresh book and quill
/// has (empty) writable content without saying so.
fn has_writable(s: &ItemStack) -> bool {
    if s.is_empty() {
        return false;
    }
    if s.component("writable_book_content").is_some() {
        return true;
    }
    s.info().name == "writable_book" && !s.components.as_ref().is_some_and(|c| c.get("!minecraft:writable_book_content").is_some())
}

/// The pages of a book and quill as the player typed them.
pub(super) fn writable_pages(s: &ItemStack) -> Vec<String> {
    let Some(content) = s.component("writable_book_content") else { return Vec::new() };
    book_pages(content).iter().map(|p| filterable(p).0.as_str().unwrap_or("").to_string()).collect()
}

fn writable_content(pages: Vec<Tag>) -> Tag {
    let mut c = Compound::new();
    if !pages.is_empty() {
        c.insert("pages", Tag::List(10, pages));
    }
    Tag::Compound(c)
}

/// The book and quill with these pages.
fn with_pages(mut book: ItemStack, pages: Vec<Tag>) -> ItemStack {
    book.set_component("writable_book_content", writable_content(pages));
    // (None in a fresh book are nothing special.)
    ItemStack::with_patch(book.id, book.count, book.components.map(|c| *c))
}

/// `filterableFromOutgoing`: a text and what the chat filter left of it. Who has text filtering
/// on writes the filtered text for everybody.
fn written(text: String, mask: Option<&Mask>, filter: bool) -> Tag {
    match mask {
        Some(m) if filter => filterable_tag(Tag::String(m.or_empty(&text)), None),
        Some(m) if !m.is_pass() => {
            let hidden = m.or_empty(&text);
            filterable_tag(Tag::String(text), Some(Tag::String(hidden)))
        }
        _ => filterable_tag(Tag::String(text), None),
    }
}

/// `LecternBlockEntity.getPageCount`: a written book's pages, else a book and quill's.
pub(super) fn page_count(book: &ItemStack) -> i32 {
    let content = book.component("written_book_content").or_else(|| book.component("writable_book_content"));
    content.map_or(0, |c| book_pages(c).len() as i32)
}

/// `LecternBlockEntity.hasBook`: the stack is a book with pages to show, a fresh book and
/// quill too.
pub(super) fn is_readable(book: &ItemStack) -> bool {
    has_writable(book) || book.component("written_book_content").is_some()
}

/// The length of a text component written as JSON, near enough to tell a page that grew
/// out of bounds (`WrittenBookContent.isPageTooLarge`).
fn json_len(t: &Tag) -> usize {
    match t {
        Tag::String(s) => s.len() + 2,
        Tag::Compound(c) => 2 + c.0.iter().map(|(k, v)| k.len() + 4 + json_len(v)).sum::<usize>(),
        Tag::List(_, l) => 2 + l.iter().map(|v| json_len(v) + 1).sum::<usize>(),
        _ => 8,
    }
}

impl Sim {
    /// Java `edit_book`: the book and quill in a hotbar slot or the off hand gets these
    /// pages (`updateBookContents`), or is signed with a title (`signBook`).
    pub(super) fn book_edit(&mut self, id: i32, slot: i32, pages: Vec<String>, title: Option<String>) {
        let slot = match slot {
            0..=8 => slot as usize,
            40 => inventory::OFFHAND,
            _ => return,
        };
        if pages.len() > BOOK_PAGES || pages.iter().any(|p| utf16_len(p) > PAGE_CHARS) || title.as_ref().is_some_and(|t| utf16_len(t) > TITLE_CHARS) {
            return;
        }
        if let Some(Writing::Book { pages, title, .. }) = self.hold_writing(id, Writing::Book { slot, pages, title }) {
            self.book_written(id, slot, pages, title, &[]);
        }
    }

    /// The pages (and the title) are there, with what the chat filter takes out of the title
    /// and each page (no masks without a filter).
    pub(super) fn book_written(&mut self, id: i32, slot: usize, pages: Vec<String>, title: Option<String>, masks: &[Mask]) {
        // A plugin may refuse the signing (`on-book-sign`): the book stays as it was.
        if let Some(t) = &title
            && self.players.get(&id).is_some_and(|p| has_writable(&p.inv.slots[slot]))
            && !self.plugin_book_sign(id, t, &pages)
        {
            if let Some(p) = self.players.get_mut(&id) {
                p.inv.dirty |= 1u64 << slot;
            }
            return;
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let stack = p.inv.slots[slot].clone();
        if !has_writable(&stack) {
            return;
        }
        let (name, filter) = (p.snap.name.to_string(), p.text_filter);
        let (of_title, of_pages) = masks.split_at(masks.len().min(title.is_some() as usize));
        let pages = pages.into_iter().enumerate().map(|(i, text)| written(text, of_pages.get(i), filter)).collect();
        let new = match title {
            None => with_pages(stack, pages),
            Some(title) => sign(stack, written(title, of_title.first(), filter), &name, pages),
        };
        p.inv.set(slot, new);
    }

    /// Bedrock `BookEdit`: one change to the book and quill in an inventory slot.
    pub(super) fn book_edit_bedrock(&mut self, id: i32, slot: i32, edit: BookEdit) {
        let Ok(slot @ 0..inventory::MAIN_END) = usize::try_from(slot) else { return };
        if let Some(Writing::BedrockBook { edit, .. }) = self.hold_writing(id, Writing::BedrockBook { slot, edit }) {
            self.book_written_bedrock(id, slot, edit, &[]);
        }
    }

    /// The change with what the chat filter takes out of its text.
    pub(super) fn book_written_bedrock(&mut self, id: i32, slot: usize, edit: BookEdit, masks: &[Mask]) {
        // A plugin may refuse the signing (`on-book-sign`): the book stays as it was.
        if let BookEdit::Sign { title } = &edit {
            let pages = self.players.get(&id).filter(|p| has_writable(&p.inv.slots[slot])).map(|p| writable_pages(&p.inv.slots[slot]));
            if let Some(pages) = pages
                && !self.plugin_book_sign(id, title, &pages)
            {
                if let Some(p) = self.players.get_mut(&id) {
                    p.inv.dirty |= 1u64 << slot;
                }
                return;
            }
        }
        let Some(p) = self.players.get_mut(&id) else { return };
        let stack = p.inv.slots[slot].clone();
        if !has_writable(&stack) {
            return;
        }
        let blank = || filterable_tag(Tag::String(String::new()), None);
        let mut pages: Vec<Tag> = stack.component("writable_book_content").map_or(&[][..], book_pages).iter().map(|p| filterable(p)).map(|(raw, f)| filterable_tag(raw.clone(), f.cloned())).collect();
        let at = |n: i32| usize::try_from(n).ok().filter(|&n| n < BEDROCK_PAGES);
        let new = match edit {
            BookEdit::Replace { page, text } => {
                let Some(n) = at(page) else { return };
                if pages.len() <= n {
                    pages.resize(n + 1, blank());
                }
                pages[n] = written(text, masks.first(), false);
                None
            }
            BookEdit::Add { page, text } => {
                let Some(n) = at(page).filter(|&n| n <= pages.len() && pages.len() < BEDROCK_PAGES) else { return };
                pages.insert(n, written(text, masks.first(), false));
                None
            }
            BookEdit::Delete { page } => {
                let Some(n) = at(page).filter(|&n| n < pages.len()) else { return };
                pages.remove(n);
                None
            }
            BookEdit::Swap { a, b } => {
                let (Some(a), Some(b)) = (at(a), at(b)) else { return };
                if pages.len() <= a.max(b) {
                    pages.resize(a.max(b) + 1, blank());
                }
                pages.swap(a, b);
                None
            }
            BookEdit::Sign { title } => Some(sign(stack.clone(), written(title, masks.first(), false), &p.snap.name, std::mem::take(&mut pages))),
        };
        let new = new.unwrap_or_else(|| with_pages(stack, pages));
        p.inv.set(slot, new);
    }

    /// `WrittenBookItem.use` and `WritableBookItem.use`: a Java player opens the written
    /// book in a hand (a book and quill opens on the client alone). True when the item in
    /// that hand is a book.
    pub(super) fn book_use(&mut self, id: i32, hand: u8) -> bool {
        let Some(p) = self.players.get(&id) else { return false };
        let slot = if hand == 0 { p.inv.selected } else { inventory::OFFHAND };
        let stack = p.inv.slots[slot].clone();
        let written = match stack.info().name {
            "writable_book" => false,
            "written_book" => true,
            _ => return false,
        };
        let item = stack.id;
        if written && stack.component("written_book_content").is_some() {
            // `ServerPlayer.openItemGui`: selectors and scores are filled in as the reader.
            let mut book = stack;
            let src = self.player_source(id);
            let changed = self.book_resolve(&mut book, src.as_ref());
            // (Bedrock's books cannot be clicked on.)
            for page in book.component("written_book_content").map(|c| book_pages(c).to_vec()).unwrap_or_default() {
                let page = Arc::new(Text(filterable(&page).0.clone()));
                if crate::game::dialog::can_be_clicked(&page) {
                    self.chat_line(id, &page, false);
                }
            }
            if changed && let Some(p) = self.players.get_mut(&id) {
                p.inv.set(slot, book);
                self.tell_inventory(id);
            }
            if let Some(p) = self.players.get(&id) {
                p.send(Event::Fx(Fx::OpenBook { offhand: hand != 0 }));
            }
        }
        self.award_item_stat(id, crate::game::stats::USED, item, 1);
        self.swing(id);
        true
    }

    /// `WrittenBookContent.resolveForItem`: the first time a written book is opened (or put
    /// on a lectern) the selectors, scores and data in its pages are filled in, once. A page
    /// that would grow too long leaves the book as it was. True when the stack changed.
    pub(super) fn book_resolve(&mut self, book: &mut ItemStack, src: Option<&Source>) -> bool {
        let Some(Tag::Compound(c)) = book.component("written_book_content") else { return false };
        if c.flag("resolved") {
            return false;
        }
        let mut c = c.clone();
        let mut resolve = |t: &Tag| -> Option<Tag> {
            let Some(src) = src else { return Some(t.clone()) };
            match self.resolve_text(&crate::text::Text(t.clone()), src, src.entity, 0) {
                Ok(text) if json_len(&text.0) > RESOLVED_PAGE => None,
                Ok(text) => Some(crate::game::component_format::text(&text.0).val.unwrap_or(text.0)),
                // A page that cannot be resolved stays as written.
                Err(_) => Some(t.clone()),
            }
        };
        let pages: Option<Vec<Tag>> = book_pages(&Tag::Compound(c.clone()))
            .iter()
            .map(|p| {
                let (raw, filtered) = filterable(p);
                let raw = resolve(raw)?;
                let filtered = match filtered {
                    Some(f) => Some(resolve(f)?),
                    None => None,
                };
                Some(filterable_tag(raw, filtered))
            })
            .collect();
        if let Some(pages) = pages {
            if !pages.is_empty() {
                c.insert("pages", Tag::List(10, pages));
            }
        }
        c.insert("resolved", Tag::Byte(1));
        book.set_component("written_book_content", Tag::Compound(c));
        true
    }
}

/// `signBook`: the book and quill becomes a written book that keeps everything else the
/// stack carried. The pages are plain text; the author is the player's name.
fn sign(stack: ItemStack, title: Tag, author: &str, pages: Vec<Tag>) -> ItemStack {
    let mut written = stack;
    written.id = crate::data::items::item_id("written_book").unwrap_or(written.id);
    written.remove_component("writable_book_content");
    if let Some(c) = &mut written.components {
        c.remove("!minecraft:writable_book_content");
    }
    let mut c = Compound::new();
    c.insert("title", title);
    c.insert("author", Tag::String(author.to_string()));
    if !pages.is_empty() {
        c.insert("pages", Tag::List(10, pages));
    }
    c.insert("resolved", Tag::Byte(1));
    written.set_component("written_book_content", Tag::Compound(c));
    // (What a written book has by itself is no longer special.)
    ItemStack::with_patch(written.id, written.count, written.components.map(|c| *c))
}
