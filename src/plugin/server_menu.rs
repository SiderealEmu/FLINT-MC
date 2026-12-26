//! The server's menu (`set-menu-entry`, API 0.119): one place where players find what all plugins
//! have for them. `/menu` opens it on both editions; Java has it on the pause screen and under the
//! key for quick actions too (src/java/conn/server_menu.rs), Bedrock in the game's settings.

use super::MenuEntry;
use super::languages::{self, Texts};
use super::pictured::Picture;
use crate::game::form::{Field, Form};
use std::hash::Hasher;
use std::sync::Arc;

/// So many entries one plugin has at most.
const MOST: usize = 16;
const LONGEST_TITLE: usize = 64;
const LONGEST_ABOUT: usize = 256;

/// What the menu is called.
pub const TITLE: &str = "Server menu";

struct Entry {
    plugin: String,
    id: String,
    title: String,
    about: String,
    picture: Option<Picture>,
    permission: Option<String>,
    /// The texts of its plugin.
    texts: Arc<Texts>,
}

/// What there is in it, for all players together.
#[derive(Default)]
pub struct ServerMenu {
    entries: Vec<Entry>,
    /// Players are to be told anew.
    changed: bool,
}

/// One entry as a player reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// Its plugin and what that calls it: `bank:shop`.
    pub key: String,
    pub title: String,
    pub about: String,
    pub picture: Option<Picture>,
}

/// The menu one player has.
pub type Menu = Arc<[Shown]>;

impl ServerMenu {
    pub fn any(&self) -> bool {
        !self.entries.is_empty()
    }

    /// Whether players are to be told anew, once.
    pub fn changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn set(&mut self, plugin: &str, e: MenuEntry, texts: Arc<Texts>) -> Result<(), String> {
        let good = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.');
        if e.id.is_empty() || e.id.len() > 64 || !e.id.chars().all(good) {
            return Err(format!("\"{}\" cannot name a menu entry: 1 to 64 of a-z, 0-9, _, - and .", e.id));
        }
        if e.title.trim().is_empty() {
            return Err(format!("the menu entry {} needs a title", e.id));
        }
        for (what, text, most) in [("title", &e.title, LONGEST_TITLE), ("about", &e.about, LONGEST_ABOUT)] {
            if text.chars().count() > most || text.contains('\n') {
                return Err(format!("the {what} of the menu entry {} is one line of up to {most} characters", e.id));
            }
        }
        let picture = e.picture.map(Picture::from);
        if let Some(p) = &picture {
            p.check()?;
        }
        let entry = Entry { plugin: plugin.into(), id: e.id, title: e.title, about: e.about, picture, permission: e.permission, texts };
        match self.entries.iter_mut().find(|o| o.plugin == plugin && o.id == entry.id) {
            Some(old) => *old = entry,
            None => {
                if self.entries.iter().filter(|o| o.plugin == plugin).count() >= MOST {
                    return Err(format!("a plugin has at most {MOST} entries in the server's menu"));
                }
                // (By plugin, however they started; those of one as it added them.)
                let at = self.entries.partition_point(|o| o.plugin.as_str() <= plugin);
                self.entries.insert(at, entry);
            }
        }
        self.changed = true;
        Ok(())
    }

    pub fn remove(&mut self, plugin: &str, id: &str) -> bool {
        self.retain(|e| e.plugin != plugin || e.id != id)
    }

    /// A plugin has stopped.
    pub fn forget(&mut self, plugin: &str) {
        self.retain(|e| e.plugin != plugin);
    }

    pub fn clear(&mut self) {
        self.retain(|_| false);
    }

    /// Whether anything went.
    fn retain(&mut self, stays: impl Fn(&Entry) -> bool) -> bool {
        let had = self.entries.len();
        self.entries.retain(stays);
        self.changed |= self.entries.len() < had;
        self.entries.len() < had
    }

    /// What a player finds who reads this language and has these permissions.
    pub fn shown(&self, language: &str, may: impl Fn(&str) -> bool) -> Menu {
        let entries = self.entries.iter().filter(|e| e.permission.as_deref().is_none_or(&may));
        entries
            .map(|e| {
                let read = |t: &str| languages::text(&e.texts, language, t).unwrap_or(t).replace('\n', " ");
                Shown { key: format!("{}:{}", e.plugin, e.id), title: read(&e.title), about: read(&e.about), picture: e.picture.clone() }
            })
            .collect()
    }
}

/// The menu as a form with buttons. `close`: the words of one more button, for a menu of one entry
/// (a form with a single button counts as answered with it when it is closed).
pub fn form(menu: &[Shown], close: String) -> Form {
    let words = |s: &Shown| if s.about.is_empty() { s.title.clone() } else { format!("{}\n{}", s.title, s.about) };
    let mut buttons: Vec<String> = menu.iter().map(words).collect();
    if buttons.len() == 1 {
        buttons.push(close);
    }
    Form::Buttons { title: TITLE.into(), body: String::new(), buttons, pictures: menu.iter().map(|s| s.picture.clone()).collect() }
}

