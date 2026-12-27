//! Packs for Java's game as plugins: a data pack, a resource pack or both in one `.zip` in the plugins folder, as it was
//! downloaded, or the folder that it was unpacked to. Here its files are found, and `java_pack` reads them.

use super::java_pack;
use super::watch;
use crate::game::plugin_packs::Look;
use crate::game::sim::ZipFile;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The most there can be in a pack, and in one of its files.
const MOST_FILES: usize = 65_536;
const MOST: usize = 1 << 30;
const MOST_IN_ONE: usize = 64 << 20;

/// How many folders deep one that is not packed is looked through.
const DEEPEST: u32 = 12;

fn is_zip(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".zip")
}

/// Whether something in the plugins folder is a pack, by its name.
pub fn is_one(file: &Path) -> bool {
    file.file_name().is_some_and(|n| is_zip(&n.to_string_lossy()))
}

/// The files of a pack, by their paths in it.
#[derive(Default)]
pub struct Pack {
    files: BTreeMap<String, Place>,
    zips: Vec<ZipFile>,
}

enum Place {
    Disk(PathBuf),
    /// In which of the zip files, and where there.
    Zip(usize, usize),
}

impl Pack {
    /// The pack in this file, or in the folder of that name.
    pub fn open(file: &Path) -> Result<Pack, String> {
        let mut pack = Pack::default();
        if file.is_dir() {
            pack.add_folder(file, "", DEEPEST)?;
        } else {
            let zip = std::fs::read(file).map_err(|e| format!("cannot be read: {e}"))?;
            pack.add_zip(zip, "", &mut 0)?;
        }
        let there = |name: &str| pack.files.keys().any(|f| f.rsplit('/').next() == Some(name));
        match there(java_pack::META) {
            true => Ok(pack),
            false if there("manifest.json") => Err(
                "this is an add-on or a pack for Bedrock's game, and Flint runs none of those: only plugins that are made for it, and packs for Java's game"
                    .into(),
            ),
            false => Err(format!("this is no plugin: there is no {}, as packs for Java's game have, in it", java_pack::META)),
        }
    }

    fn add(&mut self, name: String, place: Place) -> Result<(), String> {
        self.files.insert(name, place);
        if self.files.len() > MOST_FILES { Err(format!("it has more than {MOST_FILES} files")) } else { Ok(()) }
    }

    fn add_folder(&mut self, folder: &Path, within: &str, levels: u32) -> Result<(), String> {
        for file in std::fs::read_dir(folder).map_err(|e| format!("{} cannot be read: {e}", folder.display()))?.flatten() {
            let (path, name) = (file.path(), format!("{within}{}", file.file_name().to_string_lossy()));
            match path.is_dir() {
                true if levels > 0 => self.add_folder(&path, &format!("{name}/"), levels - 1)?,
                true => {}
                false => self.add(name, Place::Disk(path))?,
            }
        }
        Ok(())
    }

    /// `unpacked`: how much there is in it so far.
    fn add_zip(&mut self, zip: Vec<u8>, within: &str, unpacked: &mut usize) -> Result<(), String> {
        let zip = ZipFile::new(zip).map_err(|e| format!("it is damaged: {e}"))?;
        let at = self.zips.len();
        let mut packed = Vec::new();
        for (n, (name, size)) in zip.files().enumerate() {
            *unpacked = unpacked.saturating_add(size);
            if *unpacked > MOST {
                return Err(format!("there is more than {} MB in it", MOST >> 20));
            }
            // (Some programs of Windows write the paths its way.)
            let name = name.replace('\\', "/");
            if name.ends_with('/') || name.starts_with("__MACOSX/") {
                continue;
            }
            // (Some hold the data pack and the resource pack as files of their own.)
            if within.is_empty() && is_zip(&name) {
                packed.push((n, name));
            } else {
                self.add(format!("{within}{name}"), Place::Zip(at, n))?;
            }
        }
        self.zips.push(zip);
        for (n, name) in packed {
            let inner = self.zips[at].read_up_to(n, MOST_IN_ONE).ok_or_else(|| format!("{name} in it is damaged"))?;
            self.add_zip(inner, &format!("{name}/"), unpacked)?;
        }
        Ok(())
    }

