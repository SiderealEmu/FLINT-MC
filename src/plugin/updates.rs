//! Plugins from the network, when the owner asks for them: `/plugins get`, `updates`, `update`
//! and `back`. Nothing here happens by itself, and nobody is told which plugins a server has.
//!
//! Where a plugin's newer versions are is written in `sources.txt` in the plugins folder (it is
//! where the owner got it from), or else the plugin says it itself (`info`: `updates`). It is a
//! place on GitHub whose releases have the plugin's file, a small file that names the newest
//! version, or the plugin's file alone.
//!
//! All that takes time is done on a thread of its own: asking, loading the file down, making it
//! ready to run and seeing what it says it is. The game only moves files (`put`, `back`), and
//! keeps the version that was there before.

use super::net::public;
use super::powers::Powers;
use super::{AskedBy, Ready, Settings, fit, valid_name};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

/// The file that says where each plugin was got from, in the plugins folder.
const SOURCES: &str = "sources.txt";
/// The folder in it with the version of each plugin that was there before. (No plugin's own
/// folder: those have no dot in their names.)
const BEFORE: &str = "previous.versions";
/// Where files are put while they are looked at, in that folder.
const NEW: &str = "new";

/// The biggest plugin file, and the biggest answer to a question.
const FILE_MAX: u64 = 256 << 20;
const ANSWER_MAX: u64 = 4 << 20;
const FILE_TIME: Duration = Duration::from_secs(600);
const ANSWER_TIME: Duration = Duration::from_secs(20);

/// A place to get a plugin from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    /// `github:owner/name`: the newest release there.
    Releases(String),
    /// A file that names the newest version.
    List(String),
    /// The plugin's file itself.
    File(String),
}

impl Place {
    fn read(text: &str) -> Result<Place, String> {
        let text = text.trim();
        let on_github =
            text.strip_prefix("github:").or_else(|| text.strip_prefix("https://github.com/")).map(|r| r.trim_end_matches('/').trim_end_matches(".git"));
        if let Some(repo) = on_github
            && repo.split('/').count() == 2
        {
            let good = |part: &str| !part.is_empty() && !part.starts_with('.') && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
            return if repo.split('/').all(good) { Ok(Place::Releases(repo.into())) } else { Err(format!("{text} is no place on GitHub")) };
        }
        let uri: Uri = text.parse().map_err(|_| format!("{text} is no address"))?;
        if !matches!(uri.scheme_str(), Some("https" | "http")) || uri.host().is_none_or(str::is_empty) {
            return Err(format!("{text} is no address: it is github:owner/name, or starts with https://"));
        }
        Ok(if uri.path().to_ascii_lowercase().ends_with(".wasm") { Place::File(text.into()) } else { Place::List(text.into()) })
    }

    /// The host in it, and whether it is asked without https.
    fn host(&self) -> Option<(String, bool)> {
        let (Place::List(a) | Place::File(a)) = self else { return None };
        let uri: Uri = a.parse().ok()?;
        Some((uri.host()?.to_ascii_lowercase(), uri.scheme_str() == Some("http")))
    }
}

/// What there is at a place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Offer {
    /// Not known where only the file itself says it.
    version: Option<String>,
    file: String,
    /// The SHA-256 sum of the file.
    sum: Option<String>,
    news: Option<String>,
}

/// Looks up addresses that are open to everybody, and those of the one host the owner wrote.
#[derive(Debug)]
struct Outside {
    named: Option<String>,
    inner: DefaultResolver,
}

impl Resolver for Outside {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addrs = self.inner.resolve(uri, config, timeout)?;
        let host = uri.host().unwrap_or_default();
        // (Behind a proxy it is the proxy that is looked up, which the owner chose too.)
        let proxy = config.proxy().is_some_and(|p| p.uri().host() == uri.host() && p.uri().port() == uri.port());
        if proxy || self.named.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(host)) {
            return Ok(addrs);
        }
        let mut out = self.empty();
        addrs.iter().filter(|a| public(a.ip())).for_each(|a| out.push(*a));
        if out.is_empty() {
            let why = format!("{host} is an address on a private network");
            return Err(ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::PermissionDenied, why)));
        }
        Ok(out)
    }
}

