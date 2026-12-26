//! Java's screens of advancements and of statistics, as dialogs for players whose own game has none
//! (`sim::progress_screens`).

use super::*;
use crate::data::items::{self, ENTITY_TYPES};
use crate::game::advancement::{Advancement, Display, Tree};
use crate::game::stats::{self, Stat, Stats};

/// So many buttons stand on one page.
const PAGE: usize = 100;

/// One of these screens. The number of a list is which of its rows comes first.
#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    /// All the tabs of the advancements, by their pictures on Java.
    Tabs,
    /// One of them, by its first advancement.
    Tab(Arc<str>, usize),
    /// An advancement, in the tab with that many rows before the first.
    Advancement(Arc<str>, usize),
    Statistics,
    General,
    Items(usize),
    Item(u16, usize),
    Mobs,
}

/// How far a player is with the advancements.
pub struct Progress<'a> {
    pub tree: &'a Tree,
    /// Whether an advancement is on their screen, and whether they have it.
    pub seen: &'a dyn Fn(usize) -> bool,
    pub done: &'a dyn Fn(usize) -> bool,
    /// How many of its requirements they have met.
    pub met: &'a dyn Fn(usize) -> usize,
}

impl Button {
    /// To another of these screens, or out of them.
    fn way(key: &str, to: Option<Screen>) -> Button {
        Button { label: Text::key(key), hint: None, action: to.map(Action::Screen), picture: None }
    }
}

/// A list with a way on, back and out. `at`: the same list from another row on.
fn list_of(title: Text, body: Vec<Text>, rows: Vec<Button>, from: usize, at: impl Fn(usize) -> Screen, back: Option<Screen>) -> Dialog {
    let count = rows.len();
    let mut buttons: Vec<Button> = rows.into_iter().skip(from).take(PAGE).collect();
    if count > from + PAGE {
        buttons.push(Button::way("book.page_button.next", Some(at(from + PAGE))));
    }
    if from > 0 {
        buttons.push(Button::way("book.page_button.previous", Some(at(from.saturating_sub(PAGE)))));
    }
    if let Some(back) = back {
        buttons.push(Button::way("gui.back", Some(back)));
    }
    buttons.push(Button::way("gui.done", None));
    Dialog { title, body, inputs: Vec::new(), buttons, exit: None, asks: false, escape: true, stays: false }
}

impl Progress<'_> {
    /// `AdvancementProgress.getProgressText`: how many of its parts are done, if it has several.
    fn parts(&self, i: usize) -> Option<Text> {
        let all = self.tree.list[i].requirements.len();
        (all > 1).then(|| Text::tr("advancements.progress", vec![Text::plain((self.met)(i).to_string()), Text::plain(all.to_string())]))
    }

    /// The tabs there are on a player's screen.
    fn tabs(&self) -> Vec<usize> {
        let all = 0..self.tree.list.len();
        all.filter(|&i| self.tree.list[i].parent.is_none() && self.tree.list[i].display.is_some() && (self.seen)(i)).collect()
    }

    /// Those that are seen in a tab: each before what comes after it, the uppermost first.
    fn within(&self, root: usize) -> Vec<(usize, &Display)> {
        let mut out = Vec::new();
        let mut next = vec![root];
        while let Some(i) = next.pop() {
            let a = &self.tree.list[i];
            out.extend(a.display.as_deref().filter(|_| (self.seen)(i)).map(|d| (i, d)));
            let mut then = a.children.clone();
            then.sort_by(|a, b| self.tree.list[*b].y.total_cmp(&self.tree.list[*a].y));
            next.extend(then);
        }
        out
    }

    /// How many of those that are seen in a tab are done.
    fn count(&self, root: usize) -> Text {
        let all = self.within(root);
        let done = all.iter().filter(|(i, _)| (self.done)(*i)).count();
        Text::tr("advancements.progress", vec![Text::plain(done.to_string()), Text::plain(all.len().to_string())])
    }

    fn button(&self, i: usize, d: &Display, from: usize) -> Button {
        let mut label = d.title.clone();
        if (self.done)(i) {
            label = Text::plain("").append(Text::plain("✔ ").color("dark_green")).append(label);
        } else if let Some(parts) = self.parts(i) {
            label = Text::plain("").append(label).append(Text::plain(" (")).append(parts).append(Text::plain(")"));
        }
        let action = Action::Screen(Screen::Advancement(self.tree.list[i].id.clone(), from));
        Button { label, hint: Some(d.description.clone()), action: Some(action), picture: Some(Picture::of(&d.icon)) }
    }
}

