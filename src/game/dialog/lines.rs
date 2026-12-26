//! Lines of the chat that have words to click on, as a form with a button for each: Bedrock's chat
//! cannot be clicked on, and many data packs have their settings and menus there.

use super::*;

/// Around the words that can be clicked, while a line is written for who reads it: a number stands between
/// the first two. (No text has these. They are no characters.)
const BEGINS: char = '\u{fdd0}';
const NUMBERED: char = '\u{fdd1}';
const ENDS: char = '\u{fdd2}';

/// How many buttons a form has at most, and how many lines of other text.
const MOST: usize = 80;
const MOST_LINES: usize = 12;
/// How much of the words before a button goes with it.
const LONGEST_BEFORE: usize = 60;

/// What stands in a line where it can be clicked.
#[derive(Debug, PartialEq)]
struct Place {
    /// The words before it that say what it is for, or those behind it.
    before: String,
    words: String,
    after: String,
    number: usize,
    /// The line it is in, and what stands between it and the place before it in this line if that says nothing.
    line: usize,
    gap: Option<String>,
}

/// Whether a text has something to click on that the server can do for a player.
pub fn can_be_clicked(t: &Text) -> bool {
    fn within(t: &Tag) -> bool {
        match t {
            Tag::Compound(c) => {
                c.get("click_event").and_then(Tag::as_compound).and_then(Action::of_chat).is_some()
                    || ["extra", "with"].iter().any(|key| c.get(key).is_some_and(within))
            }
            Tag::List(_, l) => l.iter().any(within),
            _ => false,
        }
    }
    within(&t.0)
}

/// What the parts of a text have of the whole.
const LOOKS: [&str; 8] = ["color", "shadow_color", "font", "bold", "italic", "underlined", "strikethrough", "obfuscated"];

/// The text with its places to click on marked.
fn marked(t: &Tag, found: &mut Vec<(Action, Option<Text>)>) -> Tag {
    let mut c = Text(t.clone()).into_compound();
    if let Some(action) = c.get("click_event").and_then(Tag::as_compound).and_then(Action::of_chat) {
        let begin = format!("{BEGINS}{}{NUMBERED}", found.len());
        found.push((action, c.get("hover_event").and_then(Tag::as_compound).and_then(told_of)));
        // (In a list everything is part of its first text, which may be a button beside others.)
        let beside = match c.get("extra") {
            Some(Tag::List(_, l)) if l.iter().any(|t| can_be_clicked(&Text(t.clone()))) => l.iter().map(|t| marked(t, found)).collect(),
            _ => Vec::new(),
        };
        // (The marks have no look of their own.)
        let mut all = vec![Tag::Compound(c.clone()), Tag::String(ENDS.to_string())];
        if !beside.is_empty() {
            let mut look = Compound::of(LOOKS.iter().filter_map(|key| Some((key.to_string(), c.get(key)?.clone()))).collect());
            look.insert("text", Tag::String(String::new()));
            look.insert("extra", crate::text::parts(beside));
            c.remove("extra");
            all[0] = Tag::Compound(c);
            all.push(Tag::Compound(look));
        }
        return Tag::Compound(Compound::of(vec![("text".into(), Tag::String(begin)), ("extra".into(), crate::text::parts(all))]));
    }
    for key in ["with", "extra"] {
        if let Some(Tag::List(_, l)) = c.get(key) {
            let l = l.iter().map(|t| marked(t, found)).collect();
            c.insert(key, crate::text::parts(l));
        }
    }
    Tag::Compound(c)
}

/// Takes a line apart that was written with the marks in it: what can be clicked in it, and the lines
/// in which nothing can.
fn taken_apart(said: &str) -> (Vec<Place>, Vec<String>) {
    let (mut places, mut lines): (Vec<Place>, Vec<String>) = (Vec::new(), Vec::new());
    let (mut before, mut since) = (String::new(), String::new());
    // How many places this line has so far, and the one we are in.
    let mut here = 0;
    let mut now: Option<Place> = None;
    let mut over = false;
    let mut line_at = 0;
    let mut chars = said.chars();
    loop {
        match (chars.next(), &mut now) {
            (Some(BEGINS), None) => {
                let number = chars.by_ref().take_while(|c| *c != NUMBERED).collect::<String>().parse().unwrap_or(usize::MAX);
                // (What stands between two of them is about the second one, if it says anything.)
                if here > 0 {
                    behind(&mut places, here, &since);
                }
                let gap = (here > 0 && !has_words(&since)).then(|| since.clone());
                if gap.is_none() {
                    before = std::mem::take(&mut since);
                }
                since.clear();
                now = Some(Place { before: before.clone(), words: String::new(), after: String::new(), number, line: line_at, gap });
            }
            (Some(ENDS), Some(_)) => {
                here += 1;
                places.extend(now.take());
                // (The line ended in there.)
                if std::mem::take(&mut over) {
                    line_over(&mut places, here);
                    line_at += 1;
                    here = 0;
                    before.clear();
                }
            }
            (Some('\n'), Some(place)) => {
                if blank(&place.words) {
                    // (What stands before it is on the line above.)
                    place.before.clear();
                } else {
                    over = true;
                }
                place.words.push(' ');
            }
            (Some(c), Some(place)) => place.words.push(c),
            (None | Some('\n'), _) => {
                places.extend(now.take());
                let line = std::mem::take(&mut since);
                behind(&mut places, here, &line);
                line_over(&mut places, here);
                line_at += 1;
                if here == 0 && has_words(&line) {
                    lines.push(trimmed(&line, ""));
                }
                here = 0;
                before.clear();
                if chars.as_str().is_empty() {
                    return (places, lines);
                }
            }
            (Some(BEGINS | NUMBERED | ENDS), None) => {}
            (Some(c), None) => since.push(c),
        }
    }
}

