//! Data packs and resource packs from Modrinth, where most who make them put them. The address of one is
//! `modrinth:terralith`, or that of its page (`https://modrinth.com/datapack/terralith`).
//!
//! A project there has versions, each for some versions of the game and with one file or more: a data pack
//! may have a resource pack of its own beside it. That one is a plugin of its own here, whose address is
//! `modrinth:terralith/resources`, so that both get their newer versions. What else a pack cannot do
//! without comes with it.

use super::{Asker, Found, Got, Offer, ZIP, coded, id_of, is_same, kind, load, plain, short};
use crate::plugin::Settings;
use crate::vanilla::VERSION;
use serde_json::Value;
use std::collections::{BTreeSet, VecDeque};
use std::path::Path;

/// Where its answers come from.
pub const SITE: &str = "https://api.modrinth.com/v2";

/// The same, or what `FLINT_MODRINTH` names: one of a test's own.
pub fn site() -> String {
    std::env::var("FLINT_MODRINTH").unwrap_or_else(|_| SITE.into())
}

/// How addresses there begin here.
pub const START: &str = "modrinth:";
/// What stands behind the address of a data pack's own resource pack.
const RESOURCES: &str = "resources";
/// The most packs that come with one that needs them.
const MOST: usize = 16;
/// How many projects are shown of those that go with some words.
const PROJECTS: usize = 10;

/// The versions of the game whose packs go with this one: `26.4` for 26.4.1 as well, which only mends what was wrong
/// in it. (Two in five packs name the first alone.)
fn games() -> Vec<String> {
    let first = VERSION.splitn(3, '.').take(2).collect::<Vec<_>>().join(".");
    let mut all = vec![VERSION.to_string(), first];
    all.dedup();
    all
}

/// `["a","b"]` as it stands in an address.
fn list(names: &[String]) -> String {
    format!("%5B{}%5D", names.iter().map(|n| format!("%22{}%22", n.replace(':', "%3A"))).collect::<Vec<_>>().join("%2C"))
}

/// What Modrinth calls the two kinds of packs.
const DATA: &str = "datapack";
const LOOKS: &str = "minecraft";

/// A project there, or the resource pack that belongs to its data pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    name: String,
    resources: bool,
}

/// The project that an address names, if it is one of Modrinth's.
pub fn read(text: &str) -> Option<Result<Project, String>> {
    let page = ["https://modrinth.com/", "https://www.modrinth.com/"].iter().find_map(|site| text.strip_prefix(site));
    let path = text.strip_prefix(START).or_else(|| page.map(|p| p.split_once('/').map_or("", |(_, project)| project)))?;
    let path = path.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
    let (name, rest) = path.split_once('/').unwrap_or((path, ""));
    let good = |c: char| c.is_ascii_alphanumeric() || "-_.!@$()+,'`\"".contains(c);
    Some(if name.is_empty() || name.len() > 64 || name.starts_with('.') || !name.chars().all(good) {
        Err(format!("{text} is no project on Modrinth: its address is as in {START}terralith"))
    } else if rest.starts_with("version/") {
        Err(format!("That is one version of it. {START}{name} is always the newest one that goes with this Flint"))
    } else if rest == RESOURCES || page.is_some() || rest.is_empty() {
        Ok(Project { name: name.into(), resources: rest == RESOURCES && page.is_none() })
    } else {
        Err(format!("{text} is no project on Modrinth: write {START}{name}"))
    })
}

impl Project {
    pub fn address(&self) -> String {
        format!("{START}{}{}", self.name, if self.resources { format!("/{RESOURCES}") } else { String::new() })
    }

    /// The id it gets as a plugin.
    fn id(&self) -> String {
        let end = if self.resources { "_resources" } else { "" };
        let id = crate::plugin::addons::pack_id(&self.name.replace('-', "_"));
        format!("{}{end}", id.chars().take(64 - end.len()).collect::<String>().trim_end_matches('_'))
    }

    /// The resource pack beside its data pack.
    pub fn resources(&self) -> Project {
        Project { resources: true, ..self.clone() }
    }
}

/// What a project says of itself.
struct About {
    /// Its name in addresses.
    slug: String,
    title: String,
    description: String,
    /// What there are versions for: Modrinth's names for packs, mod loaders and kinds of servers.
    kinds: Vec<String>,
}

