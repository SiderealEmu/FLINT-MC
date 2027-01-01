//! The translators' code: a core module that has functions of one version's types and calls their
//! counterparts of another's (see the module above).
//!
//! What a function is given and gives back is laid out in memory as the component model says
//! (`SizeAlign`), once by either version's types, and goes from the one to the other piece by
//! piece. What is the same on both sides is copied as it is, so for most functions there is hardly
//! anything to do. Memory is handed out from the bottom up and is free again once the call is over.

use std::collections::HashMap;
use wasm_encoder::{BlockType, CodeSection, ConstExpr, ExportKind, ExportSection, FunctionSection, GlobalSection, GlobalType, ImportSection, Instruction as I};
use wasm_encoder::{MemArg, MemArgTarget, MemorySection, MemoryType, Module, TypeSection, ValType};
use wit_parser::abi::{AbiVariant, FlatTypes, WasmType};
use wit_parser::{Docs, Field, FlagsRepr, Function, Int, Resolve, SizeAlign, Type, TypeDefKind, TypeId};

/// Where memory that is handed out begins.
const BOTTOM: i32 = 1024;
/// The globals: the end of what is handed out, and whether the call it was for is over.
const TOP: u32 = 0;
const OVER: u32 = 1;

/// A step of a function's code.
enum Op {
    Do(I<'static>),
    /// Call the nth function of the other side, which is imported.
    Theirs(u32),
    /// Call the nth function of this module.
    Ours(u32),
}

/// A place in memory: an address in a local, and how far behind it.
#[derive(Clone, Copy)]
struct At {
    local: u32,
    offset: u64,
}

impl At {
    fn plus(self, n: usize) -> At {
        At { offset: self.offset + n as u64, ..self }
    }
}

/// The code of a function that is being written.
struct Body {
    params: u32,
    locals: Vec<ValType>,
    ops: Vec<Op>,
}

impl Body {
    fn new(params: usize) -> Body {
        Body { params: params as u32, locals: Vec::new(), ops: Vec::new() }
    }

    fn local(&mut self, ty: ValType) -> u32 {
        self.locals.push(ty);
        self.params + self.locals.len() as u32 - 1
    }

    fn go(&mut self, steps: impl IntoIterator<Item = I<'static>>) {
        self.ops.extend(steps.into_iter().map(Op::Do));
    }

    fn address(&mut self, at: At) {
        self.go([I::LocalGet(at.local)]);
        if at.offset != 0 {
            self.go([I::I32Const(at.offset as i32), I::I32Add]);
        }
    }

    /// Room for a value: `size` bytes, or that many times what is in a local.
    fn room(&mut self, size: usize, align: usize, times: Option<u32>) -> At {
        let local = self.local(ValType::I32);
        self.go([I::I32Const(0), I::I32Const(0), I::I32Const(align as i32), I::I32Const(size as i32)]);
        if let Some(n) = times {
            self.go([I::LocalGet(n), I::I32Mul]);
        }
        self.ops.push(Op::Ours(0));
        self.go([I::LocalSet(local)]);
        At { local, offset: 0 }
    }

    fn copy(&mut self, from: At, to: At, size: usize) {
        self.address(to);
        self.address(from);
        self.go([I::I32Const(size as i32), I::MemoryCopy { src_mem: 0, dst_mem: 0 }]);
    }

    fn clear(&mut self, at: At, size: usize) {
        self.address(at);
        self.go([I::I32Const(0), I::I32Const(size as i32), I::MemoryFill(0)]);
    }
}

fn arg(at: At, align: u32) -> MemArg {
    MemArg { offset: at.offset, align, target: MemArgTarget::default(), ordering: None }
}

/// How a plain value is read from memory and written there, and what it is outside of it.
fn plain(ty: Type, at: At) -> Option<(I<'static>, I<'static>, ValType)> {
    use ValType::{F32, F64, I32, I64};
    let m = |align| arg(at, align);
    Some(match ty {
        Type::Bool | Type::U8 => (I::I32Load8U(m(0)), I::I32Store8(m(0)), I32),
        Type::S8 => (I::I32Load8S(m(0)), I::I32Store8(m(0)), I32),
        Type::U16 => (I::I32Load16U(m(1)), I::I32Store16(m(1)), I32),
        Type::S16 => (I::I32Load16S(m(1)), I::I32Store16(m(1)), I32),
        Type::U32 | Type::S32 | Type::Char => (I::I32Load(m(2)), I::I32Store(m(2)), I32),
        Type::U64 | Type::S64 => (I::I64Load(m(3)), I::I64Store(m(3)), I64),
        Type::F32 => (I::F32Load(m(2)), I::F32Store(m(2)), F32),
        Type::F64 => (I::F64Load(m(3)), I::F64Store(m(3)), F64),
        Type::String | Type::ErrorContext | Type::Id(_) => return None,
    })
}

/// What makes a value of one kind stand for another in a variant's shared places, and back.
fn cast(from: ValType, to: ValType) -> Vec<I<'static>> {
    use ValType::{F32, F64, I32, I64};
    match (from, to) {
        (F32, I32) => vec![I::I32ReinterpretF32],
        (I32, F32) => vec![I::F32ReinterpretI32],
        (I32, I64) => vec![I::I64ExtendI32U],
        (I64, I32) => vec![I::I32WrapI64],
        (F32, I64) => vec![I::I32ReinterpretF32, I::I64ExtendI32U],
        (I64, F32) => vec![I::I32WrapI64, I::F32ReinterpretI32],
        (F64, I64) => vec![I::I64ReinterpretF64],
        (I64, F64) => vec![I::F64ReinterpretI64],
        _ => Vec::new(),
    }
}