/// Asks one place, and remembers the answers.
struct Asker {
    agent: ureq::Agent,
    answers: HashMap<String, Result<Vec<u8>, String>>,
}

impl Asker {
    /// `named`: the host the owner wrote, which may be one on their own network, and whether they
    /// wrote it without https. Whatever else says where to go gets neither.
    fn new(named: Option<(String, bool)>) -> Asker {
        #[allow(deprecated)] // ring has no post-quantum key exchange; fine for these requests
        let _ = rustls::crypto::ring::default_provider().install_default();
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .https_only(!named.as_ref().is_some_and(|(_, plain)| *plain))
            .max_redirects(5)
            .user_agent(concat!("Flint/", env!("CARGO_PKG_VERSION")))
            .timeout_connect(Some(Duration::from_secs(10)))
            .build();
        let agent = ureq::Agent::with_parts(config, DefaultConnector::new(), Outside { named: named.map(|(host, _)| host), inner: DefaultResolver::default() });
        Asker { agent, answers: HashMap::new() }
    }

    fn fetch(&self, url: &str, most: u64, time: Duration) -> Result<Vec<u8>, String> {
        let said = |e: ureq::Error| match e {
            ureq::Error::Timeout(_) => format!("{} did not answer in time", host_of(url)),
            ureq::Error::BodyExceedsLimit(_) => format!("what is there is bigger than {} MiB", most >> 20),
            ureq::Error::HostNotFound => format!("{} was not found", host_of(url)),
            ureq::Error::RequireHttpsOnly(_) => "it leads to an address without https".into(),
            ureq::Error::Io(io) => format!("{}: {io}", host_of(url)),
            other => format!("{}: {other}", host_of(url)),
        };
        let mut r = self.agent.get(url).config().timeout_global(Some(time)).build().call().map_err(said)?;
        match r.status().as_u16() {
            200 => r.body_mut().with_config().limit(most).read_to_vec().map_err(said),
            403 | 429 if host_of(url) == "api.github.com" => {
                Err("GitHub answers no more questions from this server's address for now: try again in an hour".into())
            }
            404 => Err(format!("there is nothing at {url}")),
            n => Err(format!("{} answered with error {n}", host_of(url))),
        }
    }

    fn json(&mut self, url: &str) -> Result<serde_json::Value, String> {
        if !self.answers.contains_key(url) {
            let answer = self.fetch(url, ANSWER_MAX, ANSWER_TIME);
            self.answers.insert(url.into(), answer);
        }
        let answer = self.answers[url].as_ref().map_err(String::clone)?;
        serde_json::from_slice(answer).map_err(|_| format!("what is at {url} is no list of plugins (JSON)"))
    }

    /// What the place has of the plugin `id`, or of the only one there.
    fn offer(&mut self, place: &Place, id: Option<&str>) -> Result<Offer, String> {
        match place {
            Place::File(url) => Ok(Offer { file: url.clone(), ..Offer::default() }),
            Place::List(url) => listed(&self.json(url)?, url, id),
            Place::Releases(repo) => {
                let at = format!("https://api.github.com/repos/{repo}/releases");
                let newest =
                    self.json(&format!("{at}/latest")).map_err(|e| if e.contains("nothing at") { format!("github.com/{repo} has no release") } else { e })?;
                let offer = released(&newest, repo, id);
                // Where several plugins live, each may have releases of its own.
                match (&offer, id) {
                    (Err(_), Some(id)) => older(&self.json(&format!("{at}?per_page=50"))?, repo, id).map_or(offer, Ok),
                    _ => offer,
                }
            }
        }
    }
}

fn host_of(url: &str) -> String {
    url.parse::<Uri>().ok().and_then(|u| u.host().map(String::from)).unwrap_or_else(|| url.into())
}

