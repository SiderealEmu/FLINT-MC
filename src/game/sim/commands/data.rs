//! NBT paths (vanilla `NbtPathArgument.NbtPath`), command storage, the colored NBT text
//! `/data get` prints (`TextComponentTagVisitor`) and the `/data` command.

use super::*;
use crate::command::args::{NbtPath, PathNode};
use crate::nbt::{Compound, Tag};
use std::collections::BTreeMap;

/// What `/data` and `execute store|if data` read and write.
#[derive(Clone, Debug)]
pub(in crate::game::sim) enum DataTarget {
    Block([i32; 3]),
    Entity(i32),
    Storage(String),
}

// ---------------------------------------------------------------- paths

/// Vanilla's partial NBT match (`NbtUtils.compareNbt(pattern, tag, true)`).
fn matches(pattern: &Compound, tag: &Tag) -> bool {
    select::nbt_matches(&Tag::Compound(pattern.clone()), tag)
}

fn matches_ref(pattern: &Compound, tag: Option<&Tag>) -> bool {
    tag.is_some_and(|t| matches(pattern, t))
}

/// A list's elements as vanilla holds them: a mixed list is saved as compounds wrapping
/// each element under "", which vanilla unwraps when it loads.
fn unwrap(t: &Tag) -> &Tag {
    match t {
        Tag::Compound(c) if c.0.len() == 1 && c.0[0].0.is_empty() => &c.0[0].1,
        _ => t,
    }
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
        Tag::List(_, v) => unwrap(v.get(i)?).clone(),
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
        Tag::List(ty, list) => {
            let v = match v {
                Tag::Compound(c) if c.0.len() == 1 && c.0[0].0.is_empty() => c.0.into_iter().next().unwrap().1,
                v => v,
            };
            let id = v.id();
            if list.is_empty() {
                *ty = id;
            } else if *ty != id {
                // Mixed list: wrap every element that is not a plain compound.
                if *ty != 10 {
                    for e in list.iter_mut() {
                        let inner = std::mem::replace(e, Tag::Byte(0));
                        *e = wrap(inner);
                    }
                    *ty = 10;
                }
            }
            let v = if *ty == 10 && id != 10 { wrap(v) } else if *ty == 10 { wrap_if_wrapper(v) } else { v };
            list.insert(i, v);
            true
        }
        Tag::ByteArray(a) => numeric(&v).is_some_and(|x| {
            a.insert(i, x as i64 as u8);
            true
        }),
        Tag::IntArray(a) => numeric(&v).is_some_and(|x| {
            a.insert(i, x as i64 as i32);
            true
        }),
        Tag::LongArray(a) => numeric(&v).is_some_and(|x| {
            a.insert(i, x as i64);
            true
        }),
        _ => false,
    }
}

fn wrap(t: Tag) -> Tag {
    let mut c = Compound::new();
    c.insert("", t);
    Tag::Compound(c)
}

fn wrap_if_wrapper(t: Tag) -> Tag {
    match t {
        Tag::Compound(c) if c.0.len() == 1 && c.0[0].0.is_empty() => wrap(Tag::Compound(c)),
        t => t,
    }
}