fn value(ty: WasmType) -> ValType {
    match ty {
        WasmType::I32 | WasmType::Pointer | WasmType::Length => ValType::I32,
        WasmType::I64 | WasmType::PointerOrI64 => ValType::I64,
        WasmType::F32 => ValType::F32,
        WasmType::F64 => ValType::F64,
    }
}

/// What a comment says older plugins have in place of something (`@older: 1.0`).
fn older(docs: &Docs) -> Option<&str> {
    let text = docs.contents.as_deref()?;
    Some(text[text.find("@older:")? + 7..].lines().next()?.trim())
}

/// What a comment says something was in older versions (`@was: allow, cancel`).
pub fn was(docs: &Docs) -> Vec<&str> {
    let text = docs.contents.as_deref().unwrap_or_default();
    let Some(at) = text.find("@was:") else { return Vec::new() };
    text[at + 5..].lines().next().unwrap_or_default().split(',').map(str::trim).collect()
}

/// One of the things a value can be: the case of a variant or an enum, or what an option and a
/// result are made of.
struct Case {
    name: String,
    ty: Option<Type>,
    older: Option<String>,
    /// What older versions had in its place.
    was: Vec<String>,
}

pub struct Shim<'a> {
    r: &'a Resolve,
    size: SizeAlign,
    types: Vec<(Vec<ValType>, Vec<ValType>)>,
    /// The other side's functions: where they are, their names and their types.
    theirs: Vec<(String, String, u32)>,
    /// This module's: their types and their code. The first hands out memory.
    ours: Vec<(u32, Body)>,
    exports: Vec<(String, u32)>,
    /// The functions that turn one type into another.
    turns: HashMap<(TypeId, TypeId), u32>,
}

impl<'a> Shim<'a> {
    pub fn new(r: &'a Resolve) -> Result<Shim<'a>, String> {
        let mut size = SizeAlign::default();
        size.fill(r).map_err(|e| format!("{e:#}"))?;
        let mut s = Shim { r, size, types: Vec::new(), theirs: Vec::new(), ours: Vec::new(), exports: Vec::new(), turns: HashMap::new() };
        let ty = s.ty(vec![ValType::I32; 4], vec![ValType::I32]);
        s.ours.push((ty, Shim::memory()));
        Ok(s)
    }

    /// `cabi_realloc(old, its size, align, size)`, which the component model fills memory with too.
    fn memory() -> Body {
        let mut b = Body::new(4);
        let (at, end) = (b.local(ValType::I32), b.local(ValType::I32));
        b.go([I::GlobalGet(OVER), I::If(BlockType::Empty), I::I32Const(BOTTOM), I::GlobalSet(TOP), I::I32Const(0), I::GlobalSet(OVER), I::End]);
        // The next place that suits.
        b.go([I::GlobalGet(TOP), I::LocalGet(2), I::I32Add, I::I32Const(1), I::I32Sub, I::I32Const(0), I::LocalGet(2), I::I32Sub, I::I32And, I::LocalTee(at)]);
        b.go([I::LocalGet(3), I::I32Add, I::LocalTee(end), I::LocalGet(at), I::I32LtU, I::If(BlockType::Empty), I::Unreachable, I::End]);
        // More memory when it does not fit: as many pages as are missing.
        b.go([I::LocalGet(end), I::MemorySize(0), I::I32Const(16), I::I32Shl, I::I32GtU, I::MemorySize(0), I::I32Const(65536), I::I32LtU, I::I32And]);
        b.go([I::If(BlockType::Empty), I::LocalGet(end), I::I32Const(1), I::I32Sub, I::I32Const(16), I::I32ShrU, I::I32Const(1), I::I32Add]);
        b.go([I::MemorySize(0), I::I32Sub, I::MemoryGrow(0), I::I32Const(-1), I::I32Eq, I::If(BlockType::Empty), I::Unreachable, I::End, I::End]);
        b.go([I::LocalGet(end), I::GlobalSet(TOP)]);
        // What there was moves along.
        b.go([I::LocalGet(1), I::If(BlockType::Empty), I::LocalGet(at), I::LocalGet(0)]);
        b.go([
            I::LocalGet(1),
            I::LocalGet(3),
            I::LocalGet(1),
            I::LocalGet(3),
            I::I32LtU,
            I::Select,
            I::MemoryCopy { src_mem: 0, dst_mem: 0 },
            I::End,
            I::LocalGet(at),
        ]);
        b
    }

    fn ty(&mut self, params: Vec<ValType>, results: Vec<ValType>) -> u32 {
        let ty = (params, results);
        let i = self.types.iter().position(|t| *t == ty).unwrap_or_else(|| {
            self.types.push(ty);
            self.types.len() - 1
        });
        i as u32
    }

    /// The type itself, whatever other names it was given on the way.
    fn real(&self, mut ty: Type) -> Type {
        while let Type::Id(id) = ty
            && let TypeDefKind::Type(t) = self.r.types[id].kind
        {
            ty = t;
        }
        ty
    }

    fn kind(&self, id: TypeId) -> &'a TypeDefKind {
        &self.r.types[id].kind
    }

