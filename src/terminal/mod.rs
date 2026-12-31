//! The console of somebody who sits at a terminal: the line that is being typed stays at the
//! bottom while the log runs above it, Tab completes commands, the arrow keys bring back what
//! was typed before, and warnings have a colour. Where there is no such terminal (a service, a
//! pipe, a hosting panel), lines are read as they come and the log is only lines.

mod editor;
mod keys;
#[cfg(test)]
mod real_tests;
mod tty;

use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::mpsc;

use editor::{Editor, Then};
use keys::Keys;
use tty::Came;

/// Lines typed before, also before the last start.
const HISTORY: &str = ".console_history";
/// So many ways to go on are shown at once.
const MOST_WORDS: usize = 120;
/// How long to wait for a terminal that takes nothing (Ctrl+S).
const PATIENCE: Duration = Duration::from_millis(250);
/// Row by row: to its beginning, and nothing in it.
const WIPE: &str = "\r\x1b[K";

/// Whoever writes to the terminal holds this. (None: lines are read as they come.)
static DESK: Mutex<Option<Desk>> = Mutex::new(None);
/// The terminal may be another one than it was: its size, or its settings.
static CHANGED: AtomicBool = AtomicBool::new(false);
/// The log has colours.
static COLOURS: AtomicBool = AtomicBool::new(false);
/// Another Flint process writes to the terminal too, or has the line there (a live update).
static SHARED: AtomicBool = AtomicBool::new(false);

struct Desk {
    /// The line is on the screen, and the keys come here.
    shown: bool,
    /// The next process gets the terminal.
    lent: bool,
    editor: Editor,
    keys: Keys,
}

/// The log may have colours from now on, if this is a terminal that has any.
pub fn colour() {
    let wanted = std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty());
    COLOURS.store(wanted && tty::usable() && tty::colours(), Ordering::Release);
}

/// Read what is typed: with an `edit`able line where that is possible. `typed`: a live update
/// brought the terminal along, and somebody had begun a line there. `ask` says how a line can
/// go on (from which character on, and the words).
pub fn start(edit: bool, typed: Option<String>, ask: impl Fn(String) -> Option<(usize, Vec<String>)> + Send + 'static) -> mpsc::UnboundedReceiver<String> {
    let (to, lines) = mpsc::unbounded_channel();
    let edit = edit && tty::usable() && tty::prepare();
    if edit {
        tty::never_stopped();
        #[cfg(unix)]
        for signal in [libc::SIGWINCH, libc::SIGCONT, libc::SIGTSTP] {
            tokio::spawn(async move {
                let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::from_raw(signal)) else { return };
                while s.recv().await.is_some() {
                    if signal == libc::SIGTSTP {
                        stand_still();
                    }
                    CHANGED.store(true, Ordering::Release);
                    tty::wake();
                }
            });
        }
    }
    let desk = edit.then(|| Desk {
        shown: false,
        lent: false,
        editor: Editor::new(earlier(), &typed.unwrap_or_default()),
        keys: Keys::default(),
    });
    let reader = std::thread::Builder::new().name("console".into()).stack_size(256 << 10).spawn(move || {
        if let Some(desk) = desk {
            *DESK.lock() = Some(desk);
            edit_lines(&to, ask);
        } else {
            read_lines(&to);
        }
    });
    if let Err(e) = reader {
        log::warn!("Nothing can be typed on the console: {e}");
    }
    lines
}

/// Ctrl+Z: the shell gets the terminal as it was, and this process goes on when it says so.
#[cfg(unix)]
fn stand_still() {
    let mut desk = DESK.try_lock_for(PATIENCE);
    if let Some(d) = desk.as_mut().and_then(|d| d.as_mut()) {
        d.leave();
    }
    // SAFETY: only a signal, to this process.
    unsafe { libc::raise(libc::SIGSTOP) };
}