/// What a list says of a plugin: `{"version", "file", "sha256", "news"}`, or such an entry for each
/// of several plugins, by their ids.
fn listed(list: &serde_json::Value, url: &str, id: Option<&str>) -> Result<Offer, String> {
    let ids = || list.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default();
    let entry = match id {
        _ if list["file"].is_string() => list,
        Some(id) if list[id]["file"].is_string() => &list[id],
        Some(id) => return Err(format!("the list at {url} has no {id}")),
        None => match list.as_object().map(|o| o.values().collect::<Vec<_>>()).as_deref() {
            Some([one]) if one["file"].is_string() => one,
            Some([_, _, ..]) => return Err(format!("there are several plugins in that list, so write which one after the address: {}", ids())),
            _ => return Err(format!("the list at {url} names no plugin's file")),
        },
    };
    let text = |key: &str| entry[key].as_str().map(plain).filter(|t| !t.is_empty());
    Ok(Offer { version: text("version"), file: beside(url, entry["file"].as_str().unwrap_or_default())?, sum: text("sha256"), news: text("news") })
}

/// An address that is written as seen from another one: `shop.wasm` beside `https://a.org/x/list.json`.
fn beside(url: &str, file: &str) -> Result<String, String> {
    if file.contains("://") {
        return Ok(file.into());
    }
    let from: Uri = url.parse().map_err(|_| format!("{url} is no address"))?;
    let (Some(scheme), Some(place)) = (from.scheme_str(), from.authority()) else { return Err(format!("{url} is no address")) };
    let folder = from.path().rsplit_once('/').map_or("", |(folder, _)| folder);
    Ok(if file.starts_with('/') { format!("{scheme}://{place}{file}") } else { format!("{scheme}://{place}{folder}/{file}") })
}

/// Words from elsewhere as they may stand in the chat and the log: one line, no colours, not long.
fn plain(text: &str) -> String {
    text.trim().lines().next().unwrap_or_default().chars().filter(|c| !c.is_control() && *c != '§').take(120).collect()
}

/// The version at the end of a name: `1.2.0` of `shop-1.2.0`, and of the tag `shop/v1.2.0`.
fn version_in(stem: &str) -> Option<&str> {
    let at = stem
        .char_indices()
        .rev()
        .find(|&(i, c)| matches!(c, '-' | '_' | '/' | '@') && stem[i + 1..].trim_start_matches('v').starts_with(|c: char| c.is_ascii_digit()))?
        .0;
    fit::version(&stem[at + 1..]).map(|_| &stem[at + 1..])
}

/// The newest of these releases that has the plugin's file under its own name.
fn older(releases: &serde_json::Value, repo: &str, id: &str) -> Option<Offer> {
    let out = |r: &serde_json::Value| r["draft"] != true && r["prerelease"] != true;
    releases
        .as_array()?
        .iter()
        .filter(|r| out(r))
        .find_map(|r| released(r, repo, Some(id)).ok().filter(|o| is_named(o.file.rsplit('/').next().unwrap_or_default(), id)))
}

/// Whether a file is named for a plugin: `shop.wasm`, `shop-1.2.0.wasm`, and as Rust names files,
/// `my_shop.wasm` for my-shop.
fn is_named(file: &str, id: &str) -> bool {
    let stem = &file[..file.len().saturating_sub(".wasm".len())];
    let stem = version_in(stem).map_or(stem, |v| &stem[..stem.len() - v.len() - 1]);
    stem.to_ascii_lowercase().replace('_', "-") == id.replace('_', "-")
}

