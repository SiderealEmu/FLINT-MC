//! `/plugins`: what an owner does with the plugins from inside the game. Everyone may see
//! which there are. The rest is for level 4: why one does not run and what to do about it,
//! what a changed folder would bring, switching plugins on and off, which plugin kept something
//! from happening, and getting plugins and their newer versions from the network. (`/plugins
//! times` is in `plugin_times.rs`, `/plugins settings` in `plugin_config.rs`.)

use super::plugins::strip_codes;
use super::*;
use crate::game::sim::commands::Origin;
use crate::plugin::menu::Do;
use crate::plugin::powers::{self, EVERY, EVERYTHING, Power, Powers, Rules};
use crate::plugin::room;
use crate::plugin::strangers;
use crate::plugin::updates::{self, Answer, Found, Have, Wish};
use crate::plugin::{self as pl, API_VERSION, Again, Asked, AskedBy, Downloads, Standing};
use crate::text::Text;

const USAGE: &str = "§cUsage: /plugins [list|menu [<plugin>]|check|reload [changed|<plugin>]|stopped|room|on <plugin>|off <plugin>|remove <plugin>|forbid <plugin> <what>|allow <plugin> <what>|updates|update <plugin>|update all|back <plugin>|find [<words>|<address>]|get <address> [<plugin>]|words [<text>]|settings [<plugin> [<setting> [<value>]]]|<plugin>]";

/// What `/plugins` takes besides plugins' names.
const WORDS: [&str; 18] = ["allow", "back", "check", "find", "forbid", "get", "list", "menu", "off", "on", "reload", "remove", "room", "settings", "stopped", "update", "updates", "words"];

/// What to type next about something that was found.
fn next_of(f: &Found) -> String {
    match f {
        Found::Project { address, .. } => format!("plugins find {address}"),
        Found::Plugin { get, .. } => format!("plugins get {get}"),
    }
}

/// `950`, `12 thousand`, `3 million`.
fn many(n: u64) -> String {
    match n {
        0..10_000 => n.to_string(),
        10_000..1_000_000 => format!("{} thousand", n / 1000),
        _ => format!("{} million", n / 1_000_000),
    }
}

/// `3 s`, `5 min`, `2 h`.
fn ago(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} min", secs / 60),
        _ => format!("{} h", secs / 3600),
    }
}

/// What a plugin may do beyond the game itself, what it has done of that, and what its owner forbids.
fn powers_told(p: &Standing) -> Vec<String> {
    let mut out = Vec::new();
    // (Every plugin that hears of logins sees the addresses, so what it did counts too.)
    let wants = p.wants.map(|w| w.and(p.done));
    match wants.map(|w| w.without(p.forbidden)) {
        Some(may) if !may.is_empty() => out.push(format!("It may {}", may.said())),
        Some(_) => {}
        None => {
            out.push("§7Its file does not tell what it may do beyond the game itself (one in JavaScript or Python has to be built anew for that)".into());
            if !p.done.is_empty() {
                out.push(format!("What it did so far: {}", p.done.said()));
            }
        }
    }
    if wants == Some(Powers::NONE) {
        out.push("§7It cannot type commands, ban players, make operators or change settings".into());
    }
    let forbidden = wants.map_or(p.forbidden, |w| w.without(w.without(p.forbidden)));
    if !forbidden.is_empty() {
        out.push(format!("§eYou do not let it {}", forbidden.said()));
    }
    out
}

/// How much of the room for what plugins add is taken, and by whom.
pub(super) fn room_told() -> Vec<String> {
    let rooms = room::rooms();
    if rooms.is_empty() {
        return vec!["§7The plugins add no blocks, items or pictures".into()];
    }
    let mut out = vec!["What the plugins add, and how much of it there can be:".to_string()];
    out.extend(rooms.iter().map(|r| format!("  {}", r.said())));
    let takers = room::takers();
    if !takers.is_empty() {
        let most: Vec<String> = takers.iter().take(5).map(|(id, n)| format!("{id} {n}")).collect();
        out.push(format!("Most ways blocks can be: {}", most.join(", ")));
    }
    let some = |all: &[&str]| {
        let more = if all.len() > 8 { format!(" and {} more", all.len() - 8) } else { String::new() };
        format!("{}{more}", all.iter().copied().take(8).collect::<Vec<_>>().join(", "))
    };
    let (plain, apart) = room::without();
    if !apart.is_empty() {
        out.push(format!("Past the room Java's game has, and shown to its players in a way that asks more of their computers: {}", some(&apart)));
    }
    if !plain.is_empty() {
        out.push(format!("§eNo room was left for the looks of {}: Java players see them as the game's own", some(&plain)));
    }
    if rooms.iter().any(|r| r.is_tight()) {
        out.push("§7What is red is nearly full: blocks of that kind in further plugins will be left out, or look like the game's own to Java players".into());
    }
    out
}

