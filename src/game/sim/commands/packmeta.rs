//! What a data pack's `pack.mcmeta` says beside its description: the experiments it needs, which
//! of its overlay folders count for this version of the game, and what it takes away of the
//! packs below it.

use crate::data::pattern::Pattern;
use crate::game::features::{Features, Flag};
use serde_json::Value;

/// A pack format (`PackFormat`): its major and minor number.
type Format = (i32, i32);

/// The data pack format of 26.4.1 (version.json `pack_version`).
pub const DATA_FORMAT: Format = (129, 0);

/// The last data pack format without minor numbers (`PackFormat.lastPreMinorVersion`).
const LAST_PLAIN: i32 = 81;

type Read<T> = Result<T, String>;

fn int(v: &Value) -> Read<i32> {
    v.as_i64().map(|n| n as i32).or(v.as_f64().map(|n| n as i32)).ok_or_else(|| format!("Not a number: {v}"))
}

/// A format as one number or as a list of them. `minor`: that of one that does not name any.
fn format(v: &Value, minor: i32) -> Read<Format> {
    let int = |v: &Value| int(v).and_then(|n| if n < 0 { Err(format!("Value must be non-negative: {n}")) } else { Ok(n) });
    match v.as_array().map(Vec::as_slice) {
        None => Ok((int(v)?, minor)),
        Some([]) => Err("List is too short: 0, expected range [1-256]".into()),
        Some([major]) => Ok((int(major)?, minor)),
        Some([major, more, ..]) => Ok((int(major)?, int(more)?)),
    }
}

/// `InclusiveRange.codec`: one number, a list of two, or both by their names. Of a longer list the first two are read
/// all the same.
fn range(v: &Value, wrong: &mut Vec<String>) -> Option<(i32, i32)> {
    let l = match v {
        Value::Array(l) if l.len() != 2 => {
            wrong.push("Input is not a list of 2 elements".into());
            Value::Array(l.get(..2)?.to_vec())
        }
        v => v.clone(),
    };
    told(two(&l), wrong)
}

/// What was read, or nothing and what is wrong noted.
fn told<T>(r: Read<T>, wrong: &mut Vec<String>) -> Option<T> {
    r.map_err(|e| wrong.push(e)).ok()
}

fn two(v: &Value) -> Read<(i32, i32)> {
    let (a, b) = match v {
        Value::Array(l) => (int(&l[0])?, int(&l[1])?),
        Value::Object(o) => {
            let part = |k: &str| o.get(k).ok_or_else(|| format!("No key {k} in {v}")).and_then(int);
            (part("min_inclusive")?, part("max_inclusive")?)
        }
        _ => (int(v)?, int(v)?),
    };
    if a > b { Err("min_inclusive must be less than or equal to max_inclusive".into()) } else { Ok((a, b)) }
}

/// The formats a pack or an overlay is for (`PackFormat.IntermediaryFormat`): the new way to say it,
/// and the old ones.
struct Formats {
    new: [Option<Format>; 2],
    old: Option<(i32, i32)>,
    /// A pack's own `pack_format`.
    main: Option<i32>,
}

impl Formats {
    /// `old`: what the old way is called; `pack`: a whole pack, which has a `pack_format`. With what is wrong.
    fn read(e: &Value, old: &str, pack: bool) -> (Formats, Vec<String>) {
        let mut wrong = Vec::new();
        let new = [("min_format", 0), ("max_format", i32::MAX)].map(|(k, minor)| e.get(k).and_then(|v| told(format(v, minor), &mut wrong)));
        let main = e.get("pack_format").filter(|_| pack).and_then(|v| told(int(v), &mut wrong));
        let old = e.get(old).and_then(|v| range(v, &mut wrong));
        (Formats { new, old, main }, wrong)
    }