/// What a release on GitHub has of a plugin.
fn released(release: &serde_json::Value, repo: &str, id: Option<&str>) -> Result<Offer, String> {
    let files: Vec<(&str, &serde_json::Value)> = release["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| Some((a["name"].as_str()?, a)))
        .filter(|(name, _)| name.to_ascii_lowercase().ends_with(".wasm"))
        .collect();
    let names = || files.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ");
    let named = id.and_then(|id| files.iter().find(|(name, _)| is_named(name, id)));
    let (name, asset) = match (named, files.as_slice(), id) {
        (Some(f), ..) | (None, [f], _) => *f,
        (_, [], _) => return Err(format!("the newest release of github.com/{repo} has no plugin's file (.wasm)")),
        (.., Some(id)) => return Err(format!("the newest release of github.com/{repo} has no {id}.wasm, but {}", names())),
        (.., None) => return Err(format!("there are several plugins in that release, so write which one after the address: {}", names())),
    };
    let file = asset["browser_download_url"].as_str().ok_or("GitHub does not say where the file is")?.to_string();
    // (The version of a release with several plugins is that of none of them.)
    let tag = release["tag_name"].as_str().filter(|_| files.len() == 1).and_then(|t| fit::version(t).map(|_| t).or(version_in(t)));
    let version = version_in(&name[..name.len() - ".wasm".len()]).or(tag).map(|v| plain(v.trim_start_matches('v')));
    let sum = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(String::from);
    let news = release["name"].as_str().map(plain).filter(|n| !n.is_empty() && Some(n.as_str()) != release["tag_name"].as_str());
    Ok(Offer { version, file, sum, news })
}

/// A plugin that is there already.
#[derive(Clone, Debug)]
pub struct Have {
    pub id: String,
    pub version: String,
    /// Its file's name.
    pub file: String,
    /// Where it says that newer versions of it are.
    pub updates: String,
    /// What it may ask for beyond the game itself, if its file tells.
    pub wants: Option<Powers>,
}

/// What the owner wants.
#[derive(Clone, Debug)]
pub enum Wish {
    /// To know which of them there are newer versions of.
    Look(Vec<Have>),
    /// The newest versions of them.
    Update(Vec<Have>),
    /// A plugin from this place, and which one of those that are there.
    Get(String, Option<String>),
}

impl Wish {
    /// What is wrong with it, as far as one can tell without asking anybody.
    pub fn trouble(&self) -> Option<String> {
        let Wish::Get(address, id) = self else { return None };
        let bad = id.as_ref().filter(|id| !valid_name(id)).map(|id| format!("{id} is no plugin's id"));
        Place::read(address).err().or(bad)
    }
}

/// A plugin's file that was got and looked at, to be put to use.
#[derive(Debug)]
pub struct Got {
    pub id: String,
    pub version: String,
    /// What it may ask for beyond the game itself, if its file tells.
    pub wants: Option<Powers>,
    /// Where it is now.
    at: PathBuf,
    /// Where the owner had it got from.
    from: Option<String>,
}

/// How it went: what to tell the owner, and the files to put to use.
#[derive(Debug, Default)]
pub struct Answer {
    pub lines: Vec<String>,
    pub got: Vec<Got>,
}

/// A wish that is being seen to.
pub struct Fetching {
    answer: mpsc::Receiver<Answer>,
    pub by: AskedBy,
}

impl Fetching {
    /// Begin, on a thread of its own.
    pub fn start(s: &Settings, by: AskedBy, wish: Wish) -> Option<Fetching> {
        let (tx, answer) = mpsc::channel();
        let s = s.clone();
        let begun = std::thread::Builder::new().name("flint-plugin-get".into()).spawn(move || {
            let answer = see_to(&s, wish);
            crate::memory::release();
            let _ = tx.send(answer);
        });
        begun.map_err(|e| log::error!("cannot get plugins: {e}")).ok()?;
        Some(Fetching { answer, by })
    }

    /// The answer, once it is there.
    pub fn answer(&self) -> Option<Answer> {
        match self.answer.try_recv() {
            Ok(a) => Some(a),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Answer { lines: vec!["§cThat went wrong: the log says more".into()], got: Vec::new() }),
        }
    }
}

fn see_to(s: &Settings, wish: Wish) -> Answer {
    let mut out = Answer::default();
    match wish {
        Wish::Get(address, id) => match get(s, &address, id.as_deref()) {
            Ok(got) => out.got.push(got),
            Err(why) => out.lines.push(format!("§c{why}")),
        },
        Wish::Look(all) => each(s, all, &mut out, |_, _, _, offer| match offer {
            Offer { version: Some(_), .. } => Ok(None),
            _ => Err("only its file says which version it is: /plugins update gets it".into()),
        }),
        Wish::Update(all) => each(s, all, &mut out, |s, asker, have, offer| {
            let got = load(s, asker, offer, Some(&have.id))?;
            Ok(Some(got))
        }),
    }
    out
}

