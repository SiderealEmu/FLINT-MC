//! `/plugins times` (`plugin_times.rs`), with plugins that take their time.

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
    let exact: serde_json::Value = serde_json::from_str(&plugins(&mut s, "times --json")[0]).unwrap();
    let ask = &exact["plugins"]["misbehave"]["game"]["on_ask"];
    assert!(exact["ticks"] == 40 && ask[0] == 1 && (200_000..600_000).contains(&ask[1].as_u64().unwrap()) && ask[1] == ask[2], "{exact}");
    assert_eq!(plugins(&mut s, "times nobody"), ["There is no plugin nobody"]);
    // It does not take enough to be spoken of without being asked for.
    let slows = |s: &mut Sim| plugins(s, "").iter().any(|l| l.contains("of every tick: /plugins times misbehave"));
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
