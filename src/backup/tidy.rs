//! Letting old backups go. Which ones is a matter of the settings; what only they needed goes
//! with them. A data file most of which nobody needs any more is written anew without that.

use super::Settings;
use super::store::{Body, Head, Place, Ptr, Reader, Why, Writer};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

/// Of the backups made before a restore, so many stay.
const BEFORE_RESTORES: usize = 3;

/// Which backups go. The newest never does.
fn old(all: &[Head], s: &Settings) -> Vec<u32> {
    let newest_first = |why: Why| all.iter().rev().filter(move |h| h.why == why);
    let mut stay: HashSet<u32> = newest_first(Why::Timer).take(s.keep_last.max(1)).map(|h| h.number).collect();
    stay.extend(newest_first(Why::Restore).take(BEFORE_RESTORES).map(|h| h.number));
    // The newest of each day and of each week.
    for (secs, keep) in [(86_400, s.keep_days), (7 * 86_400, s.keep_weeks)] {
        let mut seen = BTreeSet::new();
        for h in newest_first(Why::Timer) {
            if seen.len() >= keep && !seen.contains(&(h.at / secs)) {
                break;
            }
            if seen.insert(h.at / secs) {
                stay.insert(h.number);
            }
        }
    }
    let newest = all.last().map(|h| h.number);
    all.iter().filter(|h| h.why != Why::Asked && !stay.contains(&h.number) && Some(h.number) != newest).map(|h| h.number).collect()
}

/// Delete the backups that are due to go.
pub fn tidy(place: &Place, s: &Settings, stop: &AtomicBool) -> io::Result<()> {
    let gone = old(&Place::list(&place.dir), s);
    if gone.is_empty() {
        return Ok(());
    }
    gone.iter().try_for_each(|n| place.remove(*n))?;
    log::info!("Deleted {} old backup(s)", gone.len());
    sweep(place, stop)
}

/// Free the room nobody needs any more.
pub fn sweep(place: &Place, stop: &AtomicBool) -> io::Result<()> {
    let files = Place::data_files(&place.dir);
    let mut all: Vec<(Head, Body)> = Vec::new();
    for h in Place::list(&place.dir) {
        // (Who cannot be read may need any of the files: nothing is deleted then.)
        all.push(Place::read(&place.dir, h.number)?);
    }
    if std::fs::read_dir(&place.dir)?.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "backup")).count() != all.len() {
        return Err(super::store::bad("some of the backups cannot be read"));
    }
    let needed: BTreeSet<u32> = all.iter().flat_map(|(_, b)| b.uses.keys().copied()).collect();
    for n in files.keys().filter(|n| !needed.contains(n)) {
        place.delete_data(*n)?;
    }
    // Of the others, those that no single backup needs half of may be worth a closer look.
    let half = |n: u32, bytes: u64| bytes * 2 < files.get(&n).copied().unwrap_or(0);
    let maybe: BTreeSet<u32> = needed.into_iter().filter(|&n| half(n, all.iter().map(|(_, b)| b.uses.get(&n).copied().unwrap_or(0)).max().unwrap_or(0))).collect();
    if maybe.is_empty() {
        return Ok(());
    }
    let mut old = Reader::new(&place.dir);
    let mut live: BTreeMap<u32, u64> = BTreeMap::new();
    each_region(&all, &mut |tables| {
        let mut seen = HashSet::new();
        for t in tables {
            let mut one = |p: Ptr| {
                if maybe.contains(&p.file) && seen.insert(p) {
                    *live.entry(p.file).or_default() += p.len as u64 + 8;
                }
            };
            one(*t);
            old.table(*t)?.values().for_each(|c| one(c.at));
        }
        go_on(stop)
    })?;
    let parts: HashSet<Ptr> = all.iter().flat_map(|(_, b)| b.files.iter().flat_map(|e| e.parts.iter().copied())).collect();
    for p in parts.iter().filter(|p| maybe.contains(&p.file)) {
        *live.entry(p.file).or_default() += p.len as u64 + 8;
    }
    let thin: BTreeSet<u32> = maybe.into_iter().filter(|n| half(*n, live.get(n).copied().unwrap_or(0))).collect();
    if !thin.is_empty() {
        gather(place, all, &thin, &mut old, stop)?;
        drop(old);
        thin.iter().try_for_each(|n| place.delete_data(*n))?;
    }
    Ok(())
}

fn go_on(stop: &AtomicBool) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) { Err(io::Error::new(io::ErrorKind::Interrupted, "it was called off")) } else { Ok(()) }
}

/// `f` with the different tables all backups have of a region, one region after the other.
fn each_region(all: &[(Head, Body)], f: &mut dyn FnMut(&BTreeSet<Ptr>) -> io::Result<()>) -> io::Result<()> {
    let mut regions: BTreeMap<(&str, i32, i32), BTreeSet<Ptr>> = BTreeMap::new();
    for (_, b) in all {
        for r in &b.regions {
            regions.entry((b.dirs.get(r.dir as usize).map_or("", |d| d), r.x, r.z)).or_default().insert(r.table);
        }
    }
    regions.values().try_for_each(f)
}

