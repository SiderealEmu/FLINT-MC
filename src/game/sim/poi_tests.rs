//! Points of interest (mob/poi.rs) in a running level: found in chunks as they come in,
//! following block changes at once, saved to the `poi` folder and read back
//! with their claims.

use super::brain_tests::run;
use super::environment_tests::join;
use super::redstone_tests::st;
use super::*;
use crate::game::mob::poi::{Kind, Occupancy, Poi};
use crate::plugin::{BlockPos, Dimension, Host, PlaceKind};

fn open(dir: &std::path::Path) -> Sim {
    let world = World::open(dir, 1, 256).unwrap();
    let mut s = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default());
    s.eng.tick_all = true;
    s.rules.set("random_tick_speed", 0);
    s.rules.set("respawn_radius", 0);
    s.rules.set("spawn_mobs", 0);
    for cx in -2..=2 {
        for cz in -2..=2 {
            s.world.get_block(cx * 16, 0, cz * 16);
        }
    }
    s
}

fn at(x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos { dimension: Dimension::Overworld, x, y, z }
}

/// What a plugin is told of the points of interest: their kind, x, how many have them and how many more may.
fn told(s: &mut Sim, radius: u32, what: &str) -> Vec<(String, i32, u32, u32)> {
    s.points_of_interest(at(0, -60, 0), radius, what).unwrap().into_iter().map(|p| (p.id, p.pos.x, p.taken, p.free)).collect()
}

