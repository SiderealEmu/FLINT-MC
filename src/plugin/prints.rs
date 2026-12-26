//! What a plugin prints by itself (`println!`, `console.log`, `Console.WriteLine`, an error of its
//! language's): it goes into the log line by line, with the plugin's name, as what it logs does.

use parking_lot::Mutex;
use std::sync::Arc;

/// A line that has no end by then is told as far as it is there.
const LONGEST: usize = 8 << 10;

/// Where one plugin's standard output or errors go.
#[derive(Clone)]
pub struct Prints(Arc<Mutex<Printed>>);

struct Printed {
    plugin: String,
    /// Among it is what a Rust plugin says as it breaks, which is not to be missed.
    errors: bool,
    /// The line that is not over yet.
    line: Vec<u8>,
    /// What it said as it broke: `None` while it has not, and whether all of it is there.
    broke: Option<(Vec<String>, bool)>,
}

/// How a plugin says that it breaks if it is written in Rust, or in JavaScript (whose engine is Rust as well).
const BREAKS: &str = " panicked at ";
/// The last line of it, which helps nobody here.
const NOTE: &str = "note: run with `RUST_BACKTRACE=1`";
/// Where the engine of JavaScript says so.
const SCRIPTS: &str = "/interpreter.rs:";

impl Prints {
    pub fn output(plugin: &str) -> Prints {
        Prints(Arc::new(Mutex::new(Printed { plugin: plugin.into(), errors: false, line: Vec::new(), broke: None })))
    }

    pub fn errors(plugin: &str) -> Prints {
        Prints(Arc::new(Mutex::new(Printed { plugin: plugin.into(), errors: true, line: Vec::new(), broke: None })))
    }

    /// Why it broke, in its own words, if it said that: the reason, and where it was for a plugin in JavaScript.
    pub fn why_it_broke(&self) -> Option<(String, Option<String>)> {
        self.0.lock().why()
    }
}

impl Printed {
    /// What is printed next. The lines that are over with that.
    fn add(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut over = Vec::new();
        let mut parts = bytes.split(|b| *b == b'\n').peekable();
        while let Some(part) = parts.next() {
            self.line.extend_from_slice(part);
            if parts.peek().is_some() || self.line.len() > LONGEST {
                over.extend(self.end());
            }
        }
        over
    }

    /// The line as far as it is there, if anything is on it.
    fn end(&mut self) -> Option<String> {
        let line = std::mem::take(&mut self.line);
        Some(String::from_utf8_lossy(&line).trim_end().to_string()).filter(|l| !l.is_empty())
    }

    /// Hears whether a line has to do with its breaking. Whether that will be told with the reason, and not here.
    fn hears(&mut self, line: &str) -> bool {
        if self.errors && line.starts_with("thread '") && line.contains(BREAKS) {
            self.broke = Some((vec![line.to_string()], false));
        } else if let Some((said, over @ false)) = &mut self.broke {
            if line.starts_with(NOTE) {
                *over = true;
            } else if said.len() < 40 {
                said.push(line.to_string());
            }
        } else {
            return false;
        }
        self.broke.as_ref().is_some_and(|(said, _)| said[0].contains(SCRIPTS))
    }

    fn why(&mut self) -> Option<(String, Option<String>)> {
        let (said, _) = self.broke.take()?;
        let mut lines = said[1..].iter();
        let first = lines.next()?;
        if !said[0].contains(SCRIPTS) {
            return Some((first.clone(), None));
        }
        // `Failed to call 'content': Error: there is nothing in it`
        let first = first.strip_prefix("Failed to call '").and_then(|f| f.split_once("': ")).map_or(first.as_str(), |(_, why)| why);
        let (words, places): (Vec<&String>, Vec<&String>) = lines.partition(|l| !l.trim_start().starts_with("at "));
        let words = words.iter().fold(first.strip_prefix("Error: ").unwrap_or(first).to_string(), |all, line| all + " " + line.trim());
        Some((words, Some(places.iter().map(|p| format!("\n{p}")).collect())))
    }

    fn say(&self, line: &str) {
        let level = if self.errors && !log::log_enabled!(log::Level::Info) { log::Level::Warn } else { log::Level::Info };
        log::log!(level, "[{}] {line}", self.plugin);
    }
}

impl Drop for Printed {
    fn drop(&mut self) {
        if let Some(line) = self.end() {
            self.say(&line);
        }
    }
}

impl wasmtime_wasi::cli::IsTerminal for Prints {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl wasmtime_wasi::cli::StdoutStream for Prints {
    fn async_stream(&self) -> Box<dyn tokio::io::AsyncWrite + Send + Sync> {
        Box::new(tokio::io::sink())
    }
    // (All a plugin of this kind ever asks for.)
    fn p2_stream(&self) -> Box<dyn wasmtime_wasi::p2::OutputStream> {
        Box::new(self.clone())
    }
}

impl wasmtime_wasi::p2::OutputStream for Prints {
    fn write(&mut self, bytes: bytes::Bytes) -> wasmtime_wasi::p2::StreamResult<()> {
        let mut printed = self.0.lock();
        let lines = printed.add(&bytes);
        for line in lines {
            if !printed.hears(&line) {
                printed.say(&line);
            }
        }
        Ok(())
    }
    fn flush(&mut self) -> wasmtime_wasi::p2::StreamResult<()> {
        Ok(())
    }
    fn check_write(&mut self) -> wasmtime_wasi::p2::StreamResult<usize> {
        Ok(64 << 10)
    }
}

#[wasmtime_wasi::async_trait]
impl wasmtime_wasi::p2::Pollable for Prints {
    async fn ready(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_become_lines() {
        let mut p = Printed { plugin: "gems".into(), errors: false, line: Vec::new(), broke: None };
        assert_eq!(p.add(b"one\ntwo \r\n\n  three"), ["one", "two"]);
        assert_eq!(p.add(b", and"), [""; 0]);
        // (A letter of two bytes comes in two halves.)
        assert_eq!(p.add(b" \xc3"), [""; 0]);
        assert_eq!(p.add(b"\xa4\n"), ["  three, and \u{e4}"]);
        assert_eq!(p.add(&[b'x'; LONGEST + 1]), ["x".repeat(LONGEST + 1)]);
        assert_eq!((p.add(b"rest"), p.end()), (vec![], Some("rest".into())));
    }

    #[test]
    fn a_plugin_says_why_it_breaks() {
        let mut p = Printed { plugin: "gems".into(), errors: true, line: Vec::new(), broke: None };
        let mut say = |text: &str| p.add(text.as_bytes()).iter().filter(|l| !p.hears(l)).cloned().collect::<Vec<_>>();
        // What is Rust's own stays in the log as well: the reason alone does not say where it was.
        let rust = say("a word\nthread '<unnamed>' (1) panicked at src/lib.rs:7:5:\nno gems left\nnote: run with `RUST_BACKTRACE=1` environment variable\n");
        assert_eq!(rust.len(), 4, "{rust:?}");
        let script = "thread '<unnamed>' (1) panicked at crates/runtime/src/interpreter.rs:58:39:\nFailed to call 'content': Error: nothing\nin it\n    at content (plugin.js:1:2)\nnote: run with `RUST_BACKTRACE=1` environment variable\nand on";
        assert_eq!(say(&format!("{script}\n")), ["and on"]);
        assert_eq!(p.why(), Some(("nothing in it".into(), Some("\n    at content (plugin.js:1:2)".into()))));
        assert_eq!(p.why(), None);
    }
}
