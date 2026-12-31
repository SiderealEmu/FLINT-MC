//! What plugins do to one player's sight and compass, and the noises they make for sculk
//! (`plugin_sights.rs`).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::game::command_out::{CmdEvent, ForBedrock};
use crate::plugin::deeds::Deed;
use crate::plugin::{self as pl, Host};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn told<T>(rx: &mut Rx, what: impl Fn(&Event) -> Option<T>) -> Vec<T> {
    std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| what(&e)).collect()
}

/// (The dimension and block a compass points at.)
fn compass(e: &Event) -> Option<Option<(Dim, [i32; 3])>> {
    let Event::Cmd(e) = e else { return None };
    if let CmdEvent::Compass(to) = &**e { Some(to.as_ref().map(|t| (t.dim, t.pos))) } else { None }
}

fn distances(e: &Event) -> Option<Option<i32>> {
    if let Event::Distances { own, .. } = e { Some(*own) } else { None }
}

#[test]
fn a_compass_and_a_view_of_ones_own() {
    let mut s = sim("sights-own");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_other, mut others) = join(&mut s, [2.5, -60.0, 0.5]);
    told(&mut rx, |_| None::<()>);
    told(&mut others, |_| None::<()>);
    let to = pl::BlockPos { dimension: pl::Dimension::Nether, x: 100, y: 40, z: -7 };
    s.set_compass(id, Some(to));
    s.set_compass(id, None);
    assert_eq!(told(&mut rx, compass), [Some((Dim::Nether, [100, 40, -7])), None]);
    s.set_view_distance(id, Some(4));
    s.set_view_distance(id, Some(4));
    s.set_view_distance(id, Some(6));
    assert_eq!(told(&mut rx, distances), [Some(4), Some(6)], "only when it is another");
    // It is still theirs when the server's own changes.
    let Event::Distances { view, own, .. } = s.distances_for(&s.players[&id]) else { panic!() };
    assert_eq!((view, own), (s.s.view_distance, Some(6)));
    s.set_view_distance(id, None);
    assert_eq!(told(&mut rx, distances), [None]);
    assert_eq!((told(&mut others, compass).len(), told(&mut others, distances).len()), (0, 0));

    // And they are gone with the plugin.
    s.set_compass(id, Some(to));
    s.set_view_distance(id, Some(3));
    s.shake_camera(id, 1.0, 100);
    for deed in [Deed::Compass(id), Deed::View(id), Deed::Shaking(id)] {
        s.plugin_did("scout", deed, true);
    }
    told(&mut rx, |_| None::<()>);
    s.plugin_gone("scout");
    let undone = told(&mut rx, |e| Some((compass(e), distances(e))).filter(|t| *t != (None, None)));
    assert!(undone.contains(&(Some(None), None)) && undone.contains(&(None, Some(None))), "{undone:?}");
    assert!(s.plugins.shaking.is_empty() && s.players[&id].own_view.is_none());
}