/// Lines as they come, until there are no more (a service has none: signals stop it).
fn read_lines(to: &mpsc::UnboundedSender<String>) {
    let mut line = Vec::new();
    while std::io::stdin().lock().read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        let _ = to.send(String::from_utf8_lossy(&line).trim().to_string());
        line.clear();
    }
}

fn edit_lines(to: &mpsc::UnboundedSender<String>, ask: impl Fn(String) -> Option<(usize, Vec<String>)>) {
    let mut keys = Vec::new().into_iter();
    loop {
        let mut desk = DESK.lock();
        let Some(d) = &mut *desk else { break };
        let mut stale = CHANGED.swap(false, Ordering::AcqRel);
        // (Not when the shell has the terminal: `flint &`.)
        let front = !d.lent && tty::in_front();
        if d.shown && !front {
            tty::let_go();
            d.shown = false;
        } else if front && (!d.shown || stale) {
            if !tty::take() {
                *desk = None;
                break;
            }
            (d.shown, stale) = (true, true);
        }
        if !d.shown {
            let wait = if d.lent { -1 } else { 1000 };
            drop(desk);
            tty::wait(false, wait);
            continue;
        }
        let (mut asked, mut ran) = (None, false);
        if keys.len() == 0 {
            match tty::read() {
                Came::Keys(bytes) => keys = d.keys.read(&bytes).into_iter(),
                Came::Resized => stale = true,
                Came::Nothing => d.keys.forget(),
                Came::Gone => {
                    tty::let_go();
                    *desk = None;
                    return;
                }
            }
        }
        while asked.is_none()
            && let Some(key) = keys.next()
        {
            stale = true;
            match d.editor.key(key) {
                Then::Nothing | Then::Draw => {}
                Then::Run(line) => {
                    if !line.is_empty() {
                        d.write(&format!("> {line}\n"));
                        let _ = to.send(line);
                        ran = true;
                    }
                }
                Then::Ask(line) => asked = Some(line),
                Then::Show(words) => d.list(&words),
                Then::Clear => d.write("\x1b[2J\x1b[H"),
            }
        }
        if ran {
            remember(d.editor.earlier());
        }
        if let Some(line) = asked {
            // (The log goes on while the game thinks.)
            d.write("");
            drop(desk);
            let answer = ask(line);
            if let (Some((start, words)), Some(d)) = (answer, &mut *DESK.lock())
                && let Then::Show(words) = d.editor.offer(start, words)
                && d.shown
            {
                d.list(&words);
            }
            CHANGED.store(true, Ordering::Release);
            continue;
        }
        let shared = SHARED.load(Ordering::Acquire);
        if stale || shared {
            d.write("");
        }
        // (The Esc key sends what other keys begin with.)
        let wait = if d.keys.begun() { 200 } else if shared { 500 } else { -1 };
        drop(desk);
        tty::wait(true, wait);
    }
    // The terminal went to a process that does not read it, or cannot be set.
    if !GIVEN.load(Ordering::Acquire) {
        read_lines(to);
    }
}

/// The next process reads the terminal, or this one is at its end: nothing is read any more.
static GIVEN: AtomicBool = AtomicBool::new(false);

impl Desk {
    /// Text above the line, and the line.
    fn write(&mut self, text: &str) {
        let (line, column) = self.editor.view(tty::width().unwrap_or(80));
        put(&format!("{WIPE}{text}{line}\r\x1b[{column}C"));
    }

    fn list(&mut self, words: &[String]) {
        let mut text = editor::columns(words, tty::width().unwrap_or(80), MOST_WORDS).join("\n");
        text.push('\n');
        self.write(&text);
    }

    fn leave(&mut self) {
        if std::mem::take(&mut self.shown) {
            put(WIPE);
            tty::give_back();
        }
    }
}

fn put(text: &str) {
    let _ = std::io::stderr().lock().write_all(text.as_bytes());
}

