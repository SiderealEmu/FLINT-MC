//! `/plugins menu`: all that `/plugins` does, as forms with buttons, for operators on phones and
//! consoles, where typing is slow. (What the buttons do: `crate::plugin::menu`. The words that do
//! the same: `plugin_care.rs`.)

use super::*;
use crate::game::form::{Field, Form};
use crate::plugin::menu::{Do, Page};
use crate::plugin::powers::{Power, Powers};
use crate::plugin::updates::modrinth::START as MODRINTH;
use crate::plugin::updates::{self, Found, Wish};
use crate::plugin::{Again, AskedBy, Downloads, FormResponse, FormValue, Standing};

/// Whose forms these are, among the plugins' own.
pub(super) const MENU: &str = "flint:plugins";

/// How many plugins stand on one form. (A form has at most 32 buttons, and there are others.)
const PLUGINS: usize = 24;
/// The longest text over the buttons.
const LONG: usize = 4000;

/// A text over buttons, of so many of the lines as fit.
fn body(lines: &[String]) -> String {
    let mut out = String::new();
    let mut left = LONG;
    for l in lines {
        let n = l.chars().count() + 3;
        if n > left {
            out.push_str("\n...");
            break;
        }
        left -= n;
        if !out.is_empty() {
            // (A colour ends with its line.)
            out.push_str("§r\n");
        }
        // (Grey cannot be read over a blurred world.)
        out.push_str(&l.replace("§7", "§o"));
    }
    out
}

