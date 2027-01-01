//! Plugins that were built for an older version of the plugin API.
//!
//! A plugin is a component whose file says, type by type, which functions it calls and which it
//! has. The API only ever grows (`plugin-sdk/wit/flint.wit` says how), but a type with one more
//! field is another type to WebAssembly, so a plugin from before that does not fit a server from
//! after it. This puts a translator round such a plugin as it is loaded: two small components,
//! made here from the two versions' types.
//!
//! ```text
//! the server  <-- server@now --  [host]  <-- server@then --  the plugin
//! the server  --- events@now ->  [guest] --- events@then ->  the plugin
//! ```
//!
//! Each function takes what it is given apart by its older type and puts it together by the newer
//! one, or the other way round: fields and cases are found by their names. A field that was not
//! there yet is off, none, empty or nothing, or what its comment says (`@older: 1.0`); a case an
//! older plugin does not know is told as the one its comment names. A plugin is not asked about
//! events it has never heard of. Most functions are the same in both versions: those go past the
//! translators, from the one side straight to the other, and cost nothing more than they do for a
//! plugin of this version. The rest of the server knows nothing of all this: to it the three
//! together are a plugin of its own version.
//!
//! What has changed otherwise since a plugin was built is put right too, where it is one of these:
//!
//! - a function or the case of an answer has another name (`@was: get-block` in its comment);
//! - a function takes more, which are options: the older plugin leaves them out;
//! - a function that answered nothing, or a plain value, answers a `result`: an older plugin is not
//!   told why something failed, and gets off, none or empty in place of the value;
//! - something is one of several cases (`@was: string` at the case) or a part of a record now
//!   (`@was: string` at the part), or can be left out, or can be several (a list).
//!
//! The older types are read from the plugin itself, so no list of them is needed to run one.
//! `plugin-sdk/older` holds them for the tests, which make a plugin of each version that uses
//! all there was, and so notice a change that would leave older plugins behind.

mod shim;

use super::modules::wrapped;
use shim::Shim;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;
use wasm_compose::graph::{Component, CompositionGraph, EncodeOptions};
use wit_component::{DecodedWasm, decode};
use wit_parser::{Function, InterfaceId, PackageId, Resolve, Type, TypeDefKind, TypeOwner, WorldId, WorldItem, WorldKey};

/// The oldest version whose plugins still run.
pub const OLDEST: (u64, u64) = (0, 51);

/// How many pages of memory a translator can have at most (3.3 GB). No other memory has just that limit: by
/// it whoever makes the memories (`memories`) knows that there is nothing in this one between two calls.
pub const MOST_PAGES: u64 = 51_497;

/// The package all of the plugin API is in.
const PACKAGE: (&str, &str) = ("flint", "plugin");

/// What came of a plugin file.
pub enum Carried {
    /// It was built for this version, or is no Flint plugin at all.
    AsItIs,
    /// It was built for the version named, and is wrapped up for this one.
    From(#[allow(dead_code)] String, Vec<u8>),
}

/// The older version a plugin was built for, if any, from the versions of the plugin API there are
/// in it now: one that was wrapped up has its own and the server's round it. Or why it can't run.
pub fn built_for(versions: &[String], here: &str) -> Result<Option<String>, String> {
    let number = |v: &str| {
        let mut n = v.split('.').map(|n| n.parse::<u64>().unwrap_or(0));
        (n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0))
    };
    if let Some(v) = versions.iter().find(|v| number(v) > number(here)) {
        return Err(format!("built for Flint plugin API {v}, which is newer than this server's {here}: it needs a newer Flint"));
    }
    let older = versions.iter().find(|v| *v != here);
    match older {
        Some(v) if !versions.iter().any(|v| v == here) => {
            let (major, minor) = OLDEST;
            Err(format!("built for Flint plugin API {v}. This server has {here} and runs plugins from {major}.{minor} on: an older one has to be built again"))
        }
        _ => Ok(older.cloned()),
    }
}

/// The version of the plugin API a package of a file is, if it is that at all.
fn api_version(r: &Resolve, package: PackageId) -> Option<(u64, u64, u64)> {
    let n = &r.packages[package].name;
    let v = n.version.as_ref()?;
    ((n.namespace.as_str(), n.name.as_str()) == PACKAGE).then_some((v.major, v.minor, v.patch))
}

/// Make a plugin of an older version run on this one, whose types are the text `now`.
pub fn carry(plugin: &[u8], now: &str) -> Result<Carried, String> {
    let Ok(DecodedWasm::Component(mut r, world)) = decode(plugin) else { return Ok(Carried::AsItIs) };
    let mut versions = BTreeSet::new();
    let w = &r.worlds[world];
    for (key, _) in w.imports.iter().chain(&w.exports) {
        if let WorldKey::Interface(i) = key {
            versions.extend(r.interfaces[*i].package.and_then(|p| api_version(&r, p)));
        }
    }
    let mut new = Resolve::default();
    let package = new.push_str("flint.wit", now).map_err(|e| format!("the server's own plugin API cannot be read: {e:#}"))?;
    let this = api_version(&new, package).ok_or("the server's own plugin API has no version")?;
    let then = match versions.iter().collect::<Vec<_>>()[..] {
        [v] if *v != this => *v,
        _ => return Ok(Carried::AsItIs),
    };
    let text = |v: (u64, u64, u64)| format!("{}.{}.{}", v.0, v.1, v.2);
    if then > this || (then.0, then.1) < OLDEST {
        return Ok(Carried::AsItIs);
    }
    let map = r.merge(new).map_err(|e| format!("{e:#}"))?;
    let package = map.packages[package.index()];
    let (then, this) = (text(then), text(this));
    let wrapped =
        wrap(plugin, r, world, package, (&then, &this)).map_err(|e| format!("built for Flint plugin API {then}, and cannot be made to run on {this}: {e}"))?;
    Ok(Carried::From(then, wrapped))
}

/// The function a world has under its own name.
fn functions<'a>(items: impl IntoIterator<Item = (&'a WorldKey, &'a WorldItem)>) -> Vec<&'a Function> {
    items.into_iter().filter_map(|(_, i)| if let WorldItem::Function(f) = i { Some(f) } else { None }).collect()
}

