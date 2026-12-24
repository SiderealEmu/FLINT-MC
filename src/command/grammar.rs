//! The tools of vanilla's own grammars (`net.minecraft.util.parsing.packrat`), which data and
//! item filters are read with. A rule gives `None` where the text does not fit, with the reader
//! left anywhere; what is told of it in the end is the first complaint at the furthest place
//! any rule reached (`ErrorCollector.LongestOnly`). Most text fits, though many a rule does not on
//! the way there, so it is read without taking note of complaints first, and once more with them
//! if nothing came of it.

use super::reader::{CResult, CmdError, Reader, t};

pub struct Grammar<'a> {
    pub r: &'a mut Reader,
    error: Option<(usize, CmdError)>,
    /// Nobody hears complaints.
    pub quiet: bool,
    /// How deep in lists and compounds the reader is.
    pub depth: u32,
}

impl<'a> Grammar<'a> {
    pub fn new(r: &'a mut Reader) -> Self {
        Grammar { r, error: None, quiet: true, depth: 0 }
    }

    /// What `rule` reads, or why it does not fit.
    pub fn parse<T>(mut self, rule: impl Fn(&mut Self) -> Option<T>) -> CResult<T> {
        let start = self.r.pos;
        for quiet in [true, false] {
            (self.quiet, self.depth, self.r.pos) = (quiet, 0, start);
            if let Some(v) = rule(&mut self) {
                return Ok(v);
            }
        }
        let (pos, e) = self.error.unwrap_or((self.r.pos, CmdError::key("command.unknown.argument")));
        Err(if e.input.is_some() { e } else { e.at_pos(self.r, pos) })
    }

    /// A complaint about this place. One that names a place itself keeps that.
    pub fn complain(&mut self, pos: usize, e: CmdError) {
        if !self.quiet && self.error.as_ref().is_none_or(|(at, _)| pos > *at) {
            self.error = Some((pos, e));
        }
    }

    pub fn fail<T>(&mut self, key: &'static str) -> Option<T> {
        if !self.quiet {
            self.complain(self.r.pos, CmdError::key(key));
        }
        None
    }

    pub fn fail_with<T>(&mut self, key: &'static str, arg: String) -> Option<T> {
        self.complain(self.r.pos, CmdError::tr(key, vec![t(arg)]));
        None
    }

    /// `rule`, with the reader back where it was if it does not fit.
    pub fn attempt<T>(&mut self, rule: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let start = self.r.pos;
        let v = rule(self);
        if v.is_none() {
            self.r.pos = start;
        }
        v
    }

    /// `StringReaderTerms.character`: one of these characters after any white space.
    pub fn one(&mut self, of: &str) -> Option<char> {
        self.r.skip_ws();
        match self.r.peek_at(0).filter(|c| of.contains(*c)) {
            Some(c) => {
                self.r.skip();
                Some(c)
            }
            None if self.quiet => None,
            None => {
                let of: Vec<String> = of.chars().map(String::from).collect();
                self.complain(self.r.pos, CmdError::tr("argument.literal.incorrect", vec![t(of.join("|"))]));
                None
            }
        }
    }

    /// The first of these to stand here, each asked for on its own.
    pub fn one_of(&mut self, all: &[&str]) -> Option<char> {
        all.iter().find_map(|of| self.attempt(|p| p.one(of)))
    }

    /// Any number of these with commas between them, and one more at the end if there is one.
    pub fn separated<T>(&mut self, rule: impl Fn(&mut Self) -> Option<T>) -> Vec<T> {
        let mut all = Vec::new();
        while all.is_empty() || self.attempt(|p| p.one(",")).is_some() {
            match self.attempt(&rule) {
                Some(v) => all.push(v),
                None => break,
            }
        }
        all
    }
}
