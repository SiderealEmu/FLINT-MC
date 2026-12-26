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
}

impl Prints {
    pub fn output(plugin: &str) -> Prints {
        Prints(Arc::new(Mutex::new(Printed { plugin: plugin.into(), errors: false, line: Vec::new() })))
    }

    pub fn errors(plugin: &str) -> Prints {
        Prints(Arc::new(Mutex::new(Printed { plugin: plugin.into(), errors: true, line: Vec::new() })))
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
        lines.iter().for_each(|line| printed.say(line));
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
        let mut p = Printed { plugin: "gems".into(), errors: false, line: Vec::new() };
        assert_eq!(p.add(b"one\ntwo \r\n\n  three"), ["one", "two"]);
        assert_eq!(p.add(b", and"), [""; 0]);
        // (A letter of two bytes comes in two halves.)
        assert_eq!(p.add(b" \xc3"), [""; 0]);
        assert_eq!(p.add(b"\xa4\n"), ["  three, and \u{e4}"]);
        assert_eq!(p.add(&[b'x'; LONGEST + 1]), ["x".repeat(LONGEST + 1)]);
        assert_eq!((p.add(b"rest"), p.end()), (vec![], Some("rest".into())));
    }
}