/// How a type is written in the text of a world. The names it needs go into `uses`: where each is,
/// what it is called there, and what it is called here (`plugin-info-then`).
fn type_text(r: &Resolve, ty: &Type, tail: &str, uses: &mut BTreeSet<(String, String, String)>) -> Result<String, String> {
    let mut part = |t: &Type| type_text(r, t, tail, uses);
    Ok(match ty {
        Type::Bool => "bool".into(),
        Type::U8 => "u8".into(),
        Type::U16 => "u16".into(),
        Type::U32 => "u32".into(),
        Type::U64 => "u64".into(),
        Type::S8 => "s8".into(),
        Type::S16 => "s16".into(),
        Type::S32 => "s32".into(),
        Type::S64 => "s64".into(),
        Type::F32 => "f32".into(),
        Type::F64 => "f64".into(),
        Type::Char => "char".into(),
        Type::String => "string".into(),
        Type::ErrorContext => return Err("has an error context in it".into()),
        Type::Id(id) => {
            let def = &r.types[*id];
            match (&def.kind, &def.name, def.owner) {
                (TypeDefKind::Type(t), _, TypeOwner::World(_) | TypeOwner::None) => part(t)?,
                (_, Some(name), TypeOwner::Interface(i)) => {
                    let here = format!("{name}-{tail}");
                    uses.insert((r.id_of(i).ok_or("has a type of no known place")?, name.clone(), here.clone()));
                    here
                }
                (TypeDefKind::Option(t), ..) => format!("option<{}>", part(t)?),
                (TypeDefKind::List(t), ..) => format!("list<{}>", part(t)?),
                (TypeDefKind::Tuple(t), ..) => format!("tuple<{}>", t.types.iter().map(part).collect::<Result<Vec<_>, _>>()?.join(", ")),
                (TypeDefKind::Result(t), ..) => match (&t.ok, &t.err) {
                    (None, None) => "result".into(),
                    (Some(ok), None) => format!("result<{}>", part(ok)?),
                    (ok, Some(err)) => {
                        let ok = ok.as_ref().map_or(Ok("_".into()), &mut part)?;
                        format!("result<{ok}, {}>", part(err)?)
                    }
                },
                _ => return Err("has a type that cannot be written down".into()),
            }
        }
    })
}

/// A function as it is written in the text of a world.
fn function_text(r: &Resolve, f: &Function, tail: &str, uses: &mut BTreeSet<(String, String, String)>) -> Result<String, String> {
    let mut params = Vec::new();
    for p in &f.params {
        params.push(format!("%{}: {}", p.name, type_text(r, &p.ty, tail, uses).map_err(|e| format!("{} {e}", f.name))?));
    }
    let result = match &f.result {
        Some(t) => format!(" -> {}", type_text(r, t, tail, uses).map_err(|e| format!("{} {e}", f.name))?),
        None => String::new(),
    };
    Ok(format!("%{}: func({}){result};", f.name, params.join(", ")))
}

/// The interface a side of a world has from the plugin API, by its name in there (`server`).
fn interface<'a>(r: &Resolve, items: impl IntoIterator<Item = (&'a WorldKey, &'a WorldItem)>, name: &str) -> Option<InterfaceId> {
    items.into_iter().find_map(|(_, i)| match i {
        WorldItem::Interface { id, .. } => {
            let i = &r.interfaces[*id];
            (i.name.as_deref() == Some(name) && i.package.is_some_and(|p| api_version(r, p).is_some())).then_some(*id)
        }
        _ => None,
    })
}