fn first_large(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|first| first.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// What the owner can say yes or no to about a plugin: what its file names, or everything if that
/// does not tell.
fn powers_of(p: &Standing) -> Vec<Power> {
    p.wants.map_or_else(|| Power::ALL.to_vec(), |w| w.and(p.done).iter().collect())
}

impl Sim {
    fn menu_page(&mut self, id: i32, form: Form, page: Page) {
        if let Err(why) = form.check() {
            return self.send_to(commands::Origin::Player(id), crate::text::Text::plain(format!("§cThis cannot be shown here: {why}")));
        }
        self.open_form(MENU, id, Arc::new(form));
        self.plugins.screens.menu.insert(id, page);
    }

    fn menu_buttons(&mut self, id: i32, title: String, lines: &[String], buttons: Vec<(String, Do)>) {
        let (buttons, does) = buttons.into_iter().unzip();
        self.menu_page(id, Form::Buttons { title, body: body(lines), buttons, pictures: Vec::new() }, Page::Buttons(does));
    }

    /// Do what a button says. `said`: what there is to tell of what was done before.
    pub(super) fn menu_do(&mut self, id: i32, what: Do, said: Vec<String>) {
        // (Their level may have been taken since they opened it.)
        if self.level_of(id) < 4 || self.plugins.busy() {
            return;
        }
        let by = AskedBy::Player(id);
        match what {
            Do::Close => {}
            Do::List(from) => self.menu_list(id, from, said),
            Do::Show(plugin) => self.menu_show(id, &plugin, said),
            Do::Settings(plugin) => match self.config_open(id, &plugin) {
                Ok(lines) if lines.is_empty() => _ = self.plugins.screens.settings_back.insert(id, plugin),
                Ok(lines) => self.menu_show(id, &plugin, lines),
                Err(why) => self.menu_show(id, &plugin, vec![format!("§c{why}")]),
            },
            Do::Powers(plugin) => self.menu_powers(id, plugin),
            Do::Switch { plugin, on, sure } => {
                let others = self.needed_by(&plugin);
                if !on && !sure && !others.is_empty() {
                    let (one, them) = if others.len() == 1 { ("needs", "it stops too") } else { ("need", "they stop too") };
                    let ask = Form::Confirm {
                        title: format!("Switch {plugin} off?"),
                        body: format!("{} {one} {plugin}: {them}.", others.join(", ")),
                        yes: "Switch it off".into(),
                        no: "Leave it on".into(),
                    };
                    return self.menu_page(id, ask, Page::Sure(Do::Switch { plugin: plugin.clone(), on, sure: true }, Do::Show(plugin)));
                }
                let begun = self.switched(&plugin, on).and_then(|()| self.reload_begun(by, false, Again::Changed));
                self.menu_wait(id, begun.map(|()| format!("Switching {plugin} {}", if on { "on" } else { "off" })), Do::Show(plugin));
            }
            Do::Remove { plugin, sure: false } => {
                let others = self.needed_by(&plugin);
                let stop = if others.is_empty() { String::new() } else { format!(" {} cannot do without it and will stop.", others.join(", ")) };
                let ask = Form::Confirm {
                    title: format!("Remove {plugin}?"),
                    body: format!(
                        "Its file goes out of the plugins folder, and what it added goes out of the game. It is kept: \"/plugins back {plugin}\" undoes that.{stop}"
                    ),
                    yes: "Remove it".into(),
                    no: "Keep it".into(),
                };
                self.menu_page(id, ask, Page::Sure(Do::Remove { plugin: plugin.clone(), sure: true }, Do::Show(plugin)));
            }
            Do::Remove { plugin, .. } => {
                let begun = self.removed(&plugin).and_then(|_| self.reload_begun(by, false, Again::Changed));
                self.menu_wait(id, begun.map(|()| format!("Removing {plugin}")), Do::List(0));
            }
            Do::Back(plugin) => {
                let begun = self.version_back(&plugin).and_then(|()| self.reload_begun(by, false, Again::Changed));
                self.menu_wait(id, begun.map(|()| format!("Putting the {plugin} from before back")), Do::Show(plugin));
            }
            Do::Reload(again) => {
                let (what, then) = match &again {
                    Again::All => ("Restarting the plugins".to_string(), Do::List(0)),
                    Again::Changed => ("Looking for what has changed".into(), Do::List(0)),
                    Again::One(plugin) => (format!("Restarting {plugin}"), Do::Show(plugin.clone())),
                };
                let begun = self.reload_begun(by, false, again);
                self.menu_wait(id, begun.map(|()| what), then);
            }
            Do::Look => {
                let begun = self.fetch_begun(by, Wish::Look(self.plugins_here(|_| true)));
                self.menu_wait(id, begun, Do::List(0));
            }
            Do::Update(plugin) => {
                let which = plugin.as_ref().map_or_else(|| self.plugins_here(|_| true), |id| self.plugins_of(id));
                let begun = self.fetch_begun(by, Wish::Update(which));
                self.menu_wait(id, begun, plugin.map_or(Do::List(0), Do::Show));
            }
            Do::Address => self.menu_address(id, "", None),
            Do::Find => self.menu_find(id, "", &said),
            Do::There(address) => {
                let begun = self.fetch_begun(by, Wish::Find(address));
                self.menu_wait(id, begun, Do::Find);
            }
            Do::Get { what, sure: false } if self.plugin_settings.downloads == Downloads::Operators => {
                let (address, plugin) = what.split_once(' ').unwrap_or((&what, "the plugin there"));
                let body = format!("From {address}. In the game a plugin can do a lot: get plugins only from people you trust.");
                let ask = Form::Confirm { title: format!("Install {plugin}?"), body, yes: "Install it".into(), no: "Do not".into() };
                self.menu_page(id, ask, Page::Sure(Do::Get { what, sure: true }, Do::List(0)));
            }
            Do::Get { what, sure: false } => {
                let lines = [
                    format!("New plugins are got from the server's console: type this there.\n§6plugins get {what}"),
                    "(flint.toml lets operators do it from here: [plugins], downloads = \"operators\")".into(),
                ];
                self.menu_buttons(id, "Get a new plugin".into(), &lines, vec![("Back".into(), Do::Find), ("Close".into(), Do::Close)]);
            }
            Do::Get { what, .. } => {
                let (address, plugin) = what.split_once(' ').map_or((what.as_str(), None), |(a, p)| (a, Some(p.to_string())));
                let begun = self.fetch_begun(by, Wish::Get(address.into(), plugin));
                self.menu_wait(id, begun, Do::List(0));
            }
            Do::Room => {
                let lines = [self.plugins_stopped(), vec![String::new()], super::plugin_care::room_told()].concat();
                self.menu_buttons(id, "What plugins stopped and add".into(), &lines, vec![("Back".into(), Do::List(0)), ("Close".into(), Do::Close)]);
            }
        }
    }

    /// Something was begun, or could not be: a form says so until it is done.
    fn menu_wait(&mut self, id: i32, begun: Result<String, String>, then: Do) {
        match begun {
            Err(why) => self.menu_do(id, then, vec![format!("§c{why}")]),
            Ok(what) => {
                let form =
                    Form::Buttons { title: "Plugins".into(), body: format!("{what}..."), buttons: vec!["Do not wait for it".into()], pictures: Vec::new() };
                self.menu_page(id, form, Page::Wait { said: Vec::new(), then });
            }
        }
    }

    /// What somebody asked for goes on, and there is something to tell: whether they wait for it
    /// with a form before them, which tells it then.
    pub(super) fn menu_hears(&mut self, id: i32, line: &str) -> bool {
        let Some(Page::Wait { said, .. }) = self.plugins.screens.menu.get_mut(&id) else { return false };
        said.push(line.to_string());
        true
    }

    /// What they asked for is done.
    pub(super) fn menu_done(&mut self, by: AskedBy) {
        let AskedBy::Player(id) = by else { return };
        if matches!(self.plugins.screens.menu.get(&id), Some(Page::Wait { .. }))
            && let Some(Page::Wait { said, then }) = self.plugins.screens.menu.remove(&id)
        {
            self.menu_do(id, then, said);
        }
    }

    fn menu_list(&mut self, id: i32, from: usize, said: Vec<String>) {
        let mut all = self.plugins.runtime().map(|r| r.standings()).unwrap_or_default();
        // Those that need a look first, and those that are switched off last.
        all.sort_by_cached_key(|p| (if p.off { 2 } else { p.runs as u8 }, p.info.name.to_lowercase(), p.info.id.clone()));
        let from = if from < all.len() { from } else { 0 };
        let mut lines = said;
        let troubles = self.list_plugins(true).split_off(1).into_iter().filter(|l| !lines.contains(l)).collect::<Vec<_>>();
        lines.extend(troubles);
        if all.is_empty() {
            lines.push("There are no plugins".into());
        }
        let button = |p: &Standing| {
            let state = match (p.runs, p.off) {
                (true, _) => "",
                (_, true) => " (off)",
                _ => " §c(does not run)",
            };
            (format!("{} {}{state}", p.info.name, p.info.version), Do::Show(p.info.id.clone()))
        };
        let mut buttons: Vec<(String, Do)> = all.iter().skip(from).take(PLUGINS).map(button).collect();
        if all.len() > from + PLUGINS {
            buttons.push(("More".into(), Do::List(from + PLUGINS)));
        }
        if from > 0 {
            buttons.push(("Back".into(), Do::List(from.saturating_sub(PLUGINS))));
        }
        let downloads = self.plugin_settings.downloads;
        if downloads != Downloads::Nobody && !all.is_empty() {
            buttons.push(("Look for newer versions".into(), Do::Look));
            buttons.push(("Get all newer versions".into(), Do::Update(None)));
        }
        if downloads != Downloads::Nobody {
            buttons.push(("Find new plugins".into(), Do::Find));
        }
        if downloads == Downloads::Operators {
            buttons.push(("Get a new plugin".into(), Do::Address));
        }
        buttons.push(("Load what has changed".into(), Do::Reload(Again::Changed)));
        if !all.is_empty() {
            buttons.push(("Restart them all".into(), Do::Reload(Again::All)));
        }
        if !all.is_empty() {
            buttons.push(("What they stopped and add".into(), Do::Room));
        }
        if buttons.len() == 1 {
            // (To close a form with one button is to press it.)
            buttons.push(("Close".into(), Do::Close));
        }
        let title = if all.is_empty() { "Plugins".into() } else { format!("Plugins ({})", all.len()) };
        self.menu_buttons(id, title, &lines, buttons);
    }

    fn menu_show(&mut self, id: i32, plugin: &str, said: Vec<String>) {
        let all = self.plugins.runtime().map(|r| r.standings()).unwrap_or_default();
        let Some(p) = all.iter().find(|p| p.info.id == plugin) else {
            let gone = format!("§cThere is no plugin {plugin}");
            return self.menu_list(id, 0, said.into_iter().chain([gone]).collect());
        };
        let mut lines = said;
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.extend(self.about_plugin(plugin, false));
        let its = |what: fn(String) -> Do| what(plugin.to_string());
        let mut buttons = Vec::new();
        if self.config_of(plugin).is_ok() {
            buttons.push(("Settings".to_string(), its(Do::Settings)));
        }
        if !powers_of(p).is_empty() {
            buttons.push(("What it may do".into(), its(Do::Powers)));
        }
        if self.plugin_settings.downloads != Downloads::Nobody && updates::source(&self.plugin_settings, &p.info).is_some() {
            buttons.push(("Get the newest version".into(), Do::Update(Some(plugin.into()))));
        }
        if updates::kept(&self.plugin_settings).iter().any(|k| k == plugin) {
            buttons.push(("Put the version from before back".into(), its(Do::Back)));
        }
        if !p.off {
            buttons.push(("Restart it".into(), Do::Reload(Again::One(plugin.into()))));
        }
        let switch = if p.off { "Switch it on" } else { "Switch it off" };
        buttons.push((switch.into(), Do::Switch { plugin: plugin.into(), on: p.off, sure: false }));
        buttons.push(("Remove it".into(), Do::Remove { plugin: plugin.into(), sure: false }));
        buttons.push(("Back".into(), Do::List(0)));
        self.menu_buttons(id, p.info.name.clone(), &lines, buttons);
    }

    fn menu_powers(&mut self, id: i32, plugin: String) {
        let all = self.plugins.runtime().map(|r| r.standings()).unwrap_or_default();
        let Some(p) = all.iter().find(|p| p.info.id == plugin) else { return self.menu_list(id, 0, Vec::new()) };
        let powers = powers_of(p);
        let what = match p.wants {
            Some(_) => format!("What {} may do beyond the game itself:", p.info.name),
            None => format!("The file of {} does not tell what it does beyond the game itself. It may:", p.info.name),
        };
        let mut fields = vec![Field::Label(what)];
        fields.extend(powers.iter().map(|w| Field::Toggle { label: first_large(w.said()), initial: !p.forbidden.has(*w) }));
        self.menu_page(id, Form::Input { title: p.info.name.clone(), fields, submit: "Save".into() }, Page::Powers(plugin, powers));
    }

    /// Ask where to get a new plugin. `wrong`: what was wrong with what they typed before.
    fn menu_address(&mut self, id: i32, typed: &str, wrong: Option<String>) {
        let about = "The address of a plugin: github:owner/name, modrinth:name for a data pack, or one that starts with https://";
        let text = wrong.map_or_else(|| about.to_string(), |why| format!("§c{why}§r\n{about}"));
        let address = Field::Text { label: "Address".into(), placeholder: "github:owner/name".into(), initial: typed.into(), max_len: 256 };
        let form = Form::Input { title: "Get a new plugin".into(), fields: vec![Field::Label(text), address], submit: "Get it".into() };
        self.menu_page(id, form, Page::Address);
    }

    /// Ask what a new plugin is to be for. `said`: what came of the words they typed before.
    fn menu_find(&mut self, id: i32, typed: &str, said: &[String]) {
        let about = "What is it to be for? Projects on GitHub that have plugins for Flint are looked through, and the data packs on Modrinth.".to_string();
        let text = said.iter().cloned().chain([about]).collect::<Vec<_>>();
        let words = Field::Text { label: "A few words, or none for all".into(), placeholder: "shop".into(), initial: typed.into(), max_len: 100 };
        let form = Form::Input { title: "Find new plugins".into(), fields: vec![Field::Label(body(&text)), words], submit: "Find".into() };
        self.menu_page(id, form, Page::Find);
    }

    /// What was found, on buttons. False if they do not wait for it with a form before them.
    pub(super) fn menu_found(&mut self, id: i32, found: &[Found]) -> bool {
        if !matches!(self.plugins.screens.menu.get(&id), Some(Page::Wait { .. })) || self.level_of(id) < 4 {
            return false;
        }
        let mut lines: Vec<String> = found.iter().take(PLUGINS).map(|f| self.found_told(f)).collect();
        if found.len() > PLUGINS {
            lines.push(format!("and {} more", found.len() - PLUGINS));
        }
        let button = |f: &Found| match f {
            Found::Project { address, .. } => (address.trim_start_matches("github:").trim_start_matches(MODRINTH).to_string(), Do::There(address.clone())),
            Found::Plugin { get, id, version, .. } => {
                (format!("{id} {}", version.as_deref().unwrap_or_default()).trim().to_string(), Do::Get { what: get.clone(), sure: false })
            }
        };
        let mut buttons: Vec<(String, Do)> = found.iter().take(PLUGINS).map(button).collect();
        buttons.push(("Look for something else".into(), Do::Find));
        buttons.push(("Close".into(), Do::Close));
        self.menu_buttons(id, "Find new plugins".into(), &lines, buttons);
        true
    }

    /// An operator answered one of these forms.
    pub(super) fn menu_answered(&mut self, id: i32, answer: FormResponse) {
        let Some(page) = self.plugins.screens.menu.remove(&id) else { return };
        match (page, answer) {
            (Page::Buttons(does), FormResponse::Button(b)) => {
                if let Some(what) = does.into_iter().nth(b as usize) {
                    self.menu_do(id, what, Vec::new());
                }
            }
            (Page::Sure(yes, no), answer) => self.menu_do(id, if matches!(answer, FormResponse::Confirmed(true)) { yes } else { no }, Vec::new()),
            (Page::Powers(plugin, powers), FormResponse::Values(values)) if self.level_of(id) >= 4 => {
                let forbidden =
                    self.plugins.runtime().map(|r| r.standings()).unwrap_or_default().into_iter().find(|p| p.info.id == plugin).map(|p| p.forbidden);
                let Some(forbidden) = forbidden else { return self.menu_do(id, Do::List(0), Vec::new()) };
                let may = |i: usize| matches!(values.get(i + 1), Some(FormValue::Toggle(true)));
                let (mut allow, mut forbid) = (Powers::NONE, Powers::NONE);
                for (i, p) in powers.into_iter().enumerate().filter(|(i, p)| may(*i) == forbidden.has(*p)) {
                    _ = if may(i) { allow.add(p) } else { forbid.add(p) };
                }
                let changes = [(allow, false), (forbid, true)].into_iter().filter(|(p, _)| !p.is_empty());
                let said = changes.map(|(p, no)| self.set_forbidden(&plugin, p, no)).collect();
                self.menu_do(id, Do::Show(plugin), said);
            }
            (Page::Powers(plugin, _), FormResponse::Closed) => self.menu_do(id, Do::Show(plugin), Vec::new()),
            (Page::Address, FormResponse::Values(values)) if self.level_of(id) >= 4 => {
                let typed = if let Some(FormValue::Text(t)) = values.get(1) { t.trim() } else { "" };
                match self.fetch_begun(AskedBy::Player(id), Wish::Get(typed.into(), None)) {
                    Err(why) => self.menu_address(id, typed, Some(why)),
                    begun => self.menu_wait(id, begun, Do::List(0)),
                }
            }
            (Page::Find, FormResponse::Values(values)) if self.level_of(id) >= 4 => {
                let typed = if let Some(FormValue::Text(t)) = values.get(1) { t.trim() } else { "" };
                match self.fetch_begun(AskedBy::Player(id), Wish::Find(typed.into())) {
                    Err(why) => self.menu_find(id, typed, &[format!("§c{why}")]),
                    begun => self.menu_wait(id, begun, Do::Find),
                }
            }
            (Page::Address | Page::Find, FormResponse::Closed) => self.menu_do(id, Do::List(0), Vec::new()),
            _ => {}
        }
    }
}