fn texts(list: &Value) -> Vec<String> {
    list.as_array().into_iter().flatten().filter_map(|t| t.as_str().map(plain)).collect()
}

fn told(project: &Value) -> Option<About> {
    let text = |key: &str| project[key].as_str().map(plain).filter(|t| !t.is_empty());
    let slug = text("slug")?;
    read(&format!("{START}{slug}"))?.ok()?;
    let title = text("title").unwrap_or_else(|| slug.clone());
    Some(About { title, slug, description: project["description"].as_str().map(short).unwrap_or_default(), kinds: texts(&project["loaders"]) })
}

/// The version of a project to take.
#[derive(Debug, PartialEq, Eq)]
struct Choice {
    offer: Offer,
    /// Its data pack has a resource pack beside it, and cannot do without that one.
    looks: Option<bool>,
    /// It is a mod too, and what it needs may be for that.
    mod_too: bool,
    /// The game's versions it is made for, if this one is not among them.
    made_for: Option<String>,
}

/// The newest of these versions: one that is finished, if there is any.
fn newest(versions: &Value) -> Option<&Value> {
    let there = versions.as_array().into_iter().flatten().filter(|v| v["status"].as_str().is_none_or(|s| s == "listed"));
    // (Dates as they write them sort like texts.)
    there.max_by_key(|v| (v["version_type"] == "release", v["date_published"].as_str().unwrap_or_default().to_string()))
}

fn choose(version: &Value, about: &About, resources: bool) -> Result<Choice, String> {
    let all = || version["files"].as_array().into_iter().flatten().filter(|f| f["filename"].as_str().and_then(kind) == Some(ZIP));
    let is_looks = |f: &&Value| f["file_type"].as_str().is_some_and(|t| t.ends_with("resource-pack"));
    let looks = || all().find(is_looks);
    let file = if resources { looks() } else { all().filter(|f| !is_looks(f)).max_by_key(|f| f["primary"] == true) };
    let text = |v: &Value| v.as_str().map(plain).filter(|t| !t.is_empty());
    let number = text(&version["version_number"]);
    let what = if resources { "resource pack beside it" } else { "zip file" };
    let of = || format!("{}{} on Modrinth", about.title, number.as_ref().map(|n| format!(" {n}")).unwrap_or_default());
    let file = file.ok_or_else(|| format!("{} has no {what}", of()))?;
    let theirs = texts(&version["game_versions"]);
    let fits = games().iter().any(|g| theirs.contains(g));
    let kinds = texts(&version["loaders"]);
    let needs = version["dependencies"].as_array().into_iter().flatten().filter(|d| !resources && d["dependency_type"] == "required");
    Ok(Choice {
        offer: Offer {
            file: file["url"].as_str().ok_or("Modrinth does not say where the file is")?.into(),
            sum: file["hashes"]["sha512"].as_str().map(String::from),
            news: text(&version["name"]).filter(|n| number.as_ref().is_none_or(|v| !n.contains(v.as_str()))),
            name: Some(format!("{}{}", about.title, if resources { " Resources" } else { "" })),
            version: number,
            needs: needs.filter_map(|d| text(&d["project_id"])).collect(),
        },
        looks: looks().filter(|_| !resources).map(|f| f["file_type"] == "required-resource-pack"),
        mod_too: kinds.iter().any(|k| ![DATA, LOOKS].contains(&k.as_str())),
        made_for: (!fits).then(|| theirs.iter().take(3).cloned().collect::<Vec<_>>().join(", ")),
    })
}

impl About {
    /// Whether there are packs of it, and not only a mod or the like.
    fn is_pack(&self) -> bool {
        [DATA, LOOKS].iter().any(|kind| self.kinds.iter().any(|k| k == kind))
    }
}

impl Asker {
    fn about(&mut self, name: &str) -> Result<About, String> {
        let url = format!("{}/project/{}", self.modrinth, coded(name));
        let project = self.json(&url).map_err(|e| if e.contains("nothing at") { format!("There is no {name} on Modrinth") } else { e })?;
        told(&project).ok_or_else(|| format!("Modrinth does not say what {name} is"))
    }

