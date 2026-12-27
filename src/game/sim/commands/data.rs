//! NBT paths (vanilla `NbtPathArgument.NbtPath`), command storage, the colored NBT text
//! `/data get` prints (`TextComponentTagVisitor`) and the `/data` command.

use super::*;
use crate::command::args::{NbtPath, PathNode};
use crate::game::mob::decor::display;
use crate::nbt::{Compound, Tag, Want};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// What `/data` and `execute store|if data` read and write.
#[derive(Clone, Debug)]
pub(in crate::game::sim) enum DataTarget {
    Block([i32; 3]),
    Entity(i32),
    Storage(Arc<str>),
}

// ---------------------------------------------------------------- paths

/// Vanilla's partial NBT match (`NbtUtils.compareNbt(pattern, tag, true)`).
fn matches(pattern: &Compound, tag: &Tag) -> bool {
    matches!(tag, Tag::Compound(c) if c.holds(pattern))
}

fn matches_ref(pattern: &Compound, tag: Option<&Tag>) -> bool {
    tag.is_some_and(|t| matches(pattern, t))
}

fn collection_len(t: &Tag) -> Option<usize> {
    Some(match t {
        Tag::List(_, v) => v.len(),
        Tag::ByteArray(v) => v.len(),
        Tag::IntArray(v) => v.len(),
        Tag::LongArray(v) => v.len(),
        _ => return None,
    })
}

fn collection_get(t: &Tag, i: usize) -> Option<Tag> {
    Some(match t {
        Tag::List(_, v) => v.get(i)?.clone(),
        Tag::ByteArray(v) => Tag::Byte(*v.get(i)? as i8),
        Tag::IntArray(v) => Tag::Int(*v.get(i)?),
        Tag::LongArray(v) => Tag::Long(*v.get(i)?),
        _ => return None,
    })
}

fn numeric(t: &Tag) -> Option<f64> {
    match t {
        Tag::Byte(_) | Tag::Short(_) | Tag::Int(_) | Tag::Long(_) | Tag::Float(_) | Tag::Double(_) => t.as_f64(),
        _ => None,
    }
}

/// Put a tag into a list or array at `i` (vanilla `CollectionTag.addTag`); false when an
/// array cannot hold it.
fn collection_insert(t: &mut Tag, i: usize, v: Tag) -> bool {
    match t {
        Tag::List(_, list) => {
            list.insert(i, v);
            true
        }
        Tag::ByteArray(a) => v.byte().is_some_and(|x| {
            a.insert(i, x as u8);
            true
        }),
        Tag::IntArray(a) => v.int().is_some_and(|x| {
            a.insert(i, x as i32);
            true
        }),
        Tag::LongArray(a) => v.long().is_some_and(|x| {
            a.insert(i, x);
            true
        }),
        _ => false,
    }
}

fn collection_set(t: &mut Tag, i: usize, v: Tag) -> bool {
    match t {
        Tag::List(_, list) => {
            list.remove(i);
            collection_insert(t, i, v)
        }
        Tag::ByteArray(a) => v.byte().is_some_and(|x| {
            a[i] = x as u8;
            true
        }),
        Tag::IntArray(a) => v.int().is_some_and(|x| {
            a[i] = x as i32;
            true
        }),
        Tag::LongArray(a) => v.long().is_some_and(|x| {
            a[i] = x;
            true
        }),
        _ => false,
    }
}

fn collection_remove(t: &mut Tag, i: usize) {
    match t {
        Tag::List(_, v) => {
            v.remove(i);
        }
        Tag::ByteArray(v) => {
            v.remove(i);
        }
        Tag::IntArray(v) => {
            v.remove(i);
        }
        Tag::LongArray(v) => {
            v.remove(i);
        }
        _ => {}
    }
}

fn collection_clear(t: &mut Tag) {
    match t {
        Tag::List(_, v) => v.clear(),
        Tag::ByteArray(v) => v.clear(),
        Tag::IntArray(v) => v.clear(),
        Tag::LongArray(v) => v.clear(),
        _ => {}
    }
}

fn resolve_index(index: i32, len: usize) -> Option<usize> {
    let i = if index < 0 { len as i64 + index as i64 } else { index as i64 };
    (0..len as i64).contains(&i).then_some(i as usize)
}

/// An element of a list or number array: arrays hold bare numbers, so theirs are made.
fn element(t: &Tag, i: usize) -> Option<Cow<'_, Tag>> {
    match t {
        Tag::List(_, v) => v.get(i).map(Cow::Borrowed),
        _ => collection_get(t, i).map(Cow::Owned),
    }
}

/// One node's matches below one parent (vanilla `Node.getTag`).
fn node_get<'a>(node: &PathNode, parent: &'a Tag, out: &mut Vec<Cow<'a, Tag>>) {
    match node {
        PathNode::Child(name) => {
            if let Tag::Compound(c) = parent {
                out.extend(c.get(name).map(Cow::Borrowed));
            }
        }
        PathNode::MatchChild(name, pattern) => {
            if let Tag::Compound(c) = parent {
                let v = c.get(name);
                out.extend(v.filter(|_| matches_ref(pattern, v)).map(Cow::Borrowed));
            }
        }
        PathNode::Index(i) => {
            if let Some(len) = collection_len(parent) {
                if let Some(i) = resolve_index(*i, len) {
                    out.extend(element(parent, i));
                }
            }
        }
        PathNode::All => {
            if let Some(len) = collection_len(parent) {
                out.extend((0..len).filter_map(|i| element(parent, i)));
            }
        }
        PathNode::MatchElements(pattern) => {
            if let Tag::List(_, v) = parent {
                out.extend(v.iter().filter(|t| matches(pattern, t)).map(Cow::Borrowed));
            }
        }
        PathNode::MatchRoot(pattern) => {
            if matches!(parent, Tag::Compound(_)) && matches(pattern, parent) {
                out.push(Cow::Borrowed(parent));
            }
        }
    }
}

/// The empty tag a node wants as its parent when `getOrCreate` must make one.
fn preferred_parent(node: &PathNode) -> Tag {
    match node {
        PathNode::Child(_) | PathNode::MatchChild(..) | PathNode::MatchRoot(_) => Tag::Compound(Compound::new()),
        _ => Tag::List(0, Vec::new()),
    }
}

/// Every tag a path finds, without an error for finding nothing (`countMatching` uses
/// the length).
pub(in crate::game::sim) fn path_get<'a>(path: &NbtPath, root: &'a Tag) -> Vec<Cow<'a, Tag>> {
    path_find(path, root).unwrap_or_default()
}

/// Every tag a path finds (vanilla `NbtPath.get`): "Found no elements matching ..." when
/// a node finds nothing.
pub(in crate::game::sim) fn path_get_checked<'a>(path: &NbtPath, root: &'a Tag) -> CResult<Vec<Cow<'a, Tag>>> {
    path_find(path, root).map_err(|i| not_found(path, i))
}

/// The same, or the node that found nothing.
fn path_find<'a>(path: &NbtPath, root: &'a Tag) -> Result<Vec<Cow<'a, Tag>>, usize> {
    let mut cur = vec![Cow::Borrowed(root)];
    let mut next = Vec::new();
    for (i, node) in path.nodes.iter().enumerate() {
        for t in cur.drain(..) {
            // (Below a number made for an array there is nothing.)
            if let Cow::Borrowed(t) = t {
                node_get(node, t, &mut next);
            }
        }
        if next.is_empty() {
            return Err(i);
        }
        std::mem::swap(&mut cur, &mut next);
    }
    Ok(cur)
}

fn not_found(path: &NbtPath, node: usize) -> CmdError {
    let end = path.ends.get(node).copied().unwrap_or(usize::MAX);
    CmdError::tr("arguments.nbtpath.nothing_found", vec![t(path.text.chars().take(end).collect::<String>())])
}

/// Walk to every parent of the last node, making missing parents on the way (vanilla
/// `getOrCreateParents`), and run `f` on each. Fails like `get` when a level is empty.
fn with_parents(path: &NbtPath, root: &mut Tag, f: &mut dyn FnMut(&mut Tag) -> CResult<i32>) -> CResult<i32> {
    let n = path.nodes.len();
    let mut reached = vec![0usize; n];
    let mut total = 0;
    walk(&path.nodes, 0, n - 1, root, &mut reached, &mut total, f)?;
    if n > 1 {
        if let Some(i) = reached[..n - 1].iter().position(|&c| c == 0) {
            return Err(not_found(path, i));
        }
    }
    Ok(total)
}