impl Sim {
    pub(super) fn cmd_plugins(&mut self, who: Option<i32>, origin: Origin, args: &[String]) {
        let owner = who.is_none_or(|id| self.level_of(id) >= 4);
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        let lines = match words[..] {
            [] | ["list"] => {
                let mut lines = self.list_plugins(owner);
                if owner && matches!(origin, Origin::Player(_)) {
                    lines.push("§7/plugins menu has all there is to do about them on buttons".into());
                }
                lines
            }
            _ if !owner => vec!["§cUsage: /plugins".into()],
            ["menu"] | ["menu", _] => match origin {
                Origin::Player(id) => {
                    let page = words.get(1).map_or(Do::List(0), |plugin| Do::Show(plugin.to_string()));
                    return self.menu_do(id, page, Vec::new());
                }
                _ => vec!["§cThe menu is for players in the game. Here, /plugins and /plugins <plugin> tell the same".into()],
            },
            ["check"] => return self.load_plugins_again(origin, true, Again::All),
            ["reload"] => return self.load_plugins_again(origin, false, Again::All),
            ["reload", "changed"] => return self.load_plugins_again(origin, false, Again::Changed),
            ["reload", id] => match self.plugins.runtime().into_iter().flat_map(|r| r.standings()).find(|p| p.info.id == id) {
                Some(p) if p.off => vec![format!("§c{id} is switched off. /plugins on {id} starts it")],
                Some(_) => return self.load_plugins_again(origin, false, Again::One(id.into())),
                None => vec![format!("§cThere is no plugin {id}. (/plugins reload changed lets in what is new in the folder)")],
            },
            ["stopped"] => self.plugins_stopped(),
            ["room"] => room_told(),
            // (What a plugin asks for as the console, it may well show in the game.)
            ["times", ..] if !matches!(origin, Origin::Console) || self.cmd.asked.is_some() => {
                vec!["§cWhat plugins take is told on the server's console: plugins times".into()]
            }
            ["times"] => self.plugin_times(),
            ["times", id] => self.times_of_plugin(id),
            ["times", id, long] => self.look_at_plugin(id, long),
            [way @ ("on" | "off"), id] => return self.switch_plugin(origin, id, way == "on"),
            [way @ ("forbid" | "allow"), id, what] => self.forbid_plugin(id, what, way == "forbid"),
            ["updates"] => return self.fetch_plugins(origin, Wish::Look(self.plugins_here(|_| true))),
            ["update", "all"] => return self.fetch_plugins(origin, Wish::Update(self.plugins_here(|_| true))),
            ["update", id] => return self.fetch_plugins(origin, Wish::Update(self.plugins_of(id))),
            ["get", address] => return self.fetch_plugins(origin, Wish::Get(address.into(), None)),
            ["get", address, id] => return self.fetch_plugins(origin, Wish::Get(address.into(), Some(id.into()))),
            ["find", ..] => return self.fetch_plugins(origin, Wish::Find(words[1..].join(" "))),
            ["back", id] => return self.plugin_back(origin, id),
            ["remove", id] => return self.remove_plugin(origin, id),
            ["settings", ..] => return self.config_command(origin, &words[1..]),
            ["words"] => self.words_told(None, who),
            ["words", ..] => self.words_told(Some(&words[1..].join(" ")), who),
            [id] => self.about_plugin(id, true),
            _ if matches!(origin, Origin::Console) => vec![format!("{USAGE} or plugins times [<plugin> [<seconds>]]")],
            _ => vec![USAGE.into()],
        };
        let colours = matches!(origin, Origin::Player(_));
        for l in lines {
            self.send_to(origin, Text::plain(if colours { l } else { strip_codes(&l) }));
        }
    }