/// Lines of the log for the screen, and how many are `lost`. `plainly` writes all that where
/// nobody edits a line.
pub fn show(lines: &[String], lost: &str, plainly: impl FnOnce()) {
    let mut desk = DESK.lock();
    let colours = COLOURS.load(Ordering::Acquire);
    let text = || lines.iter().map(|l| dressed(l, colours)).chain([lost.to_string()]);
    match &mut *desk {
        Some(d) if d.shown => d.write(&text().collect::<String>()),
        // (The line there is the other process's, which writes it again in a moment.)
        _ if SHARED.load(Ordering::Acquire) => put(&text().flat_map(|l| [WIPE.to_string(), l]).collect::<String>()),
        _ if colours => put(&text().collect::<String>()),
        _ => plainly(),
    }
}

/// A line as the terminal gets it: whole, with a colour for what matters, and without
/// anything that the terminal would take for an order, whoever's name or text is in it.
fn dressed(line: &str, colours: bool) -> String {
    let line = line.strip_suffix('\n').unwrap_or(line);
    // ("[hh:mm:ss LEVEL] ": everything else is what a plugin printed, as it likes.)
    let level = line.get(10..).filter(|_| line.starts_with('[') && line.as_bytes()[3] == b':').and_then(|l| l.split_once(']')).map_or("", |(l, _)| l);
    let usual = match level {
        "" => return format!("{line}\n"),
        "WARN" if colours => "\x1b[33m",
        "ERROR" if colours => "\x1b[31m",
        _ => "",
    };
    let mut out = usual.to_string();
    let mut chars = line.chars();
    let mut changed = !usual.is_empty();
    while let Some(c) = chars.next() {
        match c {
            '§' if let Some(rgb) = crate::text::take_exact(&mut chars) => {
                if colours {
                    changed = true;
                    out.push_str(&format!("\x1b[0;38;2;{};{};{}m", rgb >> 16, rgb >> 8 & 255, rgb & 255));
                }
            }
            // The game's own way to write colours: `§c` is red.
            '§' if let Some(at) = chars.clone().next().and_then(|c| "0123456789abcdefklmnor".find(c.to_ascii_lowercase())) => {
                chars.next();
                if colours {
                    changed = true;
                    // (A colour ends what was bold and the like.)
                    let sgr = [90, 34, 32, 36, 31, 35, 33, 37, 90, 94, 92, 96, 91, 95, 93, 97, 0, 1, 9, 4, 3];
                    match sgr.get(at) {
                        Some(0) => {}
                        Some(n @ 30..) => out.push_str(&format!("\x1b[0;{n}m")),
                        Some(n) => out.push_str(&format!("\x1b[{n}m")),
                        None => out.push_str(&format!("\x1b[m{usual}")),
                    }
                }
            }
            c if c.is_control() && !matches!(c, '\n' | '\t') => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out.push_str(if changed { "\x1b[m\n" } else { "\n" });
    out
}

/// The process ends: the terminal is as it was before.
pub fn close() {
    let Some(mut desk) = DESK.try_lock_for(PATIENCE) else { return tty::give_back() };
    GIVEN.store(true, Ordering::Release);
    if let Some(mut d) = desk.take() {
        d.leave();
    }
}

// ---------- live updates ----------

/// Another Flint process writes to the same terminal from now on, or no more.
pub fn shared(yes: bool) {
    SHARED.store(yes, Ordering::Release);
    tty::wake();
}

/// Whether a line can be typed at the bottom of the screen now.
pub fn editing() -> bool {
    DESK.try_lock_for(PATIENCE).is_some_and(|d| d.as_ref().is_some_and(|d| !d.lent))
}

/// Whether this process could take the terminal over from one that has the line there.
pub fn could_edit() -> bool {
    tty::usable()
}

/// Leave the terminal to the next process: what was typed so far.
pub fn lend() -> Option<String> {
    let mut desk = DESK.try_lock_for(PATIENCE)?;
    let d = desk.as_mut()?;
    d.lent = true;
    d.leave();
    Some(d.editor.text())
}

/// The next process did not take over after all.
pub fn take_back() {
    at_the_desk(|desk| {
        if let Some(d) = desk {
            d.lent = false;
        }
    });
}

/// The next process runs the server. `reads`: it has the terminal, and nothing is read here.
/// (One from before all this does not know how, and waits for lines from here.)
pub fn given(reads: bool) {
    at_the_desk(move |desk| {
        if let Some(mut d) = desk.take() {
            d.leave();
            GIVEN.store(reads, Ordering::Release);
            SHARED.store(reads, Ordering::Release);
        }
    });
}

/// (An update does not wait for a terminal that takes nothing.)
fn at_the_desk(act: impl FnOnce(&mut Option<Desk>) + Send + 'static) {
    if let Some(mut desk) = DESK.try_lock_for(PATIENCE) {
        act(&mut desk);
        drop(desk);
        tty::wake();
    } else {
        std::thread::spawn(move || {
            act(&mut DESK.lock());
            tty::wake();
        });
    }
}

// ---------- what was typed before ----------

fn earlier() -> Vec<String> {
    let text = std::fs::read(HISTORY).unwrap_or_default();
    let lines: Vec<String> = String::from_utf8_lossy(&text).lines().map(String::from).filter(|l| !l.is_empty()).collect();
    lines[lines.len().saturating_sub(editor::KEPT)..].to_vec()
}

/// (Nobody else may read the file. What a plugin's setting was set to is left out: it may be
/// a key or a password.)
fn remember(lines: &[String]) {
    let secret = |l: &str| l.trim_start_matches('/').strip_prefix("plugins settings ").is_some_and(|l| l.split_whitespace().count() > 2);
    let text: String = lines.iter().filter(|l| !secret(l)).flat_map(|l| [l, "\n"]).collect();
    let mut file = std::fs::OpenOptions::new();
    file.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    // (A server that cannot write here says so elsewhere.)
    let _ = file.open(HISTORY).and_then(|mut f| f.write_all(text.as_bytes()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_dressed_for_the_terminal() {
        assert_eq!(dressed("[12:00:00 INFO] Done\n", true), "[12:00:00 INFO] Done\n");
        assert_eq!(dressed("[12:00:00 WARN] Two\nlines\n", true), "\x1b[33m[12:00:00 WARN] Two\nlines\x1b[m\n");
        assert_eq!(dressed("[12:00:00 ERROR] No\n", true), "\x1b[31m[12:00:00 ERROR] No\x1b[m\n");
        assert_eq!(dressed("[12:00:00 ERROR] No\n", false), "[12:00:00 ERROR] No\n");
        // The game's colours.
        assert_eq!(dressed("[12:00:00 INFO] §cNo §lplugin§r a §x", true), "[12:00:00 INFO] \x1b[0;91mNo \x1b[1mplugin\x1b[m a §x\x1b[m\n");
        assert_eq!(dressed("[12:00:00 WARN] §1a§rb§", true), "\x1b[33m[12:00:00 WARN] \x1b[0;34ma\x1b[m\x1b[33mb§\x1b[m\n");
        assert_eq!(dressed("[12:00:00 INFO] §cNo §lplugin§r a", false), "[12:00:00 INFO] No plugin a\n");
        // A name that would clear the screen; a plugin may do so.
        assert_eq!(dressed("[12:00:00 INFO] <\x1b[2J\u{9b}2J> hi\n", true), "[12:00:00 INFO] <\u{fffd}[2J\u{fffd}2J> hi\n");
        assert_eq!(dressed("\x1b[1mbold\x1b[m", true), "\x1b[1mbold\x1b[m\n");
        for odd in ["", "[", "[1", "äöüßäöü", "[ab:c", "[12:00:00"] {
            assert_eq!(dressed(odd, true), format!("{odd}\n"));
        }
    }
}