/// Visit the matches of `nodes[i]` below `t` (creating them), down to depth `last`.
fn walk(nodes: &[PathNode], i: usize, last: usize, t: &mut Tag, reached: &mut [usize], total: &mut i32, f: &mut dyn FnMut(&mut Tag) -> CResult<i32>) -> CResult<()> {
    if i == last {
        *total += f(t)?;
        return Ok(());
    }
    let child = || preferred_parent(&nodes[i + 1]);
    match &nodes[i] {
        PathNode::Child(name) => {
            if let Tag::Compound(c) = t {
                if c.get(name).is_none() {
                    c.insert(name.clone(), child());
                }
                reached[i] += 1;
                walk(nodes, i + 1, last, c.get_mut(name).unwrap(), reached, total, f)?;
            }
        }
        PathNode::MatchChild(name, pattern) => {
            if let Tag::Compound(c) = t {
                match c.get(name) {
                    None => c.insert(name.clone(), Tag::Compound(pattern.clone())),
                    Some(v) if !matches(pattern, v) => return Ok(()),
                    _ => {}
                }
                reached[i] += 1;
                walk(nodes, i + 1, last, c.get_mut(name).unwrap(), reached, total, f)?;
            }
        }
        PathNode::Index(idx) => {
            if let Some(len) = collection_len(t) {
                if let Some(j) = resolve_index(*idx, len) {
                    reached[i] += 1;
                    if let Tag::List(_, v) = t {
                        walk(nodes, i + 1, last, &mut v[j], reached, total, f)?;
                    }
                }
            }
        }
        PathNode::All => {
            if let Some(len) = collection_len(t) {
                if len == 0 {
                    if collection_insert(t, 0, child()) {
                        reached[i] += 1;
                        if let Tag::List(_, v) = t {
                            walk(nodes, i + 1, last, &mut v[0], reached, total, f)?;
                        }
                    }
                } else {
                    reached[i] += len;
                    if let Tag::List(_, v) = t {
                        for e in v.iter_mut() {
                            walk(nodes, i + 1, last, e, reached, total, f)?;
                        }
                    }
                }
            }
        }
        PathNode::MatchElements(pattern) => {
            if let Tag::List(_, v) = t {
                let hits: Vec<usize> = (0..v.len()).filter(|&j| matches(pattern, &v[j])).collect();
                if hits.is_empty() {
                    let end = v.len();
                    collection_insert(t, end, Tag::Compound(pattern.clone()));
                    if let Tag::List(_, v) = t {
                        let j = v.len() - 1;
                        reached[i] += 1;
                        walk(nodes, i + 1, last, &mut v[j], reached, total, f)?;
                    }
                } else if let Tag::List(_, v) = t {
                    reached[i] += hits.len();
                    for j in hits {
                        walk(nodes, i + 1, last, &mut v[j], reached, total, f)?;
                    }
                }
            }
        }
        PathNode::MatchRoot(pattern) => {
            if matches!(t, Tag::Compound(_)) && matches(pattern, t) {
                reached[i] += 1;
                walk(nodes, i + 1, last, t, reached, total, f)?;
            }
        }
    }
    Ok(())
}

/// The last node's `setTag` on one parent.
fn node_set(node: &PathNode, parent: &mut Tag, value: &Tag) -> i32 {
    match node {
        PathNode::Child(name) => {
            if let Tag::Compound(c) = parent {
                let changed = c.get(name) != Some(value);
                c.insert(name.clone(), value.clone());
                return changed as i32;
            }
            0
        }
        PathNode::MatchChild(name, pattern) => {
            if let Tag::Compound(c) = parent {
                if matches_ref(pattern, c.get(name)) && c.get(name) != Some(value) {
                    c.insert(name.clone(), value.clone());
                    return 1;
                }
            }
            0
        }
        PathNode::Index(i) => {
            let Some(len) = collection_len(parent) else { return 0 };
            let Some(j) = resolve_index(*i, len) else { return 0 };
            if collection_get(parent, j).as_ref() != Some(value) && collection_set(parent, j, value.clone()) {
                1
            } else {
                0
            }
        }
        PathNode::All => {
            let Some(len) = collection_len(parent) else { return 0 };
            if len == 0 {
                return collection_insert(parent, 0, value.clone()) as i32;
            }
            let same = (0..len).filter(|&j| collection_get(parent, j).as_ref() == Some(value)).count();
            let changed = len - same;
            if changed == 0 {
                return 0;
            }
            collection_clear(parent);
            if !collection_insert(parent, 0, value.clone()) {
                return 0;
            }
            for j in 1..len {
                collection_insert(parent, j, value.clone());
            }
            changed as i32
        }
        PathNode::MatchElements(pattern) => {
            let Tag::List(_, v) = parent else { return 0 };
            if v.is_empty() {
                collection_insert(parent, 0, value.clone());
                return 1;
            }
            let mut changed = 0;
            for j in 0..v.len() {
                let Tag::List(_, v) = &*parent else { break };
                let cur = &v[j];
                if matches(pattern, cur) && cur != value && collection_set(parent, j, value.clone()) {
                    changed += 1;
                }
            }
            changed
        }
        PathNode::MatchRoot(_) => 0,
    }
}

/// The last node's `removeTag` on one parent.
fn node_remove(node: &PathNode, parent: &mut Tag) -> i32 {
    match node {
        PathNode::Child(name) => match parent {
            Tag::Compound(c) => c.remove(name).is_some() as i32,
            _ => 0,
        },
        PathNode::MatchChild(name, pattern) => match parent {
            Tag::Compound(c) if matches_ref(pattern, c.get(name)) => {
                c.remove(name);
                1
            }
            _ => 0,
        },
        PathNode::Index(i) => {
            let Some(len) = collection_len(parent) else { return 0 };
            let Some(j) = resolve_index(*i, len) else { return 0 };
            collection_remove(parent, j);
            1
        }
        PathNode::All => {
            let len = collection_len(parent).unwrap_or(0);
            collection_clear(parent);
            len as i32
        }
        PathNode::MatchElements(pattern) => {
            let Tag::List(_, v) = parent else { return 0 };
            let before = v.len();
            v.retain(|e| !matches(pattern, e));
            (before - v.len()) as i32
        }
        PathNode::MatchRoot(_) => 0,
    }
}

/// Deeper than vanilla allows (512 levels).
fn too_deep(t: &Tag, depth: usize) -> bool {
    if depth >= 512 {
        return true;
    }
    match t {
        Tag::Compound(c) => c.0.iter().any(|(_, v)| too_deep(v, depth + 1)),
        Tag::List(_, v) => v.iter().any(|e| too_deep(e, depth + 1)),
        _ => false,
    }
}

/// `NbtPath.set`: the number of tags changed.
pub(in crate::game::sim) fn path_set(path: &NbtPath, root: &mut Tag, value: Tag) -> CResult<i32> {
    if too_deep(&value, path.nodes.len()) {
        return Err(CmdError::key("arguments.nbtpath.too_deep"));
    }
    let last = path.nodes.last().expect("a path has nodes");
    with_parents(path, root, &mut |p| Ok(node_set(last, p, &value)))
}

/// `NbtPath.remove`: the number of tags removed (no parents are made).
pub(in crate::game::sim) fn path_remove(path: &NbtPath, root: &mut Tag) -> i32 {
    fn go(nodes: &[PathNode], t: &mut Tag) -> i32 {
        if nodes.len() == 1 {
            return node_remove(&nodes[0], t);
        }
        let node = &nodes[0];
        let rest = &nodes[1..];
        match node {
            PathNode::Child(name) => match t {
                Tag::Compound(c) => c.get_mut(name).map_or(0, |v| go(rest, v)),
                _ => 0,
            },
            PathNode::MatchChild(name, pattern) => match t {
                Tag::Compound(c) if matches_ref(pattern, c.get(name)) => go(rest, c.get_mut(name).unwrap()),
                _ => 0,
            },
            PathNode::Index(i) => match t {
                Tag::List(_, v) => resolve_index(*i, v.len()).map_or(0, |j| go(rest, &mut v[j])),
                _ => 0,
            },
            PathNode::All => match t {
                Tag::List(_, v) => v.iter_mut().map(|e| go(rest, e)).sum(),
                _ => 0,
            },
            PathNode::MatchElements(pattern) => match t {
                Tag::List(_, v) => v.iter_mut().filter(|e| matches(pattern, e)).map(|e| go(rest, e)).sum(),
                _ => 0,
            },
            PathNode::MatchRoot(pattern) => {
                if matches!(t, Tag::Compound(_)) && matches(pattern, t) {
                    go(rest, t)
                } else {
                    0
                }
            }
        }
    }
    go(&path.nodes, root)
}