    /// The words `/plugins` can go on with, for a player's tab completion.
    pub(super) fn plugins_words(&self, id: i32, args: &[String]) -> Vec<String> {
        if self.level_of(id) < 4 {
            return Vec::new();
        }
        let all = self.plugins.runtime().map(|r| r.standings()).unwrap_or_default();
        let ids = |f: &dyn Fn(&Standing) -> bool| all.iter().filter(|p| f(p)).map(|p| p.info.id.clone()).collect::<Vec<_>>();
        match args {
            [_] => WORDS.iter().map(|w| w.to_string()).chain(ids(&|_| true)).collect(),
            [way, _] if way == "on" => ids(&|p| p.off),
            [way, _] if way == "off" => ids(&|p| !p.off),
            [way, _] if way == "menu" || way == "remove" => ids(&|_| true),
            [way, _] if way == "reload" => ids(&|p| !p.off).into_iter().chain(["changed".to_string()]).collect(),
            [way, _] if way == "update" => ids(&|_| true).into_iter().chain(["all".to_string()]).collect(),
            [way, _] if way == "back" => updates::kept(&self.plugin_settings),
            [way, more @ ..] if way == "settings" => self.config_words(more),
            [way, _] if way == "forbid" || way == "allow" => ids(&|_| true).into_iter().chain([EVERY.to_string()]).collect(),
            [way, _, _] if way == "forbid" || way == "allow" => Power::ALL.iter().map(|p| p.name()).chain([EVERYTHING]).map(String::from).collect(),
            _ => Vec::new(),
        }
    }

    pub(super) fn list_plugins(&self, owner: bool) -> Vec<String> {
        // What is made for other servers, and where to go on from there.
        let strangers = |out: &mut Vec<String>| {
            if owner && !strangers::lines().is_empty() {
                out.push(format!("§7{}", strangers::more()));
            }
        };
        let Some(rt) = self.plugins.runtime() else {
            let mut out = vec!["§7No plugins".to_string()];
            out.extend(self.plugins.troubles().into_iter().filter(|_| owner).map(|t| format!("§c{t}")));
            strangers(&mut out);
            return out;
        };
        let color = |p: &Standing| match (p.runs, p.off) {
            (true, _) => "§a",
            (_, true) => "§7",
            _ => "§c",
        };
        let mut all = rt.standings();
        if !owner {
            all.retain(|p| p.runs);
        }
        let names: Vec<String> = all.iter().map(|p| format!("{}{} {}", color(p), p.info.name, p.info.version)).collect();
        let mut out = vec![if names.is_empty() { "§7No plugins".to_string() } else { format!("Plugins ({}): {}", names.len(), names.join("§r, ")) }];
        if owner {
            out.extend(self.plugins.troubles().into_iter().map(|t| format!("§c{t}")));
            strangers(&mut out);
            out.extend(self.heavy_plugins().into_iter().chain(rt.notes()).map(|n| format!("§e{n}")));
            if room::rooms().iter().any(|r| r.is_tight()) {
                out.push("§eThere is little room left for what plugins add: /plugins room".into());
            }
        }
        out
    }

