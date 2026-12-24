//! The regular expressions data packs may write (`java.util.regex.Pattern`): a pack's
//! `filter` section names the files it takes away with them. Read into a tree and matched by
//! going back over what was tried, like Java does, with a limit on the steps.

/// A pattern that has been read.
#[derive(Debug, Clone)]
pub struct Pattern {
    tree: Node,
    groups: usize,
    /// The character every match begins with, if there is one.
    first: Option<char>,
}

#[derive(Debug, Clone)]
enum Node {
    Char(char),
    /// Either case of a letter (`(?i)`).
    Letter(char),
    /// `.`: any character but a line's end, or really any (`(?s)`).
    Any(bool),
    Set(Set),
    Start,
    End,
    /// `\b` (true) and `\B`.
    Edge(bool),
    Seq(Vec<Node>),
    Either(Vec<Node>),
    /// A group whose text can be asked for again.
    Group(usize, Box<Node>),
    Again(usize),
    Repeat { of: Box<Node>, min: u32, max: u32, how: How },
    /// `(?=`, `(?!`, `(?<=`, `(?<!`.
    Look { ahead: bool, not: bool, of: Box<Node> },
    /// `(?>`: once it matched, nothing else is tried.
    Once(Box<Node>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum How {
    Greedy,
    Lazy,
    /// Gives nothing back (`*+`).
    Whole,
}

/// A set of characters: `[a-z_]`, `\d`.
#[derive(Debug, Clone, Default)]
struct Set {
    not: bool,
    any_case: bool,
    ranges: Vec<(char, char)>,
    sets: Vec<Set>,
    /// `&&`: it has to be in all of these too.
    and: Vec<Set>,
}

impl Set {
    fn of(ranges: &[(char, char)], not: bool) -> Set {
        Set { not, ranges: ranges.to_vec(), ..Default::default() }
    }

    fn has(&self, c: char) -> bool {
        let of = |c: char| self.ranges.iter().any(|&(a, b)| (a..=b).contains(&c));
        let there = of(c) || self.any_case && (of(c.to_ascii_lowercase()) || of(c.to_ascii_uppercase())) || self.sets.iter().any(|s| s.has(c));
        (there && self.and.iter().all(|s| s.has(c))) != self.not
    }
}

/// `\d`, `\w`, `\s`, `\h`, `\v` and their opposites.
fn named_set(c: char) -> Option<Set> {
    let ranges: &[(char, char)] = match c.to_ascii_lowercase() {
        'd' => &[('0', '9')],
        'w' => &[('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')],
        's' => &[(' ', ' '), ('\t', '\r')],
        'h' => &[(' ', ' '), ('\t', '\t')],
        'v' => &[('\n', '\r')],
        _ => return None,
    };
    Some(Set::of(ranges, c.is_ascii_uppercase()))
}

/// `\p{Name}`: the characters of a kind. Only ASCII ones, since nothing else is looked at.
fn property(name: &str) -> Option<Set> {
    // (What a script or a property is called may be written in any case.)
    let named = |list: &str| match name.strip_prefix("Is").filter(|n| n.len() > 2) {
        Some(n) => list.split(' ').any(|k| k.strip_prefix("Is").is_some_and(|k| k.eq_ignore_ascii_case(n))),
        None => {
            let n = ["Is", "gc=", "general_category="].iter().find_map(|p| name.strip_prefix(p)).unwrap_or(name);
            list.split(' ').any(|k| k == n || k == name || ["script=", "sc="].iter().any(|p| name.strip_prefix(p).is_some_and(|n| k.strip_prefix("Is").is_some_and(|k| k.eq_ignore_ascii_case(n)))))
        }
    };
    let bits = PROPERTIES.iter().find(|(names, _)| named(names))?.1;
    Some(Set { ranges: (0..128u8).filter(|i| bits >> i & 1 == 1).map(|i| (i as char, i as char)).collect(), ..Default::default() })
}

/// The names of `\p` with the ASCII characters they stand for, a bit each, as Java 25 has them.
const PROPERTIES: &[(&str, u128)] = &[
    ("Lower javaLowerCase Ll IsLowercase IsLower", 0x7fffffe000000000000000000000000),
    ("Upper javaUpperCase Lu IsUppercase IsUpper", 0x7fffffe0000000000000000),
    ("Alpha javaAlphabetic javaLetter javaUnicodeIdentifierStart L LC IsAlphabetic IsAlpha IsLetter IsLatin IsLatn", 0x7fffffe07fffffe0000000000000000),
    ("Digit javaDigit N Nd IsDigit", 0x3ff000000000000),
    ("Alnum javaLetterOrDigit LD IsAlnum", 0x7fffffe07fffffe03ff000000000000),
    ("ASCII L1 all javaDefined InBasicLatin InBASIC_LATIN blk=BasicLatin IsAssigned", u128::MAX),
    ("Punct", 0x78000001f8000001fc00fffe00000000),
    ("Graph", 0x7ffffffffffffffffffffffe00000000),
    ("Print", 0x7fffffffffffffffffffffff00000000),
    ("Blank", 0x100000200),
    ("Cntrl javaISOControl C Cc IsControl", 0x800000000000000000000000ffffffff),
    ("XDigit IsHex_Digit IsHexDigit", 0x7e0000007e03ff000000000000),
    ("Space IsWhite_Space IsWhiteSpace", 0x100003e00),
    ("javaWhitespace", 0x1f0003e00),
    ("javaSpaceChar Z Zs", 0x100000000),
    ("javaJavaIdentifierStart", 0x7fffffe87fffffe0000001000000000),
    ("P IsPunctuation", 0x28000000b80000018c00f7ee00000000),
    ("Pc", 0x800000000000000000000000),
    ("Pd", 0x200000000000),
    ("Ps", 0x8000000080000000000010000000000),
    ("Pe", 0x20000000200000000000020000000000),
    ("Po", 0x100000018c00d4ee00000000),
    ("S", 0x50000001400000007000081000000000),
    ("Sm", 0x50000000000000007000080000000000),
    ("Sc", 0x1000000000),
    ("Sk", 0x1400000000000000000000000),
    ("IsWord", 0x7fffffe87fffffe03ff000000000000),
    ("IsCommon IsZyyy", 0xf8000001f8000001ffffffffffffffff),
    ("Lt Lm Lo M Mn Mc Me Nl No Pi Pf So Zl Zp Cf Co Cs Cn javaTitleCase IsTitlecase IsIdeographic IsGreek InGreek IsCyrillic InCyrillic IsHan", 0),
];

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// How many steps one search may take.
const STEPS: u32 = 2_000_000;

impl Pattern {
    /// `Pattern.compile`. Err: what is wrong with it.
    pub fn new(text: &str) -> Result<Pattern, String> {
        let mut p = Reader { text: text.chars().collect(), at: 0, groups: 0, any_case: false, dot_all: false, comments: false, depth: 0 };
        let tree = p.either()?;
        if p.at < p.text.len() {
            return Err(format!("Unmatched closing ')' near index {}", p.at));
        }
        let first = match &tree {
            Node::Char(c) => Some(*c),
            Node::Seq(l) => match l.first() {
                Some(Node::Char(c)) => Some(*c),
                _ => None,
            },
            _ => None,
        };
        Ok(Pattern { tree, groups: p.groups, first })
    }

    /// Whether some part of the text matches (`Pattern.asPredicate`).
    pub fn find(&self, text: &str) -> bool {
        let text: Vec<char> = text.chars().collect();
        let mut m = Match { text: &text, groups: vec![None; self.groups + 1], steps: 0 };
        (0..=text.len()).any(|at| {
            if self.first.is_some_and(|c| text.get(at) != Some(&c)) {
                return false;
            }
            m.groups.fill(None);
            m.goes(&self.tree, at, &mut |_, _| true)
        })
    }
}

struct Reader {
    text: Vec<char>,
    at: usize,
    groups: usize,
    any_case: bool,
    dot_all: bool,
    /// `(?x)`: blanks and what follows a `#` do not count.
    comments: bool,
    depth: u32,
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.text.get(self.at).copied()
    }

    fn eat(&mut self, s: &str) -> bool {
        let there = s.chars().enumerate().all(|(i, c)| self.text.get(self.at + i) == Some(&c));
        if there {
            self.at += s.chars().count();
        }
        there
    }

    fn next(&mut self) -> Result<char, String> {
        let c = self.peek().ok_or_else(|| format!("Unexpected end of the pattern near index {}", self.at))?;
        self.at += 1;
        Ok(c)
    }

    fn either(&mut self) -> Result<Node, String> {
        self.depth += 1;
        if self.depth > 100 {
            return Err("Too many groups in each other".into());
        }
        let mut ways = vec![self.seq()?];
        while self.eat("|") {
            ways.push(self.seq()?);
        }
        self.depth -= 1;
        Ok(if ways.len() == 1 { ways.remove(0) } else { Node::Either(ways) })
    }

    fn seq(&mut self) -> Result<Node, String> {
        let mut out = Vec::new();
        while let Some(c) = self.comment() {
            if c == '|' || c == ')' {
                break;
            }
            if self.eat("\\Q") {
                while self.at < self.text.len() && !self.eat("\\E") {
                    let c = self.next()?;
                    out.push(self.plain(c));
                }
                // (What comes next repeats only the last of them.)
                if let Some(last) = out.pop() {
                    out.push(self.repeated(last)?);
                }
                continue;
            }
            let Some(one) = self.one()? else { continue };
            out.push(self.repeated(one)?);
        }
        Ok(Node::Seq(out))
    }

    fn plain(&self, c: char) -> Node {
        if self.any_case && c.is_ascii_alphabetic() { Node::Letter(c.to_ascii_lowercase()) } else { Node::Char(c) }
    }

    /// One thing that may be repeated (None: it only changed how the rest is read).
    fn one(&mut self) -> Result<Option<Node>, String> {
        let at = self.at;
        Ok(Some(match self.next()? {
            '.' => Node::Any(self.dot_all),
            '^' => Node::Start,
            '$' => Node::End,
            '[' => Node::Set(self.set()?),
            '(' => return self.group(),
            '*' | '+' | '?' => return Err(format!("Dangling meta character '{}' near index {at}", self.text[at])),
            '\\' => match self.next()? {
                'b' => Node::Edge(true),
                'B' => Node::Edge(false),
                'A' => Node::Start,
                'z' | 'Z' => Node::End,
                c @ '1'..='9' => Node::Again(c as usize - '0' as usize),
                c => match self.kind(c)? {
                    Some(s) => Node::Set(s),
                    None => {
                        let c = self.escaped(c)?;
                        self.plain(c)
                    }
                },
            },
            c => self.plain(c),
        }))
    }

    /// The set of characters an escape stands for, whose first letter has been read, if it is one.
    fn kind(&mut self, c: char) -> Result<Option<Set>, String> {
        if !matches!(c, 'p' | 'P') {
            return Ok(named_set(c));
        }
        let mut name = String::from(self.next()?);
        if name == "{" {
            name.clear();
            while !self.eat("}") {
                if self.at >= self.text.len() {
                    return Err("Unclosed character family".into());
                }
                name.push(self.next()?);
            }
        }
        let set = property(&name).ok_or_else(|| format!("Unknown character property name {{{name}}} near index {}", self.at - 1))?;
        Ok(Some(Set { not: c == 'P', any_case: self.any_case, ..set }))
    }

    /// The character an escape stands for, whose first letter has been read.
    fn escaped(&mut self, c: char) -> Result<char, String> {
        let digits = match c {
            't' => return Ok('\t'),
            'n' => return Ok('\n'),
            'r' => return Ok('\r'),
            'f' => return Ok('\x0c'),
            'e' => return Ok('\x1b'),
            'a' => return Ok('\x07'),
            'x' => 2,
            'u' => 4,
            c if c.is_ascii_alphanumeric() => return Err(format!("Illegal/unsupported escape sequence near index {}", self.at - 1)),
            c => return Ok(c),
        };
        let mut n = 0;
        for _ in 0..digits {
            n = n * 16 + self.next()?.to_digit(16).ok_or("Illegal hexadecimal escape sequence")?;
        }
        char::from_u32(n).ok_or_else(|| "Illegal hexadecimal escape sequence".into())
    }

    /// What is in `[...]`, whose `[` has been read.
    fn set(&mut self) -> Result<Set, String> {
        self.depth += 1;
        if self.depth > 100 {
            return Err("Too many character classes in each other".into());
        }
        let mut out = Set { not: self.eat("^"), any_case: self.any_case, ..Default::default() };
        let mut empty = true;
        loop {
            if self.at >= self.text.len() {
                return Err(format!("Unclosed character class near index {}", self.text.len().max(1) - 1));
            }
            if !empty && self.eat("]") {
                break;
            }
            if !empty && self.eat("&&") {
                // The rest is a set of its own that has to have the character too.
                let mut rest = Set { any_case: self.any_case, ..Default::default() };
                let inner = self.set()?;
                rest.sets.push(inner);
                out.and.push(rest);
                break;
            }
            empty = false;
            let c = match self.next()? {
                '[' => {
                    let inner = self.set()?;
                    out.sets.push(inner);
                    continue;
                }
                '\\' => {
                    let c = self.next()?;
                    if let Some(s) = self.kind(c)? {
                        out.sets.push(s);
                        continue;
                    }
                    self.escaped(c)?
                }
                c => c,
            };
            let more = self.peek() == Some('-') && !matches!(self.text.get(self.at + 1), None | Some(']' | '['));
            if !more {
                out.ranges.push((c, c));
                continue;
            }
            self.at += 1;
            let to = match self.next()? {
                '\\' => {
                    let c = self.next()?;
                    self.escaped(c)?
                }
                to => to,
            };
            if to < c {
                return Err(format!("Illegal character range near index {}", self.at - 1));
            }
            out.ranges.push((c, to));
        }
        self.depth -= 1;
        Ok(out)
    }

    /// What is in `(...)`, whose `(` has been read.
    fn group(&mut self) -> Result<Option<Node>, String> {
        let before = (self.any_case, self.dot_all, self.comments);
        let look = |ahead, not| move |of| Node::Look { ahead, not, of: Box::new(of) };
        let wrap: Box<dyn FnOnce(Node) -> Node> = if self.eat("?:") {
            Box::new(|n| n)
        } else if self.eat("?=") {
            Box::new(look(true, false))
        } else if self.eat("?!") {
            Box::new(look(true, true))
        } else if self.eat("?<=") {
            Box::new(look(false, false))
        } else if self.eat("?<!") {
            Box::new(look(false, true))
        } else if self.eat("?>") {
            Box::new(|n| Node::Once(Box::new(n)))
        } else if self.peek() == Some('?') && self.text.get(self.at + 1) != Some(&'<') {
            // `(?i)` for all that follows, `(?i:...)` for this group.
            self.at += 1;
            let mut on = true;
            loop {
                match self.next()? {
                    '-' => on = false,
                    'i' => self.any_case = on,
                    's' => self.dot_all = on,
                    'x' => self.comments = on,
                    'u' | 'U' | 'd' | 'm' => {}
                    ')' => return Ok(None),
                    ':' => break,
                    _ => return Err(format!("Unknown inline modifier near index {}", self.at - 1)),
                }
            }
            Box::new(|n| n)
        } else {
            if self.eat("?<") {
                while self.next()? != '>' {}
            }
            self.groups += 1;
            let n = self.groups;
            Box::new(move |of| Node::Group(n, Box::new(of)))
        };
        let of = self.either()?;
        if !self.eat(")") {
            return Err(format!("Unclosed group near index {}", self.at));
        }
        (self.any_case, self.dot_all, self.comments) = before;
        Ok(Some(wrap(of)))
    }

    /// The next character that counts.
    fn comment(&mut self) -> Option<char> {
        while let Some(c) = self.peek().filter(|_| self.comments) {
            match c {
                '#' => while self.peek().is_some_and(|c| c != '\n') {
                    self.at += 1;
                },
                '\t'..='\r' | ' ' => self.at += 1,
                _ => break,
            }
        }
        self.peek()
    }

    fn repeated(&mut self, of: Node) -> Result<Node, String> {
        let (min, max) = match self.comment() {
            Some('*') => (0, u32::MAX),
            Some('+') => (1, u32::MAX),
            Some('?') => (0, 1),
            Some('{') => {
                let end = self.text[self.at..].iter().position(|&c| c == '}').ok_or("Unclosed counted closure")?;
                let inside: String = self.text[self.at + 1..self.at + end].iter().collect();
                self.at += end;
                let n = |s: &str| s.parse::<u32>().map_err(|_| format!("Illegal repetition near index {}", self.at));
                match inside.split_once(',') {
                    None => (n(&inside)?, n(&inside)?),
                    Some((a, "")) => (n(a)?, u32::MAX),
                    Some((a, b)) => (n(a)?, n(b)?),
                }
            }
            _ => return Ok(of),
        };
        if min > max {
            return Err(format!("Illegal repetition range near index {}", self.at));
        }
        self.at += 1;
        let how = if self.eat("?") {
            How::Lazy
        } else if self.eat("+") {
            How::Whole
        } else {
            How::Greedy
        };
        Ok(Node::Repeat { of: Box::new(of), min, max, how })
    }
}

struct Match<'a> {
    text: &'a [char],
    groups: Vec<Option<(usize, usize)>>,
    steps: u32,
}