/// `getOrCreate` then run `f` on every tag the full path finds (made with `default`
/// when missing).
/// Calls `f` for one element. (That of an array is made anew for each who asks.)
fn in_collection(t: &mut Tag, i: usize, f: &mut dyn FnMut(&mut Tag) -> CResult<i32>) -> CResult<i32> {
    match t {
        Tag::List(_, v) => f(&mut v[i]),
        t => collection_get(t, i).map_or(Ok(0), |mut e| f(&mut e)),
    }
}

fn path_each(path: &NbtPath, root: &mut Tag, default: Tag, f: &mut dyn FnMut(&mut Tag) -> CResult<i32>) -> CResult<i32> {
    let last = path.nodes.last().unwrap().clone();
    with_parents(path, root, &mut |p| {
        let mut n = 0;
        match &last {
            PathNode::Child(name) => {
                if let Tag::Compound(c) = p {
                    if c.get(name).is_none() {
                        c.insert(name.clone(), default.clone());
                    }
                    n += f(c.get_mut(name).unwrap())?;
                }
            }
            PathNode::MatchChild(name, pattern) => {
                if let Tag::Compound(c) = p {
                    match c.get(name) {
                        None => c.insert(name.clone(), Tag::Compound(pattern.clone())),
                        Some(v) if !matches(pattern, v) => return Ok(0),
                        _ => {}
                    }
                    n += f(c.get_mut(name).unwrap())?;
                }
            }
            PathNode::Index(i) => {
                if let Some(j) = collection_len(p).and_then(|len| resolve_index(*i, len)) {
                    n += in_collection(p, j, f)?;
                }
            }
            PathNode::All => {
                if let Some(len) = collection_len(p) {
                    if len == 0 {
                        collection_insert(p, 0, default.clone());
                    }
                    for j in 0..collection_len(p).unwrap_or(0) {
                        n += in_collection(p, j, f)?;
                    }
                }
            }
            PathNode::MatchElements(pattern) => {
                if let Tag::List(_, v) = p {
                    let hits: Vec<usize> = (0..v.len()).filter(|&j| matches(pattern, &v[j])).collect();
                    if hits.is_empty() {
                        let end = v.len();
                        collection_insert(p, end, Tag::Compound(pattern.clone()));
                        if let Tag::List(_, v) = p {
                            n += f(&mut v[end])?;
                        }
                    } else {
                        for j in hits {
                            if let Tag::List(_, v) = p {
                                n += f(&mut v[j])?;
                            }
                        }
                    }
                }
            }
            PathNode::MatchRoot(pattern) => {
                if matches(pattern, p) {
                    n += f(p)?;
                }
            }
        }
        Ok(n)
    })
}

/// `NbtPath.insert`: put `values` into every list the path finds, at `index` (negative
/// counts from the end, -1 = append).
pub(in crate::game::sim) fn path_insert(path: &NbtPath, root: &mut Tag, index: i32, values: &[Tag]) -> CResult<i32> {
    if values.iter().any(|v| too_deep(v, path.nodes.len())) {
        return Err(CmdError::key("arguments.nbtpath.too_deep"));
    }
    path_each(path, root, Tag::List(0, Vec::new()), &mut |target| {
        let Some(len) = collection_len(target) else {
            return Err(CmdError::tr("commands.data.modify.expected_list", vec![t(crate::command::snbt::to_snbt(target))]));
        };
        let mut at = if index < 0 { len as i64 + index as i64 + 1 } else { index as i64 };
        let mut modified = false;
        for v in values {
            if at < 0 || at > collection_len(target).unwrap_or(0) as i64 {
                return Err(CmdError::tr("commands.data.modify.invalid_index", vec![t(at)]));
            }
            if collection_insert(target, at as usize, v.clone()) {
                at += 1;
                modified = true;
            }
        }
        Ok(modified as i32)
    })
}

/// Put `values` at the end of every list the path finds, a new one if there is none. (Of an item
/// modifier: `CopyCustomDataFunction.MergeStrategy.APPEND`.)
pub(super) fn path_append(path: &NbtPath, root: &mut Tag, values: &[Tag]) -> CResult<i32> {
    path_each(path, root, Tag::List(0, Vec::new()), &mut |target| {
        for v in values {
            let end = collection_len(target).unwrap_or(0);
            if matches!(target, Tag::List(..)) {
                collection_insert(target, end, v.clone());
            }
        }
        Ok(1)
    })
}

/// Merge `values` into every compound the path finds, a new one if there is none.
pub(super) fn path_merge(path: &NbtPath, root: &mut Tag, values: &[Tag]) -> CResult<i32> {
    path_each(path, root, Tag::Compound(Compound::new()), &mut |target| {
        if let Tag::Compound(into) = target {
            values.iter().filter_map(Tag::as_compound).for_each(|v| merge(into, v));
        }
        Ok(1)
    })
}

/// Vanilla `CompoundTag.merge`: nested compounds merge, everything else is replaced.
pub(in crate::game::sim) fn merge(into: &mut Compound, from: &Compound) {
    for (k, v) in &from.0 {
        match (into.get_mut(k), v) {
            (Some(Tag::Compound(a)), Tag::Compound(b)) => merge(a, b),
            _ => into.insert(k.clone(), v.clone()),
        }
    }
}

/// `merge`, and whether anything is different now.
fn merge_in(into: &mut Compound, from: &Compound) -> bool {
    let mut changed = false;
    for (k, v) in &from.0 {
        changed |= match (into.get_mut(k), v) {
            (Some(Tag::Compound(a)), Tag::Compound(b)) => merge_in(a, b),
            (Some(a), b) if a == b => false,
            _ => {
                into.insert(k.clone(), v.clone());
                true
            }
        };
    }
    changed
}

/// A tag as `data modify ... string` reads it: a string's value, a number's SNBT.
fn as_text(t: &Tag) -> CResult<String> {
    match t {
        Tag::String(s) => Ok(s.clone()),
        _ if numeric(t).is_some() => Ok(crate::command::snbt::to_snbt(t)),
        _ => Err(CmdError::tr("commands.data.modify.expected_value", vec![Text::plain(crate::command::snbt::to_snbt(t))])),
    }
}

// ---------------------------------------------------------------- pretty NBT text

const KEY: &str = "aqua";
const STRING: &str = "green";
const NUMBER: &str = "gold";
const SUFFIX: &str = "red";

struct Pretty {
    parts: Vec<Tag>,
    depth: usize,
}