    fn choice(&mut self, project: &Project, about: &About) -> Result<Choice, String> {
        let there = |kind: &&&str| about.kinds.iter().any(|k| k == **kind);
        let Some(kind) = [DATA, LOOKS].iter().find(there) else {
            let kinds = if about.kinds.is_empty() { "nothing yet".into() } else { about.kinds.join(", ") };
            return Err(format!("{} on Modrinth is there for {kinds}. Flint takes data packs and resource packs from there", about.title));
        };
        let url = format!("{}/project/{}/version?include_changelog=false&loaders={}", self.modrinth, coded(&about.slug), list(&[kind.to_string()]));
        // The newest one for this version of the game, or else the newest there is.
        let fitting = self.json(&format!("{url}&game_versions={}", list(&games())))?;
        let all = if newest(&fitting).is_none() { self.json(&url)? } else { Value::Null };
        let version = newest(&fitting).or_else(|| newest(&all)).ok_or_else(|| format!("{} on Modrinth has no version yet", about.title))?;
        choose(version, about, project.resources)
    }

    /// What there is of this project now.
    pub(super) fn on_modrinth(&mut self, project: &Project) -> Result<Offer, String> {
        let about = self.about(&project.name)?;
        Ok(self.choice(project, &about)?.offer)
    }

    /// What to tell the owner of a newer version that needs these projects.
    pub(super) fn needed(&mut self, s: &Settings, needs: &[String]) -> Vec<String> {
        let packs = needs.iter().filter_map(|name| self.about(name).ok()).filter(About::is_pack);
        let packs = packs.map(|about| (Project { name: about.slug, resources: false }, about.title)).filter(|(p, _)| !is_here(&s.folder, &p.id()));
        packs.map(|(p, title)| format!("§eIt needs {title} now: /plugins get {}", p.address())).collect()
    }

    /// The same for whoever looks before they take it.
    pub(super) fn seen_on_modrinth(&mut self, project: &Project) -> Result<Found, String> {
        let about = self.about(&project.name)?;
        let choice = self.choice(project, &about)?;
        let project = Project { name: about.slug.clone(), ..project.clone() };
        let news = match choice.made_for {
            Some(games) => format!("{}. {}", about.description.trim_end_matches('.'), not_for(&games)),
            None => about.description,
        };
        Ok(Found::Plugin { get: project.address(), id: project.id(), version: choice.offer.version, news: Some(news).filter(|n| !n.is_empty()) })
    }

    /// The data packs that go with these words, those that most people have first.
    pub(super) fn search_modrinth(&mut self, words: &str) -> Result<Vec<Found>, String> {
        let url = question(&self.modrinth, words);
        Ok(projects(&self.json(&url)?))
    }
}

fn not_for(games: &str) -> String {
    format!("It is made for {games} of the game, and nobody says that it goes with {VERSION}")
}

fn question(site: &str, words: &str) -> String {
    let order = if words.is_empty() { "downloads" } else { "relevance" };
    let kinds = list(&[format!("categories:{DATA}")]);
    let games = list(&games().iter().map(|g| format!("versions:{g}")).collect::<Vec<_>>());
    format!("{site}/search?query={}&index={order}&limit={PROJECTS}&facets=%5B{kinds}%2C{games}%5D", coded(words))
}

fn projects(answer: &Value) -> Vec<Found> {
    let project = |p: &Value| {
        let address = format!("{START}{}", p["slug"].as_str()?);
        read(&address)?.ok()?;
        Some(Found::Project { address, about: p["description"].as_str().map(short).unwrap_or_default(), liked: p["downloads"].as_u64().unwrap_or(0) })
    };
    answer["hits"].as_array().into_iter().flatten().filter_map(project).take(PROJECTS).collect()
}

