//! What the chat filter service (`crate::textfilter`) has a say in: chat, messages in commands,
//! signs and books. Without a service none of this runs. With one, the words wait here for its
//! answer: a player's chat goes out in the order it was said (vanilla's `FutureChain`), signs and
//! books change as their answers come. What the service takes out is hidden from players who have
//! text filtering on, and from everybody else when the writer has.

use super::commands::Source;
use super::*;
use crate::game::blockfx::BookEdit;
use crate::game::chat::Line;
use crate::textfilter::{Mask, Writer};
use std::collections::{BTreeMap, VecDeque};

/// The words that wait for the filter.
#[derive(Default)]
pub(super) struct Held {
    /// How many requests were made.
    tickets: u64,
    /// By the player whose client sent them.
    chat: BTreeMap<i32, VecDeque<Link>>,
    writing: BTreeMap<u64, (i32, Writing)>,
}

struct Link {
    ticket: u64,
    /// The answer, once it is here.
    mask: Option<Mask>,
    said: Said,
}

enum Said {
    /// One message, for everyone (None) or for one player each, and who it is from.
    Lines(Option<i32>, Vec<(Option<i32>, Line)>),
    /// A new chat key: it counts for what is said after it.
    Key(Arc<crate::java::signed::ChatKey>),
}

pub(super) enum Writing {
    Sign { pos: [i32; 3], front: bool, lines: [String; 4] },
    Book { slot: usize, pages: Vec<String>, title: Option<String> },
    BedrockBook { slot: usize, edit: BookEdit },
}

impl Sim {
    /// Whether a player has text filtering on.
    pub(super) fn filters(&self, id: i32) -> bool {
        self.players.get(&id).is_some_and(|p| p.text_filter)
    }

    fn writer(&self, id: i32) -> Option<Writer> {
        self.players.get(&id).map(|p| Writer { uuid: p.snap.uuid, name: p.snap.name.clone() })
    }

    /// The legacy service is told who is on the server.
    pub(super) fn filter_joined(&self, id: i32) {
        if let (Some(f), Some(who)) = (&self.s.text_filter, self.writer(id)) {
            f.joined(who);
        }
    }

    pub(super) fn filter_left(&mut self, id: i32) {
        let Some(f) = &self.s.text_filter else { return };
        self.held.chat.remove(&id);
        self.held.writing.retain(|_, (who, _)| *who != id);
        if let Some(who) = self.writer(id).filter(|_| !self.parking) {
            f.left(who);
        }
    }

    fn ask_filter(&mut self, id: i32, texts: Vec<String>) -> u64 {
        self.held.tickets += 1;
        if let (Some(f), Some(who)) = (&self.s.text_filter, self.writer(id)) {
            f.check(who, self.held.tickets, texts);
        }
        self.held.tickets
    }

    /// Send the lines of one message of a command, each to everyone (None) or to one player.
    pub(super) fn say(&mut self, src: &Source, lines: Vec<(Option<i32>, Line)>) {
        if let (Some(_), Some(typist), Some((_, first))) = (&self.s.text_filter, self.cmd.typist, lines.first()) {
            let from = src.entity.filter(|e| self.players.get(e).is_some());
            // `filterPlainText`: only words a player signed, and only as their own. Bedrock's
            // clients sign nothing, but what their players say is to be checked all the same.
            let bedrock = self.players.get(&typist).is_some_and(|p| p.snap.edition == Edition::Bedrock);
            let own = match &first.player {
                Some(s) => s.signature.is_some() && from.and_then(|f| self.players.get(&f)).is_some_and(|p| p.snap.uuid == s.sender),
                None => bedrock && from == Some(typist),
            };
            if bedrock || first.player.is_some() {
                return self.hold_chat(typist, from, own, lines);
            }
        }
        for (to, line) in lines {
            match to {
                None => self.broadcast_chat(line),
                Some(id) => {
                    if let Some(p) = self.players.get(&id) {
                        p.send(Event::ChatLine(Arc::new(line)));
                    }
                }
            }
        }
    }

    /// Lines wait for the player's earlier ones, and for the filter if it is to be asked.
    pub(super) fn hold_chat(&mut self, typist: i32, from: Option<i32>, ask: bool, lines: Vec<(Option<i32>, Line)>) {
        let words = lines.first().filter(|_| ask).map(|(_, l)| l.words()).filter(|w| !w.is_empty());
        let (ticket, mask) = match words {
            Some(w) => (self.ask_filter(typist, vec![w]), None),
            None => (0, Some(Mask::Pass)),
        };
        self.held.chat.entry(typist).or_default().push_back(Link { ticket, mask, said: Said::Lines(from, lines) });
        self.release(typist);
    }

