//! Pictures out of Mojang's client jar: the skins Java clients have built in, and any other
//! texture a player profile names; and the game's models, for the resource packs that make theirs
//! from them, and what its items and blocks look like. The jar has 41 MB and one picture about one KB, so only the jar's table of contents
//! (3.5 MB, once) and what is asked for are fetched, straight from Mojang, and kept in the cache
//! next to the server jar's data. `FLINT_CLIENT_JAR` names a jar to read them from instead.

use super::{Entry, VERSION, Zip, dir, get, write_atomic};
use parking_lot::Mutex;
use std::fs;
use std::path::PathBuf;

const JAR_URL: &str = "https://piston-data.mojang.com/v1/objects/c51ee711a01fe08367403248f57ab6be85b372ac/client.jar";
const JAR_SIZE: u64 = 42_629_497;
/// Where the jar's table of contents starts; it goes on to the end.
const CONTENTS_AT: u64 = 38_968_360;

/// Files of one kind: where they lie in the jar, how their names end, the file that lists them in the cache, and the one there
/// that has them all, a line each with its name and what is in it (for those that are not fetched one by one).
struct Kind {
    root: &'static str,
    end: &'static str,
    index: &'static str,
    all: &'static str,
}

const TEXTURES: Kind = Kind { root: "assets/minecraft/textures/", end: ".png", index: "client-textures.txt", all: "" };
const MODELS: Kind = Kind { root: "assets/minecraft/models/", end: ".json", index: "client-models.txt", all: "client-models.jsonl" };
const ITEMS: Kind = Kind { root: "assets/minecraft/items/", end: ".json", index: "client-items.txt", all: "client-items.jsonl" };
const BLOCKS: Kind = Kind { root: "assets/minecraft/blockstates/", end: ".json", index: "client-blocks.txt", all: "client-blocks.jsonl" };
/// More than any texture or model in the jar takes.
const MAX_SIZE: u64 = 4 << 20;
/// Files that lie no further apart than this are fetched in one go, with what is between them.
const GAP: u64 = 64 << 10;

fn own_jar() -> Option<Result<Vec<u8>, String>> {
    let jar = std::env::var_os("FLINT_CLIENT_JAR").map(PathBuf::from)?;
    Some(fs::read(&jar).map_err(|e| format!("cannot read FLINT_CLIENT_JAR {}: {e}", jar.display())))
}

/// The PNG behind a texture id without its namespace (`entity/player/wide/alex`). Blocks: the
/// first call for a picture goes to the network.
pub fn texture(id: &str) -> Result<Vec<u8>, String> {
    find(id, true)?.ok_or_else(|| format!("Minecraft {VERSION} has no texture {id}"))
}

/// The same; none if the game has no such texture, and an error only if it could not be found out. Without `ask` nothing
/// goes to the network.
pub fn find(id: &str, ask: bool) -> Result<Option<Vec<u8>>, String> {
    let fine = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'/' | b'_' | b'-' | b'.');
    if id.is_empty() || id.len() > 200 || !id.bytes().all(fine) || id.split('/').any(|p| p.is_empty() || p.starts_with('.')) {
        return Ok(None);
    }
    if let Some(jar) = own_jar() {
        let bytes = jar?;
        let zip = Zip::parse(&bytes)?;
        let name = format!("{}{id}{}", TEXTURES.root, TEXTURES.end);
        return zip.find(&name).map(|e| zip.read(e)).transpose();
    }
    let file = dir().join("textures").join(format!("{id}.png"));
    if let Ok(bytes) = fs::read(&file) {
        return Ok(Some(bytes));
    }
    // One at a time: many may ask for the same picture (or for the first one) at once.
    static LOCK: Mutex<()> = Mutex::new(());
    let _one = LOCK.lock();
    if let Ok(bytes) = fs::read(&file) {
        return Ok(Some(bytes));
    }
    if !ask && !dir().join(TEXTURES.index).exists() {
        return Err("it is not asked again now".into());
    }
    let index = index(&TEXTURES)?;
    let Some(line) = index.lines().find(|l| l.split(' ').next() == Some(id)) else { return Ok(None) };
    if !ask {
        return Err("it is not asked again now".into());
    }
    let bytes = Line::read(line)?.fetch(&TEXTURES, range)?;
    if let Some(d) = file.parent() {
        fs::create_dir_all(d).map_err(|e| format!("cannot create {}: {e}", d.display()))?;
    }
    write_atomic(&file, &bytes)?;
    Ok(Some(bytes))
}

/// All of the game's own models: what each is called (`block/anvil`) and its JSON. Blocks: the first call goes to the network,
/// for all of them at once (0.9 MB), since they lie side by side in the jar.
pub fn models() -> Result<Vec<(String, String)>, String> {
    MODELS.all()
}

/// The same of what says how its items look: by the item's name (`anvil`), which model that is.
pub fn items() -> Result<Vec<(String, String)>, String> {
    ITEMS.all()
}

