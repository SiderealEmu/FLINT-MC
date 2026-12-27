//! Java Edition NBT (big-endian), as used by region files, level.dat and the network.
#![allow(dead_code)] // full NBT API; some helpers are used by later milestones

use std::cell::Cell;
use std::fmt;
use std::hash::Hasher;
use std::sync::atomic::{AtomicU32, Ordering, fence};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Debug)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    /// Element type id + elements. A list of several kinds (type 10) holds them as they are:
    /// only in files and packets those that are not compounds are wrapped (`put_payload`).
    List(u8, Vec<Tag>),
    Compound(Compound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

/// (Two lists with the same in them are the same, whatever type they were declared with.)
impl PartialEq for Tag {
    fn eq(&self, other: &Tag) -> bool {
        match (self, other) {
            (Tag::Byte(a), Tag::Byte(b)) => a == b,
            (Tag::Short(a), Tag::Short(b)) => a == b,
            (Tag::Int(a), Tag::Int(b)) => a == b,
            (Tag::Long(a), Tag::Long(b)) => a == b,
            (Tag::Float(a), Tag::Float(b)) => a == b,
            (Tag::Double(a), Tag::Double(b)) => a == b,
            (Tag::ByteArray(a), Tag::ByteArray(b)) => a == b,
            (Tag::String(a), Tag::String(b)) => a == b,
            (Tag::List(_, a), Tag::List(_, b)) => a == b,
            (Tag::Compound(a), Tag::Compound(b)) => a == b,
            (Tag::IntArray(a), Tag::IntArray(b)) => a == b,
            (Tag::LongArray(a), Tag::LongArray(b)) => a == b,
            _ => false,
        }
    }
}

/// Insertion-ordered compound; most are small enough that a linear scan is faster than
/// hashing. Those with very many entries get an index (`Table`).
#[derive(Clone, Default)]
pub struct Compound(pub Entries);

/// What a compound holds, shared by its copies until one of them changes: then that one gets
/// entries of its own (`DerefMut`), whose compounds are still shared further down. So a copy of an
/// item, a storage or a text costs the same however much is in it, and a change costs what lies on
/// the way to it. Whoever only looks must not ask for `&mut`: that alone makes a copy of its own.
#[derive(Clone, Default)]
pub struct Entries(Held);

type Entry = (String, Tag);

#[derive(Clone, Default)]
enum Held {
    #[default]
    Nothing,
    Few(Arc<Vec<Entry>>),
    Many(Arc<Table>),
    Later(Arc<Later>),
}

/// A few entries that nobody has looked at yet: the numbers they are made from.
struct Later {
    make: fn([i32; 6]) -> Vec<Entry>,
    of: [i32; 6],
    made: OnceLock<Vec<Entry>>,
}

impl Later {
    #[cold]
    fn look(&self) -> &Vec<Entry> {
        self.made.get_or_init(|| (self.make)(self.of))
    }
}

/// A compound with this many entries looks for them by an index.
const MANY: usize = 64;

/// Very many entries: a data pack's dictionary may have a hundred thousand, and is filled and
/// asked by name. The index is made once a name has been looked for a few times since anybody
/// could write to them, so that writing and asking in turn costs no more than without it.
#[derive(Default)]
struct Table {
    all: Vec<Entry>,
    looks: AtomicU32,
    index: OnceLock<Index>,
}

impl Clone for Table {
    fn clone(&self) -> Table {
        Table { all: self.all.clone(), looks: AtomicU32::new(0), index: self.index.clone() }
    }
}

impl Table {
    fn find(&self, k: &str) -> Option<usize> {
        if let Some(index) = self.index.get() {
            return index.find(&self.all, k);
        }
        if self.looks.fetch_add(1, Ordering::Relaxed) < 8 {
            return self.all.iter().position(|(n, _)| n == k);
        }
        self.index.get_or_init(|| Index::of(&self.all)).find(&self.all, k)
    }

    /// The entries for somebody who may do anything with them: what is known of them is over.
    fn open(&mut self) -> &mut Vec<Entry> {
        *self.looks.get_mut() = 0;
        self.index.take();
        &mut self.all
    }

    fn push(&mut self, entry: Entry) {
        self.all.push(entry);
        if let Some(index) = self.index.get_mut() {
            index.add_last(&self.all);
        }
    }
}

/// Where each name stands, plus one (0: nobody), at the first free place from its hash on.
#[derive(Clone)]
struct Index(Vec<u32>);

impl Index {
    fn of(all: &[Entry]) -> Index {
        let mut index = Index(vec![0; (all.len() * 4).next_power_of_two()]);
        for i in 0..all.len() {
            index.put(all, i);
        }
        index
    }

    fn start(&self, k: &str) -> usize {
        let mut h = rustc_hash::FxHasher::default();
        h.write(k.as_bytes());
        h.finish() as usize & (self.0.len() - 1)
    }

    fn find(&self, all: &[Entry], k: &str) -> Option<usize> {
        let mut at = self.start(k);
        while let Some(i) = (self.0[at] as usize).checked_sub(1) {
            if all[i].0 == k {
                return Some(i);
            }
            at = (at + 1) & (self.0.len() - 1);
        }
        None
    }

    /// (Of two entries with one name the first counts, as without an index.)
    fn put(&mut self, all: &[Entry], i: usize) {
        let mut at = self.start(&all[i].0);
        while self.0[at] != 0 {
            if all[self.0[at] as usize - 1].0 == all[i].0 {
                return;
            }
            at = (at + 1) & (self.0.len() - 1);
        }
        self.0[at] = i as u32 + 1;
    }

    /// One more has come to the end of the entries.
    fn add_last(&mut self, all: &[Entry]) {
        if all.len() * 2 > self.0.len() {
            *self = Index::of(all);
        } else {
            self.put(all, all.len() - 1);
        }
    }
}

/// What this `Arc` holds, for a change: a copy of its own if others have it too.
fn own<T: Clone>(all: &mut Arc<T>) -> &mut T {
    if Arc::strong_count(all) != 1 {
        *all = Arc::new((**all).clone());
    }
    fence(Ordering::Acquire);
    // SAFETY: `Arc::make_mut` without its locked instruction, as data is mostly written by who
    // made it. This is the only `Arc` to it, `&mut` keeps others from copying it, and nothing
    // here ever makes a `Weak`. The fence shows what those who let go of it wrote.
    unsafe { &mut *Arc::as_ptr(all).cast_mut() }
}

impl Entries {
    /// The very same entries, not only equal ones.
    fn same(&self, other: &Entries) -> bool {
        match (&self.0, &other.0) {
            (Held::Nothing, Held::Nothing) => true,
            (Held::Few(a), Held::Few(b)) => Arc::ptr_eq(a, b),
            (Held::Many(a), Held::Many(b)) => Arc::ptr_eq(a, b),
            (Held::Later(a), Held::Later(b)) => Arc::ptr_eq(a, b) || std::ptr::fn_addr_eq(a.make, b.make) && a.of == b.of,
            _ => false,
        }
    }

    fn place_of(&self, k: &str) -> Option<usize> {
        match &self.0 {
            Held::Nothing => None,
            Held::Few(all) => all.iter().position(|(n, _)| n == k),
            Held::Many(table) => table.find(k),
            Held::Later(l) => l.look().iter().position(|(n, _)| n == k),
        }
    }

    /// The value there, for a change. (The names stay as they are.)
    fn value_at(&mut self, i: usize) -> &mut Tag {
        if let Held::Later(_) = self.0 {
            return &mut self[i].1;
        }
        match &mut self.0 {
            Held::Nothing | Held::Later(_) => unreachable!("found in nothing"),
            Held::Few(all) => &mut own(all)[i].1,
            Held::Many(table) => &mut own(table).all[i].1,
        }
    }

    fn append(&mut self, entry: Entry) {
        if let Held::Many(table) = &mut self.0 {
            return own(table).push(entry);
        }
        let all = &mut **self;
        all.push(entry);
        if all.len() >= MANY {
            *self = Entries::from(std::mem::take(all));
        }
    }
}

impl From<Vec<Entry>> for Entries {
    fn from(all: Vec<Entry>) -> Entries {
        Entries(match all.len() {
            0 => Held::Nothing,
            1..MANY => Held::Few(Arc::new(all)),
            _ => Held::Many(Arc::new(Table { all, ..Default::default() })),
        })
    }
}

impl std::ops::Deref for Entries {
    type Target = Vec<Entry>;
    fn deref(&self) -> &Vec<Entry> {
        static NOTHING: Vec<Entry> = Vec::new();
        match &self.0 {
            Held::Nothing => &NOTHING,
            Held::Few(all) => all,
            Held::Many(table) => &table.all,
            Held::Later(l) => l.look(),
        }
    }
}

impl std::ops::DerefMut for Entries {
    fn deref_mut(&mut self) -> &mut Vec<Entry> {
        match &self.0 {
            Held::Nothing => self.0 = Held::Few(Arc::default()),
            Held::Later(l) => self.0 = Held::Few(Arc::new(l.look().clone())),
            _ => {}
        }
        match &mut self.0 {
            Held::Nothing | Held::Later(_) => unreachable!("just made"),
            Held::Few(all) => own(all),
            Held::Many(table) => own(table).open(),
        }
    }
}

impl IntoIterator for Entries {
    type Item = Entry;
    type IntoIter = std::vec::IntoIter<Entry>;
    fn into_iter(self) -> Self::IntoIter {
        match self.0 {
            Held::Nothing => Vec::new(),
            Held::Few(all) => Arc::unwrap_or_clone(all),
            Held::Many(table) => Arc::try_unwrap(table).map_or_else(|table| table.all.clone(), |table| table.all),
            Held::Later(l) => l.look().clone(),
        }
        .into_iter()
    }
}

impl<'a> IntoIterator for &'a Entries {
    type Item = &'a (String, Tag);
    type IntoIter = std::slice::Iter<'a, (String, Tag)>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Entries {
    type Item = &'a mut (String, Tag);
    type IntoIter = std::slice::IterMut<'a, (String, Tag)>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl std::fmt::Debug for Compound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Compound").field(&*self.0).finish()
    }
}