/// Go through the plugins there are: `newer` is called for each that may have a newer version.
fn each(s: &Settings, all: Vec<Have>, out: &mut Answer, newer: impl Fn(&Settings, &Asker, &Have, &Offer) -> Result<Option<Got>, String>) {
    let sources = sources(&s.folder);
    let mut askers: BTreeMap<Option<(String, bool)>, Asker> = BTreeMap::new();
    let (mut fine, mut nowhere) = (Vec::new(), Vec::new());
    for have in &all {
        let typed = sources.get(&have.id);
        let Some(address) = typed.or(Some(&have.updates)).filter(|a| !a.trim().is_empty()) else {
            nowhere.push(have.id.as_str());
            continue;
        };
        let mut look = || -> Result<Option<(Offer, Option<Got>)>, String> {
            let place = Place::read(address)?;
            let named = typed.and_then(|_| place.host());
            let asker = askers.entry(named.clone()).or_insert_with(|| Asker::new(named));
            let offer = asker.offer(&place, Some(&have.id))?;
            let same_file =
                || offer.sum.as_ref().is_some_and(|sum| std::fs::read(s.folder.join(&have.file)).is_ok_and(|f| sum.eq_ignore_ascii_case(&sum_of(&f))));
            if offer.version.as_ref().is_some_and(|v| !is_newer(v, &have.version)) || same_file() {
                return Ok(None);
            }
            let got = newer(s, asker, have, &offer)?;
            // The file itself has the last word on its version.
            match &got {
                Some(got) if !is_newer(&got.version, &have.version) => {
                    let _ = std::fs::remove_file(&got.at);
                    match &offer.version {
                        Some(said) => Err(format!("{said} is said to be there, but the file says that it is {}", got.version)),
                        None => Ok(None),
                    }
                }
                _ => Ok(Some((offer, got))),
            }
        };
        match look() {
            Ok(None) => fine.push(format!("{} {}", have.id, have.version)),
            Ok(Some((offer, None))) => {
                let news = offer.news.map(|n| format!(" ({n})")).unwrap_or_default();
                out.lines.push(format!(
                    "§a{} {} is there, you have {}{news}: /plugins update {}",
                    have.id,
                    offer.version.unwrap_or_default(),
                    have.version,
                    have.id
                ));
            }
            Ok(Some((_, Some(got)))) => out.got.push(got),
            Err(why) => out.lines.push(format!("§e{}: {why}", have.id)),
        }
    }
    if !fine.is_empty() {
        out.lines.push(format!("§7Nothing newer than {}", fine.join(", ")));
    }
    if !nowhere.is_empty() {
        out.lines.push(format!(
            "§7Nobody says where newer versions are of {} ({SOURCES} in the plugins folder can: a line with the plugin and the address)",
            nowhere.join(", ")
        ));
    }
}

fn is_newer(new: &str, old: &str) -> bool {
    match (fit::version(new), fit::version(old)) {
        (Some(new), Some(old)) => new > old,
        _ => new.trim() != old.trim(),
    }
}

fn get(s: &Settings, address: &str, id: Option<&str>) -> Result<Got, String> {
    let place = Place::read(address)?;
    let mut asker = Asker::new(place.host());
    let offer = asker.offer(&place, id)?;
    let got = load(s, &asker, &offer, id)?;
    Ok(Got { from: Some(address.trim().into()), ..got })
}

pub(crate) fn sum_of(file: &[u8]) -> String {
    crate::skin::hex(&Sha256::digest(file))
}