impl Pretty {
    fn lit(&mut self, s: &str) {
        self.parts.push(Tag::String(s.to_string()));
    }
    fn lits(&mut self, all: &[&str]) {
        all.iter().for_each(|s| self.lit(s));
    }
    fn styled(&mut self, s: &str, color: &str) {
        self.parts.push(Tag::Compound(Text::plain(s).color(color).into_compound()));
    }
    fn num(&mut self, v: String, suffix: &str) {
        self.styled(&v, NUMBER);
        if !suffix.is_empty() {
            self.styled(suffix, SUFFIX);
        }
    }
    fn quoted(&mut self, s: &str, color: &str) {
        let q = crate::command::snbt::quote_and_escape(s);
        let (open, rest) = q.split_at(1);
        self.lit(open);
        self.styled(&rest[..rest.len() - 1], color);
        self.lit(open);
    }
    fn array(&mut self, prefix: &str, items: Vec<(String, &str)>) {
        self.lit("[");
        self.styled(prefix, SUFFIX);
        self.lit(";");
        let n = items.len();
        for (i, (v, suffix)) in items.into_iter().take(128).enumerate() {
            self.lit(" ");
            self.num(v, suffix);
            if i != n - 1 {
                self.lit(",");
            }
        }
        if n > 128 {
            self.styled("<...>", "gray");
        }
        self.lit("]");
    }
    fn visit(&mut self, t: &Tag) {
        use crate::command::snbt::java_float;
        match t {
            Tag::String(s) => self.quoted(s, STRING),
            Tag::Byte(v) => self.num(v.to_string(), "b"),
            Tag::Short(v) => self.num(v.to_string(), "s"),
            Tag::Int(v) => self.num(v.to_string(), ""),
            Tag::Long(v) => self.num(v.to_string(), "L"),
            Tag::Float(v) => self.num(java_float(crate::command::snbt::tag_zero(*v as f64), true), "f"),
            Tag::Double(v) => self.num(java_float(crate::command::snbt::tag_zero(*v), false), "d"),
            Tag::ByteArray(v) => self.array("B", v.iter().map(|x| ((*x as i8).to_string(), "b")).collect()),
            Tag::IntArray(v) => self.array("I", v.iter().map(|x| (x.to_string(), "")).collect()),
            Tag::LongArray(v) => self.array("L", v.iter().map(|x| (x.to_string(), "L")).collect()),
            Tag::List(_, v) => {
                if v.is_empty() {
                    self.lits(&["[", "]"]);
                } else if self.depth >= 64 {
                    self.lit("[");
                    self.styled("<...>", "gray");
                    self.lit("]");
                } else {
                    let wrap = v.len() < 8 && v.iter().any(|e| numeric(e).is_none());
                    self.lit("[");
                    let n = v.len();
                    let limit = if wrap { 128 } else { usize::MAX };
                    for (i, e) in v.iter().take(limit).enumerate() {
                        if !wrap && i != 0 {
                            self.lits(&[",", " "]);
                        }
                        if wrap {
                            self.lit(""); // (the indentation: none, but a part of its own)
                        }
                        self.depth += 1;
                        self.visit(e);
                        self.depth -= 1;
                        if wrap && i != n - 1 {
                            self.lits(&[",", " "]);
                        }
                    }
                    if wrap && n > 128 {
                        self.lit("");
                        self.styled("<...>", "gray");
                    }
                    self.lit("]");
                }
            }
            Tag::Compound(c) => {
                if c.0.is_empty() {
                    self.lits(&["{", "}"]);
                } else if self.depth >= 64 {
                    self.lit("{");
                    self.styled("<...>", "gray");
                    self.lit("}");
                } else {
                    self.lit("{");
                    let n = c.0.len();
                    // In the order of vanilla's hash map.
                    let mut entries: Vec<&(String, Tag)> = c.0.iter().collect();
                    crate::nbt::java_hash_sort(&mut entries, crate::nbt::java_table_size(n), |(k, _)| crate::nbt::java_string_hash(k));
                    for (i, (k, v)) in entries.into_iter().enumerate() {
                        self.lit("");
                        if !k.is_empty() && k.chars().all(|ch| ch.is_ascii_alphanumeric() || "._+-".contains(ch)) {
                            self.styled(k, KEY);
                        } else {
                            // A part with its own parts here.
                            let q = crate::command::snbt::quote_and_escape(k);
                            let (open, rest) = q.split_at(1);
                            let name = Text::plain(open).append(Text::plain(&rest[..rest.len() - 1]).color(KEY)).append(Text::plain(open));
                            self.parts.push(Tag::Compound(name.into_compound()));
                        }
                        self.lits(&[":", " "]);
                        self.depth += 1;
                        self.visit(v);
                        self.depth -= 1;
                        if i != n - 1 {
                            self.lits(&[",", " "]);
                        }
                    }
                    self.lit("}");
                }
            }
        }
    }
}

/// `NbtUtils.toPrettyComponent`: the colored NBT text chat shows.
pub(in crate::game::sim) fn pretty(t: &Tag) -> Text {
    let mut p = Pretty { parts: Vec::new(), depth: 0 };
    p.visit(t);
    let mut c = Compound::new();
    c.insert("text", Tag::String(String::new()));
    // Plain strings and compounds may not share one list: wrap the strings.
    let parts = p.parts.into_iter().map(|t| match t {
        Tag::String(s) => Tag::Compound(Text::plain(s).into_compound()),
        t => t,
    });
    c.insert("extra", Tag::List(10, parts.collect()));
    Text(Tag::Compound(c))
}

/// The same text without its colours (`TextComponentTagVisitor.PlainStyling`).
pub(in crate::game::sim) fn pretty_plain(t: &Tag) -> Text {
    let Tag::Compound(mut c) = pretty(t).0 else { return Text::empty() };
    if let Some(Tag::List(_, parts)) = c.get_mut("extra") {
        for p in parts.iter_mut() {
            if let Tag::Compound(p) = p {
                p.remove("color");
            }
        }
    }
    Text(Tag::Compound(c))
}

// ---------------------------------------------------------------- command storage

/// Vanilla `CommandStorage`: `data/<namespace>/command_storage.dat` per namespace.
pub(in crate::game::sim) struct Storage {
    dir: std::path::PathBuf,
    /// namespace -> path -> contents (a compound each).
    spaces: BTreeMap<String, BTreeMap<String, Tag>>,
    dirty: std::collections::BTreeSet<String>,
}

impl Storage {
    pub fn load(world_dir: &std::path::Path) -> Storage {
        let dir = world_dir.join("data");
        let mut spaces = BTreeMap::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let ns = e.file_name().to_string_lossy().into_owned();
                let file = e.path().join("command_storage.dat");
                let Ok(root) = crate::world::read_gzip_nbt(&file) else { continue };
                let mut map = BTreeMap::new();
                if let Some(contents) = root.compound("data").and_then(|d| d.compound("contents")) {
                    for (k, v) in contents.0.iter().filter(|(_, v)| matches!(v, Tag::Compound(_))) {
                        map.insert(k.clone(), v.clone());
                    }
                }
                spaces.insert(ns, map);
            }
        }
        Storage { dir, spaces, dirty: Default::default() }
    }

    /// What a storage holds: an empty compound if there is none.
    pub fn get(&self, id: &str) -> &Tag {
        static NONE: Tag = Tag::Compound(Compound::new());
        let (ns, path) = split_id(id);
        self.spaces.get(ns).and_then(|m| m.get(path)).unwrap_or(&NONE)
    }

    /// Change a storage where it is: `f` says how many tags it changed. A storage that was there
    /// is changed as a path is followed, also when that comes to nothing in the end; a new one
    /// is only kept when something was, or `always`. (Vanilla works on the compound in the map, too.)
    fn change(&mut self, id: &str, always: bool, f: impl FnOnce(&mut Tag) -> CResult<i32>) -> CResult<i32> {
        let (ns, path) = split_id(id);
        if let Some(root) = self.spaces.get_mut(ns).and_then(|m| m.get_mut(path)) {
            let n = f(root);
            let empty = root.as_compound().is_none_or(|c| c.0.is_empty());
            if empty && let Some(m) = self.spaces.get_mut(ns) {
                m.remove(path);
            }
            self.stained(ns);
            return n;
        }
        let mut root = Tag::Compound(Compound::new());
        let n = f(&mut root)?;
        if (n > 0 || always) && root.as_compound().is_some_and(|c| !c.0.is_empty()) {
            self.spaces.entry(ns.to_string()).or_default().insert(path.to_string(), root);
            self.stained(ns);
        }
        Ok(n)
    }

    fn stained(&mut self, ns: &str) {
        if !self.dirty.contains(ns) {
            self.dirty.insert(ns.to_string());
        }
    }

    /// Every storage id, for suggestions.
    pub fn keys(&self) -> Vec<String> {
        self.spaces.iter().flat_map(|(ns, m)| m.keys().map(move |p| format!("{ns}:{p}"))).collect()
    }

    pub fn save(&mut self) {
        for ns in std::mem::take(&mut self.dirty) {
            let Some(m) = self.spaces.get(&ns) else { continue };
            let mut contents = Compound::new();
            for (k, v) in m {
                contents.insert(k.clone(), v.clone());
            }
            let mut data = Compound::new();
            data.insert("contents", Tag::Compound(contents));
            let mut root = Compound::new();
            root.insert("data", Tag::Compound(data));
            root.insert("DataVersion", Tag::Int(crate::data::generated::DATA_VERSION));
            let dir = self.dir.join(&ns);
            let _ = std::fs::create_dir_all(&dir);
            if let Err(e) = crate::world::write_gzip_nbt(&dir.join("command_storage.dat"), &root) {
                log::warn!("could not save command storage {ns}: {e}");
            }
        }
    }
}

fn split_id(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("minecraft", id))
}

// ---------------------------------------------------------------- targets and /data

