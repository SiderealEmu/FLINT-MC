//! What a backup shows is the game at one moment, whatever happens right after it.

use super::environment_tests::join;
use super::*;
use crate::backup::store::{Place, Why};
use crate::backup::{restore, take};
use std::path::Path;
use std::sync::atomic::AtomicBool;

fn cmd(s: &mut Sim, c: &str) -> String {
    s.console_command(c, false).join("\n")
}

fn open(dir: &Path) -> Sim {
    let world = World::open(dir, 1, 256).unwrap();
    let mut s = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default());
    for (rule, v) in [("random_tick_speed", 0), ("respawn_radius", 0), ("spawn_mobs", 0), ("advance_time", 0)] {
        s.rules.set(rule, v);
    }
    s
}

fn until(s: &mut Sim, what: &str, done: impl Fn(&Sim) -> bool) {
    for _ in 0..400 {
        s.run_tick();
        if done(s) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("never: {what}");
}

/// The stand's name, what is in the chest, the blocks, and how far the repeater's turn is off.
fn seen(s: &mut Sim) -> Vec<String> {
    let mut out = vec![cmd(s, "data get entity @e[type=armor_stand,limit=1] CustomName"), cmd(s, "data get block 3 -60 3 Items"), cmd(s, "data get block 100 -60 3 Items")];
    out.extend([(5, 5), (5, 6), (70, 5)].map(|(x, z)| registry().block_of(s.world.get_block(x, -60, z)).name.to_string()));
    out
}

#[test]
fn one_moment() {
    let root = std::env::temp_dir().join(format!("flint-backup-sim-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("world");
    let mut s = open(&dir);
    let (p, _r) = join(&mut s, [0.5, -60.0, 0.5]);
    until(&mut s, "the chunk comes in", |s| s.entities_loaded((0, 0)));
    // Some of it is on the disk, some only in memory.
    cmd(&mut s, "setblock 3 -60 3 chest");
    cmd(&mut s, "setblock 100 -60 3 chest");
    cmd(&mut s, "setblock 5 -60 5 stone");
    cmd(&mut s, "setblock 70 -60 5 gold_block");
    cmd(&mut s, "setblock 85 -60 5 gold_block");
    cmd(&mut s, "item replace block 100 -60 3 container.0 with apple 3");
    cmd(&mut s, r#"summon armor_stand 1.5 -60 1.5 {CustomName:"before"}"#);
    s.save_all_blocking();
    s.world.save_all();
    cmd(&mut s, "item replace block 3 -60 3 container.0 with diamond 5");
    cmd(&mut s, "setblock 5 -60 6 oak_log");
    cmd(&mut s, "scoreboard objectives add kept dummy");
    let uuid = s.players[&p].snap.uuid;
    s.players.get_mut(&p).unwrap().food = 7;
    let then = seen(&mut s);
    assert!(then[0].contains("before") && then[1].contains("diamond") && then[2].contains("apple") && then[5] == "gold_block", "{then:?}");

    let backups = root.join("backups");
    let place = Place::open(&backups).unwrap();
    let stop = AtomicBool::new(false);
    let ask = || take::Ask { name: None, why: Why::Asked, by: None };
    let after = |s: &mut Sim| {
        cmd(s, "item replace block 3 -60 3 container.0 with dirt 1");
        cmd(s, "item replace block 100 -60 3 container.0 with dirt 1");
        cmd(s, "setblock 5 -60 5 air");
        cmd(s, "setblock 5 -60 6 air");
        cmd(s, "setblock 70 -60 5 air");
        cmd(s, r#"data modify entity @e[type=armor_stand,limit=1] CustomName set value "after""#);
        // All of that is written over what the backup is about to read.
        s.each_level(|s| {
            s.save_mobs(false);
            s.save_level();
        });
        s.world.save_all();
    };
    let mut moment = |dirs| {
        let m = s.this_moment(dirs);
        after(&mut s);
        Ok(m)
    };
    let one = take::take(&place, &dir, ask(), &stop, Some(&mut moment)).unwrap();
    assert!(one.head.new_chunks >= 3 && one.head.broken == 0);
    let now = seen(&mut s);
    assert!(now[0].contains("after") && now[1].contains("dirt") && now[2].contains("dirt") && now != then, "{now:?}");
    // The next one has what was changed since, and it alone is new.
    let two = take::take(&place, &dir, ask(), &stop, Some(&mut |dirs| Ok(s.this_moment(dirs)))).unwrap();
    assert!(two.head.new_chunks < two.head.chunks, "{:?}", two.head);
    // One that is called off leaves nothing behind, and the game can save again.
    let called_off = take::take(&place, &dir, ask(), &AtomicBool::new(true), Some(&mut |dirs| Ok(s.this_moment(dirs))));
    assert!(called_off.is_err());
    assert_eq!(Place::list(&backups).len(), 2);
    drop(place);
    s.save_all_blocking();
    drop(s);
    for (n, was) in [(1, &then), (2, &now)] {
        let to = root.join(format!("copy {n}"));
        restore::copy_to(&backups, n, &to).unwrap();
        let mut s = open(&to);
        let (_p, _r) = join(&mut s, [0.5, -60.0, 0.5]);
        until(&mut s, "the chunk comes in", |s| s.entities_loaded((0, 0)));
        assert_eq!(&seen(&mut s), was, "backup {n}");
        assert!(cmd(&mut s, "scoreboard objectives list").contains("kept"));
        let saved = player::read_file(&player::data_path(&to, &uuid)).unwrap();
        assert_eq!(saved.int("foodLevel"), Some(7));
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The command answers those who run the server, and to others it is not there.
#[test]
fn who_may() {
    let root = std::env::temp_dir().join(format!("flint-backup-cmd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut s = open(&root);
    let (p, _r) = join(&mut s, [0.5, -60.0, 0.5]);
    assert!(!s.try_backup(super::commands::Origin::Player(p), "/backup now"));
    // (No server runs in a test.)
    assert!(cmd(&mut s, "backup now").contains("starting"));
    assert!(cmd(&mut s, "backup sideways").contains("restore <number>"));
    assert!(cmd(&mut s, "backup restore x").contains("Say which one"));
    assert!(s.with_cross_save(None, crate::game::Edition::Java).unwrap().command("backup").is_some());
    let _ = std::fs::remove_dir_all(&root);
}
