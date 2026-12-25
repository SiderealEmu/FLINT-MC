//! Eyes of ender: their flight, throwing them towards a stronghold (a seed 12345 world),
//! and filling end portal frames until the portal opens (the flat test world, grass top at
//! y = -61).

use super::environment_tests::join;
use super::redstone_tests::{sim, stack};
use super::update::fl;
use super::*;
use crate::game::kind;
use crate::game::mob::projectile as pj;
use crate::world::GenOptions;

fn fly(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.tick += 1;
        s.tick_projectiles();
        s.mobs.list.retain(|_, m| !m.removed);
    }
}

fn drain(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

fn eyes(s: &Sim) -> Vec<i32> {
    s.mobs.list.values().filter(|m| m.ty == crate::game::mob::types_gen::id::EYE_OF_ENDER).map(|m| m.id).collect()
}

fn items(s: &Sim) -> Vec<ItemStack> {
    s.entities
        .values()
        .filter_map(|e| match &e.body {
            Body::Item { stack, .. } => Some(stack.clone()),
            _ => None,
        })
        .collect()
}

fn st(name: &str, props: &[(&str, &str)]) -> u16 {
    registry().state(name, |k| props.iter().find(|(n, _)| *n == k).map(|(_, v)| *v)).unwrap()
}

#[test]
fn an_eye_rises_towards_its_signal_then_drops_or_shatters() {
    let mut s = sim("eye_fly");
    let (_p, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    // Far away: it heads 12 blocks that way and 8 up.
    let mut m = pj::eye_of_ender([0.5, -59.1, 0.5], stack("ender_eye", 16));
    pj::signal_to(&mut m, [500.0, -40.0, 0.5]);
    let p = pj::proj(&m).unwrap();
    assert_eq!(p.signal, Some([12.5, -51.1, 0.5]));
    assert_eq!(p.item.count, 1, "it shows one eye");
    pj::proj_mut(&mut m).unwrap().survive = true;
    let id = s.add_mob(m);
    fly(&mut s, 40);
    let e = &s.mobs.list[&id];
    assert!(e.pos[0] > 0.5 && e.pos[1] > -59.1, "it flew east and up: {:?}", e.pos);
    fly(&mut s, 41);
    assert!(!s.mobs.list.contains_key(&id), "gone after 80 ticks");
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(&**e, Event::Sound { java: "entity.ender_eye.death", .. })));
    assert!(items(&s).iter().any(|i| i.info().name == "ender_eye" && i.count == 1), "dropped back as an item");
    // The other one in five shatters (level event 2003).
    let mut m = pj::eye_of_ender([0.5, -59.1, 0.5], ItemStack::EMPTY);
    pj::signal_to(&mut m, [3.5, -55.0, 0.5]);
    pj::proj_mut(&mut m).unwrap().survive = false;
    assert_eq!(pj::proj(&m).unwrap().item.info().name, "ender_eye", "the default eye");
    let id = s.add_mob(m);
    fly(&mut s, 81);
    assert!(!s.mobs.list.contains_key(&id));
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::LevelEvent { java: 2003, bedrock: 2003, .. })), "it shattered");
    // Only its item is saved.
    let m = pj::eye_of_ender([0.5, -59.1, 0.5], stack("ender_eye", 3));
    let c = crate::game::mob::save::save(&m);
    assert!(c.get("HasBeenShot").is_none() && c.get("Item").is_some());
    let back = crate::game::mob::save::load(&c, 9).unwrap();
    assert_eq!(pj::proj(&back).unwrap().item.info().name, "ender_eye");
}