/// What comes after a part of the pattern: does the rest match from there?
type Then<'t> = &'t mut dyn FnMut(&mut Match, usize) -> bool;

impl Match<'_> {
    /// Whether a part that takes one character takes this one (None: it is not such a part).
    fn one(&self, n: &Node, at: usize) -> Option<bool> {
        let c = self.text.get(at).copied();
        Some(match n {
            Node::Char(a) => c == Some(*a),
            Node::Letter(a) => c.is_some_and(|c| c.to_ascii_lowercase() == *a),
            Node::Any(all) => c.is_some_and(|c| *all || !matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')),
            Node::Set(s) => c.is_some_and(|c| s.has(c)),
            _ => return None,
        })
    }

    fn goes(&mut self, n: &Node, at: usize, then: Then) -> bool {
        self.steps += 1;
        if self.steps > STEPS {
            return false;
        }
        if let Some(takes) = self.one(n, at) {
            return takes && then(self, at + 1);
        }
        match n {
            Node::Start => at == 0 && then(self, at),
            // (`$` stands before a last line's end too.)
            Node::End => (at == self.text.len() || self.text[at..] == ['\n']) && then(self, at),
            Node::Edge(there) => {
                let word = |i: Option<usize>| i.and_then(|i| self.text.get(i)).is_some_and(|&c| is_word(c));
                (word(at.checked_sub(1)) != word(Some(at))) == *there && then(self, at)
            }
            Node::Seq(l) => self.seq(l, at, then),
            Node::Either(ways) => ways.iter().any(|w| self.goes(w, at, then)),
            Node::Group(i, of) => {
                let before = self.groups[*i];
                let fits = self.goes(of, at, &mut |m, end| {
                    let last = m.groups[*i].replace((at, end));
                    then(m, end) || {
                        m.groups[*i] = last;
                        false
                    }
                });
                if !fits {
                    self.groups[*i] = before;
                }
                fits
            }
            Node::Again(i) => {
                let Some((a, b)) = self.groups.get(*i).copied().flatten() else { return false };
                self.text[at..].starts_with(&self.text[a..b]) && then(self, at + b - a)
            }
            Node::Repeat { of, min, max, how } => self.repeat(of, *min, *max, *how, at, then),
            Node::Look { ahead, not, of } => {
                let there = if *ahead {
                    self.goes(of, at, &mut |_, _| true)
                } else {
                    (0..=at).rev().any(|from| self.goes(of, from, &mut |_, end| end == at))
                };
                there != *not && then(self, at)
            }
            Node::Once(of) => {
                let mut end = None;
                self.goes(of, at, &mut |_, e| {
                    end = Some(e);
                    true
                });
                end.is_some_and(|e| then(self, e))
            }
            _ => false,
        }
    }

    fn seq(&mut self, l: &[Node], at: usize, then: Then) -> bool {
        match l.split_first() {
            None => then(self, at),
            Some((n, [])) => self.goes(n, at, then),
            Some((n, rest)) => self.goes(n, at, &mut |m, end| m.seq(rest, end, then)),
        }
    }

    fn repeat(&mut self, of: &Node, min: u32, max: u32, how: How, at: usize, then: Then) -> bool {
        // Single characters need no way back for each of them.
        if self.one(of, at).is_some() {
            let fits = |m: &Self, n: usize| n < max as usize && m.one(of, at + n) == Some(true);
            let mut n = 0;
            if how == How::Lazy {
                loop {
                    if n >= min as usize && then(self, at + n) {
                        return true;
                    }
                    if !fits(self, n) {
                        return false;
                    }
                    n += 1;
                }
            }
            while fits(self, n) {
                n += 1;
            }
            if how == How::Whole {
                return n >= min as usize && then(self, at + n);
            }
            return (min as usize..=n).rev().any(|n| then(self, at + n));
        }
        if how == How::Whole {
            let mut end = None;
            self.more(of, min, max, How::Greedy, at, 0, &mut |_, e| {
                end = Some(e);
                true
            });
            return end.is_some_and(|e| then(self, e));
        }
        self.more(of, min, max, how, at, 0, then)
    }

    fn more(&mut self, of: &Node, min: u32, max: u32, how: How, at: usize, done: u32, then: Then) -> bool {
        if how == How::Lazy && done >= min && then(self, at) {
            return true;
        }
        // (A round that takes nothing is not tried twice.)
        if done < max && self.goes(of, at, &mut |m, end| (end > at || done < min) && m.more(of, min, max, how, end, done + 1, then)) {
            return true;
        }
        how != How::Lazy && done >= min && then(self, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_java_finds() {
        let yes = [
            ("recipe/.*", "recipe/stick.json"),
            ("recipe/decorated_pot.json", "recipe/decorated_pot.json"),
            ("pot", "recipe/decorated_pot.json"),
            ("", "anything"),
            (".*cut_copper_stairs_from_(waxed_)?(exposed_copper|copper_block)_stonecutting.*", "recipe/waxed_cut_copper_stairs_from_waxed_copper_block_stonecutting.json"),
            ("^recipe/(?!stick).+\\.json$", "recipe/stone.json"),
            ("^(?:a|ab)(c|bcd)(d*)$", "abcd"),
            ("(a+)+$", "aaaa"),
            ("[a-c&&[^b]]x", "bcx"),
            ("[^/]+/[\\w.-]+", "loot_table/x-1.json"),
            ("\\d{2,3}$", "a1234"),
            ("(\\w)\\1", "book"),
            ("(?<two>oo)k", "book"),
            ("(?i)STICK", "recipe/stick"),
            ("(?<=recipe/)s", "recipe/stick"),
            ("(?<!recipe/)s", "recipe/sticks"),
            ("\\Qa.b\\E+c", "a.bbc"),
            ("a*?b", "aab"),
            ("\\bstick\\b", "recipe/stick.json"),
            ("[]a]", "]"),
            ("(?:)*x", "x"),
            ("x{0}y", "y"),
            ("(a|b)*?c", "abac"),
            ("(?>a|ab)c|abd", "abd"),
            ("^recipe/\\p{Lower}+\\.", "recipe/stick.json"),
            ("(?x) ^ recipe / # the folder\n st + (?-x:i)ck", "recipe/stick.json"),
            ("^\\pL+/[\\p{IsLatin}\\p{Punct}]+$", "recipe/iron_ingot.json"),
            ("(?i)^\\p{Lu}\\P{Upper}/$", "a1/"),
            ("\\p{gc=Nd}\\h\\p{script=latin}", "1 b"),
        ];
        for (p, text) in yes {
            assert!(Pattern::new(p).unwrap_or_else(|e| panic!("{p}: {e}")).find(text), "{p} in {text}");
        }
        let no = [
            ("recipe/.*", "loot_table/recipe.json"),
            ("^recipe/(?!stick).+\\.json$", "recipe/stick.json"),
            ("a.b", "a\nb"),
            ("a++a", "aaaa"),
            ("(?>a|ab)c", "abc"),
            ("^tick", "stick"),
            ("[a-c&&[^b]]x", "bx"),
            ("\\Bstick", "recipe/stick"),
            ("Stick", "stick"),
            ("(?:ab)++abc", "ababc"),
            ("^(\\w+)/\\1$", "recipe/recipes"),
            ("(?i)\\P{Lower}", "Ab"),
            ("[^\\p{Alnum}/.]", "recipe/stick.json"),
        ];
        for (p, text) in no {
            assert!(!Pattern::new(p).unwrap_or_else(|e| panic!("{p}: {e}")).find(text), "{p} in {text}");
        }
        for bad in ["(", "a)", "[a", "*a", "a{", "a{x}", "a{3,2}", "[z-a]", "\\", "\\y", "(?x", "(?q)a", "\\xg0", "a{1", "\\p{lower}", "\\p{Lower", "\\p{^L}", "\\p{isLatin}"] {
            assert!(Pattern::new(bad).is_err(), "{bad}");
        }
    }

    /// One that would take Java longer than the world lasts comes to an end.
    #[test]
    fn hopeless_ones_end() {
        assert!(!Pattern::new("^(a|a)*$").unwrap().find(&format!("{}b", "a".repeat(200))));
    }
}
