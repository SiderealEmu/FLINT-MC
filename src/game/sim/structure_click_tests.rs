//! Players clicking on the blocks of moving structures, and plugins reaching into them and
//! changing them (plugin API 0.50). On the flat test world (grass top at y = -61).

use super::environment_tests::join;
use super::redstone_tests::{TestSim, sim};
use super::structure_clicks::Grip;
use super::*;
use crate::game::mob::data::Value;
use crate::game::mob::track::MobUpdate;
use crate::game::mob::types_gen::{id as ty, meta};
use crate::plugin::{self as pl, DataHolder, Direction, Ev, Host, StructureClicks, StructurePos};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn block(x: i32, y: i32, z: i32, b: &str) -> pl::StructureBlock {
    pl::StructureBlock { x, y, z, block: format!("minecraft:{b}") }
}

fn at(x: f64, y: f64, z: f64) -> pl::Location {
    pl::Location { dimension: pl::Dimension::Overworld, x, y, z, yaw: 0.0, pitch: 0.0 }
}

fn vec3(x: f64, y: f64, z: f64) -> pl::Vec3 {
    pl::Vec3 { x, y, z }
}

fn item(id: &str, count: u8) -> pl::ItemStack {
    pl::ItemStack { id: format!("minecraft:{id}"), count, name: None, lore: Vec::new(), enchantments: Vec::new(), damage: 0, components: None }
}

/// A world with a player who looks south with the eyes at 0.5 -58.38 0.5, and a structure.
fn world(name: &str, blocks: &[pl::StructureBlock], at: pl::Location) -> (TestSim, i32, Rx, i32) {
    let mut s = sim(name);
    s.plugins.want(Ev::StructureClick);
    let (p, rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&p).unwrap().gamemode = 0;
    let id = s.spawn_structure(blocks, at).unwrap();
    (s, p, rx, id)
}

/// What a client was told in one tick: entities that came, by what they are, those that went,
/// and those that moved.
#[derive(Default, Debug)]
struct Told {
    shown: Vec<(i32, u16)>,
    hidden: Vec<i32>,
    moved: Vec<(i32, [f64; 3])>,
    data: Vec<(i32, u64)>,
}