impl Compound {
    /// One that is written down only when somebody looks into it: until then it is no more than
    /// the numbers `make` makes it from. (For what a block keeps that changes all the time and is
    /// hardly ever looked at.)
    pub fn later(make: fn([i32; 6]) -> Vec<(String, Tag)>, of: [i32; 6]) -> Compound {
        Compound(Entries(Held::Later(Arc::new(Later { make, of, made: OnceLock::new() }))))
    }

    /// Let go of the room it was read into and does not need, for one that is kept for long.
    pub fn fit(&mut self) {
        if self.0.is_empty() {
            self.0 = Entries::default();
            return;
        }
        self.0.shrink_to_fit();
        self.0.iter_mut().for_each(|(_, t)| t.fit());
    }
}

impl Tag {
    fn fit(&mut self) {
        match self {
            Tag::Compound(c) => c.fit(),
            Tag::List(_, all) => {
                all.shrink_to_fit();
                all.iter_mut().for_each(Tag::fit);
            }
            _ => {}
        }
    }
}

/// The same entries, in whatever order they stand.
impl PartialEq for Compound {
    fn eq(&self, other: &Compound) -> bool {
        if self.0.same(&other.0) {
            return true;
        }
        if self.0.len() != other.0.len() {
            return false;
        }
        // Looking for each of very many entries would take ages (where there is no index).
        let names: Option<rustc_hash::FxHashMap<&str, &Tag>> =
            (self.0.len() > MANY && matches!(other.0.0, Held::Few(_)) && self.0.iter().zip(&other.0).any(|(a, b)| a.0 != b.0)).then(|| other.0.iter().rev().map(|(k, v)| (k.as_str(), v)).collect());
        self.0.iter().enumerate().all(|(i, (k, v))| {
            let (name, there) = &other.0[i];
            match &names {
                _ if name == k => v == there,
                Some(names) => names.get(k.as_str()) == Some(&v),
                None => other.get(k) == Some(v),
            }
        })
    }
}