/// Put the two translators round a plugin.
fn wrap(plugin: &[u8], mut r: Resolve, world: WorldId, package: PackageId, (then, now): (&str, &str)) -> Result<Vec<u8>, String> {
    let bad = |e: &dyn std::fmt::Display| format!("{e:#}");
    let new_world = *r.packages[package].worlds.get("plugin").ok_or("the server's own plugin API has no world for plugins")?;
    let new_interface = |r: &Resolve, name: &str| r.packages[package].interfaces.get(name).copied().ok_or(format!("the plugin API has no {name} any more"));
    let old = r.worlds[world].clone();
    let new = r.worlds[new_world].clone();

    // Its calls into the server.
    let host = match interface(&r, &old.imports, "server") {
        None => None,
        Some(was) => {
            let is = new_interface(&r, "server")?;
            let world = format!("package flint:older-host;\nworld host {{ import flint:plugin/server@{now}; export flint:plugin/server@{then}; }}");
            let id = r.push_str("host.wit", &world).map_err(|e| bad(&e))?;
            let mut shim = Shim::new(&r)?;
            let (from, to) = (r.id_of(is).unwrap_or_default(), r.id_of(was).unwrap_or_default());
            let mut same = BTreeMap::new();
            for (name, f) in &r.interfaces[was].functions {
                let all = &r.interfaces[is].functions;
                let renamed = || all.values().find(|g| shim::was(&g.docs).contains(&name.as_str()));
                let g = all.get(name).or_else(renamed).ok_or(format!("the plugin API has no {name} any more"))?;
                let export = format!("{to}#{name}");
                if shim.alike(f, g) {
                    shim.passed_on(&export, f, (&from, g));
                    same.insert(name.as_str(), g.name.as_str());
                } else {
                    shim.function(&export, f, Some((&from, g))).map_err(|e| format!("{name}: {e}"))?;
                }
            }
            Some((passed_on(&wrapped(shim.finish(), &r, r.packages[id].worlds["host"])?, &from, &same)?, to))
        }
    };

    // The server's into it.
    let was = interface(&r, &old.exports, "events");
    let is = new_interface(&r, "events")?;
    let mut uses = BTreeSet::new();
    let mut world = String::new();
    for (f, side, tail) in
        functions(&old.exports).into_iter().map(|f| (f, "import", "then")).chain(functions(&new.exports).into_iter().map(|f| (f, "export", "now")))
    {
        let _ = writeln!(world, "{side} {}", function_text(&r, f, tail, &mut uses)?);
    }
    if was.is_some() {
        let _ = writeln!(world, "import flint:plugin/events@{then};");
    }
    let uses: String = uses
        .iter()
        .map(|(place, name, here)| match place.split_once('@') {
            Some((at, v)) => format!("use {at}@{v}.{{%{name} as %{here}}};\n"),
            None => format!("use {place}.{{%{name} as %{here}}};\n"),
        })
        .collect();
    let world = format!("package flint:older-guest;\nworld guest {{\n{uses}{world}export flint:plugin/events@{now};\n}}");
    let id = r.push_str("guest.wit", &world).map_err(|e| bad(&e))?;
    let mut shim = Shim::new(&r)?;
    for f in functions(&new.exports) {
        let g = functions(&old.exports).into_iter().find(|g| g.name == f.name);
        shim.function(&f.name, f, g.map(|g| ("$root", g))).map_err(|e| format!("{}: {e}", f.name))?;
    }
    let from = was.and_then(|i| r.id_of(i));
    let to = r.id_of(is).unwrap_or_default();
    let mut same = BTreeMap::new();
    for (name, f) in &r.interfaces[is].functions {
        let export = format!("{to}#{name}");
        match from.as_deref().zip(was.and_then(|i| r.interfaces[i].functions.get(name))) {
            Some((from, g)) if shim.alike(f, g) => {
                shim.passed_on(&export, f, (from, g));
                same.insert(name.as_str(), name.as_str());
            }
            other => shim.function(&export, f, other).map_err(|e| format!("{name}: {e}"))?,
        }
    }
    if let Some(gone) = was.and_then(|i| r.interfaces[i].functions.keys().find(|n| !r.interfaces[is].functions.contains_key(*n))) {
        return Err(format!("the plugin API has no {gone} any more"));
    }
    let mut guest = wrapped(shim.finish(), &r, r.packages[id].worlds["guest"])?;
    if let Some(from) = &from {
        guest = passed_on(&guest, from, &same)?;
    }

    // And all of it together.
    let (mut g, mut types) = (CompositionGraph::new(), wasmparser::Validator::new());
    let mut add = |name: &str, bytes: Vec<u8>| -> Result<_, String> {
        let c = Component::from_bytes(&mut types, name, bytes).map_err(|e| bad(&e))?;
        let id = g.add_component(c).map_err(|e| bad(&e))?;
        Ok((id, g.instantiate(id).map_err(|e| bad(&e))?))
    };
    let (plugin_id, plugin) = add("plugin", plugin.to_vec())?;
    let (guest_id, guest) = add("guest", guest)?;
    let host = match host {
        Some((bytes, server)) => Some((add("host", bytes)?, server)),
        None => None,
    };
    let mut join = |(from, a), (to, b), name: &str| -> Result<(), String> {
        let export = g.get_component(from).and_then(|c| c.export_by_name(name)).ok_or(format!("{name} is not there"))?.0;
        let import = g.get_component(to).and_then(|c| c.import_by_name(name)).ok_or(format!("{name} is not asked for"))?.0;
        g.connect(a, Some(export), b, import).map_err(|e| bad(&e))
    };
    if let Some((host, server)) = host {
        join(host, (plugin_id, plugin), &server)?;
    }
    let own = functions(&old.exports).into_iter().filter(|f| functions(&new.exports).iter().any(|n| n.name == f.name)).map(|f| f.name.as_str());
    for name in own.chain(from.as_deref()) {
        join((plugin_id, plugin), (guest_id, guest), name)?;
    }
    g.encode(EncodeOptions { define_components: true, export: Some(guest), validate: cfg!(debug_assertions) }).map_err(|e| bad(&e))
}