/// Copy what is still needed of these data files into a new one. The old ones are there until
/// every backup's own file says where it is now.
fn gather(place: &Place, mut all: Vec<(Head, Body)>, thin: &BTreeSet<u32>, old: &mut Reader, stop: &AtomicBool) -> io::Result<()> {
    let mut out = place.begin()?;
    let mut tables: HashMap<Ptr, (Ptr, BTreeMap<u32, i64>)> = HashMap::new();
    each_region(&all, &mut |of| {
        // (The chunks of a region are only in tables of the same.)
        let mut moved: HashMap<Ptr, Ptr> = HashMap::new();
        for &t in of {
            let mut table = old.table(t)?;
            let mut shift: BTreeMap<u32, i64> = BTreeMap::new();
            for c in table.values_mut().filter(|c| thin.contains(&c.at.file)) {
                let to = move_to(&mut moved, c.at, &mut out, old)?;
                *shift.entry(c.at.file).or_default() -= c.at.len as i64 + 8;
                *shift.entry(to.file).or_default() += to.len as i64 + 8;
                c.at = to;
            }
            if !shift.is_empty() || thin.contains(&t.file) {
                let to = out.table(&table)?;
                *shift.entry(t.file).or_default() -= t.len as i64 + 8;
                *shift.entry(to.file).or_default() += to.len as i64 + 8;
                tables.insert(t, (to, shift));
            }
        }
        go_on(stop)
    })?;
    let mut parts: HashMap<Ptr, Ptr> = HashMap::new();
    let mut changed = Vec::new();
    for (i, (_, b)) in all.iter_mut().enumerate() {
        let mut shift: BTreeMap<u32, i64> = BTreeMap::new();
        for r in &mut b.regions {
            if let Some((to, by)) = tables.get(&r.table) {
                r.table = *to;
                by.iter().for_each(|(n, by)| *shift.entry(*n).or_default() += by);
            }
        }
        for p in b.files.iter_mut().flat_map(|e| &mut e.parts).filter(|p| thin.contains(&p.file)) {
            let to = move_to(&mut parts, *p, &mut out, old)?;
            *shift.entry(p.file).or_default() -= p.len as i64 + 8;
            *shift.entry(to.file).or_default() += to.len as i64 + 8;
            *p = to;
        }
        if !shift.is_empty() {
            for (n, by) in shift {
                let u = b.uses.entry(n).or_default();
                *u = u.saturating_add_signed(by);
            }
            b.uses.retain(|n, u| *u > 0 && !thin.contains(n));
            changed.push(i);
        }
    }
    out.finish()?;
    changed.into_iter().try_for_each(|i| place.write(&all[i].0, &all[i].1))
}

fn move_to(moved: &mut HashMap<Ptr, Ptr>, p: Ptr, out: &mut Writer, old: &mut Reader) -> io::Result<Ptr> {
    if let Some(to) = moved.get(&p) {
        return Ok(*to);
    }
    let to = out.copy(old, p)?;
    moved.insert(p, to);
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(number: u32, at: u64, why: Why) -> Head {
        Head { format: 1, number, name: None, at, why, by: None, flint: String::new(), data_version: 0, world: String::new(), bytes: 0, new_bytes: 0, chunks: 0, new_chunks: 0, files: 0, broken: 0 }
    }

    #[test]
    fn what_stays() {
        // Every hour for 60 days, one asked for on the first day, four before restores.
        let mut all: Vec<Head> = (0..60 * 24).map(|h| head(h + 10, h as u64 * 3600, Why::Timer)).collect();
        all.insert(0, head(1, 0, Why::Asked));
        (2..6).for_each(|n| all.insert(n as usize - 1, head(n, 0, Why::Restore)));
        let s = Settings::default();
        let gone: HashSet<u32> = old(&all, &s).into_iter().collect();
        let left: Vec<u32> = all.iter().map(|h| h.number).filter(|n| !gone.contains(n)).collect();
        // The one asked for, the last three before restores, one of each of the last weeks
        // (two of the four are among the days) and days, and the last day's.
        assert_eq!(left.len(), 1 + 3 + 2 + 6 + 24, "{left:?}");
        assert!(left.starts_with(&[1, 3, 4, 5]) && left.ends_with(&[1448, 1449]));
        // Done again after that, there is nothing left to do.
        let rest: Vec<Head> = all.iter().filter(|h| !gone.contains(&h.number)).cloned().collect();
        assert_eq!(old(&rest, &s), [0u32; 0]);
        let none = Settings { keep_last: 0, keep_days: 0, keep_weeks: 0, ..s };
        assert_eq!(old(&all[all.len() - 3..], &none), [1447, 1448], "the last one always stays");
    }
}
