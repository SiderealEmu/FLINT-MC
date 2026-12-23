//! Brigadier's parser (`CommandDispatcher.parseNodes`): walks the command tree trying each
//! child the source may use, keeps the best parse, and follows redirects (`execute ... run`,
//! `tp` -> `teleport`) into a chain of stages.

use super::args::{self, Arg, ParseCtx};
use super::reader::{CResult, CmdError, Reader, t};
use super::tree::{Kind, ROOT, Tree};

/// One Brigadier context: the nodes parsed from `root`, and the arguments among them.
#[derive(Clone, Debug, Default)]
pub struct Stage {
    /// The node parsing started from (the tree root, or a redirect target).
    pub root: u32,
    pub nodes: Vec<u32>,
    pub args: Vec<(u32, Arg)>,
    /// Character range of the stage in the input.
    pub start: usize,
    pub end: usize,
    /// Where the last node begins.
    pub last_start: usize,
    /// The last node runs a command.
    pub executable: bool,
    /// The message argument and where its text starts (it runs to the end of the input).
    pub message: Option<(u32, usize)>,
    /// What it is to the runner of commands, when another stage follows.
    pub step: Step,
    /// One of vanilla's fork nodes (as, at, positioned as, rotated as, facing entity, on, and
    /// conditions before the end): from there on, a failing branch is silent, even when only
    /// one source is left.
    pub fork: bool,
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

/// The names of a stage's nodes. (They are few, and asked for each time a command runs.)
#[derive(Clone, Copy)]
pub struct Path<'t> {
    names: [&'t str; Path::MOST],
    from: u8,
    to: u8,
}

impl<'t> Path<'t> {
    /// More than the longest command has (checked by a test).
    pub const MOST: usize = 24;

    fn push(&mut self, name: &'t str) {
        if let Some(n) = self.names.get_mut(self.to as usize) {
            *n = name;
            self.to += 1;
        }
    }
    /// Without the first.
    pub fn rest(mut self) -> Path<'t> {
        self.from = (self.from + 1).min(self.to);
        self
    }
}

impl<'t> std::ops::Deref for Path<'t> {
    type Target = [&'t str];
    fn deref(&self) -> &[&'t str] {
        &self.names[self.from as usize..self.to as usize]
    }
}

impl Stage {
    /// The command this stage belongs to (`teleport` for `tp`, `execute` for its parts).
    pub fn command<'t>(&self, tree: &'t Tree) -> &'t str {
        let first = if self.root == ROOT { self.nodes.first().copied().unwrap_or(ROOT) } else { self.root };
        &tree.node(first).name
    }
    /// Names of the nodes, in order (literals and argument names alike).
    pub fn path<'t>(&self, tree: &'t Tree) -> Path<'t> {
        let mut p = Path { names: [""; Path::MOST], from: 0, to: 0 };
        self.nodes.iter().for_each(|&n| p.push(&tree.node(n).name));
        p
    }
    /// The same, starting with the command's own name also when the stage began at a redirect
    /// (`/xp add` gives `experience`, `add`...).
    pub fn full_path<'t>(&self, tree: &'t Tree) -> Path<'t> {
        let mut p = Path { names: [""; Path::MOST], from: 0, to: 0 };
        if self.root != ROOT {
            p.push(&tree.node(self.root).name);
        }
        self.nodes.iter().for_each(|&n| p.push(&tree.node(n).name));
        p
    }
    /// Notes what the stage is to the runner.
    fn settle(&mut self, tree: &Tree) {
        self.step = match self.command(tree) {
            "execute" => Step::Modifier,
            "return" => Step::Return,
            _ => Step::Pass,
        };
        if self.step != Step::Modifier {
            return;
        }
        let p = self.full_path(tree).rest();
        (self.step, self.fork) = match (p.first().copied().unwrap_or("run"), p.get(1).copied()) {
            ("run", _) => (Step::Pass, false),
            ("if" | "unless", Some("function")) => (Step::Functions, true),
            ("as" | "at" | "on" | "if" | "unless", _) | ("positioned" | "rotated", Some("as")) | ("facing", Some("entity")) => (Step::Modifier, true),
            _ => (Step::Modifier, false),
        };
    }
    /// Whether a literal or argument with this name was parsed.
    pub fn has(&self, tree: &Tree, name: &str) -> bool {
        self.nodes.iter().any(|&n| &*tree.node(n).name == name)
    }
    /// The argument with this name.
    pub fn arg(&self, tree: &Tree, name: &str) -> Option<&Arg> {
        self.args.iter().find(|(n, _)| &*tree.node(*n).name == name).map(|(_, a)| a)
    }
    /// The last node parsed.
    pub fn last(&self) -> u32 {
        self.nodes.last().copied().unwrap_or(self.root)
    }
}

