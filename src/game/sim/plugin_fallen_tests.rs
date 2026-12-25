//! What a plugin that crashed had on a player's screen goes, and what others have there stays.

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::game::command_out::CmdEvent;
use crate::plugin::{self as pl, Host, content};

#[test]
fn a_plugin_that_crashed_leaves_nothing_on_the_screen() {
    let Some(rt) = pl::runtime_tests::load("fallen", &["misbehave"]) else { return };
    let mut s = sim("fallen");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let (other, _rx) = join(&mut s, [2.5, -60.0, 0.5]);
    s.plugins.replace(Some(rt));
    s.plugins.enabled = true;
    s.with_plugins(|rt, h| rt.enable_all(h));
    let _content = content::tests::with_pictures();
    for id in [id, other] {
        s.players.get_mut(&id).unwrap().has_pack = true;
    }
    let bar = pl::BossBar { title: "Bar".into(), progress: 0.5, color: pl::BarColor::Red, style: pl::BarStyle::Solid };
    let small = pl::ScreenPicture { corner: pl::ScreenCorner::Top, x: 0, y: 0, width: 1, pixels: vec![0xffff_0000], height: 1 };
    for by in ["misbehave", "good"] {
        s.set_boss_bar(by, id, "bar", &bar);
        s.show_picture(by, id, "small", &small).unwrap();
    }
    s.show_full_picture("misbehave", id, pl::FullPicture { width: 1, height: 1, scale: 1, pixels: vec![0] }).unwrap();
    s.show_full_picture("good", other, pl::FullPicture { width: 1, height: 1, scale: 1, pixels: vec![0] }).unwrap();
    s.set_sidebar("misbehave", id, "Side", &["line".into()]);
    s.hold_still("misbehave", id, true);
    s.hold_still("good", other, true);
    while rx.try_recv().is_ok() {}

    s.console_command("crash", false);
    let sc = &s.plugins.screens;
    let of = |all: Vec<&(String, String)>| all.iter().map(|k| k.0.clone()).collect::<Vec<_>>();
    assert_eq!((of(sc.bars[&id].keys().collect()), of(sc.pictures[&id].keys().collect())), (vec!["good".to_string()], vec!["good".to_string()]));
    assert_eq!((sc.full_pictures.keys().copied().collect::<Vec<_>>(), sc.sidebars.len()), (vec![other], 0));
    assert_eq!((s.players[&id].held_still, s.players[&other].held_still), (false, true));
    let mut gone = 0;
    while let Ok(e) = rx.try_recv() {
        gone += matches!(&*e, Event::Cmd(c) if matches!(**c, CmdEvent::FullPicture(None))) as u32;
    }
    assert_eq!(gone, 1);
}