/// The menu as a page of Bedrock's settings, which can hold no buttons: what there is, and a list
/// to pick one from.
pub fn page(menu: &[Shown]) -> Form {
    let line = |s: &Shown| if s.about.is_empty() { s.title.clone() } else { format!("{}§r: {}", s.title, s.about) };
    let lines: Vec<String> = menu.iter().map(line).collect();
    let options = ["-".to_string()].into_iter().chain(menu.iter().map(|s| s.title.clone())).collect();
    let fields = vec![Field::Label(lines.join("§r\n")), Field::Dropdown { label: "Open".into(), options, initial: 0 }];
    Form::Input { title: TITLE.into(), fields, submit: "Open".into() }
}

/// A number for what a menu says: the same for the same menu, in a newer Flint too.
pub fn print(menu: &[Shown]) -> u64 {
    let mut h = rustc_hash::FxHasher::default();
    for s in menu {
        let picture = match &s.picture {
            None => ["", ""],
            Some(Picture::Item(id)) => ["item", id],
            Some(Picture::Icon(id)) => ["icon", id],
            Some(Picture::Look(path)) => ["look", path],
        };
        for t in [&*s.key, &s.title, &s.about, picture[0], picture[1]] {
            h.write(t.as_bytes());
            h.write_u8(0xff);
        }
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, title: &str, permission: Option<&str>) -> MenuEntry {
        MenuEntry { id: id.into(), title: title.into(), about: String::new(), picture: None, permission: permission.map(String::from) }
    }

    #[test]
    fn each_player_finds_what_is_for_them() {
        let german = [("menu.shop".to_string(), "Laden".to_string())].into_iter().collect();
        let english = [("menu.shop".to_string(), "Shop".to_string())].into_iter().collect();
        let texts: Arc<Texts> = Arc::new([("de_de".to_string(), german), ("en_us".to_string(), english)].into_iter().collect());
        let mut m = ServerMenu::default();
        assert!(!m.any() && !m.changed());
        m.set("warps", entry("list", "Warps", None), Arc::default()).unwrap();
        m.set("bank", entry("shop", "menu.shop", None), texts.clone()).unwrap();
        m.set("bank", entry("vault", "Vault", Some("bank.vault")), texts.clone()).unwrap();
        assert!(m.changed() && !m.changed());
        let titles = |menu: Menu| menu.iter().map(|s| format!("{}={}", s.key, s.title)).collect::<Vec<_>>();
        assert_eq!(titles(m.shown("de_at", |_| false)), ["bank:shop=Laden", "warps:list=Warps"]);
        assert_eq!(titles(m.shown("fr_fr", |p| p == "bank.vault")), ["bank:shop=Shop", "bank:vault=Vault", "warps:list=Warps"]);

        // One takes the place of the other with its name, and stays where that was.
        let before = print(&m.shown("en_us", |_| true));
        m.set("bank", entry("shop", "Market", None), texts).unwrap();
        assert_eq!(titles(m.shown("en_us", |_| true)), ["bank:shop=Market", "bank:vault=Vault", "warps:list=Warps"]);
        assert_ne!(before, print(&m.shown("en_us", |_| true)));

        assert!(m.changed() && !m.remove("warps", "shop") && !m.changed());
        assert!(m.remove("bank", "shop") && m.changed());
        m.forget("bank");
        assert_eq!(titles(m.shown("en_us", |_| true)), ["warps:list=Warps"]);
    }

    #[test]
    fn what_cannot_be_an_entry_is_told() {
        let mut m = ServerMenu::default();
        let mut wrong = |e: MenuEntry| m.set("bank", e, Arc::default()).unwrap_err();
        assert!(wrong(entry("Shop", "Shop", None)).contains("cannot name a menu entry"));
        assert!(wrong(entry("shop", " ", None)).contains("needs a title"));
        assert!(wrong(entry("shop", &"x".repeat(65), None)).contains("up to 64 characters"));
        assert!(wrong(MenuEntry { about: "two\nlines".into(), ..entry("shop", "Shop", None) }).contains("one line"));
        let no_item = MenuEntry { picture: Some(super::super::ButtonPicture::Item("minecraft:nothing".into())), ..entry("shop", "Shop", None) };
        assert!(wrong(no_item).contains("no such item"));
        for i in 0..MOST {
            m.set("bank", entry(&format!("e{i}"), "Shop", None), Arc::default()).unwrap();
        }
        assert!(m.set("bank", entry("more", "Shop", None), Arc::default()).unwrap_err().contains("at most 16"));
        m.set("bank", entry("e3", "Changed", None), Arc::default()).unwrap();
        m.set("warps", entry("more", "Warps", None), Arc::default()).unwrap();
    }

    /// Closing a menu of one entry does not pick it.
    #[test]
    fn a_menu_of_one_entry_can_be_closed() {
        let mut m = ServerMenu::default();
        m.set("bank", entry("shop", "Shop", None), Arc::default()).unwrap();
        let form = form(&m.shown("en_us", |_| true), "Done".into());
        assert_eq!(form.closed(), crate::game::form::Answer::Closed);
        let Form::Buttons { buttons, .. } = &form else { panic!() };
        assert_eq!(buttons, &["Shop", "Done"]);
    }
}