    /// Everything about one plugin. `typed`: with the commands that change it.
    pub(super) fn about_plugin(&self, id: &str, typed: bool) -> Vec<String> {
        let Some(rt) = self.plugins.runtime() else { return vec!["§7No plugins".into()] };
        let all = rt.standings();
        let Some(p) = all.iter().find(|p| p.info.id == id) else {
            return vec![format!("§cThere is no plugin {id}"), USAGE.into()];
        };
        let i = &p.info;
        let by = if i.authors.is_empty() { String::new() } else { format!(" by {}", i.authors.join(", ")) };
        let mut out = vec![format!("§l{}§r {}{by}, from {}", i.name, i.version, p.file)];
        if !i.description.is_empty() {
            out.push(format!("§7{}", i.description));
        }
        out.push(match (p.runs, p.off, &p.why) {
            (true, ..) => "§aIt runs".into(),
            (_, true, _) if typed => format!("§7It is switched off (/plugins on {id})"),
            (_, true, _) => "§7It is switched off".into(),
            (.., Some(why)) => format!("§cIt does not run: {why}"),
            _ => "§cIt does not run".into(),
        });
        out.extend(rt.pack_troubles().iter().filter(|t| t.strip_prefix(id).is_some_and(|t| t.starts_with(' '))).map(|t| format!("§c{t}")));
        out.extend(p.impact.map(|n| format!("Impact on the server: {n} of {}", pl::impact::MOST)));
        if let Some(older) = &p.older {
            out.push(format!("§7It was built for plugin API {older}, which still runs on this server's {API_VERSION}"));
        }
        let list = |optional: bool| {
            let said = i.needs.iter().filter(|n| n.optional == optional).map(|n| {
                let runs = all.iter().find(|o| o.runs && (o.info.id == n.id || o.info.offers.contains(&n.id)));
                let by = match runs {
                    Some(o) if o.info.id == n.id => format!("{} is here", o.info.version),
                    Some(o) => format!("{} {} is here", o.info.id, o.info.version),
                    None => "not here".into(),
                };
                let versions = if matches!(n.versions.trim(), "" | "*") { String::new() } else { format!(" {}", n.versions) };
                format!("{}{versions} ({by})", n.id)
            });
            said.collect::<Vec<_>>().join(", ")
        };
        for (what, optional) in [("Needs", false), ("Can use", true)] {
            let l = list(optional);
            if !l.is_empty() {
                out.push(format!("{what}: {l}"));
            }
        }
        let stands_for = |name: &str| name == i.id || i.offers.iter().any(|o| o == name);
        let users: Vec<&str> = all.iter().filter(|o| o.info.id != i.id && o.info.needs.iter().any(|n| stands_for(&n.id))).map(|o| o.info.id.as_str()).collect();
        if !users.is_empty() {
            out.push(format!("Used by: {}", users.join(", ")));
        }
        match i.asked {
            Asked::First => out.push("Asked before the other plugins about what happens in the game".into()),
            Asked::Last => out.push("Asked after the other plugins about what happens in the game".into()),
            Asked::Normally => {}
        }
        if !p.commands.is_empty() {
            out.push(format!("Commands: /{}", p.commands.join(", /")));
        }
        out.extend(powers_told(p));
        out.extend(self.configs_told(id).filter(|_| typed));
        if let Some(from) = updates::source(&self.plugin_settings, i) {
            out.push(format!("Newer versions: {from}"));
        }
        out
    }

    pub(super) fn plugins_stopped(&self) -> Vec<String> {
        let list = self.plugins.runtime().map(|r| r.stopped()).unwrap_or_default();
        if list.is_empty() {
            return vec!["§7No plugin has kept anything from happening since the plugins were loaded".into()];
        }
        let mut out = vec!["What plugins kept from happening, the last first:".to_string()];
        for s in list {
            let times = if s.times == 1 { "once".into() } else { format!("{} times", s.times) };
            out.push(format!("§e{}§r: {} ({times}, last {} ago)", s.plugin, s.ev.said(), ago(s.last.elapsed().as_secs())));
        }
        out
    }

    /// Forbid a plugin, or all of them, something it may do beyond the game itself, or allow it.
    fn forbid_plugin(&mut self, id: &str, what: &str, forbid: bool) -> Vec<String> {
        let Some(rt) = self.plugins.runtime() else { return vec!["§7No plugins".into()] };
        if id != EVERY && !rt.ids().contains(id) {
            return vec![format!("§cThere is no plugin {id}")];
        }
        let Some(powers) = Powers::named(what) else {
            let all = Power::ALL.iter().map(|p| format!("{} ({})", p.name(), p.said())).collect::<Vec<_>>().join(", ");
            return vec![format!("§cWhat may be forbidden: {all}, {EVERYTHING}")];
        };
        vec![self.set_forbidden(id, powers, forbid)]
    }

