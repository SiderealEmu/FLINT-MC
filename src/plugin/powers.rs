//! What a plugin may do beyond the game itself: type commands as the console, ban players, make
//! operators. The owner sees in `/plugins <plugin>` what a plugin is able to ask for, and forbids
//! what it should not do (`/plugins forbid`), which `forbidden.txt` in the plugins folder keeps.
//!
//! What a plugin can ask for is what its file says it calls. Plugins in JavaScript and Python say
//! that they may call everything, so of those one learns only what they have done.

use std::collections::BTreeMap;
use std::path::Path;

/// The file that keeps what the owner forbids, in the plugins folder.
const FILE: &str = "forbidden.txt";
/// Stands for every plugin in `/plugins forbid` and in the file.
pub const EVERY: &str = "all";
/// Stands for every power there.
pub const EVERYTHING: &str = "everything";
/// A plugin whose file names more calls than this says nothing by it.
const MOST_CALLS: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Power {
    Commands,
    Operators,
    Bans,
    Settings,
    Worlds,
    Away,
    Addresses,
    Transfers,
    Network,
}

impl Power {
    pub const ALL: [Power; 9] =
        [Power::Commands, Power::Operators, Power::Bans, Power::Settings, Power::Worlds, Power::Away, Power::Addresses, Power::Transfers, Power::Network];

    /// The word for it in `/plugins forbid`, what it lets a plugin do (after "it may"), and the
    /// calls of the plugin API it takes.
    fn about(self) -> (&'static str, &'static str, &'static [&'static str]) {
        match self {
            Power::Commands => ("commands", "type any command, as the console or as a player", &["run-command", "run-command-as", "run-quietly"]),
            Power::Operators => ("operators", "make operators and change permissions", &["set-operator", "set-group", "remove-group", "set-member"]),
            Power::Bans => ("bans", "kick and ban players and change the allow list", &["kick", "add-ban", "lift-ban", "set-allowed"]),
            Power::Settings => ("settings", "change server settings and game rules", &["set-server-setting", "set-game-rule"]),
            Power::Worlds => ("worlds", "make worlds of its own", &["create-world"]),
            Power::Away => {
                ("away", "look into and change what players have who are away", &["away-items", "set-away-slot", "open-away-items", "move-away-player"])
            }
            Power::Addresses => ("addresses", "see players' internet addresses", &["player-address"]),
            Power::Transfers => ("transfers", "send players to other servers", &["transfer"]),
            Power::Network => ("network", "use the network, as far as flint.toml lets it", &["http-send", "socket-open", "tcp-connect", "tcp-listen"]),
        }
    }

    pub fn name(self) -> &'static str {
        self.about().0
    }

    pub fn said(self) -> &'static str {
        self.about().1
    }
}

/// What the owner should know of a plugin that is new, or of its newer version: what it may ask for
/// that the one before (`before`, if there is one) did not.
pub fn news(before: Option<Option<Powers>>, now: Option<Powers>) -> Option<String> {
    let known = before.flatten();
    match now {
        Some(now) => Some(now.without(known.unwrap_or_default())).filter(|n| !n.is_empty() && before != Some(None)).map(|n| {
            let new = if known.is_some() { "New: it" } else { "It" };
            format!("{new} may {}", n.said())
        }),
        None => before.is_none().then(|| "Its file does not tell what it may do beyond the game itself".into()),
    }
}

/// Some of the powers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Powers(u16);

impl Powers {
    pub const NONE: Powers = Powers(0);

    pub fn has(self, p: Power) -> bool {
        self.0 & 1 << p as u8 != 0
    }

    /// With this one as well: whether it is new.
    pub fn add(&mut self, p: Power) -> bool {
        let new = !self.has(p);
        self.0 |= 1 << p as u8;
        new
    }

    pub fn and(self, other: Powers) -> Powers {
        Powers(self.0 | other.0)
    }

