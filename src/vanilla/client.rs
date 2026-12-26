//! Pictures out of Mojang's client jar: the skins Java clients have built in, and any other
//! texture a player profile names. The jar has 41 MB and one picture about one KB, so only
//! the jar's table of contents (3.5 MB, once) and the pictures asked for are fetched, straight
//! from Mojang, and kept in the cache next to the server jar's data. `FLINT_CLIENT_JAR` names a
//! jar to read them from instead.

use super::{Entry, VERSION, Zip, dir, get, write_atomic};
use parking_lot::Mutex;
use std::fs;
use std::path::PathBuf;

const JAR_URL: &str = "https://piston-data.mojang.com/v1/objects/c51ee711a01fe08367403248f57ab6be85b372ac/client.jar";
const JAR_SIZE: u64 = 42_629_497;
/// Where the jar's table of contents starts; it goes on to the end.
const CONTENTS_AT: u64 = 38_968_360;

const ROOT: &str = "assets/minecraft/textures/";
const INDEX: &str = "client-textures.txt";
/// More than any texture in the jar takes.
const MAX_PICTURE: u64 = 4 << 20;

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
    if let Some(jar) = std::env::var_os("FLINT_CLIENT_JAR").map(PathBuf::from) {
        let bytes = fs::read(&jar).map_err(|e| format!("cannot read FLINT_CLIENT_JAR {}: {e}", jar.display()))?;
        let zip = Zip::parse(&bytes)?;
        let name = format!("{ROOT}{id}.png");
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
    if !ask && !dir().join(INDEX).exists() {
        return Err("it is not asked again now".into());
    }
    let index = index()?;
    let Some(line) = index.lines().find(|l| l.split(' ').next() == Some(id)) else { return Ok(None) };
    if !ask {
        return Err("it is not asked again now".into());
    }
    let bytes = picture(line, range)?;
    if let Some(d) = file.parent() {
        fs::create_dir_all(d).map_err(|e| format!("cannot create {}: {e}", d.display()))?;
    }
    write_atomic(&file, &bytes)?;
    Ok(Some(bytes))
}

/// Where each texture stands in the jar, a line each: name, method, size, size unpacked, offset.
fn index() -> Result<String, String> {
    let file = dir().join(INDEX);
    if let Ok(s) = fs::read_to_string(&file) {
        return Ok(s);
    }
    log::info!("Reading what textures Minecraft {VERSION} has from Mojang (3.5 MB, once)");
    let index = index_of(&range(CONTENTS_AT, JAR_SIZE)?, CONTENTS_AT)?;
    fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    write_atomic(&file, index.as_bytes())?;
    Ok(index)
}

/// The index from the end of a jar, which starts `at` bytes into it.
fn index_of(end: &[u8], at: u64) -> Result<String, String> {
    use std::fmt::Write;
    let mut out = String::new();
    for e in Zip::parse_end(end, at)?.entries {
        if let Some(name) = e.name.strip_prefix(ROOT).and_then(|n| n.strip_suffix(".png")) {
            let _ = writeln!(out, "{name} {} {} {} {}", e.method, e.size, e.raw_size, e.offset);
        }
    }
    Ok(out)
}

/// The picture of one line of the index, cut out of the jar with `range(from, to)`.
fn picture(line: &str, range: impl Fn(u64, u64) -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
    let mut words = line.split(' ');
    let name = words.next().unwrap_or_default();
    let mut number = || words.next().and_then(|w| w.parse::<u32>().ok()).ok_or("broken index of textures");
    let (method, size, raw_size, offset) = (number()?, number()?, number()?, number()?);
    if raw_size as u64 > MAX_PICTURE || size as u64 > MAX_PICTURE {
        return Err(format!("texture {name} is too large"));
    }
    // The entry's own header may hold more than the table of contents says.
    let head = 30 + ROOT.len() + name.len() + ".png".len() + 512;
    let data = range(offset as u64, offset as u64 + head as u64 + size as u64)?;
    Zip { data: &data, entries: Vec::new() }.read(&Entry { name, method: method as u16, size, raw_size, offset: 0 })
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
        let index = index_of(&jar[table as usize..], table).unwrap();
        assert_eq!(index, format!("entity/x 0 7 7 {}\n", 30 + 7 + 4 + 4));
        let cut = |from: u64, to: u64| Ok(jar[from as usize..(to as usize).min(jar.len())].to_vec());
        assert_eq!(picture(index.trim_end(), cut).unwrap(), b"picture");
        // The whole jar reads the same way.
        let zip = Zip::parse(&jar).unwrap();
        assert_eq!(zip.read(zip.find("a.class").unwrap()).unwrap(), b"code");
        assert!(picture("entity/x 0 7", cut).is_err());
    }

    #[test]
    fn only_names_of_textures_are_looked_for() {
        for bad in ["", "../x", "entity/../../x", "/etc/passwd", "a//b", "Entity/x", "a b", "entity/.x"] {
            assert_eq!(find(bad, true), Ok(None), "{bad}");
        }
    }
}
