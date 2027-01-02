//! Advancements as loaded from data packs (vanilla `ServerAdvancementManager`,
//! `AdvancementTree`, `TreeNodePosition`, `AdvancementVisibilityEvaluator`). Parsing the JSON
//! files and players' progress live with the commands (`sim/commands/advcmd.rs`); this is the
//! shared shape the Java connection encodes from.

use super::item::ItemStack;
use crate::nbt::Tag;
use crate::text::Text;
use parking_lot::RwLock;
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

/// `AdvancementType`: task, challenge or goal (its network id).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Frame {
    Task = 0,
    Challenge = 1,
    Goal = 2,
}

impl Frame {
    pub fn name(self) -> &'static str {
        match self {
            Frame::Task => "task",
            Frame::Challenge => "challenge",
            Frame::Goal => "goal",
        }
    }
    /// The chat colour of its name.
    pub fn color(self) -> &'static str {
        match self {
            Frame::Challenge => "dark_purple",
            _ => "green",
        }
    }
}

/// `DisplayInfo`.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Display {
    pub icon: ItemStack,
    pub title: Text,
    pub description: Text,
    pub background: Option<String>,
    pub frame: Frame,
    pub show_toast: bool,
    pub announce: bool,
    pub hidden: bool,
}

impl Display {
    /// `Advancement.decorateName`: the title in square brackets in the frame's colour, with
    /// the title (coloured) and description on hover.
    fn decorated(&self) -> Text {
        let mut tip = self.title.clone().into_compound();
        if tip.get("color").is_none() {
            tip.insert("color", Tag::String(self.frame.color().into()));
        }
        let tooltip = Text(Tag::Compound(tip)).append(Text::plain("\n")).append(self.description.clone());
        let title = self.title.clone().hover(tooltip);
        Text::tr("chat.square_brackets", vec![title]).color(self.frame.color())
    }
}

#[derive(Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Rewards {
    pub experience: i32,
    /// Ids, or tables that are written out.
    pub loot: Vec<serde_json::Value>,
    pub recipes: Vec<String>,
    pub function: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Advancement {
    pub id: Arc<str>,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    /// (Boxed: nine of ten teach a recipe and are shown nowhere.)
    pub display: Option<Box<Display>>,
    /// Criterion names, in the order the requirements first use them.
    pub criteria: Vec<String>,
    /// Lists of criteria (places in `criteria`): every list needs one of its own done.
    pub requirements: Vec<Vec<u16>>,
    /// The number of its first criterion: the tree numbers all criteria in one row, so that
    /// a player's progress is one bit for each (set by `Tree::build`).
    pub first: u32,
    pub rewards: Rewards,
    pub telemetry: bool,
    /// Position in its tab, set by `TreeNodePosition`.
    pub x: f32,
    pub y: f32,
}

impl Advancement {
    /// The decorated name for chat (`Advancement.name`).
    pub fn name(&self) -> Text {
        self.display.as_ref().map_or_else(|| Text::plain(&*self.id), |d| d.decorated())
    }
    /// Whether somebody has it who met these criteria at these times.
    pub fn is_done(&self, times: &[Option<i64>]) -> bool {
        let met = |c: &u16| times.get(*c as usize).is_some_and(Option::is_some);
        !self.requirements.is_empty() && self.requirements.iter().all(|r| r.iter().any(met))
    }
    /// The place of criterion `name` in `criteria`.
    pub fn criterion(&self, name: &str) -> Option<usize> {
        self.criteria.iter().position(|c| c == name)
    }
}

/// The loaded advancements in parent-before-child order.
#[derive(Default)]
pub struct Tree {
    pub list: Vec<Advancement>,
    pub by_id: rustc_hash::FxHashMap<Arc<str>, usize>,
    /// How many criteria all advancements have together.
    pub criteria: usize,
}

impl serde::Serialize for Tree {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.list.serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Tree {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Tree, D::Error> {
        let list = Vec::<Advancement>::deserialize(d)?;
        let by_id = list.iter().enumerate().map(|(i, a)| (a.id.clone(), i)).collect();
        let criteria = list.iter().map(|a| a.criteria.len()).sum();
        Ok(Tree { list, by_id, criteria })
    }
}

impl std::fmt::Debug for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Tree({} advancements)", self.list.len())
    }
}

impl Tree {
    pub fn get(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }

