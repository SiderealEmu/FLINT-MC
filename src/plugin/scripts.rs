//! Scripts: plugins that are one file of JavaScript or TypeScript in the plugins folder (`plugins/welcome.js`),
//! with nothing to install or build.
//!
//! What runs them is a plugin itself, one for all of them, that Flint holds: the JavaScript engine with
//! the JavaScript SDK in it (`npm run scripts` in plugin-sdk/js makes it, before Flint is built). Each instance of it asks which script it is and becomes that one, so everything else in here
//! that has to do with plugins knows nothing of scripts. Bedrock add-ons are run by it too (`addons`): it makes
//! a plugin of their files.

use super::addons::{self, Pack};
use super::compiled;
use super::java_pack;
use super::powers::Powers;
use super::repaint;
use super::{PackEdition, PackFile};
use crate::game::plugin_packs::Source;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::{Component as Part, Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};
use wasmtime::component::{Component, Linker};
use wasmtime::{Engine, StoreContextMut as Of};

/// What runs scripts, packed. (Empty in a Flint that was built without it.)
static RUNNER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/scripts.wasm.gz"));

/// What editors know of what scripts can use, packed. (Empty as well then.)
static TYPES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/scripts.d.ts.gz"));

/// What its code is kept as. (No plugin's file can be called that and be a script as well.)
pub const KEPT_AS: &str = "(scripts)";

/// How long the first instance of a script may take to make of it what the engine runs.
pub const FIRST_LOOK: Duration = Duration::from_secs(30);

/// The biggest file a script can read.
const MOST: u64 = 64 << 20;

/// Whether this Flint can run scripts at all.
pub fn there() -> bool {
    !RUNNER.is_empty()
}

/// A `.d.ts` file with all that scripts can use.
pub fn types() -> Option<String> {
    let mut text = String::new();
    flate2::read::GzDecoder::new(TYPES).read_to_string(&mut text).ok().filter(|n| *n > 0)?;
    Some(text)
}

/// How much WebAssembly there is to make code of for all scripts together.
pub fn weight() -> u64 {
    // (Its length unpacked is the last thing in a packed file.)
    RUNNER.last_chunk().map_or(0, |n| u32::from_le_bytes(*n) as u64)
}

/// Whether a file in the plugins folder is a script or an add-on, by its name.
pub fn is_one(file: &Path) -> bool {
    addons::is_one(file) || is_script(file)
}

/// Whether a file is a script, by its name.
pub fn is_script(file: &Path) -> bool {
    let name = file.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    // (What ends in `.d.ts` only tells editors of types.)
    name.ends_with(".js") || (name.ends_with(".ts") && !name.ends_with(".d.ts"))
}

/// What runs scripts, as code for this machine.
pub fn component(engine: &Engine, folder: &Path, making: impl FnOnce()) -> Result<Component, String> {
    if !there() {
        return Err("this Flint was built without what runs scripts (see plugin-sdk/js/README.md, \"Scripts\")".into());
    }
    let unpacked = || {
        let mut wasm = Vec::with_capacity(weight() as usize);
        flate2::read::GzDecoder::new(RUNNER).read_to_end(&mut wasm).map_err(|e| format!("what runs scripts is damaged: {e}"))?;
        Ok(wasm)
    };
    compiled::code(engine, KEPT_AS, &compiled::made_from(engine, RUNNER), folder, making, unpacked)
}

/// What was made of a script, kept from one start of the server to the next beside the plugins' machine
/// code, where no plugin can write: the engine takes a while to read a long script.
#[derive(Serialize, Deserialize)]
struct Kept {
    /// What made it.
    runner: String,
    /// The script's files that are in it, and what was in them.
    files: BTreeMap<String, String>,
    made: String,
}

/// What the names of these files end in.
const KEPT: &str = "script";