#[derive(Debug)]
pub struct NbtError(pub &'static str);
impl fmt::Display for NbtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for NbtError {}
type R<T> = Result<T, NbtError>;

impl Tag {
    pub fn id(&self) -> u8 {
        match self {
            Tag::Byte(_) => 1,
            Tag::Short(_) => 2,
            Tag::Int(_) => 3,
            Tag::Long(_) => 4,
            Tag::Float(_) => 5,
            Tag::Double(_) => 6,
            Tag::ByteArray(_) => 7,
            Tag::String(_) => 8,
            Tag::List(..) => 9,
            Tag::Compound(_) => 10,
            Tag::IntArray(_) => 11,
            Tag::LongArray(_) => 12,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        Some(match *self {
            Tag::Byte(v) => v as i64,
            Tag::Short(v) => v as i64,
            Tag::Int(v) => v as i64,
            Tag::Long(v) => v,
            _ => return None,
        })
    }
    /// (Vanilla's tags know one zero only, `FloatTag.valueOf`: adding 0 leaves -0.0 its sign no
    /// more, and any other number as it is. The same where numbers are written below.)
    pub fn as_f64(&self) -> Option<f64> {
        Some(match *self {
            Tag::Float(v) => (v + 0.0) as f64,
            Tag::Double(v) => v + 0.0,
            _ => return self.as_i64().map(|v| v as f64),
        })
    }
    /// Numbers of any kind as vanilla reads them where a whole one is wanted (`NumericTag`): a
    /// fraction goes down to the next (and stops at the largest there is), whole ones lose what does
    /// not fit.
    pub fn long(&self) -> Option<i64> {
        Some(match *self {
            Tag::Float(v) => (v as f64).floor() as i64,
            Tag::Double(v) => v.floor() as i64,
            _ => return self.as_i64(),
        })
    }
    pub fn int(&self) -> Option<i64> {
        let v = self.long()?;
        Some(if matches!(self, Tag::Float(_) | Tag::Double(_)) { v.clamp(i32::MIN as i64, i32::MAX as i64) } else { v as i32 as i64 })
    }
    pub fn short(&self) -> Option<i16> {
        let v = self.long()?;
        Some(if matches!(self, Tag::Float(_) | Tag::Double(_)) { v.clamp(i16::MIN as i64, i16::MAX as i64) as i16 } else { v as i16 })
    }
    pub fn byte(&self) -> Option<i8> {
        let v = self.long()?;
        Some(if matches!(self, Tag::Float(_) | Tag::Double(_)) { v.clamp(i8::MIN as i64, i8::MAX as i64) as i8 } else { v as i8 })
    }
    /// A number of any kind where a codec wants an int: a fraction is cut off.
    pub fn cut(&self) -> Option<i32> {
        Some(match *self {
            Tag::Float(v) => v as i32,
            Tag::Double(v) => v as i32,
            _ => self.as_i64()? as i32,
        })
    }
    /// The first `N` of a list or array of numbers, as vanilla's codecs read a position or a UUID:
    /// nothing if there are fewer or something else is among them.
    pub fn ints<const N: usize>(&self) -> Option<[i32; N]> {
        let v: Vec<i32> = match self {
            Tag::IntArray(v) => return v.first_chunk().copied(),
            Tag::List(_, l) => l.iter().map(Tag::cut).collect::<Option<_>>()?,
            Tag::ByteArray(v) => v.iter().map(|&b| b as i8 as i32).collect(),
            Tag::LongArray(v) => v.iter().map(|&l| l as i32).collect(),
            _ => return None,
        };
        v.first_chunk().copied()
    }
    /// The first `N` numbers of a list or array (`Vec3.CODEC` and its like; what is no number in it
    /// is passed over).
    pub fn numbers<const N: usize>(&self) -> Option<[f64; N]> {
        let v: Vec<f64> = match self {
            Tag::List(_, l) => l.iter().filter_map(Tag::as_f64).take(N).collect(),
            Tag::IntArray(v) => v.iter().map(|&i| i as f64).collect(),
            Tag::ByteArray(v) => v.iter().map(|&b| b as i8 as f64).collect(),
            Tag::LongArray(v) => v.iter().map(|&l| l as f64).collect(),
            _ => return None,
        };
        v.first_chunk().copied()
    }
    pub fn as_str(&self) -> Option<&str> {
        if let Tag::String(s) = self { Some(s) } else { None }
    }
    pub fn as_compound(&self) -> Option<&Compound> {
        if let Tag::Compound(c) = self { Some(c) } else { None }
    }
    pub fn as_list(&self) -> Option<&[Tag]> {
        if let Tag::List(_, v) = self { Some(v) } else { None }
    }
}

/// Which of a thing's data somebody asks for: all of it, or what goes by these names. Commands mostly
/// look at one field of an entity, and working out all the others would be the most of the work.
#[derive(Clone, Copy, Debug)]
pub struct Want<'a>(Option<&'a [&'a str]>);

impl<'a> Want<'a> {
    pub const ALL: Want<'static> = Want(None);

    pub fn only(names: &'a [&'a str]) -> Want<'a> {
        Want(Some(names))
    }
    pub fn has(self, name: &str) -> bool {
        self.0.is_none_or(|w| w.contains(&name))
    }
    pub fn all(self) -> bool {
        self.0.is_none()
    }
    #[cfg(test)]
    pub fn names(self) -> &'a [&'a str] {
        self.0.unwrap_or_default()
    }
    /// Whether something is asked for that is not among these.
    pub fn beyond(self, names: &[&str]) -> bool {
        self.0.is_none_or(|w| w.iter().any(|n| !names.contains(n)))
    }
}

/// Data being gathered for somebody who may want only some of it (`Want`).
pub struct Picked<'a> {
    pub data: Compound,
    pub want: Want<'a>,
}

