//! Whom a typed name means. For a name nobody here knows vanilla asks Mojang
//! (`CachedUserNameToIdResolver`), and its game stands still until the answer is there. Here the
//! command waits beside the game, and runs once Mojang has answered.
//!
//! Bedrock players have accounts of another kind: nobody can be asked for them, but whoever knocked
//! is remembered, also when the whitelist turned them away. A Java and a Bedrock player may have the
//! same name; then the command wants to know which one: `java:Name`, `bedrock:Name` or a UUID.

use super::admin::offline_uuid;
use super::*;
use crate::game::chat::SignedArgs;
use serde_json::Value;
use tokio::sync::oneshot;

/// What is known about a name.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::game::sim) enum Who {
    Known(Uuid, String),
    /// Mojang has to be asked.
    Ask(String),
    /// There is no such player.
    Nobody,
    /// Mojang could not be asked.
    Unanswered,
    /// A Java and a Bedrock player have this name.
    Two(String),
}

/// What Mojang said about a name.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::game::sim) enum Answer {
    Is(Uuid, String),
    Nobody,
    Unanswered,
}

/// A command that may have to wait for an answer.
pub(in crate::game::sim) enum Job {
    Typed { id: i32, line: String, signed: SignedArgs },
    Server { line: String, rcon: bool, reply: oneshot::Sender<Vec<String>> },
    Management { method: &'static str, param: Option<Value>, conn: u32, reply: oneshot::Sender<crate::management::RpcResult> },
}

impl Job {
    /// What one and the same sends is done in its order.
    fn from(&self) -> Option<Origin> {
        match self {
            Job::Typed { id, .. } => Some(Origin::Player(*id)),
            Job::Server { rcon, .. } => Some(if *rcon { Origin::Rcon } else { Origin::Console }),
            Job::Management { .. } => None,
        }
    }
}

/// Commands that wait, and the names Mojang is being asked about.
#[derive(Default)]
pub(in crate::game::sim) struct Waiting {
    jobs: std::collections::VecDeque<Job>,
    asked: Vec<String>,
}

/// The lists whose entries are taken off by name: who is on one of them is known.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::game::sim) enum Among {
    Everybody,
    Operators,
    Allowed,
    Banned,
}

impl Among {
    fn of(path: &[&str]) -> Among {
        match path {
            ["deop", ..] => Among::Operators,
            ["pardon", ..] => Among::Banned,
            ["whitelist", "remove", ..] => Among::Allowed,
            _ => Among::Everybody,
        }
    }
}

/// A Bedrock account: made of the Xbox account's number, where Java's are dice (online) or made
/// of the name (offline).
pub(in crate::game::sim) fn is_bedrock(uuid: Uuid, name: &str) -> bool {
    uuid.get_version_num() != 4 && uuid != offline_uuid(name) && uuid != offline_uuid(&name.to_lowercase())
}

/// Vanilla `StringUtil.isValidPlayerName`: what may be a Java player's name.
pub(super) fn java_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= 16 && !name.chars().any(|c| (c as u32) <= 32 || (c as u32) >= 127)
}

/// A player's name as it was typed.
struct Typed<'a> {
    edition: Option<Edition>,
    name: &'a str,
    uuid: Option<Uuid>,
}