fn collection_set(t: &mut Tag, i: usize, v: Tag) -> bool {
    match t {
        Tag::List(_, list) => {
            list.remove(i);
            collection_insert(t, i, v)
        }
        Tag::ByteArray(a) => numeric(&v).is_some_and(|x| {
            a[i] = x as i64 as u8;
            true
        }),
        Tag::IntArray(a) => numeric(&v).is_some_and(|x| {
            a[i] = x as i64 as i32;
            true
        }),
        Tag::LongArray(a) => numeric(&v).is_some_and(|x| {
            a[i] = x as i64;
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

/// One node's matches below one parent (vanilla `Node.getTag`).
fn node_get(node: &PathNode, parent: &Tag, out: &mut Vec<Tag>) {
    match node {
        PathNode::Child(name) => {
            if let Tag::Compound(c) = parent {
                if let Some(v) = c.get(name) {
                    out.push(v.clone());
                }
            }
        }
        PathNode::MatchChild(name, pattern) => {
            if let Tag::Compound(c) = parent {
                if matches_ref(pattern, c.get(name)) {
                    out.push(c.get(name).unwrap().clone());
                }
            }
        }
        PathNode::Index(i) => {
            if let Some(len) = collection_len(parent) {
                if let Some(i) = resolve_index(*i, len) {
                    out.extend(collection_get(parent, i));
                }
            }
        }
        PathNode::All => {
            if let Some(len) = collection_len(parent) {
                out.extend((0..len).filter_map(|i| collection_get(parent, i)));
            }
        }
        PathNode::MatchElements(pattern) => {
            if let Tag::List(_, v) = parent {
                out.extend(v.iter().map(unwrap).filter(|t| matches(pattern, t)).cloned());
            }
        }
        PathNode::MatchRoot(pattern) => {
            if matches!(parent, Tag::Compound(_)) && matches(pattern, parent) {
                out.push(parent.clone());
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
pub(in crate::game::sim) fn path_get(path: &NbtPath, root: &Tag) -> Vec<Tag> {
    path_get_checked(path, root).unwrap_or_default()
}

/// Every tag a path finds (vanilla `NbtPath.get`): "Found no elements matching ..." when
/// a node finds nothing.
pub(in crate::game::sim) fn path_get_checked(path: &NbtPath, root: &Tag) -> CResult<Vec<Tag>> {
    let mut cur = vec![root.clone()];
    for (i, node) in path.nodes.iter().enumerate() {
        let mut next = Vec::new();
        for t in &cur {
            node_get(node, t, &mut next);
        }
        if next.is_empty() {
            return Err(not_found(path, i));
        }
        cur = next;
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
                        walk(nodes, i + 1, last, unwrap_mut(&mut v[j]), reached, total, f)?;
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
                            walk(nodes, i + 1, last, unwrap_mut(&mut v[0]), reached, total, f)?;
                        }
                    }
                } else {
                    reached[i] += len;
                    if let Tag::List(_, v) = t {
                        for e in v.iter_mut() {
                            walk(nodes, i + 1, last, unwrap_mut(e), reached, total, f)?;
                        }
                    }
                }
            }
        }
        PathNode::MatchElements(pattern) => {
            if let Tag::List(_, v) = t {
                let hits: Vec<usize> = (0..v.len()).filter(|&j| matches(pattern, unwrap(&v[j]))).collect();
                if hits.is_empty() {
                    let end = v.len();
                    collection_insert(t, end, Tag::Compound(pattern.clone()));
                    if let Tag::List(_, v) = t {
                        let j = v.len() - 1;
                        reached[i] += 1;
                        walk(nodes, i + 1, last, unwrap_mut(&mut v[j]), reached, total, f)?;
                    }
                } else if let Tag::List(_, v) = t {
                    reached[i] += hits.len();
                    for j in hits {
                        walk(nodes, i + 1, last, unwrap_mut(&mut v[j]), reached, total, f)?;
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

fn unwrap_mut(t: &mut Tag) -> &mut Tag {
    let wrapped = matches!(t, Tag::Compound(c) if c.0.len() == 1 && c.0[0].0.is_empty());
    if wrapped {
        let Tag::Compound(c) = t else { unreachable!() };
        &mut c.0[0].1
    } else {
        t
    }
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
                let cur = unwrap(&v[j]);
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
            v.retain(|e| !matches(pattern, unwrap(e)));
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
    let last = path.nodes.last().unwrap().clone();
    with_parents(path, root, &mut |p| Ok(node_set(&last, p, &value)))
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
                Tag::List(_, v) => resolve_index(*i, v.len()).map_or(0, |j| go(rest, unwrap_mut(&mut v[j]))),
                _ => 0,
            },
            PathNode::All => match t {
                Tag::List(_, v) => v.iter_mut().map(|e| go(rest, unwrap_mut(e))).sum(),
                _ => 0,
            },
            PathNode::MatchElements(pattern) => match t {
                Tag::List(_, v) => v.iter_mut().filter(|e| matches(pattern, unwrap(e))).map(|e| go(rest, unwrap_mut(e))).sum(),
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
                if let Tag::List(_, v) = p {
                    if let Some(j) = resolve_index(*i, v.len()) {
                        n += f(unwrap_mut(&mut v[j]))?;
                    }
                }
            }
            PathNode::All => {
                if let Some(len) = collection_len(p) {
                    if len == 0 {
                        collection_insert(p, 0, default.clone());
                    }
                    if let Tag::List(_, v) = p {
                        for e in v.iter_mut() {
                            n += f(unwrap_mut(e))?;
                        }
                    }
                }
            }
            PathNode::MatchElements(pattern) => {
                if let Tag::List(_, v) = p {
                    let hits: Vec<usize> = (0..v.len()).filter(|&j| matches(pattern, unwrap(&v[j]))).collect();
                    if hits.is_empty() {
                        let end = v.len();
                        collection_insert(p, end, Tag::Compound(pattern.clone()));
                        if let Tag::List(_, v) = p {
                            n += f(unwrap_mut(&mut v[end]))?;
                        }
                    } else {
                        for j in hits {
                            if let Tag::List(_, v) = p {
                                n += f(unwrap_mut(&mut v[j]))?;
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

/// Vanilla `CompoundTag.merge`: nested compounds merge, everything else is replaced.
pub(in crate::game::sim) fn merge(into: &mut Compound, from: &Compound) {
    for (k, v) in &from.0 {
        match (into.get_mut(k), v) {
            (Some(Tag::Compound(a)), Tag::Compound(b)) => merge(a, b),
            _ => into.insert(k.clone(), v.clone()),
        }
    }
}

/// A tag as `data modify ... string` reads it: a string's value, else its SNBT.
fn as_text(t: &Tag) -> String {
    match t {
        Tag::String(s) => s.clone(),
        _ => crate::command::snbt::to_snbt(t),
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
        let q = quote_and_escape(s);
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
                    self.lit("[]");
                } else if self.depth >= 64 {
                    self.lit("[");
                    self.styled("<...>", "gray");
                    self.lit("]");
                } else {
                    let wrap = v.len() < 8 && v.iter().any(|e| numeric(unwrap(e)).is_none());
                    self.lit("[");
                    let n = v.len();
                    let limit = if wrap { 128 } else { usize::MAX };
                    for (i, e) in v.iter().take(limit).enumerate() {
                        if !wrap && i != 0 {
                            self.lit(", ");
                        }
                        self.depth += 1;
                        self.visit(unwrap(e));
                        self.depth -= 1;
                        if wrap && i != n - 1 {
                            self.lit(", ");
                        }
                    }
                    if wrap && n > 128 {
                        self.styled("<...>", "gray");
                    }
                    self.lit("]");
                }
            }
            Tag::Compound(c) => {
                if c.0.is_empty() {
                    self.lit("{}");
                } else if self.depth >= 64 {
                    self.lit("{");
                    self.styled("<...>", "gray");
                    self.lit("}");
                } else {
                    self.lit("{");
                    let n = c.0.len();
                    for (i, (k, v)) in c.0.iter().enumerate() {
                        if !k.is_empty() && k.chars().all(|ch| ch.is_ascii_alphanumeric() || "._+-".contains(ch)) {
                            self.styled(k, KEY);
                        } else {
                            self.quoted(k, KEY);
                        }
                        self.lit(": ");
                        self.depth += 1;
                        self.visit(v);
                        self.depth -= 1;
                        if i != n - 1 {
                            self.lit(", ");
                        }
                    }
                    self.lit("}");
                }
            }
        }
    }
}

/// Vanilla `StringTag.quoteAndEscape`.
fn quote_and_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    let mut q = None;
    out.push(' ');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' | '\'' => {
                let q = *q.get_or_insert(if c == '"' { '\'' } else { '"' });
                if q == c {
                    out.push('\\');
                }
                out.push(c);
            }
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    let q = q.unwrap_or('"');
    out.replace_range(0..1, &q.to_string());
    out.push(q);
    out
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
    /// namespace -> path -> contents.
    spaces: BTreeMap<String, BTreeMap<String, Compound>>,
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
                    for (k, v) in &contents.0 {
                        if let Tag::Compound(c) = v {
                            map.insert(k.clone(), c.clone());
                        }
                    }
                }
                spaces.insert(ns, map);
            }
        }
        Storage { dir, spaces, dirty: Default::default() }
    }

    pub fn get(&self, id: &str) -> Compound {
        let (ns, path) = split_id(id);
        self.spaces.get(ns).and_then(|m| m.get(path)).cloned().unwrap_or_default()
    }

    pub fn set(&mut self, id: &str, c: Compound) {
        let (ns, path) = split_id(id);
        let m = self.spaces.entry(ns.to_string()).or_default();
        if c.0.is_empty() {
            m.remove(path);
        } else {
            m.insert(path.to_string(), c);
        }
        self.dirty.insert(ns.to_string());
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
                contents.insert(k.clone(), Tag::Compound(v.clone()));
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

impl Sim {
    /// The block, entity or storage a `/data` argument names. `kind` is the literal before
    /// it ("block", "entity" or "storage") and `name` the argument's name.
    pub(in crate::game::sim) fn data_target(&mut self, a: &Args, kind: &str, name: &str, src: &Source) -> CResult<DataTarget> {
        match kind {
            "block" => {
                let pos = self.arg_loaded_pos(a, name, src)?;
                if self.block_entity_data(pos).is_none() {
                    return Err(CmdError::key("commands.data.block.invalid"));
                }
                Ok(DataTarget::Block(pos))
            }
            "entity" => Ok(DataTarget::Entity(self.arg_entity(a, name, src)?)),
            _ => Ok(DataTarget::Storage(a.str(name).unwrap_or("minecraft:").to_string())),
        }
    }

    /// A block entity's full data (with id and position), flushing an open container first.
    /// A block entity's data as vanilla's `saveWithFullMetadata` gives it: with its
    /// (possibly empty) components, keys in Java `HashMap` order.
    pub(in crate::game::sim) fn block_entity_data(&mut self, pos: [i32; 3]) -> Option<Compound> {
        if self.containers.contains_key(&pos) {
            self.store_container(pos, false);
        }
        // A working spawner, trial spawner or vault writes its countdowns back first.
        self.flush_spawner(pos);
        // And a sculk block what it last heard.
        self.store_listener(pos);
        self.block_entity_view(pos)
    }

    /// The same without writing anything back first: what a reader that may not change
    /// the world sees (an `nbt` text component). A container somebody has open, or a
    /// running spawner, shows what was last stored.
    pub(in crate::game::sim) fn block_entity_view(&self, pos: [i32; 3]) -> Option<Compound> {
        let mut c = self.world.block_entity(pos[0], pos[1], pos[2])?;
        // Containers whose `saveAdditional` always writes the list (`saveAllItems` with
        // `alwaysPutTag`), unless a loot table is still waiting.
        const ALWAYS_ITEMS: [&str; 14] = ["chest", "trapped_chest", "barrel", "dispenser", "dropper", "hopper", "furnace", "blast_furnace", "smoker", "brewing_stand", "crafter", "chiseled_bookshelf", "campfire", "shelf"];
        let id = c.str("id").map(|i| i.strip_prefix("minecraft:").unwrap_or(i).to_string()).unwrap_or_default();
        if c.get("Items").is_none() && c.get("LootTable").is_none() && ALWAYS_ITEMS.contains(&id.as_str()) {
            c.insert("Items", Tag::List(0, Vec::new()));
        }
        // Fields vanilla always writes, at their defaults when Flint has not stored them.
        let empty = || Tag::List(0, Vec::new());
        // A `VibrationSystem.Data` that has heard nothing.
        let quiet = || {
            let (mut listener, mut selector) = (Compound::new(), Compound::new());
            selector.insert("tick", Tag::Long(-1));
            listener.insert("event_delay", Tag::Int(0));
            listener.insert("selector", Tag::Compound(selector));
            Tag::Compound(listener)
        };
        let defaults: &[(&str, fn() -> Tag)] = match id.as_str() {
            "shelf" => &[("align_items_to_bottom", || Tag::Byte(0))],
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
            "crafter" => &[("crafting_ticks_remaining", || Tag::Int(0)), ("triggered", || Tag::Int(0)), ("disabled_slots", || Tag::IntArray(Vec::new()))],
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
        if id == "command_block" {
            super::cmdblock::data_defaults(&mut c);
        }
        if matches!(id.as_str(), "structure_block" | "jigsaw") {
            super::structblock::data_defaults(&mut c, self.bs(pos));
        }
        // Vanilla's insertion order (it decides the order of keys sharing a hash bucket):
        // the block entity's own fields, its components, then id and position.
        let mut ordered = Compound::new();
        for (k, v) in &c.0 {
            if !matches!(k.as_str(), "Items" | "components" | "id" | "x" | "y" | "z") {
                ordered.insert(k.clone(), v.clone());
            }
        }
        // Furnaces write their timers before the items.
        if let Some(items) = c.get("Items") {
            ordered.insert("Items", items.clone());
        }
        ordered.insert("components", c.get("components").cloned().unwrap_or_else(|| Tag::Compound(Compound::new())));
        for k in ["id", "x", "y", "z"] {
            if let Some(v) = c.get(k) {
                ordered.insert(k, v.clone());
            }
        }
        let mut t = Tag::Compound(ordered);
        crate::nbt::java_map_order(&mut t);
        let Tag::Compound(c) = t else { return None };
        Some(c)
    }

    pub(in crate::game::sim) fn data_get_root(&mut self, target: &DataTarget) -> CResult<Compound> {
        match target {
            DataTarget::Block(pos) => self.block_entity_data(*pos).ok_or_else(|| CmdError::key("commands.data.block.invalid")),
            DataTarget::Entity(id) => self.in_ent_level(*id, |s| s.ent_compare_nbt(*id)).ok_or_else(|| CmdError::key("argument.entity.notfound.entity")),
            DataTarget::Storage(id) => Ok(self.cmd.storage.get(id)),
        }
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
                // A sculk block reads its data anew.
                self.forget_listener(*pos);
                self.world.set_block_entity(x, y, z, ty, c.clone());
                if ty == "command_block" {
                    self.command_block_loaded(*pos, was_auto);
                }
                if matches!(ty, "structure_block" | "jigsaw") {
                    // Stores what vanilla's `loadAdditional` makes of it and tells clients.
                    self.game_master_block_loaded(*pos);
                    return Ok(());
                }
                if let Some(old) = self.containers.remove(pos) {
                    let mut inv = crate::game::container::BlockInv::load(self.world.block_entity(x, y, z), old.ty);
                    inv.version = old.version.wrapping_add(1);
                    inv.saved = inv.version;
                    self.containers.insert(*pos, inv);
                }
                // Comparators read containers.
                self.contents_changed(*pos);
                let data = self.world.block_entity(x, y, z).unwrap_or(c);
                self.send_block_changes();
                self.broadcast(Event::BlockEntityData { x, y, z, state, ty, data: Arc::new(data) });
                Ok(())
            }
            DataTarget::Entity(id) => {
                if self.players.contains_key(id) {
                    return Err(CmdError::key("commands.data.entity.invalid"));
                }
                // In the entity's own level.
                let id = *id;
                self.in_ent_level(id, |s| {
                    if s.mob(id).is_some() {
                        s.load_mob_nbt(id, &c);
                    } else {
                        s.load_entity_nbt(id, &c);
                    }
                });
                Ok(())
            }
            DataTarget::Storage(id) => {
                self.cmd.storage.set(id, c);
                Ok(())
            }
        }
    }

    /// Set a path in a target (`execute store`): the number of tags changed.
    pub(in crate::game::sim) fn data_set_path(&mut self, target: &DataTarget, path: &NbtPath, value: Tag) -> CResult<i32> {
        let mut root = Tag::Compound(self.data_get_root(target)?);
        let n = path_set(path, &mut root, value)?;
        if n > 0 {
            let Tag::Compound(c) = root else { unreachable!() };
            self.data_put_root(target, c)?;
        }
        Ok(n)
    }

    /// Apply saved data to an item or experience orb, keeping its UUID (vanilla
    /// `Entity.load` + `setUUID`).
    pub(super) fn load_entity_nbt(&mut self, id: i32, c: &Compound) {
        let tags: Option<Vec<String>> = c.list("Tags").map(|l| l.iter().filter_map(|t| t.as_str().map(str::to_string)).collect());
        // `PrimedTnt` "owner" (an entity reference by UUID).
        let owner = match c.get("owner") {
            Some(Tag::IntArray(a)) => select::ints_uuid(a).and_then(|u| self.ent_by_uuid(u)),
            _ => None,
        };
        let Some(e) = self.entities.get_mut(&id) else { return };
        let list3 = |k: &str| -> Option<[f64; 3]> {
            let l = c.list(k)?;
            (l.len() == 3).then(|| [l[0].as_f64().unwrap_or(0.0), l[1].as_f64().unwrap_or(0.0), l[2].as_f64().unwrap_or(0.0)])
        };
        if let Some(p) = list3("Pos") {
            e.pos = p;
        }
        if let Some(v) = list3("Motion") {
            e.vel = v.map(|x| if x.abs() > 10.0 { 0.0 } else { x });
        }
        // `Entity.load`: no rotation given is none.
        let angle = |i: usize| c.list("Rotation").filter(|l| l.len() == 2).and_then(|l| l[i].as_f64()).unwrap_or(0.0) as f32;
        e.rot = [angle(0), angle(1).clamp(-90.0, 90.0)];
        if let Some(t) = c.int("PortalCooldown") {
            e.portal.cooldown = t as i32;
        }
        if let Some(g) = c.int("OnGround") {
            e.on_ground = g != 0;
        }
        if let Some(age) = c.int("Age") {
            e.age = age.max(0) as u32;
        }
        if let Some(g) = c.int("NoGravity") {
            e.no_gravity = g != 0;
        }
        // `Entity.load` "Fire" (a short), and an item's or orb's "Health" (sim/entity_fire.rs).
        if let Some(f) = c.int("Fire") {
            e.fire = f as i16 as i32;
        }
        if let Some(v) = c.int("Invulnerable") {
            e.invulnerable = v != 0;
        }
        if let Some(t) = c.int("invulnerable_time") {
            e.invulnerable_time = t as i32;
        }
        if let Some(v) = c.int("HasVisualFire") {
            e.visual_fire = v != 0;
        }
        if let Some(h) = c.int("Health")
            && matches!(e.body, Body::Item { .. } | Body::Xp { .. })
        {
            e.health = h as i16;
        }
        match &mut e.body {
            Body::Item { stack, pickup_delay } => {
                if let Some(item) = c.compound("Item") {
                    *stack = ItemStack::from_nbt(item);
                }
                if let Some(d) = c.int("PickupDelay") {
                    *pickup_delay = d.clamp(0, u16::MAX as i64) as u16;
                }
            }
            Body::Xp { value, count } => {
                if let Some(v) = c.int("Value") {
                    *value = v.clamp(0, u16::MAX as i64) as u16;
                }
                if let Some(n) = c.int("Count") {
                    *count = n.clamp(1, u16::MAX as i64) as u16;
                }
            }
            Body::Tnt(t) => {
                if owner.is_some() {
                    t.owner = owner;
                }
                if let Some(f) = c.int("fuse") {
                    t.fuse = f as i32;
                }
                if let Some(s) = c.get("block_state") {
                    t.state = block_state_codec(s).unwrap_or_else(|| registry().block("tnt").map_or(t.state, |b| b.default));
                }
                if let Some(p) = c.float("explosion_power") {
                    t.power = (p as f32).clamp(0.0, 128.0);
                }
            }
            Body::Falling(f) => {
                if let Some(s) = c.get("BlockState") {
                    f.state = block_state_codec(s).unwrap_or_else(|| registry().block("sand").map_or(f.state, |b| b.default));
                }
                if let Some(t) = c.int("Time") {
                    f.time = t as i32;
                }
                if let Some(d) = c.int("DropItem") {
                    f.drop_item = d != 0;
                }
                if let Some(d) = c.int("CancelDrop") {
                    f.cancel_drop = d != 0;
                }
                if let Some(h) = c.int("HurtEntities") {
                    let (per, max) = f.hurt.unwrap_or((0.0, 40));
                    f.hurt = (h != 0).then_some((per, max));
                }
                if let (Some(a), Some(h)) = (c.float("FallHurtAmount"), f.hurt.as_mut()) {
                    h.0 = a as f32;
                }
                if let (Some(m), Some(h)) = (c.int("FallHurtMax"), f.hurt.as_mut()) {
                    h.1 = m as i32;
                }
            }
        }
        let empty = matches!(&e.body, Body::Item { stack, .. } if stack.is_empty());
        let (pos, vel) = (e.pos, e.vel);
        e.sent_pos = pos;
        e.sent_vel = vel;
        let snap = e.snapshot(id);
        if let Some(tags) = tags {
            self.set_ent_tags(id, tags);
        }
        if empty {
            self.entities.remove(&id);
            self.broadcast(Event::EntitiesRemoved(vec![id]));
            return;
        }
        self.broadcast(Event::EntityChanged(snap));
        self.broadcast(Event::EntitiesMoved(vec![(id, pos, vel)]));
    }

    fn data_modified(&mut self, target: &DataTarget) -> Text {
        match target {
            DataTarget::Block([x, y, z]) => Text::tr("commands.data.block.modified", vec![t(x), t(y), t(z)]),
            DataTarget::Entity(id) => Text::tr("commands.data.entity.modified", vec![self.name_anywhere(*id)]),
            DataTarget::Storage(id) => Text::tr("commands.data.storage.modified", vec![t(id)]),
        }
    }

    fn data_query(&mut self, target: &DataTarget, data: &Tag) -> Text {
        let p = pretty(data);
        match target {
            DataTarget::Block([x, y, z]) => Text::tr("commands.data.block.query", vec![t(x), t(y), t(z), p]),
            DataTarget::Entity(id) => Text::tr("commands.data.entity.query", vec![self.name_anywhere(*id), p]),
            DataTarget::Storage(id) => Text::tr("commands.data.storage.query", vec![t(id), p]),
        }
    }

    fn data_numeric(&mut self, target: &DataTarget, path: &NbtPath, scale: f64, value: i32) -> Text {
        let s = t(format!("{scale:.2}"));
        match target {
            DataTarget::Block([x, y, z]) => Text::tr("commands.data.block.get", vec![t(&path.text), t(x), t(y), t(z), s, t(value)]),
            DataTarget::Entity(id) => Text::tr("commands.data.entity.get", vec![t(&path.text), self.name_anywhere(*id), s, t(value)]),
            DataTarget::Storage(id) => Text::tr("commands.data.storage.get", vec![t(&path.text), t(id), s, t(value)]),
        }
    }

    pub(super) fn cmd_data(&mut self, a: &Args, src: &Source) -> CResult<i32> {
        let p = a.path();
        let op = p.get(1).copied().unwrap_or("");
        let kind = p.get(2).copied().unwrap_or("storage");
        let target = self.data_target(a, kind, "target", src)?;
        let data = self.data_get_root(&target)?;
        match op {
            "get" => {
                let Some(Arg::Path(path)) = a.get("path") else {
                    let msg = self.data_query(&target, &Tag::Compound(data));
                    self.ok(src, msg, false);
                    return Ok(1);
                };
                let found = path_get_checked(path, &Tag::Compound(data))?;
                if found.len() > 1 {
                    return Err(CmdError::key("commands.data.get.multiple"));
                }
                let tag = &found[0];
                if a.has("scale") {
                    let scale = a.double("scale").unwrap_or(1.0);
                    let Some(v) = numeric(tag) else { return Err(CmdError::tr("commands.data.get.invalid", vec![t(&path.text)])) };
                    let result = (v * scale).floor() as i32;
                    let msg = self.data_numeric(&target, path, scale, result);
                    self.ok(src, msg, false);
                    return Ok(result);
                }
                let result = match tag {
                    Tag::Compound(c) => c.0.len() as i32,
                    Tag::String(s) => s.encode_utf16().count() as i32,
                    t => collection_len(t).map(|n| n as i32).or_else(|| numeric(t).map(|v| v.floor() as i32)).unwrap_or(0),
                };
                let msg = self.data_query(&target, tag);
                self.ok(src, msg, false);
                Ok(result)
            }
            "merge" => {
                let Some(Arg::Compound(nbt)) = a.get("nbt") else { return Err(CmdError::key("command.unknown.argument")) };
                if too_deep(&Tag::Compound(nbt.clone()), 0) {
                    return Err(CmdError::key("arguments.nbtpath.too_deep"));
                }
                let mut result = data.clone();
                merge(&mut result, nbt);
                if result == data {
                    return Err(CmdError::key("commands.data.merge.failed"));
                }
                self.data_put_root(&target, result)?;
                let msg = self.data_modified(&target);
                self.ok(src, msg, true);
                Ok(1)
            }
            "remove" => {
                let Some(Arg::Path(path)) = a.get("path") else { return Err(CmdError::key("command.unknown.argument")) };
                let mut root = Tag::Compound(data);
                let n = path_remove(path, &mut root);
                if n == 0 {
                    return Err(CmdError::key("commands.data.merge.failed"));
                }
                let Tag::Compound(c) = root else { unreachable!() };
                self.data_put_root(&target, c)?;
                let msg = self.data_modified(&target);
                self.ok(src, msg, true);
                Ok(n)
            }
            "modify" => self.data_modify(a, &p, target, data, src),
            _ => Err(CmdError::key("command.unknown.argument")),
        }
    }

    fn data_modify(&mut self, a: &Args, p: &[&str], target: DataTarget, data: Compound, src: &Source) -> CResult<i32> {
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
                let sdata = Tag::Compound(self.data_get_root(&st)?);
                let tags = match a.get("sourcePath") {
                    Some(Arg::Path(sp)) => path_get_checked(sp, &sdata)?,
                    _ => vec![sdata],
                };
                if how == "string" {
                    let start = a.int("start");
                    let end = a.int("end");
                    let mut out = Vec::with_capacity(tags.len());
                    for tag in &tags {
                        let s = as_text(tag);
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
            _ => return Err(CmdError::new(Text::plain("/data modify ... compute is not available on Flint yet"))),
        };
        let mut root = Tag::Compound(data);
        let n = match op {
            "set" => {
                let Some(last) = source.last() else { return Err(CmdError::key("commands.data.merge.failed")) };
                path_set(tpath, &mut root, last.clone())?
            }
            "merge" => {
                let mut combined = Compound::new();
                for s in &source {
                    if too_deep(s, 0) {
                        return Err(CmdError::key("arguments.nbtpath.too_deep"));
                    }
                    let Tag::Compound(c) = s else {
                        return Err(CmdError::tr("commands.data.modify.expected_object", vec![t(crate::command::snbt::to_snbt(s))]));
                    };
                    merge(&mut combined, c);
                }
                path_each(tpath, &mut root, Tag::Compound(Compound::new()), &mut |target| {
                    let Tag::Compound(c) = target else {
                        return Err(CmdError::tr("commands.data.modify.expected_object", vec![t(crate::command::snbt::to_snbt(target))]));
                    };
                    let before = c.clone();
                    merge(c, &combined);
                    Ok((*c != before) as i32)
                })?
            }
            "insert" => path_insert(tpath, &mut root, a.int("index").unwrap_or(0), &source)?,
            "prepend" => path_insert(tpath, &mut root, 0, &source)?,
            "append" => path_insert(tpath, &mut root, -1, &source)?,
            _ => return Err(CmdError::key("command.unknown.argument")),
        };
        if n == 0 {
            return Err(CmdError::key("commands.data.merge.failed"));
        }
        let Tag::Compound(c) = root else { unreachable!() };
        self.data_put_root(&target, c)?;
        let msg = self.data_modified(&target);
        self.ok(src, msg, true);
        Ok(n)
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

    #[test]
    fn gets_like_vanilla() {
        let root = snbt("{a:{b:[1,2,3]},l:[{k:1},{k:2,x:5}],arr:[I;7,8]}");
        assert_eq!(path_get(&path("a.b[1]"), &root), vec![Tag::Int(2)]);
        assert_eq!(path_get(&path("a.b[-1]"), &root), vec![Tag::Int(3)]);
        assert_eq!(path_get(&path("a.b[]"), &root).len(), 3);
        assert_eq!(path_get(&path("l[{k:2}].x"), &root), vec![Tag::Int(5)]);
        assert_eq!(path_get(&path("arr[1]"), &root), vec![Tag::Int(8)]);
        assert_eq!(path_get(&path("{a:{}}.a.b[0]"), &root), vec![Tag::Int(1)]);
        let err = path_get_checked(&path("nope.deeper"), &root).unwrap_err();
        assert_eq!(err.msg.to_plain(), "Found no elements matching nope");
        let err = path_get_checked(&path("a.b[5]"), &root).unwrap_err();
        assert_eq!(err.msg.to_plain(), "Found no elements matching a.b[5]");
    }

    #[test]
    fn modifies_like_vanilla() {
        let mut root = snbt("{}");
        assert_eq!(path_set(&path("x"), &mut root, Tag::Int(1)).unwrap(), 1);
        assert_eq!(path_set(&path("x"), &mut root, Tag::Int(1)).unwrap(), 0);
        assert_eq!(path_set(&path("list"), &mut root, snbt("[1,2,3]")).unwrap(), 1);
        assert_eq!(path_insert(&path("list"), &mut root, -1, &[Tag::String("a".into())]).unwrap(), 1);
        assert_eq!(show(&root), r#"{x:1,list:[{"":1},{"":2},{"":3},{"":"a"}]}"#);
        assert_eq!(path_get(&path("list[3]"), &root), vec![Tag::String("a".into())]);
        assert_eq!(path_set(&path("a.b.c"), &mut root, Tag::Byte(1)).unwrap(), 1);
        assert_eq!(path_get(&path("a.b.c"), &root), vec![Tag::Byte(1)]);
        let mut r2 = snbt("{h:[{k:1},{k:2}]}");
        assert_eq!(path_set(&path("h[]"), &mut r2, Tag::Int(5)).unwrap(), 2);
        assert_eq!(show(&r2), "{h:[5,5]}");
        assert_eq!(path_remove(&path("h[0]"), &mut r2), 1);
        assert_eq!(path_remove(&path("z"), &mut r2), 0);
        let mut r3 = snbt("{l:[{id:a},{id:b}]}");
        assert_eq!(path_set(&path("l[{id:b}].n"), &mut r3, Tag::Int(3)).unwrap(), 1);
        assert_eq!(show(&r3), r#"{l:[{id:"a"},{id:"b",n:3}]}"#);
        assert_eq!(path_set(&path("m[{id:c}].n"), &mut r3, Tag::Int(4)).unwrap(), 1);
        assert_eq!(path_get(&path("m[0].id"), &r3), vec![Tag::String("c".into())]);
    }

    #[test]
    fn pretty_matches_vanilla_text() {
        let tag = snbt(r#"{y:{a:1b,"b c":"str",d:[I;1,2],e:1.5f,f:2.0d,g:3L,h:[{k:1},{k:2}]}}"#);
        assert_eq!(pretty(&tag).to_plain(), r#"{y: {a: 1b, "b c": "str", d: [I; 1, 2], e: 1.5f, f: 2.0d, g: 3L, h: [{k: 1}, {k: 2}]}}"#);
        assert_eq!(pretty(&snbt(r#"[1,2,3,"a"]"#)).to_plain(), r#"[1, 2, 3, "a"]"#);
        assert_eq!(quote_and_escape("it's"), r#""it's""#);
        assert_eq!(quote_and_escape(r#"say "hi""#), r#"'say "hi"'"#);
    }

    #[test]
    fn substrings_count_from_either_end() {
        assert_eq!(substring("hello", 1, None).unwrap(), "ello");
        assert_eq!(substring("hello", -3, Some(-1)).unwrap(), "ll");
        assert!(substring("hello", 4, Some(2)).is_err());
    }
}

/// 26.x `BlockState.CODEC`: a block name, or `{id, properties}` (the older `Name` and
/// `Properties` are not read; an entity then falls back to its default block).
fn block_state_codec(t: &Tag) -> Option<u16> {
    let r = registry();
    match t {
        Tag::String(name) => r.block(name).map(|b| b.default),
        Tag::Compound(c) => {
            let name = c.str("id")?;
            let props = c.compound("properties");
            r.state(name, |k| props.and_then(|p| p.str(k)))
        }
        _ => None,
    }
}
