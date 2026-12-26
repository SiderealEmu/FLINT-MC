//! Plugins from the network, when the owner asks for them: `/plugins find`, `get`, `updates`,
//! `update` and `back`. Nothing here happens by itself, and nobody is told which plugins a server has.
//!
//! Where a plugin's newer versions are is written in `sources.txt` in the plugins folder (it is
//! where the owner got it from), or else the plugin says it itself (`info`: `updates`). It is a
//! place on GitHub whose releases have the plugin's file, a small file that names the newest
//! version, or the plugin's file alone: a `.wasm`, a script (`.js`, `.ts`) that needs no files beside it, an
//! add-on for Bedrock (`.mcaddon`, `.mcpack`) or a pack for Java (`.zip`). Or it is a pack on Modrinth (`modrinth.rs`).
//!
//! All that takes time is done on a thread of its own: asking, loading the file down, making it
//! ready to run and seeing what it says it is. The game only moves files (`put`, `back`), and
//! keeps the version that was there before.

use super::net::public;
use super::powers::Powers;
use super::{AskedBy, Ready, Settings, addons, fit, valid_name};
use sha2::{Digest, Sha256, Sha512};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

pub mod modrinth;
mod packs;

/// The file that says where each plugin was got from, in the plugins folder.
const SOURCES: &str = "sources.txt";
/// The folder in it with the version of each plugin that was there before. (No plugin's own
/// folder: those have no dot in their names.)
const BEFORE: &str = "previous.versions";
/// Where files are put while they are looked at, in that folder.
const NEW: &str = "new";

/// What projects on GitHub that have plugins for Flint are marked with, so that they are found.
pub const TOPIC: &str = "flint-mc-plugin";

/// The biggest plugin file, and the biggest answer to a question.
const FILE_MAX: u64 = 256 << 20;
const ANSWER_MAX: u64 = 4 << 20;
const FILE_TIME: Duration = Duration::from_secs(600);
const ANSWER_TIME: Duration = Duration::from_secs(20);

/// What the names of plugins' files end in: what is built, scripts, add-ons for Bedrock and resource packs for Java.
const KINDS: [&str; 6] = [WASM, JS, TS, ".mcaddon", ".mcpack", ZIP];
const WASM: &str = ".wasm";
const JS: &str = ".js";
const TS: &str = ".ts";
/// A resource pack for Java's game, or an add-on.
const ZIP: &str = ".zip";

/// Which of them this name ends in.
fn kind(file: &str) -> Option<&'static str> {
    // (`.d.ts` only tells editors of types.)
    let kind = KINDS.into_iter().find(|k| file.len().checked_sub(k.len()).and_then(|at| file.get(at..)).is_some_and(|end| end.eq_ignore_ascii_case(k)));
    kind.filter(|k| *k != TS || !file.to_ascii_lowercase().ends_with(".d.ts"))
}

fn is_script(ending: &str) -> bool {
    [JS, TS].contains(&ending)
}

/// The name of a plugin's file without its ending.
fn stem(file: &str) -> &str {
    &file[..file.len() - kind(file).map_or(0, str::len)]
}

/// The id a plugin has as far as its file's name tells: what its owner put before a `=`, or what it is named for.
fn id_of(file: &str) -> String {
    match stem(file).split_once('=') {
        Some((id, _)) => id.trim().into(),
        None if kind(file) == Some(ZIP) => addons::pack_id(&pack_name(stem(file))),
        None => named_for(file),
    }
}

fn is_same(id: &str, other: &str) -> bool {
    id.replace('_', "-") == other.replace('_', "-")
}

/// What the file of a pack for Java is to be called: which version it is stands nowhere else.
fn pack_file(id: Option<&str>, called: &str, version: Option<&str>) -> String {
    let good = |c: &char| c.is_alphanumeric() || " -_.+!()'&,".contains(*c);
    let clean = |text: &str| text.chars().filter(good).take(80).collect::<String>().trim_matches([' ', '.']).to_string();
    let called = Some(clean(called)).filter(|c| !c.is_empty()).unwrap_or_else(|| id.unwrap_or("pack").into());
    let name = version.map(clean).filter(|v| !v.is_empty()).map_or(called.clone(), |v| format!("{called}-{v}"));
    let name = format!("{name}{ZIP}");
    id.filter(|id| !is_same(id, &id_of(&name))).map_or(name.clone(), |id| format!("{id}={name}"))
}

/// A place to get a plugin from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    /// `github:owner/name`: the newest release there.
    Releases(String),
    /// A file that names the newest version.
    List(String),
    /// The plugin's file itself.
    File(String),
    /// A data pack or resource pack on Modrinth.
    Modrinth(modrinth::Project),
}