    pub(super) fn set_forbidden(&self, id: &str, powers: Powers, forbid: bool) -> String {
        let folder = &self.plugin_settings.folder;
        let mut rules = Rules::read(folder);
        rules.set(id, powers, forbid);
        if let Err(e) = rules.write(folder) {
            return format!("§cCannot write down what is forbidden: {e}");
        }
        if let Some(rt) = self.plugins.runtime() {
            rt.set_rules(&rules);
        }
        match (id, forbid) {
            (EVERY, true) => format!("§eNo plugin may {}", powers.said()),
            (EVERY, false) => format!("§aPlugins may {}", powers.said()),
            (_, true) => format!("§e{id} may not {}", powers.said()),
            (_, false) => format!("§a{id} may {}", powers.said()),
        }
    }

    /// The plugins that run now and do not without this one.
    pub(super) fn needed_by(&self, id: &str) -> Vec<String> {
        let all = self.plugins.runtime().map(|r| r.standings()).unwrap_or_default();
        let gives = |p: &Standing, name: &str| p.info.id == name || p.info.offers.iter().any(|o| o == name);
        let mut gone = vec![id.to_string()];
        // (Those that need one that needs it, too.)
        while let Some(p) = all.iter().find(|p| {
            let there = |name: &str| all.iter().any(|o| o.runs && !gone.contains(&o.info.id) && gives(o, name));
            let had = |name: &str| all.iter().any(|o| o.runs && gives(o, name));
            p.runs && !gone.contains(&p.info.id) && p.info.needs.iter().any(|n| !n.optional && had(&n.id) && !there(&n.id))
        }) {
            gone.push(p.info.id.clone());
        }
        gone.split_off(1)
    }

    /// Note that a plugin is to run, or not. The next load goes by it.
    pub(super) fn switched(&self, id: &str, on: bool) -> Result<(), String> {
        let all = self.plugins.runtime().map(|r| r.standings()).unwrap_or_default();
        match all.iter().find(|p| p.info.id == id) {
            None => Err(format!("There is no plugin {id}")),
            Some(p) if p.off != on => Err(format!("{id} is {} already", if on { "on" } else { "off" })),
            Some(_) if self.plugins.reloading.is_some() => Err("The plugins are being reloaded: try again in a moment".into()),
            Some(_) => pl::switch(&self.plugin_settings, id, on),
        }
    }

    fn switch_plugin(&mut self, origin: Origin, id: &str, on: bool) {
        match self.switched(id, on) {
            Ok(()) => self.load_plugins_again(origin, false, Again::Changed),
            Err(why) => self.send_to(origin, Text::plain(format!("§c{why}"))),
        }
    }

    /// The plugins there are, as far as getting newer ones goes.
    pub(super) fn plugins_here(&self, which: impl Fn(&Standing) -> bool) -> Vec<Have> {
        let all = self.plugins.runtime().map(|r| r.standings()).unwrap_or_default();
        all.into_iter().filter(|p| which(p)).map(|p| Have { id: p.info.id, version: p.info.version, file: p.file, updates: p.info.updates, wants: p.wants }).collect()
    }

    /// A plugin, and what is updated with it.
    pub(super) fn plugins_of(&self, id: &str) -> Vec<Have> {
        let with = updates::goes_with(&self.plugin_settings, id);
        self.plugins_here(|p| p.info.id == id || with.as_ref() == Some(&p.info.id))
    }

    fn fetch_plugins(&mut self, origin: Origin, wish: Wish) {
        let by = if let Origin::Player(id) = origin { AskedBy::Player(id) } else { AskedBy::Console };
        let answer = match self.fetch_begun(by, wish) {
            Err(no) => format!("§c{no}"),
            // (RCON gets what is said by now, and nothing later.)
            Ok(answer) if by == AskedBy::Console => format!("{answer}: the log says what comes of it"),
            Ok(answer) => format!("§7{answer}"),
        };
        self.send_to(origin, Text::plain(if by == AskedBy::Console { strip_codes(&answer) } else { answer }));
    }