/// A block entity's data with the fields vanilla always writes, at their defaults where Flint has not
/// stored them.
fn with_defaults(mut c: Compound, state: u16) -> Compound {
    // Containers whose `saveAdditional` always writes the list (`saveAllItems` with
    // `alwaysPutTag`), unless a loot table is still waiting.
    const ALWAYS_ITEMS: [&str; 14] = ["chest", "trapped_chest", "barrel", "dispenser", "dropper", "hopper", "furnace", "blast_furnace", "smoker", "brewing_stand", "crafter", "chiseled_bookshelf", "campfire", "shelf"];
    let id = c.str("id").map(|i| i.strip_prefix("minecraft:").unwrap_or(i).to_string()).unwrap_or_default();
    if c.get("Items").is_none() && c.get("LootTable").is_none() && ALWAYS_ITEMS.contains(&id.as_str()) {
        c.insert("Items", Tag::List(0, Vec::new()));
    }
    let empty = || Tag::List(0, Vec::new());
    // A `VibrationSystem.Data` that has heard nothing.
    let quiet = || {
        let (mut listener, mut selector) = (Compound::new(), Compound::new());
        selector.insert("tick", Tag::Long(-1));
        listener.insert("event_delay", Tag::Int(0));
        listener.insert("selector", Tag::Compound(selector));
        Tag::Compound(listener)
    };
    fn compound(of: &[(&str, Tag)]) -> Tag {
        let mut c = Compound::new();
        for (k, v) in of {
            c.insert(*k, v.clone());
        }
        Tag::Compound(c)
    }
    let vault = || compound(&[("key_item", compound(&[("id", Tag::String("minecraft:trial_key".into())), ("count", Tag::Int(1))]))]);
    let unloaded = || {
        compound(&[
            ("size", Tag::IntArray(vec![0; 3])),
            ("rotation", Tag::String("none".into())),
            ("ignore_entities", Tag::Byte(0)),
            ("status", Tag::String("cleared".into())),
        ])
    };
    let defaults: &[(&str, fn() -> Tag)] = match id.as_str() {
        "end_gateway" => &[("Age", || Tag::Long(0))],
        "vault" => &[("config", vault), ("shared_data", || Tag::Compound(Compound::new())), ("server_data", || Tag::Compound(Compound::new()))],
        "test_block" => &[("powered", || Tag::Byte(0)), ("message", || Tag::String(String::new()))],
        "test_instance_block" => &[("data", unloaded)],
        "shelf" => &[("align_items_to_bottom", || Tag::Byte(0))],
        "sign" | "hanging_sign" => &[("front_text", crate::game::container::blank_side), ("back_text", crate::game::container::blank_side), ("is_waxed", || Tag::Byte(0))],
        "beacon" => &[("Levels", || Tag::Int(0))],
        "beehive" => &[("bees", empty)],
        "potent_sulfur" => &[("countdown", || Tag::Int(-1))],
        "sculk_catalyst" => &[("cursors", empty)],
        "sculk_sensor" | "calibrated_sculk_sensor" => &[("last_vibration_frequency", || Tag::Int(0)), ("listener", quiet)],
        "sculk_shrieker" => &[("warning_level", || Tag::Int(0)), ("listener", quiet)],
        "hopper" => &[("TransferCooldown", || Tag::Int(-1))],
        "furnace" | "blast_furnace" | "smoker" => &[
            ("cooking_time_spent", || Tag::Int(0)),
            ("cooking_total_time", || Tag::Int(0)),
            ("lit_time_remaining", || Tag::Int(0)),
            ("lit_total_time", || Tag::Int(0)),
            ("speed_multiplier", || Tag::Float(1.0)),
            ("RecipesUsed", || Tag::Compound(Compound::new())),
        ],
        "brewing_stand" => &[
            ("BrewTime", || Tag::Int(0)),
            ("total_brew_time", || Tag::Int(0)),
            ("Fuel", || Tag::Int(0)),
            ("total_fuel", || Tag::Int(0)),
            ("speed_multiplier", || Tag::Float(1.0)),
        ],
        "crafter" => &[("crafting_ticks_remaining", || Tag::Int(0)), ("disabled_slots", || Tag::IntArray(Vec::new()))],
        "chiseled_bookshelf" => &[("last_interacted_slot", || Tag::Int(-1))],
        // Flint stores a comparator's output once it first changes.
        "comparator" => &[("OutputSignal", || Tag::Int(0))],
        "campfire" => &[("CookingTimes", || Tag::IntArray(vec![0; 4])), ("CookingTotalTimes", || Tag::IntArray(vec![0; 4]))],
        _ => &[],
    };
    for (k, v) in defaults {
        if c.get(k).is_none() {
            c.insert(*k, v());
        }
    }
    if id == "mob_spawner" {
        for (k, v) in crate::game::spawner::MobSpawner::load(Some(&c)).save().0 {
            if c.get(&k).is_none() {
                c.insert(k, v);
            }
        }
    }
    if id == "test_block" && c.get("mode").is_none() {
        c.insert("mode", Tag::String(registry().prop(state, "mode").unwrap_or("start").into()));
    }
    // (`CrafterBlock.newBlockEntity`: a new one goes by its block.)
    if id == "crafter" && c.get("triggered").is_none() {
        c.insert("triggered", Tag::Int(crate::game::kind::get_bool(state, "triggered") as i32));
    }
    if id == "command_block" {
        super::cmdblock::data_defaults(&mut c);
    }
    if matches!(id.as_str(), "structure_block" | "jigsaw") {
        super::structblock::data_defaults(&mut c, state);
    }
    c
}

fn in_java_order(mut c: Compound) -> Compound {
    // Vanilla's insertion order (it decides the order of keys sharing a hash bucket):
    // the block entity's own fields, its components, then id and position. Furnaces write their
    // timers before the items.
    if c.get("components").is_none() {
        c.insert("components", Tag::Compound(Compound::new()));
    }
    const LAST: [&str; 6] = ["Items", "components", "id", "x", "y", "z"];
    c.0.sort_by_key(|(k, _)| LAST.iter().position(|l| l == k).map_or(0, |i| i + 1));
    let mut t = Tag::Compound(c);
    crate::nbt::java_map_order(&mut t);
    let Tag::Compound(c) = t else { unreachable!() };
    c
}

impl Sim {
    /// The block, entity or storage a `/data` argument names. `kind` is the literal before
    /// it ("block", "entity" or "storage") and `name` the argument's name.
    pub(in crate::game::sim) fn data_target(&mut self, a: &Args, kind: &str, name: &str, src: &Source) -> CResult<DataTarget> {
        match kind {
            "block" => {
                let pos = self.arg_loaded_pos(a, name, src)?;
                self.store_live_block(pos);
                if !self.world.has_block_entity(pos[0], pos[1], pos[2]) {
                    return Err(CmdError::key("commands.data.block.invalid"));
                }
                Ok(DataTarget::Block(pos))
            }
            "entity" => Ok(DataTarget::Entity(self.arg_entity(a, name, src)?)),
            _ => Ok(DataTarget::Storage(if let Some(Arg::Id(id)) = a.get(name) { id.clone() } else { "minecraft:".into() })),
        }
    }

    /// `BlockEntity.setChanged`, once a command or a template has given a block its data: comparators look
    /// again. A fire beside a hive drives the bees out before, a shelf is heard after.
    pub(in crate::game::sim) fn data_put(&mut self, pos: [i32; 3]) {
        let state = self.bs(pos);
        if super::super::hives::is_hive(state) && self.fire_beside(pos) {
            self.empty_hive_of_bees(pos, state, None, super::super::hives::Release::Emergency);
        }
        if registry().is_custom(state) {
            self.plugin_contents_changed(pos);
        }
        // (Also those that read nothing from such a block: a banner's data make a comparator on nothing pop off.)
        self.update_neighbour_for_output_signal(pos, crate::game::kind::block(state));
        if crate::data::block_entities::of_block(registry().block_of(state).name) == Some("shelf") {
            self.shelf_heard(pos);
        }
    }

    /// Whether `data_put` would do anything there.
    pub(super) fn data_put_heard(&self, pos: [i32; 3], ty: &str) -> bool {
        matches!(ty, "shelf" | "beehive") || registry().is_custom(self.bs(pos)) || self.comparator_beside(pos)
    }

    /// `BeehiveBlockEntity.isFireNearby`.
    fn fire_beside(&self, pos: [i32; 3]) -> bool {
        let fire = crate::game::kind::block(crate::game::kind::default_state("fire"));
        (0..27).any(|i| crate::game::kind::block(self.bs([pos[0] + i % 3 - 1, pos[1] + i / 9 - 1, pos[2] + i / 3 % 3 - 1])) == fire)
    }

    /// A block entity's full data (with id and position), flushing an open container first.
    /// A block entity's data as vanilla's `saveWithFullMetadata` gives it: with its
    /// (possibly empty) components, keys in Java `HashMap` order.
    pub(in crate::game::sim) fn block_entity_data(&mut self, pos: [i32; 3]) -> Option<Compound> {
        self.store_live_block(pos);
        self.block_entity_view(pos)
    }