#[test]
fn a_view_that_shakes_and_what_fills_it() {
    let mut s = sim("sights-shake");
    let (java, mut on_java) = join(&mut s, [0.5, -60.0, 0.5]);
    let (bedrock, mut on_bedrock) = join(&mut s, [2.5, -60.0, 0.5]);
    s.players.get_mut(&bedrock).unwrap().snap.edition = Edition::Bedrock;
    let tilts = |e: &Event| matches!(e, Event::HurtTilt { .. }).then_some(());
    let mut run = |s: &mut Sim, strength: f32| {
        told(&mut on_java, tilts);
        s.shake_camera(java, strength, 40);
        for _ in 0..60 {
            s.tick += 1;
            s.plugin_shaking_tick();
        }
        told(&mut on_java, tilts).len()
    };
    let many = [0.5, 1.0, 3.0].map(|strength| run(&mut s, strength));
    assert_eq!(many, [4, 7, 13], "in two seconds");
    assert!(s.plugins.shaking.is_empty(), "it is over");
    // It can be stopped.
    s.shake_camera(java, 1.0, 40);
    s.shake_camera(java, 0.0, 0);
    assert!(s.plugins.shaking.is_empty());

    let shakes = |e: &Event| {
        let Event::Cmd(e) = e else { return None };
        if let CmdEvent::ForBedrock(ForBedrock::Shake { stop, intensity, seconds, .. }) = &**e { Some((*stop, *intensity, *seconds)) } else { None }
    };
    told(&mut on_bedrock, shakes);
    s.shake_camera(bedrock, 1.5, 30);
    s.shake_camera(bedrock, 0.0, 0);
    assert_eq!(told(&mut on_bedrock, shakes), [(true, 0.0, 0.0), (false, 1.5, 1.5), (true, 0.0, 0.0)]);
    assert!(s.plugins.shaking.is_empty(), "their game does it by itself");

    let fills = |e: &Event| match e {
        Event::GameEvent { event: 10, .. } => Some("ghost"),
        Event::Totem { id } if *id == java => Some("totem"),
        _ => None,
    };
    s.show_screen_effect(java, pl::ScreenEffect::ElderGuardian);
    s.show_screen_effect(java, pl::ScreenEffect::Totem);
    assert_eq!(told(&mut on_java, fills), ["ghost", "totem"]);
    assert!(told(&mut on_bedrock, fills).is_empty());
}

#[test]
fn sculk_hears_what_plugins_make() {
    let mut s = sim("sights-sculk");
    let (id, _rx) = join(&mut s, [5.5, -60.0, 0.5]);
    s.command_setblock([0, -60, 0], "sculk_sensor");
    (0..5).for_each(|_| s.run_tick());
    let at = |x: f64| pl::Location { dimension: pl::Dimension::Overworld, x, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 };
    assert!(s.make_vibration(at(3.5), "sneeze", None).unwrap_err().contains("sneeze"));
    let active = |s: &Sim| s.prop([0, -60, 0], "sculk_sensor_phase") == "active";
    // Too far away.
    s.make_vibration(at(20.5), "explode", None).unwrap();
    (0..30).for_each(|_| s.run_tick());
    assert!(!active(&s));
    s.make_vibration(at(4.5), "minecraft:explode", Some(id)).unwrap();
    (0..8).for_each(|_| s.run_tick());
    assert!(active(&s));
}

/// Particles go to those within 32 blocks, or 512 when they are to be seen from afar: then whatever
/// a player's game is set to.
#[test]
fn particles_near_and_from_afar() {
    let mut s = sim("sights-particles");
    let mut hearers: Vec<_> = [0.5, 100.5, 700.5].map(|x| join(&mut s, [x, -60.0, 0.5])).into_iter().collect();
    hearers.iter_mut().for_each(|(_, rx)| drop(told(rx, |_| None::<()>)));
    let at = pl::Location { dimension: pl::Dimension::Overworld, x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0 };
    let shown = |far| pl::Particles { particle: "minecraft:flame", at, count: 5, spread: pl::Vec3 { x: 0.0, y: 0.0, z: 0.0 }, speed: 0.1, far };
    let mut seen = |s: &mut Sim, far, only: Option<usize>| -> Vec<Vec<bool>> {
        let only = only.map(|i| hearers[i].0);
        s.spawn_particle(shown(far), only.as_slice().first().map(std::slice::from_ref)).unwrap();
        let forced = |e: &Event| match e {
            Event::Cmd(e) => {
                if let CmdEvent::Particle { force, .. } = &**e {
                    Some(*force)
                } else {
                    None
                }
            }
            _ => None,
        };
        hearers.iter_mut().map(|(_, rx)| told(rx, forced)).collect()
    };
    assert_eq!(seen(&mut s, false, None), [vec![false], vec![], vec![]]);
    assert_eq!(seen(&mut s, true, None), [vec![true], vec![true], vec![]]);
    assert_eq!(seen(&mut s, true, Some(1)), [vec![], vec![true], vec![]]);
}
