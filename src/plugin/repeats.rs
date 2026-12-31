//! An error that a plugin tells of again and again, such as one in what it does every second, is written a few times and then counted:
//! otherwise nothing else can be found in the log.

use std::time::{Duration, Instant};

/// So many times in `SHORT` the same is written in full.
const WRITTEN: u32 = 3;
const SHORT: Duration = Duration::from_secs(10);
/// How often it is told that it still comes.
const LONG: Duration = Duration::from_secs(60);
/// No more are remembered.
const MOST: usize = 32;

/// The errors of one plugin.
#[derive(Default)]
pub struct Repeats(Vec<Error>);

struct Error {
    /// `shape` of what it says.
    text: Box<str>,
    last: Instant,
    since: Instant,
    /// Since then, and how many of them were not written.
    times: u32,
    kept_back: u32,
}

impl Repeats {
    /// What to write in the log of an error that comes `now`.
    pub fn told(&mut self, text: String, now: Instant) -> Option<String> {
        let shape = shape(&text);
        let Some(i) = self.0.iter().position(|e| *e.text == *shape) else {
            if self.0.len() == MOST {
                self.0.remove(0);
            }
            self.0.push(Error { text: shape.into(), last: now, since: now, times: 1, kept_back: 0 });
            return Some(text);
        };
        let error = &mut self.0[i];
        let quiet = now.duration_since(std::mem::replace(&mut error.last, now)) > SHORT;
        let over = now.duration_since(error.since) > if error.times > WRITTEN { LONG } else { SHORT };
        if !over && !quiet {
            error.times += 1;
            if error.times <= WRITTEN {
                return Some(text);
            }
            error.kept_back += 1;
            return (error.times == WRITTEN + 1)
                .then(|| format!("the same again. From here on it is counted, and told of once a minute: {}", first_line(&text)));
        }
        // (The one that is told of now is not among those that were kept back.)
        let before = std::mem::take(&mut error.kept_back);
        error.since = now;
        if before <= 1 || quiet {
            error.times = 1;
            return Some(text);
        }
        error.times = WRITTEN + 1;
        Some(format!("{before} times more: {}", first_line(&text)))
    }
}

/// A text without its numbers, but for those of lines (`plugin.js:53`): what fails every tick may say each time how far it was.
fn shape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '0'..='9' if out.ends_with('#') => {}
            '0'..='9' if !out.ends_with(|c: char| c == ':' || c.is_ascii_digit()) => out.push('#'),
            '.' | '-' if out.ends_with('#') => {}
            c => out.push(c),
        }
    }
    out
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_every_tick_is_counted() {
        let start = Instant::now();
        let mut errors = Repeats::default();
        let mut lines = Vec::new();
        // (Three minutes, once a second.)
        for s in 0..180 {
            lines.extend(errors.told("a task failed: Error: oh\n  at line 5".into(), start + Duration::from_secs(s)).map(|line| (s, line)));
        }
        let all = "a task failed: Error: oh\n  at line 5";
        assert_eq!(lines[..3], [(0, all.into()), (1, all.into()), (2, all.into())]);
        assert_eq!(lines[3], (3, "the same again. From here on it is counted, and told of once a minute: a task failed: Error: oh".into()));
        assert_eq!(lines[4..], [(61, "58 times more: a task failed: Error: oh".into()), (122, "60 times more: a task failed: Error: oh".into())]);
        // Once it was quiet for a while, it is written in full.
        assert_eq!(errors.told(all.into(), start + Duration::from_secs(195)).as_deref(), Some(all));
    }

    #[test]
    fn what_somebody_tries_now_and_then_is_written_each_time() {
        let start = Instant::now();
        let mut errors = Repeats::default();
        for s in [0, 1, 11, 30, 31, 60, 200] {
            assert_eq!(errors.told("oh".into(), start + Duration::from_secs(s)).as_deref(), Some("oh"), "after {s} s");
        }
        for i in 0..100 {
            assert!(errors.told(format!("oh, {}", "x".repeat(i)), start).is_some());
        }
        assert!(errors.0.len() <= MOST);
    }

    #[test]
    fn what_says_another_number_each_time_is_the_same() {
        let start = Instant::now();
        let mut errors = Repeats::default();
        let told = |at: f32, line: u32| format!("at is {at}, not a place (helix.js:{line})");
        for at in [7.25, 7.5, 12.0] {
            assert_eq!(errors.told(told(at, 53), start), Some(told(at, 53)));
        }
        assert!(errors.told(told(8.75, 53), start).is_some_and(|line| line.starts_with("the same again")));
        assert_eq!(errors.told(told(9.0, 53), start), None);
        assert_eq!(errors.told(told(9.0, 54), start), Some(told(9.0, 54)));
    }
}