impl Place {
    fn read(text: &str) -> Result<Place, String> {
        let text = text.trim();
        if let Some(project) = modrinth::read(text) {
            return project.map(Place::Modrinth);
        }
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
            return Err(format!("{text} is no address: it is github:owner/name or modrinth:name, or starts with https://"));
        }
        Ok(if kind(uri.path()).is_some() { Place::File(text.into()) } else { Place::List(text.into()) })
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
    /// The sum of the file: SHA-256, or SHA-512 where that is what they have.
    sum: Option<String>,
    news: Option<String>,
    /// What a pack is called that does not say so itself.
    name: Option<String>,
    /// The packs on Modrinth that it cannot do without.
    needs: Vec<String>,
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
    /// Where Modrinth answers.
    modrinth: String,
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
        Asker { agent, modrinth: modrinth::SITE.into(), answers: HashMap::new() }
    }

    /// `typed`: the owner wrote where that is.
    fn for_place(s: &Settings, place: &Place, typed: bool) -> Asker {
        // (A test has a Modrinth of its own.)
        let own = Some(&s.modrinth).filter(|m| *m != modrinth::SITE).and_then(|m| Place::List(m.clone()).host());
        Asker { modrinth: s.modrinth.clone(), ..Asker::new(place.host().filter(|_| typed).or(own)) }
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
            Place::Modrinth(project) => self.on_modrinth(project),
            Place::Releases(repo) => {
                let at = releases_of(repo);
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

fn releases_of(repo: &str) -> String {
    format!("https://api.github.com/repos/{repo}/releases")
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
    let file = beside(url, entry["file"].as_str().unwrap_or_default())?;
    Ok(Offer { version: text("version"), file, sum: text("sha256"), news: text("news"), ..Offer::default() })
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
    text.trim().lines().next().unwrap_or_default().chars().filter(|c| !c.is_control() && *c != '§').take(MOST_WORDS).collect()
}

/// How long such a line can be.
const MOST_WORDS: usize = 120;

/// The first words of what somebody says of their project.
fn short(text: &str) -> String {
    let line = plain(text);
    // (`plain` ends in the midst of a word.)
    let whole = line.chars().count() < MOST_WORDS || text.trim().chars().count() <= MOST_WORDS;
    if whole { line } else { format!("{}...", line.rsplit_once(' ').map_or(line.as_str(), |(words, _)| words).trim_end_matches([',', '.', ';', ':'])) }
}

/// Whether a word behind a version belongs to it: `1.2-beta`.
fn early(word: &str) -> bool {
    let word = word.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    ["alpha", "beta", "rc", "pre", "snapshot", "release"].iter().any(|e| word.eq_ignore_ascii_case(e))
}

/// The version at the end of a name: `1.2.0` of `shop-1.2.0`, and of the tag `shop/v1.2.0`.
pub fn version_in(stem: &str) -> Option<&str> {
    let at = stem
        .char_indices()
        .rev()
        .find(|&(i, c)| matches!(c, '-' | '_' | ' ' | '/' | '@') && stem[i + 1..].trim_start_matches('v').starts_with(|c: char| c.is_ascii_digit()))?
        .0;
    let said = &stem[at + 1..];
    // (A number in the midst of a name is none: `a-1999-christmas`.)
    let of_the_name = said.split_once('-').is_some_and(|(n, more)| n.bytes().all(|b| b.is_ascii_digit()) && !more.split('-').next().is_some_and(early));
    fit::version(said).filter(|_| !of_the_name).map(|_| said)
}

/// Those of a list of releases that are meant for everybody.
fn out(releases: &serde_json::Value) -> impl Iterator<Item = &serde_json::Value> {
    releases.as_array().into_iter().flatten().filter(|r| r["draft"] != true && r["prerelease"] != true)
}

/// The newest of these releases that has the plugin's file under its own name.
fn older(releases: &serde_json::Value, repo: &str, id: &str) -> Option<Offer> {
    out(releases).find_map(|r| released(r, repo, Some(id)).ok().filter(|o| is_named(o.file.rsplit('/').next().unwrap_or_default(), id)))
}

pub fn without_version(stem: &str) -> &str {
    version_in(stem).map_or(stem, |v| &stem[..stem.len() - v.len() - 1])
}

/// What a pack is called whose file has this name, whichever version of it that is: `Cool-Data` of `Cool-1.2-Data`, which
/// lies beside `Cool-1.2-Looks`, and `Cool` of `Cool-v1.2-beta.3`.
pub fn pack_name(stem: &str) -> String {
    let behind = version_in(stem).into_iter().flat_map(|v| v.split('-').skip(1)).filter(|w| !early(w) && !w.contains(|c: char| c.is_ascii_digit()));
    std::iter::once(without_version(stem)).chain(behind).collect::<Vec<_>>().join("-")
}

/// The plugin a file is named for: `shop` of `shop.wasm` and `shop-1.2.0.wasm`, and `my-shop` also of
/// `my_shop.wasm`, as Rust names files.
fn named_for(file: &str) -> String {
    without_version(stem(file)).to_ascii_lowercase().replace('_', "-")
}

fn is_named(file: &str, id: &str) -> bool {
    named_for(file) == id.replace('_', "-")
}

/// The plugins' files of a release on GitHub, by their names.
fn files_of(release: &serde_json::Value) -> Vec<(&str, &serde_json::Value)> {
    let all = release["assets"].as_array().into_iter().flatten().filter_map(|a| Some((a["name"].as_str()?, a)));
    let (zips, others): (Vec<_>, Vec<_>) = all.filter(|(name, _)| kind(name).is_some()).partition(|(name, _)| kind(name) == Some(ZIP));
    // (What a zip is its name does not say, so it counts only where there is nothing else.)
    if others.is_empty() { zips } else { others }
}

/// What a release on GitHub has of a plugin.
fn released(release: &serde_json::Value, repo: &str, id: Option<&str>) -> Result<Offer, String> {
    let files = files_of(release);
    let names = || files.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ");
    let named = id.and_then(|id| files.iter().find(|(name, _)| is_named(name, id)));
    let (name, asset) = match (named, files.as_slice(), id) {
        (Some(f), ..) | (None, [f], _) => *f,
        (_, [], _) => return Err(format!("the newest release of github.com/{repo} has no plugin's file (.wasm, .js, .ts or .mcaddon)")),
        (.., Some(id)) => return Err(format!("the newest release of github.com/{repo} has no {id}, but {}", names())),
        (.., None) => return Err(format!("there are several plugins in that release, so write which one after the address: {}", names())),
    };
    let file = asset["browser_download_url"].as_str().ok_or("GitHub does not say where the file is")?.to_string();
    // (The version of a release with several plugins is that of none of them.)
    let tag = release["tag_name"].as_str().filter(|_| files.len() == 1).and_then(|t| fit::version(t).map(|_| t).or(version_in(t)));
    let version = version_in(stem(name)).or(tag).map(|v| plain(v.trim_start_matches('v')));
    let sum = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(String::from);
    let news = release["name"].as_str().map(plain).filter(|n| !n.is_empty() && Some(n.as_str()) != release["tag_name"].as_str());
    Ok(Offer { version, file, sum, news, ..Offer::default() })
}

/// Something `/plugins find` found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// A project on GitHub that has plugins, or a data pack on Modrinth, by its address. `liked`: its stars there, or how
    /// often it was got.
    Project { address: String, about: String, liked: u64 },
    /// A plugin there. `get`: what to type after `/plugins get`.
    Plugin { get: String, id: String, version: Option<String>, news: Option<String> },
}

/// How many projects are asked for.
const PROJECTS: usize = 20;

/// Words as they stand in an address.
fn coded(words: &str) -> String {
    let coded = |b: u8| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") };
    words.bytes().take(200).map(coded).collect()
}

/// The question for the projects on GitHub that say they have plugins for Flint and go with these words.
fn question(words: &str) -> String {
    let words = coded(words);
    format!("https://api.github.com/search/repositories?q=topic%3A{TOPIC}%20archived%3Afalse%20{words}&sort=stars&per_page={PROJECTS}")
}

/// What GitHub answers to it.
fn projects(answer: &serde_json::Value) -> Vec<Found> {
    let project = |p: &serde_json::Value| {
        let address = format!("github:{}", p["full_name"].as_str()?);
        Place::read(&address).ok()?;
        Some(Found::Project { address, about: p["description"].as_str().map(short).unwrap_or_default(), liked: p["stargazers_count"].as_u64().unwrap_or(0) })
    };
    answer["items"].as_array().into_iter().flatten().filter_map(project).take(PROJECTS).collect()
}

/// All plugins in these releases, each as the newest one has it.
fn plugins_in(releases: &serde_json::Value, repo: &str) -> Vec<Found> {
    let mut there: BTreeMap<String, Offer> = BTreeMap::new();
    for r in out(releases) {
        for (file, _) in files_of(r) {
            let id = named_for(file);
            if valid_name(&id)
                && !there.contains_key(&id)
                && let Ok(offer) = released(r, repo, Some(&id))
            {
                there.insert(id, offer);
            }
        }
    }
    let only = there.len() == 1;
    let get = |id: &str| if only { format!("github:{repo}") } else { format!("github:{repo} {id}") };
    there.into_iter().map(|(id, o)| Found::Plugin { get: get(&id), id, version: o.version, news: o.news.filter(|_| only) }).collect()
}

/// All plugins that a list names.
fn plugins_on(list: &serde_json::Value, url: &str) -> Vec<Found> {
    let plugin = |id: Option<&String>, get: String| {
        let o = listed(list, url, id.map(String::as_str)).ok()?;
        let id = id.cloned().unwrap_or_else(|| named_for(o.file.rsplit('/').next().unwrap_or_default()));
        Some(Found::Plugin { get, id, version: o.version, news: o.news })
    };
    if list["file"].is_string() {
        return plugin(None, url.into()).into_iter().collect();
    }
    let ids = list.as_object().into_iter().flat_map(|o| o.keys()).filter(|id| valid_name(id));
    ids.filter_map(|id| plugin(Some(id), format!("{url} {id}"))).collect()
}

/// Find plugins: those at an address, or the projects on GitHub and the data packs on Modrinth that go with some words.
fn find(s: &Settings, what: &str) -> Result<Vec<Found>, String> {
    let nothing = |found: Vec<Found>, why: String| if found.is_empty() { Err(why) } else { Ok(found) };
    if !is_address(what) {
        let mut asker = Asker::for_place(s, &Place::List(String::new()), false);
        // (One that does not answer does not keep the other from being heard.)
        let both = [asker.json(&question(what)).map(|answer| projects(&answer)), asker.search_modrinth(what)];
        let trouble = both.iter().find_map(|b| b.as_ref().err()).cloned();
        let with = if what.is_empty() { String::new() } else { format!(" that goes with \"{}\"", plain(what)) };
        let none = format!("There is no project on GitHub with the topic {TOPIC}, and no data pack for this version on Modrinth,{with}");
        return nothing(both.into_iter().flatten().flatten().collect(), trouble.unwrap_or_else(|| none.trim_end_matches(',').into()));
    }
    let place = Place::read(what)?;
    let mut asker = Asker::for_place(s, &place, true);
    match &place {
        Place::Modrinth(project) => Ok(vec![asker.seen_on_modrinth(project)?]),
        Place::File(url) => Err(format!("That is a plugin's file. /plugins get {url} installs it")),
        Place::List(url) => nothing(plugins_on(&asker.json(url)?, url), format!("the list at {url} names no plugin's file")),
        Place::Releases(repo) => {
            let releases = asker.json(&format!("{}?per_page=50", releases_of(repo)))?;
            nothing(plugins_in(&releases, repo), format!("no release of github.com/{repo} for everybody has a plugin's file (.wasm, .js or .mcaddon)"))
        }
    }
}

/// Whether somebody typed where to look, and not words to look for.
fn is_address(what: &str) -> bool {
    what.starts_with("github:") || what.starts_with(modrinth::START) || what.contains("://")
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
    /// To know which plugins there are at an address, or what goes with some words.
    Find(String),
}

impl Wish {
    /// What is wrong with it, as far as one can tell without asking anybody.
    pub fn trouble(&self) -> Option<String> {
        let (address, id) = match self {
            Wish::Get(address, id) => (address, id),
            Wish::Find(what) if is_address(what) => return Place::read(what).err(),
            _ => return None,
        };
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
    /// Which of the others it was got for, as that one is called.
    pub needed_by: Option<String>,
    /// What else there is to say about it.
    pub notes: Vec<String>,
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
    pub found: Vec<Found>,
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
            Err(mpsc::TryRecvError::Disconnected) => Some(Answer { lines: vec!["§cThat went wrong: the log says more".into()], ..Answer::default() }),
        }
    }
}