#[derive(Clone, Debug)]
struct Ctx {
    stage: Stage,
    child: Option<Box<Ctx>>,
}

struct Outcome {
    ctx: Ctx,
    reader: Reader,
    errors: Vec<(u32, CmdError)>,
}

/// The children worth trying: a literal matching the next word, else every argument child.
fn relevant(tree: &Tree, node: u32, r: &Reader) -> Vec<u32> {
    if tree.has_literals(node) {
        let mut end = r.pos;
        while end < r.s.len() && r.s[end] != ' ' {
            end += 1;
        }
        let word = r.slice(r.pos, end);
        if let Some(l) = tree.literal_child(node, &word) {
            return vec![l];
        }
    }
    tree.arg_children(node).to_vec()
}

fn parse_one(tree: &Tree, child: u32, r: &mut Reader, st: &mut Stage, pctx: &ParseCtx) -> CResult<()> {
    let n = tree.node(child);
    let start = r.pos;
    match &n.kind {
        Kind::Literal => {
            let lit: Vec<char> = n.name.chars().collect();
            let ok = r.s.len() >= start + lit.len() && r.s[start..start + lit.len()] == lit[..] && (start + lit.len() == r.s.len() || r.s[start + lit.len()] == ' ');
            if !ok {
                return Err(CmdError::tr("argument.literal.incorrect", vec![t(&n.name)]).at(r));
            }
            r.pos = start + lit.len();
        }
        Kind::Argument(p) => {
            let a = args::parse(p, r, pctx)?;
            if matches!(a, Arg::Message(_)) {
                st.message = Some((child, start));
            }
            st.args.push((child, a));
        }
        Kind::Root => {}
    }
    if st.nodes.is_empty() {
        st.start = start;
    }
    st.nodes.push(child);
    st.last_start = start;
    st.end = r.pos;
    Ok(())
}

fn parse_nodes(tree: &Tree, node: u32, reader: &Reader, so_far: Ctx, pctx: &ParseCtx) -> Outcome {
    let mut errors = Vec::new();
    let mut potentials: Vec<Outcome> = Vec::new();
    for child in relevant(tree, node, reader) {
        let cn = tree.node(child);
        if cn.level > pctx.level {
            continue;
        }
        let mut ctx = so_far.clone();
        let mut r = reader.clone();
        if let Err(e) = parse_one(tree, child, &mut r, &mut ctx.stage, pctx) {
            errors.push((child, e));
            continue;
        }
        if r.can_read() && r.peek() != ' ' {
            errors.push((child, CmdError::key("command.expected.separator").at(&r)));
            continue;
        }
        ctx.stage.executable = cn.executable;
        let need = if cn.redirect.is_none() { 2 } else { 1 };
        if r.can_read_n(need) {
            r.skip();
            if let Some(target) = cn.redirect {
                let child_ctx = Ctx { stage: Stage { root: target, start: r.pos, end: r.pos, ..Default::default() }, child: None };
                let sub = parse_nodes(tree, target, &r, child_ctx, pctx);
                ctx.child = Some(Box::new(sub.ctx));
                return Outcome { ctx, reader: sub.reader, errors: sub.errors };
            }
            potentials.push(parse_nodes(tree, child, &r, ctx, pctx));
        } else {
            potentials.push(Outcome { ctx, reader: r, errors: Vec::new() });
        }
    }
    if !potentials.is_empty() {
        // Brigadier's order: fully consumed input first, then parses without errors.
        potentials.sort_by_key(|o| (o.reader.can_read(), !o.errors.is_empty()));
        return potentials.swap_remove(0);
    }
    Outcome { ctx: so_far, reader: reader.clone(), errors }
}

/// Parse a command line (without the leading `/`) into its stages: the `execute` parts that
/// lead to the command, then the command itself.
pub fn parse(tree: &Tree, input: &str, pctx: &ParseCtx) -> CResult<Vec<Stage>> {
    let r = Reader::new(input);
    let root = Ctx { stage: Stage { root: ROOT, ..Default::default() }, child: None };
    let out = parse_nodes(tree, ROOT, &r, root, pctx);
    if out.reader.can_read() {
        if out.errors.len() == 1 {
            return Err(out.errors.into_iter().next().unwrap().1);
        }
        let key = if out.ctx.stage.nodes.is_empty() { "command.unknown.command" } else { "command.unknown.argument" };
        return Err(CmdError::key(key).at(&out.reader));
    }
    let mut stages = Vec::new();
    let mut cur = Some(Box::new(out.ctx));
    while let Some(mut c) = cur {
        c.stage.settle(tree);
        stages.push(c.stage);
        cur = c.child;
    }
    if !stages.last().is_some_and(|s| s.executable) {
        return Err(CmdError::key("command.unknown.command").at(&out.reader));
    }
    Ok(stages)
}