    /// Why `pack_format` does not go with the versions the pack says it is for.
    fn main_fits(&self, from: i32, to: i32) -> Read<()> {
        match self.main {
            Some(n) if !(from..=to).contains(&n) => Err(format!("Pack declared support for versions {from} to {to} but declared main format is {n}")),
            Some(n) if n < 15 => Err("Multi-version packs cannot support minimum version of less than 15, since this will leave versions in range unable to load pack.".into()),
            _ => Ok(()),
        }
    }

    /// `validate`: from which to which it goes. `what` it is, the name of the old way; `pack`: a whole
    /// pack, no overlay; `both`: other overlays are for versions that know nothing of the new way, so
    /// all have to say it in the old way too.
    fn check(&self, what: &str, name: &str, pack: bool, both: bool) -> Read<(Format, Format)> {
        let newer = || format!("{what} declares support for version newer than {LAST_PLAIN}, but is missing mandatory fields min_format and max_format");
        let or_newer = format!("or require a version greater or equal to {}.0.", LAST_PLAIN + 1);
        // What versions before the new way look for in a pack.
        let main = |from: i32, to: i32| match self.main {
            None if pack => Err(format!(
                "{what} declares support for formats up to {LAST_PLAIN}, but game versions supporting formats 15 to {LAST_PLAIN} require a pack_format field. Add \"pack_format\": {from} {or_newer}"
            )),
            _ => self.main_fits(from, to),
        };
        match (self.new, self.old) {
            ([Some(_), None] | [None, Some(_)], _) => Err(format!("{what} missing field, must declare both min_format and max_format")),
            (_, None) if both => Err(format!("{what} missing required field {name}, must be present in all overlays for any overlays to work across game versions")),
            ([Some(min), Some(max)], _) if min > max => Err(format!("{what} min_format ({}) is greater than max_format ({})", said(min), said(max))),
            ([Some(min), Some(max)], old) if min.0 > LAST_PLAIN && !both => match old {
                Some(_) => Err(format!("{what} key {name} is deprecated starting from pack format {}. Remove {name} from your pack.mcmeta.", LAST_PLAIN + 1)),
                None => self.main_fits(min.0, max.0).map(|_| (min, max)),
            },
            ([Some((min, _)), Some(_)], None) => Err(format!(
                "{what} declares support for format {min}, but game versions supporting formats 15 to {LAST_PLAIN} require a {name} field. Add \"{name}\": [{min}, {LAST_PLAIN}] {or_newer}"
            )),
            ([Some(min), Some(max)], Some((from, to))) => {
                if from != min.0 {
                    Err(format!("{what} version declaration mismatch between {name} (from {from}) and min_format ({})", said(min)))
                } else if to != max.0 && to != LAST_PLAIN {
                    Err(format!("{what} version declaration mismatch between {name} (up to {to}) and max_format ({})", said(max)))
                } else {
                    main(min.0, max.0).map(|_| (min, max))
                }
            }
            (_, Some((_, to))) if to > LAST_PLAIN => Err(newer()),
            (_, Some((from, to))) => main(from, to).map(|_| ((from, 0), (to, 0))),
            (_, None) => match self.main {
                Some(n) if n > LAST_PLAIN => Err(newer()),
                Some(n) => Ok(((n, 0), (n, 0))),
                None => Err(format!("{what} could not be parsed, missing format version information")),
            },
        }
    }
}

/// What is wrong with how the pack says which versions it is for (`PackFormat.packCodec`). It is
/// taken all the same. (What could be read is checked also when something could not.)
pub fn versions(pack: &Value) -> Read<()> {
    let (f, mut wrong) = Formats::read(pack, "supported_formats", true);
    told(f.check("Pack", "supported_formats", true, false), &mut wrong);
    if wrong.is_empty() { Ok(()) } else { Err(wrong.join("; ")) }
}

fn said((major, minor): Format) -> String {
    if minor == i32::MAX { format!("{major}.*") } else { format!("{major}.{minor}") }
}