    pub fn names(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        let damaged = || format!("{name} is damaged or too large");
        match self.files.get(name).ok_or_else(|| format!("there is no {name}"))? {
            Place::Zip(zip, n) => self.zips[*zip].read_up_to(*n, MOST_IN_ONE).ok_or_else(damaged),
            Place::Disk(path) if path.metadata().is_ok_and(|m| m.len() > MOST_IN_ONE as u64) => Err(damaged()),
            Place::Disk(path) => std::fs::read(path).map_err(|e| format!("{name} cannot be read: {e}")),
        }
    }

    /// The id of the plugin that the pack in this file is: the file's name without what says which version it is, or what its
    /// owner put before a `=` in it (`gems=Cool Pack.zip`).
    pub fn id(file: &Path) -> Result<String, String> {
        let stem = file.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some((id, _)) = stem.split_once('=') {
            let id = id.trim();
            return super::valid_name(id)
                .then(|| id.to_string())
                .ok_or_else(|| format!("\"{id}\" before the = in its name can be no plugin's id: lowercase letters, digits, - and _"));
        }
        let id = as_id(&super::updates::pack_name(&stem));
        super::valid_name(&id).then_some(id).ok_or_else(|| "its name can be no plugin's id: put one and a = before it, as in gems=pack.zip".into())
    }
}

/// The files of a pack that is a folder.
pub fn files_of(folder: &Path) -> Vec<PathBuf> {
    let mut pack = Pack::default();
    let _ = pack.add_folder(folder, "", DEEPEST);
    pack.files.into_values().filter_map(|place| if let Place::Disk(path) = place { Some(path) } else { None }).collect()
}

/// How its files look now: the one it is, or all that are in its folder.
pub fn look(file: &Path) -> Look {
    watch::looks(if file.is_dir() { files_of(file) } else { vec![file.into()] })
}

/// The data pack in this file, read for nothing but itself.
pub fn data_pack(file: &Path) -> Result<java_pack::Rest, String> {
    let pack = Pack::open(file)?;
    java_pack::for_server(&pack.names(), &|name| pack.read(name))
        .ok_or_else(|| format!("there is no data pack in it ({} and data/) that can be read", java_pack::META))
}

/// The name of a pack as a plugin's id can be. (It is all there is to tell it from the pack beside it, `...-resources`.)
pub fn as_id(name: &str) -> String {
    let plain: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let words: Vec<&str> = plain.split('_').filter(|w| !w.is_empty()).collect();
    words.join("_").chars().take(64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = super::super::zip::Zip::new();
        files.iter().for_each(|(name, data)| out.file(name, data));
        out.finish()
    }

    #[test]
    fn a_pack_is_read_packed_twice_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("flint-tests-pack-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("open.zip/data")).unwrap();
        let inner = zip(&[("pack.mcmeta", b"{}"), ("data/a/recipe/b.json", b"{}")]);
        let packed = dir.join("Cool Pack v1.2.zip");
        std::fs::write(&packed, zip(&[("data.zip", &inner), ("rp/pack.mcmeta", b"{}"), ("rp\\a.txt", b"a")])).unwrap();
        let pack = Pack::open(&packed).unwrap();
        assert_eq!(pack.names(), ["data.zip/data/a/recipe/b.json", "data.zip/pack.mcmeta", "rp/a.txt", "rp/pack.mcmeta"]);
        assert_eq!((pack.read("rp/a.txt"), pack.read("rp/b.txt")), (Ok(b"a".to_vec()), Err("there is no rp/b.txt".into())));
        assert_eq!(Pack::id(&packed), Ok("cool_pack".into()));
        assert_eq!(Pack::id(&dir.join("mine=Cool Pack.zip")), Ok("mine".into()));
        assert!(Pack::id(&dir.join("My Own=Cool Pack.zip")).unwrap_err().contains("\"My Own\""));
        std::fs::write(dir.join("open.zip/pack.mcmeta"), "{}").unwrap();
        std::fs::write(dir.join("open.zip/data/x.json"), "nothing").unwrap();
        assert_eq!(Pack::open(&dir.join("open.zip")).unwrap().names(), ["data/x.json", "pack.mcmeta"]);
        let wrong = |file: &[u8]| {
            std::fs::write(&packed, file).unwrap();
            Pack::open(&packed).err().unwrap()
        };
        assert!(wrong(&zip(&[("a.txt", b"")])).contains("pack.mcmeta"));
        assert!(wrong(b"no zip").contains("damaged"));
        assert!(wrong(&zip(&[("bp/manifest.json", b"{}")])).contains("Flint runs none of those"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