/// Get a pack with all it needs. `id`: what its owner wants to call it.
pub(super) fn get(s: &Settings, asker: &mut Asker, project: Project, id: Option<&str>, out: &mut Vec<Got>) -> Result<(), String> {
    let mut todo = VecDeque::from([(project, id.map(String::from), None::<String>)]);
    let mut seen = BTreeSet::new();
    while let Some((project, id, needed_by)) = todo.pop_front() {
        let about = asker.about(&project.name)?;
        let project = Project { name: about.slug.clone(), ..project };
        let id = id.unwrap_or_else(|| project.id());
        if !seen.insert(project.address()) || needed_by.is_some() && is_here(&s.folder, &id) {
            continue;
        }
        if seen.len() > MOST {
            return Err(format!("{} needs more than {MOST} other packs", out.first().map_or("It", |g| &g.id)));
        }
        let because = |why: String| needed_by.as_ref().map_or(why.clone(), |by| format!("{by} needs {}: {why}", about.title));
        let choice = asker.choice(&project, &about).map_err(because)?;
        let got = load(s, asker, &choice.offer, Some(&id)).map_err(because)?;
        let mut notes: Vec<String> = choice.made_for.iter().map(|games| format!("§e{}", not_for(games))).collect();
        match choice.looks {
            // (What it is called follows the pack it belongs to.)
            Some(true) => todo.push_back((project.resources(), None, Some(about.title.clone()))),
            Some(false) => notes.push(format!("§7It has a resource pack too: /plugins get {}", project.resources().address())),
            None => {}
        }
        for name in &choice.offer.needs {
            let other = asker.about(name)?;
            if other.is_pack() {
                todo.push_back((Project { name: other.slug, resources: false }, None, Some(about.title.clone())));
            } else if !choice.mod_too {
                notes.push(format!("§eIt needs {}, which is no pack but a mod or a plugin for other servers", other.title));
            }
        }
        out.push(Got { from: Some(project.address()), needed_by, notes, ..got });
    }
    Ok(())
}

/// Whether a plugin of this name lies in the folder.
fn is_here(folder: &Path, id: &str) -> bool {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    files.filter_map(|f| f.file_name().into_string().ok()).any(|f| kind(&f).is_some() && is_same(&id_of(&f), id))
}

#[cfg(test)]
mod tests {
    use super::super::tests::site;
    use super::super::{Have, Wish, see_to, sources};
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    #[test]
    fn addresses_there_are_read() {
        let is = |name: &str, resources| Some(Ok(Project { name: name.into(), resources }));
        for same in
            ["modrinth:terralith", "https://modrinth.com/datapack/terralith", "https://modrinth.com/mod/terralith/versions?g=26.4", "modrinth:terralith/"]
        {
            assert_eq!(read(same), is("terralith", false), "{same}");
        }
        assert_eq!(read("modrinth:terralith/resources"), is("terralith", true));
        assert_eq!(read("modrinth:terralith/resources").unwrap().unwrap().address(), "modrinth:terralith/resources");
        for none in ["modrinth:", "modrinth:a b", "modrinth:../x", "modrinth:a/b", "https://modrinth.com/", "https://modrinth.com/datapack/a/version/1.0"] {
            assert!(read(none).unwrap().is_err(), "{none}");
        }
        assert_eq!(read("github:a/b"), None);
        let id = |name: &str, resources| Project { name: name.into(), resources }.id();
        assert_eq!(
            [id("blaze-and-caves", false), id("Wwoo!", false), id("a-name-that-is-far-longer-than-most-are-and-longer-than-an-id-may-be", true)],
            ["blaze_and_caves", "wwoo", "a_name_that_is_far_longer_than_most_are_and_longer_tha_resources"]
        );
    }

    fn version(number: &str, date: &str, kind: &str, games: &[&str], files: Value) -> Value {
        json!({"version_number": number, "version_type": kind, "date_published": date, "game_versions": games, "loaders": ["datapack"], "files": files, "status": "listed", "name": "Better"})
    }

    #[test]
    fn the_versions_before_a_mended_one_count() {
        let games = games();
        assert!(games.len() <= 2 && games[0] == VERSION && games.iter().all(|g| VERSION.starts_with(g.as_str())), "{games:?}");
        assert_eq!(list(&["a:1".into(), "b".into()]), "%5B%22a%3A1%22%2C%22b%22%5D");
    }

