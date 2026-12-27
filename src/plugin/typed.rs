//! The ways plugins' commands are written (`command-spec.forms`): looked over when a plugin adds
//! a command, and put into the words of the game's own command tree, which both editions' clients
//! are told and commands are read with.

use super::{CommandPart, CommandTakes, valid_name};
use crate::command::reader::Reader;
use crate::command::tree::{Kind, Parser, Part, Suggest, kept};
use std::collections::BTreeSet;
use std::sync::Arc;

/// A command has no more forms than this, and a form no more parts.
const FORMS: usize = 64;
const PARTS: usize = 16;
/// The words of one `choice`, and the letters of a part's name.
const WORDS: usize = 256;
const LETTERS: usize = 32;
/// The names in a list a plugin keeps, and the letters of each.
const NAMES: usize = 1000;
const NAME: usize = 64;

/// What is wrong with a command's forms, for the plugin's author.
pub fn check(forms: &[Vec<CommandPart>]) -> Result<(), String> {
    if forms.len() > FORMS {
        return Err(format!("a command has at most {FORMS} forms, not {}", forms.len()));
    }
    for form in forms {
        if form.len() > PARTS {
            return Err(format!("a form has at most {PARTS} parts, not {}", form.len()));
        }
        let mut names = BTreeSet::new();
        for (i, part) in form.iter().enumerate() {
            let name = &part.name;
            if name.is_empty() || name.chars().count() > LETTERS || name.chars().any(|c| c.is_whitespace() || c.is_control()) {
                return Err(format!("\"{name}\" is no name for a part of a command: 1 to {LETTERS} letters without a space"));
            }
            // (`region flag <name> <flag>`: a word that is typed as it stands is no name.)
            if !matches!(part.takes, CommandTakes::Word) && !names.insert(name) {
                return Err(format!("two parts of a form are called \"{name}\""));
            }
            match &part.takes {
                CommandTakes::Choice(words) if words.is_empty() || words.len() > WORDS => {
                    return Err(format!("\"{name}\" is a choice of 1 to {WORDS} words, not {}", words.len()));
                }
                CommandTakes::Choice(words) => {
                    if let Some(w) = words.iter().find(|w| w.is_empty() || w.len() > NAME || !w.chars().all(Reader::is_unquoted)) {
                        return Err(format!("\"{w}\" cannot be a choice of \"{name}\": letters, digits, _, -, + and . only"));
                    }
                }
                CommandTakes::Whole((least, most)) if least > most => return Err(format!("\"{name}\" cannot be from {least} to {most}")),
                CommandTakes::Number((least, most)) if least > most || least.is_nan() || most.is_nan() => {
                    return Err(format!("\"{name}\" cannot be from {least} to {most}"));
                }
                CommandTakes::Name(list) if !valid_name(list) => {
                    return Err(format!("\"{list}\" is no name for a list of names (lowercase letters, digits, - and _)"));
                }
                CommandTakes::Rest if i + 1 < form.len() => return Err(format!("\"{name}\" takes the rest of the line: nothing can follow it")),
                _ => {}
            }
        }
    }
    Ok(())
}

/// A command's forms for the command tree. `plugin`: whose it is.
pub fn forms(plugin: &str, forms: &[Vec<CommandPart>]) -> Arc<[Vec<Part>]> {
    forms.iter().map(|f| f.iter().map(|p| part(plugin, p)).collect()).collect()
}

/// How a command is used, when its plugin does not say: `/gems give <to> <count>`, a line for
/// each form.
pub fn usage(name: &str, forms: &[Vec<CommandPart>]) -> String {
    let shown = |p: &CommandPart| if let CommandTakes::Word = p.takes { p.name.clone() } else { format!("<{}>", p.name) };
    let lines = forms.iter().map(|f| std::iter::once(format!("/{name}")).chain(f.iter().map(shown)).collect::<Vec<_>>().join(" "));
    lines.collect::<Vec<_>>().join("\n")
}

/// What a list of a plugin's names is called among all lists.
pub fn list_name(plugin: &str, list: &str) -> String {
    format!("{plugin}:{list}")
}

fn part(plugin: &str, p: &CommandPart) -> Part {
    let whom = |single, players| (Parser::Entity { single, players }, None);
    let (parser, suggest) = match &p.takes {
        CommandTakes::Word => return Part { name: kept(&p.name), kind: Kind::Literal, suggest: None, level: 0 },
        // (Clients know no such type: to them it is a word with completions.)
        CommandTakes::Choice(words) => (Parser::Choice(words.clone().into()), Some(Suggest::Literal(words.clone()))),
        CommandTakes::YesNo => (Parser::Bool, None),
        // (From end to end is without an end.)
        CommandTakes::Whole((least, most)) => (Parser::Integer((*least > i32::MIN).then_some(*least), (*most < i32::MAX).then_some(*most)), None),
        CommandTakes::Number((least, most)) => {
            let end = |n: &f64| (n.abs() < f64::MAX).then_some(*n);
            (Parser::Double(end(least), end(most)), None)
        }
        CommandTakes::Time => (Parser::Time(Some(0)), None),
        CommandTakes::Player => whom(true, true),
        CommandTakes::Players => whom(false, true),
        CommandTakes::Entity => whom(true, false),
        CommandTakes::Entities => whom(false, false),
        CommandTakes::Position => (Parser::Vec3 { center: true }, None),
        CommandTakes::BlockPosition => (Parser::BlockPos, None),
        CommandTakes::Item => (Parser::ItemStack, None),
        CommandTakes::Block => (Parser::BlockState, None),
        CommandTakes::Dimension => (Parser::Dimension, None),
        CommandTakes::Name(list) => (Parser::QuotedString, Some(Suggest::Names(kept(&list_name(plugin, list))))),
        CommandTakes::Text => (Parser::QuotedString, Some(Suggest::Plugin)),
        CommandTakes::Rest => (Parser::Greedy, Some(Suggest::Plugin)),
    };
    Part { name: kept(&p.name), kind: Kind::Argument(parser), suggest, level: 0 }
}