    pub fn without(self, other: Powers) -> Powers {
        Powers(self.0 & !other.0)
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Power> {
        Power::ALL.into_iter().filter(move |p| self.has(*p))
    }

    /// In words, after "it may".
    pub fn said(self) -> String {
        self.iter().map(Power::said).collect::<Vec<_>>().join("; ")
    }

    /// By the owner's word for one of them, or for all.
    pub fn named(name: &str) -> Option<Powers> {
        if name == EVERYTHING {
            return Some(Power::ALL.into_iter().collect());
        }
        Power::ALL.into_iter().find(|p| p.name() == name).map(|p| [p].into_iter().collect())
    }

    /// Those that a plugin's file calls something of, by the names of all it calls. None: it
    /// calls everything there is, which says nothing about it.
    pub fn of_calls(calls: &[String]) -> Option<Powers> {
        (calls.len() <= MOST_CALLS).then(|| Powers::of_those(|call| calls.iter().any(|x| x == call)))
    }

    /// Those that need a call for which `named` is true.
    pub fn of_those(named: impl Fn(&str) -> bool) -> Powers {
        Power::ALL.into_iter().filter(|p| p.about().2.iter().any(|call| named(call))).collect()
    }
}

impl FromIterator<Power> for Powers {
    fn from_iter<T: IntoIterator<Item = Power>>(all: T) -> Powers {
        let mut out = Powers::NONE;
        all.into_iter().for_each(|p| drop(out.add(p)));
        out
    }
}

/// What the owner has said about each plugin, and about all of them (`EVERY`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules(BTreeMap<String, Rule>);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rule {
    forbidden: Powers,
    /// Allowed although it is forbidden to all.
    allowed: Powers,
}