    /// The same with only one of its fields in it.
    fn block_entity_field(&mut self, pos: [i32; 3], field: &str) -> Option<Compound> {
        self.store_live_block(pos);
        let mut c = self.block_entity_filled(pos)?;
        let v = c.remove(field).or_else(|| (field == "components").then(|| Tag::Compound(Compound::new())));
        let mut one = Tag::Compound(Compound::of(v.into_iter().map(|v| (field.to_string(), v)).collect()));
        crate::nbt::java_map_order(&mut one);
        let Tag::Compound(one) = one else { unreachable!() };
        #[cfg(test)]
        assert_eq!(format!("{:?}", one.get(field)), format!("{:?}", self.block_entity_view(pos).unwrap().get(field)), "{field} asked for alone");
        Some(one)
    }

    /// Whether a block entity has all of this data.
    pub(super) fn block_entity_has(&mut self, pos: [i32; 3], wanted: &Compound) -> bool {
        self.store_live_block(pos);
        let Some(mut c) = self.block_entity_filled(pos) else { return false };
        if c.get("components").is_none() {
            c.insert("components", Tag::Compound(Compound::new()));
        }
        c.holds(wanted)
    }

    /// Writes back what a block at work keeps beside its data.
    pub(in crate::game::sim) fn store_live_block(&mut self, pos: [i32; 3]) {
        if self.containers.contains_key(&pos) {
            self.store_container(pos, false);
        }
        // A working spawner, trial spawner or vault writes its countdowns back first.
        self.flush_spawner(pos);
        // And a sculk block what it last heard.
        self.store_listener(pos);
    }

    /// The data of a block for another one that is to have the same.
    pub(in crate::game::sim) fn data_to_copy(&mut self, pos: [i32; 3]) -> Option<Compound> {
        self.store_live_block(pos);
        let mut c = self.world.block_entity(pos[0], pos[1], pos[2])?;
        // (A new jigsaw's joint turns, one whose data says nothing of it goes by its block.)
        super::structblock::data_defaults(&mut c, self.bs(pos));
        if c.str("id") == Some("minecraft:end_gateway") {
            self.gateway_as_it_is(pos, &mut c);
        }
        Some(c)
    }

    /// The same without writing anything back first: what a reader that may not change
    /// the world sees (an `nbt` text component). A running spawner shows what was last stored.
    pub(in crate::game::sim) fn block_entity_view(&self, pos: [i32; 3]) -> Option<Compound> {
        self.block_entity_filled(pos).map(in_java_order)
    }

    fn block_entity_filled(&self, pos: [i32; 3]) -> Option<Compound> {
        let mut c = self.world.block_entity(pos[0], pos[1], pos[2])?;
        // (And so would a container.)
        if let Some(live) = self.containers.get(&pos).filter(|l| l.unsaved() && c.str("id").is_some_and(|id| crate::command::reader::short_id(id) == l.ty)) {
            let place = ["id", "x", "y", "z"].map(|k| (k, c.remove(k)));
            c = live.to_nbt_with(self.machine_now(&pos).as_deref());
            for (k, v) in place {
                v.map(|v| c.insert(k, v));
            }
        }
        // (A gateway's age, which its chunk is told of now and then.)
        if c.str("id") == Some("minecraft:end_gateway") {
            self.gateway_as_it_is(pos, &mut c);
        }
        Some(with_defaults(c, self.bs(pos)))
    }

    /// What a block entity keeps, as vanilla writes it.
    pub(super) fn block_entity_as_saved(&self, c: Compound, state: u16) -> Compound {
        in_java_order(with_defaults(c, state))
    }

    pub(in crate::game::sim) fn data_get_root(&mut self, target: &DataTarget) -> CResult<Compound> {
        match target {
            DataTarget::Block(pos) => self.block_entity_data(*pos).ok_or_else(|| CmdError::key("commands.data.block.invalid")),
            DataTarget::Entity(id) => self.in_ent_level(*id, |s| s.ent_compare_nbt(*id, Want::ALL)).ok_or_else(|| CmdError::key("argument.entity.notfound.entity")),
            DataTarget::Storage(id) => Ok(self.cmd.storage.get(id).as_compound().cloned().unwrap_or_default()),
        }
    }

    /// Looks at a target's data, or only at what is on a path: that of a storage is not copied for
    /// it, and of a block or an entity only the path's field is worked out.
    pub(in crate::game::sim) fn with_data<R>(&mut self, target: &DataTarget, path: Option<&NbtPath>, f: impl FnOnce(&Tag) -> CResult<R>) -> CResult<R> {
        match target {
            DataTarget::Storage(id) => f(self.cmd.storage.get(id)),
            DataTarget::Block(pos) if let Some(field) = path.and_then(NbtPath::field) => {
                let some = self.block_entity_field(*pos, field);
                f(&Tag::Compound(some.ok_or_else(|| CmdError::key("commands.data.block.invalid"))?))
            }
            DataTarget::Entity(id) if let Some(field) = path.and_then(NbtPath::field) => {
                let some = self.in_ent_level(*id, |s| s.ent_compare_nbt(*id, Want::only(&[field])));
                f(&Tag::Compound(some.ok_or_else(|| CmdError::key("argument.entity.notfound.entity"))?))
            }
            _ => f(&Tag::Compound(self.data_get_root(target)?)),
        }
    }

    /// Changes a target's data; `f` says how many tags it changed. A block or an entity is
    /// only told when it was any.
    fn change_data(&mut self, target: &DataTarget, f: impl FnOnce(&mut Tag) -> CResult<i32>) -> CResult<i32> {
        if let DataTarget::Storage(id) = target {
            return self.cmd.storage.change(id, false, f);
        }
        let mut root = Tag::Compound(self.data_get_root(target)?);
        let n = f(&mut root)?;
        if n > 0
            && let Tag::Compound(c) = root
        {
            self.data_put_root(target, c)?;
        }
        Ok(n)
    }

    /// Replace a target's data (vanilla `DataAccessor.setData`).
    pub(in crate::game::sim) fn data_put_root(&mut self, target: &DataTarget, mut c: Compound) -> CResult<()> {
        match target {
            DataTarget::Block(pos) => {
                let [x, y, z] = *pos;
                let state = self.world.get_block(x, y, z);
                let Some(ty) = crate::data::block_entities::of_block(registry().block_of(state).name) else {
                    return Err(CmdError::key("commands.data.block.invalid"));
                };
                for k in ["id", "x", "y", "z"] {
                    c.remove(k);
                }
                let was_auto = self.command_block_auto(*pos, state);
                crate::game::be_data::keep_unread(ty, || self.world.block_entity(x, y, z), &mut c);
                crate::game::container::settle_items(ty, &mut c);
                match ty {
                    "jukebox" => self.jukebox_read(*pos, &mut c),
                    "lectern" => self.lectern_loaded(*pos, &mut c),
                    "sign" | "hanging_sign" => self.sign_loaded(*pos, &mut c),
                    _ => {}
                }
                self.world.set_block_entity(x, y, z, ty, c);
                self.listener_loaded(*pos);
                if ty == "command_block" {
                    self.command_block_loaded(*pos, was_auto);
                }
                self.creaking_heart_loaded(*pos);
                if matches!(ty, "structure_block" | "jigsaw") {
                    // Stores what vanilla's `loadAdditional` makes of it and tells clients.
                    self.game_master_block_loaded(*pos);
                    return Ok(());
                }
                if let Some(old) = self.containers.remove(pos) {
                    use crate::game::machine::Machine;
                    let mut inv = crate::game::container::BlockInv::load(self.world.block_entity(x, y, z), old.ty);
                    inv.version = old.version.wrapping_add(1);
                    inv.saved = inv.version;
                    // A beacon's levels are never read, so those it has counted stay.
                    if let (Some(Machine::Beacon(b)), Some(Machine::Beacon(o))) = (&mut inv.machine, &old.machine) {
                        (b.levels, b.beam, b.check, b.checked) = (o.levels, o.beam, o.check, o.checked);
                        inv.machine_dirty = true;
                    }
                    self.containers.insert(*pos, inv);
                }
                self.data_put(*pos);
                // Clients hear of it once a tick, however often a function writes to it.
                self.mark_data(*pos);
                Ok(())
            }
            DataTarget::Entity(id) => {
                if self.players.contains_key(id) {
                    return Err(CmdError::key("commands.data.entity.invalid"));
                }
                crate::game::container::settle_entity(&mut c);
                // In the entity's own level.
                let id = *id;
                self.in_ent_level(id, |s| {
                    if s.mobs.list.contains_key(&id) {
                        s.load_mob_nbt(id, &c);
                    } else {
                        s.load_entity_nbt(id, &c);
                    }
                    s.team_of_data(id, &c);
                });
                Ok(())
            }
            DataTarget::Storage(id) => self.cmd.storage.change(id, false, |root| {
                *root = Tag::Compound(c);
                Ok(1)
            }).map(drop),
        }
    }

