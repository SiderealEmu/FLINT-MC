//! `/stats`: who sees the server's figures, what they are, and what else is in the sidebar.

use super::commands::Origin;
use super::environment_tests::join;
use super::live_stats::Pace;
use super::redstone_tests::sim;
use super::*;
use crate::game::command_out::CmdEvent;
use crate::plugin::Host;
use std::time::{Duration, Instant};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

/// What the player was sent of the sidebar and the chat, in short.
fn told(rx: &mut Rx) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(e) = rx.try_recv() {
        out.extend(match &*e {
            Event::Message { text, .. } => Some(format!("says {}", text.to_plain())),
            Event::Cmd(c) => match &**c {
                CmdEvent::Objective { name, method, .. } => Some(format!("objective {name} {method}")),
                CmdEvent::DisplayObjective { slot, name } => Some(format!("display {slot} {name}")),
                CmdEvent::Score { holder, value, display, .. } => Some(format!("{holder} {value} {}", super::plugins::strip_codes(&display.as_ref().unwrap().to_plain()))),
                _ => None,
            },
            _ => None,
        });
    }
    out
}

fn player(s: &mut Sim) -> (i32, Rx) {
    let (id, mut rx) = join(s, [0.5, 80.0, 0.5]);
    told(&mut rx);
    (id, rx)
}

fn allow(s: &mut Sim, who: &str) {
    s.s.live_stats.who = who.into();
}

/// A second later.
fn later(s: &mut Sim) {
    std::thread::sleep(Duration::from_millis(1000));
    s.run_tick();
}

#[test]
fn ticks_are_counted_by_the_clock() {
    let begin = Instant::now();
    let at = |ms: u64| begin + Duration::from_millis(ms);
    let mut p = Pace::default();
    assert_eq!(format!("{:?}", p.told()), "Paced { rate: None, each: 0ns, worst: 0ns }");
    for i in 0..1000 {
        p.note(at(i * 50), Duration::from_millis(if i == 500 { 40 } else { 2 }));
    }
    // (The slow one was 25 seconds ago.)
    assert_eq!(format!("{:?}", p.told()), "Paced { rate: Some(20.0), each: 2ms, worst: 40ms }");
    // Ticks that take 2 ms and come late all the same: what counts is how many there are.
    for i in 0..300 {
        p.note(at(50_000 + i * 100), Duration::from_millis(2));
    }
    assert_eq!(format!("{:?}", p.told()), "Paced { rate: Some(10.0), each: 2ms, worst: 40ms }");
    p.rests();
    p.note(at(500_000), Duration::from_millis(1));
    p.note(at(500_050), Duration::from_millis(1));
    assert_eq!(format!("{:?}", p.told()), "Paced { rate: Some(20.0), each: 1ms, worst: 1ms }");
}

#[test]
fn stats_are_shown_kept_up_to_date_and_taken_away() {
    let mut s = sim("live-stats");
    allow(&mut s, "everyone");
    let (id, mut rx) = player(&mut s);
    for _ in 0..30 {
        s.run_tick();
    }
    assert!(!told(&mut rx).iter().any(|l| l.contains("live_stats")), "nobody asked");
    s.player_command(id, "stats");
    let now = told(&mut rx);
    assert_eq!(now[0], "objective flint.live_stats 0");
    let lines: Vec<&str> = now.iter().filter_map(|l| l.strip_prefix("flint.live_stats.")).collect();
    assert_eq!(lines.len(), 10, "{now:?}");
    assert!(lines[0].starts_with("00 10 TPS: ") && lines[0].ends_with(" of 20"), "{lines:?}");
    assert!(lines[1].starts_with("01 9 Tick time: ") && lines[1].ends_with(" ms of 50"), "{lines:?}");
    assert_eq!(lines[5..7], ["05 5 Players: 1", "06 4 Java 1 Bedrock 0"]);
    assert!(now.iter().any(|l| l == "display 1 flint.live_stats") && now.last().unwrap().starts_with("says The server's stats are on"), "{now:?}");
    // Not at every tick, and then only what is another line now.
    s.run_tick();
    assert_eq!(told(&mut rx), Vec::<String>::new());
    let (_, _other) = player(&mut s);
    told(&mut rx);
    later(&mut s);
    let now = told(&mut rx);
    assert!(now.contains(&"flint.live_stats.05 5 Players: 2".to_string()), "{now:?}");
    assert!(!now.iter().any(|l| l.starts_with("objective") || l.contains(" Flint ")), "{now:?}");
    s.player_command(id, "/stats");
    assert_eq!(told(&mut rx), ["objective flint.live_stats 1", "says The server's stats are off your screen."]);
    later(&mut s);
    assert!(!told(&mut rx).iter().any(|l| l.contains("live_stats")));
}

#[test]
fn stats_are_for_whom_the_settings_say() {
    let mut s = sim("live-stats-who");
    let (id, mut rx) = player(&mut s);
    let asks = |s: &mut Sim, rx: &mut Rx| {
        s.player_command(id, "stats");
        told(rx).iter().any(|l| l == "display 1 flint.live_stats")
    };
    let listed = |s: &mut Sim| s.with_cross_save(None, Edition::Java).unwrap().command("stats").is_some();
    assert!(!asks(&mut s, &mut rx) && listed(&mut s), "not an operator");
    let name = s.players.get(&id).unwrap().snap.name.to_string();
    s.console_command(&format!("op {name}"), false);
    told(&mut rx);
    assert!(asks(&mut s, &mut rx));
    // They are an operator no longer.
    s.console_command(&format!("deop {name}"), false);
    told(&mut rx);
    later(&mut s);
    assert!(told(&mut rx).contains(&"objective flint.live_stats 1".to_string()) && !s.sees_stats(id));
    // The console always gets them; RCON, plugins and commands within others do not.
    allow(&mut s, "nobody");
    let lines = s.console_command("stats", false);
    assert!(lines.len() == 10 && lines[0].starts_with("TPS: "), "{lines:?}");
    for (line, rcon) in [("stats", true), ("execute run stats", false)] {
        assert!(!s.console_command(line, rcon).iter().any(|l| l.contains("TPS")), "{line}");
    }
    assert!(!Host::run_quietly(&mut *s, "stats").unwrap_or_else(|e| vec![e]).iter().any(|l| l.contains("TPS")));
    assert!(!s.try_live_stats(Origin::Player(id), "stats"));
    let mut s = sim("live-stats-nobody");
    allow(&mut s, "nobody");
    assert!(!listed(&mut s));
}

#[test]
fn another_sidebar_waits_behind_the_stats() {
    let mut s = sim("live-stats-sidebars");
    allow(&mut s, "everyone");
    let (id, mut rx) = player(&mut s);
    s.console_command("scoreboard objectives add kills dummy", false);
    s.console_command("scoreboard objectives setdisplay sidebar kills", false);
    s.player_command(id, "stats");
    told(&mut rx);
    s.set_sidebar("menus", id, "Shop", &["one".into()]);
    assert!(!told(&mut rx).iter().any(|l| l.starts_with("display")));
    s.player_command(id, "stats");
    assert_eq!(told(&mut rx)[..2], ["objective flint.live_stats 1", "display 1 flint.sidebar"]);
    s.player_command(id, "stats");
    told(&mut rx);
    s.clear_sidebar("menus", id);
    assert_eq!(told(&mut rx), ["objective flint.sidebar 1"]);
    s.player_command(id, "stats");
    assert_eq!(told(&mut rx)[..2], ["objective flint.live_stats 1", "display 1 kills"]);
}