fn see_to(s: &Settings, wish: Wish) -> Answer {
    let mut out = Answer::default();
    match wish {
        Wish::Get(address, id) => match get(s, &address, id.as_deref(), &mut out.got).and_then(|()| packs::would_start(s, &out.got)) {
            Ok(()) => {}
            Err(why) => {
                // (All of them or none: a pack is of no use without what it needs.)
                out.lines.push(format!("§c{why}"));
                for got in out.got.drain(..) {
                    let _ = std::fs::remove_file(&got.at);
                    out.lines.extend(got.notes);
                }
            }
        },
        Wish::Find(what) => match find(s, what.trim()) {
            Ok(found) => out.found = found,
            Err(why) => out.lines.push(format!("§e{why}")),
        },
        Wish::Look(all) => each(s, all, &mut out, |_, _, _, offer| match offer {
            Offer { version: Some(_), .. } => Ok(None),
            _ => Err("only its file says which version it is: /plugins update gets it".into()),
        }),
        Wish::Update(all) => each(s, all, &mut out, |s, asker, have, offer| {
            let mut got = load(s, asker, offer, Some(&have.id))?;
            packs::would_start(s, std::slice::from_ref(&got)).inspect_err(|_| drop(std::fs::remove_file(&got.at)))?;
            got.notes = asker.needed(s, &offer.needs);
            Ok(Some(got))
        }),
    }
    out
}

