//! What the anti-cheat finds wrong, as the example plugin `staff` tells of it, and players it
//! has everything of go through.

use super::guard_tests::{Client, client};
use super::*;
use crate::game::guard::{Act, Wrong};
use crate::plugin as pl;

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// A client, and somebody of the staff who stands `far` away from it.
fn watched(name: &str, far: f64) -> Option<(Client, i32, Rx)> {
    let mut c = client(name);
    let (staff, rx) = c.other([0.5, -60.0, 0.5 - far]);
    let s = &mut c.t;
    let p = &s.players[&staff].snap;
    let (uuid, name_of) = (p.uuid, p.name.clone());
    s.cmd.admin.remember(uuid, &name_of);
    s.console_command(&format!("op {name_of}"), false);
    s.plugins.replace(Some(pl::runtime_tests::load(name, &["staff"])?));
    s.plugins.enabled = true;
    s.with_plugins(|rt, h| rt.enable_all(h));
    Some((c, staff, rx))
}

/// What was said since the last time that begins with a player's name.
fn said(c: &mut Client, rx: &mut Rx) -> Vec<String> {
    c.t.plugin_tick();
    let line = |e: Arc<Event>| if let Event::Message { text, .. } = &*e { Some(plugins::strip_codes(&text.to_plain())) } else { None };
    std::iter::from_fn(|| rx.try_recv().ok()).filter_map(line).filter(|l| l.starts_with('p')).collect()
}

#[test]
fn staff_hear_what_is_wrong_with_a_player_and_may_trust_them() {
    let Some((mut c, staff, mut rx)) = watched("plugin-guard-blows", 4.3) else { return };
    let name = c.me().snap.name.clone();
    said(&mut c, &mut rx);
    // Three blows from too far away: the third time is news, and more of it is not.
    for _ in 0..6 {
        assert!(!c.hits(staff));
        c.waits(1);
    }
    let news = said(&mut c, &mut rx);
    assert!(
        matches!(&news[..], [a] if a.starts_with(&format!("{name} hits from too far away: ")) && a.ends_with("the reach is 3.0 [Look] [Trust]")),
        "{news:?}"
    );
    let asks = |c: &mut Client, line: &str| c.t.handle(ToGame::Command { id: staff, line: line.into(), signed: None });
    asks(&mut c, "suspects");
    assert_eq!(said(&mut c, &mut rx), [format!("{name}: long arms (6 times)")]);
    // Whom they trust hits as far as they like, and nobody counts it.
    asks(&mut c, &format!("trust {name}"));
    said(&mut c, &mut rx);
    for _ in 0..4 {
        assert!(c.hits(staff));
        c.waits(1);
    }
    assert_eq!((c.wrong(Wrong::Reach), said(&mut c, &mut rx).len()), (6, 0));
    asks(&mut c, &format!("trust {name} off"));
    assert!(!c.hits(staff));
}

#[test]
fn a_trusted_player_flies_and_is_not_put_back_later() {
    let Some((mut c, staff, mut rx)) = watched("plugin-guard-moves", 20.0) else { return };
    let name = c.me().snap.name.clone();
    // Only watched, staff hear of it all the same.
    c.t.s.guard.movement = Act::Watch;
    let rise = |c: &mut Client| {
        let (to, back) = ([c.at[0] + 0.1, c.at[1] + 0.3, c.at[2]], c.back);
        c.says(to, false);
        if c.back == back {
            c.at = to;
        }
    };
    (0..60).for_each(|_| rise(&mut c));
    let news = said(&mut c, &mut rx);
    assert!(c.back == 0 && news.len() == 1 && news[0].contains("stays up in the air") && news[0].contains("(it goes through)"), "{news:?}");
    c.t.s.guard.movement = Act::Correct;
    c.t.handle(ToGame::Command { id: staff, line: format!("trust {name}"), signed: None });
    let count = c.wrong(Wrong::Flight);
    (0..60).for_each(|_| rise(&mut c));
    assert_eq!((c.back, c.wrong(Wrong::Flight)), (0, count));
    // Once they are not trusted any more, they are put back to where they were, not to where it began.
    let up = c.at[1];
    c.t.handle(ToGame::Command { id: staff, line: format!("trust {name} off"), signed: None });
    (0..30).for_each(|_| rise(&mut c));
    let (back, y) = (c.back, c.me().feet()[1]);
    assert!(back > 0 && y > up - 12.0, "{back} times, {y} and {up}");
}