/// The first stage's nodes as far as the input parses (for `/help <command>`): empty when
/// not even the command name parses.
pub fn parse_prefix(tree: &Tree, input: &str, pctx: &ParseCtx) -> Vec<u32> {
    let r = Reader::new(input);
    let root = Ctx { stage: Stage { root: ROOT, ..Default::default() }, child: None };
    parse_nodes(tree, ROOT, &r, root, pctx).ctx.stage.nodes
}

/// Where a command that is still being typed goes on (Brigadier's `findSuggestionContext` at the
/// end of the input): one of `parent`'s children, from the character `start` on.
pub struct Spot {
    /// What was read before it since the last redirect.
    pub stage: Stage,
    pub parent: u32,
    pub start: usize,
}

pub fn spot(tree: &Tree, input: &str, pctx: &ParseCtx) -> Spot {
    let r = Reader::new(input);
    let end = r.s.len();
    let root = Ctx { stage: Stage { root: ROOT, ..Default::default() }, child: None };
    let mut ctx = parse_nodes(tree, ROOT, &r, root, pctx).ctx;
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
    Spot { stage, parent, start }
}

/// `SignableCommand.of`: the arguments a Java client signs when it sends this command (the
/// messages of /say, /msg and the like), by name, with their text. What `execute ... run`
/// leads to is not signed.
pub fn signables(tree: &Tree, input: &str, pctx: &ParseCtx) -> Vec<(Box<str>, String)> {
    let r = Reader::new(input);
    let root = Ctx { stage: Stage { root: ROOT, ..Default::default() }, child: None };
    let ctx = parse_nodes(tree, ROOT, &r, root, pctx).ctx;
    let mut out = Vec::new();
    let mut cur = Some(&ctx);
    while let Some(c) = cur {
        if let Some((node, at)) = c.stage.message {
            out.push((tree.node(node).name.as_ref().into(), r.slice(at, r.s.len())));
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
    if node.level > level {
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
    let mut out = vec![e.msg.clone()];
    if let Some(input) = &e.input {
        let chars: Vec<char> = input.chars().collect();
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
    /// No command has more nodes than a `Path` holds.
    #[test]
    fn paths_hold_every_command() {
        fn deepest(tree: &Tree, n: u32) -> usize {
            let node = tree.node(n);
            1 + node.children.iter().map(|&c| deepest(tree, c)).max().unwrap_or(0)
        }
        let most = deepest(tree(), ROOT);
        assert!(most < Path::MOST, "{most} nodes");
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
    #[test]
    fn dispatches() {
        let t = tree();
        let st = p("gamemode creative @a", 4).unwrap();
        assert_eq!(st.len(), 1);
        assert_eq!(st[0].command(t), "gamemode");
        assert_eq!(st[0].path(t)[..], ["gamemode", "gamemode", "target"]);
        let st = p("tp @s 1 2 3", 4).unwrap();
        assert_eq!(st.len(), 2);
        assert_eq!(st[1].command(t), "teleport");
        assert_eq!(st[1].path(t)[..], ["targets", "location"]);
        let st = p("execute as @a at @s run say hi", 4).unwrap();
        assert_eq!(st.len(), 4);
        assert_eq!(st[3].command(t), "say");
        assert_eq!(st[1].path(t)[..], ["at", "targets"]);
        // Errors.
        let e = p("gamemode", 4).unwrap_err();
        assert_eq!(e.msg, crate::text::Text::key("command.unknown.command"));
        let e = p("nosuch", 4).unwrap_err();
        assert_eq!(e.msg, crate::text::Text::key("command.unknown.command"));
        assert_eq!(e.cursor, 0);
        let e = p("gamemode bogus", 4).unwrap_err();
        assert_eq!(e.msg, crate::text::Text::tr("argument.gamemode.invalid", vec![crate::text::Text::plain("bogus")]));
        assert_eq!(e.cursor, 14);
        // Permission: a level-0 player cannot see gamemode at all.
        assert!(p("gamemode creative", 0).is_err());
        assert!(p("list", 0).is_ok());
        let st = p("give @s diamond 5", 2).unwrap();
        assert_eq!(st[0].arg(t, "count"), Some(&Arg::Int(5)));
        // 26.x: `time set day` names a time marker; numbers parse as a time.
        let st = p("time set day", 2).unwrap();
        assert_eq!(st[0].path(t)[..], ["time", "set", "timemarker"]);
        let st = p("time set 1000", 2).unwrap();
        assert_eq!(st[0].path(t)[..], ["time", "set", "time"]);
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