impl<'a> Picked<'a> {
    pub fn new(want: Want<'a>) -> Picked<'a> {
        Picked { data: Compound::new(), want }
    }
    /// What is already written, as far as it is wanted.
    pub fn from(data: &Compound, want: Want<'a>) -> Picked<'a> {
        let data = if want.all() { data.clone() } else { Compound::of(data.0.iter().filter(|e| want.has(&e.0)).cloned().collect()) };
        Picked { data, want }
    }
    /// A field, worked out if it is wanted.
    pub fn put(&mut self, name: &str, value: impl FnOnce() -> Tag) {
        if self.want.has(name) {
            self.data.insert(name, value());
        }
    }
    /// A field that is only there with a value.
    pub fn put_some(&mut self, name: &str, value: impl FnOnce() -> Option<Tag>) {
        if self.want.has(name)
            && let Some(v) = value()
        {
            self.data.insert(name, v);
        }
    }
    /// The same, where an older value may stand.
    pub fn put_or_remove(&mut self, name: &str, value: impl FnOnce() -> Option<Tag>) {
        if self.want.has(name) {
            match value() {
                Some(v) => self.data.insert(name, v),
                None => _ = self.data.remove(name),
            }
        }
    }
}

/// Vanilla `NbtUtils.compareNbt` with partial lists: everything in `expected` is in `actual`.
pub fn has_all(expected: &Tag, actual: &Tag) -> bool {
    match (expected, actual) {
        (Tag::Compound(e), Tag::Compound(a)) => a.holds(e),
        (Tag::List(_, e), Tag::List(_, a)) => {
            if e.is_empty() {
                a.is_empty()
            } else {
                e.iter().all(|ev| a.iter().any(|av| has_all(ev, av)))
            }
        }
        _ => expected == actual,
    }
}

impl Compound {
    pub const fn new() -> Self {
        Self(Entries(Held::Nothing))
    }
    /// One of these entries, each name once.
    pub fn of(entries: Vec<(String, Tag)>) -> Self {
        Self(entries.into())
    }
    /// `has_all` for two compounds: all of `wanted` is in this one.
    pub fn holds(&self, wanted: &Compound) -> bool {
        self.0.same(&wanted.0) || wanted.0.iter().all(|(k, v)| self.get(k).is_some_and(|is| has_all(v, is)))
    }
    pub fn get(&self, k: &str) -> Option<&Tag> {
        self.0.place_of(k).map(|i| &self.0[i].1)
    }
    pub fn get_mut(&mut self, k: &str) -> Option<&mut Tag> {
        let i = self.0.place_of(k)?;
        Some(self.0.value_at(i))
    }
    pub fn insert(&mut self, k: impl Into<String>, v: Tag) {
        let k = k.into();
        match self.0.place_of(&k) {
            Some(i) => *self.0.value_at(i) = v,
            None => self.0.append((k, v)),
        }
    }
    pub fn remove(&mut self, k: &str) -> Option<Tag> {
        let i = self.0.place_of(k)?;
        Some(self.0.remove(i).1)
    }
    /// Any number as a whole one that fits in an `i32` (`getIntOr`; see `Tag::long`).
    pub fn int(&self, k: &str) -> Option<i64> {
        self.get(k)?.int()
    }
    pub fn long(&self, k: &str) -> Option<i64> {
        self.get(k)?.long()
    }
    pub fn short(&self, k: &str) -> Option<i16> {
        self.get(k)?.short()
    }
    pub fn byte(&self, k: &str) -> Option<i8> {
        self.get(k)?.byte()
    }
    /// `getBooleanOr`: any number whose last byte is not 0.
    pub fn bool(&self, k: &str) -> Option<bool> {
        self.byte(k).map(|b| b != 0)
    }
    /// The same where it is off if nothing is said.
    pub fn flag(&self, k: &str) -> bool {
        self.bool(k) == Some(true)
    }
    /// See `Tag::ints` and `Tag::numbers`.
    pub fn ints<const N: usize>(&self, k: &str) -> Option<[i32; N]> {
        self.get(k)?.ints()
    }
    pub fn numbers<const N: usize>(&self, k: &str) -> Option<[f64; N]> {
        self.get(k)?.numbers()
    }
    /// Any number, cut to a whole one as vanilla's codecs do (`4.9d` is 4).
    pub fn whole(&self, k: &str) -> Option<i64> {
        self.get(k)?.cut().map(i64::from)
    }
    pub fn float(&self, k: &str) -> Option<f64> {
        self.get(k)?.as_f64()
    }
    pub fn str(&self, k: &str) -> Option<&str> {
        self.get(k)?.as_str()
    }
    pub fn compound(&self, k: &str) -> Option<&Compound> {
        self.get(k)?.as_compound()
    }
    pub fn list(&self, k: &str) -> Option<&[Tag]> {
        self.get(k)?.as_list()
    }
    pub fn long_array(&self, k: &str) -> Option<&[i64]> {
        if let Some(Tag::LongArray(v)) = self.get(k) { Some(v) } else { None }
    }
    pub fn byte_array(&self, k: &str) -> Option<&[u8]> {
        if let Some(Tag::ByteArray(v)) = self.get(k) { Some(v) } else { None }
    }
}

// ---------------- what clients send ----------------

/// The memory all tags of one packet may take, by a rough count. (Vanilla counts the same way
/// and allows a quarter of this for each tag.) The largest honest thing is a box full of
/// written books, which stays under half of it.
const PACKET_MEMORY: usize = 8 << 20;
/// How deep the tags of a packet may nest. Files may go to 512, and what a packet brought is
/// saved a few levels further down.
const PACKET_DEPTH: u32 = 128;
/// Stacks in stacks: vanilla's bundles get full before they are 16 deep.
const STACKS_DEEP: u32 = 24;

thread_local! {
    /// What the packet being read may still take; everything else is read without a limit.
    static LEFT: Cell<usize> = const { Cell::new(usize::MAX) };
    static STACKS: Cell<u32> = const { Cell::new(0) };
}

/// While this lives, tags and items read on this thread are a client's packet: they may only
/// take so much memory and nest so deep.
pub struct FromClient(());

pub fn from_client() -> FromClient {
    LEFT.set(PACKET_MEMORY);
    FromClient(())
}

impl Drop for FromClient {
    fn drop(&mut self) {
        LEFT.set(usize::MAX);
    }
}

/// Something that takes about this much memory was read.
#[inline]
pub fn takes(bytes: usize) -> R<()> {
    let left = LEFT.get();
    if left == usize::MAX {
        return Ok(());
    }
    LEFT.set(left.checked_sub(bytes).ok_or(NbtError("too much data in one packet"))?);
    Ok(())
}

/// While this lives, an item stack is being read, maybe inside another one's.
pub struct InStack(());

pub fn in_stack() -> R<InStack> {
    let deep = STACKS.get();
    if deep >= STACKS_DEEP {
        return Err(NbtError("items nest too deep"));
    }
    STACKS.set(deep + 1);
    Ok(InStack(()))
}

impl Drop for InStack {
    fn drop(&mut self) {
        STACKS.set(STACKS.get() - 1);
    }
}

/// A tag in a list or a compound, without what it points to.
pub const TAG_BYTES: usize = std::mem::size_of::<Tag>();

// ---------------- reading ----------------

/// Reads NBT piece by piece, for files too big to take apart into tags first
/// (`read_root_with`).
pub struct Rd<'a> {
    b: &'a [u8],
    i: usize,
    depth: u32,
    deepest: u32,
}

/// How deep the tags of a file may nest (vanilla's limit too).
const FILE_DEPTH: u32 = 512;

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let end = self.i.checked_add(n).ok_or(NbtError("overflow"))?;
        let s = self.b.get(self.i..end).ok_or(NbtError("unexpected end of NBT"))?;
        self.i = end;
        Ok(s)
    }
    fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }
    fn arr<const N: usize>(&mut self) -> R<[u8; N]> {
        Ok(self.take(N)?.try_into().unwrap())
    }
    fn len(&mut self) -> R<usize> {
        let n = i32::from_be_bytes(self.arr()?);
        if n < 0 {
            return Err(NbtError("negative length"));
        }
        let n = n as usize;
        if n > self.b.len() - self.i {
            return Err(NbtError("length exceeds data"));
        }
        Ok(n)
    }
    fn string(&mut self) -> R<String> {
        let n = u16::from_be_bytes(self.arr()?) as usize;
        Ok(decode_mutf8(self.take(n)?))
    }
    /// The fields of a compound, by name and tag type: `f` must read each one's payload.
    pub fn fields(&mut self, mut f: impl FnMut(&mut Self, &[u8], u8) -> R<()>) -> R<()> {
        self.depth += 1;
        if self.depth > self.deepest {
            return Err(NbtError("NBT too deep"));
        }
        loop {
            let t = self.u8()?;
            if t == 0 {
                break;
            }
            let n = u16::from_be_bytes(self.arr()?) as usize;
            let name = self.take(n)?;
            f(self, name, t)?;
        }
        self.depth -= 1;
        Ok(())
    }
    /// The elements of a list, by tag type: `f` must read each one's payload.
    pub fn elements(&mut self, mut f: impl FnMut(&mut Self, u8) -> R<()>) -> R<()> {
        let t = self.u8()?;
        let n = self.len()?;
        (0..n).try_for_each(|_| f(self, t))
    }
    /// Goes past what is not needed.
    pub fn skip(&mut self, t: u8) -> R<()> {
        let size = match t {
            1 => 1,
            2 => 2,
            3 | 5 => 4,
            4 | 6 => 8,
            7 => self.len()?,
            8 => u16::from_be_bytes(self.arr()?) as usize,
            11 => self.len()?.saturating_mul(4),
            12 => self.len()?.saturating_mul(8),
            9 => {
                self.depth += 1;
                if self.depth > self.deepest {
                    return Err(NbtError("NBT too deep"));
                }
                self.elements(|r, t| r.skip(t))?;
                self.depth -= 1;
                0
            }
            10 => return self.fields(|r, _, t| r.skip(t)),
            _ => return Err(NbtError("bad tag type")),
        };
        self.take(size).map(drop)
    }
    /// The bytes of a payload as they are, for `read_payload`.
    pub fn raw(&mut self, t: u8) -> R<&'a [u8]> {
        let from = self.i;
        self.skip(t)?;
        Ok(&self.b[from..self.i])
    }
    pub fn payload(&mut self, t: u8) -> R<Tag> {
        let before = self.i;
        let tag = self.payload_of(t)?;
        if self.deepest == PACKET_DEPTH {
            // (What lies in it was counted by itself.)
            takes(TAG_BYTES + if matches!(t, 9 | 10) { 0 } else { self.i - before })?;
        }
        Ok(tag)
    }
    fn payload_of(&mut self, t: u8) -> R<Tag> {
        Ok(match t {
            1 => Tag::Byte(self.u8()? as i8),
            2 => Tag::Short(i16::from_be_bytes(self.arr()?)),
            3 => Tag::Int(i32::from_be_bytes(self.arr()?)),
            4 => Tag::Long(i64::from_be_bytes(self.arr()?)),
            5 => Tag::Float(f32::from_be_bytes(self.arr()?)),
            6 => Tag::Double(f64::from_be_bytes(self.arr()?)),
            7 => {
                let n = self.len()?;
                Tag::ByteArray(self.take(n)?.to_vec())
            }
            8 => Tag::String(self.string()?),
            9 => {
                let et = self.u8()?;
                let n = self.len()?;
                self.depth += 1;
                if self.depth > self.deepest {
                    return Err(NbtError("NBT too deep"));
                }
                let mut v = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    let e = self.payload(et)?;
                    // Unwrap {"": element} (a list of mixed types).
                    v.push(match e {
                        Tag::Compound(mut c) if et == 10 && is_wrapper(&c) => c.0.pop().unwrap().1,
                        e => e,
                    });
                }
                self.depth -= 1;
                Tag::List(if n == 0 { 0 } else { et }, v)
            }
            10 => {
                self.depth += 1;
                if self.depth > self.deepest {
                    return Err(NbtError("NBT too deep"));
                }
                let mut all = Vec::new();
                loop {
                    let et = self.u8()?;
                    if et == 0 {
                        break;
                    }
                    let k = self.string()?;
                    if self.deepest == PACKET_DEPTH {
                        takes(std::mem::size_of::<String>() + k.len())?;
                    }
                    let v = self.payload(et)?;
                    all.push((k, v));
                }
                self.depth -= 1;
                Tag::Compound(Compound::of(all))
            }
            11 => {
                let n = self.len()?;
                let raw = self.take(n.checked_mul(4).ok_or(NbtError("overflow"))?)?;
                Tag::IntArray(raw.chunks_exact(4).map(|c| i32::from_be_bytes(c.try_into().unwrap())).collect())
            }
            12 => {
                let n = self.len()?;
                let raw = self.take(n.checked_mul(8).ok_or(NbtError("overflow"))?)?;
                Tag::LongArray(raw.chunks_exact(8).map(|c| i64::from_be_bytes(c.try_into().unwrap())).collect())
            }
            _ => return Err(NbtError("bad tag type")),
        })
    }
}