    fn bytes(&self, ty: Type) -> usize {
        self.size.size(&ty).size_wasm32()
    }

    fn align(&self, ty: Type) -> usize {
        self.size.align(&ty).align_wasm32()
    }

    fn name(&self, ty: Type) -> String {
        match self.real(ty) {
            Type::Id(id) => self.r.types[id].name.clone().unwrap_or_else(|| self.kind(id).as_str().to_string()),
            t => format!("{t:?}").to_lowercase(),
        }
    }

    /// Whether two types are laid out alike and mean the same.
    fn same(&self, a: Type, b: Type) -> bool {
        let (a, b) = (self.real(a), self.real(b));
        let (Type::Id(x), Type::Id(y)) = (a, b) else { return a == b };
        let some = |a: Option<Type>, b: Option<Type>| match (a, b) {
            (Some(a), Some(b)) => self.same(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        x == y
            || match (self.kind(x), self.kind(y)) {
                (TypeDefKind::Record(a), TypeDefKind::Record(b)) => {
                    a.fields.len() == b.fields.len() && a.fields.iter().zip(&b.fields).all(|(a, b)| a.name == b.name && self.same(a.ty, b.ty))
                }
                (TypeDefKind::Tuple(a), TypeDefKind::Tuple(b)) => {
                    a.types.len() == b.types.len() && a.types.iter().zip(&b.types).all(|(a, b)| self.same(*a, *b))
                }
                (TypeDefKind::List(a), TypeDefKind::List(b)) => self.same(*a, *b),
                (TypeDefKind::Flags(a), TypeDefKind::Flags(b)) => a.flags.iter().map(|f| &f.name).eq(b.flags.iter().map(|f| &f.name)),
                _ => match (self.cases(x), self.cases(y)) {
                    (Some((_, a)), Some((_, b))) => a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| a.name == b.name && some(a.ty, b.ty)),
                    _ => false,
                },
            }
    }

    fn takes_the_same(&self, f: &Function, g: &Function) -> bool {
        f.params.len() == g.params.len() && f.params.iter().zip(&g.params).all(|(a, z)| a.name == z.name && self.same(a.ty, z.ty))
    }

    /// Whether two versions of a function take and give back the same, so that there is nothing to
    /// translate between them.
    pub fn alike(&self, f: &Function, g: &Function) -> bool {
        self.takes_the_same(f, g)
            && match (f.result, g.result) {
                (Some(a), Some(z)) => self.same(a, z),
                (a, z) => a.is_none() && z.is_none(),
            }
    }

    /// What a value of a type can be, and how the number that says which it is is kept.
    fn cases(&self, id: TypeId) -> Option<(Int, Vec<Case>)> {
        let case = |name: &str, ty: Option<Type>, docs: Option<&Docs>| Case {
            name: name.into(),
            ty,
            older: docs.and_then(older).map(String::from),
            was: docs.map(was).unwrap_or_default().into_iter().map(String::from).collect(),
        };
        Some(match self.kind(id) {
            TypeDefKind::Variant(v) => (v.tag(), v.cases.iter().map(|c| case(&c.name, c.ty, Some(&c.docs))).collect()),
            TypeDefKind::Enum(e) => (e.tag(), e.cases.iter().map(|c| case(&c.name, None, Some(&c.docs))).collect()),
            TypeDefKind::Option(t) => (Int::U8, vec![case("none", None, None), case("some", Some(*t), None)]),
            TypeDefKind::Result(t) => (Int::U8, vec![case("ok", t.ok, None), case("err", t.err, None)]),
            _ => return None,
        })
    }

    /// The type the number of a case is kept as, and where what comes with the case is.
    fn tag(&self, tag: Int, cases: &[Case]) -> (Type, usize) {
        let ty = match tag {
            Int::U8 => Type::U8,
            Int::U16 => Type::U16,
            _ => Type::U32,
        };
        (ty, self.size.payload_offset(tag, cases.iter().map(|c| c.ty.as_ref())).size_wasm32())
    }

    fn load(&self, b: &mut Body, ty: Type, at: At) {
        b.go([I::LocalGet(at.local)]);
        b.go(plain(ty, at).map(|p| p.0));
    }

    /// Store what `value` leaves on the stack.
    fn store(&self, b: &mut Body, ty: Type, at: At, value: impl IntoIterator<Item = I<'static>>) {
        b.go([I::LocalGet(at.local)]);
        b.go(value);
        b.go(plain(ty, at).map(|p| p.1));
    }

    /// Write the value at `from` to `to`, where it is of another type.
    fn turn(&mut self, b: &mut Body, (a, from): (Type, At), (z, to): (Type, At)) -> Result<(), String> {
        let (a, z) = (self.real(a), self.real(z));
        if self.same(a, z) {
            match plain(a, from) {
                Some((load, ..)) => self.store(b, a, to, [I::LocalGet(from.local), load]),
                None => b.copy(from, to, self.bytes(a)),
            }
            return Ok(());
        }
        // A number with more room than it had.
        let wide = match (a, z) {
            (Type::U8, Type::U16 | Type::U32 | Type::S16 | Type::S32)
            | (Type::S8, Type::S16 | Type::S32)
            | (Type::U16, Type::U32 | Type::S32)
            | (Type::S16, Type::S32) => Some(None),
            (Type::U8 | Type::U16 | Type::U32, Type::U64 | Type::S64) => Some(Some(I::I64ExtendI32U)),
            (Type::S8 | Type::S16 | Type::S32, Type::S64) => Some(Some(I::I64ExtendI32S)),
            (Type::F32, Type::F64) => Some(Some(I::F64PromoteF32)),
            _ => None,
        };
        if let (Some(more), Some((load, ..))) = (wide, plain(a, from)) {
            self.store(b, z, to, [I::LocalGet(from.local), load].into_iter().chain(more));
            return Ok(());
        }
        // What had to be there and may be left out now.
        if let Type::Id(id) = z
            && let TypeDefKind::Option(some) = *self.kind(id)
            && !matches!(a, Type::Id(id) if matches!(self.kind(id), TypeDefKind::Option(_) | TypeDefKind::Result(_)))
        {
            let (tag, cases) = self.cases(id).ok_or("no option")?;
            let (ty, offset) = self.tag(tag, &cases);
            self.store(b, ty, to, [I::I32Const(1)]);
            return self.turn(b, (a, from), (some, to.plus(offset)));
        }
        if self.reshaped(b, (a, from), (z, to))? {
            return Ok(());
        }
        let (Type::Id(x), Type::Id(y)) = (a, z) else { return Err(format!("{} is {} now", self.name(a), self.name(z))) };
        let f = match self.turns.get(&(x, y)) {
            Some(&f) => f,
            None => {
                let mut b = Body::new(2);
                self.turn_parts(&mut b, x, y).map_err(|e| format!("{}: {e}", self.name(z)))?;
                let ty = self.ty(vec![ValType::I32; 2], Vec::new());
                self.ours.push((ty, b));
                let f = self.ours.len() as u32 - 1;
                self.turns.insert((x, y), f);
                f
            }
        };
        b.address(from);
        b.address(to);
        b.ops.push(Op::Ours(f));
        Ok(())
    }

    /// The other ways in which a type may have become another one. False if it is none of them.
    fn reshaped(&mut self, b: &mut Body, (a, from): (Type, At), (z, to): (Type, At)) -> Result<bool, String> {
        let kind = |s: &Self, t: Type| if let Type::Id(id) = t { Some((id, s.kind(id))) } else { None };
        // An answer that can fail now: it says what there is where nothing comes of it.
        if let Some((id, TypeDefKind::Result(r))) = kind(self, a)
            && !matches!(kind(self, z), Some((_, TypeDefKind::Result(_))))
            && let Some(ok) = r.ok
        {
            let (tag, cases) = self.cases(id).ok_or("no result")?;
            let (ty, offset) = self.tag(tag, &cases);
            self.load(b, ty, from);
            b.go([I::If(BlockType::Empty)]);
            self.absent(b, z, to, None, None)?;
            b.go([I::Else]);
            self.turn(b, (ok, from.plus(offset)), (z, to))?;
            b.go([I::End]);
            return Ok(true);
        }
        // One of what there can be several of now.
        if let Some((_, TypeDefKind::List(one))) = kind(self, z)
            && !matches!(kind(self, a), Some((_, TypeDefKind::List(_))))
        {
            let at = b.room(self.bytes(*one), self.align(*one), None);
            self.turn(b, (a, from), (*one, at))?;
            self.store(b, Type::U32, to, [I::LocalGet(at.local)]);
            self.store(b, Type::U32, to.plus(4), [I::I32Const(1)]);
            return Ok(true);
        }
        // A part of what it is now, as the comment of that part says.
        if let Some((_, TypeDefKind::Record(r))) = kind(self, a)
            && let Some(i) = r.fields.iter().position(|f| self.same(f.ty, z) && was(&f.docs).contains(&&*self.name(z)))
        {
            let at = self.places(&r.fields.iter().map(|f| f.ty).collect::<Vec<_>>())[i];
            self.turn(b, (r.fields[i].ty, from.plus(at)), (z, to))?;
            return Ok(true);
        }
        // One of the cases of what it is now.
        if let Some((id, TypeDefKind::Variant(_))) = kind(self, z)
            && let Some((tag, cases)) = self.cases(id)
            && let Some(i) = cases.iter().position(|c| c.ty.is_some_and(|t| self.same(a, t)) && c.was.contains(&self.name(a)))
            && let Some(ty) = cases[i].ty
        {
            let (tag, offset) = self.tag(tag, &cases);
            self.store(b, tag, to, [I::I32Const(i as i32)]);
            self.turn(b, (a, from), (ty, to.plus(offset)))?;
            return Ok(true);
        }
        Ok(false)
    }

    /// The function that does it for two types: from the address it is given first to the second.
    fn turn_parts(&mut self, b: &mut Body, x: TypeId, y: TypeId) -> Result<(), String> {
        let (from, to) = (At { local: 0, offset: 0 }, At { local: 1, offset: 0 });
        match (self.kind(x), self.kind(y)) {
            (TypeDefKind::Record(a), TypeDefKind::Record(z)) => {
                let places =
                    |s: &Shim, f: &[Field]| s.size.field_offsets(f.iter().map(|f| &f.ty)).into_iter().map(|(at, _)| at.size_wasm32()).collect::<Vec<_>>();
                let (given, wanted) = (places(self, &a.fields), places(self, &z.fields));
                for (f, at) in z.fields.iter().zip(wanted) {
                    let to = to.plus(at);
                    match a.fields.iter().position(|g| g.name == f.name) {
                        Some(i) => self.turn(b, (a.fields[i].ty, from.plus(given[i])), (f.ty, to)),
                        None => self.absent(b, f.ty, to, older(&f.docs), Some((x, from))),
                    }
                    .map_err(|e| format!("{}: {e}", f.name))?;
                }
                // (What is new to the side that is told of it is left out.)
                Ok(())
            }
            (TypeDefKind::Tuple(a), TypeDefKind::Tuple(z)) if a.types.len() == z.types.len() => {
                let (given, wanted) = (self.size.field_offsets(&a.types), self.size.field_offsets(&z.types));
                for ((p, a), (q, z)) in given.into_iter().zip(wanted) {
                    self.turn(b, (*a, from.plus(p.size_wasm32())), (*z, to.plus(q.size_wasm32())))?;
                }
                Ok(())
            }
            (TypeDefKind::List(a), TypeDefKind::List(z)) => {
                let (p, n) = (b.local(ValType::I32), b.local(ValType::I32));
                b.go([
                    I::LocalGet(from.local),
                    I::I32Load(arg(from, 2)),
                    I::LocalSet(p),
                    I::LocalGet(from.local),
                    I::I32Load(arg(from.plus(4), 2)),
                    I::LocalSet(n),
                ]);
                let (one, other) = (self.bytes(*a), self.bytes(*z));
                let q = b.room(other, self.align(*z), Some(n));
                b.go([
                    I::LocalGet(to.local),
                    I::LocalGet(q.local),
                    I::I32Store(arg(to, 2)),
                    I::LocalGet(to.local),
                    I::LocalGet(n),
                    I::I32Store(arg(to.plus(4), 2)),
                ]);
                b.go([I::Block(BlockType::Empty), I::Loop(BlockType::Empty), I::LocalGet(n), I::I32Eqz, I::BrIf(1)]);
                self.turn(b, (*a, At { local: p, offset: 0 }), (*z, q))?;
                for (l, step) in [(p, one as i32), (q.local, other as i32), (n, -1)] {
                    b.go([I::LocalGet(l), I::I32Const(step), I::I32Add, I::LocalSet(l)]);
                }
                b.go([I::Br(0), I::End, I::End]);
                Ok(())
            }
            (TypeDefKind::Flags(a), TypeDefKind::Flags(z)) => {
                let word = |r: FlagsRepr, i: usize| match r {
                    FlagsRepr::U8 => (Type::U8, 0, i),
                    FlagsRepr::U16 => (Type::U16, 0, i),
                    FlagsRepr::U32(_) => (Type::U32, i / 32 * 4, i % 32),
                };
                b.clear(to, self.bytes(Type::Id(y)));
                for (i, f) in a.flags.iter().enumerate() {
                    // (One the other side does not know is not told.)
                    let Some(j) = z.flags.iter().position(|g| g.name == f.name) else { continue };
                    let ((from_ty, p, i), (to_ty, q, j)) = (word(a.repr(), i), word(z.repr(), j));
                    let (load, ..) = plain(from_ty, from.plus(p)).ok_or("no flags")?;
                    let (there, ..) = plain(to_ty, to.plus(q)).ok_or("no flags")?;
                    let bit = [I::LocalGet(from.local), load, I::I32Const(i as i32), I::I32ShrU, I::I32Const(1), I::I32And, I::I32Const(j as i32), I::I32Shl];
                    self.store(b, to_ty, to.plus(q), bit.into_iter().chain([I::LocalGet(to.local), there, I::I32Or]));
                }
                Ok(())
            }
            _ => self.turn_cases(b, (x, from), (y, to)),
        }
    }

    fn turn_cases(&mut self, b: &mut Body, (x, from): (TypeId, At), (y, to): (TypeId, At)) -> Result<(), String> {
        let (Some((tag, a)), Some((other_tag, z))) = (self.cases(x), self.cases(y)) else {
            return Err(format!("{} is {} now", self.kind(x).as_str(), self.kind(y).as_str()));
        };
        let ((ty, given), (other_ty, wanted)) = (self.tag(tag, &a), self.tag(other_tag, &z));
        let which = b.local(ValType::I32);
        self.load(b, ty, from);
        b.go([I::LocalSet(which)]);
        for (i, case) in a.iter().enumerate() {
            let named = |name: &str| z.iter().position(|c| c.name == name);
            let known = named(&case.name).or_else(|| z.iter().position(|c| c.was.contains(&case.name)));
            let j = known
                .or_else(|| case.older.as_deref().and_then(named))
                .ok_or_else(|| format!("{} is not known to older plugins, and its comment does not say what they see (`@older: ...`)", case.name))?;
            b.go([I::LocalGet(which), I::I32Const(i as i32), I::I32Eq, I::If(BlockType::Empty)]);
            self.store(b, other_ty, to, [I::I32Const(j as i32)]);
            match (case.ty, z[j].ty) {
                (_, None) => {}
                (Some(a), Some(z)) if known.is_some() || self.same(a, z) => {
                    self.turn(b, (a, from.plus(given)), (z, to.plus(wanted))).map_err(|e| format!("{}: {e}", case.name))?
                }
                (_, Some(z)) => self.absent(b, z, to.plus(wanted), None, None).map_err(|e| format!("{}: {e}", case.name))?,
            }
            b.go([I::Return, I::End]);
        }
        b.go([I::Unreachable]);
        Ok(())
    }

    /// Write what something is that the other side has never heard of: `says` is what its comment
    /// says, and `beside` what else there is where it is missing.
    fn absent(&mut self, b: &mut Body, ty: Type, to: At, says: Option<&str>, beside: Option<(TypeId, At)>) -> Result<(), String> {
        let ty = self.real(ty);
        let bytes = self.bytes(ty);
        let unsaid = "is new, and its comment does not say what it is for older plugins (`@older: ...`)";
        let Some(says) = says else {
            // Off, none and empty are all nothing but zeros.
            return match ty {
                Type::Bool | Type::String => Ok(b.clear(to, bytes)),
                Type::Id(id) => match self.kind(id) {
                    TypeDefKind::Option(_) | TypeDefKind::List(_) | TypeDefKind::Flags(_) => Ok(b.clear(to, bytes)),
                    TypeDefKind::Record(r) => {
                        for ((at, ty), f) in self.size.field_offsets(r.fields.iter().map(|f| &f.ty)).into_iter().zip(&r.fields) {
                            self.absent(b, *ty, to.plus(at.size_wasm32()), older(&f.docs), None).map_err(|e| format!("{}: {e}", f.name))?;
                        }
                        Ok(())
                    }
                    _ => Err(unsaid.into()),
                },
                _ => Err(unsaid.into()),
            };
        };
        let wrong = || format!("its comment says `@older: {says}`, which it cannot be");
        if let Some(path) = says.strip_prefix("from ") {
            return self.moved(b, path, beside.ok_or_else(wrong)?, (ty, to));
        }
        b.clear(to, bytes);
        let number = match ty {
            Type::Id(id) => {
                let (tag, cases) = self.cases(id).ok_or_else(wrong)?;
                let case = cases.iter().position(|c| c.name == says && c.ty.is_none()).ok_or_else(wrong)?;
                let (ty, _) = self.tag(tag, &cases);
                self.store(b, ty, to, [I::I32Const(case as i32)]);
                return Ok(());
            }
            Type::Bool => I::I32Const(says.parse::<bool>().map_err(|_| wrong())? as i32),
            Type::F32 => I::F32Const(says.parse::<f32>().map_err(|_| wrong())?.into()),
            Type::F64 => I::F64Const(says.parse::<f64>().map_err(|_| wrong())?.into()),
            Type::S64 | Type::U64 => I::I64Const(says.parse().map_err(|_| wrong())?),
            Type::String | Type::ErrorContext | Type::Char => return Err(wrong()),
            _ => I::I32Const(says.parse().map_err(|_| wrong())?),
        };
        self.store(b, ty, to, [number]);
        Ok(())
    }

    /// Something that was elsewhere in what it is a part of: `plant.item-texture`. Where a part of
    /// the way there is none, so is this.
    fn moved(&mut self, b: &mut Body, path: &str, (mut place, mut from): (TypeId, At), (ty, to): (Type, At)) -> Result<(), String> {
        b.clear(to, self.bytes(ty));
        b.go([I::Block(BlockType::Empty)]);
        let mut steps = path.split('.').peekable();
        while let Some(step) = steps.next() {
            let gone = || format!("its comment says it was {path}, which is not there");
            let TypeDefKind::Record(r) = self.kind(place) else { return Err(gone()) };
            let places = self.size.field_offsets(r.fields.iter().map(|f| &f.ty));
            // (Plugins newer than the move have it where it is now.)
            let ((at, was), _) = places.into_iter().zip(&r.fields).find(|(_, f)| f.name == step).ok_or_else(gone)?;
            from = from.plus(at.size_wasm32());
            let was = self.real(*was);
            if steps.peek().is_none() {
                self.turn(b, (was, from), (ty, to))?;
                break;
            }
            let Type::Id(id) = was else { return Err(gone()) };
            place = id;
            if let TypeDefKind::Option(some) = self.kind(id) {
                let (tag, cases) = self.cases(id).ok_or_else(gone)?;
                let (tag, offset) = self.tag(tag, &cases);
                self.load(b, tag, from);
                b.go([I::I32Eqz, I::BrIf(0)]);
                from = from.plus(offset);
                let Type::Id(id) = self.real(*some) else { return Err(gone()) };
                place = id;
            }
        }
        b.go([I::End]);
        Ok(())
    }

    /// The plain values a value is outside of memory.
    fn flat(&self, ty: Type) -> Vec<ValType> {
        let mut all = [WasmType::I32; 64];
        let mut list = FlatTypes::new(&mut all);
        self.r.push_flat(&ty, &mut list);
        list.to_vec().into_iter().map(value).collect()
    }

    /// Between locals that hold a value's plain values (`places`) and memory: into it, or out of it.
    /// Locals two cases share may be of another kind than what is in them.
    fn between(&self, b: &mut Body, ty: Type, places: &[(u32, ValType)], at: At, into: bool) -> Result<(), String> {
        let ty = self.real(ty);
        let one = |b: &mut Body, ty: Type, (local, is): (u32, ValType), at: At| {
            let Some((load, store, v)) = plain(ty, at) else { return };
            b.go([I::LocalGet(at.local)]);
            if into {
                b.go([I::LocalGet(local)]);
                b.go(cast(is, v));
                b.go([store]);
            } else {
                b.go([load]);
                b.go(cast(v, is));
                b.go([I::LocalSet(local)]);
            }
        };
        let id = match ty {
            Type::String => {
                one(b, Type::U32, places[0], at);
                one(b, Type::U32, places[1], at.plus(4));
                return Ok(());
            }
            Type::Id(id) => id,
            _ => return Ok(one(b, ty, places[0], at)),
        };
        let parts: Vec<Type> = match self.kind(id) {
            TypeDefKind::List(_) => return self.between(b, Type::String, places, at, into),
            TypeDefKind::Record(r) => r.fields.iter().map(|f| f.ty).collect(),
            TypeDefKind::Tuple(t) => t.types.clone(),
            TypeDefKind::Flags(f) => {
                match f.repr() {
                    FlagsRepr::U8 => one(b, Type::U8, places[0], at),
                    FlagsRepr::U16 => one(b, Type::U16, places[0], at),
                    FlagsRepr::U32(n) => (0..n).for_each(|i| one(b, Type::U32, places[i], at.plus(i * 4))),
                }
                return Ok(());
            }
            _ => {
                let (tag, cases) = self.cases(id).ok_or_else(|| format!("{} cannot be handed over", self.kind(id).as_str()))?;
                let (tag, offset) = self.tag(tag, &cases);
                one(b, tag, places[0], at);
                for (i, c) in cases.iter().enumerate() {
                    let Some(ty) = c.ty else { continue };
                    b.go([I::LocalGet(places[0].0), I::I32Const(i as i32), I::I32Eq, I::If(BlockType::Empty)]);
                    self.between(b, ty, &places[1..], at.plus(offset), into)?;
                    b.go([I::End]);
                }
                return Ok(());
            }
        };
        let mut next = 0;
        for (offset, part) in self.size.field_offsets(&parts) {
            let n = self.flat(*part).len();
            self.between(b, *part, &places[next..next + n], at.plus(offset.size_wasm32()), into)?;
            next += n;
        }
        Ok(())
    }

    /// Have a function of the other side here. Gives its number.
    fn import(&mut self, place: &str, g: &Function) -> u32 {
        let sig = self.r.wasm_signature(AbiVariant::GuestImport, g);
        let ty = self.ty(sig.params.iter().copied().map(value).collect(), sig.results.iter().copied().map(value).collect());
        self.theirs.push((place.into(), g.name.clone(), ty));
        self.theirs.len() as u32 - 1
    }

    /// A function that nobody calls, since who wants it is given that of the other side itself
    /// (`passed_on` in the module above). The component model wants to see both here all the same.
    pub fn passed_on(&mut self, export: &str, f: &Function, (place, g): (&str, &Function)) {
        self.import(place, g);
        let sig = self.r.wasm_signature(AbiVariant::GuestExport, f);
        let mut b = Body::new(sig.params.len());
        b.go([I::Unreachable]);
        let ty = self.ty(sig.params.iter().copied().map(value).collect(), sig.results.iter().copied().map(value).collect());
        self.ours.push((ty, b));
        self.exports.push((export.into(), self.ours.len() as u32 - 1));
    }

    /// A function of this side, `f`, which calls that of the other side (where it is, and what it
    /// is there), or answers by itself when there is none.
    pub fn function(&mut self, export: &str, f: &Function, other: Option<(&str, &Function)>) -> Result<(), String> {
        let sig = self.r.wasm_signature(AbiVariant::GuestExport, f);
        let (params, results): (Vec<_>, Vec<_>) = (sig.params.iter().copied().map(value).collect(), sig.results.iter().copied().map(value).collect());
        let mut b = Body::new(params.len());
        // What came back, and what it is to be.
        let mut answer = None;
        if let Some((place, g)) = other {
            let to = self.r.wasm_signature(AbiVariant::GuestImport, g);
            let n = self.import(place, g);
            if self.takes_the_same(f, g) {
                b.go((0..params.len() as u32).map(I::LocalGet));
            } else {
                let given: Vec<Type> = f.params.iter().map(|p| p.ty).collect();
                let from = if sig.indirect_params {
                    At { local: 0, offset: 0 }
                } else {
                    let all = self.size.params(&given);
                    let from = b.room(all.size.size_wasm32(), all.align.align_wasm32(), None);
                    let mut next = 0;
                    for (offset, ty) in self.size.field_offsets(&given) {
                        let places: Vec<_> = self.flat(*ty).into_iter().zip(next..).map(|(v, i)| (i, v)).collect();
                        next += places.len() as u32;
                        self.between(&mut b, *ty, &places, from.plus(offset.size_wasm32()), true)?;
                    }
                    from
                };
                let wanted: Vec<Type> = g.params.iter().map(|p| p.ty).collect();
                let all = self.size.params(&wanted);
                let at = b.room(all.size.size_wasm32(), all.align.align_wasm32(), None);
                let (from_at, to_at) = (self.places(&given), self.places(&wanted));
                for (p, offset) in g.params.iter().zip(&to_at) {
                    match f.params.iter().position(|q| q.name == p.name) {
                        Some(i) => self.turn(&mut b, (given[i], from.plus(from_at[i])), (p.ty, at.plus(*offset))),
                        None => self.absent(&mut b, p.ty, at.plus(*offset), None, None),
                    }
                    .map_err(|e| format!("{}: {e}", p.name))?;
                }
                if to.indirect_params {
                    b.address(at);
                } else {
                    for (ty, offset) in wanted.iter().zip(to_at) {
                        let places: Vec<_> = self.flat(*ty).into_iter().map(|v| (b.local(v), v)).collect();
                        self.between(&mut b, *ty, &places, at.plus(offset), false)?;
                        b.go(places.iter().map(|p| I::LocalGet(p.0)));
                    }
                }
            }
            let room = g.result.map(|ty| (ty, b.room(self.bytes(ty), self.align(ty), None)));
            if let Some((_, at)) = room.filter(|_| to.retptr) {
                b.address(at);
            }
            b.ops.push(Op::Theirs(n));
            if let Some((ty, at)) = room.filter(|_| !to.retptr) {
                let places: Vec<_> = self.flat(ty).into_iter().map(|v| (b.local(v), v)).collect();
                b.go(places.iter().rev().map(|p| I::LocalSet(p.0)));
                self.between(&mut b, ty, &places, at, true)?;
            }
            answer = room;
        }
        if let Some(ty) = f.result {
            let at = match answer {
                Some((is, at)) if self.same(is, ty) => at,
                _ => {
                    let to = b.room(self.bytes(ty), self.align(ty), None);
                    match answer {
                        Some((is, at)) => self.turn(&mut b, (is, at), (ty, to)),
                        // An event the plugin does not know: it says that it does not handle it.
                        None if other.is_none() && matches!(self.real(ty), Type::Id(id) if self.cases(id).is_some_and(|c| c.1[0].name == "unhandled")) => {
                            Ok(b.clear(to, self.bytes(ty)))
                        }
                        None => self.absent(&mut b, ty, to, older(&f.docs), None),
                    }
                    .map_err(|e| format!("what it gives back: {e}"))?;
                    to
                }
            };
            if sig.retptr {
                b.address(at);
            } else {
                let places: Vec<_> = self.flat(ty).into_iter().map(|v| (b.local(v), v)).collect();
                self.between(&mut b, ty, &places, at, false)?;
                b.go(places.iter().map(|p| I::LocalGet(p.0)));
            }
        }
        b.go([I::I32Const(1), I::GlobalSet(OVER)]);
        let ty = self.ty(params, results);
        self.ours.push((ty, b));
        self.exports.push((export.into(), self.ours.len() as u32 - 1));
        Ok(())
    }

    fn places(&self, types: &[Type]) -> Vec<usize> {
        self.size.field_offsets(types).into_iter().map(|(at, _)| at.size_wasm32()).collect()
    }

    /// The module.
    pub fn finish(self) -> Vec<u8> {
        let (mut types, mut imports, mut functions) = (TypeSection::new(), ImportSection::new(), FunctionSection::new());
        let (mut memories, mut globals, mut exports, mut code) = (MemorySection::new(), GlobalSection::new(), ExportSection::new(), CodeSection::new());
        for (params, results) in &self.types {
            types.ty().function(params.iter().copied(), results.iter().copied());
        }
        for (place, name, ty) in &self.theirs {
            imports.import(place, name, wasm_encoder::EntityType::Function(*ty));
        }
        let first = self.theirs.len() as u32;
        memories.memory(MemoryType { minimum: 1, maximum: Some(super::MOST_PAGES), memory64: false, shared: false, page_size_log2: None });
        for start in [BOTTOM, 0] {
            globals.global(GlobalType { val_type: ValType::I32, mutable: true, shared: false }, &ConstExpr::i32_const(start));
        }
        exports.export("memory", ExportKind::Memory, 0);
        exports.export("cabi_realloc", ExportKind::Func, first);
        for (name, f) in &self.exports {
            exports.export(name, ExportKind::Func, first + f);
        }
        for (ty, body) in &self.ours {
            functions.function(*ty);
            let mut f = wasm_encoder::Function::new_with_locals_types(body.locals.iter().copied());
            for op in &body.ops {
                match op {
                    Op::Do(i) => f.instruction(i),
                    Op::Theirs(n) => f.instruction(&I::Call(*n)),
                    Op::Ours(n) => f.instruction(&I::Call(first + n)),
                };
            }
            f.instruction(&I::End);
            code.function(&f);
        }
        let mut m = Module::new();
        m.section(&types).section(&imports).section(&functions).section(&memories).section(&globals).section(&exports).section(&code);
        m.finish()
    }
}
