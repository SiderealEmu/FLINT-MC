//! Brigadier's parser (`CommandDispatcher.parseNodes`): walks the command tree trying each
//! child the source may use, keeps the best parse, and follows redirects (`execute ... run`,
//! `tp` -> `teleport`) into a chain of stages.

use super::args::{self, Arg, ParseCtx};
use super::reader::{CResult, CmdError, Reader, t};
use super::tree::{Kind, Node, Parser, ROOT, Tree};
use rustc_hash::{FxHashMap, FxHasher};
use smallvec::{SmallVec, smallvec};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// One Brigadier context, read: the arguments among its nodes, and what it is to the runner of
/// commands. Nothing in it says where in the input it stood, so that all lines of a function
/// that have a part in common can share it.
#[derive(Clone, Debug, Default)]
pub struct Stage {
    /// The node parsing started from (the tree root, or a redirect target).
    pub root: u32,
    pub args: Box<[(&'static str, Arg)]>,
    /// The names of the nodes in order (literals and argument names alike), starting with the
    /// command's own also when the stage began at a redirect (`/xp add` gives `experience`,
    /// `add`...).
    pub words: Box<[&'static str]>,
    /// What it is to the runner of commands, when another stage follows.
    pub step: Step,
    /// `function`, `return` or `debug function`: what queues commands or ends a function.
    pub custom: Option<Custom>,
    /// One of vanilla's fork nodes (as, at, positioned as, rotated as, facing entity, on, and
    /// conditions before the end): from there on, a failing branch is silent, even when only
    /// one source is left.
    pub fork: bool,
    /// A plugin's command: what it is run by.
    pub own: Option<Arc<Typed>>,
}

/// A plugin's command as it was typed.
#[derive(Debug)]
pub struct Typed {
    /// All of it, from the command's name on.
    pub text: Box<str>,
    /// What each of the stage's `words` was read as (None: that word itself).
    pub kinds: Box<[Option<Parser>]>,
}

/// A command that the runner of commands does itself (`CustomCommandExecutor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Custom {
    Function,
    /// `return <value>`, or `return fail`.
    Return(Option<i32>),
    /// `debug function`.
    Debug,
}

/// What a stage before the last is to the runner of commands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// Nothing of its own: `run`, or another name for a command.
    #[default]
    Pass,
    /// `return run`.
    Return,
    /// `if function`, which runs commands itself.
    Functions,
    /// One that counts as a command run and is held to `max_command_forks`.
    Modifier,
}

impl Stage {
    /// The command this stage belongs to (`teleport` for `tp`, `execute` for its parts).
    #[inline]
    pub fn command(&self) -> &'static str {
        self.words.first().copied().unwrap_or("")
    }
    /// Notes what the stage is to the runner.
    fn settle(&mut self) {
        self.step = match self.command() {
            "execute" => Step::Modifier,
            "return" => Step::Return,
            _ => Step::Pass,
        };
        self.custom = match self.command() {
            "function" => Some(Custom::Function),
            "return" => Some(Custom::Return(match self.arg("value") {
                Some(Arg::Int(n)) => Some(*n),
                _ => None,
            })),
            "debug" if self.has("function") => Some(Custom::Debug),
            _ => None,
        };
        if self.step != Step::Modifier {
            return;
        }
        let p = &self.words[1..];
        (self.step, self.fork) = match (p.first().copied().unwrap_or("run"), p.get(1).copied()) {
            ("run", _) => (Step::Pass, false),
            ("if" | "unless", Some("function")) => (Step::Functions, true),
            ("as" | "at" | "on" | "if" | "unless", _) | ("positioned" | "rotated", Some("as")) | ("facing", Some("entity")) => (Step::Modifier, true),
            _ => (Step::Modifier, false),
        };
    }
    /// `execute if` or `execute unless`.
    #[inline]
    pub fn is_condition(&self) -> bool {
        self.step == Step::Modifier && self.words.get(1).is_some_and(|w| matches!(*w, "if" | "unless"))
    }
    /// Whether a literal or argument with this name was parsed.
    pub fn has(&self, name: &str) -> bool {
        self.words[(self.root != ROOT) as usize..].contains(&name)
    }
    /// The argument with this name.
    #[inline]
    pub fn arg(&self, name: &str) -> Option<&Arg> {
        self.args.iter().find(|(n, _)| *n == name).map(|(_, a)| a)
    }
}

