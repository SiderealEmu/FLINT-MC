//! `plugins times` (`plugin_times.rs`), with plugins that take their time.

use super::plugins::strip_codes;
use super::redstone_tests::sim;
use super::*;
use crate::plugin as pl;

fn plugins(s: &mut Sim, what: &str) -> Vec<String> {
    s.console_command(&format!("plugins {what}"), false).iter().map(|l| strip_codes(l)).collect()
}

#[test]
fn an_owner_sees_which_plugin_takes_the_time() {
    let Some(set) = pl::runtime_tests::settings_with("times", &["misbehave", "showcase", "gems"]) else { return };
    let mut s = sim("plugin-times");
    s.start_plugins(&set);
    for _ in 0..40 {
        s.run_tick();
    }
    s.console_command("ask misbehave slow 200", false);
    // 200 ms in 40 ticks: 5 of the 50 ms each of them has. (More on a busy machine.)
    let said = plugins(&mut s, "times");
    let of = |list: &[String], id: &str| list.iter().find(|l| l.starts_with(&format!("{id} "))).cloned().unwrap_or_else(|| panic!("no {id} in {list:?}"));
    let ms = |line: &str| line.split(' ').nth(1).unwrap().parse::<f64>().unwrap();
    assert!(said[0].starts_with("In the last 2 s the plugins took "), "{said:?}");
    let slow = of(&said, "misbehave");
    assert!((5.0..14.9).contains(&ms(&slow)) && slow.contains(": on_ask"), "{slow}");
    assert!(said.iter().filter(|l| l.contains("gems") || l.contains("showcase")).all(|l| !l.contains("misbehave")), "{said:?}");
    let said = plugins(&mut s, "times misbehave");
    assert!(said[0].starts_with("In the last 2 s misbehave took ") && said[1].starts_with("on_ask ") && said[1].contains(" ms a tick: 1 call, "), "{said:?}");
    let start = said.last().unwrap().strip_prefix("It took ").and_then(|l| l.strip_suffix(" ms to start")).unwrap_or_else(|| panic!("{said:?}"));
    assert!(start.parse::<f64>().is_ok_and(|t| t < 5000.0), "{start}");
    assert_eq!(plugins(&mut s, "times nobody"), ["There is no plugin nobody"]);
    // It does not take enough to be spoken of without being asked for.
    let slows =
        |s: &mut Sim| plugins(s, "").iter().any(|l| *l == "misbehave slows the game down: \"plugins times misbehave\" on the server's console says how");
    assert!(!slows(&mut s));
    for _ in 0..4 {
        s.console_command("ask misbehave slow 200", false);
    }
    assert!(slows(&mut s));
    // At twice the speed a tick has half the time.
    let part = |s: &mut Sim| plugins(s, "times misbehave")[0].split(", ").nth(1).unwrap().split('%').next().unwrap().parse::<f64>().unwrap();
    let before = part(&mut s);
    s.console_command("tick rate 40", false);
    assert!((part(&mut s) - 2.0 * before).abs() < 0.2, "{before} and {}", part(&mut s));
    // A minute later all of it is forgotten.
    for _ in 0..1200 {
        s.plugins.count_tick();
    }
    let said = plugins(&mut s, "times");
    assert!(
        said[0].starts_with("In the last minute the plugins took ") && said.iter().any(|l| l.starts_with("Next to nothing: ") && l.contains("misbehave")),
        "{said:?}"
    );
}

#[test]
fn an_author_sees_what_in_a_plugin_takes_the_time() {
    use std::time::Duration;
    let Some(set) = pl::runtime_tests::settings_with("looks", &["misbehave", "showcase"]) else { return };
    let mut s = sim("plugin-looks");
    s.start_plugins(&set);
    s.run_tick();
    assert_eq!(plugins(&mut s, "times nobody 10"), ["There is no plugin nobody"]);
    for wrong in ["0", "61", "soon"] {
        assert!(plugins(&mut s, &format!("times misbehave {wrong}"))[0].starts_with("How many seconds? From 1 to 60"), "{wrong}");
    }
    assert_eq!(plugins(&mut s, "times misbehave 10s"), ["Looking at misbehave for 10 s"]);
    assert_eq!(plugins(&mut s, "times misbehave 5"), ["Somebody is looking at misbehave already"]);
    s.console_command("ask misbehave slow 300", false);
    s.run_tick();
    assert!(s.plugins.looked().is_empty(), "it is not over yet");
    s.plugins.looks[0].1 -= Duration::from_secs(10);
    let (id, sight) = s.plugins.looked().pop().unwrap();
    let sight = sight.unwrap();
    assert_eq!((sight.times.len(), sight.times[0].1.calls), (1, 1));
    // (The clock beats a thousand times a second, far less often on a busy machine: GitHub's Macs came to 33 here.)
    assert!((5..400).contains(&sight.beats), "{} beats", sight.beats);
    let said: Vec<String> = super::plugin_times::found_told(&id, &sight).iter().map(|l| strip_codes(l)).collect();
    assert!(said[0].starts_with("misbehave took ") && said[0].ends_with(" ms of each tick: on_ask 100%"), "{said:?}");
    assert!(said[1].contains(" of that was the server at work for it") && said[2].ends_with(" was its own code"), "{said:?}");
    // What it asks of the server has a name.
    s.console_command("plugins times misbehave 1", false);
    s.console_command("ask misbehave slow 80", false);
    s.console_command("ask misbehave nosy 300", false);
    s.plugins.looks[0].1 -= Duration::from_secs(1);
    let sight = s.plugins.looked().pop().unwrap().1.unwrap();
    // (For the shortest of the calls the clock has no name, and on a busy machine those are many: GitHub's Windows had
    // twice as many of them.)
    let named = |s: &pl::Sight| s.most(&s.server).into_iter().find(|(name, _)| !name.is_empty()).unwrap_or_default();
    let most = named(&sight);
    assert!(most.0 == "dimensions" && most.1 > 0.1 && sight.server_part() < 1.0, "{:?}", sight.most(&sight.server));
    // The longer one of the two calls is told by itself.
    let (what, took, longest) = sight.longest.as_ref().unwrap();
    assert!(what.name() == "on_ask" && took.as_millis() >= 300 && longest.beats < sight.beats && named(longest).0 == "dimensions");
    let said = super::plugin_times::found_told("misbehave", &sight);
    assert!(said.iter().any(|l| strip_codes(l).starts_with("The longest call took ") && l.contains(" for on_ask: ") && l.contains("dimensions ")), "{said:?}");
    // A plugin that has the console asked is told nothing: it could show it in the game.
    let told = pl::Host::run_quietly(&mut *s, "plugins times");
    assert!(format!("{told:?}").contains("on the server's console") && !format!("{told:?}").contains(" ms"), "{told:?}");
    // Nobody looks any more. The next one may, and hears of it when the plugin was loaded again.
    assert_eq!(plugins(&mut s, "times misbehave 1"), ["Looking at misbehave for 1 s"]);
    s.plugins.looks[0].1 -= Duration::from_secs(1);
    let sight = s.plugins.looked().pop().unwrap().1.unwrap();
    assert_eq!(super::plugin_times::found_told("misbehave", &sight), ["misbehave did next to nothing meanwhile: 0.00 ms"]);
}