    /// `Entity.load`: the `Team` in typed data (vanilla never saves one).
    pub(in crate::game::sim) fn team_of_data(&mut self, id: i32, c: &Compound) {
        let (Some(team), Some(uuid)) = (c.str("Team"), self.ent(id).map(|e| e.uuid)) else { return };
        if self.team_mut(team).is_some() {
            self.join_team(&uuid.to_string(), team);
        } else {
            log::warn!("Unable to add entity to team \"{team}\" (that team probably doesn't exist)");
        }
    }

    /// Set a path in a target (`execute store`, vanilla `storeData`). What following the path
    /// made on the way is kept also when there was no place for the value in the end (`a[2]` of
    /// an empty list).
    pub(in crate::game::sim) fn data_set_path(&mut self, target: &DataTarget, path: &NbtPath, value: Tag) -> CResult<()> {
        if let DataTarget::Storage(id) = target {
            return self.cmd.storage.change(id, true, |root| path_set(path, root, value)).map(|_| ());
        }
        let mut root = Tag::Compound(self.data_get_root(target)?);
        let same = path_set(path, &mut root, value)? == 0 && !path_get(path, &root).is_empty();
        match root {
            Tag::Compound(c) if !same => return self.data_put_root(target, c),
            _ => {}
        }
        // (Read again nothing changes, but a display begins its way to where it is going anew.)
        if let DataTarget::Entity(id) = target
            && self.mobs.list.get(id).is_some_and(|m| display::is_display(m))
            && let Some(m) = self.mobs.list.get_mut(id)
        {
            display::begin_again(m);
        }
        Ok(())
    }

    fn data_modified(&mut self, target: &DataTarget) -> Text {
        match target {
            DataTarget::Block([x, y, z]) => Text::tr("commands.data.block.modified", vec![t(x), t(y), t(z)]),
            DataTarget::Entity(id) => {
                Text::tr("commands.data.entity.modified", vec![self.display_name(*id)])
            }
            DataTarget::Storage(id) => Text::tr("commands.data.storage.modified", vec![t(id)]),
        }
    }

    fn data_query(&mut self, target: &DataTarget, data: &Tag) -> Text {
        let p = pretty(data);
        match target {
            DataTarget::Block([x, y, z]) => Text::tr("commands.data.block.query", vec![t(x), t(y), t(z), p]),
            DataTarget::Entity(id) => Text::tr("commands.data.entity.query", vec![self.display_name(*id), p]),
            DataTarget::Storage(id) => Text::tr("commands.data.storage.query", vec![t(id), p]),
        }
    }

    fn data_numeric(&mut self, target: &DataTarget, path: &NbtPath, scale: f64, value: i32) -> Text {
        let s = t(crate::command::snbt::java_fixed(scale, 2));
        match target {
            DataTarget::Block([x, y, z]) => Text::tr("commands.data.block.get", vec![t(&path.text), t(x), t(y), t(z), s, t(value)]),
            DataTarget::Entity(id) => Text::tr("commands.data.entity.get", vec![t(&path.text), self.display_name(*id), s, t(value)]),
            DataTarget::Storage(id) => Text::tr("commands.data.storage.get", vec![t(&path.text), t(id), s, t(value)]),
        }
    }

    pub(super) fn cmd_data(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        let op = p.get(1).copied().unwrap_or("");
        if op == "modify" {
            return self.data_modify(a, &p, src);
        }
        let kind = p.get(2).copied().unwrap_or("storage");
        let target = self.data_target(a, kind, "target", src)?;
        match op {
            "get" => {
                let loud = !src.silent;
                let Some(Arg::Path(path)) = a.get("path") else {
                    let all = self.with_data(&target, None, |root| Ok(loud.then(|| root.clone())))?;
                    if let Some(all) = all {
                        ok!(self, src, self.data_query(&target, &all), false);
                    }
                    return Ok(1);
                };
                let scale = a.has("scale").then(|| a.double("scale").unwrap_or(1.0));
                let (result, found) = self.with_data(&target, Some(path), |root| {
                    let found = path_get_checked(path, root)?;
                    let [tag] = &found[..] else { return Err(CmdError::key("commands.data.get.multiple")) };
                    if let Some(scale) = scale {
                        let Some(v) = numeric(tag) else { return Err(CmdError::tr("commands.data.get.invalid", vec![t(&path.text)])) };
                        return Ok(((v * scale).floor() as i32, None));
                    }
                    let result = match &**tag {
                        Tag::Compound(c) => c.0.len() as i32,
                        Tag::String(s) => s.encode_utf16().count() as i32,
                        t => collection_len(t).map(|n| n as i32).or_else(|| numeric(t).map(|v| v.floor() as i32)).unwrap_or(0),
                    };
                    Ok((result, loud.then(|| tag.clone().into_owned())))
                })?;
                if let Some(scale) = scale {
                    ok!(self, src, self.data_numeric(&target, path, scale, result), false);
                } else if let Some(tag) = found {
                    ok!(self, src, self.data_query(&target, &tag), false);
                }
                Ok(result)
            }
            "merge" => {
                let Some(Arg::Compound(nbt)) = a.get("nbt") else { return Err(CmdError::key("command.unknown.argument")) };
                if nbt.0.iter().any(|(_, v)| too_deep(v, 1)) {
                    return Err(CmdError::key("arguments.nbtpath.too_deep"));
                }
                let n = self.change_data(&target, |root| {
                    let Tag::Compound(c) = root else { return Ok(0) };
                    Ok(merge_in(c, nbt) as i32)
                })?;
                if n == 0 {
                    return Err(CmdError::key("commands.data.merge.failed"));
                }
                ok!(self, src, self.data_modified(&target), true);
                Ok(1)
            }
            "remove" => {
                let Some(Arg::Path(path)) = a.get("path") else { return Err(CmdError::key("command.unknown.argument")) };
                let n = self.change_data(&target, |root| Ok(path_remove(path, root)))?;
                if n == 0 {
                    return Err(CmdError::key("commands.data.merge.failed"));
                }
                ok!(self, src, self.data_modified(&target), true);
                Ok(n)
            }
            _ => Err(CmdError::key("command.unknown.argument")),
        }
    }

    /// (What is written is worked out before the place it goes to is looked at.)
    fn data_modify(&mut self, a: &Args, p: &[&str], src: &Source) -> CResult<i32> {
        let Some(Arg::Path(tpath)) = a.get("targetPath") else { return Err(CmdError::key("command.unknown.argument")) };
        // data modify <kind> <target> <targetPath> <op> [index] <from|string|value|compute> ...
        let op = p.get(5).copied().unwrap_or("");
        let src_at = if op == "insert" { 7 } else { 6 };
        let how = p.get(src_at).copied().unwrap_or("");
        let source: Vec<Tag> = match how {
            "value" => vec![match a.get("value") {
                Some(Arg::Nbt(v)) => v.clone(),
                _ => return Err(CmdError::key("command.unknown.argument")),
            }],
            "from" | "string" => {
                let skind = p.get(src_at + 1).copied().unwrap_or("storage");
                let st = self.data_target(a, skind, "source", src)?;
                let path = if let Some(Arg::Path(sp)) = a.get("sourcePath") { Some(&**sp) } else { None };
                let tags: Vec<Tag> = self.with_data(&st, path, |root| {
                    Ok(match path {
                        Some(sp) => path_get_checked(sp, root)?.into_iter().map(Cow::into_owned).collect(),
                        None => vec![root.clone()],
                    })
                })?;
                if how == "string" {
                    let start = a.int("start");
                    let end = a.int("end");
                    let mut out = Vec::with_capacity(tags.len());
                    for tag in &tags {
                        let s = as_text(tag)?;
                        let s = match start {
                            Some(st) => substring(&s, st, end)?,
                            None => s,
                        };
                        out.push(Tag::String(s));
                    }
                    out
                } else {
                    tags
                }
            }
            _ => vec![self.computed(a, &p[src_at..], src)?],
        };
        let target = self.data_target(a, p.get(2).copied().unwrap_or("storage"), "target", src)?;
        let n = self.change_data(&target, |root| data_change(a, op, tpath, &source, root))?;
        if n == 0 {
            return Err(CmdError::key("commands.data.merge.failed"));
        }
        ok!(self, src, self.data_modified(&target), true);
        Ok(n)
    }
}

