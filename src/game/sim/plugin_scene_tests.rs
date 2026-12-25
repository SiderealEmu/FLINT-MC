//! Scenes that plugins show players (`plugin_scenes.rs`): the camera's way, colours over the
//! screen, and a body that does nothing meanwhile.

use super::environment_tests::join;
use super::redstone_tests::{sim, st};
use super::*;
use crate::game::command_out::{BossOp, CmdEvent};
use crate::game::scene::{Curve, Eye, Fade, Told};
use crate::plugin::{CameraShot, Dimension, Ease, Host, Location, content, pictures};
use tokio::sync::mpsc::UnboundedReceiver;

type Rx = UnboundedReceiver<Arc<Event>>;

fn place(x: f64, y: f64, z: f64, yaw: f32) -> Location {
    Location { dimension: Dimension::Overworld, x, y, z, yaw, pitch: 10.0 }
}

fn shot(at: Location, ticks: u32, stay: u32) -> CameraShot {
    CameraShot { at, ticks, ease: Ease::Linear, stay }
}

fn eye(x: f64, y: f64, z: f64, yaw: f32) -> Eye {
    Eye { pos: [x, y, z], yaw, pitch: 10.0 }
}

/// What a client hears of its camera and of the bar with the colour in these ticks.
fn told(s: &mut Sim, rx: &mut Rx, ticks: usize) -> (Vec<Told>, Vec<BossOp>, Vec<Fade>) {
    for _ in 0..ticks {
        s.tick_plugin_scenes();
    }
    let mut out = (Vec::new(), Vec::new(), Vec::new());
    while let Ok(e) = rx.try_recv() {
        let Event::Cmd(e) = &*e else { continue };
        match &**e {
            CmdEvent::Scene(t) => out.0.push(*t),
            CmdEvent::BossBar { uuid, op } if *uuid == pictures::FADE => out.1.push(op.clone()),
            CmdEvent::Fade(f) => out.2.push(*f),
            _ => {}
        }
    }
    out
}

#[test]
fn a_camera_flies_for_players_of_both_editions() {
    let mut s = sim("plugin_scene");
    let (a, mut java) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut bedrock) = join(&mut s, [4.5, -60.0, 0.5]);
    s.players.get_mut(&b).unwrap().snap.edition = Edition::Bedrock;
    s.players.get_mut(&a).unwrap().snap.pos.pitch = 10.0;
    let shots = [shot(place(20.5, -50.0, 0.5, 90.0), 2, 1), shot(place(0.5, -40.0, 9.5, 0.0), 0, 0)];
    s.move_camera("tour", a, &shots).unwrap();
    s.move_camera("tour", b, &shots).unwrap();
    let from = eye(0.5, -60.0 + s.players[&a].eye_height(), 0.5, 0.0);
    let (seen, ..) = told(&mut s, &mut java, 1);
    let [Told::Cut { id: first, eye: at, before: None }] = seen[..] else { panic!("{seen:?}") };
    assert_eq!(at, from);
    let (seen, ..) = told(&mut s, &mut java, 3);
    let half = Eye { pos: [10.5, (from.pos[1] - 50.0) / 2.0, 0.5], yaw: 45.0, pitch: 10.0 };
    assert_eq!(seen, [Told::Move { id: first, eye: half }, Told::Move { id: first, eye: eye(20.5, -50.0, 0.5, 90.0) }]);
    let (seen, ..) = told(&mut s, &mut java, 5);
    let [Told::Cut { id: second, eye: at, before: Some(before) }] = seen[..] else { panic!("{seen:?}") };
    assert!(before == first && second != first && at == eye(0.5, -40.0, 9.5, 0.0));
    assert!(s.entities.get(&first).is_none() && s.ent(second).is_none(), "nobody else hears of it");
    let at = s.camera(a).unwrap();
    assert_eq!((at.x, at.y, at.z, at.yaw, at.pitch), (0.5, -40.0, 9.5, 0.0, 10.0));

    // A Bedrock client flies by itself.
    let (seen, ..) = told(&mut s, &mut bedrock, 0);
    assert!(matches!(seen[..], [Told::Cut { .. }, Told::Fly { ticks: 2, curve: Curve::Linear, .. }, Told::Cut { .. }]), "{seen:?}");

    // Only the plugin whose scene it is ends it.
    s.release_camera("other", a);
    assert!(s.camera(a).is_some() && s.players[&a].in_scene);
    s.release_camera("tour", a);
    assert!(s.camera(a).is_none() && !s.players[&a].in_scene);
    let (seen, ..) = told(&mut s, &mut java, 3);
    assert_eq!(seen, [Told::End { id: Some(second), eyes: a }]);

    // It ends with the player's death, and when the plugins stop.
    s.players.get_mut(&b).unwrap().dead = true;
    assert!(matches!(told(&mut s, &mut bedrock, 1).0[..], [Told::End { .. }]));
    assert!(s.move_camera("tour", b, &shots).unwrap_err().contains("dead"));
    s.move_camera("tour", a, &shots).unwrap();
    s.plugin_screens_clear();
    assert!(matches!(told(&mut s, &mut java, 1).0[..], [Told::End { id: None, .. }]) && !s.players[&a].in_scene);
    s.move_camera("tour", a, &shots).unwrap();
    s.players.get_mut(&a).unwrap().snap.dim = Dim::Nether;
    assert!(matches!(told(&mut s, &mut java, 1).0[..], [Told::End { id: None, .. }]));
}