/// A stage while it is read.
#[derive(Clone, Default)]
struct Draft {
    root: u32,
    nodes: SmallVec<[u32; 8]>,
    args: Vec<(&'static str, Arg)>,
    /// Character range of the stage in the input.
    start: usize,
    end: usize,
    /// Where the last node begins.
    last_start: usize,
    /// The last node runs a command.
    executable: bool,
    /// The message argument and where its text starts (it runs to the end of the input).
    message: Option<(u32, usize)>,
}

impl Draft {
    /// `input`: all that was read.
    fn done(self, tree: &Tree, input: &Reader) -> Stage {
        let start = Some(self.root).filter(|&r| r != ROOT);
        let words = start.iter().chain(&self.nodes).map(|&n| tree.node(n).name).collect();
        let mut stage = Stage { root: self.root, args: self.args.into(), words, ..Default::default() };
        if self.root == ROOT && self.nodes.first().is_some_and(|&n| tree.node(n).of_plugin()) {
            let kinds = self.nodes.iter().map(|&n| if let Kind::Argument(p) = &tree.node(n).kind { Some(p.clone()) } else { None });
            stage.own = Some(Arc::new(Typed { text: input.slice(self.start, self.end).into(), kinds: kinds.collect() }));
        } else {
            stage.settle();
        }
        stage
    }
}

#[derive(Clone, Default)]
struct Ctx {
    stage: Draft,
    child: Option<Box<Ctx>>,
}

impl Ctx {
    /// Where reading starts.
    fn root() -> Ctx {
        Ctx { stage: Draft { root: ROOT, ..Default::default() }, child: None }
    }
}

struct Outcome {
    ctx: Ctx,
    /// How far it could be read.
    pos: usize,
    errors: Vec<(u32, CmdError)>,
}

/// The children worth trying: a literal matching the next word, else every argument child.
fn relevant(tree: &Tree, node: u32, r: &mut Reader, pctx: &ParseCtx) -> SmallVec<[u32; 4]> {
    if tree.has_literals(node) {
        // (No literal has a letter beyond ASCII.)
        let word: Option<SmallVec<[u8; 32]>> = r.s[r.pos..].iter().take_while(|&&c| c != ' ').map(|&c| c.is_ascii().then_some(c as u8)).collect();
        let word = word.as_deref().and_then(|w| std::str::from_utf8(w).ok());
        if let Some(l) = word.and_then(|w| tree.literal_child(node, w)) {
            return smallvec![l];
        }
        if node == ROOT && pctx.games_own() {
            let game = "minecraft:";
            if let Some(l) = word.and_then(|w| tree.games_own(w.strip_prefix(game)?)) {
                r.pos += game.len();
                return smallvec![l];
            }
        }
    }
    tree.arg_children(node).into()
}

/// Reads one node: its argument, if it is one.
fn parse_one(tree: &Tree, child: u32, r: &mut Reader, pctx: &ParseCtx) -> CResult<Option<Arg>> {
    let n = tree.node(child);
    match &n.kind {
        Kind::Literal => {
            let rest = &r.s[r.pos..];
            let len = n.name.chars().count();
            let ok = rest.len() >= len && n.name.chars().eq(rest[..len].iter().copied()) && rest.get(len).is_none_or(|&c| c == ' ');
            if !ok {
                return Err(CmdError::tr("argument.literal.incorrect", vec![t(&n.name)]).at(r));
            }
            r.pos += len;
            Ok(None)
        }
        Kind::Argument(p) => args::parse(p, r, pctx).map(Some),
        Kind::Root => Ok(None),
    }
}

impl Draft {
    /// Adds the node read from `start` to `end`.
    fn add(&mut self, tree: &Tree, node: u32, arg: Option<Arg>, start: usize, end: usize) {
        if let Some(a) = arg {
            if matches!(a, Arg::Message(_)) {
                self.message = Some((node, start));
            }
            // (Most have one or two.)
            self.args.reserve_exact(1);
            self.args.push((tree.node(node).name, a));
        }
        if self.nodes.is_empty() {
            self.start = start;
        }
        self.nodes.push(node);
        self.last_start = start;
        self.end = end;
    }
}

/// Reads one node and sees that it ends where a word ends.
fn parse_word(tree: &Tree, child: u32, r: &mut Reader, pctx: &ParseCtx) -> CResult<Option<Arg>> {
    let arg = parse_one(tree, child, r, pctx)?;
    if r.can_read() && r.peek() != ' ' {
        return Err(CmdError::key("command.expected.separator").at(r));
    }
    Ok(arg)
}

/// Whether more follows what was read of this node; the reader then stands at it.
fn goes_on(cn: &Node, r: &mut Reader) -> bool {
    let more = r.can_read_n(if cn.redirect.is_none() { 2 } else { 1 });
    if more {
        r.skip();
    }
    more
}

/// The most parts a command may have. Each is read inside the one before it, so without an end
/// a line of some thousands would run out of stack and end the server. (Vanilla's server comes to
/// that end after 1,200 to 1,500: it leaves out such a function, and dies of such a command block.)
const MOST_PARTS: u16 = 1500;

/// What follows a node that leads to another part of the tree.
fn parse_redirect(tree: &Tree, target: u32, r: &mut Reader, mut ctx: Ctx, pctx: &ParseCtx) -> Outcome {
    r.parts += 1;
    if r.parts > MOST_PARTS {
        let e = CmdError::new(crate::text::Text::plain(format!("A command cannot have more than {MOST_PARTS} parts"))).at(r);
        return Outcome { ctx, pos: r.pos, errors: vec![(target, e)] };
    }
    let child = Ctx { stage: Draft { root: target, start: r.pos, end: r.pos, ..Default::default() }, child: None };
    let sub = parse_nodes(tree, target, r, child, pctx);
    ctx.child = Some(Box::new(sub.ctx));
    Outcome { ctx, pos: sub.pos, errors: sub.errors }
}

fn parse_nodes(tree: &Tree, mut node: u32, r: &mut Reader, mut so_far: Ctx, pctx: &ParseCtx) -> Outcome {
    // Nearly everywhere only one node can follow: no way back is kept, and nothing copied.
    let children = loop {
        let children = relevant(tree, node, r, pctx);
        let [child] = children[..] else { break children };
        let (cn, start) = (tree.node(child), r.pos);
        if cn.level > pctx.level {
            return Outcome { ctx: so_far, pos: start, errors: Vec::new() };
        }
        let arg = match parse_word(tree, child, r, pctx) {
            Ok(a) => a,
            Err(e) => return Outcome { ctx: so_far, pos: start, errors: vec![(child, e)] },
        };
        so_far.stage.add(tree, child, arg, start, r.pos);
        so_far.stage.executable = cn.executable;
        if !goes_on(cn, r) {
            return Outcome { ctx: so_far, pos: r.pos, errors: Vec::new() };
        }
        if let Some(target) = cn.redirect {
            return parse_redirect(tree, target, r, so_far, pctx);
        }
        node = child;
    };
    let (start, end) = (r.pos, r.s.len());
    let mut errors = Vec::new();
    let mut potentials: SmallVec<[Outcome; 1]> = SmallVec::new();
    for (i, &child) in children.iter().enumerate() {
        let cn = tree.node(child);
        if cn.level > pctx.level {
            continue;
        }
        r.pos = start;
        let arg = match parse_word(tree, child, r, pctx) {
            Ok(a) => a,
            Err(e) => {
                errors.push((child, e));
                continue;
            }
        };
        // From here on there is an outcome: the last child has no need for a copy.
        let mut ctx = if i + 1 == children.len() { std::mem::take(&mut so_far) } else { so_far.clone() };
        ctx.stage.add(tree, child, arg, start, r.pos);
        ctx.stage.executable = cn.executable;
        potentials.push(if !goes_on(cn, r) {
            Outcome { ctx, pos: r.pos, errors: Vec::new() }
        } else if let Some(target) = cn.redirect {
            return parse_redirect(tree, target, r, ctx, pctx);
        } else {
            parse_nodes(tree, child, r, ctx, pctx)
        });
    }
    if !potentials.is_empty() {
        // Brigadier's order: fully consumed input first, then parses without errors.
        potentials.sort_by_key(|o| (o.pos < end, !o.errors.is_empty()));
        return potentials.swap_remove(0);
    }
    Outcome { ctx: so_far, pos: start, errors }
}

/// Parse a command line (without the leading `/`) into its stages: the `execute` parts that
/// lead to the command, then the command itself.
pub fn parse(tree: &Tree, input: &str, pctx: &ParseCtx) -> CResult<Vec<Stage>> {
    parse_parts(tree, input, pctx).map(|all| all.into_iter().map(|p| p.stage).collect())
}

/// A stage and the characters of the input that it was read from.
pub struct Part {
    pub stage: Stage,
    pub start: usize,
    pub end: usize,
}

/// `parse`, with where each stage stands.
pub fn parse_parts(tree: &Tree, input: &str, pctx: &ParseCtx) -> CResult<Vec<Part>> {
    let mut r = Reader::new(input);
    let out = parse_nodes(tree, ROOT, &mut r, Ctx::root(), pctx);
    r.pos = out.pos;
    if r.can_read() {
        if out.errors.len() == 1 {
            return Err(out.errors.into_iter().next().unwrap().1);
        }
        let key = if out.ctx.stage.nodes.is_empty() { "command.unknown.command" } else { "command.unknown.argument" };
        return Err(CmdError::key(key).at(&r));
    }
    let (mut parts, mut executable) = (Vec::new(), false);
    let mut cur = Some(Box::new(out.ctx));
    while let Some(c) = cur {
        (executable, cur) = (c.stage.executable, c.child);
        parts.push(Part { start: c.stage.start, end: c.stage.end, stage: c.stage.done(tree, &r) });
    }
    if !executable {
        return Err(CmdError::key("command.unknown.command").at(&r));
    }
    Ok(parts)
}

/// Stages that were read already, by their text: the lines of data packs are made of the same
/// parts over and over.
#[derive(Default)]
pub struct Pool {
    known: FxHashMap<u64, SmallVec<[(Arc<str>, std::ops::Range<u32>, Arc<Stage>); 1]>>,
}

impl Pool {
    /// The stages of a line, each the same as that of a line before where the text is the same.
    pub fn share(&mut self, line: &Arc<str>, parts: Vec<Part>) -> Arc<[Arc<Stage>]> {
        share(line, parts, |hash, at, stage| self.one(line, hash, at, stage).unwrap_or_else(|s| s.0))
    }