/// Go through the plugins there are: `newer` is called for each that may have a newer version.
fn each(s: &Settings, all: Vec<Have>, out: &mut Answer, newer: impl Fn(&Settings, &mut Asker, &Have, &Offer) -> Result<Option<Got>, String>) {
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
            let asker = askers.entry(named).or_insert_with(|| Asker::for_place(s, &place, typed.is_some()));
            let offer = asker.offer(&place, Some(&have.id))?;
            let same_file = || offer.sum.as_ref().is_some_and(|sum| std::fs::read(s.folder.join(&have.file)).is_ok_and(|f| is_sum(sum, &f)));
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

fn get(s: &Settings, address: &str, id: Option<&str>, out: &mut Vec<Got>) -> Result<(), String> {
    let place = Place::read(address)?;
    let mut asker = Asker::for_place(s, &place, true);
    if let Place::Modrinth(project) = place {
        return modrinth::get(s, &mut asker, project, id, out);
    }
    let offer = asker.offer(&place, id)?;
    let got = load(s, &asker, &offer, id)?;
    out.push(Got { from: Some(address.trim().into()), ..got });
    Ok(())
}

pub(crate) fn sum_of(file: &[u8]) -> String {
    crate::skin::hex(&Sha256::digest(file))
}

/// Whether this is the sum of a file, SHA-256 or SHA-512.
fn is_sum(sum: &str, file: &[u8]) -> bool {
    let its = if sum.len() == 128 { crate::skin::hex(&Sha512::digest(file)) } else { sum_of(file) };
    sum.eq_ignore_ascii_case(&its)
}

/// Load a plugin's file down and see that it is what it is said to be, and runs here.
fn load(s: &Settings, asker: &Asker, offer: &Offer, id: Option<&str>) -> Result<Got, String> {
    let file = asker.fetch(&offer.file, FILE_MAX, FILE_TIME)?;
    if offer.sum.as_ref().is_some_and(|sum| !is_sum(sum, &file)) {
        return Err("the file is not the one its author names (another check sum), so it is not used".into());
    }
    let folder = s.folder.join(BEFORE).join(NEW);
    std::fs::create_dir_all(&folder).map_err(|e| format!("cannot make {}: {e}", folder.display()))?;
    // Under the name it is going to have: the code made from it is kept by that.
    let there = offer.file.parse::<Uri>().map_or_else(|_| offer.file.clone(), |u| u.path().to_string());
    let there = there.rsplit('/').next().unwrap_or_default();
    let ending = kind(there).unwrap_or(WASM);
    let named = if is_script(ending) { without_version(stem(there)) } else { there.split('.').next().unwrap_or_default() };
    let name = id.map(String::from).or_else(|| Some(named.to_ascii_lowercase())).filter(|n| valid_name(n));
    // (An add-on may have its id from the owner, in its file's name. The new one gets the same.)
    let from_owner = id.is_some_and(|id| from_owner(&s.folder, id)) && addons::is_one(Path::new(ending));
    let equals = if from_owner { "=new" } else { "" };
    let its = stem(there).replace("%20", " ").replace("%2B", "+");
    let called = || offer.name.clone().unwrap_or_else(|| pack_name(&its));
    let version = offer.version.as_deref().or(version_in(&its));
    let file_name = if ending == ZIP { pack_file(id, &called(), version) } else { format!("{}{equals}{ending}", name.as_deref().unwrap_or("plugin")) };
    let at = folder.join(&file_name);
    std::fs::write(&at, file).map_err(|e| format!("cannot write {}: {e}", at.display()))?;
    let info = Ready::look_at(s, &at).and_then(|(info, wants)| match id {
        Some(id) if info.id.replace('_', "-") != id.replace('_', "-") => Err(format!("the file there is another plugin, {}", info.id)),
        _ => Ok((info, wants)),
    });
    match info {
        Ok((info, wants)) => {
            // (A pack for Java has its version from its file's name, which may not say all of it.)
            let by_name = ending == ZIP && info.version == version_in(stem(&file_name)).unwrap_or("1.0.0");
            let version = offer.version.clone().filter(|_| by_name).unwrap_or(info.version);
            Ok(Got { id: info.id, version, wants, needed_by: None, notes: Vec::new(), at, from: None })
        }
        Err(why) => {
            let _ = std::fs::remove_file(&at);
            let id = name.unwrap_or_default();
            let alone = is_script(ending) && why.contains(&format!("there is no {id}/"));
            Err(if alone { format!("{why}. Only the script itself comes from there: put its folder, {id}, into the plugins folder first") } else { why })
        }
    }
}

/// Whether an add-on there has this id because the owner put it before its name (`gems=Cool Pack.mcaddon`).
fn from_owner(folder: &Path, id: &str) -> bool {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path());
    let named = |f: &Path| f.file_name().and_then(|n| n.to_str()?.split_once('=')).is_some_and(|(its, _)| its.trim() == id);
    files.filter(|f| addons::is_one(f)).any(|f| named(&f))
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
    let mut ids: Vec<String> = files.filter_map(|f| whose(f.file_name().to_str()?)).collect();
    ids.sort();
    ids
}