impl Typed<'_> {
    fn read(typed: &str) -> Typed<'_> {
        let (edition, name) = match typed.split_once(':') {
            Some((e, n)) if e.eq_ignore_ascii_case("java") => (Some(Edition::Java), n),
            Some((e, n)) if e.eq_ignore_ascii_case("bedrock") => (Some(Edition::Bedrock), n),
            _ => (None, typed),
        };
        Typed { edition, name, uuid: Uuid::parse_str(typed).ok() }
    }

    /// The first of an edition that has the name.
    fn find<'b>(&self, mut among: impl Iterator<Item = (Uuid, &'b str)>, bedrock: bool) -> Option<(Uuid, String)> {
        among.find(|(u, n)| n.eq_ignore_ascii_case(self.name) && is_bedrock(*u, n) == bedrock).map(|(u, n)| (u, n.to_string()))
    }

    /// Which of the two it is.
    fn pick(&self, java: Option<(Uuid, String)>, bedrock: Option<(Uuid, String)>) -> Option<Who> {
        let (uuid, name) = match (self.edition, java, bedrock) {
            (None, Some(_), Some(_)) => return Some(Who::Two(self.name.to_string())),
            (None, java, bedrock) => java.or(bedrock)?,
            (Some(Edition::Java), java, _) => java?,
            (Some(Edition::Bedrock), _, bedrock) => bedrock?,
        };
        Some(Who::Known(uuid, name))
    }
}

/// How many who were turned away are remembered.
const TURNED_AWAY: usize = 100;

impl Admin {
    /// Somebody the whitelist did not let in: whoever adds them now means this account.
    pub fn turned_away(&mut self, uuid: Uuid, name: &str) {
        self.knocked.retain(|k| k.0 != uuid);
        self.knocked.insert(0, (uuid, name.to_string()));
        self.knocked.truncate(TURNED_AWAY);
    }

    /// Whom `typed` means among the entries of a list.
    fn listed(&self, typed: &str, among: Among) -> Option<Who> {
        let entries: Vec<(Uuid, &str)> = match among {
            Among::Everybody => return None,
            Among::Operators => self.ops.iter().map(|o| (o.uuid, &*o.name)).collect(),
            Among::Allowed => self.whitelist.iter().map(|w| (w.0, &*w.1)).collect(),
            Among::Banned => self.bans.iter().map(|b| (b.uuid.unwrap_or_default(), &*b.target)).collect(),
        };
        let typed = Typed::read(typed);
        if let Some(e) = typed.uuid.and_then(|u| entries.iter().find(|e| e.0 == u)) {
            return Some(Who::Known(e.0, e.1.to_string()));
        }
        typed.pick(typed.find(entries.iter().copied(), false), typed.find(entries.iter().copied(), true))
    }

    /// Whom `typed` means: a name, `java:` or `bedrock:` and a name, or the UUID of somebody known.
    pub fn who(&self, typed: &str, among: Among) -> Who {
        if let Some(w) = self.listed(typed, among) {
            return w;
        }
        let typed = Typed::read(typed);
        let joined = || self.cache.iter().map(|k| (k.uuid, &*k.name));
        let knocked = || self.knocked.iter().map(|k| (k.0, &*k.1));
        if let Some((uuid, n)) = typed.uuid.and_then(|u| joined().chain(knocked()).find(|k| k.0 == u)) {
            return Who::Known(uuid, n.to_string());
        }
        let online = self.settings.online_mode;
        let answer = self.answers.iter().find(|a| a.0.eq_ignore_ascii_case(typed.name)).map(|a| &a.1);
        // (Names of accounts change: one seen long ago is asked for again.)
        let now = super::admin::now_secs();
        let fresh = || self.cache.iter().filter(|k| !online || k.until > now).map(|k| (k.uuid, &*k.name));
        let java = match answer {
            Some(Answer::Is(u, n)) => Some((*u, n.clone())),
            Some(Answer::Nobody) => None,
            Some(Answer::Unanswered) => typed.find(joined(), false),
            None => typed.find(fresh(), false),
        }
        .or_else(|| typed.find(knocked(), false));
        let here = typed.find(joined(), true);
        let may_ask = online && typed.edition != Some(Edition::Bedrock) && java_name(typed.name) && java.is_none() && !self.settings.services_server.is_empty();
        // (A Bedrock player who has played here is meant, if no Java player of the name has.)
        if may_ask && answer.is_none() && (typed.edition.is_some() || here.is_none() || typed.find(joined(), false).is_some()) {
            return Who::Ask(typed.name.to_lowercase());
        }
        // (While Mojang is silent a stranger who took a Java player's name and knocked is not taken
        // for that player.)
        let unsure = may_ask && typed.edition.is_none() && answer == Some(&Answer::Unanswered);
        let bedrock = here.or_else(|| typed.find(knocked(), true).filter(|_| !unsure));
        match typed.pick(java, bedrock) {
            Some(w) => w,
            None if may_ask && answer == Some(&Answer::Unanswered) => Who::Unanswered,
            None if online || typed.edition == Some(Edition::Bedrock) => Who::Nobody,
            // Vanilla's offline name lookup keys names in lower case.
            None => {
                let lower = typed.name.to_lowercase();
                Who::Known(offline_uuid(&lower), lower)
            }
        }
    }