/// And of what says how its blocks look: by the block's name (`note_block`), which models each of its states has.
pub fn blocks() -> Result<Vec<(String, String)>, String> {
    BLOCKS.all()
}

impl Kind {
    fn all(&self) -> Result<Vec<(String, String)>, String> {
        if let Some(jar) = own_jar() {
            let bytes = jar?;
            let zip = Zip::parse(&bytes)?;
            let named = zip.entries.iter().filter_map(|e| Some((self.name(e.name)?, e)));
            return named.map(|(name, e)| Ok((name.to_string(), String::from_utf8_lossy(&zip.read(e)?).into_owned()))).collect();
        }
        static LOCK: Mutex<()> = Mutex::new(());
        let _one = LOCK.lock();
        let file = dir().join(self.all);
        if let Ok(all) = fs::read_to_string(&file) {
            return Ok(all.lines().filter_map(|l| l.split_once(' ')).map(|(name, json)| (name.to_string(), json.to_string())).collect());
        }
        let all = fetch_all(&index(self)?, self, range)?;
        let on_a_line = |(name, bytes): (String, Vec<u8>)| {
            let json: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| format!("{}{name}: {e}", self.root))?;
            Ok((name, json.to_string()))
        };
        let all: Vec<(String, String)> = all.into_iter().map(on_a_line).collect::<Result<_, String>>()?;
        write_atomic(&file, all.iter().map(|(name, json)| format!("{name} {json}\n")).collect::<String>().as_bytes())?;
        Ok(all)
    }

    /// What a file of this kind is called, by its path in the jar.
    fn name<'a>(&self, path: &'a str) -> Option<&'a str> {
        path.strip_prefix(self.root)?.strip_suffix(self.end)
    }
}

/// Where each file of a kind stands in the jar, a line each: name, method, size, size unpacked, offset.
fn index(of: &Kind) -> Result<String, String> {
    let read = |kind: &Kind| fs::read_to_string(dir().join(kind.index));
    if let Ok(s) = read(of) {
        return Ok(s);
    }
    log::info!("Reading what pictures and models Minecraft {VERSION} has from Mojang (3.5 MB, once)");
    let end = range(CONTENTS_AT, JAR_SIZE)?;
    fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    for kind in [&TEXTURES, &MODELS, &ITEMS, &BLOCKS] {
        write_atomic(&dir().join(kind.index), index_of(&end, CONTENTS_AT, kind)?.as_bytes())?;
    }
    read(of).map_err(|e| e.to_string())
}

/// The index from the end of a jar, which starts `at` bytes into it.
fn index_of(end: &[u8], at: u64, kind: &Kind) -> Result<String, String> {
    use std::fmt::Write;
    let mut out = String::new();
    for e in Zip::parse_end(end, at)?.entries {
        if let Some(name) = kind.name(e.name) {
            let _ = writeln!(out, "{name} {} {} {} {}", e.method, e.size, e.raw_size, e.offset);
        }
    }
    Ok(out)
}

/// One line of an index.
struct Line<'a>(Entry<'a>);

impl<'a> Line<'a> {
    fn read(line: &'a str) -> Result<Line<'a>, String> {
        let mut words = line.split(' ');
        let name = words.next().unwrap_or_default();
        let mut number = || words.next().and_then(|w| w.parse::<u32>().ok()).ok_or("broken index of Minecraft's client jar");
        let (method, size, raw_size, offset) = (number()?, number()?, number()?, number()?);
        if raw_size as u64 > MAX_SIZE || size as u64 > MAX_SIZE {
            return Err(format!("{name} of Minecraft's client jar is too large"));
        }
        Ok(Line(Entry { name, method: method as u16, size, raw_size, offset }))
    }

    /// Where it ends at the latest: its own header may hold more than the table of contents says.
    fn end(&self, kind: &Kind) -> u64 {
        let head = 30 + kind.root.len() + self.0.name.len() + kind.end.len() + 512;
        self.0.offset as u64 + head as u64 + self.0.size as u64
    }

    /// What is in it, cut out of the jar with `range(from, to)`.
    fn fetch(&self, kind: &Kind, range: impl Fn(u64, u64) -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
        let from = self.0.offset as u64;
        self.cut(&range(from, self.end(kind))?, from)
    }

    /// The same out of a piece of the jar that starts at `from`.
    fn cut(&self, data: &[u8], from: u64) -> Result<Vec<u8>, String> {
        let Entry { name, method, size, raw_size, offset } = self.0;
        Zip { data, entries: Vec::new() }.read(&Entry { name, method, size, raw_size, offset: (offset as u64 - from) as u32 })
    }
}

/// Every file of an index, in as few pieces as they lie in.
fn fetch_all(index: &str, kind: &Kind, range: impl Fn(u64, u64) -> Result<Vec<u8>, String>) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut lines = index.lines().map(Line::read).collect::<Result<Vec<_>, _>>()?;
    lines.sort_by_key(|l| l.0.offset);
    let mut out = Vec::with_capacity(lines.len());
    for side_by_side in lines.chunk_by(|a, b| (b.0.offset as u64) < a.end(kind) + GAP) {
        let from = side_by_side[0].0.offset as u64;
        let data = range(from, side_by_side.iter().map(|l| l.end(kind)).max().unwrap_or(from))?;
        for line in side_by_side {
            out.push((line.0.name.to_string(), line.cut(&data, from)?));
        }
    }
    Ok(out)
}