/// Load a plugin's file down and see that it is what it is said to be, and runs here.
fn load(s: &Settings, asker: &Asker, offer: &Offer, id: Option<&str>) -> Result<Got, String> {
    let file = asker.fetch(&offer.file, FILE_MAX, FILE_TIME)?;
    if offer.sum.as_ref().is_some_and(|sum| !sum.eq_ignore_ascii_case(&sum_of(&file))) {
        return Err("the file is not the one its author names (another SHA-256 sum), so it is not used".into());
    }
    let folder = s.folder.join(BEFORE).join(NEW);
    std::fs::create_dir_all(&folder).map_err(|e| format!("cannot make {}: {e}", folder.display()))?;
    // Under the name it is going to have: the code made from it is kept by that.
    let name = id.map(String::from).or_else(|| offer.file.rsplit('/').next()?.split('.').next().map(|n| n.to_ascii_lowercase())).filter(|n| valid_name(n));
    let at = folder.join(format!("{}.wasm", name.as_deref().unwrap_or("plugin")));
    std::fs::write(&at, file).map_err(|e| format!("cannot write {}: {e}", at.display()))?;
    let info = Ready::look_at(s, &at).and_then(|(info, wants)| match id {
        Some(id) if info.id != id => Err(format!("the file there is another plugin, {}", info.id)),
        _ => Ok((info, wants)),
    });
    match info {
        Ok((info, wants)) => Ok(Got { id: info.id, version: info.version, wants, at, from: None }),
        Err(why) => {
            let _ = std::fs::remove_file(&at);
            Err(why)
        }
    }
}

/// Where the owner got plugins from.
fn sources(folder: &Path) -> BTreeMap<String, String> {
    let text = std::fs::read_to_string(folder.join(SOURCES)).unwrap_or_default();
    let line = |l: &str| l.split_once(char::is_whitespace).map(|(id, address)| (id.to_string(), address.trim().to_string()));
    text.lines().map(str::trim).filter(|l| !l.starts_with('#')).filter_map(line).collect()
}

/// Where newer versions of a plugin are, as far as anybody says.
pub fn source(s: &Settings, info: &super::PluginInfo) -> Option<String> {
    sources(&s.folder).remove(&info.id).or_else(|| Some(plain(&info.updates))).filter(|a| !a.is_empty())
}

/// The plugins of which the version before is kept.
pub fn kept(s: &Settings) -> Vec<String> {
    let files = std::fs::read_dir(s.folder.join(BEFORE)).into_iter().flatten().flatten();
    let mut ids: Vec<String> = files.filter_map(|f| f.file_name().to_str()?.strip_suffix(".wasm").map(String::from)).collect();
    ids.sort();
    ids
}

fn note_source(folder: &Path, id: &str, address: &str) -> std::io::Result<()> {
    let mut all = sources(folder);
    all.insert(id.into(), address.into());
    let mut text = String::from("# Where plugins were got from (/plugins get), which is where /plugins update looks for newer ones.\n");
    all.iter().for_each(|(id, address)| text.push_str(&format!("{id} {address}\n")));
    crate::files::replace(&folder.join(SOURCES), text.as_bytes())
}

/// Put a plugin's new file in the place of the one there is (its file's name), which is kept.
pub fn put(s: &Settings, got: &Got, now: Option<&str>) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("cannot put {} in the plugins folder: {e}", got.id);
    let own = format!("{}.wasm", got.id);
    let name = match now {
        Some(now) if now == own || s.folder.join(&own).exists() => now.to_string(),
        None if s.folder.join(&own).exists() => format!("{}-{}.wasm", got.id, got.version),
        _ => own.clone(),
    };
    let kept = s.folder.join(BEFORE).join(&own);
    if let Some(now) = now {
        std::fs::rename(s.folder.join(now), &kept).map_err(failed)?;
    }
    if let Err(e) = std::fs::rename(&got.at, s.folder.join(name)) {
        // Better the old one than none.
        if let Some(now) = now {
            let _ = std::fs::rename(&kept, s.folder.join(now));
        }
        return Err(failed(e));
    }
    if let Some(from) = &got.from {
        note_source(&s.folder, &got.id, from).map_err(|e| format!("cannot write down in {SOURCES} where {} is from: {e}", got.id))?;
    }
    Ok(())
}

