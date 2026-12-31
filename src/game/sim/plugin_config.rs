//! `/plugins settings`: what the owner can set about the plugins, as forms in the game on both
//! editions, and in words on the console. (What the settings are and their file:
//! `crate::plugin::config`.)

use super::commands::Origin;
use super::*;
use crate::game::form::{Field, Form};
use crate::plugin::config::{self, Config, OnDisk, Page, asked, said};
use crate::plugin::{FormResponse, FormValue, Setting, SettingTakes, SettingValue};
use crate::text::Text;
use std::collections::BTreeMap;

/// Whose forms these are, among the plugins' own.
pub(super) const MENU: &str = "flint:settings";

/// How many settings one form asks for, and how many entries of a list or a table stand on one.
const FIELDS: usize = 12;
const ENTRIES: usize = 20;
/// The most buttons of a form that asks which plugin or which part. More are told in words.
const BUTTONS: usize = 32;
/// The longest text a form takes.
const LONG: usize = 256;

/// The settings that have a form of their own.
fn is_list(s: &Setting) -> bool {
    matches!(s.takes, SettingTakes::Texts(_) | SettingTakes::Numbers(_) | SettingTakes::Words(_))
}

/// `most-homes` as one reads it in the game.
fn pretty(name: &str) -> String {
    let words = name.replace(['-', '_'], " ");
    let mut c = words.chars();
    c.next().map(|first| first.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The last part of a setting's name, and the tables it is in.
fn parted(name: &str) -> (&str, &str) {
    name.rsplit_once('.').unwrap_or(("", name))
}

/// So much of a text as a button takes.
fn short(t: &str) -> String {
    if t.chars().count() > 60 { format!("{}...", t.chars().take(57).collect::<String>()) } else { t.to_string() }
}

/// What a player reads who may set something: what it is for, and what it takes.
fn about(s: &Setting) -> String {
    let takes = asked(&s.takes);
    let takes = format!("{}{}", takes[..1].to_uppercase(), &takes[1..]);
    let about = s.about.trim();
    match s.takes {
        SettingTakes::Toggle(_) | SettingTakes::Text(_) | SettingTakes::Choice(_) if !about.is_empty() => about.into(),
        _ => format!("{about} §o{takes}.").trim_start().into(),
    }
}

/// The same for a form about a list or a table: one sees what it takes.
fn for_list(s: &Setting) -> String {
    if s.about.trim().is_empty() { about(s) } else { s.about.trim().into() }
}

/// The settings in groups that each fit into a form: those of a table together, and every list
/// by itself.
fn parts(c: &Config) -> Vec<Vec<String>> {
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    let mut lists = Vec::new();
    for (s, _) in c.all() {
        if is_list(&s) {
            lists.push(vec![s.name]);
            continue;
        }
        let table = parted(&s.name).0.to_string();
        match groups.iter_mut().find(|g| g.0 == table) {
            Some(g) => g.1.push(s.name),
            None => groups.push((table, vec![s.name])),
        }
    }
    groups.iter().flat_map(|g| g.1.chunks(FIELDS)).map(<[_]>::to_vec).chain(lists).collect()
}

/// The entries of a list or a table: what each goes by (a text itself, or its name), and what
/// stands on its button.
fn entries(v: &SettingValue) -> Vec<(String, String)> {
    match v {
        SettingValue::Texts(l) => l.iter().map(|t| (t.clone(), t.clone())).collect(),
        SettingValue::Numbers(l) => l.iter().map(|(n, x)| (n.clone(), format!("{n}: {x}"))).collect(),
        SettingValue::Words(l) => l.iter().map(|(n, t)| (n.clone(), format!("{n}: {t}"))).collect(),
        _ => Vec::new(),
    }
}

/// All of a plugin's settings in words.
fn listed(plugin: &str, c: &Config) -> Vec<String> {
    let mut out = vec![format!("Settings of {plugin} (plugins/{plugin}/{}):", config::FILE)];
    out.extend(c.all().iter().map(|(s, v)| format!("  {} = {} §7{}", s.name, s.shown(v), about(s))));
    out.extend(c.troubles().iter().map(|t| format!("§e{t}")));
    out
}

impl Sim {
    fn configs(&self) -> Vec<(String, std::sync::Arc<Config>)> {
        self.plugins.runtime().map(|r| r.configs()).unwrap_or_default()
    }

    pub(super) fn config_of(&self, plugin: &str) -> Result<std::sync::Arc<Config>, String> {
        let all = self.configs();
        let known = self.plugins.runtime().is_some_and(|r| r.ids().contains(plugin));
        match all.into_iter().find(|(id, _)| id == plugin) {
            Some((_, c)) => Ok(c),
            None if known => Err(format!("{plugin} has no settings that Flint knows of (its folder may have a file for them)")),
            None => Err(format!("There is no plugin {plugin}")),
        }
    }

    /// `/plugins settings ...`, for those who may.
    pub(super) fn config_command(&mut self, origin: Origin, words: &[&str]) {
        let answer = match (words, origin) {
            ([], Origin::Player(id)) => match self.configs().into_iter().map(|(id, _)| id).collect::<Vec<_>>() {
                all if all.is_empty() => Ok(vec!["§7No plugin has settings that Flint knows of".into()]),
                all if all.len() == 1 => self.config_open(id, &all[0]),
                all if all.len() > BUTTONS => Ok(vec![format!("Plugins with settings: {}", all.join(", "))]),
                all => {
                    let buttons = all.iter().map(|p| self.plugin_name(p)).collect();
                    self.config_page(
                        id,
                        Form::Buttons { title: "Settings of plugins".into(), body: String::new(), buttons, pictures: Vec::new(), drawn: None },
                        Page::Plugins(all),
                    );
                    Ok(Vec::new())
                }
            },
            ([], _) => Ok(match self.configs() {
                all if all.is_empty() => vec!["§7No plugin has settings that Flint knows of".into()],
                all => vec![format!("Plugins with settings: {}", all.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>().join(", "))],
            }),
            ([plugin], Origin::Player(id)) => self.config_open(id, plugin),
            ([plugin], _) => self.config_of(plugin).map(|c| listed(plugin, &c)),
            ([plugin, name], _) => self.config_find(plugin, name).map(|(_, s, v)| vec![format!("{name} = {} §7{}", s.shown(&v), about(&s))]),
            ([plugin, name, value @ ..], _) => self.config_find(plugin, name).and_then(|(c, s, now)| {
                let value = s.typed(&value.join(" "), &now).map_err(|why| format!("{name} takes {why}"))?;
                let changed = self.config_set(plugin, &c, &s, value, origin)?;
                let is = c.get(name).map(|v| s.shown(&v)).unwrap_or_default();
                Ok(vec![if changed { format!("§a{plugin}: {name} is {is} now") } else { format!("§7{plugin}: {name} is {is} already") }])
            }),
        };
        for l in answer.unwrap_or_else(|why| vec![format!("§c{why}")]) {
            self.send_to(origin, Text::plain(l));
        }
    }

    /// A command that somebody typed, for the log: without what a secret setting is to be.
    pub(super) fn config_unseen<'a>(&self, line: &'a str) -> std::borrow::Cow<'a, str> {
        let mut words = line.split_whitespace().skip_while(|w| !w.ends_with("plugins")).skip(1);
        let secret = |plugin: &str, name: &str| self.config_find(plugin, name).is_ok_and(|(_, s, _)| s.secret);
        match (words.next(), words.next(), words.next(), words.next()) {
            (Some("settings"), Some(plugin), Some(name), Some(value)) if secret(plugin, name) => {
                // (All of these are parts of the line.)
                let at = value.as_ptr() as usize - line.as_ptr() as usize;
                format!("{}(secret)", &line[..at]).into()
            }
            _ => line.into(),
        }
    }

    /// What `/plugins settings` can go on with.
    pub(super) fn config_words(&self, words: &[String]) -> Vec<String> {
        match words {
            [_] => self.configs().into_iter().map(|(id, _)| id).collect(),
            [plugin, _] => self.config_of(plugin).map(|c| c.all().into_iter().map(|(s, _)| s.name).collect()).unwrap_or_default(),
            [plugin, name, _] => match self.config_find(plugin, name).map(|(_, s, _)| s.takes) {
                Ok(SettingTakes::Toggle(_)) => vec!["true".into(), "false".into()],
                Ok(SettingTakes::Choice(c)) => c.options,
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// For `/plugins <plugin>`: that it has settings, and which.
    pub(super) fn configs_told(&self, plugin: &str) -> Option<String> {
        let all = self.config_of(plugin).ok()?.all();
        let some: Vec<&str> = all.iter().take(6).map(|(s, _)| s.name.as_str()).collect();
        let more = if all.len() > some.len() { format!(" and {} more", all.len() - some.len()) } else { String::new() };
        Some(format!("Settings: {}{more} (/plugins settings {plugin})", some.join(", ")))
    }

    fn plugin_name(&self, plugin: &str) -> String {
        let all = self.plugins.runtime().map(|r| r.standings()).unwrap_or_default();
        all.into_iter().find(|p| p.info.id == plugin).map(|p| p.info.name).unwrap_or_else(|| plugin.into())
    }

    fn config_find(&self, plugin: &str, name: &str) -> Result<(std::sync::Arc<Config>, Setting, SettingValue), String> {
        let c = self.config_of(plugin)?;
        let all = c.all();
        let names = || all.iter().map(|(s, _)| s.name.as_str()).collect::<Vec<_>>().join(", ");
        let (s, v) = all.iter().find(|(s, _)| s.name == name).ok_or_else(|| format!("{plugin} has no setting {name}, only {}", names()))?.clone();
        Ok((c, s, v))
    }

    /// The owner sets something: the file has it, and the plugin hears of it. False: it is that
    /// already.
    fn config_set(&mut self, plugin: &str, c: &Config, s: &Setting, value: SettingValue, by: Origin) -> Result<bool, String> {
        let shown = s.shown(&value);
        if !c.set(&s.name, value)? {
            return Ok(false);
        }
        let who = match by {
            Origin::Player(id) => self.players.get(&id).map_or_else(String::new, |p| format!("{}: ", p.snap.name)),
            _ => String::new(),
        };
        log::info!("{who}{} of {plugin} is {} now", s.name, super::plugins::strip_codes(&shown));
        let names = [s.name.clone()];
        self.with_plugins(|rt, h| rt.on_settings_change(h, plugin, &names));
        Ok(true)
    }

    /// The plugins hear of what their owner changed in their files.
    pub(super) fn config_changes(&mut self) {
        while let Some((plugin, file)) = self.plugins.config_changed() {
            self.config_file_changed(&plugin, file);
        }
    }

    fn config_file_changed(&mut self, plugin: &str, file: OnDisk) {
        let Ok(c) = self.config_of(plugin) else { return };
        let names = c.reread(file);
        if !names.is_empty() {
            let all = c.all();
            let now = |n: &String| all.iter().find(|(s, _)| &s.name == n).map(|(s, v)| format!("{n} = {}", super::plugins::strip_codes(&s.shown(v))));
            log::info!("The settings of {plugin} were changed in its file: {}", names.iter().filter_map(now).collect::<Vec<_>>().join(", "));
        }
        self.with_plugins(|rt, h| rt.on_settings_change(h, plugin, &names));
    }

    // ---------- forms ----------

    /// Put a page before an operator.
    fn config_page(&mut self, id: i32, form: Form, page: Page) {
        if let Err(why) = form.check() {
            return self.send_to(Origin::Player(id), Text::plain(format!("§cThis cannot be shown here: {why}")));
        }
        self.open_form(MENU, id, std::sync::Arc::new(form));
        self.plugins.screens.settings.insert(id, page);
    }

    /// The settings of a plugin: a form with all of them, or first which.
    pub(super) fn config_open(&mut self, id: i32, plugin: &str) -> Result<Vec<String>, String> {
        let c = self.config_of(plugin)?;
        let parts = parts(&c);
        if let [part] = &parts[..] {
            self.config_part(id, plugin, part, true);
            return Ok(Vec::new());
        }
        if parts.len() > BUTTONS {
            return Ok(listed(plugin, &c));
        }
        let all = c.all();
        let button = |(i, part): (usize, &Vec<String>)| {
            let (table, name) = parted(&part[0]);
            match all.iter().find(|(s, _)| s.name == part[0]) {
                Some((s, v)) if is_list(s) => format!("{} ({})", pretty(&s.name.replace('.', ": ")), entries(v).len()),
                _ => {
                    let title = if table.is_empty() { "General".to_string() } else { pretty(&table.replace('.', ": ")) };
                    // (A long table is on several.)
                    if i > 0 && parted(&parts[i - 1][0]).0 == table { format!("{title}, from {} on", pretty(name)) } else { title }
                }
            }
        };
        let buttons = parts.iter().enumerate().map(button).collect();
        let body = c.troubles().iter().map(|t| format!("§e{t}")).collect::<Vec<_>>().join("\n");
        let title = format!("Settings of {}", self.plugin_name(plugin));
        self.config_page(
            id,
            Form::Buttons { title, body: body.chars().take(2000).collect(), buttons, pictures: Vec::new(), drawn: None },
            Page::Parts { plugin: plugin.into(), parts },
        );
        Ok(Vec::new())
    }

    fn config_part(&mut self, id: i32, plugin: &str, part: &[String], alone: bool) {
        match self.config_find(plugin, &part[0]) {
            Ok((_, s, _)) if is_list(&s) => self.config_entries(id, plugin, &s.name, 0, alone),
            Ok(_) => self.config_fields(id, plugin, part, alone, &[], &BTreeMap::new()),
            Err(why) => self.send_to(Origin::Player(id), Text::plain(format!("§c{why}"))),
        }
    }

    /// The form for some settings. `wrong`: what was wrong with what they `typed` before.
    fn config_fields(&mut self, id: i32, plugin: &str, part: &[String], alone: bool, wrong: &[String], typed: &BTreeMap<String, String>) {
        let Ok(c) = self.config_of(plugin) else { return };
        let (mut fields, mut lines) = (Vec::new(), Vec::new());
        if !wrong.is_empty() {
            fields.push(Field::Label(wrong.iter().map(|w| format!("§c{w}")).collect::<Vec<_>>().join("\n")));
            lines.push(None);
        }
        for (s, v) in c.all().into_iter().filter(|(s, _)| part.contains(&s.name)) {
            let label = pretty(parted(&s.name).1);
            let there = if s.secret && !matches!(&v, SettingValue::Text(t) if t.is_empty()) {
                " §oThere is one. Type another in its place, or \"\" for none."
            } else {
                ""
            };
            fields.push(Field::Label(format!("§l{label}§r: {}{there}", about(&s))));
            lines.push(None);
            let text = |initial: String| Field::Text { label: label.clone(), placeholder: asked(&s.takes), initial, max_len: LONG as u32 };
            let before = |now: String| typed.get(&s.name).cloned().unwrap_or(now);
            let field = match (&s.takes, &v) {
                _ if s.secret => Field::Text { label, placeholder: String::new(), initial: String::new(), max_len: LONG as u32 },
                (_, SettingValue::Toggle(on)) => Field::Toggle { label, initial: *on },
                (SettingTakes::Choice(c), SettingValue::Text(t)) => {
                    Field::Dropdown { label, options: c.options.clone(), initial: c.options.iter().position(|o| o == t).unwrap_or(0) as u32 }
                }
                (SettingTakes::Whole(w), SettingValue::Whole(n)) => match (w.least, w.most) {
                    (Some(least), Some(most)) if least < most && most.saturating_sub(least) <= 100 && least.abs() < 1 << 20 => {
                        Field::Slider { label, min: least as f32, max: most as f32, step: 1.0, initial: *n as f32 }
                    }
                    _ => text(before(n.to_string())),
                },
                (_, SettingValue::Text(t)) if t.chars().count() > LONG || t.contains('\n') => {
                    fields.push(Field::Label(format!("§7It is too long for this form: plugins/{plugin}/{}", config::FILE)));
                    lines.push(None);
                    continue;
                }
                (_, SettingValue::Text(t)) => text(before(t.clone())),
                (_, v) => text(before(said(v))),
            };
            fields.push(field);
            lines.push(Some((s.name.clone(), v)));
        }
        let title = match parted(&part[0]).0 {
            "" => self.plugin_name(plugin),
            table => format!("{}: {}", self.plugin_name(plugin), pretty(&table.replace('.', ": "))),
        };
        self.config_page(id, Form::Input { title, fields, submit: "Save".into() }, Page::Fields { plugin: plugin.into(), part: part.to_vec(), lines, alone });
    }

    /// The entries of a list or a table, each a button.
    fn config_entries(&mut self, id: i32, plugin: &str, setting: &str, from: usize, alone: bool) {
        let Ok((_, s, v)) = self.config_find(plugin, setting) else { return };
        let all = entries(&v);
        let from = if from < all.len() { from } else { 0 };
        let mut buttons: Vec<String> = all[from..].iter().take(ENTRIES).map(|(_, words)| short(words)).collect();
        buttons.push("§a+ Another one".into());
        if from + ENTRIES < all.len() {
            buttons.push("§bMore".into());
        }
        buttons.push(if alone { "Done" } else { "Back" }.into());
        let title = format!("{}: {}", self.plugin_name(plugin), pretty(&setting.replace('.', ": ")));
        let body = for_list(&s);
        let page = Page::Entries { plugin: plugin.into(), setting: setting.into(), from, alone };
        self.config_page(id, Form::Buttons { title, body, buttons, pictures: Vec::new(), drawn: None }, page);
    }

    /// A form for one entry, or for a new one.
    fn config_entry(&mut self, id: i32, plugin: &str, setting: &str, which: Option<String>, alone: bool, wrong: Option<(&str, [String; 2])>) {
        let Ok((_, s, v)) = self.config_find(plugin, setting) else { return };
        let had = |name: &str| match &v {
            SettingValue::Numbers(l) => l.iter().find(|e| e.0 == name).map(|e| e.1.to_string()),
            SettingValue::Words(l) => l.iter().find(|e| e.0 == name).map(|e| e.1.clone()),
            _ => None,
        };
        let now = match &wrong {
            Some((_, typed)) => typed.clone(),
            None => [which.clone().unwrap_or_default(), which.as_deref().and_then(had).unwrap_or_default()],
        };
        if now.iter().any(|t| t.chars().count() > LONG) {
            let why = format!("§cThat is too long for a form: change it in plugins/{plugin}/{}", config::FILE);
            return self.send_to(Origin::Player(id), Text::plain(why));
        }
        let text = |label: &str, initial: &str| Field::Text { label: label.into(), placeholder: String::new(), initial: initial.into(), max_len: LONG as u32 };
        let mut fields = vec![Field::Label(match &wrong {
            Some((why, _)) => format!("§c{why}"),
            None => for_list(&s),
        })];
        fields.extend(match s.takes {
            SettingTakes::Texts(_) => vec![text("Text", &now[0])],
            SettingTakes::Numbers(_) => vec![text("Name", &now[0]), text("Number", &now[1])],
            _ => vec![text("Name", &now[0]), text("Text", &now[1])],
        });
        if which.is_some() {
            fields.push(Field::Toggle { label: "Take it away".into(), initial: false });
        }
        let title = format!("{}: {}", self.plugin_name(plugin), pretty(&setting.replace('.', ": ")));
        let page = Page::Entry { plugin: plugin.into(), setting: setting.into(), which, alone };
        self.config_page(id, Form::Input { title, fields, submit: "Save".into() }, page);
    }

    /// An operator answered one of these forms. Whoever came from `/plugins menu` is back there
    /// after the last.
    pub(super) fn config_answered(&mut self, id: i32, answer: FormResponse) {
        let back = self.plugins.screens.settings_back.remove(&id);
        self.config_goes_on(id, answer);
        if let Some(plugin) = back {
            if self.plugins.screens.settings.contains_key(&id) {
                self.plugins.screens.settings_back.insert(id, plugin);
            } else {
                self.menu_do(id, crate::plugin::menu::Do::Show(plugin), Vec::new());
            }
        }
    }

    fn config_goes_on(&mut self, id: i32, answer: FormResponse) {
        let Some(page) = self.plugins.screens.settings.remove(&id) else { return };
        // (Their level may have been taken since. And no plugin may be at work: this calls one.)
        if self.level_of(id) < 4 || self.plugins.busy() {
            return;
        }
        match (page, answer) {
            (Page::Plugins(all), FormResponse::Button(b)) => {
                if let Some(plugin) = all.get(b as usize)
                    && let Err(why) = self.config_open(id, plugin)
                {
                    self.send_to(Origin::Player(id), Text::plain(format!("§c{why}")));
                }
            }
            (Page::Parts { plugin, parts }, FormResponse::Button(b)) => {
                if let Some(part) = parts.get(b as usize) {
                    self.config_part(id, &plugin, part, false);
                }
            }
            (Page::Fields { plugin, part, lines, alone }, FormResponse::Values(values)) => self.config_filled(id, &plugin, &part, lines, alone, values),
            (Page::Entries { plugin, setting, from, alone }, FormResponse::Button(b)) => {
                let Ok((_, _, v)) = self.config_find(&plugin, &setting) else { return };
                let all = entries(&v);
                let (b, here) = (b as usize, all.len().saturating_sub(from).min(ENTRIES));
                let more = from + ENTRIES < all.len();
                match b.checked_sub(here) {
                    None => self.config_entry(id, &plugin, &setting, Some(all[from + b].0.clone()), alone, None),
                    Some(0) => self.config_entry(id, &plugin, &setting, None, alone, None),
                    Some(1) if more => self.config_entries(id, &plugin, &setting, from + ENTRIES, alone),
                    _ if alone => {}
                    _ => _ = self.config_open(id, &plugin),
                }
            }
            (Page::Entry { plugin, setting, which, alone }, FormResponse::Values(values)) => {
                let text = |v: Option<&FormValue>| if let Some(FormValue::Text(t)) = v { t.trim().to_string() } else { String::new() };
                let typed = [text(values.get(1)), text(values.get(2))];
                let gone = matches!(values.last(), Some(FormValue::Toggle(true)));
                match self.config_entry_put(id, &plugin, &setting, which.as_deref(), &typed, gone) {
                    Ok(()) => self.config_entries(id, &plugin, &setting, 0, alone),
                    Err(why) => self.config_entry(id, &plugin, &setting, which, alone, Some((&why, typed))),
                }
            }
            _ => {}
        }
    }

    /// Put an entry into a list or a table, in place of the one called `which`.
    fn config_entry_put(&mut self, id: i32, plugin: &str, setting: &str, which: Option<&str>, typed: &[String; 2], gone: bool) -> Result<(), String> {
        let (c, s, now) = self.config_find(plugin, setting)?;
        let [name, more] = typed;
        fn put<T>(mut l: Vec<(String, T)>, which: Option<&str>, name: &str, new: Option<T>) -> Result<Vec<(String, T)>, String> {
            if new.is_some() && which != Some(name) && l.iter().any(|e| e.0 == name) {
                return Err(format!("There is a {name} already"));
            }
            let at = which.and_then(|w| l.iter().position(|e| e.0 == w));
            match (at, new) {
                (Some(i), Some(x)) => l[i] = (name.to_string(), x),
                (Some(i), None) => _ = l.remove(i),
                (None, Some(x)) => l.push((name.to_string(), x)),
                (None, None) => {}
            }
            Ok(l)
        }
        if !gone && name.is_empty() {
            return Err("Type something first".into());
        }
        let value = match now {
            SettingValue::Texts(mut l) => {
                let at = which.and_then(|w| l.iter().position(|e| e == w));
                match at {
                    Some(i) if gone => _ = l.remove(i),
                    Some(i) => l[i] = name.clone(),
                    None if gone => {}
                    None => l.push(name.clone()),
                }
                SettingValue::Texts(l)
            }
            SettingValue::Numbers(l) => {
                let number = || more.parse::<f64>().ok().filter(|n| n.is_finite()).ok_or_else(|| format!("{more:?} is no number"));
                SettingValue::Numbers(put(l, which, name, if gone { None } else { Some(number()?) })?)
            }
            SettingValue::Words(l) => SettingValue::Words(put(l, which, name, (!gone).then(|| more.clone()))?),
            other => other,
        };
        self.config_set(plugin, &c, &s, value, Origin::Player(id)).map(|_| ())
    }

    /// A form with settings came back: what is right is kept, and what is not is asked again.
    fn config_filled(&mut self, id: i32, plugin: &str, part: &[String], lines: Vec<Option<(String, SettingValue)>>, alone: bool, values: Vec<FormValue>) {
        let (mut done, mut wrong, mut typed) = (Vec::new(), Vec::new(), BTreeMap::new());
        for (line, value) in lines.into_iter().zip(values) {
            let Some((name, was)) = line else { continue };
            let Ok((c, s, now)) = self.config_find(plugin, &name) else { continue };
            let new = match (&s.takes, value) {
                (_, FormValue::Toggle(on)) => Ok(SettingValue::Toggle(on)),
                (SettingTakes::Choice(c), FormValue::Choice(i)) => Ok(SettingValue::Text(c.options.get(i as usize).cloned().unwrap_or_default())),
                (_, FormValue::Number(n)) => Ok(SettingValue::Whole(n.round() as i64)),
                (_, FormValue::Text(t)) if s.secret && t.is_empty() => continue,
                (_, FormValue::Text(t)) if s.secret && t.trim() == "\"\"" => Ok(SettingValue::Text(String::new())),
                (SettingTakes::Text(_), FormValue::Text(t)) => Ok(SettingValue::Text(t)),
                (_, FormValue::Text(t)) => {
                    let new = s.typed(&t, &now).map_err(|why| format!("{} takes {why}", pretty(parted(&name).1)));
                    if new.is_err() {
                        typed.insert(name.clone(), t.chars().take(LONG).collect());
                    }
                    new
                }
                _ => continue,
            };
            // (What was not touched stays as it is by now.)
            if new.as_ref().is_ok_and(|new| config::same(new, &was)) {
                continue;
            }
            match new.and_then(|v| self.config_set(plugin, &c, &s, v, Origin::Player(id))) {
                Ok(true) => done.push(format!("{name} is {}", c.get(&name).map(|v| s.shown(&v)).unwrap_or_default())),
                Ok(false) => {}
                Err(why) => wrong.push(why),
            }
        }
        if !done.is_empty() {
            self.send_to(Origin::Player(id), Text::plain(format!("§a{plugin}: {} now", done.join(", "))));
        }
        if !wrong.is_empty() {
            self.config_fields(id, plugin, part, alone, &wrong, &typed);
        } else if !alone {
            let _ = self.config_open(id, plugin);
        } else if done.is_empty() {
            self.send_to(Origin::Player(id), Text::plain(format!("§7{plugin}: nothing was changed")));
        }
    }
}