/// Whose version before a file is that was kept.
fn whose(file: &str) -> Option<String> {
    Some(if kind(file)? == ZIP { id_of(file) } else { stem(file).into() })
}

/// What the file of a plugin is called where it is kept. (That of a pack for Java says which version it is.)
fn kept_as(id: &str, file: &str) -> String {
    match kind(file) {
        Some(ZIP) if is_same(&id_of(file), id) => file.into(),
        Some(ZIP) => format!("{id}={}", file.split_once('=').map_or(file, |(_, name)| name)),
        kind => format!("{id}{}", kind.unwrap_or(WASM)),
    }
}

/// The plugins that a newer version of this one goes with: a data pack's own resource pack.
pub fn goes_with(s: &Settings, id: &str) -> Option<String> {
    let all = sources(&s.folder);
    let Ok(Place::Modrinth(project)) = Place::read(all.get(id)?) else { return None };
    let looks = project.resources().address();
    all.into_iter().find(|(_, address)| *address == looks).map(|(id, _)| id)
}

fn note_source(folder: &Path, id: &str, address: &str) -> std::io::Result<()> {
    let mut all = sources(folder);
    all.insert(id.into(), address.into());
    let mut text = String::from("# Where plugins were got from (/plugins get), which is where /plugins update looks for newer ones.\n");
    all.iter().for_each(|(id, address)| text.push_str(&format!("{id} {address}\n")));
    crate::files::replace(&folder.join(SOURCES), text.as_bytes())
}

/// Where the version of a plugin that was there before is kept, if one is.
fn before(s: &Settings, id: &str) -> Option<PathBuf> {
    let files = std::fs::read_dir(s.folder.join(BEFORE)).into_iter().flatten().flatten().map(|f| f.path());
    files
        .filter(|f| f.is_file())
        .find(|f| f.file_name().and_then(|n| whose(n.to_str()?)).is_some_and(|its| its == id || kind_of(f) == Some(ZIP) && is_same(&its, id)))
}