    /// A player's client announced a new chat key.
    pub(super) fn chat_key(&mut self, id: i32, key: Arc<crate::java::signed::ChatKey>) {
        if let Some(waiting) = self.held.chat.get_mut(&id) {
            waiting.push_back(Link { ticket: 0, mask: Some(Mask::Pass), said: Said::Key(key) });
            return;
        }
        if let Some(p) = self.players.get_mut(&id) {
            p.snap.chat_key = Some(key.clone());
            let uuid = p.snap.uuid;
            self.broadcast(Event::ChatKey { uuid, key });
        }
    }

    /// The filter answered.
    pub(super) fn filtered(&mut self, ticket: u64, masks: Vec<Mask>) {
        if let Some((id, writing)) = self.held.writing.remove(&ticket) {
            self.enter_player(id);
            match writing {
                Writing::Sign { pos, front, lines } => self.sign_written(id, pos, front, lines, &masks),
                Writing::Book { slot, pages, title } => self.book_written(id, slot, pages, title, &masks),
                Writing::BedrockBook { slot, edit } => self.book_written_bedrock(id, slot, edit, &masks),
            }
            return;
        }
        let link = self.held.chat.iter_mut().find_map(|(id, l)| Some((*id, l.iter_mut().find(|l| l.ticket == ticket)?)));
        if let Some((id, link)) = link {
            link.mask = Some(masks.into_iter().next().unwrap_or(Mask::Full));
            self.release(id);
        }
    }

    /// Send what a player said that waits for nothing any more.
    fn release(&mut self, typist: i32) {
        while let Some(list) = self.held.chat.get_mut(&typist) {
            match list.front() {
                Some(Link { mask: None, .. }) => return,
                Some(_) => {}
                None => {
                    self.held.chat.remove(&typist);
                    return;
                }
            }
            let Some(Link { mask, said, .. }) = list.pop_front() else { return };
            match said {
                Said::Lines(from, lines) => self.say_masked(from, lines, mask.unwrap_or_default()),
                Said::Key(key) => {
                    if list.is_empty() {
                        self.held.chat.remove(&typist);
                    }
                    let rest = self.held.chat.remove(&typist);
                    self.chat_key(typist, key);
                    if let Some(rest) = rest {
                        self.held.chat.insert(typist, rest);
                    }
                }
            }
        }
    }

    /// `PlayerList.broadcastChatMessage` with a filter: who should not see everything gets the
    /// filtered words, or nothing at all, which the sender is told.
    fn say_masked(&mut self, from: Option<i32>, lines: Vec<(Option<i32>, Line)>, mask: Mask) {
        let strict = from.is_some_and(|f| self.filters(f));
        let mut kept_back = false;
        for (to, line) in lines {
            if to.is_none() {
                line.log();
            }
            let masked = (!mask.is_pass()).then(|| Arc::new(Event::ChatLine(Arc::new(line.clone().masked(mask.clone())))));
            let whole = Arc::new(Event::ChatLine(Arc::new(line)));
            if to.is_none() {
                self.players.overhear_all(masked.as_ref().unwrap_or(&whole));
            }
            for p in self.players.all().filter(|p| to.is_none_or(|t| t == p.snap.id)) {
                match &masked {
                    Some(_) if from == Some(p.snap.id) || !(strict || p.text_filter) => {}
                    Some(_) if mask == Mask::Full => {
                        kept_back = true;
                        continue;
                    }
                    Some(m) => {
                        let _ = p.tx.send(m.clone());
                        continue;
                    }
                    None => {}
                }
                let _ = p.tx.send(whole.clone());
            }
        }
        if let Some(p) = from.filter(|_| kept_back).and_then(|f| self.players.get(&f)) {
            p.send(Event::Message { text: Arc::new(crate::text::Text::key("chat.filtered_full")), overlay: false });
        }
    }

    /// What is written on a sign or in a book waits for the filter. Gives it back when there is
    /// none.
    pub(super) fn hold_writing(&mut self, id: i32, writing: Writing) -> Option<Writing> {
        if self.s.text_filter.is_none() {
            return Some(writing);
        }
        let texts = match &writing {
            Writing::Sign { lines, .. } => lines.to_vec(),
            Writing::Book { pages, title, .. } => title.iter().chain(pages).cloned().collect(),
            // The changes without words wait too, or they would overtake the others.
            Writing::BedrockBook { edit, .. } => match edit {
                BookEdit::Replace { text, .. } | BookEdit::Add { text, .. } => vec![text.clone()],
                BookEdit::Sign { title } => vec![title.clone()],
                BookEdit::Delete { .. } | BookEdit::Swap { .. } => Vec::new(),
            },
        };
        let ticket = self.ask_filter(id, texts);
        self.held.writing.insert(ticket, (id, writing));
        None
    }
}
