//! What a player sees brought nearer by plugins (`plugin_zoom.rs`).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::game::command_out::{CameraWord, CmdEvent, ForBedrock};
use crate::game::zoom::SPYGLASS;
use crate::plugin::Host;
use crate::plugin::deeds::Deed;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn told<T>(rx: &mut Rx, what: impl Fn(&Event) -> Option<T>) -> Vec<T> {
    std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|e| what(&e)).collect()
}

/// By how much a Java client narrows the view of who walks at `speed`, told this.
fn view(speed: f32) -> impl Fn(&Event) -> Option<f32> {
    move |e| if let Event::Flight(f) = e { Some(((speed / f.wire_walk() + 1.0) / 2.0 * 100.0).round() / 100.0) } else { None }
}

#[test]
fn a_java_view_comes_nearer_and_goes_back() {
    let mut s = sim("zoom-java");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    told(&mut rx, |_| None::<()>);
    s.set_zoom(id, 4.0, 5);
    s.plugin_zoom_tick();
    s.plugin_zoom_tick();
    assert_eq!(told(&mut rx, view(0.1)), [0.25], "told once");
    // Who runs sees no wider for it.
    let p = s.players.get_mut(&id).unwrap();
    p.sprinting = true;
    p.refresh_attrs();
    s.plugin_zoom_tick();
    assert_eq!(told(&mut rx, view(0.13)), [0.25]);
    s.players.get_mut(&id).unwrap().sprinting = false;
    s.players.get_mut(&id).unwrap().refresh_attrs();
    // And as ever when the plugin is gone.
    s.plugin_did("farsight", Deed::Zoom(id), true);
    s.plugin_gone("farsight");
    s.plugin_zoom_tick();
    assert_eq!(told(&mut rx, view(0.1)), [1.0]);
    s.plugin_zoom_tick();
    assert!(told(&mut rx, view(0.1)).is_empty() && s.plugins.nearer.is_empty());
    // Wherever they are, and also when all plugins stop at once.
    s.players.get_mut(&id).unwrap().snap.dim = Dim::Nether;
    s.set_spyglass(id, Some(3.0));
    s.plugin_did("farsight", Deed::Spyglass(id), true);
    s.set_zoom(id, 2.5, 0);
    s.plugin_did("farsight", Deed::Zoom(id), true);
    s.plugin_zoom_tick();
    assert_eq!(told(&mut rx, view(0.1)), [0.4]);
    s.stop_plugins(&[]);
    s.plugin_zoom_tick();
    assert_eq!(told(&mut rx, view(0.1)), [1.0]);
    assert!(s.players[&id].zoom.spyglass.is_none() && s.plugins.nearer.is_empty());
}

#[test]
fn a_bedrock_view_stops_where_its_game_does() {
    let mut s = sim("zoom-bedrock");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().snap.edition = Edition::Bedrock;
    told(&mut rx, |_| None::<()>);
    for times in [1.5, 1.5, 8.0, 1.0] {
        s.set_zoom(id, times, 10);
    }
    s.set_spyglass(id, Some(2.0));
    let angle = |e: &Event| {
        let Event::Cmd(e) = e else { return None };
        if let CmdEvent::ForBedrock(ForBedrock::Camera(CameraWord::Angle { degrees, seconds, .. })) = &**e { Some((*degrees, *seconds)) } else { None }
    };
    assert_eq!(told(&mut rx, angle), [(Some(40.0), 0.5), (Some(30.0), 0.5), (None, 0.5)]);
    assert_eq!(s.players[&id].zoom.spyglass, None);
}

#[test]
fn a_spyglass_does_less_while_it_is_looked_through() {
    let mut s = sim("zoom-spyglass");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let p = s.players.get_mut(&id).unwrap();
    p.inv.selected = 2;
    p.inv.slots[2] = ItemStack::new(*SPYGLASS, 1);
    p.inv.dirty = 0;
    told(&mut rx, |_| None::<()>);
    let spy = |e: &Event| if let Event::Spyglass { other, raised } = e { Some((*other, *raised)) } else { None };
    s.set_spyglass(id, Some(4.0));
    s.plugin_zoom_tick();
    assert_eq!(told(&mut rx, spy), [(true, None)]);
    assert_eq!(s.players[&id].inv.dirty, 1 << 2, "their game gets it anew");
    s.start_using(id, 0);
    s.plugin_zoom_tick();
    let events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert_eq!(events.iter().filter_map(|e| spy(e)).collect::<Vec<_>>(), [(true, Some(2))]);
    assert_eq!(events.iter().filter_map(|e| view(0.1)(e)).collect::<Vec<_>>(), [0.25]);
    assert!(s.looks_nearer(id));
    // It becomes the game's own while they look: it brings things as near as ever by itself.
    s.set_spyglass(id, None);
    s.plugin_zoom_tick();
    let events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert_eq!(events.iter().filter_map(|e| spy(e)).collect::<Vec<_>>(), [(false, None)]);
    assert_eq!(events.iter().filter_map(|e| view(0.1)(e)).collect::<Vec<_>>(), [1.0]);
    assert!(!s.looks_nearer(id) && s.players[&id].using.is_some());
}