/// Have a translator give `same`, functions of the interface it exports, as they come from `from`, the
/// interface it imports, instead of its own: by their names here, and what they are called there.
///
/// Such a component lifts its functions out of its module and hands them to a component inside
/// it, which gives them their names (`import-func-on-join`). So each `lift` of these becomes an alias
/// of the function that was imported. Both make one more function, so all other numbers stay right.
fn passed_on(translator: &[u8], from: &str, same: &BTreeMap<&str, &str>) -> Result<Vec<u8>, String> {
    use wasm_encoder::{Alias, ComponentAliasSection, ComponentExportKind, RawSection};
    use wasmparser::{CanonicalFunction, ComponentAlias, ComponentExternalKind as Kind, ComponentInstance, Parser, Payload};
    if same.is_empty() {
        return Ok(translator.to_vec());
    }
    let bad = |e: wasmparser::BinaryReaderError| format!("{e:#}");
    // The sections of the component itself, not of what is in it.
    let (mut sections, mut inside) = (Vec::new(), 0);
    for p in Parser::new(0).parse_all(translator) {
        let p = p.map_err(bad)?;
        let (enters, ends) = (matches!(p, Payload::ModuleSection { .. } | Payload::ComponentSection { .. }), matches!(p, Payload::End(_)));
        if inside == 0 && !ends {
            sections.push(p);
        }
        inside += enters as i32 - ends as i32;
    }
    // The number of the instance the functions come from, that of the first function of each section, and
    // what the functions are called that are handed on.
    let (mut instance, mut instances, mut functions) = (None, 0, 0);
    let (mut first, mut names) = (Vec::new(), HashMap::new());
    for s in &sections {
        first.push(functions);
        let mut count = |kind: Kind| {
            functions += (kind == Kind::Func) as u32;
            instances += (kind == Kind::Instance) as u32;
            instances
        };
        match s {
            Payload::ComponentImportSection(all) => {
                for i in all.clone() {
                    let i = i.map_err(bad)?;
                    let n = count(i.ty.kind());
                    if i.name.name == from {
                        instance = Some(n - 1);
                    }
                }
            }
            Payload::ComponentAliasSection(all) => {
                for a in all.clone() {
                    if let ComponentAlias::InstanceExport { kind, .. } = a.map_err(bad)? {
                        count(kind);
                    }
                }
            }
            Payload::ComponentExportSection(all) => {
                for e in all.clone() {
                    count(e.map_err(bad)?.kind);
                }
            }
            Payload::ComponentCanonicalSection(all) => {
                for c in all.clone() {
                    if let CanonicalFunction::Lift { .. } = c.map_err(bad)? {
                        count(Kind::Func);
                    }
                }
            }
            Payload::ComponentInstanceSection(all) => {
                for i in all.clone() {
                    count(Kind::Instance);
                    if let ComponentInstance::Instantiate { args, .. } = i.map_err(bad)? {
                        names.extend(args.iter().filter(|a| a.kind == Kind::Func).filter_map(|a| Some((a.index, a.name.strip_prefix("import-func-")?))));
                    }
                }
            }
            _ => {}
        }
    }
    let instance = instance.ok_or_else(|| format!("{from} is not asked for"))?;
    let mut out = wasm_encoder::Component::new();
    let mut left = same.clone();
    for (s, first) in sections.iter().zip(first) {
        let Some((id, range)) = s.as_section() else { continue };
        let raw = |from: u64, to: u64| &translator[from as usize..to as usize];
        let Payload::ComponentCanonicalSection(all) = s else {
            out.section(&RawSection { id, data: raw(range.start, range.end) });
            continue;
        };
        // One by one: what stays is a section of its own, and so is each alias.
        let mut function = first;
        let mut all = all.clone().into_iter_with_offsets().peekable();
        while let Some(c) = all.next() {
            let (start, c) = c.map_err(bad)?;
            let end = match all.peek() {
                Some(Ok((next, _))) => *next,
                _ => range.end,
            };
            let mut name = None;
            if let CanonicalFunction::Lift { .. } = c {
                name = names.get(&function).and_then(|n| left.remove(n));
                function += 1;
            }
            if let Some(name) = name {
                let mut alias = ComponentAliasSection::new();
                alias.alias(Alias::InstanceExport { instance, kind: ComponentExportKind::Func, name });
                out.section(&alias);
            } else {
                out.section(&RawSection { id, data: &[&[1], raw(start, end)].concat() });
            }
        }
    }
    match left.first_key_value() {
        Some((name, _)) => Err(format!("{name} is not handed on")),
        None => Ok(out.finish()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::memories;
    use super::super::runtime::{API, API_VERSION};
    use super::*;
    use std::sync::{Arc, Mutex};
    use wasmtime::component::{Component as Code, Linker, Val};
    use wasmtime::{Engine, Store, StoreLimits, StoreLimitsBuilder};
    use wit_parser::{LiftLowerAbi, ManglingAndAbi};

    const KEPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/plugin-sdk/older");

    /// The text of an API without its comments.
    fn bare(text: &str) -> String {
        text.lines().map(|l| l.split("//").next().unwrap_or("").trim_end()).filter(|l| !l.is_empty()).map(|l| format!("{l}\n")).collect()
    }

    fn parsed(text: &str) -> (Resolve, WorldId) {
        let mut r = Resolve::default();
        let p = r.push_str("a.wit", text).unwrap();
        let w = r.packages[p].worlds["plugin"];
        (r, w)
    }

    fn carried(plugin: &[u8], now: &str) -> Result<(String, Vec<u8>), String> {
        match carry(plugin, now)? {
            Carried::From(v, bytes) => Ok((v, bytes)),
            Carried::AsItIs => Err("as it is".into()),
        }
    }

    /// The server's API is written down for later, so that the tests of later versions know it.
    #[test]
    fn this_version_is_kept() {
        let file = std::path::Path::new(KEPT).join(format!("{API_VERSION}.wit"));
        if std::env::var_os("FLINT_KEEP_API").is_some() {
            std::fs::write(&file, bare(API)).unwrap();
        }
        assert!(API.contains(&format!("package flint:plugin@{API_VERSION};")), "runtime.rs and flint.wit have different numbers");
        assert!(
            std::fs::read_to_string(&file).is_ok_and(|kept| bare(&kept) == bare(API)),
            "the plugin API is another than in {}. If version {API_VERSION} is on main already, the change needs the next number. Then keep it: FLINT_KEEP_API=1 cargo test this_version_is_kept",
            file.display()
        );
    }

    /// A plugin of every version there was, which calls all there was to call and has all there was
    /// to have, still fits. This is what fails when a change to the API leaves older plugins behind,
    /// and it says at which function and which field.
    #[test]
    fn plugins_of_every_version_fit() {
        let mut files: Vec<_> = std::fs::read_dir(KEPT).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "wit")).collect();
        files.sort();
        // None is missing.
        let minor = |v: &str| v.split('.').nth(1).unwrap().parse::<u64>().unwrap();
        let kept: BTreeSet<u64> = files.iter().map(|f| minor(&f.file_stem().unwrap().to_string_lossy())).collect();
        assert!(kept.into_iter().eq(OLDEST.1..=minor(API_VERSION)), "{files:?}");
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let (r, w) = parsed(&text);
            let plugin = wrapped(wit_component::dummy_module(&r, w, ManglingAndAbi::Legacy(LiftLowerAbi::Sync)), &r, w).unwrap();
            let v = file.file_stem().unwrap().to_string_lossy().into_owned();
            if v == API_VERSION {
                assert!(matches!(carry(&plugin, API), Ok(Carried::AsItIs)));
                continue;
            }
            let (from, wrapped) = carried(&plugin, API).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(from, v);
            // To the server it has just what a plugin of its own version has.
            let Ok(DecodedWasm::Component(r, w)) = decode(&wrapped) else { panic!("no component") };
            let has = |items: &mut dyn Iterator<Item = &WorldKey>| items.map(|k| r.name_world_key(k)).collect::<Vec<_>>();
            let w = &r.worlds[w];
            assert_eq!(
                has(&mut w.exports.keys()),
                ["info".into(), "content".into(), "enable".into(), "disable".into(), format!("flint:plugin/events@{API_VERSION}")]
            );
            assert!(has(&mut w.imports.keys()).contains(&format!("flint:plugin/server@{API_VERSION}")));
            assert!(!has(&mut w.imports.keys()).contains(&format!("flint:plugin/server@{v}")));
        }
    }

    const THEN: &str = "package flint:plugin@0.51.0;
