//! What there is to look at, as text files say it.
//!
//! ```text
//! tour What plugins add
//!
//! stop A rope and a ladder
//! needs rigging
//! /setblock ~ ~3 ~5 rigging:rope
//! waits 2 seconds
//! types /market
//! shows lights
//! see A rope hangs from the beam.
//! see One can climb it.
//! after types /market close
//! ```
//!
//! What begins with `/` is a command of the server, given by the player from where they stand at first (`~`)
//! looking ahead (`^`), with `@s` for them; `types` is one that they type themself, and `shows` one of the things in
//! `acts.rs`. What stands after `repeats` is done again and again, and what follows `after` when they go on.
//! `place land` takes them up over the land they came from instead, where nothing is put up.

use crate::acts;

pub struct Tour {
    /// The name of its file, which its answers go by.
    pub id: String,
    pub title: String,
    pub stops: Vec<Stop>,
}

#[derive(Default)]
pub struct Stop {
    pub title: String,
    /// The plugins without which there is nothing to see.
    pub needs: Vec<String>,
    /// For players of this edition only.
    pub only: Option<Only>,
    /// High over the land they came from, not in the tour's world.
    pub land: bool,
    pub steps: Vec<Step>,
    /// From which step on it is done again and again.
    pub repeats: Option<usize>,
    pub see: Vec<String>,
    pub after: Vec<Step>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Only {
    Java,
    Bedrock,
}

#[derive(Clone)]
pub enum Step {
    Command(String),
    Types(String),
    Shows(String),
    /// So many ticks.
    Waits(u32),
    /// On to the next stop (`/tour check` alone does that).
    Next,
}

impl Stop {
    /// What its answers go by: `a-rope-and-a-ladder`.
    pub fn id(&self) -> String {
        let words = self.title.to_lowercase();
        words.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-")
    }
}

fn step(line: &str) -> Result<Step, String> {
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    Ok(match word {
        _ if line.starts_with('/') => Step::Command(line[1..].to_string()),
        "types" => Step::Types(rest.strip_prefix('/').ok_or("what is typed begins with /")?.to_string()),
        "shows" if acts::NAMES.contains(&rest) => Step::Shows(rest.to_string()),
        "shows" => return Err(format!("\"{rest}\" is none of {}", acts::NAMES.join(", "))),
        "waits" => match rest.split_once(' ').map(|(n, unit)| (n.parse::<u32>(), unit)) {
            Some((Ok(n @ 1..=600), "second" | "seconds")) => Step::Waits(n * 20),
            Some((Ok(n @ 1..=600), "tick" | "ticks")) => Step::Waits(n),
            _ => return Err("how many ticks or seconds, up to 600?".into()),
        },
        _ => return Err(format!("\"{word}\" is none of /, types, shows, waits, repeats, see, needs, only, place and after")),
    })
}

/// A whole file, or on which line what is wrong with it.
pub fn read(id: &str, text: &str) -> Result<Tour, String> {
    let mut tour = Tour { id: id.to_string(), title: id.to_string(), stops: Vec::new() };
    for (n, line) in text.lines().enumerate().map(|(i, l)| (i + 1, l.trim())).filter(|(_, l)| !l.is_empty() && !l.starts_with('#')) {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim().to_string();
        if word == "tour" {
            tour.title = rest;
            continue;
        }
        if word == "stop" {
            let stop = Stop { title: rest, ..Stop::default() };
            if stop.id().is_empty() || tour.stops.iter().any(|s| s.id() == stop.id()) {
                return Err(format!("line {n}: a stop needs a name of its own"));
            }
            tour.stops.push(stop);
            continue;
        }
        let stop = tour.stops.last_mut().ok_or(format!("line {n}: \"stop\" and its name come first"))?;
        let done = match word {
            "see" => Ok(stop.see.push(rest)),
            "needs" => Ok(stop.needs.extend(rest.split_whitespace().map(String::from))),
            "only" => match rest.as_str() {
                "java" => Ok(stop.only = Some(Only::Java)),
                "bedrock" => Ok(stop.only = Some(Only::Bedrock)),
                _ => Err("only java, or only bedrock?".to_string()),
            },
            "place" if rest == "land" => Ok(stop.land = true),
            "place" => Err("place land is the only other place".to_string()),
            "repeats" => Ok(stop.repeats = Some(stop.steps.len())),
            "after" => step(&rest).map(|s| stop.after.push(s)),
            _ => step(line).map(|s| stop.steps.push(s)),
        };
        done.map_err(|why| format!("line {n}: {why}"))?;
    }
    for s in &tour.stops {
        let puts_up = s.steps.iter().chain(&s.after).any(|s| matches!(s, Step::Command(_)));
        let rests = |from: usize| s.steps[from..].iter().any(|s| matches!(s, Step::Waits(_)));
        let wrong = match s {
            _ if s.see.is_empty() => "nothing says what there is to see",
            _ if s.land && puts_up => "nothing is put up on the land that players live on",
            _ if s.repeats.is_some_and(|from| !rests(from)) => "what repeats has to wait somewhere",
            _ => continue,
        };
        return Err(format!("\"{}\": {wrong}", s.title));
    }
    Ok(tour)
}
