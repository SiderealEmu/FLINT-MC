//! What is in the log, and what of it still holds when the world goes back in time.

use super::log::{Log, Wish};
use super::*;

fn note(x: i32, new: u16) -> Note {
    Note { who: Who::Player(Uuid::from_u128(1), "Steve".into()), with: "", dim: Dim::Overworld, pos: [x, -60, -x], what: What::Block { old: 0, new, held: None }, back: 0 }
}

fn fresh(name: &str) -> (std::path::PathBuf, Log) {
    let file = std::env::temp_dir().join(format!("flint-log-{name}-{}.db", std::process::id()));
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", file.display()));
    }
    (file.clone(), Log::open(&file).unwrap())
}

/// Where something is that still holds.
fn holds(l: &mut Log) -> Vec<i32> {
    let mut all: Vec<i32> = l.look(&Wish::default(), 0, 1000).unwrap().0.iter().filter(|l| !l.undone).map(|l| l.pos[0]).collect();
    all.sort();
    all
}

#[test]
fn the_world_goes_back() {
    let (_f, mut l) = fresh("back");
    for t in 1..=10 {
        l.note(t * 100, &note(t as i32, 1)).unwrap();
    }
    // At 1050 back to 450: 5 to 10 never happened.
    l.settle().unwrap();
    l.world_went_back(1, 450, 1050).unwrap();
    assert_eq!(holds(&mut l), [1, 2, 3, 4]);
    // The same time again (the server was started again) changes nothing.
    l.world_went_back(1, 450, 2000).unwrap();
    assert_eq!(holds(&mut l), [1, 2, 3, 4]);
    for t in 11..=15 {
        l.note(t * 100, &note(t as i32, 1)).unwrap();
    }
    l.settle().unwrap();
    // To a backup from after that, and to one from the time that was given up.
    l.world_went_back(2, 1250, 1550).unwrap();
    assert_eq!(holds(&mut l), [1, 2, 3, 4, 11, 12]);
    l.world_went_back(3, 750, 1600).unwrap();
    assert_eq!(holds(&mut l), [1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn old_rows_go() {
    let (f, mut l) = fresh("old");
    for t in 1..=3000 {
        l.note(t, &note(t as i32, 1)).unwrap();
    }
    l.settle().unwrap();
    l.forget_before(2990).unwrap();
    assert_eq!(holds(&mut l), (2990..=3000).collect::<Vec<i32>>());
    assert_eq!(l.size().unwrap(), (11, 2990));
    drop(l);
    // Another server goes on with it.
    let mut l = Log::open(&f).unwrap();
    assert!(l.knows("steve") && !l.knows("alex"));
    let near = Wish { area: Some((Dim::Overworld, [2995, -64, -2996], [2996, 0, -2995])), ..Wish::default() };
    let found: Vec<_> = l.look(&near, 0, 10).unwrap().0.iter().map(|l| (l.pos, l.at, l.dim.clone())).collect();
    assert_eq!(found, [([2996, -60, -2996], 2996, "minecraft:overworld".into()), ([2995, -60, -2995], 2995, "minecraft:overworld".into())]);
}

#[test]
fn nothing_is_written_before_the_world_is_ours() {
    let (f, l) = fresh("wait");
    drop(l);
    let k = open(&f, &Settings::default()).unwrap();
    k.pen().note(note(1, 1));
    drop(k);
    assert_eq!(holds(&mut Log::open(&f).unwrap()), [0; 0]);
    let k = open(&f, &Settings::default()).unwrap();
    k.pen().note(note(1, 1));
    k.begin(None);
    drop(k);
    assert_eq!(holds(&mut Log::open(&f).unwrap()), [1]);
}