impl Dialog {
    /// One of the screens of advancements, for who reads it now (`text::read_by`). One of what is there no longer
    /// is the first of them.
    pub fn of_advancements(screen: &Screen, p: &Progress) -> Dialog {
        let tabs = p.tabs();
        let known = |id: &Arc<str>| p.tree.get(id).filter(|i| (p.seen)(*i));
        match screen {
            Screen::Tab(id, from) if known(id).is_some_and(|i| tabs.contains(&i)) => p.tab(known(id).unwrap(), *from, tabs.len() > 1),
            Screen::Advancement(id, from) => match known(id).and_then(|i| Some((i, p.tree.list[i].display.as_deref()?))) {
                Some((i, d)) => p.one(i, d, *from),
                None => Dialog::of_advancements(&Screen::Tabs, p),
            },
            _ => match tabs[..] {
                [] => list_of(
                    Text::key("gui.advancements"),
                    vec![Text::key("advancements.empty"), Text::key("advancements.sad_label")],
                    Vec::new(),
                    0,
                    |_| Screen::Tabs,
                    None,
                ),
                [one] => p.tab(one, 0, false),
                _ => {
                    let button = |&i: &usize| {
                        let d = p.tree.list[i].display.as_deref()?;
                        let action = Some(Action::Screen(Screen::Tab(p.tree.list[i].id.clone(), 0)));
                        Some(Button { label: d.title.clone(), hint: Some(p.count(i)), action, picture: Some(Picture::of(&d.icon)) })
                    };
                    list_of(Text::key("gui.advancements"), Vec::new(), tabs.iter().filter_map(button).collect(), 0, |_| Screen::Tabs, None)
                }
            },
        }
    }

    /// One of the screens of statistics, for who reads it now.
    pub fn of_statistics(screen: &Screen, stats: &Stats) -> Dialog {
        let rows = item_rows(stats);
        let mobs = mobs(stats);
        match screen {
            Screen::General => {
                let mut lines: Vec<(String, Text)> = (0..stats::CUSTOM_NAMES.len() as u32)
                    .map(|n| {
                        let name = Text::key(&format!("stat.minecraft.{}", stats::CUSTOM_NAMES[n as usize]));
                        (name.to_bedrock_plain(), Text::plain("").append(name).append(Text::plain(format!(": {}", shown(n, stats.get(Stat::custom(n)))))))
                    })
                    .collect();
                lines.sort_by(|a, b| a.0.cmp(&b.0));
                text_page("stat.generalButton", joined(lines.into_iter().map(|(_, line)| line), "\n"), Screen::Statistics)
            }
            Screen::Mobs if !mobs.is_empty() => text_page("stat.mobsButton", joined(mobs, "\n\n"), Screen::Statistics),
            Screen::Items(from) if !rows.is_empty() => {
                let button = |(&item, counts): (&u16, &[i32; COLUMNS.len()])| Button {
                    label: called(item),
                    hint: Some(joined(told_counts(counts), ", ")),
                    action: Some(Action::Screen(Screen::Item(item, *from))),
                    picture: Some(Picture::Item(format!("minecraft:{}", items::item(item).name))),
                };
                let rows = rows.iter().map(button).collect();
                list_of(Text::key("stat.itemsButton"), Vec::new(), rows, *from, Screen::Items, Some(Screen::Statistics))
            }
            Screen::Item(item, from) if rows.contains_key(item) => {
                let title = called(*item);
                let body = joined(told_counts(&rows[item]), "\n");
                Dialog { title, ..text_page("stat.itemsButton", body, Screen::Items(*from)) }
            }
            _ => {
                let mut ways = vec![("stat.generalButton", Screen::General)];
                ways.extend((!rows.is_empty()).then_some(("stat.itemsButton", Screen::Items(0))));
                ways.extend((!mobs.is_empty()).then_some(("stat.mobsButton", Screen::Mobs)));
                let buttons = ways.into_iter().map(|(key, to)| Button::way(key, Some(to))).collect();
                list_of(Text::key("gui.stats"), Vec::new(), buttons, 0, |_| Screen::Statistics, None)
            }
        }
    }
}