/// The lists that `/plugins` and `/perm` complete from: the plugins there are, the groups of
/// players and the permissions. (A plugin's own have its id and a colon before them.)
pub const PLUGINS: &str = "plugin_id";
pub const GROUPS: &str = "permission_group";
pub const PERMISSIONS: &str = "permission";
/// What there is to say about players and groups (`/perm ... set prefix`).
pub const VALUES: &str = "permission_value";
/// What a plugin may be forbidden (`powers`).
pub const POWERS: &str = "plugin_power";
/// The names of plugins' settings.
pub const SETTINGS: &str = "plugin_setting";

pub fn word(name: &'static str) -> Part {
    Part { name, kind: Kind::Literal, suggest: None, level: 0 }
}

fn one_of(name: &'static str, list: &'static str) -> Part {
    // (A permission may have a `*` or a `-`, which only the rest of a line can.)
    let parser = if list == PERMISSIONS { Parser::Greedy } else { Parser::QuotedString };
    Part { name, kind: Kind::Argument(parser), suggest: Some(Suggest::Names(list)), level: 0 }
}

/// How `/plugins` is written: everyone may list them, the rest is for level 4. (`plugins times` is for the
/// server's console alone, so nobody is offered it in the game.)
pub fn plugins_forms() -> Arc<[Vec<Part>]> {
    let plugin = || one_of("plugin", PLUGINS);
    let address = Part { name: "address", kind: Kind::Argument(Parser::Greedy), suggest: None, level: 0 };
    let text = Part { name: "text", kind: Kind::Argument(Parser::Greedy), suggest: None, level: 0 };
    let mut owners = vec![
        vec![word("words"), text],
        vec![word("menu"), plugin()],
        vec![word("update"), word("all")],
        vec![word("reload"), word("changed")],
        vec![word("get"), address],
        vec![plugin()],
    ];
    owners.extend(["check", "menu", "reload", "room", "settings", "stopped", "updates", "words"].map(|w| vec![word(w)]));
    owners.extend(["on", "off", "reload", "remove", "update", "back"].map(|w| vec![word(w), plugin()]));
    owners.extend(["forbid", "allow"].map(|w| vec![word(w), plugin(), one_of("what", POWERS)]));
    let value = Part { name: "value", kind: Kind::Argument(Parser::Greedy), suggest: None, level: 0 };
    let set = [word("settings"), plugin(), one_of("setting", SETTINGS), value];
    owners.extend((2..=4).map(|n| set[..n].to_vec()));
    owners.iter_mut().flatten().for_each(|p| p.level = 4);
    [vec![], vec![word("list")]].into_iter().chain(owners).collect()
}

/// How `/perm` is written.
pub fn perm_forms() -> Arc<[Vec<Part>]> {
    let player = || Part { name: "player", kind: Kind::Argument(Parser::GameProfile), suggest: None, level: 0 };
    let group = || one_of("group", GROUPS);
    let permission = || one_of("permission", PERMISSIONS);
    let value = || Part { name: "name", kind: Kind::Argument(Parser::Word), suggest: Some(Suggest::Names(VALUES)), level: 0 };
    let text = || Part { name: "text", kind: Kind::Argument(Parser::Greedy), suggest: None, level: 0 };
    let mut out = vec![vec![word("check"), player(), permission()], vec![word("player"), player()], vec![word("group"), group()]];
    for whom in [vec![word("player"), player()], vec![word("group"), group()]] {
        out.push([whom.clone(), vec![word("set"), value(), text()]].concat());
        out.push([whom, vec![word("unset"), value()]].concat());
    }
    out.push(vec![word("group"), group(), word("delete")]);
    for way in ["add", "remove"] {
        out.push(vec![word("player"), player(), word(way), permission()]);
        out.push(vec![word("player"), player(), word("group"), word(way), group()]);
        out.push(vec![word("group"), group(), word(way), permission()]);
        out.push(vec![word("group"), group(), word("parent"), word(way), one_of("parent", GROUPS)]);
    }
    // (A permission takes the rest of the line, and its time with it.)
    let time = Part { name: "time", kind: Kind::Argument(Parser::Greedy), suggest: None, level: 0 };
    out.push(vec![word("player"), player(), word("group"), word("add"), group(), word("for"), time]);
    out.extend(["groups", "nodes", "reload"].map(|w| vec![word(w)]));
    out.into()
}

/// A list of names as both editions show it: each once, in the order of the alphabet.
pub fn names(list: &str, names: Vec<String>) -> Result<Vec<String>, String> {
    if !valid_name(list) {
        return Err(format!("\"{list}\" is no name for a list of names (lowercase letters, digits, - and _)"));
    }
    if names.len() > NAMES {
        return Err(format!("a list has at most {NAMES} names, not {}", names.len()));
    }
    if let Some(n) = names.iter().find(|n| n.is_empty() || n.chars().count() > NAME || n.chars().any(char::is_control)) {
        return Err(format!("\"{n}\" cannot be in a list of names: 1 to {NAME} letters"));
    }
    Ok(names.into_iter().collect::<BTreeSet<_>>().into_iter().collect())
}