/// The overlay folders that count for this version, lowest priority first
/// (`OverlayMetadataSection`). Err: vanilla does not take the pack at all.
pub fn overlays(json: &Value) -> Read<Vec<String>> {
    let Some(section) = json.get("overlays") else { return Ok(Vec::new()) };
    let list = section.get("entries").ok_or("No key entries")?.as_array().ok_or("Not a list")?;
    let mut entries = Vec::with_capacity(list.len());
    for e in list {
        let dir = e.get("directory").ok_or("No key directory")?.as_str().ok_or("Not a string")?;
        if dir.is_empty() || !dir.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
            return Err(format!("{dir} is not accepted directory name"));
        }
        let (formats, wrong) = Formats::read(e, "formats", false);
        if !wrong.is_empty() {
            return Err(wrong.join("; "));
        }
        entries.push((dir, formats));
    }
    let oldest = entries.iter().flat_map(|(_, f)| f.new[0].map(|m| m.0).into_iter().chain(f.old.map(|o| o.0))).min();
    let mut out = Vec::new();
    for (dir, f) in &entries {
        if f.new == [None, None] && f.old.is_none() {
            log::warn!("Unknown or broken overlay entry {dir}");
            continue;
        }
        let (min, max) = f.check(&format!("Overlay \"{dir}\""), "formats", false, oldest.is_some_and(|m| m <= LAST_PLAIN))?;
        if (min..=max).contains(&DATA_FORMAT) {
            out.push(dir.to_string());
        }
    }
    Ok(out)
}

/// `features.enabled`: the experiments the pack needs. Err: vanilla does not take the pack at all.
pub fn features(json: &Value) -> Read<Features> {
    let mut f = Features::VANILLA;
    let Some(section) = json.get("features") else { return Ok(f) };
    for id in section.get("enabled").ok_or("No key enabled")?.as_array().ok_or("Not a list")? {
        let id = id.as_str().ok_or_else(|| format!("Not a string: {id}"))?;
        match Flag::by_id(id) {
            Some(flag) => f = f.with(flag),
            None if id == "minecraft:vanilla" || id == "vanilla" => {}
            None => return Err(format!("Unknown feature ids: [{id}]")),
        }
    }
    Ok(f)
}

/// `filter` (`ResourceFilterSection`): patterns for namespaces, and patterns for paths below
/// them. What fits one of each is taken away, whether they stand together or not.
pub struct Filter(Vec<[Option<Pattern>; 2]>);

impl Filter {
    pub fn read(json: &Value) -> Read<Option<Filter>> {
        let Some(section) = json.get("filter") else { return Ok(None) };
        let pattern = |e: &Value, k: &str| match e.get(k) {
            None => Ok(None),
            Some(v) => Pattern::new(v.as_str().ok_or_else(|| format!("Not a string: {v}"))?).map(Some),
        };
        let one = |e: &Value| if e.is_object() { Ok([pattern(e, "namespace")?, pattern(e, "path")?]) } else { Err(format!("Not a map: {e}")) };
        let block = section.get("block").ok_or("No key block")?.as_array().ok_or("Not a list")?;
        block.iter().map(one).collect::<Read<_>>().map(|l| Some(Filter(l)))
    }

    fn fits(&self, which: usize, text: &str) -> bool {
        self.0.iter().any(|e| e[which].as_ref().is_none_or(|p| p.find(text)))
    }

    pub fn has_namespace(&self, ns: &str) -> bool {
        self.fits(0, ns)
    }

    /// Whether it takes away files with this path, in the namespaces it is for.
    pub fn has_path(&self, path: &str) -> bool {
        self.fits(1, path)
    }