impl Progress<'_> {
    fn tab(&self, root: usize, from: usize, others: bool) -> Dialog {
        let a: &Advancement = &self.tree.list[root];
        let title = a.display.as_ref().map_or_else(|| Text::plain(&*a.id), |d| d.title.clone());
        let rows = self.within(root).into_iter().map(|(i, d)| self.button(i, d, from)).collect();
        list_of(title, vec![self.count(root)], rows, from, |from| Screen::Tab(a.id.clone(), from), others.then_some(Screen::Tabs))
    }

    /// What Java's screen says when an advancement is pointed at.
    fn one(&self, i: usize, d: &Display, from: usize) -> Dialog {
        let mut body = Vec::new();
        if (self.done)(i) {
            body.push(Text::key(&format!("advancements.toast.{}", d.frame.name())).color("yellow"));
        }
        body.push(Text::plain("").color(d.frame.color()).append(d.description.clone()));
        body.extend(self.parts(i));
        let tab = Screen::Tab(self.tree.list[self.tree.root(i)].id.clone(), from);
        list_of(d.title.clone(), body, Vec::new(), 0, |_| Screen::Tabs, Some(tab))
    }
}

/// A page to read.
fn text_page(title: &str, body: Text, back: Screen) -> Dialog {
    list_of(Text::key(title), vec![body], Vec::new(), 0, |_| Screen::Statistics, Some(back))
}

fn joined(all: impl IntoIterator<Item = Text>, by: &str) -> Text {
    let mut out = Text::plain("");
    for (n, t) in all.into_iter().enumerate() {
        out = if n > 0 { out.append(Text::plain(by)) } else { out }.append(t);
    }
    out
}

/// The columns of Java's list of items, and what they are called.
const COLUMNS: [u8; 6] = [stats::MINED, stats::BROKEN, stats::CRAFTED, stats::USED, stats::PICKED_UP, stats::DROPPED];

/// What was done with each item, those of blocks with their blocks.
fn item_rows(stats: &Stats) -> BTreeMap<u16, [i32; COLUMNS.len()]> {
    let mut rows: BTreeMap<u16, [i32; COLUMNS.len()]> = BTreeMap::new();
    for (stat, n) in stats.all() {
        let Some(column) = COLUMNS.iter().position(|ty| *ty == stat.ty).filter(|_| n > 0) else { continue };
        let item = if stat.ty == stats::MINED { items::item_for_block(stat.id as u16) } else { Some(stat.id as u16) };
        let Some(item) = item.filter(|i| *i != 0 && (*i as usize) < items::ITEMS.len()) else { continue };
        let count = &mut rows.entry(item).or_default()[column];
        *count = count.saturating_add(n);
    }
    rows
}

fn told_counts(counts: &[i32; COLUMNS.len()]) -> Vec<Text> {
    let some = COLUMNS.iter().zip(counts).filter(|(_, n)| **n > 0);
    some.map(|(ty, n)| {
        let name = Text::key(&format!("stat_type.minecraft.{}", stats::TYPES[*ty as usize]));
        Text::plain("").append(name).append(Text::plain(format!(": {}", whole(*n))))
    })
    .collect()
}

fn called(item: u16) -> Text {
    crate::game::sim::item_name(&item::ItemStack::new(item, 1))
}