    /// Build from parsed advancements (vanilla `AdvancementTree.addAll`): each goes in once
    /// its parent is in; those whose parent never appears are dropped with an error.
    pub fn build(mut pending: Vec<(Advancement, Option<String>)>) -> Tree {
        let mut t = Tree::default();
        while !pending.is_empty() {
            let before = pending.len();
            let mut rest = Vec::new();
            for (mut a, parent) in pending {
                match &parent {
                    Some(p) => match t.by_id.get(p.as_str()) {
                        Some(&pi) => {
                            a.parent = Some(pi);
                            let i = t.list.len();
                            t.list[pi].children.push(i);
                            t.by_id.insert(a.id.clone(), i);
                            t.list.push(a);
                        }
                        None => rest.push((a, parent)),
                    },
                    None => {
                        t.by_id.insert(a.id.clone(), t.list.len());
                        t.list.push(a);
                    }
                }
            }
            pending = rest;
            if pending.len() == before {
                let ids: Vec<&str> = pending.iter().map(|p| &*p.0.id).collect();
                log::error!("Couldn't load advancements: {ids:?}");
                break;
            }
        }
        t.list.shrink_to_fit();
        for a in &mut t.list {
            a.first = t.criteria as u32;
            t.criteria += a.criteria.len();
            a.children.shrink_to_fit();
        }
        for i in 0..t.list.len() {
            if t.list[i].parent.is_none() && t.list[i].display.is_some() {
                layout(&mut t, i);
            }
        }
        t
    }

    /// The advancement that criterion number `c` belongs to.
    pub fn owner(&self, c: u32) -> usize {
        self.list.partition_point(|a| a.first <= c) - 1
    }

    pub fn root(&self, mut i: usize) -> usize {
        while let Some(p) = self.list[i].parent {
            i = p;
        }
        i
    }

    /// `AdvancementVisibilityEvaluator.evaluateVisibility` over `root`'s tab: calls
    /// `out(node, visible)` for every node, children first.
    pub fn visibility(&self, root: usize, done: &dyn Fn(usize) -> bool, out: &mut dyn FnMut(usize, bool)) {
        // 0 = no change, 1 = show, 2 = hide.
        let mut stack: Vec<u8> = vec![0, 0, 0];
        self.visit(root, &mut stack, done, out);
    }

    fn visit(&self, i: usize, stack: &mut Vec<u8>, done: &dyn Fn(usize) -> bool, out: &mut dyn FnMut(usize, bool)) -> bool {
        let a = &self.list[i];
        let self_done = done(i);
        let rule = match &a.display {
            None => 2,
            Some(_) if self_done => 1,
            Some(d) if d.hidden => 2,
            Some(_) => 0,
        };
        let mut any_done = self_done;
        stack.push(rule);
        for &c in &a.children {
            any_done |= self.visit(c, stack, done, out);
        }
        let unfinished = || {
            for k in 0..=2 {
                match stack[stack.len() - 1 - k] {
                    1 => return true,
                    2 => return false,
                    _ => {}
                }
            }
            false
        };
        let visible = any_done || unfinished();
        stack.pop();
        out(i, visible);
        any_done
    }
}

// ---------------------------------------------------------------- layout

/// `TreeNodePosition`: the Walker / Buchheim tree layout the advancement screen uses.
struct Pos {
    node: usize,
    parent: Option<usize>,
    prev: Option<usize>,
    child_index: i32,
    children: Vec<usize>,
    ancestor: usize,
    thread: Option<usize>,
    x: i32,
    y: f32,
    modv: f32,
    change: f32,
    shift: f32,
}

struct Layout<'a> {
    tree: &'a Tree,
    p: Vec<Pos>,
}

