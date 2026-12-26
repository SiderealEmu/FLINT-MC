//! Single files of Mojang's that a look needs besides the client jar's pictures: definitions
//! of Bedrock's own resource pack, which Mojang publishes for people who make packs
//! (<https://github.com/Mojang/bedrock-samples>), and sounds of the Java game. Fetched from
//! Mojang the first time and kept in the cache; `FLINT_BEDROCK_SAMPLES` names a folder with
//! Mojang's samples to read the definitions from instead.

use super::{dir, get, write_atomic};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The samples of Bedrock 1.26.70 (their tag v1.26.70.3).
const SAMPLES_URL: &str = "https://raw.githubusercontent.com/Mojang/bedrock-samples/8f675ac1018d3c170a8cc1027421275c7867ad2b/";
const SOUNDS_URL: &str = "https://resources.download.minecraft.net/";
/// More than any file asked for here takes. (The list of sounds is a little more than 1 MB.)
const MAX: u64 = 4 << 20;

/// A definition by its path in the samples (`resource_pack/entity/arrow.entity.json`),
/// without the comments Mojang's files may have. Blocks: the first time it comes from the
/// network.
pub fn sample(path: &str) -> Result<serde_json::Value, String> {
    let read = |text: Vec<u8>| serde_json::from_str(&without_comments(&String::from_utf8_lossy(&text))).map_err(|e| format!("Mojang's {path} is not understood: {e}"));
    if let Some(own) = std::env::var_os("FLINT_BEDROCK_SAMPLES").map(PathBuf::from) {
        return read(fs::read(own.join(path)).map_err(|e| format!("cannot read {path} in FLINT_BEDROCK_SAMPLES: {e}"))?);
    }
    let file = dir().join("bedrock-samples").join(path);
    if let Some(v) = fs::read(&file).ok().and_then(|t| read(t).ok()) {
        return Ok(v);
    }
    let text = fetch(&format!("{SAMPLES_URL}{path}"))?;
    let v = read(text.clone())?;
    keep(&file, &text)?;
    Ok(v)
}

/// A picture (PNG) by its path in the samples (`resource_pack/textures/ui/purpleBorder.png`).
/// Blocks as `sample` does.
pub fn picture(path: &str) -> Result<Vec<u8>, String> {
    let right = |b: &Vec<u8>| b.starts_with(b"\x89PNG\r\n\x1a\n");
    if let Some(own) = std::env::var_os("FLINT_BEDROCK_SAMPLES").map(PathBuf::from) {
        return fs::read(own.join(path)).map_err(|e| format!("cannot read {path} in FLINT_BEDROCK_SAMPLES: {e}"));
    }
    let file = dir().join("bedrock-samples").join(path);
    if let Some(b) = fs::read(&file).ok().filter(right) {
        return Ok(b);
    }
    let bytes = fetch(&format!("{SAMPLES_URL}{path}"))?;
    if !right(&bytes) {
        return Err(format!("Mojang's {path} did not arrive as a picture"));
    }
    keep(&file, &bytes)?;
    Ok(bytes)
}

/// Any file by its path in the samples, or `None` if they have none like it, which is kept in mind too (as an empty file).
/// `ask`: Mojang may be asked for it.
pub fn file(path: &str, ask: bool) -> Result<Option<Vec<u8>>, String> {
    if let Some(own) = std::env::var_os("FLINT_BEDROCK_SAMPLES").map(PathBuf::from) {
        return Ok(fs::read(own.join(path)).ok());
    }
    let kept = dir().join("bedrock-samples").join(path);
    if let Ok(b) = fs::read(&kept) {
        return Ok(Some(b).filter(|b| !b.is_empty()));
    }
    if !ask {
        return Ok(None);
    }
    let url = format!("{SAMPLES_URL}{path}");
    let bytes = match tried(&url) {
        Ok(b) => b,
        Err(ureq::Error::StatusCode(404)) => Vec::new(),
        Err(e) => return Err(format!("cannot fetch {url}: {e}")),
    };
    keep(&kept, &bytes)?;
    Ok(Some(bytes).filter(|b| !b.is_empty()))
}

/// A sound of the Java game by its name and the SHA-1 it goes by at Mojang.
pub fn sound(name: &str, sha1: &str) -> Result<Vec<u8>, String> {
    let right = |b: &Vec<u8>| super::sha1_of(b) == sha1;
    let file = dir().join("sounds").join(format!("{name}.ogg"));
    if let Some(b) = fs::read(&file).ok().filter(right) {
        return Ok(b);
    }
    let bytes = fetch(&format!("{SOUNDS_URL}{}/{sha1}", &sha1[..2]))?;
    if !right(&bytes) {
        return Err(format!("the sound {name} did not arrive whole"));
    }
    keep(&file, &bytes)?;
    Ok(bytes)
}

fn keep(file: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(d) = file.parent() {
        fs::create_dir_all(d).map_err(|e| format!("cannot create {}: {e}", d.display()))?;
    }
    write_atomic(file, bytes)
}

fn once(url: &str) -> Result<Vec<u8>, ureq::Error> {
    let mut resp = get(url, 20).call()?;
    resp.body_mut().with_config().limit(MAX).read_to_vec()
}

/// One request in a few hundred goes wrong by chance, and what is not there now is missing
/// until the next start: so a failed one is made again, but not for each of the files when
/// there is no network at all.
fn tried(url: &str) -> Result<Vec<u8>, ureq::Error> {
    static MORE_TRIES: AtomicU32 = AtomicU32::new(6);
    let mut got = once(url);
    for wait in [1, 3] {
        // (A refusal stays one: the file is not there. And without a network there is nothing to wait for.)
        let stays = matches!(got, Ok(_) | Err(ureq::Error::StatusCode(400..=428) | ureq::Error::HostNotFound));
        if stays || MORE_TRIES.fetch_update(Relaxed, Relaxed, |n| n.checked_sub(1)).is_err() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(wait));
        got = once(url);
    }
    got
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    tried(url).map_err(|e| format!("cannot fetch {url}: {e}"))
}

/// JSON without its `//` and `/* */` comments.
pub fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut quoted = false;
    while let Some(c) = rest.next() {
        match (quoted, c, rest.peek()) {
            (true, '\\', Some(_)) => {
                out.push(c);
                out.extend(rest.next());
                continue;
            }
            (_, '"', _) => quoted = !quoted,
            (false, '/', Some('/')) => {
                while rest.peek().is_some_and(|c| *c != '\n') {
                    rest.next();
                }
                continue;
            }
            (false, '/', Some('*')) => {
                rest.next();
                let mut last = ' ';
                for c in rest.by_ref() {
                    if (last, c) == ('*', '/') {
                        break;
                    }
                    last = c;
                }
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_go_and_texts_stay() {
        let v: serde_json::Value = serde_json::from_str(&without_comments("\u{feff}// first\n{ \"a\": \"http://x \\\" // no\", /* one\n two */ \"b\": 1 } // end")).unwrap();
        assert_eq!(v, serde_json::json!({ "a": "http://x \" // no", "b": 1 }));
    }
}