fn kind_of(file: &Path) -> Option<&'static str> {
    file.to_str().and_then(kind)
}

/// Put a plugin's new file in the place of the one there is (its file's name), which is kept.
pub fn put(s: &Settings, got: &Got, now: Option<&str>) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("cannot put {} in the plugins folder: {e}", got.id);
    let ending = kind_of(&got.at).unwrap_or(WASM);
    let named = got.at.file_name().and_then(|n| n.to_str()).filter(|_| ending == ZIP);
    let own = named.map_or_else(|| format!("{}{ending}", got.id), String::from);
    let there = s.folder.join(&own).exists();
    // (A script has no other name than its own, so what has that name is the one there is, even if it does not run.)
    let now = now.or(Some(own.as_str()).filter(|_| there && (is_script(ending) || ending == ZIP)));
    if let Some(now) = now.filter(|now| s.folder.join(now).is_dir()) {
        return Err(format!("{now} is a folder: put the new one in its place yourself"));
    }
    let name = match now {
        _ if ending == ZIP => own.clone(),
        Some(now) if now == own || there && kind(now) == Some(ending) => now.to_string(),
        // (An add-on's name may say which id it has.)
        Some(now) if now.contains('=') && addons::is_one(&got.at) => format!("{}{ending}", stem(now)),
        None if there => format!("{}-{}{ending}", got.id, got.version),
        _ => own.clone(),
    };
    let kept = now.map(|now| keep(s, &got.id, now).map(|kept| (kept, now))).transpose().map_err(failed)?;
    if let Err(e) = std::fs::rename(&got.at, s.folder.join(name)) {
        // Better the old one than none.
        if let Some((kept, now)) = kept {
            let _ = std::fs::rename(kept, s.folder.join(now));
        }
        return Err(failed(e));
    }
    if let Some(from) = &got.from {
        note_source(&s.folder, &got.id, from).map_err(|e| format!("cannot write down in {SOURCES} where {} is from: {e}", got.id))?;
    }
    Ok(())
}

/// Take a plugin's file out of the folder, and keep it in place of the version before. Where it is then.
fn keep(s: &Settings, id: &str, file: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(s.folder.join(BEFORE))?;
    let kept = s.folder.join(BEFORE).join(kept_as(id, file));
    let old = before(s, id).filter(|b| *b != kept);
    std::fs::rename(s.folder.join(file), &kept)?;
    old.map(std::fs::remove_file).transpose()?;
    Ok(kept)
}

/// The same for whoever does not want it any more. (`back` undoes that.)
pub fn remove(s: &Settings, id: &str, file: &str) -> Result<(), String> {
    if s.folder.join(file).is_dir() {
        return Err(format!("{file} is a folder: take it out of the plugins folder yourself"));
    }
    keep(s, id, file).map(drop).map_err(|e| format!("cannot take {id} out of the plugins folder: {e}"))
}

/// What is to be put back with this plugin: a data pack's own resource pack, if the version of it that was kept is the same.
pub fn goes_back_with(s: &Settings, id: &str) -> Option<String> {
    let version = |id: &str| before(s, id).and_then(|f| version_in(stem(f.file_name()?.to_str()?)).map(String::from));
    goes_with(s, id).filter(|with| version(id).is_some_and(|v| version(with).as_ref() == Some(&v)))
}

