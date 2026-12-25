//! Lines and words that plugins draw into the world for one player (plugin_drawings.rs).

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::plugin::{Dimension, Drawing, DrawingShape, Vec3};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 { x, y, z }
}

fn line(name: &str, length: f64) -> Drawing {
    let shape = DrawingShape::Line(v(length, -59.0, 0.0));
    Drawing { name: name.into(), dimension: Dimension::Overworld, at: v(0.0, -59.0, 0.0), shape, color: 0xff_0000, through_blocks: false, lasts: None }
}

/// What a client hears: the number and the lines of what is drawn, and `-` before what goes.
fn heard(rx: &mut Rx) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        let Event::Drawings(news) = &*e else { continue };
        out.extend(news.drawn.iter().map(|d| format!("{}: {}{}", d.number, d.lines.len(), d.words.as_ref().map_or("", |w| &w.1))));
        out.extend(news.gone.iter().map(|n| format!("-{n}")));
    }
    out
}

#[test]
fn drawings_come_and_go() {
    let mut s = sim("drawings");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    s.plug_draw("one", a, &[line("way", 5.0), Drawing { shape: DrawingShape::Text("Here".into()), ..line("words", 0.0) }]).unwrap();
    s.plug_draw("two", a, &[line("way", 50.0)]).unwrap();
    assert_eq!(heard(&mut ra), ["1: 1", "2: 0Here", "3: 2"]);
    // As it is, nothing has to be told; what is different keeps its number.
    s.plug_draw("one", a, &[line("way", 5.0)]).unwrap();
    assert!(heard(&mut ra).is_empty());
    s.plug_draw("one", a, &[line("way", 70.0)]).unwrap();
    assert_eq!(heard(&mut ra), ["1: 3"]);
    // Of two with the same name it is the later one.
    s.plug_draw("one", a, &[line("twice", 1.0), line("twice", 40.0)]).unwrap();
    assert_eq!(heard(&mut ra), ["4: 2"]);
    s.plug_erase("one", a, Some(&["way".into(), "nothing".into()]));
    assert_eq!(heard(&mut ra), ["-1"]);
    // One plugin is gone, then all.
    s.plug_erase("one", a, None);
    assert_eq!(heard(&mut ra), ["-4", "-2"]);
    s.plug_draw("one", b, &[line("way", 5.0)]).unwrap();
    assert_eq!(heard(&mut rb), ["1: 1"]);
    s.plugin_screens_clear();
    assert_eq!((heard(&mut ra), heard(&mut rb)), (vec!["-3".to_string()], vec!["-1".to_string()]));
    assert!(s.players[&a].drawings.all.is_empty());
    assert!(s.plug_draw("one", -7, &[line("way", 5.0)]).is_err());
}

#[test]
fn drawings_last_as_long_as_they_are_to() {
    let mut s = sim("drawings-last");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let lasting = |name, ticks| Drawing { lasts: Some(ticks), ..line(name, 1.0) };
    s.plug_draw("p", a, &[lasting("short", 3), lasting("long", 6), line("ever", 1.0)]).unwrap();
    heard(&mut ra);
    let mut gone = Vec::new();
    for tick in 1..=10 {
        s.run_tick();
        gone.extend(heard(&mut ra).into_iter().map(|g| (tick, g)));
        if tick == 4 {
            // It is to stay longer now, and that is nothing its client has to know.
            s.plug_draw("p", a, &[lasting("long", 5)]).unwrap();
        }
    }
    assert_eq!(gone.iter().map(|g| g.1.as_str()).collect::<Vec<_>>(), ["-1", "-2"]);
    assert_eq!(gone[1].0 - gone[0].0, 6, "{gone:?}");
}

#[test]
fn drawings_are_seen_in_their_dimension() {
    let mut s = sim("drawings-there");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let there = |name| Drawing { dimension: Dimension::Nether, ..line(name, 1.0) };
    s.plug_draw("p", a, &[line("here", 1.0), there("there")]).unwrap();
    assert_eq!(heard(&mut ra), ["1: 1"]);
    s.change_dimension(a, Dim::Nether, Pos { x: 0.5, y: 60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    assert_eq!(heard(&mut ra), ["2: 1"]);
    // One that moves out of their dimension goes, and the other way round.
    s.plug_draw("p", a, &[line("there", 1.0), there("here")]).unwrap();
    assert_eq!(heard(&mut ra), ["1: 1", "-2"]);
    s.change_dimension(a, Dim::Overworld, Pos { x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    assert_eq!(heard(&mut ra), ["2: 1"]);
}

#[test]
fn nobody_is_shown_too_many_drawings() {
    let mut s = sim("drawings-many");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let many: Vec<Drawing> = (0..256).map(|i| line(&format!("{i}"), 1.0)).collect();
    s.plug_draw("p", a, &many).unwrap();
    assert_eq!(heard(&mut ra).len(), 256);
    // One more is too many, of whichever plugin; another look for one that is there is fine.
    assert!(s.plug_draw("q", a, &[line("one", 1.0)]).unwrap_err().contains("257 drawings"));
    s.plug_draw("p", a, &[line("7", 2.0)]).unwrap();
    assert_eq!(heard(&mut ra), ["8: 1"]);
    // All or none: the first of these would do.
    s.plug_erase("p", a, None);
    heard(&mut ra);
    assert!(s.plug_draw("p", a, &[line("near", 1.0), Drawing { at: v(-20_000.0, 0.0, 0.0), ..line("far", 0.0) }]).is_err());
    let lots: Vec<Drawing> = (0..14).map(|i| Drawing { at: v(-9_000.0, -59.0, 0.0), ..line(&format!("{i}"), 900.0) }).collect();
    assert!(s.plug_draw("p", a, &lots).unwrap_err().contains("lines"));
    assert!(heard(&mut ra).is_empty() && s.players[&a].drawings.all.is_empty());
}