    /// Get plugins from the network, or ask there about newer versions, if the owner lets
    /// whoever asks for it. The game goes on meanwhile. What is being done, or why not.
    pub(super) fn fetch_begun(&mut self, by: AskedBy, wish: Wish) -> Result<String, String> {
        let trouble = wish.trouble();
        let no = match (self.plugin_settings.downloads, &wish) {
            (Downloads::Nobody, _) => Some("flint.toml says that nobody gets plugins from here ([plugins], downloads)"),
            (Downloads::Console, Wish::Get(..)) if by != AskedBy::Console => {
                Some("New plugins are got from the server's console (or flint.toml, [plugins], lets operators: downloads = \"operators\")")
            }
            (_, Wish::Look(all)) if all.is_empty() => Some("There are no plugins"),
            (_, Wish::Update(all)) if all.is_empty() => Some("There is no such plugin"),
            _ if self.plugins.fetching.is_some() => Some("That is being done already: try again in a moment"),
            _ => trouble.as_deref(),
        };
        if let Some(no) = no {
            return Err(no.into());
        }
        let answer = match &wish {
            Wish::Look(_) => "Asking for newer versions".into(),
            Wish::Update(all) if all.len() == 1 => format!("Getting {}", all[0].id),
            Wish::Update(_) => "Getting newer versions".into(),
            Wish::Get(address, _) => format!("Getting the plugin at {address}"),
            Wish::Find(_) => "Looking for plugins".into(),
        };
        let s = self.plugin_settings.clone();
        if self.plugins.start_fetching(&s, by, wish) { Ok(answer) } else { Err("That went wrong: the log says more".into()) }
    }

    /// What was got from the network is here: put it in the folder and say what came of it.
    pub(super) fn plugins_fetched(&mut self, answer: Answer, by: AskedBy) {
        let s = self.plugin_settings.clone();
        if !answer.found.is_empty() {
            return self.plugins_found(answer.found, by);
        }
        let mut lines = answer.lines;
        let mut changed = false;
        for got in answer.got {
            let here = self.plugins_here(|p| p.info.id == got.id).pop();
            match (updates::put(&s, &got, here.as_ref().map(|h| h.file.as_str())), here) {
                (Err(why), _) => lines.push(format!("§c{why}")),
                (Ok(()), here) => {
                    changed = true;
                    let before = here.as_ref().map(|h| h.wants);
                    lines.push(match here {
                        Some(h) if h.version == got.version => format!("§a{} {} is installed anew", got.id, got.version),
                        Some(h) => format!("§a{} goes from {} to {} (/plugins back {} undoes that)", got.id, h.version, got.version, got.id),
                        None => {
                            let why = got.needed_by.map(|by| format!(", since {by} needs it")).unwrap_or_default();
                            format!("§a{} {} is installed{why}", got.id, got.version)
                        }
                    });
                    if let Some(new) = powers::news(before, got.wants) {
                        lines.push(format!("§e{new} (/plugins forbid {} ... if you do not want that)", got.id));
                    }
                    lines.extend(got.notes);
                }
            }
        }
        for l in lines {
            self.tell_who_asked(by, l);
        }
        if !changed || !self.plugins.start_reload(&s, by, false, Again::Changed) {
            self.menu_done(by);
        }
    }

    /// What somebody looked for: on buttons if they wait for it with a form, else in the chat or the log.
    fn plugins_found(&mut self, found: Vec<Found>, by: AskedBy) {
        if let AskedBy::Player(id) = by
            && self.menu_found(id, &found)
        {
            return;
        }
        let may_get = by == AskedBy::Console || self.plugin_settings.downloads == Downloads::Operators;
        let projects = matches!(found[0], Found::Project { .. });
        for f in &found {
            let (line, what) = (self.found_told(f), next_of(f));
            match by {
                AskedBy::Player(id) => {
                    let line = Text::plain(line);
                    let line = match f {
                        Found::Project { .. } => line.run_on_click(&format!("/{what}")).hover(Text::plain("See which plugins are there")),
                        _ if may_get => line.suggest(&format!("/{what}")).hover(Text::plain(format!("/{what}"))),
                        _ => line.copy_on_click(&what).hover(Text::plain(format!("Copy \"{what}\" for the server's console"))),
                    };
                    self.send_to(Origin::Player(id), line);
                }
                _ => log::info!("{} ({what})", strip_codes(&line)),
            }
        }
        let more = match (projects, may_get) {
            (true, _) => "§7/plugins find <address> tells what is there",
            (_, true) => "§7/plugins get <address> [<plugin>] installs one. Get plugins from people you trust",
            _ => "§7New plugins are got from the server's console: plugins get <address> [<plugin>]",
        };
        self.tell_who_asked(by, more.into());
    }