/// Places side by side that do the same are one, such as a bracket, a word in another colour and a bracket.
fn in_one(places: Vec<Place>, found: &[(Action, Option<Text>)]) -> Vec<Place> {
    let does = |place: &Place| found.get(place.number).map(|(action, _)| action);
    let mut out: Vec<Place> = Vec::new();
    for place in places {
        match (out.last_mut(), &place.gap) {
            (Some(last), Some(gap)) if last.line == place.line && does(last) == does(&place) => {
                last.words.push_str(gap);
                last.words.push_str(&place.words);
            }
            _ => out.push(place),
        }
    }
    out
}

/// The words behind the last of the places of a line are about it, and about those before it that have none yet.
fn behind(places: &mut [Place], here: usize, said: &str) {
    if said.chars().filter(|c| c.is_alphabetic()).count() < 3 {
        return;
    }
    let first = places.len() - here;
    for place in places[first..].iter_mut().filter(|p| p.after.is_empty()) {
        place.after = said.to_string();
    }
}

/// Settings are "Trim [ON] [OFF]" or "[ON] [OFF] Trim": a line that begins with a place has its words behind them.
fn line_over(places: &mut [Place], here: usize) {
    let first = places.len() - here;
    let begins = places.get(first).is_some_and(|p| !has_words(&p.before));
    for place in &mut places[first..] {
        if begins { &mut place.before } else { &mut place.after }.clear();
    }
}

/// The end of what stands before a button.
fn shortened(before: &str) -> String {
    let before = trimmed(trimmed(before, BULLETS).trim_end_matches(['[', '(', '{', '<', '|']), "");
    match before.char_indices().rev().nth(LONGEST_BEFORE) {
        Some((at, _)) => before[at..].find(' ').map_or("", |space| before[at + space..].trim()).to_string(),
        None => before,
    }
}

/// What lists have at the beginning of their lines.
const BULLETS: &str = ">*-•»›|│→▶▸";

/// A text as Bedrock's game gets it without the empty places around it, the codes behind it and the bullets
/// (some of these signs) before it.
fn trimmed(said: &str, bullets: &str) -> String {
    let mut out = String::new();
    let (mut begun, mut codes, mut waiting) = (false, String::new(), String::new());
    let mut chars = said.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            let code = [c].into_iter().chain(chars.next());
            codes.extend(code.clone());
            waiting.extend(code);
        } else if c.is_whitespace() || (!begun && bullets.contains(c)) {
            // (Columns are made of spaces, which come out crooked in a button.)
            if !waiting.ends_with("  ") {
                waiting.push(c);
            }
        } else {
            out.push_str(if begun { &waiting } else { &codes });
            begun = true;
            waiting.clear();
            out.push(c);
        }
    }
    out
}

impl Dialog {
    /// The lines as a form, for who reads them now (`text::read_by`). None: there is nothing to click on.
    pub fn of_chat(lines: &[Arc<Text>]) -> Option<Dialog> {
        let mut buttons: Vec<Button> = Vec::new();
        let mut others: Vec<String> = Vec::new();
        for line in lines {
            let mut found = Vec::new();
            let said = Text(marked(&line.0, &mut found)).to_bedrock();
            let (places, plain) = taken_apart(&said);
            others.extend(plain);
            for place in in_one(places, &found) {
                let Some((action, hint)) = found.get(place.number).cloned() else { continue };
                let words = trimmed(&place.words, "");
                let (before, after) = (trimmed(&place.before, BULLETS), trimmed(&place.after, BULLETS));
                let label = if has_words(&before) {
                    if before.chars().count() > LONGEST_BEFORE && has_words(&words) {
                        // (Too much for a button.)
                        if others.last() != Some(&before) {
                            others.push(before);
                        }
                        words.clone()
                    } else {
                        format!("{} §r{words}", shortened(&before))
                    }
                } else if has_words(&after) && after.chars().count() <= LONGEST_BEFORE {
                    format!("{words} §r{after}")
                } else {
                    words.clone()
                };
                if (blank(&words) && hint.is_none()) || buttons.len() >= MOST || buttons.iter().any(|b| b.action.as_ref() == Some(&action)) {
                    continue;
                }
                buttons.push(Button { label: Text::plain(label), hint, action: Some(action), picture: None });
            }
        }
        if buttons.is_empty() {
            return None;
        }
        let others = &others[others.len().saturating_sub(MOST_LINES)..];
        Some(Dialog {
            title: Text::key("chat_screen.title"),
            body: if others.is_empty() { Vec::new() } else { vec![Text::plain(others.join("\n§r"))] },
            inputs: Vec::new(),
            buttons,
            exit: None,
            asks: false,
            escape: true,
            stays: false,
        })
    }