/// Tick until the chunk's entities (and points of interest) are in.
fn wait_for_column(s: &mut Sim, cx: i32, cz: i32) {
    for _ in 0..400 {
        run(s, 1);
        if s.mobs.poi.is_loaded(cx, cz) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("chunk {cx} {cz} never came in");
}

#[test]
fn points_of_interest_follow_blocks_and_survive_a_restart() {
    let dir = std::env::temp_dir().join(format!("flint-poi-restart-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let head = st("red_bed", &[("part", "head"), ("facing", "south")]);
    let foot = st("red_bed", &[("part", "foot"), ("facing", "south")]);
    {
        let mut s = open(&dir);
        // Placed before anyone is near: found when the chunk's entities come in.
        s.set_and_update([3, -60, 3], st("composter", &[]));
        let _p = join(&mut s, [0.5, -60.0, 0.5]);
        wait_for_column(&mut s, 0, 0);
        assert_eq!(s.mobs.poi.kind_at([3, -60, 3]), Some(Kind::Farmer));
        // Placed later: in at once.
        s.set_and_update([6, -60, 2], foot);
        s.set_and_update([6, -60, 3], head);
        s.set_and_update([1, -60, 6], st("bell", &[]));
        assert_eq!(s.mobs.poi.kind_at([6, -60, 3]), Some(Kind::Home));
        assert_eq!(s.mobs.poi.kind_at([6, -60, 2]), None, "the foot of a bed is not one");
        assert_eq!(s.mobs.poi.kind_at([1, -60, 6]), Some(Kind::Meeting));
        // A composter broken goes; a lectern put in its place is a librarian's.
        s.set_and_update([3, -60, 3], st("lectern", &[]));
        assert_eq!(s.mobs.poi.kind_at([3, -60, 3]), Some(Kind::Librarian));
        assert!(s.mobs.poi.acquire([6, -60, 3]));
        assert!(s.mobs.poi.acquire([1, -60, 6]));
        assert!(s.mobs.poi.is_village([0, -60, 0]));
        let is = |id: &str, x, taken, free| (format!("minecraft:{id}"), x, taken, free);
        assert_eq!(told(&mut s, 128, "#minecraft:village"), [is("librarian", 3, 0, 1), is("meeting", 1, 1, 31), is("home", 6, 1, 0)]);
        assert_eq!(told(&mut s, 6, "#village"), [is("librarian", 3, 0, 1)], "a ball");
        assert!(told(&mut s, u32::MAX, "minecraft:lodestone").is_empty());
        assert!(s.points_of_interest(at(0, -60, 0), 9, "bell").unwrap_err().contains("bell: there are armorer, butcher, "));
        for wrong in ["minecraft:cheese", "#minecraft:cheese", ""] {
            assert!(s.points_of_interest(at(0, -60, 0), 9, wrong).is_err() && s.find_place(at(0, -60, 0), PlaceKind::PointOfInterest, wrong).is_err());
        }
        for far in [i32::MIN, i32::MAX] {
            assert!(
                s.points_of_interest(at(far, far, far), 128, "home").is_err() && s.find_place(at(far, 0, far), PlaceKind::PointOfInterest, "home").is_err()
            );
        }
        s.save_mobs(false);
        assert!(s.world.entities_dir().with_file_name("poi").join("r.0.0.mca").exists());
        // Broken while saved: the bell's record goes with it when the column is checked
        // against the blocks again.
        s.save_mobs(true);
        s.world.save_all();
    }
    {
        let mut s = open(&dir);
        s.set_and_update([1, -60, 6], st("air", &[]));
        let _p = join(&mut s, [0.5, -60.0, 0.5]);
        wait_for_column(&mut s, 0, 0);
        let bed = s.mobs.poi.get([6, -60, 3]).copied().expect("the bed is still a home");
        assert_eq!((bed.kind, bed.free_tickets()), (Kind::Home, 0), "its claim came back");
        assert_eq!(s.mobs.poi.kind_at([3, -60, 3]), Some(Kind::Librarian));
        assert_eq!(s.mobs.poi.kind_at([1, -60, 6]), None);
        assert_eq!(s.mobs.poi.count_in_range(|k| k.is_village(), [0, -60, 0], 16, Occupancy::Any), 2);
        assert_eq!(s.mobs.poi.find_closest(|k| k == Kind::Home, |_| true, [0, -60, 0], 48, Occupancy::Any), Some([6, -60, 3]));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `/locate poi` also finds what stands in land that is saved but not loaded. Commands of RCON
/// run as a task: what they build is only known afterwards.
#[test]
fn points_of_interest_are_located() {
    let dir = std::env::temp_dir().join(format!("flint-poi-locate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let ask = |s: &mut Sim| s.console_command("locate poi minecraft:meeting", false).join(" ");
    {
        let mut s = open(&dir);
        s.world.get_block(160, 0, 0);
        let _p = join(&mut s, [160.5, -60.0, 0.5]);
        wait_for_column(&mut s, 10, 0);
        assert!(ask(&mut s).starts_with("Could not find"));
        s.set_and_update([163, -60, 3], st("bell", &[]));
        assert!(ask(&mut s).contains("[163, ~, 3]"));
        s.save_mobs(true);
        s.world.save_all();
    }
    let mut s = open(&dir);
    assert!(!s.world.is_loaded(ChunkPos { x: 10, z: 0 }));
    assert!(ask(&mut s).contains("[163, ~, 3]"));
    // Plugins find it from another thread, and see near them only what is loaded.
    let find = s.find_place(at(0, -60, 0), PlaceKind::PointOfInterest, "#minecraft:village").unwrap();
    let found = std::thread::spawn(find).join().unwrap().unwrap();
    assert_eq!((found.id.as_str(), found.pos.x, found.pos.y, found.pos.z), ("minecraft:meeting", 163, -60, 3));
    assert!(told(&mut s, 128, "minecraft:meeting").is_empty());
    // A nearer one, in a chunk that is loaded; its points are not in memory yet.
    s.cmd.task = true;
    s.set_and_update([20, -60, 3], st("bell", &[]));
    s.cmd.task = false;
    assert!(ask(&mut s).contains("[20, ~, 3]"));
    assert_eq!(told(&mut s, 128, "minecraft:meeting"), [("minecraft:meeting".to_string(), 20, 0, 32)]);
    let _p = join(&mut s, [0.5, -60.0, 0.5]);
    wait_for_column(&mut s, 0, 0);
    let both = |s: &mut Sim, rcon| {
        s.set_and_update([5, -60, 5], st("air", &[]));
        s.console_command("execute positioned 5 -60 5 run setblock ~ ~ ~ lodestone", rcon);
        s.mobs.poi.kind_at([5, -60, 5])
    };
    assert_eq!((both(&mut s, false), both(&mut s, true)), (Some(Kind::Lodestone), Some(Kind::Lodestone)), "after the command it is there either way");
    let _ = std::fs::remove_dir_all(&dir);
}

/// As vanilla's `DistanceTracker` has it: a village reaches five sections. Where one has been, the sections it
/// reached stay "six away", which is near enough for a fox or zombie to wander about at night.
#[test]
fn a_village_that_is_gone_leaves_its_mark() {
    let mut poi = Poi::empty();
    poi.load_column(0, 0, None, None);
    let bell = [8, -60, 8];
    let away = |poi: &Poi| [0, 1, 5, 6, 7].map(|d| poi.sections_to_village([d, -4, -d]));
    assert_eq!(away(&poi), [7; 5]);
    poi.add(bell, Kind::Meeting);
    assert_eq!(away(&poi), [7; 5], "nobody has claimed the bell yet");
    assert!(poi.acquire(bell));
    assert_eq!(away(&poi), [0, 1, 5, 7, 7]);
    // Unloaded, it is still a village.
    let saved = poi.unload_column(0, 0);
    assert_eq!(away(&poi), [0, 1, 5, 7, 7]);
    poi.load_column(0, 0, saved.as_ref(), None);
    assert_eq!(away(&poi), [0, 1, 5, 7, 7]);
    poi.remove(bell);
    assert_eq!(away(&poi), [6, 6, 6, 7, 7]);
    assert!(poi.is_close_to_village([8, -60, 8], 6) && !poi.is_close_to_village([8, -60, 8], 5));
    // A new one close by counts as ever.
    poi.add([9, -60, 9], Kind::Meeting);
    assert!(poi.acquire([9, -60, 9]));
    assert_eq!(away(&poi), [0, 1, 5, 7, 7]);
}
