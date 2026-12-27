//! The machine code of plugins, kept from one start to the next.
//!
//! A plugin file is WebAssembly. Turning it into code for this machine's processor takes
//! most of a second for each plugin, so the result is kept in a folder of the server's own
//! (`cache/plugins`), and a plugin that has not changed is ready in a few milliseconds. The
//! code is then mapped from its file, not read: what a plugin never runs takes no memory.
//!
//! Such a file is run as it is, outside the sandbox. That is why the folder is not the one
//! plugins are put into: somebody else's plugin folder can hold files of any kind, and plugins
//! can write files of their own there. A file's name says what it was made from (the plugin
//! file, this version of wasmtime and its settings, and this processor's features) and what
//! is in it, so one that belongs to something else, or is damaged, is never used.

use super::older::{self, Carried};
use super::runtime::API;
use sha2::{Digest, Sha256};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use wasmtime::Engine;
use wasmtime::component::Component;

/// What the names of the kept files end in.
const END: &str = "cwasm";

/// What a kept file's name says: the plugin file it is for (without its `.wasm`), what it was
/// made from, and what is in it (`gems.<made from>.<sum>.cwasm`).
struct Kept<'a> {
    plugin: &'a str,
    from: &'a str,
    sum: &'a str,
}

impl<'a> Kept<'a> {
    fn read(file_name: &'a str) -> Option<Kept<'a>> {
        let (rest, sum) = file_name.strip_suffix(END)?.strip_suffix('.')?.rsplit_once('.')?;
        let (plugin, from) = rest.rsplit_once('.')?;
        let hex = |s: &str| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit());
        (hex(from) && hex(sum)).then_some(Kept { plugin, from, sum })
    }
}

