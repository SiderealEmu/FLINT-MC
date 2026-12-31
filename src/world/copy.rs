//! A world as a copy of another: everything saved in one dimension's folder (blocks, what is
//! in them, entities, points of interest), for one that is made of the same.

use super::dim::Dim;
use super::datafix;
use super::region::RegionStore;
use crate::nbt::{self, Tag};
use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::sync::mpsc;

/// How much may be saved in a world that is copied.
pub const LIMIT: u64 = 1 << 30;

/// What is copied.
pub const PARTS: [&str; 3] = ["region", "entities", "poi"];

/// The dimension a new one is a copy of.
pub struct Source {
    pub from: Dim,
    /// The thread that keeps the entities there copies them too, and says here when it has.
    /// None: the dimension is not open, and nobody writes there.
    pub entities: Option<mpsc::Receiver<io::Result<()>>>,
}

/// How many bytes are saved in a dimension's folder.
pub fn saved(folder: &Path) -> u64 {
    let files = PARTS.iter().flat_map(|p| std::fs::read_dir(folder.join(p)).into_iter().flatten().flatten());
    files.filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
}

/// Copy the files of a dimension nobody writes in.
pub fn files(from: &Path, to: &Path, parts: &[&str]) -> io::Result<()> {
    parts.iter().try_for_each(|p| {
        let mut s = RegionStore::new(from.join(p));
        s.regions().into_iter().try_for_each(|r| s.copy(r, &to.join(p)))
    })
}

/// The entities of a copied world are not those they were copied from: each gets a number
/// (UUID) of its own, also where another names it (its leash, its target), and what they
/// know about their dimension (a villager's bed) is about the one they are in now.
/// `number` is the one of the new world.
pub fn own_entities(folder: &Path, from: Dim, to: Dim, number: u64) -> io::Result<()> {
    let mut s = RegionStore::new(folder.join("entities"));
    let all: Vec<(i32, i32)> = s.regions().into_iter().flat_map(|(rx, rz)| s.chunks(rx, rz)).collect();
    // (What cannot be read is no better or worse here than there.)
    let read = |s: &mut RegionStore, (x, z)| {
        let mut c = s.read(x, z)?.and_then(|b| nbt::read_root(&b).ok());
        c.iter_mut().for_each(|c| datafix::folder::record(datafix::Kind::EntityChunk, c));
        Ok::<_, io::Error>(c)
    };
    let mut known = HashSet::new();
    for &at in &all {
        numbers(read(&mut s, at)?.as_ref().and_then(|c| c.list("Entities")), &mut known);
    }
    let mix = splitmix(number);
    for (x, z) in all {
        let Some(mut c) = read(&mut s, (x, z))?.filter(|c| c.list("Entities").is_some_and(|l| !l.is_empty())) else { continue };
        c.0.iter_mut().for_each(|(k, t)| renew(k, t, &known, mix, [from.key(), to.key()]));
        let mut buf = Vec::with_capacity(1024);
        nbt::write_root(&c, &mut buf);
        s.write(x, z, &buf)?;
    }
    Ok(())
}

/// The numbers of these entities and of those that ride on them.
fn numbers(list: Option<&[Tag]>, known: &mut HashSet<[i32; 4]>) {
    for e in list.into_iter().flatten().filter_map(Tag::as_compound) {
        if let Some(Tag::IntArray(u)) = e.get("UUID")
            && let Ok(u) = <[i32; 4]>::try_from(&u[..])
        {
            known.insert(u);
        }
        numbers(e.list("Passengers"), known);
    }
}

/// `t`, kept under the name `k`, as the copy has it.
fn renew(k: &str, t: &mut Tag, known: &HashSet<[i32; 4]>, mix: u64, dims: [&str; 2]) {
    match t {
        Tag::IntArray(u) => {
            if <[i32; 4]>::try_from(&u[..]).is_ok_and(|u| known.contains(&u)) {
                // (The bits that say what kind of UUID it is are in the two in the middle.)
                u[0] ^= mix as i32;
                u[3] ^= (mix >> 32) as i32;
            }
        }
        Tag::String(s) if k == "dimension" && s == dims[0] => *s = dims[1].to_string(),
        Tag::Compound(all) => all.0.iter_mut().for_each(|(k, t)| renew(k, t, known, mix, dims)),
        Tag::List(_, all) => all.iter_mut().for_each(|t| renew("", t, known, mix, dims)),
        _ => {}
    }
}

/// Numbers next to each other, far apart (SplitMix64).
fn splitmix(n: u64) -> u64 {
    let mut z = n.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::Compound;

    #[test]
    fn copied_entities_are_others() {
        let dir = std::env::temp_dir().join(format!("flint-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (a, b, player) = (vec![1, 2, 3, 4], vec![5, 6, 7, 8], vec![9, 9, 9, 9]);
        let one = |pairs: Vec<(&str, Tag)>| Compound::of(pairs.into_iter().map(|(k, t)| (k.to_string(), t)).collect());
        let home = |d: &str| Tag::Compound(one(vec![("dimension", Tag::String(d.into())), ("pos", Tag::IntArray(vec![1, 2, 3]))]));
        let rider = one(vec![("UUID", Tag::IntArray(b.clone())), ("Owner", Tag::IntArray(player.clone())), ("home", home("minecraft:overworld"))]);
        let boat = one(vec![
            ("UUID", Tag::IntArray(a.clone())),
            ("Passengers", Tag::List(10, vec![Tag::Compound(rider)])),
            ("leash", Tag::Compound(one(vec![("UUID", Tag::IntArray(b.clone()))]))),
            ("other", home("minecraft:the_nether")),
        ]);
        let chunk = one(vec![("Position", Tag::IntArray(vec![40, -3])), ("Entities", Tag::List(10, vec![Tag::Compound(boat)]))]);
        let mut buf = Vec::new();
        nbt::write_root(&chunk, &mut buf);
        let (old, new) = (dir.join("old"), dir.join("new"));
        RegionStore::new(old.join("entities")).write(40, -3, &buf).unwrap();
        RegionStore::new(old.join("region")).write(0, 0, &buf).unwrap();
        assert_eq!(saved(&old), 2 * 12_288);
        files(&old, &new, &PARTS).unwrap();
        assert_eq!(saved(&new), saved(&old));
        own_entities(&new, Dim::Overworld, Dim::End, 7).unwrap();

        let got = RegionStore::new(new.join("entities")).read(40, -3).unwrap().unwrap();
        let got = nbt::read_root(&got).unwrap();
        let boat = got.list("Entities").unwrap()[0].as_compound().unwrap();
        let rider = boat.list("Passengers").unwrap()[0].as_compound().unwrap();
        let uuid = |c: &Compound| c.get("UUID").cloned().unwrap();
        assert!(uuid(boat) != Tag::IntArray(a) && uuid(rider) != Tag::IntArray(b));
        assert_eq!(uuid(boat.compound("leash").unwrap()), uuid(rider), "whoever named it still does");
        assert_eq!(rider.get("Owner"), Some(&Tag::IntArray(player)), "a player is who they were");
        assert_eq!(
            (rider.compound("home").unwrap().str("dimension"), boat.compound("other").unwrap().str("dimension")),
            (Some("minecraft:the_end"), Some("minecraft:the_nether"))
        );
        let kept = RegionStore::new(old.join("entities")).read(40, -3).unwrap().unwrap();
        assert_eq!(kept, buf, "and nothing changes there");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