/// Put the version of a plugin back that was there before, and keep the one that is there now
/// (its file's name).
pub fn back(s: &Settings, id: &str, now: Option<&str>) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("cannot put {id} back: {e}");
    let (before, own) = (s.folder.join(BEFORE), format!("{id}.wasm"));
    let kept = before.join(&own);
    if !valid_name(id) || !kept.is_file() {
        return Err(format!("no earlier version of {id} was kept"));
    }
    let Some(now) = now else { return std::fs::rename(&kept, s.folder.join(own)).map_err(failed) };
    let (place, aside) = (s.folder.join(now), before.join(NEW).join(own));
    std::fs::create_dir_all(before.join(NEW)).map_err(failed)?;
    std::fs::rename(&place, &aside).and_then(|()| std::fs::rename(&kept, &place)).and_then(|()| std::fs::rename(&aside, &kept)).map_err(failed)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// A web server on this machine with these files. (It ends with the test.)
    pub fn site(files: Vec<(&'static str, Vec<u8>)>) -> String {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", port.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut line in port.incoming().flatten() {
                let (mut asked, mut part) = (Vec::new(), [0; 1024]);
                while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                    match line.read(&mut part) {
                        Ok(n) if n > 0 => asked.extend_from_slice(&part[..n]),
                        _ => break,
                    }
                }
                let asked = String::from_utf8_lossy(&asked);
                let path = asked.split(' ').nth(1).unwrap_or_default();
                let (status, body) = files.iter().find(|(name, _)| *name == path).map_or(("404 Not Found", &b""[..]), |(_, f)| ("200 OK", f));
                let _ = write!(line, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = line.write_all(body);
            }
        });
        address
    }

    #[test]
    fn a_place_is_what_it_looks_like() {
        let read = |s: &str| Place::read(s);
        let on_github = Ok(Place::Releases("some-one/my.plugin".into()));
        for same in ["github:some-one/my.plugin", " https://github.com/some-one/my.plugin/ ", "https://github.com/some-one/my.plugin.git"] {
            assert_eq!(read(same), on_github, "{same}");
        }
        let file = "https://github.com/a/b/releases/download/v1/shop.wasm";
        assert_eq!(read(file), Ok(Place::File(file.into())));
        assert_eq!(read("https://a.org/plugins.json?x=1"), Ok(Place::List("https://a.org/plugins.json?x=1".into())));
        for none in ["github:a/..", "github:a/b/c", "github:a b/c", "shop", "ftp://a.org/x", "file:///etc/passwd", "https:///x", ""] {
            assert!(read(none).is_err(), "{none}: {:?}", read(none));
        }
        assert_eq!(read("http://Local:81/a.wasm").unwrap().host(), Some(("local".into(), true)));
        assert_eq!(read("https://a.org/x").unwrap().host(), Some(("a.org".into(), false)));
        assert_eq!(read("github:a/b").unwrap().host(), None);

        for (file, there) in [("x.wasm", "https://a.org/p/x.wasm"), ("/x.wasm", "https://a.org/x.wasm"), ("https://b.org/x.wasm", "https://b.org/x.wasm")] {
            assert_eq!(beside("https://a.org/p/list.json?a", file).unwrap(), there);
        }
        assert_eq!(beside("https://a.org", "x.wasm").unwrap(), "https://a.org/x.wasm");
    }

    #[test]
    fn a_release_has_the_plugins_file() {
        let release = |tag: &str, files: &[&str]| {
            let files: Vec<_> =
                files.iter().map(|f| serde_json::json!({"name": f, "browser_download_url": format!("https://x/{f}"), "digest": "sha256:ab"})).collect();
            serde_json::json!({"tag_name": tag, "name": "§aBetter\nand more", "assets": files})
        };
        let offer = |tag: &str, files: &[&str], id: Option<&str>| released(&release(tag, files), "a/b", id).map(|o| (o.file, o.version));
        let is = |file: &str, version: Option<&str>| Ok((format!("https://x/{file}"), version.map(String::from)));
        assert_eq!(offer("v1.2.0", &["notes.txt", "shop.wasm"], Some("shop")), is("shop.wasm", Some("1.2.0")));
        assert_eq!(offer("v1.2.0", &["shop.wasm"], None), is("shop.wasm", Some("1.2.0")));
        // The only one there is, whatever its name; the file says who it is.
        assert_eq!(offer("spring", &["plugin.wasm"], Some("shop")), is("plugin.wasm", None));
        // Several: by their names, and the tag is no version of any of them.
        let both = ["my_shop-1.3.wasm", "bank_v2.0.1.wasm", "bank-notes.wasm"];
        assert_eq!(offer("v9", &both, Some("my-shop")), is("my_shop-1.3.wasm", Some("1.3")));
        assert_eq!(offer("v9", &both, Some("bank")), is("bank_v2.0.1.wasm", Some("2.0.1")));
        assert_eq!(offer("v9", &both, Some("bank-notes")), is("bank-notes.wasm", None));
        for none in [offer("v9", &both, None), offer("v9", &both, Some("market")), offer("v9", &["a.zip"], None)] {
            assert!(none.is_err(), "{none:?}");
        }
        // Each plugin with releases of its own.
        let mut early = release("shop-v9.0", &["shop.wasm"]);
        early["prerelease"] = true.into();
        let all = serde_json::json!([release("bank-v3", &["bank.wasm"]), early, release("shop-v2.1", &["shop.wasm"]), release("shop-v2", &["shop.wasm"])]);
        assert_eq!(older(&all, "a/b", "shop").unwrap().version.as_deref(), Some("2.1"));
        assert_eq!(older(&all, "a/b", "bank").unwrap().version.as_deref(), Some("3"));
        assert_eq!(older(&all, "a/b", "market"), None);
        let o = released(&release("v1", &["shop.wasm"]), "a/b", None).unwrap();
        assert_eq!((o.sum.as_deref(), o.news.as_deref()), (Some("ab"), Some("aBetter")));
    }

    #[test]
    fn a_list_names_one_plugin_or_several() {
        let url = "https://a.org/list.json";
        let one = serde_json::json!({"version": "1.1", "file": "shop.wasm", "sha256": "00", "news": "New"});
        let offer = Offer { version: Some("1.1".into()), file: "https://a.org/shop.wasm".into(), sum: Some("00".into()), news: Some("New".into()) };
        assert_eq!(listed(&one, url, None), Ok(offer.clone()));
        assert_eq!(listed(&one, url, Some("shop")), Ok(offer.clone()));
        let several = serde_json::json!({"shop": one, "bank": {"file": "https://b.org/bank.wasm"}});
        assert_eq!(listed(&several, url, Some("shop")), Ok(offer));
        assert_eq!(listed(&several, url, Some("bank")).unwrap().version, None);
        assert!(listed(&several, url, Some("market")).unwrap_err().contains("has no market"));
        assert!(listed(&several, url, None).unwrap_err().contains("bank, shop"));
        for none in [serde_json::json!({}), serde_json::json!([1]), serde_json::json!({"shop": 1})] {
            assert!(listed(&none, url, None).is_err() && listed(&none, url, Some("shop")).is_err());
        }
    }

    #[test]
    fn only_newer_versions_count() {
        for (new, old, newer) in [
            ("1.10.0", "1.9.0", true),
            ("1.9", "1.9.0", false),
            ("v2", "1.9.0", true),
            ("1.0.0-beta", "1.0.0", false),
            ("spring", "winter", true),
            ("spring", "spring", false),
        ] {
            assert_eq!(is_newer(new, old), newer, "{new} {old}");
        }
    }

    /// What a plugin or a list says goes to the open internet and by https alone; the host the
    /// owner wrote may be one of their own.
    #[test]
    fn only_the_owner_sends_flint_into_their_own_network() {
        let site = site(vec![("/a.json", b"{}".to_vec())]);
        let url = format!("{site}/a.json");
        let named = Place::read(&url).unwrap().host();
        assert_eq!(Asker::new(named).json(&url), Ok(serde_json::json!({})));
        assert!(Asker::new(None).json(&url).unwrap_err().contains("without https"));
        let elsewhere = Asker::new(Some(("example.org".into(), true))).json(&url).unwrap_err();
        assert!(elsewhere.contains("private network"), "{elsewhere}");
        let none = Asker::new(Some(("127.0.0.1".into(), true))).json(&format!("{site}/b.json")).unwrap_err();
        assert!(none.contains("nothing at"), "{none}");
    }
}