impl Layout<'_> {
    fn new_pos(&mut self, node: usize, parent: Option<usize>, prev: Option<usize>, child_index: i32, depth: i32) -> usize {
        let me = self.p.len();
        self.p.push(Pos { node, parent, prev, child_index, children: Vec::new(), ancestor: me, thread: None, x: depth, y: -1.0, modv: 0.0, change: 0.0, shift: 0.0 });
        let mut previous = None;
        for &c in &self.tree.list[node].children {
            previous = self.add_child(me, c, previous);
        }
        me
    }

    fn add_child(&mut self, me: usize, node: usize, mut previous: Option<usize>) -> Option<usize> {
        if self.tree.list[node].display.is_some() {
            let idx = self.p[me].children.len() as i32 + 1;
            let x = self.p[me].x + 1;
            let c = self.new_pos(node, Some(me), previous, idx, x);
            self.p[me].children.push(c);
            previous = Some(c);
        } else {
            for &g in &self.tree.list[node].children {
                previous = self.add_child(me, g, previous);
            }
        }
        previous
    }

    fn first_walk(&mut self, v: usize) {
        if self.p[v].children.is_empty() {
            self.p[v].y = match self.p[v].prev {
                Some(s) => self.p[s].y + 1.0,
                None => 0.0,
            };
        } else {
            let mut default_ancestor: Option<usize> = None;
            for c in self.p[v].children.clone() {
                self.first_walk(c);
                default_ancestor = Some(self.apportion(c, default_ancestor.unwrap_or(c)));
            }
            self.execute_shifts(v);
            let ch = &self.p[v].children;
            let mid = (self.p[ch[0]].y + self.p[ch[ch.len() - 1]].y) / 2.0;
            match self.p[v].prev {
                Some(s) => {
                    self.p[v].y = self.p[s].y + 1.0;
                    self.p[v].modv = self.p[v].y - mid;
                }
                None => self.p[v].y = mid,
            }
        }
    }

    fn second_walk(&mut self, v: usize, mod_sum: f32, depth: i32, mut min: f32) -> f32 {
        self.p[v].y += mod_sum;
        self.p[v].x = depth;
        if self.p[v].y < min {
            min = self.p[v].y;
        }
        let m = self.p[v].modv;
        for c in self.p[v].children.clone() {
            min = self.second_walk(c, mod_sum + m, depth + 1, min);
        }
        min
    }

    fn third_walk(&mut self, v: usize, offset: f32) {
        self.p[v].y += offset;
        for c in self.p[v].children.clone() {
            self.third_walk(c, offset);
        }
    }

    fn execute_shifts(&mut self, v: usize) {
        let (mut shift, mut change) = (0.0f32, 0.0f32);
        for &c in self.p[v].children.clone().iter().rev() {
            let n = &mut self.p[c];
            n.y += shift;
            n.modv += shift;
            change += n.change;
            shift += n.shift + change;
        }
    }

    fn previous_or_thread(&self, v: usize) -> Option<usize> {
        self.p[v].thread.or_else(|| self.p[v].children.first().copied())
    }

    fn next_or_thread(&self, v: usize) -> Option<usize> {
        self.p[v].thread.or_else(|| self.p[v].children.last().copied())
    }

    fn apportion(&mut self, v: usize, mut default_ancestor: usize) -> usize {
        let Some(prev) = self.p[v].prev else { return default_ancestor };
        let parent = self.p[v].parent.expect("a sibling has a parent");
        let (mut vir, mut vor, mut vil, mut vol) = (v, v, prev, self.p[parent].children[0]);
        let (mut sir, mut sor) = (self.p[v].modv, self.p[v].modv);
        let mut sil = self.p[vil].modv;
        let mut sol = self.p[vol].modv;
        while let (Some(nl), Some(nr)) = (self.next_or_thread(vil), self.previous_or_thread(vir)) {
            vil = nl;
            vir = nr;
            vol = self.previous_or_thread(vol).expect("left contour");
            vor = self.next_or_thread(vor).expect("right contour");
            self.p[vor].ancestor = v;
            let shift = self.p[vil].y + sil - (self.p[vir].y + sir) + 1.0;
            if shift > 0.0 {
                let a = self.get_ancestor(vil, v, default_ancestor);
                self.move_subtree(a, v, shift);
                sir += shift;
                sor += shift;
            }
            sil += self.p[vil].modv;
            sir += self.p[vir].modv;
            sol += self.p[vol].modv;
            sor += self.p[vor].modv;
        }
        if self.next_or_thread(vil).is_some() && self.next_or_thread(vor).is_none() {
            self.p[vor].thread = self.next_or_thread(vil);
            self.p[vor].modv += sil - sor;
        } else {
            if self.previous_or_thread(vir).is_some() && self.previous_or_thread(vol).is_none() {
                self.p[vol].thread = self.previous_or_thread(vir);
                self.p[vol].modv += sir - sol;
            }
            default_ancestor = v;
        }
        default_ancestor
    }

    fn move_subtree(&mut self, me: usize, right: usize, shift: f32) {
        let subtrees = (self.p[right].child_index - self.p[me].child_index) as f32;
        if subtrees != 0.0 {
            self.p[right].change -= shift / subtrees;
            self.p[me].change += shift / subtrees;
        }
        let r = &mut self.p[right];
        r.shift += shift;
        r.y += shift;
        r.modv += shift;
    }

    fn get_ancestor(&self, me: usize, other: usize, default_ancestor: usize) -> usize {
        let a = self.p[me].ancestor;
        let op = self.p[other].parent.expect("a sibling has a parent");
        if self.p[op].children.contains(&a) { a } else { default_ancestor }
    }
}