/// The jar's bytes from `from` up to `to`.
fn range(from: u64, to: u64) -> Result<Vec<u8>, String> {
    let to = to.min(JAR_SIZE);
    let fail = |e: String| format!("cannot read Minecraft's client jar: {e}");
    let mut resp = get(JAR_URL, 60).header("Range", format!("bytes={from}-{}", to - 1)).call().map_err(|e| fail(e.to_string()))?;
    // A proxy on the way may answer with the whole file.
    let whole = resp.status().as_u16() == 200;
    let mut bytes = resp.body_mut().with_config().limit(JAR_SIZE + 1).read_to_vec().map_err(|e| fail(e.to_string()))?;
    if whole {
        bytes = bytes.get(from as usize..to as usize).unwrap_or_default().to_vec();
    }
    if bytes.len() as u64 != to - from {
        return Err(fail(format!("{} bytes came instead of {}", bytes.len(), to - from)));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A jar with stored files, as small as they come.
    fn jar(files: &[(&str, &[u8])]) -> (Vec<u8>, u64) {
        let (mut out, mut table) = (Vec::new(), Vec::new());
        for (name, data) in files {
            let at = out.len() as u32;
            let sizes: Vec<u8> = [0, data.len() as u32, data.len() as u32].iter().flat_map(|v| v.to_le_bytes()).collect();
            out.extend([0x50, 0x4b, 3, 4, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend(&sizes);
            out.extend((name.len() as u16).to_le_bytes());
            // Something extra that the table does not know of.
            out.extend(4u16.to_le_bytes());
            out.extend(name.as_bytes());
            out.extend([9; 4]);
            out.extend(*data);
            table.extend([0x50, 0x4b, 1, 2, 10, 0, 10, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            table.extend(&sizes);
            table.extend((name.len() as u16).to_le_bytes());
            table.extend([0; 12]);
            table.extend(at.to_le_bytes());
            table.extend(name.as_bytes());
        }
        let start = out.len() as u32;
        out.extend(&table);
        out.extend([0x50, 0x4b, 5, 6, 0, 0, 0, 0]);
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((table.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0, 0]);
        (out, start as u64)
    }

    #[test]
    fn pictures_are_cut_out_of_the_jar() {
        let (jar, table) = jar(&[("a.class", b"code"), ("assets/minecraft/textures/entity/x.png", b"picture"), ("assets/minecraft/lang/en_us.json", b"{}")]);
        let index = index_of(&jar[table as usize..], table, &TEXTURES).unwrap();
        assert_eq!(index, format!("entity/x 0 7 7 {}\n", 30 + 7 + 4 + 4));
        let cut = |from: u64, to: u64| Ok(jar[from as usize..(to as usize).min(jar.len())].to_vec());
        assert_eq!(Line::read(index.trim_end()).unwrap().fetch(&TEXTURES, cut).unwrap(), b"picture");
        // The whole jar reads the same way.
        let zip = Zip::parse(&jar).unwrap();
        assert_eq!(zip.read(zip.find("a.class").unwrap()).unwrap(), b"code");
        assert!(Line::read("entity/x 0 7").is_err());
    }

    #[test]
    fn models_come_in_as_few_pieces_as_they_lie_in() {
        let far = vec![0; GAP as usize + 1000];
        let [a, b, c] = ["item/a", "block/b", "block/c"].map(|name| format!("{}{name}.json", MODELS.root));
        let (jar, table) = jar(&[("x.class", b"code"), (&a, b"{\"a\":1}"), ("y.bin", &far), (&b, b"{}"), ("z.class", b"code"), (&c, b"[2]")]);
        let index = index_of(&jar[table as usize..], table, &MODELS).unwrap();
        let asked = std::cell::Cell::new(0);
        let cut = |from: u64, to: u64| {
            asked.set(asked.get() + 1);
            Ok(jar[from as usize..(to as usize).min(jar.len())].to_vec())
        };
        let have = fetch_all(&index, &MODELS, cut).unwrap();
        let have: Vec<(&str, &[u8])> = have.iter().map(|(name, bytes)| (name.as_str(), bytes.as_slice())).collect();
        assert_eq!(have, [("item/a", &b"{\"a\":1}"[..]), ("block/b", b"{}"), ("block/c", b"[2]")]);
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn only_names_of_textures_are_looked_for() {
        for bad in ["", "../x", "entity/../../x", "/etc/passwd", "a//b", "Entity/x", "a b", "entity/.x"] {
            assert_eq!(find(bad, true), Ok(None), "{bad}");
        }
    }
}