interface types {
    enum color { red, green }
    flags marks { a, b, c }
    record spot { x: s32, y: u8, name: string }
    variant shape { dot, round(f32), box(spot), text(string), big(u64) }
    record plant { kind: string, picture: option<list<u8>> }
    record thing {
        id: string, color: color, marks: marks, shape: shape, spots: list<spot>, tags: list<string>, pair: tuple<u8, spot>,
        maybe: option<spot>, last: result<spot, string>, plant: option<plant>, level: u8, always: string,
    }
    enum outcome { unhandled, allow, cancel }
    record info { id: option<string> }
}
interface server {
    use types.{thing, shape, color};
    swap: func(thing: thing, n: u32) -> thing;
    tell: func(a: shape, b: color, c: option<string>, d: f64) -> option<shape>;
    many: func(all: list<shape>) -> list<color>;
    plain: func(a: s64, b: f32) -> bool;
}
interface events {
    use types.{thing, shape, color};
    swap: func(thing: thing, n: u32) -> thing;
    tell: func(a: shape, b: color, c: option<string>, d: f64) -> option<shape>;
    many: func(all: list<shape>) -> list<color>;
    plain: func(a: s64, b: f32) -> bool;
}
world plugin {
    use types.{info};
    import server;
    export events;
    export info: func() -> info;
}";

    const NOW: &str = "package flint:plugin@0.60.0;