/// Put the version of a plugin back that was there before, and keep the one that is there now
/// (its file's name).
pub fn back(s: &Settings, id: &str, now: Option<&str>) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("cannot put {id} back: {e}");
    let kept = before(s, id).filter(|_| valid_name(id)).ok_or_else(|| format!("no earlier version of {id} was kept"))?;
    let own = kept.file_name().map(|n| s.folder.join(n)).unwrap_or_default();
    let Some(now) = now else { return std::fs::rename(&kept, own).map_err(failed) };
    let folder = s.folder.join(BEFORE);
    let (place, was) = (s.folder.join(now), kept_as(id, now));
    // (One that was built may have been a script before, or the other way round.)
    let to = if kept.file_name().is_some_and(|k| *k == *was) { place.clone() } else { own };
    let aside = folder.join(NEW).join(&was);
    std::fs::create_dir_all(folder.join(NEW)).map_err(failed)?;
    let moved = std::fs::rename(&place, &aside).and_then(|()| std::fs::rename(&kept, &to));
    moved.and_then(|()| std::fs::rename(&aside, folder.join(was))).map_err(failed)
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
        assert!(matches!(read(" modrinth:terralith "), Ok(Place::Modrinth(_))));
        for none in ["modrinth:a/b", "github:a/..", "github:a/b/c", "github:a b/c", "shop", "ftp://a.org/x", "file:///etc/passwd", "https:///x", ""] {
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
    fn a_pack_has_the_same_name_in_all_its_versions() {
        for (file, name) in [
            ("Terralith_v3.0.0+26.4", "Terralith"),
            ("CropAndKettle-v1.4.1-Data-Pack", "CropAndKettle-Data-Pack"),
            ("CropAndKettle-v1.4.1-Resource-Pack", "CropAndKettle-Resource-Pack"),
            ("apple-enchant-1.3.4+mc26.4-datapack", "apple-enchant-datapack"),
            ("Cool Pack-2.0-beta.3", "Cool Pack"),
            ("cool-2-beta", "cool"),
            ("cool-2-beta3", "cool"),
            ("songs-1999-christmas-discs", "songs-1999-christmas-discs"),
            ("Dungeons and Taverns v6.2.0", "Dungeons and Taverns"),
            ("frostfall", "frostfall"),
        ] {
            assert_eq!(pack_name(file), name);
        }
        let file = |id: Option<&str>, called: &str, version: Option<&str>| pack_file(id, called, version);
        assert_eq!(file(Some("some_lib"), "Some: Lib.", Some("7")), "Some Lib-7.zip");
        assert_eq!(file(Some("wwoo"), "Overhauled \u{1f333} World", Some("v2/3")), "wwoo=Overhauled  World-v23.zip");
        assert_eq!([file(Some("a"), "???", None), file(None, "", None)], ["a.zip", "pack.zip"]);
        // A long name still tells a data pack from the resource pack beside it.
        let long = ["", "-rp"].map(|end| id_of(&format!("a-pack-with-quite-a-long-name-for-it{end}.zip")));
        assert_eq!(long, ["a-pack-with-quite-a-long-name-for-it", "a-pack-with-quite-a-long-name-for-it-rp"]);
        assert_eq!(["Some Lib-7.zip", "wwoo=Overhauled World-1.zip", "shop-1.2.wasm"].map(id_of), ["some_lib", "wwoo", "shop"]);
        assert_eq!([kept_as("some-lib", "Some Lib-7.zip"), kept_as("b", "a=Cool.zip"), kept_as("b", "Cool.js")], ["Some Lib-7.zip", "b=Cool.zip", "b.js"]);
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
        assert_eq!(offer("v2", &["shop-1.4.js"], Some("shop")), is("shop-1.4.js", Some("1.4")));
        let both = ["my_shop-1.3.wasm", "bank_v2.0.1.wasm", "bank-notes.wasm"];
        assert_eq!(offer("v9", &both, Some("my-shop")), is("my_shop-1.3.wasm", Some("1.3")));
        assert_eq!(offer("v9", &both, Some("bank")), is("bank_v2.0.1.wasm", Some("2.0.1")));
        assert_eq!(offer("v9", &both, Some("bank-notes")), is("bank-notes.wasm", None));
        assert_eq!(offer("v3", &["Salt.Marsh-1.2.mcaddon", "readme.md"], None), is("Salt.Marsh-1.2.mcaddon", Some("1.2")));
        // A zip may be a resource pack, or anything: it is one if there is nothing else.
        assert_eq!(offer("v3", &["Frost-1.2.zip", "readme.md"], None), is("Frost-1.2.zip", Some("1.2")));
        assert_eq!(offer("v3", &["source.zip", "shop.wasm"], None), is("shop.wasm", Some("3")));
        for none in [offer("v9", &both, None), offer("v9", &both, Some("market")), offer("v9", &["a.tar"], None)] {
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
    fn plugins_are_found() {
        // Projects on GitHub, by words.
        assert_eq!(
            question("shop & bänk"),
            "https://api.github.com/search/repositories?q=topic%3Aflint-mc-plugin%20archived%3Afalse%20shop%20%26%20b%C3%A4nk&sort=stars&per_page=20"
        );
        let answer = serde_json::json!({"items": [
            {"full_name": "some-one/shop", "description": "§cShops\nand more", "stargazers_count": 12},
            {"full_name": "some-one/../x", "description": "no name for a project", "stargazers_count": 1},
            {"full_name": "a/b", "description": null},
        ]});
        let project = |address: &str, about: &str, liked| Found::Project { address: address.into(), about: about.into(), liked };
        assert_eq!(projects(&answer), [project("github:some-one/shop", "cShops", 12), project("github:a/b", "", 0)]);
        assert_eq!(projects(&serde_json::json!({"message": "no"})), []);
        assert_eq!(short(&"many words, ".repeat(11)), format!("{}many words...", "many words, ".repeat(9)));
        assert_eq!([short("few\nwords"), short(&"x".repeat(120))], ["few".to_string(), "x".repeat(120)]);

        // What there is in one: each plugin as the newest release for everybody has it.
        let plugin = |get: &str, id: &str, version: Option<&str>, news: Option<&str>| Found::Plugin {
            get: get.into(),
            id: id.into(),
            version: version.map(String::from),
            news: news.map(String::from),
        };
        let release = |tag: &str, early: bool, files: &[&str]| {
            let files: Vec<_> = files.iter().map(|f| serde_json::json!({"name": f, "browser_download_url": format!("https://x/{f}")})).collect();
            serde_json::json!({"tag_name": tag, "name": "Better", "prerelease": early, "assets": files})
        };
        let all = serde_json::json!([
            release("v3", true, &["shop-3.0.wasm"]),
            release("v2", false, &["shop-2.1.wasm", "My_Bank.wasm", "notes.txt"]),
            release("v1", false, &["shop-1.0.wasm", "old-1.0.wasm"]),
        ]);
        let here = [
            plugin("github:a/b my-bank", "my-bank", None, None),
            plugin("github:a/b old", "old", Some("1.0"), None),
            plugin("github:a/b shop", "shop", Some("2.1"), None),
        ];
        assert_eq!(plugins_in(&all, "a/b"), here);
        let one = serde_json::json!([release("v2", false, &["shop.wasm"]), release("v1", false, &["shop.wasm"])]);
        assert_eq!(plugins_in(&one, "a/b"), [plugin("github:a/b", "shop", Some("2"), Some("Better"))]);

        // And on a list, which may be of the owner's own network if they typed it.
        let one = serde_json::json!({"version": "1.1", "file": "x/shop-1.1.wasm", "news": "New"});
        let site =
            site(vec![("/one.json", one.to_string().into()), ("/all.json", serde_json::json!({"shop": one, "a b": one, "bank": {}}).to_string().into())]);
        let find = |what: &str| find(&Settings::default(), what);
        assert_eq!(find(&format!("{site}/one.json")), Ok(vec![plugin(&format!("{site}/one.json"), "shop", Some("1.1"), Some("New"))]));
        assert_eq!(find(&format!("{site}/all.json")), Ok(vec![plugin(&format!("{site}/all.json shop"), "shop", Some("1.1"), Some("New"))]));
        assert!(find(&format!("{site}/shop.wasm")).unwrap_err().contains("/plugins get "));
        assert!(Wish::Find("github:a".into()).trouble().is_some() && Wish::Find("shop with rent".into()).trouble().is_none());
    }

    #[test]
    fn scripts_and_built_ones_take_turns() {
        let folder = std::env::temp_dir().join(format!("flint-tests-turns-{}", std::process::id()));
        std::fs::create_dir_all(folder.join(BEFORE).join(NEW)).unwrap();
        let s = Settings { folder: folder.clone(), ..Settings::default() };
        let there = || {
            let mut all: Vec<String> = KINDS.iter().flat_map(|k| ["shop", "shop-1", "previous.versions/shop"].map(|n| format!("{n}{k}"))).collect();
            all.retain(|f| folder.join(f).is_file());
            all.iter().map(|f| format!("{f}={}", std::fs::read_to_string(folder.join(f)).unwrap())).collect::<Vec<_>>().join(" ")
        };
        let got = |version: &str, ending: &str| {
            let at = folder.join(BEFORE).join(NEW).join(format!("shop{ending}"));
            std::fs::write(&at, version).unwrap();
            Got { id: "shop".into(), version: version.into(), wants: None, needed_by: None, notes: Vec::new(), at, from: None }
        };
        put(&s, &got("1", JS), None).unwrap();
        assert_eq!(there(), "shop.js=1");
        // Also over one that does not run, which nobody names here.
        put(&s, &got("2", JS), None).unwrap();
        assert_eq!(there(), "shop.js=2 previous.versions/shop.js=1");
        put(&s, &got("3", WASM), Some("shop.js")).unwrap();
        assert_eq!(there(), "shop.wasm=3 previous.versions/shop.js=2");
        assert_eq!(kept(&s), ["shop"]);
        assert_eq!([kind("shop.ts"), kind("flint-plugin.d.ts")], [Some(TS), None]);
        back(&s, "shop", Some("shop.wasm")).unwrap();
        assert_eq!(there(), "previous.versions/shop.wasm=3 shop.js=2");
        back(&s, "shop", Some("shop.js")).unwrap();
        assert_eq!(there(), "shop.wasm=3 previous.versions/shop.js=2");
        // One that was built may have another file name, and keeps it.
        std::fs::rename(folder.join("shop.wasm"), folder.join("shop-1.wasm")).unwrap();
        put(&s, &got("4", JS), Some("shop-1.wasm")).unwrap();
        assert_eq!(there(), "previous.versions/shop.wasm=3 shop.js=4");
        std::fs::remove_file(folder.join("shop.js")).unwrap();
        back(&s, "shop", None).unwrap();
        assert_eq!(there(), "shop.wasm=3");
        assert!(back(&s, "shop", Some("shop.wasm")).is_err());
        // An add-on keeps the id its owner gave it, and a folder is left alone.
        let named = "shop=Cool Pack.mcaddon";
        std::fs::write(folder.join(named), "5").unwrap();
        assert!(from_owner(&folder, "shop") && !from_owner(&folder, "cool"));
        put(&s, &got("6", ".mcaddon"), Some(named)).unwrap();
        let read = |f: &str| std::fs::read_to_string(folder.join(f)).unwrap();
        assert_eq!([read(named), read("previous.versions/shop.mcaddon")], ["6", "5"]);
        back(&s, "shop", Some(named)).unwrap();
        assert_eq!([read(named), read("previous.versions/shop.mcaddon")], ["5", "6"]);
        std::fs::create_dir(folder.join("cool.mcaddon")).unwrap();
        assert!(put(&s, &got("7", ".mcaddon"), Some("cool.mcaddon")).unwrap_err().contains("is a folder"));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_list_names_one_plugin_or_several() {
        let url = "https://a.org/list.json";
        let one = serde_json::json!({"version": "1.1", "file": "shop.wasm", "sha256": "00", "news": "New"});
        let offer =
            Offer { version: Some("1.1".into()), file: "https://a.org/shop.wasm".into(), sum: Some("00".into()), news: Some("New".into()), ..Offer::default() };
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
