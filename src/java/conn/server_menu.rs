//! The server's menu (`set-menu-entry`) in a Java game's own screens: a button on the pause screen
//! and the key for quick actions (G), since 1.21.6.
//!
//! The game takes what it shows there from its registry of dialogs, by tags. Entries of a
//! registry are told once, before a player plays; tags can be told again at any time. So a client
//! gets two dialogs, and the tags say which of them counts: the menu as it was when the player
//! joined, or one that asks the server for the menu as it is now.

use super::*;
use crate::game::form;
use crate::nbt::{Compound, Tag};
use crate::plugin::server_menu::{self, Menu, Shown};
use std::sync::atomic::Ordering;
use std::time::Instant;

const DIALOG: &str = "minecraft:dialog";
/// The tags whose dialogs the pause screen and the key for quick actions show.
const PLACES: [&str; 2] = ["minecraft:pause_screen_additions", "minecraft:quick_actions"];
/// The custom click its buttons send.
const CLICK: &str = "flint:menu";
/// Clicks that follow each other this fast are no player's.
const APART: Duration = Duration::from_millis(100);

/// What a client has of the menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
enum Has {
    /// Its registry knows of no menu.
    #[default]
    Unknown,
    Nothing,
    /// As it was when the player joined.
    First,
    /// What asks for the menu as it is now.
    Newer,
}

#[derive(Clone, Copy, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Told {
    has: Has,
    /// What the menu said that the client was told first (`server_menu::print`).
    first: Option<u64>,
    /// The server has links of its own to show.
    links: bool,
    #[serde(skip)]
    clicked: Option<Instant>,
}

/// A button that tells the server which entry was picked, or that the menu is wanted.
fn button(label: Tag, about: &str, key: Option<&str>) -> Tag {
    let mut action = vec![("type", form::text("minecraft:custom")), ("id", form::text(CLICK))];
    action.extend(key.map(|k| ("payload", form::compound(vec![("entry", form::text(k))]))));
    let mut b = vec![("label", label), ("width", Tag::Int(200)), ("action", form::compound(action))];
    if !about.is_empty() {
        b.push(("tooltip", form::text(about)));
    }
    form::compound(b)
}

fn dialog(buttons: Vec<Tag>, lines: &[&str]) -> Tag {
    let mut d = Compound::new();
    d.insert("type", form::text("minecraft:multi_action"));
    d.insert("title", form::text(server_menu::TITLE));
    d.insert("external_title", form::text(&format!("{}...", server_menu::TITLE)));
    if !lines.is_empty() {
        d.insert("body", form::body(lines));
    }
    d.insert("actions", Tag::List(10, buttons));
    d.insert("columns", Tag::Int(1));
    // (Without an action it only leads back to the screen before.)
    d.insert("exit_action", form::compound(vec![("label", form::compound(vec![("translate", form::text("gui.back"))]))]));
    d.insert("can_close_with_escape", Tag::Byte(1));
    d.insert("pause", Tag::Byte(0));
    d.insert("after_action", form::text("close"));
    Tag::Compound(d)
}

fn whole(menu: &[Shown]) -> Tag {
    dialog(menu.iter().map(|s| button(form::pictured(&s.title, Some(&s.picture)), &s.about, Some(&s.key))).collect(), &[])
}

fn newer() -> Tag {
    dialog(vec![button(form::text("Open"), "", None)], &["There is something new in the server's menu."])
}

/// The two dialogs for the client's registry, which they come last in: `registry_data`.
fn entries(menu: &[Shown], b: &mut Vec<u8>) {
    b.str(DIALOG);
    let list = [Some(("flint:menu_now", newer())), (!menu.is_empty()).then(|| ("flint:menu", whole(menu)))];
    b.var(list.iter().flatten().count() as i32);
    for (name, dialog) in list.iter().flatten() {
        b.str(name);
        b.bool(true);
        crate::nbt::write_network(dialog, b);
    }
}

/// The tags of dialogs (`update_tags`): those there are, and in both places what `has` says. The
/// pause screen shows the server's links only where nothing is added, so they are added too.
fn tags(all: &[u8], has: Has, links: bool, b: &mut Vec<u8>) -> crate::net::buf::DResult<()> {
    let mut r = Reader::new(all);
    let mut tags: Vec<(String, Vec<i32>)> = Vec::new();
    for _ in 0..r.var()? {
        let ours = r.str(32767)? == DIALOG;
        for _ in 0..r.var()? {
            let name = r.str(32767)?.to_string();
            let list = (0..r.var()?).map(|_| r.var()).collect::<Result<Vec<_>, _>>()?;
            if ours {
                tags.push((name, list));
            }
        }
    }
    let known = data::java_registry(DIALOG);
    let own = match has {
        Has::Unknown | Has::Nothing => None,
        Has::Newer => Some(known.len() as i32),
        Has::First => Some(known.len() as i32 + 1),
    };
    if let Some(own) = own {
        for (i, place) in PLACES.iter().enumerate() {
            let at = tags.iter().position(|(n, _)| n == place).unwrap_or_else(|| {
                tags.push((place.to_string(), Vec::new()));
                tags.len() - 1
            });
            let list = &mut tags[at].1;
            let server_links = known.iter().position(|&n| n == "server_links").map(|n| n as i32);
            list.extend(server_links.filter(|n| i == 0 && links && !list.contains(n)));
            list.push(own);
        }
    }
    b.var(1);
    b.str(DIALOG);
    b.var(tags.len() as i32);
    for (name, list) in &tags {
        b.str(name);
        b.var(list.len() as i32);
        list.iter().for_each(|&n| b.var(n));
    }
    Ok(())
}