fn tick(s: &mut Sim, rx: &mut Rx) -> Told {
    s.tick += 1;
    s.structures_tick();
    s.track_mobs();
    let mut t = Told::default();
    while let Ok(ev) = rx.try_recv() {
        match &*ev {
            Event::MobsShown(l) => t.shown.extend(l.iter().map(|m| (m.id, m.ty))),
            Event::MobsHidden(l) => t.hidden.extend(l),
            Event::MobUpdates(l) => {
                for u in l.iter() {
                    match u {
                        MobUpdate::Move { id, to, .. } => t.moved.push((*id, *to)),
                        MobUpdate::Data { id, dirty, .. } => t.data.push((*id, *dirty)),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    t
}

fn grips(s: &Sim, p: i32) -> Vec<Grip> {
    s.mobs.grips.get(&p).map(|g| g.list.clone()).unwrap_or_default()
}

/// Items for `assert_eq`: what they are and how many.
fn some(id: &str, count: u8) -> Option<(String, u8)> {
    Some((format!("minecraft:{id}"), count))
}

fn is(i: Option<pl::ItemStack>) -> Option<(String, u8)> {
    i.map(|i| (i.id, i.count))
}

fn slots(l: Option<Vec<Option<pl::ItemStack>>>) -> Vec<Option<(String, u8)>> {
    l.unwrap().into_iter().map(is).collect()
}

/// A place in a structure, for `assert_eq`.
fn place(p: StructurePos) -> (i32, [i32; 3]) {
    (p.structure, [p.x, p.y, p.z])
}

fn look(s: &mut Sim, p: i32, yaw: f32, pitch: f32) {
    let pos = &mut s.players.get_mut(&p).unwrap().snap.pos;
    (pos.yaw, pos.pitch) = (yaw, pitch);
}

/// A block that takes clicks gets a box to click on, as big to the eye as the block and in
/// reach of a Java client; a click on it is one on the block. Nobody else gets any, and it
/// goes when something is in the way.
#[test]
fn blocks_of_a_structure_are_clicked_on() {
    let two = [block(0, 0, 0, "stone"), block(1, 0, 0, "stone")];
    let (mut s, p, mut rx, id) = world("structure_clicks", &two, at(0.5, -58.5, 5.0));
    let told = tick(&mut s, &mut rx);
    assert_eq!(told.shown.iter().map(|m| m.1).collect::<Vec<_>>(), [ty::BLOCK_DISPLAY; 3], "no clicks yet");
    let here = StructurePos { structure: id, x: 0, y: 0, z: 0 };
    let nowhere = StructurePos { x: 7, ..here };
    assert_eq!(s.set_structure_clicks(id, &StructureClicks::These(vec![nowhere])).unwrap_err(), "the structure has no block at 7 0 0");
    assert!(s.set_structure_clicks(p, &StructureClicks::All).is_err());
    s.set_structure_clicks(id, &StructureClicks::These(vec![here])).unwrap();
    let told = tick(&mut s, &mut rx);
    let [grip] = grips(&s, p)[..] else { panic!("one grip") };
    assert_eq!(told.shown, [(grip.id, ty::INTERACTION)]);
    // Its front is 4 blocks off: further than Java clients reach for entities.
    let eye = s.players[&p].eye();
    let near = grip.pos[2] - grip.size[0] as f64 / 2.0 - eye[2];
    assert!(near < 2.9 && near > 1.5, "{grip:?}");
    // As big to the eye as the block, whose middle is 4.5 off.
    let far = grip.pos[2] - eye[2];
    assert!((grip.size[0] as f64 / far - 1.0 / 4.5).abs() < 0.01 && grip.size[0] == grip.size[1], "{grip:?}");
    assert!(tick(&mut s, &mut rx).shown.is_empty(), "nothing new to tell");

    let hit = s.grip_click(p, grip, false).unwrap();
    assert_eq!((place(hit.pos), hit.block.as_str()), (place(here), "minecraft:stone"));
    assert!(matches!(hit.face, Direction::North), "{hit:?}");
    assert!((hit.distance - 4.0).abs() < 1e-6 && (hit.at.z - 4.5).abs() < 1e-6, "{hit:?}");
    assert!(s.grip_click(p, grip, false).is_none(), "said twice in a tick");
    assert!(s.grip_click(p, grip, true).is_some(), "but the other button counts");
    // Looking at the block next to it, which takes no clicks: tapped, or a hair off.
    look(&mut s, p, -14.0, 0.0);
    tick(&mut s, &mut rx);
    let grip = grips(&s, p)[0];
    assert_eq!(s.grip_click(p, grip, false).unwrap().pos.x, 0);
    // The block it looks at is the one that counts when both take them.
    s.set_structure_clicks(id, &StructureClicks::All).unwrap();
    tick(&mut s, &mut rx);
    assert_eq!(grips(&s, p).iter().map(|g| g.at).collect::<Vec<_>>(), [[1, 0, 0], [0, 0, 0]], "the one looked at first");
    let first = grips(&s, p)[0];
    assert_eq!(s.grip_click(p, first, false).unwrap().pos.x, 1);

    // Something of the world in the way: no grip, and no click from who does not know yet.
    let old = grips(&s, p);
    s.set_block_flags([0, -59, 2], super::redstone_tests::st("stone", &[]), 2);
    let told: Vec<i32> = (0..12).flat_map(|_| tick(&mut s, &mut rx).hidden).collect();
    assert!(told.contains(&old[1].id) && grips(&s, p).iter().all(|g| g.at != [0, 0, 0]), "{told:?}");
    look(&mut s, p, 0.0, 0.0);
    assert!(s.grip_click(p, old[1], false).is_none());
    s.set_block_flags([0, -59, 2], 0, 2);

    // Too far for a hand; a spectator has none; and they go with the structure.
    s.move_structure(id, vec3(0.5, -58.5, 6.6), pl::Turn { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }, 0).unwrap();
    tick(&mut s, &mut rx);
    assert!(grips(&s, p).is_empty());
    s.move_structure(id, vec3(0.5, -58.5, 4.0), pl::Turn { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }, 0).unwrap();
    tick(&mut s, &mut rx);
    assert_eq!(grips(&s, p).len(), 2);
    s.players.get_mut(&p).unwrap().gamemode = 3;
    assert_eq!(tick(&mut s, &mut rx).hidden.len(), 2);
    s.players.get_mut(&p).unwrap().gamemode = 1;
    assert_eq!(tick(&mut s, &mut rx).shown.len(), 2);
    let had: Vec<i32> = grips(&s, p).iter().map(|g| g.id).collect();
    assert!(s.remove_entity(id));
    let told = tick(&mut s, &mut rx).hidden;
    assert!(had.iter().all(|g| told.contains(g)) && grips(&s, p).is_empty(), "{told:?}");
    // (A late click is nobody's: the block is gone.)
    assert!(s.grip_clicked(p, had[0], 0, false));
    (0..25).for_each(|_| drop(tick(&mut s, &mut rx)));
    assert!(!s.grip_clicked(p, had[0], 0, false) && s.mobs.grips.is_empty());
}

/// On the way and turned: the boxes go along, near ones where the block is, and the side is
/// that of the block before any turn.
#[test]
fn clicks_on_a_structure_that_moves_and_turns() {
    let line = [block(0, 0, 0, "oak_planks"), block(0, 0, 2, "barrel")];
    let (mut s, p, mut rx, id) = world("structure_clicks_moving", &line, at(-1.5, -58.5, 2.5));
    let barrel = StructurePos { structure: id, x: 0, y: 0, z: 2 };
    s.set_structure_clicks(id, &StructureClicks::These(vec![barrel])).unwrap();
    // A quarter turn, seen from above and clockwise's opposite: what was south is east.
    let quarter = pl::Turn { x: 0.0, y: 0.5f64.sqrt(), z: 0.0, w: 0.5f64.sqrt() };
    s.move_structure(id, vec3(-1.5, -58.5, 2.5), quarter, 0).unwrap();
    let middle = s.structure_point(id, vec3(0.0, 0.0, 2.0)).unwrap();
    assert!((middle.x - 0.5).abs() < 1e-9 && (middle.z - 2.5).abs() < 1e-9, "{middle:?}");
    tick(&mut s, &mut rx);
    let grip = grips(&s, p)[0];
    assert!((grip.pos[2] - 2.5).abs() < 0.02 && (grip.size[0] - 1.0).abs() < 0.01, "where the block is: {grip:?}");
    let hit = s.grip_click(p, grip, false).unwrap();
    // The world's north side of it was its west... seen from the block it is `west` turned.
    assert_eq!(place(hit.pos), place(barrel));
    assert!(matches!(hit.face, Direction::East), "{hit:?}");

    // Off to the east, and the box with it.
    let going = pl::StructureMotion { velocity: vec3(0.1, 0.0, 0.0), axis: vec3(0.0, 0.0, 0.0), degrees: 0.0 };
    s.drive_structure(id, going).unwrap();
    let mut x = grip.pos[0];
    for _ in 0..5 {
        let told = tick(&mut s, &mut rx);
        let to = told.moved.iter().find(|m| m.0 == grip.id).expect("told").1;
        x += 0.1;
        assert!((to[0] - x).abs() < 0.03, "{to:?} {x}");
    }
    // The line a plugin follows by itself meets the same block, and planks take no clicks.
    let hit = s.raycast_structures(at(1.0, -58.4, 0.5), vec3(0.0, 0.0, 2.0), 5.0).unwrap();
    assert_eq!((place(hit.pos), hit.block.as_str()), (place(barrel), "minecraft:barrel[facing=north,open=false]"));
    assert!((hit.distance - 1.5).abs() < 1e-6);
    let planks = s.raycast_structures(at(-1.0, -58.4, 0.5), vec3(0.0, 0.0, 1.0), 5.0).unwrap();
    assert_eq!((planks.pos.z, planks.block.as_str()), (0, "minecraft:oak_planks"));
    assert!(s.raycast_structures(at(-1.0, -58.4, 0.5), vec3(0.0, 1.0, 0.0), 5.0).is_none());

    // What takes clicks is saved with it.
    let saved = s.mob_nbt(id).unwrap();
    assert!(s.remove_entity(id));
    let back = s.summon_nbt("block_display", [0.5, -58.5, 2.5], &saved).unwrap();
    s.drive_structure(back, pl::StructureMotion { velocity: vec3(0.0, 0.0, 0.0), ..going }).unwrap();
    tick(&mut s, &mut rx);
    assert_eq!(grips(&s, p).iter().map(|g| (g.structure, g.at)).collect::<Vec<_>>(), [(back, [0, 0, 2])]);
}

/// Blocks change, come and go on the way: players are told of another state, and get all of
/// a block that can be seen now, and are rid of one that is gone.
#[test]
fn blocks_of_a_structure_change() {
    let blocks = [block(0, 0, 0, "stone"), block(0, 1, 0, "lever[face=floor,facing=east,powered=false]")];
    let (mut s, p, mut rx, id) = world("structure_changes", &blocks, at(0.5, -58.5, 5.5));
    let pos = |x, y, z| StructurePos { structure: id, x, y, z };
    let first = tick(&mut s, &mut rx).shown;
    assert_eq!(first.iter().map(|m| m.0).collect::<Vec<_>>(), [id, id + 1, id + 2]);
    assert_eq!(s.structure_block_at(pos(0, 1, 0)).unwrap(), "minecraft:lever[face=floor,facing=east,powered=false]");
    assert!(s.structure_block_at(pos(4, 0, 0)).is_none());

    Host::set_structure_block(&mut *s, pos(0, 1, 0), Some("minecraft:lever[face=floor,facing=east,powered=true]")).unwrap();
    let told = tick(&mut s, &mut rx);
    assert_eq!((told.data, told.shown.len()), (vec![(id + 2, 1 << meta::BLOCK_DISPLAY_BLOCK_STATE)], 0));
    let mut now = Vec::new();
    mob::decor::moving::show_parts(&s.mobs.list[&id], &mut now);
    let lever = super::redstone_tests::st("lever", &[("face", "floor"), ("facing", "east"), ("powered", "true")]);
    assert!(matches!(now[1].data.get(meta::BLOCK_DISPLAY_BLOCK_STATE), Value::State(b) if *b == lever));

    // A new block, and one gone: the third stays as it is.
    Host::set_structure_block(&mut *s, pos(1, 0, 0), Some("minecraft:chest")).unwrap();
    Host::set_structure_block(&mut *s, pos(0, 1, 0), None).unwrap();
    let told = tick(&mut s, &mut rx);
    assert_eq!(told.hidden, [id + 2]);
    assert_eq!(told.shown.len(), 1);
    let chest = told.shown[0].0;
    assert!(chest > id + 2);
    assert_eq!(s.structure(id).unwrap().blocks, 2);
    assert!(Host::set_structure_block(&mut *s, pos(0, 1, 0), Some("minecraft:air")).unwrap_err().contains("no block at 0 1 0"));
    assert!(Host::set_structure_block(&mut *s, pos(0, 1, 0), Some("minecraft:nope")).unwrap_err().contains("unknown block"));
    assert!(Host::set_structure_block(&mut *s, pos(0, 600, 0), Some("minecraft:stone")).unwrap_err().contains("too far"));
    assert!(Host::set_structure_block(&mut *s, pos(0, 0, 0), None).is_ok());
    assert!(Host::set_structure_block(&mut *s, pos(1, 0, 0), None).unwrap_err().contains("at least one block"));

    // A chest turned round keeps what it holds; a barrel in its place starts empty.
    s.set_structure_slot(pos(1, 0, 0), 4, Some(&item("bread", 3))).unwrap();
    Host::set_structure_block(&mut *s, pos(1, 0, 0), Some("minecraft:chest[facing=west]")).unwrap();
    assert_eq!(slots(s.structure_container(pos(1, 0, 0)))[4], some("bread", 3));
    Host::set_structure_block(&mut *s, pos(1, 0, 0), Some("minecraft:barrel")).unwrap();
    assert!(s.structure_container(pos(1, 0, 0)).unwrap().iter().all(|i| i.is_none()));
    // They go when it goes.
    let told = tick(&mut s, &mut rx);
    assert_eq!((told.hidden, told.shown.len()), (vec![id + 1], 0), "the barrel has the chest's number");
    assert!(s.remove_entity(id));
    let mut gone = tick(&mut s, &mut rx).hidden;
    gone.sort_unstable();
    assert_eq!(gone, [id, chest]);
    let _ = p;
}

/// Chests and the like are filled and emptied while they are part of a structure, by the
/// rules hoppers follow, and are put down with what is in them then.
#[test]
fn what_blocks_of_a_structure_hold() {
    let mut s = sim("structure_contents");
    let world = |x: i32, y: i32, z: i32| pl::BlockPos { dimension: pl::Dimension::Overworld, x, y, z };
    let row = ["chest[facing=north]", "furnace[facing=north]", "jukebox", "chiseled_bookshelf", "stone", "oak_sign"];
    let places: Vec<_> = (0..row.len() as i32).map(|x| world(x, -55, 4)).collect();
    s.set_block_flags([5, -56, 4], super::redstone_tests::st("stone", &[]), 2);
    for (p, b) in places.iter().zip(row) {
        Host::set_block(&mut *s, *p, &format!("minecraft:{b}")).unwrap();
    }
    s.set_container_slot(places[0], 3, Some(&item("bread", 60))).unwrap();
    s.set_data("gems", DataHolder::Block(places[0]), "owner", Some("Steve")).unwrap();
    let id = s.lift_structure(&places, places[0]).unwrap();
    let pos = |x| StructurePos { structure: id, x, y: 0, z: 0 };
    let [chest, furnace, jukebox, shelf, stone, sign] = [0, 1, 2, 3, 4, 5].map(pos);
    let count = |s: &mut Sim, p, i: usize| s.structure_container(p).unwrap()[i].as_ref().map_or(0, |i| i.count);

    assert_eq!((s.structure_container(chest).unwrap().len(), count(&mut s, chest, 3)), (27, 60));
    assert!(s.structure_container(stone).is_none() && s.structure_container(sign).is_none() && s.structure_container(pos(9)).is_none());
    assert_eq!(s.structure_insert(chest, &item("bread", 10), None).map(is), Ok(None));
    assert_eq!((count(&mut s, chest, 0), count(&mut s, chest, 3)), (10, 60), "the first slot that takes it, as with hoppers");
    assert_eq!(s.structure_extract(chest, Some("bread"), 64, Some(Direction::Down)).map(is), Ok(some("bread", 64)));
    assert_eq!((count(&mut s, chest, 0), count(&mut s, chest, 3)), (0, 6));
    assert_eq!(s.structure_extract(chest, Some("minecraft:coal"), 1, None).map(is), Ok(None));
    assert!(s.set_structure_slot(chest, 27, None).unwrap_err().contains("0..27"));
    // What plugins keep on it came along.
    assert_eq!(s.get_data("gems", DataHolder::Structure(chest), "owner").as_deref(), Some("Steve"));
    s.set_data("gems", DataHolder::Structure(chest), "trips", Some("1")).unwrap();
    assert_eq!(s.data_keys("gems", DataHolder::Structure(chest)), ["owner", "trips"]);
    assert!(s.set_data("gems", DataHolder::Structure(stone), "a", Some("b")).is_err());

    // Each by its own rules.
    assert_eq!(s.structure_insert(furnace, &item("iron_ore", 5), Some(Direction::Up)).map(is), Ok(None));
    assert_eq!(s.structure_insert(furnace, &item("coal", 2), Some(Direction::North)).map(is), Ok(None));
    assert_eq!(s.structure_insert(furnace, &item("bread", 2), Some(Direction::North)).map(is), Ok(some("bread", 2)));
    assert_eq!(s.structure_extract(furnace, None, 5, Some(Direction::Down)).map(is), Ok(None), "nothing is done yet");
    assert!(s.set_structure_slot(jukebox, 0, Some(&item("bread", 1))).unwrap_err().contains("discs"));
    s.set_structure_slot(jukebox, 0, Some(&item("music_disc_cat", 1))).unwrap();
    assert_eq!(s.structure_block_at(jukebox).unwrap(), "minecraft:jukebox[has_record=true,playlist_mode=false]");
    assert_eq!(s.structure_insert(shelf, &item("book", 3), None).map(is), Ok(None));
    assert!(s.structure_block_at(shelf).unwrap().contains("slot_2_occupied=true,slot_3_occupied=false"));

    // As data: a sign's words, a chest's loot, which is rolled when somebody looks.
    s.merge_structure_data(sign, "{front_text:{messages:[\"Hello\",\"\",\"\",\"\"]}}").unwrap();
    assert!(s.structure_data(sign).unwrap().contains("Hello"));
    assert!(s.structure_data(stone).is_none() && s.merge_structure_data(stone, "{a:1}").is_err());
    s.merge_structure_data(chest, "{Items:[],LootTable:\"minecraft:chests/simple_dungeon\",LootTableSeed:7L,x:900}").unwrap();
    assert!(s.structure_container(chest).unwrap().iter().any(|i| i.is_some()));
    assert!(!s.structure_data(chest).unwrap().contains("LootTable") && !s.structure_data(chest).unwrap().contains("900"));
    s.set_structure_slot(chest, 26, Some(&item("diamond", 2))).unwrap();

    // Down again, with all of it.
    s.move_structure(id, vec3(0.5, -50.5, 4.5), pl::Turn { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }, 0).unwrap();
    s.set_block_flags([5, -52, 4], super::redstone_tests::st("stone", &[]), 2);
    Host::land_structure(&mut *s, id).unwrap();
    let down = |x| world(x, -51, 4);
    assert_eq!(slots(s.container(down(0)))[26], some("diamond", 2));
    assert_eq!(s.get_data("gems", DataHolder::Block(down(0)), "trips").as_deref(), Some("1"));
    assert_eq!(slots(s.container(down(1))), [some("iron_ore", 5), some("coal", 2), None]);
    assert_eq!(slots(s.container(down(2))), [some("music_disc_cat", 1)]);
    assert_eq!(s.container(down(3)).unwrap().iter().flatten().count(), 3);
    assert!(s.block_data(down(5)).unwrap().contains("Hello"));
    assert!(s.structure_container(chest).is_none() && s.structure_insert(chest, &item("bread", 1), None).is_err());
}