#[test]
fn scenes_that_cannot_be() {
    let mut s = sim("plugin_scene_wrong");
    let (a, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let here = place(0.0, 0.0, 0.0, 0.0);
    let mut wrong = |shots: &[CameraShot]| s.move_camera("tour", a, shots).unwrap_err();
    assert!(wrong(&[]).contains("1 to 256"));
    assert!(wrong(&vec![shot(here, 1, 1); 257]).contains("1 to 256"));
    assert!(wrong(&[shot(here, 1, 1), shot(Location { dimension: Dimension::Nether, ..here }, 1, 1)]).contains("shot 2 is in another dimension"));
    assert!(wrong(&[shot(Location { x: f64::NAN, ..here }, 1, 1)]).contains("nowhere"));
    assert!(wrong(&[shot(here, 72_001, 1)]).contains("an hour"));
    assert!(s.move_camera("tour", 9999, &[shot(here, 1, 1)]).is_err());
    assert!(s.plugins.screens.scenes.is_empty() && !s.players[&a].in_scene);
}

#[test]
fn a_body_does_nothing_in_a_scene() {
    let mut s = sim("plugin_scene_body");
    let (a, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.world.set_block(2, -60, 0, st("lever", &[("face", "floor")]));
    let used = |s: &mut Sim| {
        s.handle(ToGame::UseItemOn { id: a, hand: 0, x: 2, y: -60, z: 0, face: 1, cursor: [0.5; 3], sneaking: false, seq: 7 });
        crate::game::kind::powered(s.world.get_block(2, -60, 0))
    };
    s.move_camera("tour", a, &[shot(place(9.0, -50.0, 0.0, 0.0), 0, 0)]).unwrap();
    while rx.try_recv().is_ok() {}
    assert!(!used(&mut s));
    s.flush();
    let heard: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(heard.iter().any(|e| matches!(&**e, Event::BlockAck(7))) && heard.iter().any(|e| matches!(&**e, Event::BlockChanged { x: 2, y: -60, z: 0, .. })));
    s.players.get_mut(&a).unwrap().inv.slots[36] = ItemStack::new(crate::data::items::item_id("apple").unwrap(), 3);
    s.handle(ToGame::DropHeld { id: a, all: true });
    assert_eq!(s.players[&a].inv.slots[36].count, 3);
    let held = |s: &Sim| s.players[&a].attr(crate::game::attribute::MOVEMENT_SPEED);
    assert_eq!(held(&s), 0.0);
    s.release_camera("tour", a);
    assert!(held(&s) > 0.0 && used(&mut s));
}

#[test]
fn a_colour_covers_the_screen() {
    let mut s = sim("plugin_scene_fade");
    let (a, mut java) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut bedrock) = join(&mut s, [4.5, -60.0, 0.5]);
    s.players.get_mut(&b).unwrap().snap.edition = Edition::Bedrock;
    // Java draws it with the pack that draws pictures.
    assert!(!s.fade_screen(a, 0, [2, 1, 2]) && !s.fade_screen(9999, 0, [2, 1, 2]));
    let _content = content::tests::with_pictures();
    assert!(!s.fade_screen(a, 0, [2, 1, 2]));
    s.players.get_mut(&a).unwrap().has_pack = true;
    assert!(s.fade_screen(a, 0x12_3456, [2, 1, 2]) && s.fade_screen(b, 0x12_3456, [2, 1, 2]));
    let (_, ops, _) = told(&mut s, &mut java, 9);
    let same = |op: &BossOp, strength: u32| matches!(op, BossOp::Name(t) | BossOp::Add { name: t, .. } if *t == pictures::fade(0x12_3456, strength));
    assert!(ops.len() == 5 && matches!(ops[0], BossOp::Add { .. }) && matches!(ops[4], BossOp::Remove), "{ops:?}");
    assert!([16, 32, 16, 0].iter().zip(&ops).all(|(n, op)| same(op, *n)), "{ops:?}");
    let (_, _, fades) = told(&mut s, &mut bedrock, 0);
    assert_eq!(fades, [Fade { color: 0x12_3456, fade_in: 2, stay: 1, fade_out: 2, done: 0 }]);

    // A second one takes the first one's place.
    assert!(s.fade_screen(a, 0, [0, 1000, 0]));
    told(&mut s, &mut java, 5);
    assert!(s.fade_screen(a, 0, [0, 0, 2]));
    let (_, ops, _) = told(&mut s, &mut java, 5);
    assert!(matches!(&ops[..], [BossOp::Name(_), BossOp::Name(_), BossOp::Remove]), "{ops:?}");
    // The plugins stop: the screen is clear.
    assert!(s.fade_screen(a, 0, [0, 1000, 0]) && s.fade_screen(b, 0, [0, 1000, 0]));
    s.plugin_screens_clear();
    assert!(matches!(told(&mut s, &mut java, 5).1[..], [BossOp::Add { .. }, BossOp::Remove]));
    assert!(matches!(told(&mut s, &mut bedrock, 0).2[..], [Fade { stay: 1000, .. }, Fade { stay: 0, fade_out: 0, .. }]));
}