/// Read a named root compound (files). Returns the compound; the root name is dropped.
pub fn read_root(b: &[u8]) -> R<Compound> {
    let mut r = Rd { b, i: 0, depth: 0, deepest: FILE_DEPTH };
    if r.u8()? != 10 {
        return Err(NbtError("root is not a compound"));
    }
    r.string()?;
    match r.payload(10)? {
        Tag::Compound(c) => Ok(c),
        _ => unreachable!(),
    }
}

/// Read a named root compound (files) field by field (`Rd::fields`).
pub fn read_root_with<'a>(b: &'a [u8], f: impl FnMut(&mut Rd<'a>, &[u8], u8) -> R<()>) -> R<()> {
    let mut r = Rd { b, i: 0, depth: 0, deepest: FILE_DEPTH };
    if r.u8()? != 10 {
        return Err(NbtError("root is not a compound"));
    }
    r.string()?;
    r.fields(f)
}

/// Read a tag of a file from its kind and its payload (`Rd::raw`).
pub fn read_payload(kind: u8, b: &[u8]) -> R<Tag> {
    Rd { b, i: 0, depth: 0, deepest: FILE_DEPTH }.payload(kind)
}

/// Read a nameless root tag (network NBT since 1.20.2). Returns the tag and bytes used.
pub fn read_network(b: &[u8]) -> R<(Tag, usize)> {
    let deepest = if LEFT.get() == usize::MAX { FILE_DEPTH } else { PACKET_DEPTH };
    let mut r = Rd { b, i: 0, depth: 0, deepest };
    let t = r.u8()?;
    let tag = r.payload(t)?;
    Ok((tag, r.i))
}

// ---------------- writing ----------------

pub fn put_str(out: &mut Vec<u8>, s: &str) {
    let enc = encode_mutf8(s);
    let mut end = enc.len().min(u16::MAX as usize);
    // (Half a letter at the end would throw players out: their game takes the text for a broken one.)
    while enc.get(end).is_some_and(|b| b & 0xc0 == 0x80) {
        end -= 1;
    }
    out.extend_from_slice(&(end as u16).to_be_bytes());
    out.extend_from_slice(&enc[..end]);
}