fn sum(bytes: &[u8]) -> String {
    Sha256::digest(bytes)[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// What runs scripts, in short.
fn runner() -> &'static str {
    static SUM: OnceLock<String> = OnceLock::new();
    SUM.get_or_init(|| sum(RUNNER))
}

/// Remove what is kept of scripts that are gone: all but these files.
pub fn tidy(folder: &Path, plugins: &[PathBuf]) {
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path()) {
        let is_kept = file.extension().is_some_and(|e| e == KEPT);
        if is_kept && !plugins.iter().any(|p| is_one(p) && p.file_stem() == file.file_stem()) {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// What a script asks of the server.
pub struct Asks {
    /// What it may do beyond the game itself. None: it calls by names that it puts together, so nobody knows.
    pub wants: Option<Powers>,
    /// It uses its database.
    pub db: bool,
}

fn asks_in(code: &str) -> Asks {
    let words: HashSet<&str> = code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$')).collect();
    let any_name = code.match_indices("server").any(|(at, word)| {
        let after = code[at + word.len()..].trim_start();
        after.strip_prefix("?.").map_or(after, str::trim_start).starts_with('[')
    });
    let named = |call: &str| {
        let behind: &[&str] = match call {
            "http-send" => &["fetch"],
            "socket-open" => &["WebSocket"],
            "tcp-connect" | "tcp-listen" => &["tcp"],
            _ => &[],
        };
        words.contains(camel(call).as_str()) || behind.iter().any(|word| words.contains(word))
    };
    Asks { wants: (!any_name).then(|| Powers::of_those(named)), db: words.contains("db") }
}

/// `add-ban` as JavaScript names it: `addBan`.
fn camel(name: &str) -> String {
    let mut parts = name.split('-');
    let first = parts.next().unwrap_or_default().to_string();
    parts.fold(first, |out, part| out + &part[..1].to_ascii_uppercase() + &part[1..])
}

/// The id of the plugin that this script is, if it can be one.
pub fn id_of(file: &Path) -> Result<String, String> {
    if addons::is_one(file) {
        return Pack::whole(file)?.id(file);
    }
    if !is_script(file) {
        return Err("a script is a file that ends in .js or .ts".into());
    }
    let id = file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if !super::valid_name(&id) {
        return Err("the name of a script is the plugin's id: lowercase letters, digits, - and _".into());
    }
    Ok(id)
}

/// One script, for all instances of it.
pub struct Script {
    /// The plugin's id: the name of the file, without its `.js` or `.ts`.
    pub id: String,
    /// The name with that.
    main: String,
    file: PathBuf,
    /// It is an add-on. Its file is open from when something is read of it until `close`.
    addon: Option<Mutex<Option<Arc<Pack>>>>,
    /// Where its other files are, which is the plugin's own folder.
    own: PathBuf,
    /// Where what was made of it is kept.
    kept: PathBuf,
    /// What the first instance made of its text: the others need not do that again.
    made: OnceLock<String>,
    asks: OnceLock<Asks>,
    /// Why it cannot run.
    failed: Mutex<Option<String>>,
    /// The files it is made of, as it asked for them, and what was in them.
    files: Mutex<BTreeMap<String, String>>,
    /// Files of the add-on for the resource packs. (They are many, and need not go through the script.)
    packed: Mutex<Vec<PackFile>>,
    /// What of a pack for Java is for the server.
    rest: Mutex<java_pack::Rest>,
}

impl Script {
    /// The script in this file. Its folder is in `plugins`, and the plugins' machine code in `code`.
    pub fn new(file: &Path, plugins: &Path, code: &Path) -> Result<Arc<Script>, String> {
        let pack = addons::is_one(file).then(|| Pack::whole(file)).transpose()?;
        let id = pack.as_ref().map_or_else(|| id_of(file), |pack| pack.id(file))?;
        let (own, kept) = (plugins.join(&id), code.join(&id).with_extension(KEPT));
        let addon = pack.map(|pack| Mutex::new(Some(Arc::new(pack))));
        let ending = file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let (main, files) = (format!("{id}.{ending}"), Mutex::default());
        let script = Script {
            id,
            main,
            file: file.into(),
            addon,
            own,
            kept,
            made: OnceLock::new(),
            asks: OnceLock::new(),
            failed: Mutex::default(),
            files,
            packed: Mutex::default(),
            rest: Mutex::default(),
        };
        if script.is_addon() {
            return Ok(Arc::new(script));
        }
        // As it was made before, if none of its files has changed since.
        let before: Option<Kept> = std::fs::read(&script.kept).ok().and_then(|k| serde_json::from_slice(&k).ok());
        if let Some(k) = before.filter(|k| k.runner == runner() && k.files.iter().all(|(f, s)| script.read(f).is_ok_and(|now| sum(&now) == *s))) {
            let _ = script.made.set(k.made);
        } else {
            script.files.lock().clear();
        }
        Ok(Arc::new(script))
    }

    pub fn is_addon(&self) -> bool {
        self.addon.is_some()
    }

    /// Whether it is a data pack or a resource pack for Java's game.
    pub fn is_java_pack(&self) -> bool {
        self.is_addon() && self.pack().is_ok_and(|p| p.is_java())
    }

    /// The files of the add-on.
    fn pack(&self) -> Result<Arc<Pack>, String> {
        let mut open = self.addon.as_ref().ok_or("this is a script")?.lock();
        if open.is_none() {
            *open = Some(Arc::new(Pack::whole(&self.file)?));
        }
        open.clone().ok_or_else(|| "it cannot be read".into())
    }

    /// What it has put into the resource packs beside its `pack-files`, once.
    pub fn packed(&self) -> Vec<PackFile> {
        std::mem::take(&mut *self.packed.lock())
    }

    /// The data pack and the words in a pack for Java, once.
    pub fn rest(&self) -> java_pack::Rest {
        std::mem::take(&mut *self.rest.lock())
    }

    /// The data pack in a pack for Java, read for nothing but itself.
    pub fn data_pack(&self) -> Option<java_pack::Rest> {
        let pack = self.pack().ok().filter(|p| p.is_java())?;
        let rest = java_pack::for_server(&pack.names(), &|name| pack.read(name));
        drop(pack);
        self.close();
        rest
    }

    /// Where the pack for Java lies that it is, and how its files look now.
    pub fn source(&self) -> Option<Source> {
        self.is_java_pack().then(|| Source { file: self.file.clone(), look: addons::look(&self.file) })
    }

    /// Nothing more is read of the add-on for now.
    pub fn close(&self) {
        if let Some(open) = &self.addon {
            open.lock().take();
        }
    }

    /// The first instance has made this of it.
    fn keep(&self, made: String) {
        if self.is_addon() {
            // (Its things are read again at every start, and its scripts with them.)
            let _ = self.made.set(made);
            return;
        }
        let kept = Kept { runner: runner().into(), files: self.files.lock().clone(), made };
        let text = serde_json::to_vec(&kept).unwrap_or_default();
        // (Whoever reads it meanwhile gets a whole one. One that a power cut left in pieces is made anew.)
        let part = self.kept.with_extension(format!("{}.part", std::process::id()));
        let folder = self.kept.parent().map_or(Ok(()), std::fs::create_dir_all);
        if let Err(e) = folder.and_then(|()| std::fs::write(&part, text)).and_then(|()| std::fs::rename(&part, &self.kept)) {
            let _ = std::fs::remove_file(&part);
            log::warn!("cannot keep what was made of the script {} in {}, so it is made again at every start: {e}", self.id, self.kept.display());
        }
        let _ = self.made.set(kept.made);
    }

    /// A file of the script by its path in the plugins folder: the script itself, or one in the folder
    /// that has its name (which is the plugin's own).
    fn path(&self, asked: &str) -> Option<PathBuf> {
        if asked == self.main {
            return Some(self.file.clone());
        }
        let within = Path::new(asked.strip_prefix(&self.id)?.strip_prefix('/')?);
        let plain = !asked.contains(['\\', ':', '\0']) && within.components().all(|p| matches!(p, Part::Normal(_)));
        (plain && within.components().next().is_some()).then(|| self.own.join(within))
    }

    fn read(&self, asked: &str) -> Result<Vec<u8>, String> {
        if self.is_addon() {
            return self.pack()?.read(asked);
        }
        let path = self.path(asked).ok_or_else(|| format!("{asked} is no file of this script"))?;
        let about = std::fs::metadata(&path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("there is no {asked}"),
            _ => format!("{asked} cannot be read: {e}"),
        })?;
        if !about.is_file() || about.len() > MOST {
            return Err(format!("{asked} is no file, or one of more than {} MB", MOST >> 20));
        }
        let found = std::fs::read(&path).map_err(|e| format!("{asked} cannot be read: {e}"))?;
        self.files.lock().insert(asked.into(), sum(&found));
        super::item_looks::given::plugin(&found);
        Ok(found)
    }

    /// Why it could not be run, if it said so.
    pub fn failure(&self) -> Option<String> {
        self.failed.lock().take()
    }

    /// What it calls of the server, as far as it names that. (As `namedIn` does in plugin-sdk/js/lib/build.mjs for
    /// plugins that are built.)
    pub fn asks(&self) -> &Asks {
        self.asks.get_or_init(|| {
            if self.is_addon() {
                return Asks { wants: Some(self.pack().map_or(Powers::NONE, |pack| addons::powers(&pack))), db: false };
            }
            let made = self.made.get().and_then(|m| serde_json::from_str::<serde_json::Value>(m).ok());
            // (The first line has all names that scripts are given.)
            asks_in(made.as_ref().and_then(|m| m["code"].as_str()?.split_once('\n')).map_or("", |(_, code)| code))
        })
    }

    /// When the newest of its files was written, of those it has read.
    pub fn modified(&self) -> Option<SystemTime> {
        if self.is_addon() {
            let from = self.pack().map(|p| p.from.clone()).unwrap_or_default();
            let files = from.into_iter().flat_map(|f| if f.is_dir() { addons::files_of(&f) } else { vec![f] });
            return files.filter_map(|f| f.metadata().ok()?.modified().ok()).max();
        }
        self.files.lock().keys().filter_map(|f| self.path(f)?.metadata().ok()?.modified().ok()).max()
    }
}

/// What the plugin that runs scripts asks: `flint:script/source`, as `forScripts` in
/// plugin-sdk/js/lib/build.mjs has it.
pub fn add_to_linker<T: 'static>(linker: &mut Linker<T>, script: fn(&T) -> Option<&Arc<Script>>) -> wasmtime::Result<()> {
    let of = move |t: &T| script(t).cloned().ok_or_else(|| wasmtime::Error::msg("only Flint itself runs scripts"));
    let mut source = linker.instance("flint:script/source")?;
    source.func_wrap("name", move |s: Of<T>, ()| Ok((of(s.data())?.id.clone(),)))?;
    source.func_wrap("main", move |s: Of<T>, ()| Ok((of(s.data())?.main.clone(),)))?;
    source.func_wrap("read", move |s: Of<T>, (path,): (String,)| Ok((of(s.data())?.read(&path),)))?;
    source.func_wrap("kept", move |s: Of<T>, ()| Ok((of(s.data())?.made.get().cloned(),)))?;
    source.func_wrap("keep", move |s: Of<T>, (made,): (String,)| {
        of(s.data())?.keep(made);
        Ok(())
    })?;
    source.func_wrap("failed", move |s: Of<T>, (why,): (String,)| {
        *of(s.data())?.failed.lock() = Some(why);
        Ok(())
    })?;
    source.func_wrap("files", move |s: Of<T>, ()| {
        let script = of(s.data())?;
        Ok((script.is_addon().then(|| script.pack().map(|p| p.names()).unwrap_or_default()),))
    })?;
    source.func_wrap("java-pack", move |s: Of<T>, ()| {
        let script = of(s.data())?;
        let pack = if script.is_addon() { script.pack().ok().filter(|p| p.is_java()) } else { None };
        Ok((pack.map(|pack| java_pack::about(&script.file, &pack.names(), &|name| pack.read(name)).to_string()),))
    })?;
    source.func_wrap("java-pack-content", move |s: Of<T>, ()| {
        let script = of(s.data())?;
        let made = script.pack().and_then(|pack| java_pack::read(&pack.names(), &|name| pack.read(name)));
        Ok((made.map(|mut made| {
            let told = made.told().to_string();
            script.packed.lock().append(&mut made.files);
            *script.rest.lock() = made.rest;
            told
        }),))
    })?;
    source.func_wrap("picture", move |s: Of<T>, (path, how, most): (String, String, u32)| {
        let made = of(s.data())?.read(&path).and_then(|found| addons::picture(&found, &how, most));
        Ok((made.map_err(|e| if e.contains(&path) { e } else { format!("{path}: {e}") }),))
    })?;
    source.func_wrap("png", |_: Of<T>, (width, height, pixels): (u32, u32, Vec<u8>)| {
        Ok((crate::skin::image::Image::from_rgba(width, height, &pixels).map(|i| i.encode_png()),))
    })?;
    source.func_wrap("game", |_: Of<T>, (path,): (String,)| Ok((addons::game_file(&path),)))?;
    source.func_wrap("game-ready", |_: Of<T>, (paths,): (Vec<String>,)| {
        addons::fetch(&paths);
        Ok(())
    })?;
    source.func_wrap("game-picture", |_: Of<T>, (path, how, most): (String, String, u32)| {
        let found = ["png", "tga"].iter().find_map(|ending| addons::game_file(&format!("{path}.{ending}")));
        Ok((found.and_then(|found| addons::picture(&found, &how, most).ok()),))
    })?;
    source.func_wrap("java-pictures", move |s: Of<T>, (name, path, ticks, blend, order): (String, String, u16, bool, Vec<u16>)| {
        let moves = super::PictureMoves { ticks, blend, order };
        let script = of(s.data())?;
        let made = script.read(&path).and_then(|found| repaint::java_files(&name, &found, &moves)).map(|made| {
            let paths: Vec<String> = made.iter().map(|(path, _)| path.clone()).collect();
            script.packed.lock().extend(made.into_iter().map(|(path, contents)| PackFile { edition: PackEdition::Java, path, contents }));
            paths
        });
        Ok((made.map_err(|e| if e.contains(&path) { e } else { format!("{path}: {e}") }),))
    })?;
    source.func_wrap("pack-file", move |s: Of<T>, (bedrock, named, path): (bool, String, String)| {
        let script = of(s.data())?;
        let made = script.read(&path).map(|contents| {
            let edition = if bedrock { PackEdition::Bedrock } else { PackEdition::Java };
            script.packed.lock().push(PackFile { edition, path: named, contents });
        });
        Ok((made,))
    })?;
    source.func_wrap("bedrock-has-picture", |_: Of<T>, (name,): (String,)| Ok((repaint::bedrock_has(&name),)))?;
    source.func_wrap("java-keys", |_: Of<T>, (english,): (Vec<String>,)| Ok((addons::java_keys(&english),)))?;
    source.func_wrap("java-item", |_: Of<T>, (name, data): (String, u32)| Ok((addons::java_item(&name, data),)))?;
    source.func_wrap("java-potion", |_: Of<T>, (number,): (u32,)| Ok((addons::java_potion(number),)))?;
    source.func_wrap("bedrock-item", |_: Of<T>, (name,): (String,)| Ok((addons::bedrock_item(&name),)))?;
    source.func_wrap("java-block", |_: Of<T>, (name, states): (String, String)| Ok((addons::java_block(&name, &states),)))?;
    source.func_wrap("bedrock-block", |_: Of<T>, (block,): (String,)| Ok((addons::bedrock_block(&block),)))?;
    source.func_wrap("mob-has", |_: Of<T>, (mob, what): (String, String)| Ok((super::mobs::has(&mob, &what),)))?;
    source.func_wrap("mob-usual", |_: Of<T>, (mob, attribute): (String, String)| Ok((super::mobs::usual(&mob, &attribute),)))?;
    source.func_wrap("game-spawns", |_: Of<T>, (): ()| Ok((crate::game::mob::spawn::games_own(),)))?;
    source.func_wrap("java-has", |_: Of<T>, (path,): (String,)| Ok((addons::java_has(&path),)))?;
    source.func_wrap("java-sound", |_: Of<T>, (name,): (String,)| Ok((addons::java_sound(&name),)))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn a_script_reads_its_own_files_only() {
        let dir = std::env::temp_dir().join(format!("flint-tests-script-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("welcome/more")).unwrap();
        let write = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
        write("welcome.js", "main");
        write("welcome/more/a.js", "a");
        write("other.js", "not mine");
        let s = Script::new(&dir.join("welcome.js"), &dir, &dir.join("kept")).unwrap();
        assert_eq!((s.id.as_str(), s.modified()), ("welcome", None));
        assert_eq!((s.read("welcome.js"), s.read("welcome/more/a.js")), (Ok(b"main".to_vec()), Ok(b"a".to_vec())));
        assert!(s.modified().is_some());
        for not in [
            "other.js",
            "welcome/../other.js",
            "/etc/passwd",
            "welcome//etc/passwd",
            "welcome",
            "welcome/",
            "welcome/more",
            "welcome\\more\\a.js",
            "",
            "welcome/c:/x",
            "welcome/./../other.js",
        ] {
            assert!(s.read(not).is_err(), "{not}");
        }
        assert_eq!(s.read("welcome/b.js"), Err("there is no welcome/b.js".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scripts_are_told_by_their_names() {
        let is = ["a.js", "A.JS", "a.ts", "a.d.ts", "a.wasm", "a.json", "js"].map(|n| is_one(Path::new(n)));
        assert_eq!(is, [true, true, true, false, false, false, false]);
        let why = |n: &str| id_of(Path::new(n)).err().unwrap_or_default();
        assert_eq!(why("my-shop_2.js"), "");
        assert_eq!(why("my-shop_2.ts"), "");
        assert!(why("a.d.ts").contains(".ts") && why("My shop.js").contains("lowercase"));
    }

    /// Whether what runs scripts is in here: it takes tools that not everybody has.
    pub fn can_run() -> bool {
        assert!(there() || std::env::var_os("FLINT_REQUIRE_JS_PLUGIN").is_none(), "`npm run scripts` in plugin-sdk/js comes before the build");
        there()
    }

    #[test]
    fn what_is_wrong_with_a_script_is_told() {
        if !can_run() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("flint-tests-scripts-{}", std::process::id()));
        let all = [
            ("good.js", "export default { version: '1.2' }", "good 1.2 "),
            ("syntax.js", "export default {\n  a: ,\n}", "SyntaxError: syntax.js:2:6: Unexpected token"),
            ("throws.js", "const none = null\n\nnone.x\nexport default {}", "(throws.js:3)"),
            ("waits.js", "export default {}\nawait sleep(1)", "waits.js:2:1: there is nothing to wait for before the plugin runs"),
            ("early.js", "server.broadcast('hi')\nexport default {}", "server.broadcast was called before the plugin runs"),
            ("package.js", "import all from 'lodash'\nexport default {}", "not 'lodash'"),
            ("gone.js", "import { a } from './gone/a.js'\nexport default {}", "there is no gone/a.js"),
            ("lacks.js", "import { b } from './lacks/a.js'\nexport default {}", "lacks.js:1: './lacks/a.js' has no `b`"),
            ("deep.js", "import './deep/a.js'\nexport default {}", "deep/a.js:2:3: Unexpected token"),
            ("nosy.js", "import './good.js'\nexport default {}", "the files of a script are in the folder nosy beside it"),
            ("named.js", "export default { id: 'other' }", "a script's id is the name of its file, named. It calls itself other"),
            ("empty.js", "", "the script exports nothing"),
            ("event.js", "export default { onJion() {} }", "there is no event `onJion`"),
            ("Big.js", "export default {}", "lowercase"),
            (
                "typed.ts",
                "import { version as v, type A } from './typed/a.js'\nimport { B } from './typed/b'\nlet version: A & B = v\nexport default { version }",
                "typed 1.4 ",
            ),
            ("untyped.ts", "let version: string = '1'\n\nexport default { version: = 1 }", "SyntaxError: untyped.ts:3:27: Unexpected token"),
        ];
        std::fs::create_dir_all(dir.join("typed")).unwrap();
        std::fs::write(dir.join("typed/a.ts"), "export type A = string\nexport const version = '1.4' as const").unwrap();
        std::fs::write(dir.join("typed/b.ts"), "export interface B {}").unwrap();
        for folder in ["lacks", "deep"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        std::fs::write(dir.join("lacks/a.js"), "export const a = 1").unwrap();
        std::fs::write(dir.join("deep/a.js"), "const a = 1\n  )").unwrap();
        all.iter().for_each(|(file, text, _)| std::fs::write(dir.join(file), text).unwrap());
        let code_folder = crate::plugin::runtime_tests::code_folder();
        let (lines, good) = crate::plugin::check_folder(&crate::plugin::Settings { folder: dir.clone(), code_folder, ..Default::default() });
        assert!(!good);
        for (file, _, why) in all {
            let line = lines.iter().find(|l| l.starts_with(&format!("{file}: "))).unwrap_or_else(|| panic!("nothing about {file} in {lines:#?}"));
            assert!(line.contains(why), "{line}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_script_names_what_it_asks_for() {
        let wants = |code: &str| asks_in(code).wants.map(|w| if w.is_empty() { "nothing".into() } else { w.said() });
        assert_eq!(wants("server.sendMessage(player, 'Hi')").as_deref(), Some("nothing"));
        assert_eq!(wants("const { addBan } = server").as_deref(), Some("kick and ban players and change the allow list"));
        for code in ["await fetch(url)", "server.httpSend({})", "new WebSocket('wss://a.org')", "tcp.listen(25)"] {
            assert_eq!(wants(code).as_deref(), Some("use the network, as far as flint.toml lets it"), "{code}");
        }
        for code in ["server[name](1)", "server ?. [name](1)"] {
            assert_eq!(wants(code), None, "{code}");
        }
        assert!(asks_in("await db.query('')").db && !asks_in("const dbs = 1").db);
    }

    #[test]
    fn what_was_made_of_a_script_is_kept() {
        if !can_run() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("flint-tests-kept-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("kept-one")).unwrap();
        // (A folder of its own: other tests tidy up in theirs. What runs scripts need not be made again.)
        let code_folder = dir.join("code");
        std::fs::create_dir_all(&code_folder).unwrap();
        for f in std::fs::read_dir(crate::plugin::runtime_tests::code_folder()).into_iter().flatten().flatten() {
            if f.file_name().to_string_lossy().starts_with(KEPT_AS) {
                let _ = std::fs::copy(f.path(), code_folder.join(f.file_name()));
            }
        }
        let kept = code_folder.join("kept-one.script");
        let settings = crate::plugin::Settings { folder: dir.clone(), code_folder, ..Default::default() };
        let says = |what: &str| {
            let (lines, _) = crate::plugin::check_folder(&settings);
            assert!(lines[0].contains(what), "{lines:?}");
        };
        std::fs::write(dir.join("kept-one.js"), "import { version } from './kept-one/a.js'\nexport default { version }").unwrap();
        std::fs::write(dir.join("kept-one/a.js"), "export const version = '1.1'").unwrap();
        says("kept-one 1.1 ");
        // It is not made again: what is kept counts.
        let made = std::fs::read_to_string(&kept).unwrap();
        std::fs::write(&kept, made.replace("'1.1'", "'1.2'")).unwrap();
        says("kept-one 1.2 ");
        // Until one of its files is another one, or Flint is.
        std::fs::write(dir.join("kept-one/a.js"), "export const version = '1.3'").unwrap();
        says("kept-one 1.3 ");
        std::fs::write(&kept, made.replace(runner(), "another").replace("'1.1'", "'1.4'")).unwrap();
        says("kept-one 1.3 ");
        // It goes when the script does.
        tidy(kept.parent().unwrap(), &[dir.join("kept-one.js")]);
        assert!(kept.exists());
        tidy(kept.parent().unwrap(), &[dir.join("kept-one.wasm")]);
        assert!(!kept.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