/// What Java's list says of each kind of mob that was killed or has killed.
fn mobs(stats: &Stats) -> Vec<Text> {
    let row = |(n, name): (usize, &&str)| {
        let [killed, by] = [stats::KILLED, stats::KILLED_BY].map(|ty| stats.get(Stat::entity(ty, n as i32)));
        (killed > 0 || by > 0).then(|| {
            let mob = || Text::key(&format!("entity.minecraft.{name}"));
            let count = |n: i32| Text::plain(n.to_string());
            let killed = match killed {
                1.. => Text::tr("stat_type.minecraft.killed", vec![count(killed), mob()]),
                _ => Text::tr("stat_type.minecraft.killed.none", vec![mob()]),
            };
            let by = match by {
                1.. => Text::tr("stat_type.minecraft.killed_by", vec![mob(), count(by)]),
                _ => Text::tr("stat_type.minecraft.killed_by.none", vec![mob()]),
            };
            joined([mob().color("yellow"), killed, by], "\n")
        })
    };
    ENTITY_TYPES.iter().enumerate().filter_map(row).collect()
}

/// A whole number as Java's screens write it: 1,234,567.
fn whole(n: i32) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = if n < 0 { "-".to_string() } else { String::new() };
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `StatFormatter`: a statistic of the game's own, as Java's screen writes it.
fn shown(stat: u32, n: i32) -> String {
    let v = n as f64;
    match stats::CUSTOM_NAMES[stat as usize] {
        "play_time" | "total_world_time" | "time_since_death" | "time_since_rest" | "sneak_time" => {
            let seconds = v / 20.0;
            let minutes = seconds / 60.0;
            let hours = minutes / 60.0;
            let days = hours / 24.0;
            let years = days / 365.0;
            match [(years, "y"), (days, "d"), (hours, "h"), (minutes, "min")].into_iter().find(|(n, _)| *n > 0.5) {
                Some((n, unit)) => format!("{n:.2} {unit}"),
                None => format!("{seconds:?} s"),
            }
        }
        name if name.ends_with("_one_cm") => match (v / 100.0, v / 100_000.0) {
            (_, km) if km > 0.5 => format!("{km:.2} km"),
            (m, _) if m > 0.5 => format!("{m:.2} m"),
            _ => format!("{n} cm"),
        },
        name if name.starts_with("damage_") => format!("{:.2}", v * 0.1),
        _ => whole(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::stats::custom;

    #[test]
    fn numbers_are_written_as_javas() {
        let told = |stat, n| shown(stat, n);
        assert_eq!([0, 7, 1234, 1_234_567].map(|n| told(custom::JUMP, n)), ["0", "7", "1,234", "1,234,567"]);
        assert_eq!(
            [1, 30, 700, 40_000, 1_728_000, 400_000_000].map(|n| told(custom::PLAY_TIME, n)),
            ["0.05 s", "1.5 s", "0.58 min", "0.56 h", "1.00 d", "0.63 y"]
        );
        assert_eq!([12, 51, 49_000, 50_001, 1_234_567].map(|n| told(custom::WALK_ONE_CM, n)), ["12 cm", "0.51 m", "490.00 m", "0.50 km", "12.35 km"]);
        assert_eq!(told(custom::DAMAGE_TAKEN, 25), "2.50");
    }

    #[test]
    fn a_long_list_has_pages() {
        let rows = |n: usize| (0..n).map(|i| Button { label: Text::plain(i.to_string()), hint: None, action: None, picture: None }).collect::<Vec<_>>();
        let words = |n: usize, from: usize| {
            let d = list_of(Text::plain("List"), Vec::new(), rows(n), from, Screen::Items, Some(Screen::Statistics));
            let Form::Buttons { buttons, .. } = d.form(&[]) else { panic!() };
            (buttons[0].clone(), buttons.len(), buttons[buttons.len() - 3].clone())
        };
        assert_eq!(words(PAGE, 0), ("0".into(), PAGE + 2, "99".into()));
        assert_eq!(words(PAGE + 1, 0), ("0".into(), PAGE + 3, "Next Page".into()));
        assert_eq!(words(PAGE + 1, PAGE), ("100".into(), 4, "Previous Page".into()));
    }
}