#[test]
fn a_thrown_eye_heads_for_the_nearest_stronghold() {
    let dir = std::env::temp_dir().join(format!("flint-eye-throw-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let opts = GenOptions { structures: true, level_type: "normal".into(), seed: "12345".into(), threads: 2, far: None, generator_settings: None };
    let world = World::open_with(&dir, 1, 256, &opts).unwrap();
    let mut s = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default());
    let origin = [96.0, 145.0, -32.0];
    let (id, _rx) = join(&mut s, origin);
    s.players.get_mut(&id).unwrap().inv.set(0, stack("ender_eye", 4));
    s.players.get_mut(&id).unwrap().snap.pos.pitch = -60.0;
    s.use_item(id, 0);
    let e = eyes(&s);
    assert_eq!(e.len(), 1, "an eye flies");
    assert_eq!(s.players[&id].inv.slots[0].count, 3, "and is used up");
    // The hand stays up until the button is let go (`startUsingItem` for no time at all), and
    // the last eye thrown leaves it up around nothing.
    let using = |s: &Sim| s.players[&id].using.as_ref().map(|u| u.item);
    s.tick_player(id);
    assert_eq!(using(&s), Some(stack("ender_eye", 1).id));
    s.stop_using(id);
    assert_eq!(using(&s), None);
    let m = &s.mobs.list[&e[0]];
    assert!((m.pos[1] - (origin[1] + 1.8_f32 as f64 * 0.5)).abs() < 1e-9, "from the player's middle");
    let wanted = crate::world::worldgen::structure::named(&serde_json::json!("#minecraft:eye_of_ender_located"));
    let g = s.world.generator().unwrap();
    let (at, _) = crate::world::worldgen::structure::locate::find_nearest(g, &wanted, [96, 145, -32], 100, &mut |_, _| true).unwrap();
    let signal = pj::proj(m).unwrap().signal.unwrap();
    let (dx, dz) = (at[0] as f64 - origin[0], at[2] as f64 - origin[2]);
    let h = (dx * dx + dz * dz).sqrt();
    assert!(h > 12.0, "the stronghold is far: {at:?}");
    assert!((signal[0] - (origin[0] + dx / h * 12.0)).abs() < 1e-6 && (signal[2] - (origin[2] + dz / h * 12.0)).abs() < 1e-6, "12 blocks its way");
    assert!((signal[1] - (origin[1] + 0.9 + 8.0)).abs() < 1e-6, "and 8 up");
    s.players.get_mut(&id).unwrap().inv.set(0, stack("ender_eye", 1));
    s.use_item(id, 0);
    s.tick_player(id);
    assert_eq!(using(&s), Some(0));
    s.players.get_mut(&id).unwrap().inv.set(0, stack("ender_eye", 1));
    s.tick_player(id);
    assert_eq!(using(&s), None, "something else in the hand");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn eyes_find_superflat_strongholds() {
    // Vanilla's default superflat preset has strongholds (and villages): an eye flies, when
    // the world generates structures.
    let dir = std::env::temp_dir().join(format!("flint-eye-flat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let opts = GenOptions { structures: true, ..GenOptions::flat() };
    let world = World::open_with(&dir, 1, 256, &opts).unwrap();
    let mut s = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default());
    s.rules.set("respawn_radius", 0);
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.set(0, stack("ender_eye", 2));
    s.use_item(id, 0);
    assert_eq!(eyes(&s).len(), 1, "the default superflat world has strongholds");
    // It is in use until the button is let go (`startUsingItem`).
    let step = |s: &mut Sim| {
        s.tick += 1;
        s.tick_player(id);
    };
    (0..3).for_each(|_| step(&mut s));
    assert!(s.players[&id].using.is_some());
    s.stop_using(id);
    assert!(s.players[&id].using.is_none());
    // A world made without structures has none to find (`findNearestMapStructure`).
    let mut s = sim("eye_flat_off");
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.set(0, stack("ender_eye", 2));
    s.use_item(id, 0);
    assert!(eyes(&s).is_empty(), "no structures, no eye");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn eyes_go_nowhere_without_strongholds() {
    let dir = std::env::temp_dir().join(format!("flint-eye-nostronghold-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let settings = serde_json::json!({"layers": [{"block": "minecraft:bedrock", "height": 1}, {"block": "minecraft:grass_block", "height": 3}], "structure_overrides": ["minecraft:villages"]});
    let opts = GenOptions { structures: false, level_type: "flat".into(), seed: String::new(), threads: 1, far: None, generator_settings: Some(settings) };
    let world = World::open_with(&dir, 1, 256, &opts).unwrap();
    let mut s = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings::default());
    let (id, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().inv.set(0, stack("ender_eye", 2));
    s.use_item(id, 0);
    assert!(eyes(&s).is_empty() && s.players[&id].inv.slots[0].count == 2, "a superflat world without strongholds keeps the eye");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The twelve frames of a portal around the 3x3 at (x0..x0+2, y, z0..z0+2), facing in.
fn ring(x0: i32, y: i32, z0: i32) -> Vec<([i32; 3], &'static str)> {
    let mut v = Vec::new();
    for i in 0..3 {
        v.push(([x0 + i, y, z0 - 1], "south"));
        v.push(([x0 + i, y, z0 + 3], "north"));
        v.push(([x0 - 1, y, z0 + i], "east"));
        v.push(([x0 + 3, y, z0 + i], "west"));
    }
    v
}

#[test]
fn the_twelfth_eye_opens_the_end_portal() {
    let mut s = sim("eye_portal");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, -4.5]);
    let frames = ring(0, -60, 0);
    for (i, (p, facing)) in frames.iter().enumerate() {
        let eye = if i == 0 { "false" } else { "true" };
        s.set_block_flags(*p, st("end_portal_frame", &[("facing", facing), ("eye", eye)]), fl::CLIENTS);
    }
    s.players.get_mut(&id).unwrap().inv.set(0, stack("ender_eye", 5));
    let last = frames[0].0;
    // A frame that has its eye takes no more.
    s.use_item_on(id, 0, frames[1].0[0], frames[1].0[1], frames[1].0[2], 1, [0.5, 1.0, 0.5], false);
    assert_eq!(s.players[&id].inv.slots[0].count, 5);
    let _ = drain(&mut rx);
    s.use_item_on(id, 0, last[0], last[1], last[2], 1, [0.5, 1.0, 0.5], false);
    assert!(kind::get_bool(s.bs(last), "eye"), "the eye went in");
    assert_eq!(s.players[&id].inv.slots[0].count, 4);
    let portal = st("end_portal", &[]);
    for x in 0..3 {
        for z in 0..3 {
            assert_eq!(s.bs([x, -60, z]), portal, "portal at {x} {z}");
        }
    }
    assert_eq!(s.bs([-1, -60, -1]), st("air", &[]), "only inside the ring");
    let evs = drain(&mut rx);
    assert!(evs.iter().any(|e| matches!(&**e, Event::LevelEvent { java: 1503, .. })), "the fill event");
    assert!(evs.iter().any(|e| matches!(&**e, Event::GlobalLevelEvent { java: 1038, pos: [1, -60, 1], .. })), "the portal's sound from its middle");
    assert!(evs.iter().any(|e| matches!(&**e, Event::LevelSound { name: "block.end_portal.spawn", pos: [1.5, -59.0, 1.5], .. })), "and Bedrock's");
}

#[test]
fn eleven_eyes_or_a_frame_facing_out_open_nothing() {
    let mut s = sim("eye_partial");
    let (id, _rx) = join(&mut s, [0.5, -60.0, -4.5]);
    let frames = ring(0, -60, 0);
    for (i, (p, facing)) in frames.iter().enumerate() {
        // The first is empty, the second faces out.
        let eye = if i == 0 { "false" } else { "true" };
        let facing = if i == 2 { "north" } else { facing };
        s.set_block_flags(*p, st("end_portal_frame", &[("facing", facing), ("eye", eye)]), fl::CLIENTS);
    }
    s.players.get_mut(&id).unwrap().inv.set(0, stack("ender_eye", 5));
    let last = frames[0].0;
    s.use_item_on(id, 0, last[0], last[1], last[2], 1, [0.5, 1.0, 0.5], false);
    assert!(kind::get_bool(s.bs(last), "eye"));
    assert_eq!(s.bs([1, -60, 1]), st("air", &[]), "no portal while a frame faces the wrong way");
}