interface types {
    enum color {
        red, green,
        /// @older: green
        blue,
    }
    flags marks { d, c, b, a }
    record spot {
        /// How high. @older: -7
        z: s16,
        x: s32, y: u8, name: string,
    }
    variant shape {
        /// @older: dot
        flat(spot),
        dot,
        /// @older: round
        ring(f32),
        round(f32), box(spot), text(string), big(u64),
    }
    record plant { kind: string }
    record thing {
        /// @older: 1.5
        size: f64,
        /// @older: blue
        mood: color,
        /// @older: from plant.picture
        picture: option<list<u8>>,
        always: string, level: u8, plant: option<plant>, last: result<spot, string>, maybe: option<spot>,
        id: string, color: color, marks: marks, solid: bool, shape: shape, spots: list<spot>, tags: list<string>, pair: tuple<u8, spot>,
        more: list<spot>,
    }
    enum outcome { unhandled, allow, cancel }
    record info { id: option<string>, offers: list<string> }
}
interface server {
    use types.{thing, shape, color};
    swap: func(thing: thing, force: bool, n: u32) -> thing;
    tell: func(a: shape, b: color, c: option<string>, d: f64) -> option<shape>;
    many: func(all: list<shape>) -> list<color>;
    plain: func(a: s64, b: f32) -> bool;
    later: func() -> string;
}
interface events {
    use types.{thing, shape, color, outcome};
    swap: func(thing: thing, force: bool, n: u32) -> thing;
    tell: func(a: shape, b: color, c: option<string>, d: f64) -> option<shape>;
    many: func(all: list<shape>) -> list<color>;
    plain: func(a: s64, b: f32) -> bool;
    news: func(what: thing) -> outcome;
}
world plugin {
    use types.{info};
    import server;
    export events;
    export info: func() -> info;
}";

    /// A plugin of a version whose events all call the function of the server that has their name,
    /// and answer what it does.
    fn echo(text: &str) -> Vec<u8> {
        let (r, w) = parsed(text);
        let world = &r.worlds[w];
        let (server, events) = (interface(&r, &world.imports, "server").unwrap(), interface(&r, &world.exports, "events").unwrap());
        let (from, to) = (r.id_of(server).unwrap(), r.id_of(events).unwrap());
        let mut shim = Shim::new(&r).unwrap();
        for (name, f) in &r.interfaces[events].functions {
            shim.function(&format!("{to}#{name}"), f, Some((&from, &r.interfaces[server].functions[name]))).unwrap();
        }
        for f in functions(&world.exports) {
            shim.function(&f.name, f, None).unwrap();
        }
        wrapped(shim.finish(), &r, w).unwrap()
    }

    fn some(v: Val) -> Val {
        Val::Option(Some(Box::new(v)))
    }
    fn none() -> Val {
        Val::Option(None)
    }
    fn text(s: &str) -> Val {
        Val::String(s.into())
    }
    fn case(name: &str, v: Option<Val>) -> Val {
        Val::Variant(name.into(), v.map(Box::new))
    }
    fn one(name: &str) -> Val {
        Val::Enum(name.into())
    }
    fn record(fields: &[(&str, Val)]) -> Val {
        Val::Record(fields.iter().map(|(n, v)| (n.to_string(), v.clone())).collect())
    }
    /// A record with other values in some of its fields.
    fn with(v: &Val, fields: &[(&str, Val)]) -> Val {
        let Val::Record(mut all) = v.clone() else { panic!("no record") };
        for (n, v) in fields {
            all.iter_mut().find(|(m, _)| m == n).unwrap().1 = v.clone();
        }
        Val::Record(all)
    }
    fn spot(z: i16, x: i32, name: &str) -> Val {
        record(&[("z", Val::S16(z)), ("x", Val::S32(x)), ("y", Val::U8(200)), ("name", text(name))])
    }

    type Asked = Arc<Mutex<(Vec<Vec<Val>>, Vec<Val>)>>;

    /// A plugin with a server that keeps what it is asked and answers what it is told to.
    fn play(wasm: &[u8]) -> (Store<StoreLimits>, wasmtime::component::Instance, Asked) {
        play_with(wasm, &["swap", "tell", "many", "plain"])
    }

    fn play_with(wasm: &[u8], names: &[&str]) -> (Store<StoreLimits>, wasmtime::component::Instance, Asked) {
        let mut cfg = wasmtime::Config::new();
        memories::from_here(&mut cfg);
        let engine = Engine::new(&cfg).unwrap();
        let code = Code::new(&engine, wasm).unwrap();
        let mut linker = Linker::<StoreLimits>::new(&engine);
        let asked = Asked::default();
        let mut server = linker.instance("flint:plugin/server@0.60.0").unwrap();
        for name in names {
            let asked = asked.clone();
            server
                .func_new(name, move |_, _, params, results| {
                    let mut a = asked.lock().unwrap();
                    a.0.push(params.to_vec());
                    results[0] = a.1.pop().unwrap_or_else(|| params[0].clone());
                    Ok(())
                })
                .unwrap();
        }
        let mut store = Store::new(&engine, StoreLimitsBuilder::new().memory_size(24 << 20).build());
        store.limiter(|l| l);
        let plugin = linker.instantiate(&mut store, &code).unwrap();
        (store, plugin, asked)
    }

    fn call(store: &mut Store<StoreLimits>, plugin: &wasmtime::component::Instance, name: &str, args: &[Val]) -> Val {
        let events = plugin.get_export_index(&mut *store, None, "flint:plugin/events@0.60.0").unwrap();
        let f = plugin.get_export_index(&mut *store, Some(&events), name).unwrap();
        let mut out = [Val::Bool(false)];
        // (One that gives nothing back leaves it as it is.)
        let f = plugin.get_func(&mut *store, f).unwrap();
        let n = f.ty(&*store).results().len();
        f.call(&mut *store, args, &mut out[..n]).unwrap();
        let [v] = out;
        v
    }

    /// What goes to an older plugin and comes from it is what it was, but for what one of the two
    /// does not know.
    #[test]
    fn all_goes_to_an_older_plugin_and_back() {
        let (v, wasm) = carried(&echo(THEN), NOW).unwrap();
        assert_eq!(v, "0.51.0");
        let ((mut store, plugin, asked), mut memories) = memories::of(|| play(&wasm));
        let thing = record(&[
            ("size", Val::Float64(9.0)),
            ("mood", one("red")),
            ("picture", some(Val::List(vec![Val::U8(1)]))),
            ("always", text("here")),
            ("level", Val::U8(3)),
            ("plant", some(record(&[("kind", text("rose"))]))),
            ("last", Val::Result(Ok(Some(Box::new(spot(1, -5, "last")))))),
            ("maybe", some(spot(2, 6, "maybe"))),
            ("id", text("§a ä 漢")),
            ("color", one("blue")),
            ("marks", Val::Flags(vec!["d".into(), "c".into(), "a".into()])),
            ("solid", Val::Bool(true)),
            ("shape", case("ring", Some(Val::Float32(0.25)))),
            ("spots", Val::List((0..5).map(|i| spot(9, i, &"s".repeat(i as usize))).collect())),
            ("tags", Val::List(vec![text(""), text("two")])),
            ("pair", Val::Tuple(vec![Val::U8(7), spot(3, 8, "pair")])),
            ("more", Val::List(vec![spot(1, 1, "x")])),
        ]);
        // Of a field without a counterpart is left what its comment says, or nothing.
        let seen = |id: &str| {
            with(
                &thing,
                &[
                    ("id", text(id)),
                    ("size", Val::Float64(1.5)),
                    ("mood", one("blue")),
                    ("picture", none()),
                    ("last", Val::Result(Ok(Some(Box::new(spot(-7, -5, "last")))))),
                    ("maybe", some(spot(-7, 6, "maybe"))),
                    ("color", one("green")),
                    ("marks", Val::Flags(vec!["c".into(), "a".into()])),
                    ("solid", Val::Bool(false)),
                    ("shape", case("round", Some(Val::Float32(0.25)))),
                    ("spots", Val::List((0..5).map(|i| spot(-7, i, &"s".repeat(i as usize))).collect())),
                    ("pair", Val::Tuple(vec![Val::U8(7), spot(-7, 8, "pair")])),
                    ("more", Val::List(vec![])),
                ],
            )
        };
        asked.lock().unwrap().1.push(with(&thing, &[("id", text("answer"))]));
        let out = call(&mut store, &plugin, "swap", &[thing.clone(), Val::Bool(true), Val::U32(77)]);
        assert_eq!(out, seen("answer"));
        assert_eq!(asked.lock().unwrap().0.pop().unwrap(), [seen("§a ä 漢"), Val::Bool(false), Val::U32(77)]);
        // Without most of it.
        let bare = with(
            &thing,
            &[
                ("plant", none()),
                ("maybe", none()),
                ("always", text("")),
                ("last", Val::Result(Err(Some(Box::new(text("no")))))),
                ("shape", case("dot", None)),
                ("spots", Val::List(vec![])),
            ],
        );
        let out = call(&mut store, &plugin, "swap", &[bare, Val::Bool(true), Val::U32(0)]);
        let Val::Record(out) = out else { panic!("no record") };
        let get = |n: &str| out.iter().find(|(m, _)| m == n).unwrap().1.clone();
        assert_eq!((get("plant"), get("maybe"), get("shape"), get("spots")), (none(), none(), case("dot", None), Val::List(vec![])));
        assert_eq!((get("last"), get("always")), (Val::Result(Err(Some(Box::new(text("no"))))), text("")));

        // Values that come one by one, in places they share with others.
        for (a, seen) in [
            (case("flat", Some(spot(1, 2, "f"))), case("dot", None)),
            (case("ring", Some(Val::Float32(-2.5))), case("round", Some(Val::Float32(-2.5)))),
            (case("box", Some(spot(1, -2, "b"))), case("box", Some(spot(-7, -2, "b")))),
            (case("text", Some(text("words"))), case("text", Some(text("words")))),
            (case("big", Some(Val::U64(u64::MAX - 1))), case("big", Some(Val::U64(u64::MAX - 1)))),
        ] {
            asked.lock().unwrap().1.push(some(a.clone()));
            let out = call(&mut store, &plugin, "tell", &[a, one("blue"), some(text("c")), Val::Float64(-0.5)]);
            assert_eq!(out, some(seen.clone()));
            assert_eq!(asked.lock().unwrap().0.pop().unwrap(), [seen, one("green"), some(text("c")), Val::Float64(-0.5)]);
        }
        asked.lock().unwrap().1.push(Val::List(vec![one("red"), one("blue"), one("green")]));
        let out = call(&mut store, &plugin, "many", &[Val::List(vec![case("dot", None), case("flat", Some(spot(0, 0, "")))])]);
        assert_eq!(out, Val::List(vec![one("red"), one("green"), one("green")]));
        assert_eq!(asked.lock().unwrap().0.pop().unwrap(), [Val::List(vec![case("dot", None); 2])]);
        asked.lock().unwrap().1.push(Val::Bool(true));
        assert_eq!(call(&mut store, &plugin, "plain", &[Val::S64(-3), Val::Float32(0.5)]), Val::Bool(true));
        assert_eq!(asked.lock().unwrap().0.pop().unwrap(), [Val::S64(-3), Val::Float32(0.5)]);
        // An event it has never heard of.
        assert_eq!(call(&mut store, &plugin, "news", &[thing.clone()]), one("unhandled"));

        // Memory is used again: a megabyte each time, 24 at most. And nothing in it is needed between two
        // calls: nobody writes it to the disk. (The plugin here is made as a translator is.)
        let big = with(&thing, &[("id", text(&"x".repeat(1 << 20)))]);
        for i in 0..100 {
            if i % 3 == 1 {
                // SAFETY: the plugin does not run.
                unsafe { memories.all_away() };
                #[cfg(all(target_os = "linux", target_pointer_width = "64"))]
                assert_eq!((memories.own(), memories.filed()), (0, 0));
            }
            assert_eq!(call(&mut store, &plugin, "swap", &[big.clone(), Val::Bool(true), Val::U32(1)]), seen(&"x".repeat(1 << 20)));
        }
    }

    /// What both versions have alike goes past the translators: they make no function of their own of it.
    #[test]
    fn what_did_not_change_is_passed_on() {
        let made = |wasm: &[u8]| {
            let lifts =
                |s: wasmparser::ComponentCanonicalSectionReader| s.into_iter().filter(|c| matches!(c, Ok(wasmparser::CanonicalFunction::Lift { .. }))).count();
            let all = wasmparser::Parser::new(0).parse_all(wasm).map(Result::unwrap);
            all.map(|p| if let wasmparser::Payload::ComponentCanonicalSection(s) = p { lifts(s) } else { 0 }).sum::<usize>()
        };
        let count = |then: &str, now: &str| {
            let plugin = echo(then);
            made(&carried(&plugin, now).unwrap().1) - made(&plugin)
        };
        // Only `info`, which is asked once.
        assert_eq!(count(THEN, &THEN.replace("0.51.0", "0.60.0")), 1);
        // And three of the four each way, for `plain` is as it was, and the event that is new.
        assert_eq!(count(THEN, NOW), 1 + 3 + 3 + 1);
        // They still get there and back.
        let (mut store, plugin, asked) = play(&carried(&echo(THEN), &THEN.replace("0.51.0", "0.60.0")).unwrap().1);
        let all = Val::List(vec![case("text", Some(text("§a ä 漢"))), case("big", Some(Val::U64(7)))]);
        asked.lock().unwrap().1.push(Val::List(vec![one("red"), one("green")]));
        assert_eq!(call(&mut store, &plugin, "many", &[all.clone()]), Val::List(vec![one("red"), one("green")]));
        assert_eq!(asked.lock().unwrap().0.pop().unwrap(), [all]);
    }

    /// What moved is found where an older plugin has it, and what plugins tell the server may have
    /// more room or be left out by now. (What the server tells them can't.)
    #[test]
    fn what_plugins_tell_may_move_and_widen() {
        let then = "package flint:plugin@0.51.0;
            interface types { record plant { picture: option<list<u8>>, name: string } record block { plant: option<plant>, id: u8, level: s8, always: string } }
            interface server { use types.{block}; add: func(b: block) -> bool; }
            interface events { use types.{block}; add: func(b: block) -> bool; }
            world plugin { import server; export events; }";
        let now = "package flint:plugin@0.60.0;
            interface types {
                record plant { name: string }
                record block {
                    id: u8, level: s32, always: option<string>, plant: option<plant>,
                    /// @older: from plant.picture
                    picture: option<list<u8>>,
                }
            }
            interface server { use types.{block}; add: func(b: block) -> bool; }
            interface events { }
            world plugin { import server; export events; }";
        let (r, w) = parsed(then);
        let mut merged = r;
        let new = parsed(now).0;
        let map = merged.merge(new).unwrap();
        let _ = (w, map);
        let find = |v: &str| {
            let p = merged.packages.iter().find(|(_, p)| p.name.version.as_ref().unwrap().to_string() == v).unwrap().1;
            merged.interfaces[p.interfaces["server"]].functions["add"].clone()
        };
        let mut shim = Shim::new(&merged).unwrap();
        shim.function("add", &find("0.51.0"), Some(("server", &find("0.60.0")))).unwrap();
        // The bare module: a picture of three bytes at 100, in a block at 200.
        let engine = Engine::default();
        let module = wasmtime::Module::new(&engine, shim.finish()).unwrap();
        for (plant, picture) in [(true, true), (true, false), (false, true)] {
            let mut store = Store::new(&engine, ());
            let got = Arc::new(Mutex::new(Vec::new()));
            let g = got.clone();
            let add = wasmtime::Func::wrap(
                &mut store,
                move |id: i32, level: i32, always: i32, at_always: i32, len_always: i32, plant: i32, _name: i32, len: i32, some: i32, at: i32, n: i32| -> i32 {
                    assert_eq!([level, always, at_always, len_always], [-3, 1, 70, 5]);
                    *g.lock().unwrap() = vec![id, plant, len, some, at, n];
                    1
                },
            );
            let i = wasmtime::Instance::new(&mut store, &module, &[add.into()]).unwrap();
            let f = i.get_func(&mut store, "add").unwrap();
            let args = [plant as i32, picture as i32, 100, 3, 50, 4, 9, -3, 70, 5].map(wasmtime::Val::I32);
            f.call(&mut store, &args, &mut [wasmtime::Val::I32(0)]).unwrap();
            let want = if !plant {
                vec![9, 0, 0, 0, 0, 0]
            } else if !picture {
                vec![9, 1, 4, 0, 0, 0]
            } else {
                vec![9, 1, 4, 1, 100, 3]
            };
            assert_eq!(*got.lock().unwrap(), want);
        }
    }

    /// What 0.157 did to many functions at once: failures are told, some take several where they took
    /// one, some are called otherwise, and some events have another answer. An older plugin asks and
    /// hears what it always did.
    #[test]
    fn an_older_plugin_is_answered_as_before() {
        let functions = "set: func(n: s32);
            name: func(n: s32) -> string;
            find: func(n: s32) -> option<string>;
            take: func(n: s32) -> result<u32, string>;
            get-mode: func(n: s32) -> option<string>;
            play: func(sound: string, only: option<s32>);
            hide: func(n: s32, seen-by: option<string>);";
        let then = format!(
            "package flint:plugin@0.51.0;
            interface types {{ enum outcome {{ unhandled, allow, cancel }} }}
            interface server {{ use types.{{outcome}}; {functions} joined: func(n: s32) -> outcome; }}
            interface events {{ use types.{{outcome}}; {functions} joined: func(n: s32) -> outcome; }}
            world plugin {{ import server; export events; }}"
        );
        let now = format!(
            "package flint:plugin@0.60.0;
            interface types {{
                enum outcome {{ unhandled, allow, cancel }}
                enum heard {{
                    unhandled,
                    /// @was: allow, cancel
                    heard,
                }}
                enum error-kind {{ gone, other }}
                record error {{
                    kind: error-kind,
                    /// @was: string
                    message: string,
                }}
                variant viewers {{
                    /// @was: string
                    with-permission(string),
                    only(list<string>),
                }}
            }}
            interface server {{
                use types.{{outcome, error, viewers}};
                set: func(n: s32) -> result<_, error>;
                name: func(n: s32) -> result<string, error>;
                find: func(n: s32) -> result<option<string>, error>;
                take: func(n: s32) -> result<u32, error>;
                /// @was: get-mode
                mode: func(n: s32, at: option<u8>) -> option<string>;
                play: func(sound: string, only: option<list<s32>>) -> result<_, error>;
                hide: func(n: s32, seen-by: option<viewers>) -> result<_, error>;
                joined: func(n: s32) -> outcome;
            }}
            interface events {{ use types.{{heard}}; {functions} joined: func(n: s32) -> heard; }}
            world plugin {{ import server; export events; }}"
        );
        let (_, wasm) = carried(&echo(&then), &now).unwrap();
        let (mut store, plugin, asked) = play_with(&wasm, &["set", "name", "find", "take", "mode", "play", "hide", "joined"]);
        let mut ask = |name: &str, args: &[Val], answer: Val| {
            asked.lock().unwrap().1.push(answer);
            let out = call(&mut store, &plugin, name, args);
            (out, asked.lock().unwrap().0.pop().unwrap())
        };
        let n = Val::S32(-5);
        let gone = || Val::Result(Err(Some(Box::new(record(&[("kind", one("gone")), ("message", text("they left"))])))));
        let done = |v: Option<Val>| Val::Result(Ok(v.map(Box::new)));
        let nothing = Val::Bool(false);
        for (name, answer, seen) in [
            ("set", done(None), nothing.clone()),
            ("set", gone(), nothing.clone()),
            ("name", done(Some(text("Ann"))), text("Ann")),
            ("name", gone(), text("")),
            ("find", done(Some(some(text("here")))), some(text("here"))),
            ("find", done(Some(none())), none()),
            ("find", gone(), none()),
            ("take", done(Some(Val::U32(9))), done(Some(Val::U32(9)))),
            ("take", gone(), Val::Result(Err(Some(Box::new(text("they left")))))),
        ] {
            assert_eq!(ask(name, &[n.clone()], answer), (seen, vec![n.clone()]), "{name}");
        }
        assert_eq!(ask("get-mode", &[n.clone()], some(text("slow"))), (some(text("slow")), vec![n.clone(), none()]));
        // One where there can be several, and one of several kinds.
        let call = |only: Val| [text("bell"), only];
        assert_eq!(ask("play", &call(some(Val::S32(3))), gone()).1, call(some(Val::List(vec![Val::S32(3)]))));
        assert_eq!(ask("play", &call(none()), done(None)).1, call(none()));
        assert_eq!(ask("hide", &[n.clone(), some(text("a.b"))], done(None)).1, [n.clone(), some(case("with-permission", Some(text("a.b"))))]);
        assert_eq!(ask("hide", &[n.clone(), none()], done(None)).1, [n.clone(), none()]);
        // An event that could never be called off.
        for (answer, seen) in [("unhandled", "unhandled"), ("allow", "heard"), ("cancel", "heard")] {
            assert_eq!(ask("joined", &[n.clone()], one(answer)).0, one(seen));
        }
    }

    /// A change that leaves older plugins behind is noticed, with the reason.
    #[test]
    fn what_older_plugins_cannot_follow_is_named() {
        let plugin = echo(THEN);
        let changed = |from: &str, to: &str| {
            assert!(NOW.contains(from), "{from}");
            carried(&plugin, &NOW.replace(from, to)).err().unwrap_or_default()
        };
        for (from, to, why) in [
            ("/// @older: 1.5\n", "", "size: is new, and its comment does not say what it is for older plugins"),
            ("@older: 1.5", "@older: big", "size: its comment says `@older: big`, which it cannot be"),
            ("/// @older: round\n", "", "ring is not known to older plugins, and its comment does not say what they see"),
            ("round(f32), box(spot)", "box(spot)", "round is not known to older plugins"),
            ("tags: list<string>", "tags: list<u8>", "tags: "),
            ("from plant.picture", "from plant.image", "its comment says it was plant.image, which is not there"),
            ("many: func(all: list<shape>) -> list<color>;", "", "the plugin API has no many any more"),
        ] {
            let e = changed(from, to);
            assert!(e.starts_with("built for Flint plugin API 0.51.0, and cannot be made to run on 0.60.0: ") && e.contains(why), "{from}: {e}");
        }
        // Too old, too new, and no plugin at all.
        for v in ["0.50.0", "0.61.0"] {
            assert!(matches!(carry(&echo(&THEN.replace("0.51.0", v)), NOW), Ok(Carried::AsItIs)));
        }
        assert!(matches!(carry(b"not webassembly", NOW), Ok(Carried::AsItIs)));
        let versions = |v: &[&str]| built_for(&v.iter().map(|v| v.to_string()).collect::<Vec<_>>(), "0.60.0");
        assert_eq!((versions(&["0.60.0"]), versions(&["0.51.0", "0.60.0"])), (Ok(None), Ok(Some("0.51.0".into()))));
        assert_eq!(
            versions(&["0.50.0"]).unwrap_err(),
            "built for Flint plugin API 0.50.0. This server has 0.60.0 and runs plugins from 0.51 on: an older one has to be built again"
        );
        assert_eq!(versions(&["0.61.0"]).unwrap_err(), "built for Flint plugin API 0.61.0, which is newer than this server's 0.60.0: it needs a newer Flint");
    }
}