    #[test]
    fn the_newest_finished_version_counts() {
        let zip = |name: &str, primary: bool, of: Value| json!({"filename": name, "primary": primary, "url": format!("https://x/{name}"), "hashes": {"sha512": "ab"}, "file_type": of});
        let files = json!([zip("a.jar", true, json!(null)), zip("looks.zip", false, json!("optional-resource-pack")), zip("a.zip", false, json!(null))]);
        let all = json!([
            version("1.0", "2026-01-01", "release", &[VERSION], files.clone()),
            version("1.2", "2026-03-01", "release", &["26.3", VERSION], files.clone()),
            version("1.3", "2026-04-01", "beta", &[VERSION], files.clone()),
            {"version_number": "2.0", "version_type": "release", "date_published": "2026-09-01", "status": "archived"},
        ]);
        let about = About { slug: "a".into(), title: "A Pack".into(), description: String::new(), kinds: vec![DATA.into()] };
        let choice = choose(newest(&all).unwrap(), &about, false).unwrap();
        assert_eq!(choice.offer.version.as_deref(), Some("1.2"));
        assert_eq!((choice.offer.file.as_str(), choice.looks, choice.made_for), ("https://x/a.zip", Some(false), None));
        assert_eq!(choose(newest(&all).unwrap(), &about, true).unwrap().offer.file, "https://x/looks.zip");
        let old = version("1.0", "2026-01-01", "beta", &["1.21", "26.1"], json!([zip("a.zip", false, json!(null))]));
        let choice = choose(&old, &about, false).unwrap();
        assert_eq!((choice.made_for.as_deref(), choice.looks), (Some("1.21, 26.1"), None));
        assert!(choose(&old, &about, true).unwrap_err().contains("A Pack 1.0 on Modrinth has no resource pack"));
        assert!(newest(&json!([])).is_none() && newest(&json!({"error": "x"})).is_none());
    }

    #[test]
    fn projects_are_found_by_words() {
        assert_eq!(
            question(SITE, "big & caves"),
            format!(
                "https://api.modrinth.com/v2/search?query=big%20%26%20caves&index=relevance&limit=10&facets=%5B%5B%22categories%3Adatapack%22%5D%2C{}%5D",
                list(&games().iter().map(|g| format!("versions:{g}")).collect::<Vec<_>>())
            )
        );
        let answer = json!({"hits": [{"slug": "terralith", "description": "§cLand\nmore", "downloads": 12}, {"slug": "../x"}, {"description": "none"}]});
        assert_eq!(projects(&answer), [Found::Project { address: "modrinth:terralith".into(), about: "cLand".into(), liked: 12 }]);
        assert_eq!(projects(&json!([])), []);
    }

    /// A data pack with one function.
    fn pack(text: &str) -> Vec<u8> {
        let meta = r#"{"pack": {"description": "test", "min_format": 129, "max_format": 129}}"#;
        let mut zip = crate::plugin::zip::Zip::new();
        zip.file("pack.mcmeta", meta.as_bytes());
        zip.file("data/a/function/x.mcfunction", text.as_bytes());
        zip.finish()
    }

    /// A pack comes with what it needs, is updated from where it came, and keeps its name and version.
    #[test]
    fn a_pack_comes_with_what_it_needs() {
        let root = std::env::temp_dir().join(format!("flint-tests-modrinth-{}", std::process::id()));
        let folder = root.join("plugins");
        std::fs::create_dir_all(&folder).unwrap();
        let sum = |f: &[u8]| {
            use sha2::Digest;
            crate::skin::hex(&sha2::Sha512::digest(f))
        };
        let project =
            |slug: &str, title: &str, kinds: &[&str]| json!({"slug": slug, "title": title, "description": "Good", "loaders": kinds}).to_string().into_bytes();
        let asked = |slug: &str, games: bool| -> &'static str {
            let games = if games { format!("&game_versions={}", list(&super::games())) } else { String::new() };
            format!("/project/{slug}/version?include_changelog=false&loaders=%5B%22datapack%22%5D{games}").leak()
        };
        // The site's files lie at the site itself, whose address nobody knows before it is there: so by a second one.
        let (one, two, lib, looks) = (pack("say 1"), pack("say 2"), pack("say lib"), pack("say looks"));
        let files = site(vec![("/one.zip", one.clone()), ("/two.zip", two.clone()), ("/lib.zip", lib.clone()), ("/looks.zip", looks.clone())]);
        let file = |name: &str, f: &[u8], of: Value| json!({"filename": name, "primary": of.is_null(), "url": format!("{files}/{name}"), "hashes": {"sha512": sum(f)}, "file_type": of});
        let main = |number: &str, f: Value, needs: &[&str]| {
            let mut v = version(number, "2026-01-01", "release", &[VERSION], json!([f, file("looks.zip", &looks, json!("required-resource-pack"))]));
            v["dependencies"] = needs.iter().map(|n| json!({"project_id": n, "dependency_type": "required"})).collect();
            json!([v]).to_string().into_bytes()
        };
        let library = json!([version("7", "2026-01-01", "release", &["26.3"], json!([file("lib.zip", &lib, json!(null))]))]).to_string().into_bytes();
        let there = |main: Vec<u8>| {
            site(vec![
                ("/project/big-caves", project("big-caves", "Big Caves!", &["datapack", "fabric"])),
                ("/project/LIB1", project("some-lib", "Some: Lib", &["datapack"])),
                ("/project/some-lib", project("some-lib", "Some: Lib", &["datapack"])),
                ("/project/api", project("api", "An API", &["fabric"])),
                (asked("big-caves", true), main),
                (asked("some-lib", true), b"[]".to_vec()),
                (asked("some-lib", false), library.clone()),
            ])
        };
        let site = there(main("1.0", file("one.zip", &one, json!(null)), &["LIB1", "api"]));
        let mut s = Settings { folder: folder.clone(), code_folder: root.join("code"), modrinth: site, ..Settings::default() };