    /// One line on something that was found.
    pub(super) fn found_told(&self, f: &Found) -> String {
        let about = |t: &str| if t.is_empty() { String::new() } else { format!(": {t}") };
        match f {
            Found::Project { address, about: said, liked } => {
                let what = if address.starts_with(updates::modrinth::START) { "downloads" } else { "stars" };
                format!("§a{address}§r{}{}", if *liked == 0 { String::new() } else { format!(" ({} {what})", many(*liked)) }, about(said))
            }
            Found::Plugin { id, version, news, .. } => {
                let here = self.plugins_here(|p| p.info.id.replace('_', "-") == id.replace('_', "-")).pop();
                let here = here.map(|h| format!(" (you have {})", h.version)).unwrap_or_default();
                let version = version.as_ref().map(|v| format!(" {v}")).unwrap_or_default();
                format!("§a{id}§r{version}{here}{}", about(news.as_deref().unwrap_or_default()))
            }
        }
    }

    /// Put the version of a plugin back that an update took the place of.
    pub(super) fn version_back(&self, id: &str) -> Result<(), String> {
        if self.plugins.reloading.is_some() || self.plugins.fetching.is_some() {
            return Err("The plugins are being changed: try again in a moment".into());
        }
        let back = |id: &str| updates::back(&self.plugin_settings, id, self.plugins_here(|p| p.info.id == id).pop().as_ref().map(|h| h.file.as_str()));
        let with = updates::goes_back_with(&self.plugin_settings, id);
        back(id)?;
        with.map_or(Ok(()), |with| back(&with))
    }

    /// Take a plugin out of the folder, and what came with it. What there is to tell.
    pub(super) fn removed(&self, id: &str) -> Result<String, String> {
        if self.plugins.reloading.is_some() || self.plugins.fetching.is_some() {
            return Err("The plugins are being changed: try again in a moment".into());
        }
        let all = self.plugins_of(id);
        if all.is_empty() {
            return Err(format!("There is no plugin {id}"));
        }
        let off: Vec<String> = self.plugins_here(|p| p.off).into_iter().map(|p| p.id).collect();
        for p in &all {
            updates::remove(&self.plugin_settings, &p.id, &p.file)?;
            // (If it comes back, it is to run.)
            if off.contains(&p.id) {
                pl::switch(&self.plugin_settings, &p.id, true)?;
            }
        }
        let names = all.iter().map(|p| p.id.as_str()).collect::<Vec<_>>().join(" and ");
        Ok(format!("{names} {} out of the plugins folder (/plugins back {id} undoes that)", if all.len() == 1 { "is" } else { "are" }))
    }

    fn remove_plugin(&mut self, origin: Origin, id: &str) {
        match self.removed(id) {
            Ok(done) => {
                self.send_to(origin, Text::plain(done));
                self.load_plugins_again(origin, false, Again::Changed);
            }
            Err(why) => self.send_to(origin, Text::plain(format!("§c{why}"))),
        }
    }

    fn plugin_back(&mut self, origin: Origin, id: &str) {
        match self.version_back(id) {
            Ok(()) => self.load_plugins_again(origin, false, Again::Changed),
            Err(why) => self.send_to(origin, Text::plain(format!("§c{why}"))),
        }
    }

    /// Tell whoever asked for something how it went, later on: in the chat, or in the form they
    /// wait with.
    pub(super) fn tell_who_asked(&mut self, by: AskedBy, line: String) {
        match by {
            AskedBy::Player(id) if self.menu_hears(id, &line) => {}
            AskedBy::Player(id) => self.send_to(Origin::Player(id), Text::plain(line)),
            _ => log::info!("{}", strip_codes(&line)),
        }
    }