/// What `data modify` does with what it was given: how much changed.
fn data_change(a: &Args, op: &str, tpath: &NbtPath, source: &[Tag], root: &mut Tag) -> CResult<i32> {
    match op {
        "set" => {
            let Some(last) = source.last() else { return Ok(0) };
            path_set(tpath, root, last.clone())
        }
        "merge" => {
            let mut combined = Compound::new();
            for s in source {
                if too_deep(s, 0) {
                    return Err(CmdError::key("arguments.nbtpath.too_deep"));
                }
                let Tag::Compound(c) = s else {
                    return Err(CmdError::tr("commands.data.modify.expected_object", vec![t(crate::command::snbt::to_snbt(s))]));
                };
                merge(&mut combined, c);
            }
            path_each(tpath, root, Tag::Compound(Compound::new()), &mut |target| {
                let Tag::Compound(c) = target else {
                    return Err(CmdError::tr("commands.data.modify.expected_object", vec![t(crate::command::snbt::to_snbt(target))]));
                };
                Ok(merge_in(c, &combined) as i32)
            })
        }
        "insert" => path_insert(tpath, root, a.int("index").unwrap_or(0), source),
        "prepend" => path_insert(tpath, root, 0, source),
        "append" => path_insert(tpath, root, -1, source),
        _ => Err(CmdError::key("command.unknown.argument")),
    }
}

/// `data modify ... string ... <start> [end]` (Java string indices count UTF-16 units).
fn substring(s: &str, start: i32, end: Option<i32>) -> CResult<String> {
    let units: Vec<u16> = s.encode_utf16().collect();
    let len = units.len() as i32;
    let off = |i: i32| if i >= 0 { i } else { len + i };
    let (a, b) = (off(start), end.map_or(len, off));
    if a < 0 || b > len || a > b {
        return Err(CmdError::tr("commands.data.modify.invalid_substring", vec![t(a), t(b)]));
    }
    Ok(String::from_utf16_lossy(&units[a as usize..b as usize]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::reader::Reader;

    fn path(s: &str) -> NbtPath {
        crate::command::args::nbt_path(&mut Reader::new(s)).unwrap()
    }
    fn snbt(s: &str) -> Tag {
        crate::command::snbt::parse_str(s).unwrap()
    }
    fn show(t: &Tag) -> String {
        crate::command::snbt::to_snbt(t)
    }
    fn got(path: &NbtPath, root: &Tag) -> Vec<Tag> {
        path_get(path, root).into_iter().map(Cow::into_owned).collect()
    }

    /// Whatever number goes into an array is cut to the kind it holds, and keeps all its digits.
    #[test]
    fn arrays_take_numbers_of_any_kind() {
        for (into, v, becomes) in [
            ("[I;1]", "1.0e30d", "2147483647"), ("[I;1]", "-1.0e30f", "-2147483648"), ("[I;1]", "-2.5d", "-3"), ("[I;1]", "4294967298L", "2"),
            ("[B;1b]", "300.0d", "127b"), ("[B;1b]", "300", "44b"),
            ("[L;1l]", "9007199254740993L", "9007199254740993l"), ("[L;1l]", "1.0e30d", "9223372036854775807l"),
        ] {
            let kind = &into[..3];
            let mut t = snbt(into);
            assert!(collection_insert(&mut t, 0, snbt(v)));
            assert_eq!(t, snbt(&format!("{kind}{becomes},{}", &into[3..])), "{v} into {into}");
            assert!(collection_set(&mut t, 1, snbt(v)));
            assert_eq!(t, snbt(&format!("{kind}{becomes},{becomes}]")), "{v} in place of one of {into}");
        }
        assert!(!collection_insert(&mut snbt("[I;1]"), 0, snbt("a")));
    }

    #[test]
    fn gets_like_vanilla() {
        let root = snbt("{a:{b:[1,2,3]},l:[{k:1},{k:2,x:5}],arr:[I;7,8]}");
        assert_eq!(got(&path("a.b[1]"), &root), vec![Tag::Int(2)]);
        assert_eq!(got(&path("a.b[-1]"), &root), vec![Tag::Int(3)]);
        assert_eq!(path_get(&path("a.b[]"), &root).len(), 3);
        assert_eq!(got(&path("l[{k:2}].x"), &root), vec![Tag::Int(5)]);
        assert_eq!(got(&path("arr[1]"), &root), vec![Tag::Int(8)]);
        assert_eq!(got(&path("{a:{}}.a.b[0]"), &root), vec![Tag::Int(1)]);
        let err = path_get_checked(&path("nope.deeper"), &root).unwrap_err();
        assert_eq!(err.msg().to_plain(), "Found no elements matching nope");
        let err = path_get_checked(&path("a.b[5]"), &root).unwrap_err();
        assert_eq!(err.msg().to_plain(), "Found no elements matching a.b[5]");
    }

    #[test]
    fn modifies_like_vanilla() {
        let mut root = snbt("{}");
        assert_eq!(path_set(&path("x"), &mut root, Tag::Int(1)).unwrap(), 1);
        assert_eq!(path_set(&path("x"), &mut root, Tag::Int(1)).unwrap(), 0);
        assert_eq!(path_set(&path("list"), &mut root, snbt("[1,2,3]")).unwrap(), 1);
        assert_eq!(path_insert(&path("list"), &mut root, -1, &[Tag::String("a".into())]).unwrap(), 1);
        assert_eq!(show(&root), r#"{list:[1,2,3,"a"],x:1}"#);
        assert_eq!(got(&path("list[3]"), &root), vec![Tag::String("a".into())]);
        // What is in an array is no list either.
        assert_eq!(path_set(&path("array"), &mut root, snbt("[I;1,2]")).unwrap(), 1);
        assert!(path_insert(&path("array[0]"), &mut root, 3, &[Tag::Int(1)]).is_err());
        assert_eq!(path_insert(&path("array[7]"), &mut root, 3, &[Tag::Int(1)]).unwrap(), 0);
        path_remove(&path("array"), &mut root);
        assert_eq!(path_set(&path("a.b.c"), &mut root, Tag::Byte(1)).unwrap(), 1);
        assert_eq!(got(&path("a.b.c"), &root), vec![Tag::Byte(1)]);
        let mut r2 = snbt("{h:[{k:1},{k:2}]}");
        assert_eq!(path_set(&path("h[]"), &mut r2, Tag::Int(5)).unwrap(), 2);
        assert_eq!(show(&r2), "{h:[5,5]}");
        assert_eq!(path_remove(&path("h[0]"), &mut r2), 1);
        assert_eq!(path_remove(&path("z"), &mut r2), 0);
        let mut r3 = snbt("{l:[{id:a},{id:b}]}");
        assert_eq!(path_set(&path("l[{id:b}].n"), &mut r3, Tag::Int(3)).unwrap(), 1);
        assert_eq!(show(&r3), r#"{l:[{id:"a"},{id:"b",n:3}]}"#);
        assert_eq!(path_set(&path("m[{id:c}].n"), &mut r3, Tag::Int(4)).unwrap(), 1);
        assert_eq!(got(&path("m[0].id"), &r3), vec![Tag::String("c".into())]);
    }

    #[test]
    fn pretty_matches_vanilla_text() {
        let tag = snbt(r#"{y:{a:1b,"b c":"str",d:[I;1,2],e:1.5f,f:2.0d,g:3L,h:[{k:1},{k:2}]}}"#);
        assert_eq!(pretty(&tag).to_plain(), r#"{y: {a: 1b, "b c": "str", d: [I; 1, 2], e: 1.5f, f: 2.0d, g: 3L, h: [{k: 1}, {k: 2}]}}"#);
        assert_eq!(pretty(&snbt(r#"[1,2,3,"a"]"#)).to_plain(), r#"[1, 2, 3, "a"]"#);
        // Where the lines would be indented lies an empty part (packs store such texts and look at them).
        let parts = |s: &str| match pretty(&snbt(s)).0 {
            Tag::Compound(c) => c.list("extra").unwrap().iter().map(|t| Text(t.clone()).to_plain()).collect::<Vec<_>>(),
            _ => vec![],
        };
        assert_eq!(parts("{a:1}"), ["{", "", "a", ":", " ", "1", "}"]);
        assert_eq!(parts("[{},{}]"), ["[", "", "{", "}", ",", " ", "", "{", "}", "]"]);
        assert_eq!(parts("[1,2]"), ["[", "1", ",", " ", "2", "]"]);
        assert_eq!(crate::command::snbt::quote_and_escape("it's"), r#""it's""#);
        assert_eq!(crate::command::snbt::quote_and_escape(r#"say "hi""#), r#"'say "hi"'"#);
    }

    #[test]
    fn substrings_count_from_either_end() {
        assert_eq!(substring("hello", 1, None).unwrap(), "ello");
        assert_eq!(substring("hello", -3, Some(-1)).unwrap(), "ll");
        assert!(substring("hello", 4, Some(2)).is_err());
    }
}
