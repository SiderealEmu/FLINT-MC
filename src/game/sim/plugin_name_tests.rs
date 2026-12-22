//! Words to click on, names above heads and the server list entry of plugins
//! (`plugin_names.rs`), as everyone's clients are told of them.

use super::command_out::CmdEvent;
use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::plugin::{Click, Host, MessagePart, NameTag, TextColour};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn console(s: &mut Sim, line: &str) {
    s.console_command(line, false);
}

/// What a client was told about names since the last time: teams as `method name prefix
/// colour who-sees who-is-pushed members`, and finished names.
fn told(rx: &mut Rx) -> Vec<String> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::Cmd(c) => {
                if let CmdEvent::Team { name, method, info, members } = &**c {
                    let mut line = format!("{method} {name}");
                    if let Some(i) = info {
                        line += &format!(" {:?} {} {} {}", i.prefix.to_plain(), i.color, i.nametag, i.collision);
                    }
                    v.push(if members.is_empty() { line } else { format!("{line} {members:?}") });
                }
            }
            Event::ShownName { id, name } => v.push(format!("{id} is {name:?}")),
            Event::ListOrder { order, .. } => v.push(format!("order {order}")),
            Event::Message { text, .. } => v.push(text.to_legacy()),
            _ => {}
        }
    }
    v
}

fn tag(prefix: &str, colour: Option<TextColour>) -> NameTag {
    NameTag { prefix: prefix.into(), suffix: String::new(), colour, hidden: false }
}

#[test]
fn a_name_tag_is_a_team_of_ones_own_on_java() {
    let mut s = sim("names-tag");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    s.set_name_tag(a, Some(tag("[VIP] ", Some(TextColour::Gold)))).unwrap();
    assert_eq!(told(&mut rb), ["0 flint:p1000 \"[VIP] \" 6 0 0 [\"p1000\"]", "1000 is Some(\"§6[VIP] §r§6p1000§r\")"]);
    assert_eq!(s.name_tag(a), Some(tag("[VIP] ", Some(TextColour::Gold))));
    // The same again is no news; another one changes the team.
    s.set_name_tag(a, Some(tag("[VIP] ", Some(TextColour::Gold)))).unwrap();
    assert!(told(&mut rb).is_empty());
    s.set_name_tag(a, Some(NameTag { hidden: true, ..tag("", None) })).unwrap();
    assert_eq!(told(&mut rb), ["2 flint:p1000 \"\" 16 1 0", "1000 is Some(\"\")"]);
    s.set_name_tag(a, None).unwrap();
    assert_eq!(told(&mut rb), ["1 flint:p1000", "1000 is None"]);
    assert!(s.set_name_tag(77, None).is_err());
}

#[test]
fn the_rules_of_a_real_team_stay_with_a_name_tag() {
    let mut s = sim("names-team");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    for line in [
        "team add red",
        "team modify red nametagVisibility hideForOtherTeams",
        "team modify red collisionRule pushOwnTeam",
        "team modify red color red",
        "team add blue",
        "team join blue p1001",
    ] {
        console(&mut s, line);
    }
    told(&mut rb);
    // Bedrock is told of real teams too, name by name.
    console(&mut s, "team join red p1000");
    assert_eq!(told(&mut rb), ["3 red [\"p1000\"]", "1000 is Some(\"§cp1000§r\")"]);
    console(&mut s, "team modify red prefix \"R \"");
    assert_eq!(told(&mut rb).last().unwrap(), "1000 is Some(\"§cR §r§cp1000§r\")");
    // On another team one does not see the name (1), but is pushed (0).
    s.set_name_tag(a, Some(tag("* ", None))).unwrap();
    assert_eq!(told(&mut rb), ["0 flint:p1000 \"* \" 12 1 0 [\"p1000\"]", "1000 is Some(\"§c* §r§cp1000§r\")"]);
    // On the same team it is the other way round. The client is never told to take a tagged
    // player off a team it does not have them on: Java leaves the server over that.
    console(&mut s, "team join red p1001");
    let news = told(&mut rb);
    assert!(news.contains(&"2 flint:p1000 \"* \" 12 0 1".to_string()), "{news:?}");
    console(&mut s, "team leave p1000");
    let news = told(&mut rb);
    assert!(!news.iter().any(|l| l.starts_with("4 ")), "{news:?}");
    assert_eq!(news, ["2 flint:p1000 \"* \" 16 0 0", "1000 is Some(\"* §rp1000\")"]);
    console(&mut s, "team join blue p1000");
    assert!(!told(&mut rb).iter().any(|l| l.starts_with("3 ")));
    // Without the tag they are on their real team again.
    s.set_name_tag(a, None).unwrap();
    assert_eq!(told(&mut rb), ["1 flint:p1000", "3 blue [\"p1000\"]", "1000 is None"]);
    console(&mut s, "team modify blue nametagVisibility never");
    assert_eq!(told(&mut rb), ["2 blue \"\" 16 1 0", "1000 is Some(\"\")"]);
}