    /// Make the plugins in the folder ready, to look at what they would change or to put
    /// them in the place of the ones there are. A plugin that changed takes most of a second:
    /// the game does not wait for that, and the plugins there are go on until it is done.
    fn load_plugins_again(&mut self, origin: Origin, only_look: bool, again: Again) {
        if self.plugins.busy() {
            return;
        }
        let by = if let Origin::Player(id) = origin { AskedBy::Player(id) } else { AskedBy::Console };
        if let Err(why) = self.reload_begun(by, only_look, again) {
            self.send_to(origin, Text::plain(format!("§c{why}")));
        } else if by == AskedBy::Console {
            // (RCON gets what is said by now, and nothing later.)
            let what = if only_look {
                "Checking the plugins folder: the log says what it would change"
            } else {
                "Reloading the plugins: the log says when it is done"
            };
            self.send_to(origin, Text::plain(what));
        }
    }

    pub(super) fn reload_begun(&mut self, by: AskedBy, only_look: bool, again: Again) -> Result<(), String> {
        let s = self.plugin_settings.clone();
        if self.plugins.start_reload(&s, by, only_look, again) { Ok(()) } else { Err("The plugins are being reloaded already".into()) }
    }

    /// A file in the plugins folder changed (`[plugins] watch`): that plugin starts anew.
    pub(super) fn plugins_folder_changed(&mut self) {
        log::info!("The plugins folder changed: loading what is new there");
        let s = self.plugin_settings.clone();
        self.plugins.start_reload(&s, AskedBy::Folder, false, Again::Changed);
    }

    /// Wait for plugins that are being made ready and put them to use at once (`flint --test-plugin`:
    /// that takes no time of the game there).
    pub(super) fn plugins_made_ready_now(&mut self) {
        while self.plugins.reloading.is_some() {
            match self.plugins.reload_ready() {
                Some((made, asked)) => self.plugins_made_ready(made, asked),
                None => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
    }

    /// The plugins in the folder are ready: say what they would change, or let them in.
    pub(super) fn plugins_made_ready(&mut self, mut made: Option<pl::Fresh>, asked: pl::Reloading) {
        if !asked.only_look {
            return self.reload_plugins(made, asked.by, &asked.again);
        }
        let rt = self.plugins.runtime();
        let mut lines = match &made {
            Some(m) => m.ready.compare(rt),
            None => rt.iter().flat_map(|r| r.standings()).filter(|p| p.runs).map(|p| format!("§e{} {} is gone", p.info.id, p.info.version)).collect(),
        };
        if made.as_ref().is_some_and(|m| m.restart) {
            lines.push("§eWhat plugins add to the game (items, blocks, sounds, recipes, loot, ores, land) changes with the next start of the server".into());
        }
        if let Some(m) = made.as_mut().filter(|_| crate::game::plugin_packs::settled()) {
            let packs = crate::game::plugin_packs::fit(std::mem::take(&mut m.packs));
            lines.extend(plugin_reload::data_packs_wait(&packs).map(|w| format!("§e{w}")));
            if packs.differ {
                lines.push("§eFunctions, recipes, loot and the like in the plugins' data packs change at once".into());
            }
        }
        if lines.is_empty() {
            lines.push(match self.plugins.troubles().is_empty() {
                true => "§aNothing would change: the plugins that run are the ones in the folder, and they go together".into(),
                false => "§eNothing would change. /plugins says what is wrong with the ones there are".into(),
            });
        } else {
            lines.insert(0, "What /plugins reload would do:".into());
            // (Who only starts anew because of another one is news to the owner.)
            let which = made.as_ref().zip(rt).map(|(m, rt)| rt.renewal(&m.rt, &Again::Changed)).filter(|r| !r.stay.is_empty());
            lines.extend(which.map(|r| format!("§7That starts all plugins anew. What /plugins reload changed would do: {}", plugin_reload::told(&r, false))));
        }
        for l in lines {
            self.tell_who_asked(asked.by, l);
        }
    }

    /// Tell an owner who joins that plugins need a look: nobody reads the log every day.
    pub(super) fn tell_of_plugin_troubles(&mut self, id: i32) {
        if self.level_of(id) < 4 {
            return;
        }
        let n = self.plugins.troubles().len();
        if n > 0 {
            let what =
                if n == 1 { "A plugin is not running as it should".to_string() } else { format!("{n} plugins or plugin files are not running as they should") };
            self.send_to(Origin::Player(id), Text::plain(format!("§e{what}: /plugins says why")));
        }
    }
}
