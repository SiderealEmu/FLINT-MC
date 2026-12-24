//! `[plugins] watch`: a plugin that changed in the folder is put to use without anyone asking,
//! which is what somebody who writes one wants. And plugins' settings files: what the owner
//! changes there counts at once.

use super::config::{OnDisk, on_disk};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, SystemTime};

/// How long a file has to stay as it is before it counts as written.
const REST: Duration = Duration::from_millis(500);

/// The plugins' files: name, length, when it was written.
type Look = Vec<(std::ffi::OsString, u64, Option<SystemTime>)>;

fn look(folder: &Path) -> Look {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let plugins = files.filter(|f| Path::new(&f.file_name()).extension().is_some_and(|e| e.eq_ignore_ascii_case("wasm")));
    // (Through links: the file may be the one in a plugin's build folder.)
    let mut all: Look =
        plugins.filter_map(|f| std::fs::metadata(f.path()).ok().filter(|m| m.is_file()).map(|m| (f.file_name(), m.len(), m.modified().ok()))).collect();
    all.sort();
    all
}

/// Look at the folder on a thread of its own (a slow disk must not hold up the game) and say
/// so when its plugins changed. The thread ends when nobody listens any more.
pub fn start(folder: PathBuf) -> Option<mpsc::Receiver<()>> {
    // Several changes that nobody took note of yet are one.
    let (tx, rx) = mpsc::sync_channel(1);
    let mut current = look(&folder);
    let watching = std::thread::Builder::new().name("flint-plugin-watch".into()).spawn(move || {
        let mut seen = current.clone();
        loop {
            std::thread::sleep(REST);
            let now = look(&folder);
            // Still being written? Wait until two looks agree.
            if now != seen {
                seen = now;
            } else if now != current {
                current = now;
                if let Err(mpsc::TrySendError::Disconnected(())) = tx.try_send(()) {
                    return;
                }
            }
        }
    });
    if let Err(e) = &watching {
        log::error!("cannot watch the plugins folder: {e}");
    }
    watching.ok().map(|_| rx)
}

/// Hears of changes in plugins' settings files, for as long as it is there.
pub struct Configs {
    changes: mpsc::Receiver<(String, OnDisk)>,
    _here: Arc<()>,
}

impl Configs {
    /// Watch the settings file of each of these plugins. None: there are none.
    pub fn watch(files: Vec<(String, PathBuf)>) -> Option<Configs> {
        if files.is_empty() {
            return None;
        }
        let look = |file: &Path| std::fs::metadata(file).ok().map(|m| (m.len(), m.modified().ok()));
        let (tx, changes) = mpsc::channel();
        let here = Arc::new(());
        let there = Arc::downgrade(&here);
        // (As they were last told of, and as they were a moment ago.)
        let mut all: Vec<_> = files.into_iter().map(|(id, file)| (look(&file), look(&file), id, file)).collect();
        let watching = std::thread::Builder::new().name("flint-settings-watch".into()).spawn(move || {
            while there.strong_count() > 0 {
                std::thread::sleep(REST);
                for (told, seen, id, file) in &mut all {
                    let now = look(file);
                    // Still being written? Wait until two looks agree.
                    if now != *seen {
                        *seen = now;
                    } else if now != *told {
                        *told = now;
                        let _ = tx.send((id.clone(), on_disk(file)));
                    }
                }
            }
        });
        if let Err(e) = &watching {
            log::error!("cannot watch the plugins' settings: {e}");
        }
        watching.ok().map(|_| Configs { changes, _here: here })
    }

    /// The next plugin whose file is another one now, and what is in it.
    pub fn next(&self) -> Option<(String, OnDisk)> {
        self.changes.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_plugin_is_noticed_once() {
        let dir = std::env::temp_dir().join(format!("flint-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.wasm"), "one").unwrap();
        let rx = start(dir.clone()).unwrap();
        // What is no plugin does not count.
        std::fs::write(dir.join("off.txt"), "a").unwrap();
        assert!(rx.recv_timeout(REST * 4).is_err());
        std::fs::write(dir.join("a.wasm"), "another").unwrap();
        rx.recv_timeout(REST * 20).unwrap();
        assert!(rx.recv_timeout(REST * 4).is_err(), "told twice of one change");
        // A new one and one that is gone.
        std::fs::write(dir.join("b.wasm"), "b").unwrap();
        rx.recv_timeout(REST * 20).unwrap();
        std::fs::remove_file(dir.join("a.wasm")).unwrap();
        rx.recv_timeout(REST * 20).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