pub fn put_payload(out: &mut Vec<u8>, t: &Tag) {
    match t {
        Tag::Byte(v) => out.push(*v as u8),
        Tag::Short(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Float(v) => out.extend_from_slice(&(v + 0.0).to_be_bytes()),
        Tag::Double(v) => out.extend_from_slice(&(v + 0.0).to_be_bytes()),
        Tag::ByteArray(v) => {
            out.extend_from_slice(&(v.len() as i32).to_be_bytes());
            out.extend_from_slice(v);
        }
        Tag::String(s) => put_str(out, s),
        Tag::List(et, v) => {
            // Lists of mixed types (vanilla allows them since 1.21.5) go out as compounds,
            // the elements that are not compounds wrapped in {"": element}.
            let first = v.first().map_or(0, Tag::id);
            if v.iter().all(|e| e.id() == first) {
                out.push(if v.is_empty() { 0 } else if first == 0 { *et } else { first });
                out.extend_from_slice(&(v.len() as i32).to_be_bytes());
                for e in v {
                    put_payload(out, e);
                }
            } else {
                out.push(10);
                out.extend_from_slice(&(v.len() as i32).to_be_bytes());
                for e in v {
                    match e {
                        Tag::Compound(c) if !is_wrapper(c) => put_compound_body(out, c),
                        _ => {
                            out.push(e.id());
                            put_str(out, "");
                            put_payload(out, e);
                            out.push(0);
                        }
                    }
                }
            }
        }
        Tag::Compound(c) => put_compound_body(out, c),
        Tag::IntArray(v) => {
            out.extend_from_slice(&(v.len() as i32).to_be_bytes());
            for x in v {
                out.extend_from_slice(&x.to_be_bytes());
            }
        }
        Tag::LongArray(v) => {
            out.extend_from_slice(&(v.len() as i32).to_be_bytes());
            for x in v {
                out.extend_from_slice(&x.to_be_bytes());
            }
        }
    }
}

/// The type a list is written with, and its elements: those of a list of several kinds as
/// compounds (as `put_payload` does it for Java).
pub fn list_as_written(v: &[Tag]) -> (u8, std::borrow::Cow<'_, [Tag]>) {
    let first = v.first().map_or(0, Tag::id);
    if v.iter().all(|e| e.id() == first) {
        return (first, v.into());
    }
    let all = v.iter().map(|e| match e {
        Tag::Compound(c) if !is_wrapper(c) => e.clone(),
        e => Tag::Compound(Compound::of(vec![(String::new(), e.clone())])),
    });
    (10, all.collect::<Vec<_>>().into())
}

/// A compound standing for a list element that is not one (`ListTag.isWrapper`).
fn is_wrapper(c: &Compound) -> bool {
    c.0.len() == 1 && c.0[0].0.is_empty()
}

/// An entry of a compound.
pub fn put_named(out: &mut Vec<u8>, name: &str, v: &Tag) {
    out.push(v.id());
    put_str(out, name);
    put_payload(out, v);
}

fn put_compound_body(out: &mut Vec<u8>, c: &Compound) {
    c.0.iter().for_each(|(k, v)| put_named(out, k, v));
    out.push(0);
}

/// Write a named root compound (files).
pub fn write_root(c: &Compound, out: &mut Vec<u8>) {
    out.push(10);
    put_str(out, "");
    put_compound_body(out, c);
}

/// Reorder every compound's keys the way a Java `HashMap` iterates them (vanilla's
/// `CompoundTag`), so a tag vanilla would build from a codec is written byte for byte alike.
pub fn java_map_order(t: &mut Tag) {
    match t {
        Tag::Compound(c) => {
            for (_, v) in c.0.iter_mut() {
                java_map_order(v);
            }
            let cap = java_table_size(c.0.len());
            // Stable: keys sharing a bucket keep their insertion order.
            c.0.sort_by_key(|(k, _)| java_bucket(k, cap));
        }
        Tag::List(_, l) => l.iter_mut().for_each(java_map_order),
        _ => {}
    }
}

/// A Java `HashMap` table's size for `n` entries: 16, doubled while the entries pass three
/// quarters of it.
pub fn java_table_size(n: usize) -> usize {
    let mut cap = 16usize;
    while n > cap * 3 / 4 {
        cap *= 2;
    }
    cap
}

/// Java's `String.hashCode`.
pub fn java_string_hash(k: &str) -> i32 {
    k.encode_utf16().fold(0i32, |h, u| h.wrapping_mul(31).wrapping_add(u as i32))
}

/// The bucket a key with this `hashCode` lands in (spread like `HashMap.hash`).
pub fn java_hash_bucket(h: i32, cap: usize) -> usize {
    ((h ^ ((h as u32) >> 16) as i32) as u32 as usize) & (cap - 1)
}

/// The bucket of a string key (`String.hashCode`, spread like `HashMap.hash`).
fn java_bucket(k: &str, cap: usize) -> usize {
    java_hash_bucket(java_string_hash(k), cap)
}

/// Put items, given in the order they went in, in the order a Java `HashMap` or `HashSet`
/// with `cap` buckets iterates them (stable: a bucket keeps its insertion order).
pub fn java_hash_sort<T>(v: &mut [T], cap: usize, hash: impl Fn(&T) -> i32) {
    v.sort_by_cached_key(|e| java_hash_bucket(hash(e), cap));
}

/// Strings in the order a Java `HashSet` filled in this order iterates them (entity tags
/// are one: vanilla saves and lists them that way).
pub fn java_set_order(v: &mut [String]) {
    let cap = java_table_size(v.len());
    v.sort_by_key(|k| java_bucket(k, cap));
}

/// Write a nameless root tag (network).
pub fn write_network(t: &Tag, out: &mut Vec<u8>) {
    out.push(t.id());
    put_payload(out, t);
}

/// Write a root compound in Bedrock's network NBT (little-endian, varint lengths and
/// zigzag varint ints), as BlockActorData and chunk block entities use.
pub fn write_bedrock_network(c: &Compound, out: &mut Vec<u8>) {
    fn uvar(out: &mut Vec<u8>, mut v: u32) {
        while v >= 0x80 {
            out.push(v as u8 | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }
    fn uvar64(out: &mut Vec<u8>, mut v: u64) {
        while v >= 0x80 {
            out.push(v as u8 | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    }
    fn s(out: &mut Vec<u8>, v: &str) {
        uvar(out, v.len() as u32);
        out.extend_from_slice(v.as_bytes());
    }
    fn payload(out: &mut Vec<u8>, t: &Tag) {
        match t {
            Tag::Byte(v) => out.push(*v as u8),
            Tag::Short(v) => out.extend_from_slice(&v.to_le_bytes()),
            Tag::Int(v) => uvar(out, ((v << 1) ^ (v >> 31)) as u32),
            Tag::Long(v) => uvar64(out, ((v << 1) ^ (v >> 63)) as u64),
            Tag::Float(v) => out.extend_from_slice(&(v + 0.0).to_le_bytes()),
            Tag::Double(v) => out.extend_from_slice(&(v + 0.0).to_le_bytes()),
            Tag::ByteArray(v) => {
                payload(out, &Tag::Int(v.len() as i32));
                out.extend_from_slice(v);
            }
            Tag::String(v) => s(out, v),
            Tag::List(_, v) => {
                let (ty, v) = list_as_written(v);
                out.push(ty);
                payload(out, &Tag::Int(v.len() as i32));
                v.iter().for_each(|e| payload(out, e));
            }
            Tag::Compound(c) => {
                for (k, v) in &c.0 {
                    out.push(v.id());
                    s(out, k);
                    payload(out, v);
                }
                out.push(0);
            }
            Tag::IntArray(v) => {
                payload(out, &Tag::Int(v.len() as i32));
                v.iter().for_each(|&x| payload(out, &Tag::Int(x)));
            }
            Tag::LongArray(v) => {
                payload(out, &Tag::Int(v.len() as i32));
                v.iter().for_each(|&x| payload(out, &Tag::Long(x)));
            }
        }
    }
    out.push(10);
    s(out, "");
    payload(out, &Tag::Compound(c.clone()));
}

// Java "modified UTF-8": NUL is 0xC0 0x80 and supplementary characters are surrogate pairs.
pub(crate) fn decode_mutf8(b: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(b) {
        if !b.contains(&0xed) {
            return s.to_string();
        }
    }
    let mut units: Vec<u16> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as u32;
        let (u, n) = if c < 0x80 {
            (c, 1)
        } else if c & 0xe0 == 0xc0 && i + 1 < b.len() {
            (((c & 0x1f) << 6) | (b[i + 1] as u32 & 0x3f), 2)
        } else if c & 0xf0 == 0xe0 && i + 2 < b.len() {
            (((c & 0x0f) << 12) | ((b[i + 1] as u32 & 0x3f) << 6) | (b[i + 2] as u32 & 0x3f), 3)
        } else {
            (0xfffd, 1)
        };
        units.push(u as u16);
        i += n;
    }
    String::from_utf16_lossy(&units)
}

fn encode_mutf8(s: &str) -> std::borrow::Cow<'_, [u8]> {
    if s.bytes().all(|b| b != 0 && b < 0xf0) {
        return std::borrow::Cow::Borrowed(s.as_bytes());
    }
    let mut out = Vec::with_capacity(s.len() + 8);
    for u in s.encode_utf16() {
        let u = u as u32;
        if u != 0 && u < 0x80 {
            out.push(u as u8);
        } else if u < 0x800 {
            out.push(0xc0 | (u >> 6) as u8);
            out.push(0x80 | (u & 0x3f) as u8);
        } else {
            out.push(0xe0 | (u >> 12) as u8);
            out.push(0x80 | ((u >> 6) & 0x3f) as u8);
            out.push(0x80 | (u & 0x3f) as u8);
        }
    }
    std::borrow::Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data pack's dictionary: written and asked by name, however many there are.
    #[test]
    fn very_many_entries_are_found_at_once() {
        let begun = std::time::Instant::now();
        let (mut big, name) = (Compound::new(), |i: i32| format!("minecraft:thing_{i}"));
        for i in 0..200_000 {
            big.insert(name(i), Tag::Int(i));
        }
        for i in 0..200_000 {
            assert_eq!(big.get(&name(i)), Some(&Tag::Int(i)));
        }
        // A copy that is written to leaves the other as it was.
        let mut copy = big.clone();
        copy.insert(name(7), Tag::Int(-7));
        copy.insert("one more", Tag::Int(1));
        assert_eq!((big.get(&name(7)), big.get("one more")), (Some(&Tag::Int(7)), None));
        assert!(big != copy && copy.holds(&Compound::of(vec![(name(7), Tag::Int(-7))])));
        // Seconds, where each name would have been looked for from the first entry on.
        assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
    }

    /// What is too long for a text ends with a whole letter.
    #[test]
    fn long_texts_end_with_a_whole_letter() {
        for (letter, len) in [("x", 65_535), ("é", 65_534), ("日", 65_535), ("x日", 65_533), ("x\u{1f600}", 65_535)] {
            let long = Tag::String(letter.repeat(70_000));
            let mut out = Vec::new();
            put_payload(&mut out, &long);
            assert_eq!((usize::from(u16::from_be_bytes([out[0], out[1]])), out.len()), (len, len + 2), "{letter}");
            assert!(matches!(read_payload(8, &out), Ok(Tag::String(s)) if s.starts_with(letter)), "{letter}");
        }
    }

    /// The index changes nothing but the time it takes.
    #[test]
    fn many_entries_answer_as_few_do() {
        let mut rng = fastrand::Rng::with_seed(26);
        for round in 0..60 {
            let (mut c, mut plain): (Compound, Vec<(String, Tag)>) = (Compound::new(), Vec::new());
            if round % 3 == 0 {
                // (Files may hold a name twice: the first counts.)
                plain = (0..rng.i32(60..200)).map(|i| (rng.u8(..).to_string(), Tag::Int(i))).collect();
                c = Compound::of(plain.clone());
            }
            let kept = (c.clone(), plain.clone());
            for i in 0..600 {
                let k = rng.u16(0..300).to_string();
                let at = plain.iter().position(|(n, _)| *n == k);
                match rng.u8(0..12) {
                    0..5 => {
                        c.insert(k.as_str(), Tag::Int(i));
                        match at {
                            Some(at) => plain[at].1 = Tag::Int(i),
                            None => plain.push((k, Tag::Int(i))),
                        }
                    }
                    5 => assert_eq!(c.remove(&k), at.map(|at| plain.remove(at).1)),
                    6 => assert_eq!(c.get_mut(&k).map(|v| std::mem::replace(v, Tag::Int(-i))), at.map(|at| std::mem::replace(&mut plain[at].1, Tag::Int(-i)))),
                    7 if rng.u8(0..20) == 0 => {
                        c.0.retain(|(n, _)| n.len() > 1);
                        plain.retain(|(n, _)| n.len() > 1);
                    }
                    8 if rng.u8(0..20) == 0 => {
                        c.0.reverse();
                        plain.reverse();
                    }
                    _ => assert_eq!(c.get(&k), at.map(|at| &plain[at].1)),
                }
            }
            assert_eq!(*c.0, plain);
            assert_eq!(*kept.0.0, kept.1);
        }
    }

    /// A list in a list ... with an empty one inside.
    fn nested(levels: usize) -> Vec<u8> {
        let mut b = vec![9];
        for _ in 1..levels {
            b.extend([9, 0, 0, 0, 1]);
        }
        b.extend([0, 0, 0, 0, 0]);
        b
    }

    /// Copies share what they hold until one is changed, and then still all but what lies on the way.
    #[test]
    fn copies_are_shared_until_changed() {
        let inner = |n: i32| Tag::Compound(Compound::of(vec![("n".into(), Tag::Int(n))]));
        let mut a = Compound::of(vec![("x".into(), inner(1)), ("y".into(), inner(2))]);
        let b = a.clone();
        assert!(a.0.same(&b.0) && a == b && !a.0.same(&Compound::new().0));
        let Some(Tag::Compound(x)) = a.get_mut("x") else { panic!() };
        x.insert("n", Tag::Int(5));
        assert_eq!((a.compound("x").unwrap().int("n"), b.compound("x").unwrap().int("n")), (Some(5), Some(1)));
        assert!(!a.0.same(&b.0) && !a.compound("x").unwrap().0.same(&b.compound("x").unwrap().0));
        assert!(a.compound("y").unwrap().0.same(&b.compound("y").unwrap().0));
        // Alone it is changed where it is.
        let at = a.0.as_ptr();
        a.insert("x", Tag::Int(0));
        assert_eq!(a.0.as_ptr(), at);
        assert!(a.get_mut("z").is_none() && a.remove("z").is_none());
        let c = a.clone();
        assert_eq!(a.0.into_iter().map(|e| e.0).collect::<Vec<_>>(), ["x", "y"]);
        assert_eq!((c.0.len(), Compound::new().0.into_iter().count()), (2, 0));
        // From many threads at once.
        std::thread::scope(|s| {
            for n in 0..4 {
                let mut mine = c.clone();
                s.spawn(move || {
                    for i in 0..1000 {
                        let was = mine.clone();
                        mine.insert("x", Tag::Int(i * n));
                        assert_eq!(was.int("y"), None);
                        assert_eq!(mine.int("x"), Some((i * n) as i64));
                    }
                });
            }
        });
        assert_eq!(c.int("x"), Some(0));
    }

    #[test]
    fn packets_nest_less_deep_than_files() {
        let read = |levels: usize| read_network(&nested(levels)).is_ok();
        assert!(read(400) && !read(600));
        let _packet = from_client();
        assert!(read(100) && !read(200));
        assert!(!read(1_000_000));
    }

    #[test]
    fn packets_take_a_limited_amount_of_memory() {
        // A list of a million empty compounds: a byte each on the wire.
        let mut b = vec![9, 10];
        b.extend(1_000_000i32.to_be_bytes());
        b.resize(b.len() + 1_000_000, 0);
        assert!(read_network(&b).is_ok(), "files may");
        {
            let _packet = from_client();
            assert!(read_network(&b).is_err());
        }
        assert!(read_network(&b).is_ok(), "nor is what is read later held to it");
        // It is one amount for all of a packet.
        let _packet = from_client();
        let part = PACKET_MEMORY / 10;
        assert_eq!((0..20).take_while(|_| takes(part).is_ok()).count(), 10);
    }

    #[test]
    fn stacks_nest_as_deep_as_bundles_do() {
        let mut held = Vec::new();
        while let Ok(one) = in_stack() {
            held.push(one);
            assert!(held.len() < 100);
        }
        assert_eq!(held.len(), STACKS_DEEP as usize);
        drop(held);
        assert!(in_stack().is_ok());
    }

    #[test]
    fn large_compounds_are_compared_at_once() {
        let of = |order: &mut dyn Iterator<Item = i32>| Compound::of(order.map(|i| (i.to_string().into(), Tag::Int(i / 7))).collect());
        let (a, b, c) = (of(&mut (0..60_000)), of(&mut (0..60_000).rev()), of(&mut (1..60_001).rev()));
        let start = std::time::Instant::now();
        assert!(a == b && a != c);
        // (One by one it is 3.6 thousand million steps.)
        assert!(start.elapsed() < std::time::Duration::from_secs(2), "{:?}", start.elapsed());
    }

    #[test]
    fn the_order_of_entries_makes_no_difference() {
        let of = |l: &[(&str, i32)]| Compound::of(l.iter().map(|(k, v)| ((*k).into(), Tag::Int(*v))).collect());
        assert_eq!(of(&[("a", 1), ("b", 2), ("c", 3)]), of(&[("c", 3), ("b", 2), ("a", 1)]));
        assert_ne!(of(&[("a", 1), ("b", 2)]), of(&[("b", 1), ("a", 2)]));
        assert_ne!(of(&[("a", 1), ("b", 2)]), of(&[("a", 1), ("c", 2)]));
        assert_ne!(of(&[("a", 1), ("b", 2)]), of(&[("a", 1)]));
    }

    #[test]
    fn a_list_of_several_kinds_is_written_as_compounds() {
        let wrapped = |t: Tag| Tag::Compound(Compound::of(vec![(String::new(), t)]));
        let own = Tag::Compound(Compound::of(vec![("a".into(), Tag::Int(1))]));
        assert_eq!(list_as_written(&[Tag::Int(1), Tag::Int(2)]), (3, vec![Tag::Int(1), Tag::Int(2)].into()));
        let mixed = [Tag::Int(1), own.clone(), wrapped(Tag::Int(2))];
        let (ty, v) = list_as_written(&mixed);
        assert_eq!((ty, &v[..]), (10, &[wrapped(Tag::Int(1)), own, wrapped(wrapped(Tag::Int(2)))][..]));
        assert_eq!(Tag::List(10, vec![Tag::Int(1)]), Tag::List(3, vec![Tag::Int(1)]));
    }

    #[test]
    fn roundtrip() {
        let mut c = Compound::new();
        c.insert("a", Tag::Int(5));
        c.insert("s", Tag::String("héllo \u{1F600} \0".into()));
        c.insert("l", Tag::List(4, vec![Tag::Long(1), Tag::Long(-2)]));
        c.insert("la", Tag::LongArray(vec![1, 2, 3]));
        let mut inner = Compound::new();
        inner.insert("x", Tag::Byte(1));
        c.insert("c", Tag::Compound(inner));
        let mut out = Vec::new();
        write_root(&c, &mut out);
        assert_eq!(read_root(&out).unwrap(), c);
        let mut out = Vec::new();
        write_network(&Tag::Compound(c.clone()), &mut out);
        assert_eq!(read_network(&out).unwrap().0, Tag::Compound(c));
    }

    #[test]
    fn mixed_lists_round_trip() {
        let mut inner = Compound::new();
        inner.insert("translate", Tag::String("k".into()));
        let mut wrapper_like = Compound::new();
        wrapper_like.insert("", Tag::Byte(3));
        let mut c = Compound::new();
        c.insert("with", Tag::List(10, vec![Tag::Compound(inner), Tag::Int(7), Tag::String("s".into()), Tag::Compound(wrapper_like)]));
        let mut out = Vec::new();
        write_root(&c, &mut out);
        assert_eq!(read_root(&out).unwrap(), c);
    }
}