    /// The first words on its buttons, for the way to it.
    pub fn in_short(&self) -> String {
        self.buttons.iter().map(|b| trimmed(&b.label.to_bedrock(), "")).filter(|l| has_words(l)).take(3).collect::<Vec<_>>().join("§r, ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(snbt: &str) -> Arc<Text> {
        Arc::new(Text(crate::command::snbt::parse_str(snbt).ok().unwrap()))
    }

    fn shown(lines: &[&str]) -> (String, Vec<String>) {
        let lines: Vec<_> = lines.iter().map(|l| line(l)).collect();
        let Form::Buttons { body, buttons, .. } = Dialog::of_chat(&lines).unwrap().form(&[]) else { panic!() };
        // (Without the codes for colours.)
        let bare = |s: &String| s.split('§').enumerate().map(|(i, part)| part.chars().skip(usize::from(i > 0)).collect::<String>()).collect();
        (bare(&body), buttons.iter().map(bare).collect())
    }

    #[test]
    fn settings_in_the_chat_are_buttons() {
        let run = |c: &str| format!("click_event:{{action:run_command,command:'/{c}'}}");
        let setting = |name: &str| {
            format!(
                "[{{text:' > ',color:gray}},{{text:'{name} ',color:white}},{{text:'[ON]',color:green,{}}},{{text:' / ',color:gray}},{{text:'[OFF]',color:red,{},hover_event:{{action:show_text,value:'No more'}}}}]",
                run(&format!("{name} 1")),
                run(&format!("{name} 0"))
            )
        };
        let (body, buttons) = shown(&["{text:'\\n\\n=== Guns ===\\n',bold:true}", &setting("Recoil"), &setting("Trim"), "'Have fun'"]);
        assert_eq!(body, "=== Guns ===\nHave fun");
        assert_eq!(buttons, ["Recoil [ON]", "Recoil [OFF]\nNo more", "Trim [ON]", "Trim [OFF]\nNo more"]);
    }

    #[test]
    fn a_button_has_the_words_before_it() {
        let run = |c: &str| format!("click_event:{{action:run_command,command:'/{c}'}}");
        // Of the format of a text with blanks, of a line below, and those between two buttons.
        let (body, buttons) = shown(&[
            &format!("{{translate:x,fallback:'Page [%2$s|%1$s] of 9',with:[{{text:'>',{}}},{{text:'<',{}}}]}}", run("next"), run("last")),
            &format!("['Welcome! Click ',{{text:here,{}}},' for help.\\n',{{text:'[Close]\\n',{}}},'Bye']", run("help"), run("close")),
            &format!("['Red ',{{text:'[x]',{}}},' Blue ',{{text:'[x]',{}}},{{text:' [x]',{}}}]", run("r"), run("b"), run("b")),
            // Settings with their names behind them.
            &format!(
                "[{{text:'[/]',{}}},{{text:'[O]',{}}},' Gold\\n',{{text:'[x]',{}}},' Red ',{{text:'[y]',{}}},' Green']",
                run("1"),
                run("2"),
                run("3"),
                run("4")
            ),
            // One of several parts.
            &format!("['Swords ',{{text:'[ ',{0}}},{{text:ON,color:green,{0}}},' ',{{text:']',{0}}}]", run("s")),
            "{text:Wiki,click_event:{action:open_url,url:'https://example.org'}}",
            "{text:'Ann',click_event:{action:suggest_command,command:'/tell Ann '}}",
        ]);
        assert_eq!(body, "Bye");
        assert_eq!(
            buttons,
            [
                "Page <",
                "Page >",
                "Welcome! Click here",
                "[Close]",
                "Red [x]",
                "Blue [x] [x]",
                "[/] Gold",
                "[O] Gold",
                "[x] Red",
                "[y] Green",
                "Swords [ ON ]",
                "Wiki",
                "Ann"
            ]
        );
        // What is too long for a button stands above it.
        let long = "All that there is to know about the many ways of winter in the far north, and more:";
        assert_eq!(shown(&[&format!("['{long} ',{{text:here,{}}}]", run("x"))]), (long.to_string(), vec!["here".to_string()]));
        assert_eq!(shown(&[&format!("['{long} ',{{text:'[+]',{}}}]", run("x"))]).1, ["about the many ways of winter in the far north, and more: [+]"]);
        assert!(Dialog::of_chat(&[line("Hello")]).is_none());
        assert!(can_be_clicked(&line(&format!("{{translate:x,with:[{{text:'>',{}}}]}}", run("next")))));
        assert!(!can_be_clicked(&line("{text:a,click_event:{action:change_page,page:2}}")));
    }
}