/// The start of a SHA-256 sum, as it stands in a file's name.
fn short(sum: Sha256) -> String {
    sum.finalize()[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// Feeds what is hashed into a SHA-256 sum, which is the same in every run.
struct Sum(Sha256);

impl Hasher for Sum {
    fn write(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    fn finish(&self) -> u64 {
        0
    }
}

/// What changes a plugin file before it becomes code.
const CHANGED_BY: [&str; 4] = [include_str!("older.rs"), include_str!("older/shim.rs"), include_str!("java.rs"), include_str!("modules.rs")];

/// What the code of a plugin file is made from: the file, the plugin API it is made to fit, what Flint does to
/// make it fit, and all that wasmtime says matters (its version and settings, and what this processor can do).
pub fn made_from(engine: &Engine, wasm: &[u8]) -> String {
    let mut sum = Sum(Sha256::new());
    engine.precompile_compatibility_hash().hash(&mut sum);
    // (One for an older version of the plugin API is wrapped up for this one: see `older`.)
    sum.0.update(API);
    CHANGED_BY.iter().for_each(|t| sum.0.update(t));
    sum.0.update(wasm);
    short(sum.0)
}

/// A plugin's name in the kept files' names.
fn plugin_of(file: &Path) -> String {
    if super::scripts::is_one(file) {
        return super::scripts::KEPT_AS.into();
    }
    file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The files in the folder that are kept code, with their names.
fn kept_files(folder: &Path) -> Vec<(PathBuf, String)> {
    let Ok(dir) = std::fs::read_dir(folder) else { return Vec::new() };
    dir.filter_map(|e| Some((e.as_ref().ok()?.path(), e.ok()?.file_name().into_string().ok()?))).collect()
}

/// A plugin file as code this machine runs.
pub fn component(engine: &Engine, file: &Path, folder: &Path, making: impl FnOnce()) -> Result<Component, String> {
    let wasm = std::fs::read(file).map_err(|e| format!("cannot be read: {e}"))?;
    let from = made_from(engine, &wasm);
    super::item_looks::given::plugin(&wasm);
    code(engine, &plugin_of(file), &from, folder, making, || Ok(wasm))
}

/// Code this machine runs: what `folder` has of it, or newly made and kept there for the next time.
/// `from` says what it is `made_from`, and `wasm` gives the WebAssembly. `making` is called before it is
/// made, which can take long.
pub fn code(
    engine: &Engine,
    plugin: &str,
    from: &str,
    folder: &Path,
    making: impl FnOnce(),
    wasm: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<Component, String> {
    let kept = || {
        kept_files(folder).into_iter().find_map(|(path, name)| {
            let k = Kept::read(&name)?;
            (k.plugin == plugin && k.from == from).then(|| open(engine, &path, k.sum))?
        })
    };
    if let Some(c) = kept() {
        return Ok(c);
    }
    making();
    let wasm = super::modules::component(wasm()?)?;
    let wasm = match older::carry(&wasm, API)? {
        Carried::AsItIs => wasm,
        Carried::From(_, wrapped) => wrapped,
    };
    let code = compile(engine, &wasm).map_err(|e| format!("not a WebAssembly component: {e}"))?;
    drop(wasm);
    match keep(plugin, from, &code, folder) {
        // From its file from now on: that takes less memory than the code just made.
        Ok(()) => {
            if let Some(c) = kept() {
                return Ok(c);
            }
        }
        Err(e) => log::warn!("cannot keep the code of plugin {plugin} in {}, so it is made again at every start: {e}", folder.display()),
    }
    // SAFETY: wasmtime has just made these bytes itself.
    unsafe { Component::deserialize(engine, &code) }.map_err(|e| format!("cannot be made ready: {e}"))
}

/// Turns WebAssembly into code for this machine, on all cores: with Python inside it takes one of
/// them 15 seconds. The threads are for this alone, so the memory they worked in goes when they do.
fn compile(engine: &Engine, wasm: &[u8]) -> wasmtime::Result<Vec<u8>> {
    let threads = rayon::ThreadPoolBuilder::new().thread_name(|_| "flint-plugin-code".into()).start_handler(|_| super::jobs::step_back());
    crate::memory::aside(|| match threads.build() {
        Ok(threads) => threads.install(|| engine.precompile_component(wasm)),
        Err(_) => engine.precompile_component(wasm),
    })
}

/// The code in a kept file, if the file holds what its name says.
fn open(engine: &Engine, path: &Path, sum: &str) -> Option<Component> {
    let mut found = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path).ok()?, &mut found).ok()?;
    if short(found) != sum {
        log::warn!("{} is damaged: the plugin's code is made again", path.display());
        return None;
    }
    // SAFETY: the file is as wasmtime made it (`keep` wrote it, and its sum is right), and
    // nothing changes it while it is in use: a new one gets another name.
    // (Some disks do not let code run from their files: then it is read into memory.)
    let mapped = || unsafe { Component::deserialize_file(engine, path).or_else(|_| Component::deserialize(engine, std::fs::read(path)?)) };
    // (What wasmtime knows of a plugin's functions and types is for putting it together.)
    crate::memory::hardly_needed(mapped).ok()
}

/// Write a plugin's code into the folder, in place of what was there for it.
fn keep(plugin: &str, from: &str, code: &[u8], folder: &Path) -> std::io::Result<()> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    std::fs::create_dir_all(folder)?;
    let name = format!("{plugin}.{from}.{}.{END}", short(Sha256::new_with_prefix(code)));
    // Under another name until all of it is on the disk.
    let part = folder.join(format!("{plugin}.{}-{}.part", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let written = std::fs::File::create(&part).and_then(|mut f| {
        std::io::Write::write_all(&mut f, code)?;
        f.sync_all()
    });
    let done = written.and_then(|()| std::fs::rename(&part, folder.join(&name)));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done?;
    forget(folder, |k, file| k.plugin == plugin && file != name);
    Ok(())
}

/// Remove kept files. (One that is still in use stays on Windows, and goes another time.)
fn forget(folder: &Path, which: impl Fn(&Kept, &str) -> bool) {
    for (path, name) in kept_files(folder) {
        if Kept::read(&name).is_some_and(|k| which(&k, &name)) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Remove what is kept for plugins that are gone: all but these files.
pub fn tidy(folder: &Path, plugins: &[PathBuf]) {
    let here: Vec<String> = plugins.iter().map(|p| plugin_of(p)).collect();
    forget(folder, |k, _| !here.iter().any(|p| p == k.plugin));
    super::scripts::tidy(folder, plugins);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::Settings;

    #[test]
    fn a_plugins_code_is_kept_and_used_again() {
        let dir = std::env::temp_dir().join(format!("flint-compiled-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.join("kept");
        let engine = Engine::default();
        // Two components: an empty one, and one with a custom section.
        let empty = b"\0asm\x0d\0\x01\0".to_vec();
        let other = [&empty[..], b"\0\x02\x01x"].concat();
        let file = dir.join("my.plugin.wasm");
        let names = || {
            let mut v: Vec<String> = kept_files(&folder).into_iter().map(|(_, n)| n).collect();
            v.sort();
            v
        };
        std::fs::write(&file, &empty).unwrap();
        component(&engine, &file, &folder, || ()).unwrap();
        let first = names();
        assert_eq!(first.len(), 1);
        let k = Kept::read(&first[0]).unwrap();
        assert_eq!((k.plugin, k.from.len(), k.sum.len()), ("my.plugin", 32, 32));
        // The second time it is only read.
        let time = || std::fs::metadata(folder.join(&first[0])).unwrap().modified().unwrap();
        let before = time();
        component(&engine, &file, &folder, || panic!("it is made again")).unwrap();
        assert_eq!((names(), time()), (first.clone(), before));

        // A damaged one is not used, but made again.
        std::fs::write(folder.join(&first[0]), b"something else").unwrap();
        let mut told = 0;
        component(&engine, &file, &folder, || told += 1).unwrap();
        assert_eq!(told, 1);
        assert_eq!(names(), first);
        assert!(std::fs::metadata(folder.join(&first[0])).unwrap().len() > 100);

        // Another version of the plugin takes the place of the one before, and engines with
        // other settings do not share code.
        std::fs::write(&file, &other).unwrap();
        component(&engine, &file, &folder, || ()).unwrap();
        let second = names();
        assert!(second.len() == 1 && second != first);
        let mut config = wasmtime::Config::new();
        config.epoch_interruption(true);
        assert_ne!(made_from(&engine, &other), made_from(&Engine::new(&config).unwrap(), &other));

        // Other plugins' code stays, until they are gone.
        let more = dir.join("more.wasm");
        std::fs::write(&more, &empty).unwrap();
        component(&engine, &more, &folder, || ()).unwrap();
        assert_eq!(names().len(), 2);
        // (Those of a test server are not gone: others play tests with them beside it.)
        let nothing = Settings { folder: dir.join("empty"), code_folder: folder.clone(), code_shared: true, ..Default::default() };
        crate::plugin::runtime::tidy_code(&nothing);
        assert_eq!(names().len(), 2);
        tidy(&folder, std::slice::from_ref(&more));
        assert!(names().len() == 1 && names()[0].starts_with("more."));

        // What is no plugin is refused and leaves nothing, and a folder that cannot be made
        // only costs time.
        std::fs::write(&file, b"hello").unwrap();
        assert!(component(&engine, &file, &folder, || ()).is_err());
        assert_eq!(names().len(), 1);
        assert!(component(&engine, &more, &more.join("no folder"), || ()).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