fn layout(t: &mut Tree, root: usize) {
    let positions = {
        let mut l = Layout { tree: t, p: Vec::new() };
        let r = l.new_pos(root, None, None, 1, 0);
        l.first_walk(r);
        let y = l.p[r].y;
        let min = l.second_walk(r, 0.0, 0, y);
        if min < 0.0 {
            l.third_walk(r, -min);
        }
        l.p.iter().map(|p| (p.node, p.x as f32, p.y)).collect::<Vec<_>>()
    };
    for (n, x, y) in positions {
        t.list[n].x = x;
        t.list[n].y = y;
    }
}

// ---------------------------------------------------------------- the loaded set

/// The advancements loaded now, for argument parsing (`minecraft:advancement` ids).
pub fn ids() -> &'static RwLock<Arc<HashSet<Arc<str>>>> {
    static IDS: OnceLock<RwLock<Arc<HashSet<Arc<str>>>>> = OnceLock::new();
    IDS.get_or_init(|| RwLock::new(Arc::new(HashSet::new())))
}

/// Whether an advancement with this id is loaded (None before any are).
pub fn exists(id: &str) -> Option<bool> {
    let set = ids().read().clone();
    if set.is_empty() {
        return None;
    }
    Some(set.contains(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adv(id: &str, display: bool) -> Advancement {
        Advancement {
            id: id.into(),
            parent: None,
            children: Vec::new(),
            display: display.then(|| Box::new(Display { icon: ItemStack::default(), title: Text::plain(id), description: Text::empty(), background: None, frame: Frame::Task, show_toast: true, announce: true, hidden: false })),
            criteria: Vec::new(),
            requirements: Vec::new(),
            first: 0,
            rewards: Rewards::default(),
            telemetry: false,
            x: 0.0,
            y: 0.0,
        }
    }

    #[test]
    fn layout_spreads_children() {
        // root -> a, b; a -> c, d; b -> e
        let t = Tree::build(vec![
            (adv("root", true), None),
            (adv("a", true), Some("root".into())),
            (adv("b", true), Some("root".into())),
            (adv("c", true), Some("a".into())),
            (adv("d", true), Some("a".into())),
            (adv("e", true), Some("b".into())),
        ]);
        let p = |id: &str| (t.list[t.get(id).unwrap()].x, t.list[t.get(id).unwrap()].y);
        assert_eq!(p("c"), (2.0, 0.0));
        assert_eq!(p("d"), (2.0, 1.0));
        assert_eq!(p("a"), (1.0, 0.5));
        assert_eq!(p("e"), (2.0, 2.0));
        assert_eq!(p("b"), (1.0, 2.0));
        assert_eq!(p("root"), (0.0, 1.25));
    }

    #[test]
    fn hidden_until_done() {
        let mut t = Tree::build(vec![(adv("root", true), None), (adv("a", true), Some("root".into())), (adv("b", true), Some("a".into())), (adv("c", true), Some("b".into())), (adv("d", true), Some("c".into()))]);
        let mut seen = Vec::new();
        t.visibility(0, &|_| false, &mut |i, v| seen.push((t.list[i].id.clone(), v)));
        // Nothing done: nothing is shown.
        assert!(seen.iter().all(|s| !s.1));
        seen.clear();
        t.visibility(0, &|i| i == 0, &mut |i, v| seen.push((t.list[i].id.clone(), v)));
        let vis: Vec<&str> = seen.iter().filter(|s| s.1).map(|s| &*s.0).collect();
        // Done root: itself and two levels below.
        assert_eq!(vis, vec!["b", "a", "root"]);
        t.list[1].display.as_mut().unwrap().hidden = true;
        seen.clear();
        t.visibility(0, &|i| i == 0, &mut |i, v| seen.push((t.list[i].id.clone(), v)));
        let vis: Vec<&str> = seen.iter().filter(|s| s.1).map(|s| &*s.0).collect();
        assert_eq!(vis, vec!["root"]);
    }
}