impl Rules {
    pub fn read(folder: &Path) -> Rules {
        let text = std::fs::read_to_string(folder.join(FILE)).unwrap_or_default();
        let mut rules = Rules::default();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let words: Vec<&str> = line.split_whitespace().collect();
            let known = match words[..] {
                [way @ ("forbid" | "allow"), id, power] => Powers::named(power).map(|p| rules.note(id, p, way == "forbid")),
                _ => None,
            };
            if known.is_none() {
                log::warn!("{FILE} in the plugins folder: this line says nothing: {line}");
            }
        }
        rules
    }

    fn note(&mut self, id: &str, powers: Powers, forbid: bool) {
        let rule = self.0.entry(id.into()).or_default();
        let (more, less) = if forbid { (&mut rule.forbidden, &mut rule.allowed) } else { (&mut rule.allowed, &mut rule.forbidden) };
        (*more, *less) = (more.and(powers), less.without(powers));
    }

    /// The owner forbids or allows something, to one plugin or to all.
    pub fn set(&mut self, id: &str, powers: Powers, forbid: bool) {
        self.note(id, powers, forbid);
        if id == EVERY {
            // (All means all: what was said about one of them before counts no more.)
            for rule in self.0.values_mut() {
                *rule =
                    if forbid { Rule { allowed: rule.allowed.without(powers), ..*rule } } else { Rule { forbidden: rule.forbidden.without(powers), ..*rule } };
            }
        }
        // What is allowed anyway need not be said.
        let all = self.0.get(EVERY).map_or(Powers::NONE, |r| r.forbidden);
        for rule in self.0.values_mut() {
            rule.allowed = rule.allowed.iter().filter(|p| all.has(*p)).collect();
        }
        self.0.retain(|_, r| *r != Rule::default());
    }

    /// What a plugin may not do.
    pub fn forbidden(&self, id: &str) -> Powers {
        let of = |id: &str| self.0.get(id).copied().unwrap_or_default();
        of(EVERY).forbidden.without(of(id).allowed).and(of(id).forbidden)
    }

    pub fn write(&self, folder: &Path) -> std::io::Result<()> {
        let mut text = String::from("# What plugins may not do (/plugins forbid <plugin> <what>, /plugins allow <plugin> <what>).\n");
        for (id, rule) in &self.0 {
            for (way, powers) in [("forbid", rule.forbidden), ("allow", rule.allowed)] {
                powers.iter().for_each(|p| text.push_str(&format!("{way} {id} {}\n", p.name())));
            }
        }
        crate::files::replace(&folder.join(FILE), text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(names: &str) -> Powers {
        names.split_whitespace().flat_map(|n| Powers::named(n).unwrap().iter()).collect()
    }

    #[test]
    fn what_is_said_of_one_plugin_goes_before_what_is_said_of_all() {
        let folder = std::env::temp_dir().join(format!("flint-powers-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut r = Rules::read(&folder);
        assert_eq!(r.forbidden("bank"), Powers::NONE);
        r.set("bank", named("operators bans"), true);
        r.set(EVERY, named("commands"), true);
        r.set("staff", named("commands"), false);
        assert_eq!([r.forbidden("bank"), r.forbidden("staff"), r.forbidden("shop")], [named("commands operators bans"), Powers::NONE, named("commands")]);
        r.write(&folder).unwrap();
        assert_eq!(Rules::read(&folder), r);
        let text = std::fs::read_to_string(folder.join(FILE)).unwrap();
        assert_eq!(text.lines().skip(1).collect::<Vec<_>>(), ["forbid all commands", "forbid bank operators", "forbid bank bans", "allow staff commands"]);
        // All means all, and nothing is kept that says nothing.
        r.set(EVERY, named("commands bans"), true);
        assert_eq!([r.forbidden("staff"), r.forbidden("bank")], [named("commands bans"), named("commands operators bans")]);
        r.set(EVERY, named(EVERYTHING), false);
        assert_eq!(r, Rules::default());
        std::fs::write(folder.join(FILE), "# a note\n\nforbid bank everything\nforbid shop dancing\nshop\n").unwrap();
        let r = Rules::read(&folder);
        assert_eq!([r.forbidden("bank"), r.forbidden("shop")], [named(EVERYTHING), Powers::NONE]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Every call named here is one of the plugin API's, or a plugin could make it unnoticed.
    #[test]
    fn powers_name_calls_there_are() {
        let api = include_str!("../../plugin-sdk/wit/flint.wit");
        for call in Power::ALL.iter().flat_map(|p| p.about().2) {
            assert!(api.contains(&format!("\n    {call}: func(")), "{call}");
        }
    }

    /// And each of them asks whether the plugin may.
    #[test]
    fn every_call_asks_first() {
        // (Git may have written the file with Windows' line ends.)
        let code = include_str!("runtime.rs").replace("\r\n", "\n");
        let calls = code.split_once("impl server::Host for State {").unwrap().1;
        for p in Power::ALL {
            for call in p.about().2 {
                let code = calls.split_once(&format!("\n    fn {}(", call.replace('-', "_"))).unwrap_or_else(|| panic!("no {call}")).1;
                let code = &code[..code.find("\n    }\n").unwrap()];
                assert!(code.contains(&format!("self.may(Power::{p:?})")), "{call} does not ask");
            }
        }
    }

    #[test]
    fn who_names_every_call_says_nothing() {
        let calls = |n: usize| (0..n).map(|i| format!("call-{i}")).chain(["kick".to_string()]).collect::<Vec<_>>();
        assert_eq!([Powers::of_calls(&calls(3)), Powers::of_calls(&calls(400))], [Some(named("bans")), None]);
    }

    #[test]
    fn the_owner_hears_of_what_a_newer_version_wants() {
        let (none, bans, both) = (Some(Powers::NONE), Some(named("bans")), Some(named("bans operators")));
        let told = |before, now| news(before, now).unwrap_or_default();
        assert_eq!(told(None, both), "It may make operators and change permissions; kick and ban players and change the allow list");
        assert_eq!(told(Some(bans), both), "New: it may make operators and change permissions");
        assert_eq!([told(Some(both), bans), told(None, none), told(Some(None), both), told(Some(None), None)], [""; 4]);
        assert!(told(None, None).starts_with("Its file does not tell"));
    }
}