/// Whether there may be something in it for anybody.
pub(super) fn is_any(game: &GameHandle) -> bool {
    game.control.plugins.load(Ordering::Relaxed) && game.control.menu.load(Ordering::Relaxed)
}

/// Ask the game what the menu has for somebody who is joining. None: there is nothing in it for
/// anybody.
pub(super) fn ask(game: &GameHandle, uuid: Uuid, name: &str, locale: &str) -> Option<tokio::sync::oneshot::Receiver<Menu>> {
    if !game.control.menu.load(Ordering::Relaxed) {
        return None;
    }
    let (reply, asked) = tokio::sync::oneshot::channel();
    game.send(ToGame::MenuFor { uuid, name: name.into(), language: crate::vanilla::languages::named(locale), reply });
    Some(asked)
}

/// Tell a client that is being configured, after its registries and tags.
pub(super) fn configure(c: &mut Conn, menu: &Menu, links: bool) -> Told {
    let has = if menu.is_empty() { Has::Nothing } else { Has::First };
    c.send(cb::CFG_REGISTRY_DATA, |b| entries(menu, b));
    if has == Has::First {
        let mut body = Vec::new();
        if tags(&data::java_tags_or_vanilla(), has, links, &mut body).is_ok() {
            c.send(cb::CFG_UPDATE_TAGS, |b| b.bytes(&body));
        }
    }
    Told { has, first: (!menu.is_empty()).then(|| server_menu::print(menu)), links, clicked: None }
}

impl Play {
    /// What the player finds in it by now.
    pub(super) fn server_menu(&mut self, menu: &Menu) {
        let has = match self.menu.has {
            Has::Unknown => return,
            _ if menu.is_empty() => Has::Nothing,
            _ if self.menu.first == Some(server_menu::print(menu)) => Has::First,
            _ => Has::Newer,
        };
        if std::mem::replace(&mut self.menu.has, has) != has {
            self.menu_tags(has);
        }
    }

    /// The client was told all tags anew, as the data packs have them.
    pub(super) fn menu_tags_again(&mut self) {
        if matches!(self.menu.has, Has::First | Has::Newer) {
            self.menu_tags(self.menu.has);
        }
    }

    fn menu_tags(&mut self, has: Has) {
        let mut body = Vec::new();
        if tags(&data::java_tags_or_vanilla(), has, self.menu.links, &mut body).is_ok() {
            self.c.send(cb::UPDATE_TAGS, |b| b.bytes(&body));
        }
    }

    /// A button of one of the two was clicked.
    pub(super) fn menu_clicked(&mut self, payload: Option<&Tag>) {
        let now = Instant::now();
        if self.menu.clicked.replace(now).is_some_and(|before| now - before < APART) {
            return;
        }
        let entry = match payload {
            Some(Tag::Compound(c)) => match c.get("entry") {
                Some(Tag::String(s)) => Some(s.clone()),
                _ => None,
            },
            _ => None,
        };
        // Back into the game from the pause screen, unless the plugin shows something then.
        self.c.send(cb::CONTAINER_CLOSE, |b| b.var(0));
        self.game.send(ToGame::MenuPick { id: self.id, entry });
    }
}

/// Whether a custom click is one of the menu's.
pub(super) fn clicks(id: &str) -> bool {
    id == CLICK
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(body: &[u8]) -> Vec<(String, Vec<i32>)> {
        let mut r = Reader::new(body);
        assert_eq!((r.var().unwrap(), r.str(99).unwrap()), (1, DIALOG));
        let l = (0..r.var().unwrap()).map(|_| (r.str(99).unwrap().to_string(), (0..r.var().unwrap()).map(|_| r.var().unwrap()).collect())).collect();
        assert_eq!(r.remaining(), 0);
        l
    }

    /// The menu is in both places, beside what is there already, and gone again without it.
    #[test]
    fn tags_say_which_dialog_counts() {
        let known = data::java_registry(DIALOG);
        let links = known.iter().position(|&n| n == "server_links").unwrap() as i32;
        let n = known.len() as i32;
        let all = data::java_tags_or_vanilla();
        let told = |has, with_links| {
            let mut b = Vec::new();
            tags(&all, has, with_links, &mut b).unwrap();
            read(&b)
        };
        let nothing = told(Has::Nothing, true);
        let of = |l: &[(String, Vec<i32>)], place: &str| l.iter().find(|(p, _)| p == place).map(|(_, l)| l.clone()).unwrap_or_default();
        for place in PLACES {
            let before = of(&nothing, place);
            assert!(!before.contains(&n));
            assert_eq!(of(&told(Has::First, false), place), [before.clone(), vec![n + 1]].concat());
            assert_eq!(of(&told(Has::Newer, false), place), [before, vec![n]].concat());
        }
        assert!(of(&told(Has::First, true), PLACES[0]).contains(&links));
        assert!(!of(&told(Has::First, true), PLACES[1]).contains(&links));
    }
}