        let got = see_to(&s, Wish::Get("https://modrinth.com/datapack/big-caves".into(), None));
        let all: Vec<_> = got.got.iter().map(|g| (g.id.as_str(), g.version.as_str())).collect();
        assert_eq!(all, [("big_caves", "1.0"), ("big_caves_resources", "1.0"), ("some_lib", "7")], "{:?}", got.lines);
        let notes: Vec<_> = got.got.iter().map(|g| g.notes.join("|")).collect();
        assert_eq!(notes, ["§eIt needs An API, which is no pack but a mod or a plugin for other servers", "", &format!("§e{}", not_for("26.3"))]);
        assert_eq!(got.got.iter().map(|g| g.needed_by.as_deref()).collect::<Vec<_>>(), [None, Some("Big Caves!"), Some("Big Caves!")]);
        for g in &got.got {
            super::super::put(&s, g, None).unwrap();
        }
        let packs_there = |of: &Path| {
            let mut all: Vec<String> = std::fs::read_dir(of).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).collect();
            all.retain(|f| f.ends_with(ZIP));
            all.sort();
            all
        };
        assert_eq!(packs_there(&folder), ["Big Caves! Resources-1.0.zip", "Big Caves!-1.0.zip", "Some Lib-7.zip"]);
        assert_eq!(sources(&folder)["big_caves_resources"], "modrinth:big-caves/resources");
        let have = |version: &str, file: &str| Have { id: "big_caves".into(), version: version.into(), file: file.into(), updates: String::new(), wants: None };
        let look = |s: &Settings, version: &str, file: &str| see_to(s, Wish::Look(vec![have(version, file)])).lines.join("\n");
        assert!(look(&s, "1.0", "Big Caves!-1.0.zip").contains("Nothing newer than big_caves 1.0"));

        // A newer one: the library is there already.
        s.modrinth = there(main("1.1", file("two.zip", &two, json!(null)), &["LIB1"]));
        assert!(look(&s, "1.0", "Big Caves!-1.0.zip").contains("big_caves 1.1 is there, you have 1.0"));
        let again = see_to(&s, Wish::Get("modrinth:big-caves".into(), None));
        assert_eq!(again.got.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["big_caves"], "{:?}", again.lines);
        let new = see_to(&s, Wish::Update(vec![have("1.0", "Big Caves!-1.0.zip")]));
        let before = |f: &str| -> PathBuf { folder.join(super::super::BEFORE).join(f) };
        super::super::put(&s, &new.got[0], Some("Big Caves!-1.0.zip")).unwrap();
        assert_eq!(packs_there(&folder), ["Big Caves! Resources-1.0.zip", "Big Caves!-1.1.zip", "Some Lib-7.zip"]);
        assert!(before("Big Caves!-1.0.zip").is_file());
        assert_eq!(super::super::kept(&s), ["big_caves"]);
        super::super::back(&s, "big_caves", Some("Big Caves!-1.1.zip")).unwrap();
        assert!(folder.join("Big Caves!-1.0.zip").is_file() && before("Big Caves!-1.1.zip").is_file() && !before("Big Caves!-1.0.zip").exists());

        let none = see_to(&s, Wish::Get("modrinth:api".into(), None)).lines.join("\n");
        assert!(none.contains("An API on Modrinth is there for fabric. Flint takes data packs"), "{none}");
        assert!(see_to(&s, Wish::Get("modrinth:nothing".into(), None)).lines[0].contains("There is no nothing on Modrinth"));
        let _ = std::fs::remove_dir_all(root);
    }
}