#[test]
fn who_comes_later_sees_name_tags_and_who_leaves_loses_theirs() {
    let mut s = sim("names-join");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    s.set_name_tag(a, Some(tag("[A] ", None))).unwrap();
    s.set_list_order(a, 5);
    assert_eq!(s.players[&a].snap.list_order, 5);
    console(&mut s, "team add red");
    console(&mut s, "team join red p1001");
    let (b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    s.join_with_team(b);
    s.tags_join(b);
    assert_eq!(told(&mut rb), ["0 flint:p1000 \"[A] \" 16 0 0 [\"p1000\"]"], "and nothing about it before");
    assert_eq!(s.players[&b].team.as_deref(), Some("red"));
    s.players.get_mut(&b).unwrap().snap.edition = Edition::Bedrock;
    s.set_name_tag(a, Some(tag("[B] ", None))).unwrap();
    assert_eq!(told(&mut rb), ["1000 is Some(\"[B] §rp1000\")"], "Bedrock knows no teams");
    // The plugins stop: everything is as it was.
    s.plugin_names_clear();
    assert_eq!(told(&mut rb), ["1 flint:p1000", "1000 is None", "order 0"]);
}

#[test]
fn words_to_click_on_are_spelled_out_where_nobody_can_click() {
    let mut s = sim("names-words");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    s.players.get_mut(&b).unwrap().snap.edition = Edition::Bedrock;
    let parts = [MessagePart { text: "Fancy a duel?".into(), hover: None, click: Some(Click::RunCommand("duel".into())) }];
    s.broadcast_parts(&parts);
    assert_eq!(told(&mut ra), ["Fancy a duel?"]);
    assert_eq!(told(&mut rb), ["Fancy a duel?§r §7(/duel)§r"]);
    s.send_parts(a, &parts).unwrap();
    assert_eq!((told(&mut ra).len(), told(&mut rb).len()), (1, 0));
    assert!(s.send_parts(77, &parts).is_err());
}

#[test]
fn the_server_list_says_what_a_plugin_wants() {
    let mut s = sim("names-list");
    let c = s.cmd.control.clone();
    let entry = |c: &crate::game::Control| {
        let e = c.list_entry(3);
        let (one, two) = e.lines();
        (one.to_string(), two.map(String::from), e.online, e.max_players)
    };
    assert_eq!(entry(&c), ("A Minecraft Server".into(), None, 3, 20));
    s.set_server_list(Some(crate::game::Listing { motd: Some("One\nTwo".into()), max_players: Some(4), ..Default::default() }));
    assert_eq!(entry(&c), ("One".into(), Some("Two".into()), 3, 4));
    s.plugin_names_clear();
    assert_eq!(entry(&c), ("A Minecraft Server".into(), None, 3, 20));
}