    /// The account of a name, if it can be told without asking Mojang; vanilla remembers it.
    pub fn profile_of(&mut self, name: &str) -> Option<(Uuid, String)> {
        let Who::Known(uuid, name) = self.who(name, Among::Everybody) else { return None };
        if !self.cache.iter().any(|k| k.uuid == uuid) && !self.knocked.iter().any(|k| k.0 == uuid) {
            self.remember(uuid, &name);
        }
        Some((uuid, name))
    }

    /// How a command names this player so that nobody else is meant.
    pub fn typed_name(&self, uuid: Uuid, name: &str) -> String {
        let bedrock = is_bedrock(uuid, name);
        if name.contains(' ') {
            return suggest::quoted(name);
        }
        let twin = self.cache.iter().map(|k| (k.uuid, &k.name)).chain(self.knocked.iter().map(|k| (k.0, &k.1))).any(|(u, n)| n.eq_ignore_ascii_case(name) && is_bedrock(u, n) != bedrock);
        match bedrock {
            true if twin || self.settings.online_mode && java_name(name) => format!("bedrock:{name}"),
            false if twin => format!("java:{name}"),
            _ => name.to_string(),
        }
    }
}

impl Sim {
    /// The players a line names that Mojang has to be asked about.
    fn unknown_names(&self, job: &Job) -> Vec<String> {
        if !self.cmd.admin.settings.online_mode {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut ask = |typed: &str, among: Among| {
            if self.player_by_name(typed).is_none()
                && let Who::Ask(name) = self.cmd.admin.who(typed, among)
                && !out.contains(&name)
            {
                out.push(name);
            }
        };
        let (line, src) = match job {
            Job::Typed { id, line, .. } => (line, self.player_source(*id)),
            Job::Server { line, rcon, .. } => (line, Some(self.server_source(if *rcon { Origin::Rcon } else { Origin::Console }))),
            Job::Management { param, .. } => {
                // (`PlayerDto`s: those with a name and no id.)
                let mut left: Vec<&Value> = param.iter().collect();
                while let Some(v) = left.pop() {
                    match v {
                        Value::Array(a) => left.extend(a),
                        Value::Object(o) => {
                            if let (Some(name), None) = (o.get("name").and_then(Value::as_str), o.get("id")) {
                                ask(name, Among::Everybody);
                            }
                            left.extend(o.values());
                        }
                        _ => {}
                    }
                }
                return out;
            }
        };
        let Some(src) = src.filter(|_| ["op ", "ban ", "pardon ", "whitelist "].iter().any(|w| line.contains(w))) else { return out };
        let line = line.strip_prefix('/').unwrap_or(line);
        if let Ok(stages) = dispatch::parse(tree(), line, &ParseCtx::new(src.level)) {
            for stage in &stages {
                for (_, arg) in &stage.args {
                    if let Arg::Profiles(s) = arg
                        && let crate::command::selector::Target::Name(n) = &s.target
                    {
                        ask(n, Among::of(&stage.words));
                    }
                }
            }
        }
        out
    }

    /// Run a command somebody sent, now or once it is known who is meant.
    pub(in crate::game::sim) fn take_job(&mut self, mut job: Job) {
        if let Job::Typed { line, .. } | Job::Server { line, .. } = &mut job
            && let Some(whole) = self.whole_names(line)
        {
            *line = whole;
        }
        if self.cmd.waiting.jobs.is_empty() && self.unknown_names(&job).is_empty() {
            return self.do_job(job);
        }
        self.cmd.waiting.jobs.push_back(job);
        self.go_on_waiting();
    }

    fn do_job(&mut self, job: Job) {
        match job {
            Job::Typed { id, line, signed } => {
                self.cmd.signed = signed;
                self.player_command(id, &line);
            }
            Job::Server { line, rcon, reply } => {
                self.cmd.typed = !rcon;
                let out = self.console_command(&line, rcon);
                self.cmd.typed = false;
                let _ = reply.send(out);
            }
            Job::Management { method, param, conn, reply } => {
                let out = self.management(method, param, conn);
                let _ = reply.send(out);
            }
        }
    }

    /// Run what waits for no answer any more, and nothing before what came earlier from the same.
    fn go_on_waiting(&mut self) {
        let mut held: Vec<Origin> = Vec::new();
        let mut i = 0;
        while let Some(job) = self.cmd.waiting.jobs.get(i) {
            let from = job.from();
            if from.is_some_and(|o| held.contains(&o)) {
                i += 1;
                continue;
            }
            let names = self.unknown_names(job);
            if names.is_empty() {
                if let Some(job) = self.cmd.waiting.jobs.remove(i) {
                    self.do_job(job);
                }
                continue;
            }
            self.ask_mojang(names);
            held.extend(from);
            i += 1;
        }
        // As in vanilla, a name nobody has is asked for again the next time.
        if self.cmd.waiting.jobs.is_empty() {
            self.cmd.admin.answers.clear();
        }
    }

    /// Ask Mojang whose names these are, beside the game.
    pub(in crate::game::sim) fn ask_mojang(&mut self, mut names: Vec<String>) {
        names.retain(|n| !self.cmd.waiting.asked.contains(n));
        if names.is_empty() {
            return;
        }
        self.cmd.waiting.asked.extend(names.iter().cloned());
        let later = self.cmd.prof.asking(names.len());
        let services = self.cmd.admin.settings.services_server.clone();
        std::thread::spawn(move || {
            for name in names {
                let answer = super::profiling::mojang::account(&services, &name);
                later.lock().push(super::profiling::Later::Who(name, answer));
            }
        });
    }

    /// Mojang has answered.
    pub(in crate::game::sim) fn mojang_said(&mut self, name: String, answer: Result<Option<(Uuid, String)>, String>) {
        self.cmd.waiting.asked.retain(|n| *n != name);
        let answer = match answer {
            Ok(Some((uuid, real))) => {
                self.cmd.admin.remember(uuid, &real);
                Answer::Is(uuid, real)
            }
            Ok(None) => Answer::Nobody,
            Err(e) => {
                log::warn!("Could not ask Mojang who {name} is: {e}");
                Answer::Unanswered
            }
        };
        self.cmd.admin.answers.push((name, answer));
        self.go_on_waiting();
    }

    /// The account a command's argument means (`GameProfileArgument`), or why there is none.
    ///
    /// Whoever is made an operator can do anything here, and a Bedrock player may be called what
    /// somebody else is called on Java: `/op` wants to hear that the Bedrock player is meant.
    pub(in crate::game::sim) fn named_account(&mut self, typed: &str, path: &[&str]) -> CResult<(Uuid, String)> {
        let (uuid, name) = self.account_of(typed, path)?;
        let told = Typed::read(typed);
        // (Every account's UUID says how it was made. Those of the tests' players do not.)
        let account = uuid.get_version_num() != 0;
        if path.first() == Some(&"op") && account && self.cmd.admin.settings.online_mode && told.edition.is_none() && told.uuid.is_none() && is_bedrock(uuid, &name) && java_name(&name) {
            return Err(CmdError::new(Text::plain(format!("{name} is a Bedrock player here. If you mean them, type bedrock:{name}. A Java player of that name is java:{name}"))));
        }
        Ok((uuid, name))
    }

    fn account_of(&mut self, typed: &str, path: &[&str]) -> CResult<(Uuid, String)> {
        let among = Among::of(path);
        let who = self.cmd.admin.who(typed, among);
        // Who is here is meant, unless somebody else of the name is known too, or on the list it is
        // about.
        if let Some(p) = self.player_by_name(typed).and_then(|id| self.players.get(&id))
            && !matches!(who, Who::Two(_))
        {
            let (uuid, name) = (p.snap.uuid, p.snap.name.to_string());
            let a = &self.cmd.admin;
            let listed = match among {
                Among::Everybody => true,
                Among::Operators => a.is_op(uuid, &name),
                Among::Allowed => a.is_whitelisted(uuid, &name),
                Among::Banned => a.ban(uuid, &name).is_some(),
            };
            if listed || !matches!(a.listed(typed, among), Some(Who::Known(..))) {
                return Ok((uuid, name));
            }
        }
        match who {
            Who::Known(uuid, name) => {
                if among == Among::Everybody {
                    self.cmd.admin.profile_of(typed);
                }
                Ok((uuid, name))
            }
            Who::Nobody => Err(CmdError::key("argument.player.unknown")),
            Who::Unanswered => Err(CmdError::new(Text::plain(format!("Mojang did not answer who {typed} is. Please try again in a moment")))),
            // (A function, a command block or a plugin: nothing waits for the answer.)
            Who::Ask(name) => {
                self.ask_mojang(vec![name]);
                Err(CmdError::new(Text::plain(format!("Mojang is being asked who {typed} is. Please try again in a moment"))))
            }
            Who::Two(name) => Err(CmdError::new(Text::plain(format!("There are two players called {name}. Type java:{name} or bedrock:{name}")))),
        }
    }

    /// The line with quotes around the first player's name, if that is one with a blank typed as
    /// it is: `op Two Words`.
    fn whole_names(&self, line: &str) -> Option<String> {
        let bare = line.strip_prefix('/').unwrap_or(line);
        let command = ["op ", "deop ", "ban ", "pardon ", "whitelist add ", "whitelist remove "].into_iter().find(|c| bare.starts_with(c))?;
        let typed = &bare[command.len()..];
        if !typed.contains(' ') || typed.starts_with(['@', '"']) {
            return None;
        }
        let a = &self.cmd.admin;
        let names = || self.players.all().map(|p| &*p.snap.name).chain(a.cache.iter().map(|k| &*k.name)).chain(a.knocked.iter().map(|k| &*k.1)).chain(a.ops.iter().map(|o| &*o.name)).chain(a.whitelist.iter().map(|w| &*w.1)).chain(a.bans.iter().map(|b| &*b.target));
        let first = typed.split(' ').next()?;
        if names().any(|n| n.eq_ignore_ascii_case(first)) {
            return None;
        }
        let here = |n: &&str| n.contains(' ') && typed.get(..n.len()).is_some_and(|t| t.eq_ignore_ascii_case(n)) && matches!(typed[n.len()..].chars().next(), None | Some(' '));
        let name = names().filter(here).max_by_key(|n| n.len())?;
        Some(format!("{command}{}{}", suggest::quoted(name), &typed[name.len()..]))
    }

    /// After a Bedrock player was given something by a name that a Java player may have too.
    pub(super) fn say_edition(&mut self, src: &Source, uuid: Uuid, name: &str) {
        if self.cmd.admin.settings.online_mode && is_bedrock(uuid, name) && java_name(name) {
            ok!(self, src, Text::plain(format!("(This is the Bedrock player {name}. A Java player of that name is java:{name}.)")), false);
        }
    }
}