    /// Err: it was known (and the one that was given comes back too).
    fn one(&mut self, line: &Arc<str>, hash: u64, at: std::ops::Range<usize>, stage: Stage) -> Result<Arc<Stage>, (Arc<Stage>, Stage)> {
        let alike = self.known.entry(hash).or_default();
        // (`tp @s` at the end of a line and before a place are different nodes.)
        if let Some((.., s)) = alike.iter().find(|(l, was, s)| l[was.start as usize..was.end as usize] == line[at.clone()] && s.root == stage.root && s.words == stage.words) {
            return Err((s.clone(), stage));
        }
        let stage = Arc::new(stage);
        alike.push((line.clone(), at.start as u32..at.end as u32, stage.clone()));
        Ok(stage)
    }
}

/// `known` for each part of a line: a hash of what it is, where it stands (in bytes) and its stage.
fn share(line: &Arc<str>, parts: Vec<Part>, mut known: impl FnMut(u64, std::ops::Range<usize>, Stage) -> Arc<Stage>) -> Arc<[Arc<Stage>]> {
    // (Places in the text are counted in characters.)
    let ascii = line.is_ascii();
    let byte = |at: usize| if ascii { at } else { line.char_indices().nth(at).map_or(line.len(), |(i, _)| i) };
    let parts = parts.into_iter().map(|Part { stage, start, end }| {
        let at = byte(start)..byte(end);
        let mut h = FxHasher::default();
        (stage.root, &line[at.clone()]).hash(&mut h);
        known(h.finish(), at, stage)
    });
    parts.collect()
}

/// A pool for lines that are read by many threads at a time.
#[derive(Default)]
pub struct SharedPool {
    parts: [parking_lot::Mutex<Pool>; 32],
}

impl SharedPool {
    pub fn share(&self, line: &Arc<str>, parts: Vec<Part>) -> Arc<[Arc<Stage>]> {
        share(line, parts, |hash, at, stage| {
            let known = self.parts[(hash >> 32) as usize % self.parts.len()].lock().one(line, hash, at, stage);
            // (One that is not needed is taken apart when the lock is free again.)
            known.unwrap_or_else(|s| s.0)
        })
    }
}

/// The first stage's nodes as far as the input parses (for `/help <command>`): empty when
/// not even the command name parses.
pub fn parse_prefix(tree: &Tree, input: &str, pctx: &ParseCtx) -> Vec<u32> {
    parse_nodes(tree, ROOT, &mut Reader::new(input), Ctx::root(), pctx).ctx.stage.nodes.into_vec()
}

/// Where a command that is still being typed goes on (Brigadier's `findSuggestionContext` at the
/// end of the input): one of `parent`'s children, from the character `start` on.
pub struct Spot {
    /// What was read before it since the last redirect, and where that begins.
    pub stage: Stage,
    pub from: usize,
    pub parent: u32,
    pub start: usize,
}

pub fn spot(tree: &Tree, input: &str, pctx: &ParseCtx) -> Spot {
    let mut r = Reader::new(input);
    let end = r.s.len();
    let mut ctx = parse_nodes(tree, ROOT, &mut r, Ctx::root(), pctx).ctx;
    while ctx.stage.end < end
        && let Some(child) = ctx.child.take()
    {
        ctx = *child;
    }
    let stage = ctx.stage;
    let (parent, start) = match stage.nodes[..] {
        [] => (stage.root, stage.start),
        // Read to its end already: something else could still stand in its place.
        [.., before, _] if stage.end >= end => (before, stage.last_start),
        [_] if stage.end >= end => (stage.root, stage.last_start),
        [.., last] => (last, stage.end + 1),
    };
    Spot { from: stage.start, stage: stage.done(tree, &r), parent, start }
}

/// `SignableCommand.of`: the arguments a Java client signs when it sends this command (the
/// messages of /say, /msg and the like), by name, with their text. What `execute ... run`
/// leads to is not signed.
pub fn signables(tree: &Tree, input: &str, pctx: &ParseCtx) -> Vec<(Box<str>, String)> {
    let mut r = Reader::new(input);
    let ctx = parse_nodes(tree, ROOT, &mut r, Ctx::root(), pctx).ctx;
    let mut out = Vec::new();
    let mut cur = Some(&ctx);
    while let Some(c) = cur {
        if let Some((node, at)) = c.stage.message {
            out.push((tree.node(node).name.into(), r.slice(at, r.s.len())));
        }
        cur = c.child.as_deref().filter(|c| c.stage.root != ROOT);
    }
    out
}

fn usage_text(tree: &Tree, n: u32) -> String {
    let node = tree.node(n);
    match node.kind {
        Kind::Literal => node.name.to_string(),
        _ => format!("<{}>", node.name),
    }
}

/// Brigadier's `getSmartUsage`: one usage line per child of `node` the level may use.
pub fn smart_usage(tree: &Tree, node: u32, level: u8) -> Vec<String> {
    let optional = tree.node(node).executable;
    tree.node(node).children.iter().filter_map(|&c| usage_of(tree, c, level, optional, false)).collect()
}

fn usage_of(tree: &Tree, n: u32, level: u8, optional: bool, deep: bool) -> Option<String> {
    let node = tree.node(n);
    if node.level > level || node.hidden {
        return None;
    }
    let me = if optional { format!("[{}]", usage_text(tree, n)) } else { usage_text(tree, n) };
    let child_optional = node.executable;
    let (open, close) = if child_optional { ("[", "]") } else { ("(", ")") };
    if !deep {
        if let Some(r) = node.redirect {
            return Some(if r == ROOT { format!("{me} ...") } else { format!("{me} -> {}", usage_text(tree, r)) });
        }
        let children: Vec<u32> = node.children.iter().copied().filter(|&c| tree.node(c).level <= level).collect();
        if children.len() == 1 {
            if let Some(u) = usage_of(tree, children[0], level, child_optional, child_optional) {
                return Some(format!("{me} {u}"));
            }
        } else if children.len() > 1 {
            let mut seen: Vec<String> = Vec::new();
            for &c in &children {
                if let Some(u) = usage_of(tree, c, level, child_optional, true) {
                    if !seen.contains(&u) {
                        seen.push(u);
                    }
                }
            }
            if seen.len() == 1 {
                let u = &seen[0];
                return Some(format!("{me} {}", if child_optional { format!("[{u}]") } else { u.clone() }));
            } else if seen.len() > 1 {
                let alts: Vec<String> = children.iter().map(|&c| usage_text(tree, c)).collect();
                return Some(format!("{me} {open}{}{close}", alts.join("|")));
            }
        }
    }
    Some(me)
}

/// The two lines vanilla shows for a command error: the message, and the input around
/// the error with `<--[HERE]` (when the error has a position).
pub fn error_lines(e: &CmdError, line: &str) -> Vec<crate::text::Text> {
    use crate::text::Text;
    // Both lines go out through `sendFailure`, which colours them red.
    let mut out = vec![e.msg()];
    if let Some(chars) = &e.input {
        let cursor = e.cursor.min(chars.len());
        let mut ctx = Text::empty().color("gray").suggest(&format!("/{line}"));
        if cursor > 10 {
            ctx = ctx.append(Text::plain("..."));
        }
        // `MutableComponent.append(String)` adds nothing for an empty string.
        if cursor > 0 {
            ctx = ctx.append(Text::plain(chars[cursor.saturating_sub(10)..cursor].iter().collect::<String>()));
        }
        if cursor < chars.len() {
            ctx = ctx.append(Text::plain(chars[cursor..].iter().collect::<String>()).color("red").underlined());
        }
        ctx = ctx.append(Text::key("command.context.here").color("red").italic());
        out.push(ctx);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::tree::tree;
    fn p(s: &str, level: u8) -> CResult<Vec<Stage>> {
        parse(tree(), s, &ParseCtx::new(level))
    }
    /// What a client signs of a command: its message arguments, not those behind `execute run`.
    #[test]
    fn finds_signable_arguments() {
        let of = |s: &str| {
            let v = signables(tree(), s, &ParseCtx::new(4));
            v.into_iter().map(|(n, t)| format!("{n}={t}")).collect::<Vec<_>>()
        };
        assert_eq!(of("say hello  there"), ["message=hello  there"]);
        assert_eq!(of("me waves"), ["action=waves"]);
        assert_eq!(of("w @a[name=x] hi @p"), ["message=hi @p"]);
        assert_eq!(of("teammsg hi"), ["message=hi"]);
        assert_eq!(of("execute as @a run say hi"), Vec::<String>::new());
        assert_eq!(of("give @s diamond"), Vec::<String>::new());
        assert_eq!(of("say"), Vec::<String>::new());
    }
    /// A line of thousands of parts is refused, and does not run out of stack: neither on the
    /// game's own thread nor on those that help it read functions.
    #[test]
    fn no_end_of_parts() {
        let check = || {
            let line = |n: usize| format!("{}seed", "execute run ".repeat(n));
            assert_eq!(p(&line(MOST_PARTS as usize), 4).unwrap().len(), MOST_PARTS as usize + 1);
            assert_eq!(p(&format!("execute {}run seed", "as @s ".repeat(MOST_PARTS as usize - 1)), 4).err().map(|e| e.msg().to_plain()), None);
            for l in [line(MOST_PARTS as usize + 1), line(100_000), format!("execute {}run seed", "if entity @s ".repeat(50_000))] {
                let e = p(&l, 4).err().unwrap().msg().to_plain();
                assert!(e.starts_with("A command cannot have more than"), "{e}");
            }
        };
        std::thread::Builder::new().stack_size(8 << 20).spawn(check).unwrap().join().unwrap();
    }
    #[test]
    fn dispatches() {
        let t = tree();
        let st = p("gamemode creative @a", 4).unwrap();
        assert_eq!(st.len(), 1);
        assert_eq!(st[0].command(), "gamemode");
        assert_eq!(st[0].words[..], ["gamemode", "gamemode", "target"]);
        let st = p("tp @s 1 2 3", 4).unwrap();
        assert_eq!(st.len(), 2);
        assert_eq!(st[1].command(), "teleport");
        assert_eq!(st[1].words[..], ["teleport", "targets", "location"]);
        let st = p("execute as @a at @s run say hi", 4).unwrap();
        assert_eq!(st.len(), 4);
        assert_eq!(st[3].command(), "say");
        assert_eq!(st[1].words[..], ["execute", "at", "targets"]);
        // Errors.
        let e = p("gamemode", 4).unwrap_err();
        assert_eq!(e.msg(), crate::text::Text::key("command.unknown.command"));
        let e = p("nosuch", 4).unwrap_err();
        assert_eq!(e.msg(), crate::text::Text::key("command.unknown.command"));
        assert_eq!(e.cursor, 0);
        let e = p("gamemode bogus", 4).unwrap_err();
        assert_eq!(e.msg(), crate::text::Text::tr("argument.gamemode.invalid", vec![crate::text::Text::plain("bogus")]));
        assert_eq!(e.cursor, 14);
        // Permission: a level-0 player cannot see gamemode at all.
        assert!(p("gamemode creative", 0).is_err());
        assert!(p("list", 0).is_ok());
        let st = p("give @s diamond 5", 2).unwrap();
        assert_eq!(st[0].arg("count"), Some(&Arg::Int(5)));
        // 26.x: `time set day` names a time marker; numbers parse as a time.
        let st = p("time set day", 2).unwrap();
        assert_eq!(st[0].words[..], ["time", "set", "timemarker"]);
        let st = p("time set 1000", 2).unwrap();
        assert_eq!(st[0].words[..], ["time", "set", "time"]);
    }
    #[test]
    fn usage_matches_vanilla_help() {
        let t = tree();
        let lines = smart_usage(t, ROOT, 4);
        // Lines from vanilla 26.4.1's console `/help`.
        for want in [
            "advancement (grant|revoke)",
            "execute (run|if|unless|as|at|store|positioned|rotated|facing|align|anchored|in|summon|on)",
            "clear [<targets>]",
            "difficulty [peaceful|easy|normal|hard]",
            "xp -> experience",
            "fill <from> <to> <block> [outline|hollow|destroy|strict|replace|keep]",
            "function <name> [<arguments>|with]",
            "playsound <sound> [master|music|record|weather|block|hostile|neutral|player|ambient|voice|ui]",
            "return (<value>|fail|run)",
            "teleport (<location>|<destination>|<targets>)",
            "whitelist (on|off|list|add|remove|reload)",
            "save-all [flush]",
            "trigger <objective> [add|set]",
        ] {
            assert!(lines.iter().any(|l| l == want), "missing {want}");
        }
        assert_eq!(lines.len(), 92);
        let ex = t.literal_child(ROOT, "execute").unwrap();
        let lines = smart_usage(t, ex, 4);
        assert_eq!(lines[0], "run ...");
        assert_eq!(lines[3], "as <targets> -> execute");
        // Level 0 sees only its own commands.
        assert_eq!(smart_usage(t, ROOT, 0).len(), 10);
    }
}