    /// Whether it takes away a file, by its path below `data/`.
    pub fn takes(&self, path: &str) -> bool {
        path.split_once('/').is_some_and(|(ns, rest)| self.has_namespace(ns) && self.has_path(rest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Like vanilla's server says of packs with these overlays (Dec 2026, 26.4.1).
    /// Vanilla's words, also where two things are wrong at once.
    #[test]
    fn versions_that_cannot_be_read() {
        let said = |v: &str| versions(&serde_json::from_str(v).unwrap()).unwrap_err();
        assert_eq!(said(r#"{"pack_format": [94, 1]}"#), "Not a number: [94,1]; Pack could not be parsed, missing format version information");
        assert_eq!(
            said(r#"{"pack_format": 15, "supported_formats": [18, 26, 41, 48]}"#),
            "Input is not a list of 2 elements; Pack declared support for versions 18 to 26 but declared main format is 15"
        );
        assert!(said(r#"{"pack_format": 48, "supported_formats": [48]}"#).starts_with("Input is not a list of 2 elements"));
    }

    #[test]
    fn overlays_go_by_major_and_minor() {
        let of = |entries: Value| overlays(&json!({"overlays": {"entries": entries}}));
        let one = |min: Value, max: Value| of(json!([{"min_format": min, "max_format": max, "directory": "o"}])).map(|l| l.len()).ok();
        assert_eq!(one(json!(129), json!(129)), Some(1));
        assert_eq!(one(json!([129, 0]), json!([129, 0])), Some(1));
        assert_eq!(one(json!([129, 1]), json!(200)), Some(0));
        assert_eq!(one(json!(100), json!([128, 2147483647])), Some(0));
        assert_eq!(one(json!([100]), json!([129])), Some(1));
        assert_eq!(one(json!(130), json!(129)), None);
        assert_eq!(one(json!(80), json!(129)), None, "the old way is missing");
        // One for old versions makes all of them say it both ways.
        let old = json!({"formats": [48, 81], "min_format": 48, "max_format": 90, "directory": "old"});
        let new = json!({"min_format": 91, "max_format": 129, "directory": "new"});
        let both = json!({"formats": {"min_inclusive": 91, "max_inclusive": 129}, "min_format": 91, "max_format": 129, "directory": "both"});
        assert_eq!(of(json!([old, both])), Ok(vec!["both".into()]));
        assert!(of(json!([old, new])).is_err() && of(json!([both])).is_err());
        assert_eq!(of(json!([{"formats": 48, "directory": "o"}, {"directory": "p"}])), Ok(vec![]));
        for bad in [json!({"formats": [1, 129], "directory": "o"}), json!({"min_format": 129, "directory": "o"}), json!({"min_format": 129, "max_format": 129}), json!({"min_format": 129, "max_format": 129, "directory": "a/b"})] {
            assert!(of(json!([bad])).is_err(), "{bad}");
        }
    }

    /// Like vanilla's server says of packs that people have (Dec 2026, 26.4.1).
    #[test]
    fn versions_a_pack_is_for() {
        let of = |pack: Value| versions(&pack).err().unwrap_or_default();
        assert_eq!(of(json!({"pack_format": 48})), "");
        assert_eq!(of(json!({"pack_format": 129, "min_format": [129, 0], "max_format": 129})), "");
        assert_eq!(of(json!({"pack_format": 94})), "Pack declares support for version newer than 81, but is missing mandatory fields min_format and max_format");
        assert_eq!(of(json!({"pack_format": 48, "supported_formats": [48, 94]})), of(json!({"pack_format": 94})));
        assert_eq!(of(json!({"pack_format": 34, "supported_formats": [18, 26]})), "Pack declared support for versions 18 to 26 but declared main format is 34");
        assert_eq!(
            of(json!({"pack_format": 48, "supported_formats": [48, 81], "min_format": 81, "max_format": 129})),
            "Pack version declaration mismatch between supported_formats (from 48) and min_format (81.0)"
        );
        assert!(of(json!({"supported_formats": [48, 81]})).ends_with(" require a pack_format field. Add \"pack_format\": 48 or require a version greater or equal to 82.0."));
        assert_eq!(of(json!({})), "Pack could not be parsed, missing format version information");
    }
}
