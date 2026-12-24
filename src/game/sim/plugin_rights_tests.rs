//! Bans, the allow list, operators and settings as plugins ask for them (`plugin_rights.rs`), and
//! the example plugin `sheriff`.

use super::environment_tests::join;
use super::interact_tests::Rx;
use super::plugin_news_tests::console;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::plugin::{self as pl, Ev, Host, News};

/// Anna and Bodo, each from an address of their own.
fn world(name: &str) -> (TestSim, [(i32, Rx); 2]) {
    let mut s = sim(name);
    let both = [("Anna", 7), ("Bodo", 8)].map(|(name, last)| {
        let (id, rx) = join(&mut s, [last as f64, -60.0, 0.5]);
        s.players.get_mut(&id).unwrap().snap.name = name.into();
        let uuid = s.players[&id].snap.uuid;
        s.cmd.admin.remember(uuid, name);
        s.cmd.ips.insert(id, std::net::IpAddr::from([203, 0, 113, last]));
        (id, rx)
    });
    (s, both)
}

/// Why a player was sent away, if they were.
fn sent_away(rx: &mut Rx) -> Option<String> {
    std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| if let Event::Kick(why) = &*e { Some(why.to_plain()) } else { None })
}

/// What plugins are to be told, in a few words.
fn news(s: &mut Sim) -> Vec<String> {
    let say = |n| match n {
        News::Ban(b, lifted) => Some(format!("{} {}", b.name, if lifted { "free" } else { "banned" })),
        News::Allow(who, on) => Some(format!("{} {}", who.name, if on { "allowed" } else { "not allowed" })),
        News::Operator(who, was) => Some(format!("{} {was} to {}", who.name, who.level)),
        _ => None,
    };
    std::mem::take(&mut s.plugins.news).into_iter().filter_map(say).collect()
}

#[test]
fn plugins_ban_players_and_addresses() {
    let (mut s, [(anna, mut ra), (bodo, mut rb)]) = world("rights_bans");
    let uuid = s.players[&anna].snap.uuid;
    assert_eq!(s.player_address(anna).as_deref(), Some("203.0.113.7"));
    for (who, seconds, wrong) in [("Anna", Some(0), "at least"), ("", None, "no player's name"), ("a\nb", None, "no player's name")] {
        assert!(s.add_ban(who, None, seconds, "x".into()).unwrap_err().contains(wrong));
    }
    assert!(s.bans().is_empty() && sent_away(&mut ra).is_none());

    // A player, for an hour: they read why, and until when.
    let ban = s.add_ban("anna", Some("griefing".into()), Some(3600), "sheriff".into()).unwrap();
    assert_eq!((ban.who.as_str(), ban.name.as_str(), ban.address, ban.source.as_str()), (uuid.to_string().as_str(), "Anna", false, "sheriff"));
    assert_eq!(ban.until.unwrap() - ban.created, 3600);
    let why = sent_away(&mut ra).unwrap();
    assert!(why.contains("griefing") && why.contains("removed"), "{why}");
    assert!(s.cmd.admin.login_refusal(uuid, "Anna", None, false).is_some());
    for who in ["ANNA", &uuid.to_string()] {
        assert_eq!(s.get_ban(who).unwrap().reason.as_deref(), Some("griefing"));
    }
    // Once more is another one, and no second.
    s.add_ban(&uuid.to_string(), None, None, "sheriff".into()).unwrap();
    assert!(matches!(&s.bans()[..], [b] if b.until.is_none() && b.reason.is_none()));
    assert!(s.lift_ban("Anna") && !s.lift_ban("Anna") && s.bans().is_empty());
    assert!(s.cmd.admin.login_refusal(uuid, "Anna", None, false).is_none());

    // An address, and everybody who plays from there.
    sent_away(&mut ra);
    let ban = s.add_ban(" 203.0.113.8 ", Some("a proxy".into()), None, "sheriff".into()).unwrap();
    assert!(ban.address && ban.who == "203.0.113.8" && ban.until.is_none());
    assert!(sent_away(&mut rb).unwrap().contains("a proxy") && sent_away(&mut ra).is_none());
    assert!(s.get_ban("203.0.113.8").is_some() && s.get_ban("203.0.113.9").is_none() && s.get_ban("Bodo").is_none());
    assert!(s.lift_ban("203.0.113.8") && s.bans().is_empty());
    assert_eq!(s.player_address(bodo + 100), None);

    // Nobody knows this name where accounts are checked.
    s.cmd.admin.settings.online_mode = true;
    assert!(s.add_ban("Stranger", None, None, "x".into()).unwrap_err().contains("give their UUID"));
    let stranger = "069a79f4-44e9-4726-a5be-fca90e38aaf5";
    assert_eq!(s.add_ban(stranger, None, None, "x".into()).unwrap().who, stranger);
}

#[test]
fn plugins_change_who_may_come_in_and_who_may_do_what() {
    let (mut s, [(anna, _ra), (_, mut rb)]) = world("rights_lists");
    assert_eq!((s.set_allowed("Anna", true), s.set_allowed("anna", true)), (Ok(true), Ok(false)));
    assert!(matches!(&s.allow_list()[..], [k] if k.name == "Anna" && k.online == Some(anna)));
    // The list counts for those who are here, too, if the server says so.
    s.cmd.admin.settings.enforce_whitelist = true;
    s.set_server_setting("sheriff", "use_allowlist", "true").unwrap();
    assert!(sent_away(&mut rb).is_some() && s.cmd.admin.settings.white_list);
    assert_eq!((s.set_allowed("Anna", false), s.set_allowed("Anna", false)), (Ok(true), Ok(false)));

    assert!(s.set_operator("Anna", 5).is_err() && s.operators().is_empty());
    s.set_operator("Anna", 3).unwrap();
    assert!(matches!(&s.operators()[..], [o] if o.name == "Anna" && o.level == 3 && !o.when_full));
    s.set_operator("Anna", 0).unwrap();
    s.set_operator("Anna", 0).unwrap();
    assert!(s.operators().is_empty());
}

#[test]
fn plugins_read_and_change_settings() {
    let (mut s, _players) = world("rights_settings");
    assert!(s.server_setting("max_players").is_some_and(|n| n.parse::<u32>().is_ok()));
    assert!(["nonsense", "max_players/set", ""].iter().all(|name| s.server_setting(name).is_none()));
    for (name, value) in [("max_players", "33"), ("difficulty", "hard"), ("motd", "Come \"in\""), ("allow_flight", "true"), ("game_mode", "adventure")] {
        s.set_server_setting("sheriff", name, value).unwrap();
        assert_eq!(s.server_setting(name).as_deref(), Some(value));
    }
    assert_eq!((s.s.max_players, s.s.difficulty, s.s.gamemode), (33, 3, 2));
    let wrong = [
        ("max_players", "-1", "from 0 on"),
        ("max_players", "many", "from 0 on"),
        ("view_distance", "99", "from 2 to 32"),
        ("allow_flight", "yes", "true or false"),
        ("difficulty", "deadly", "peaceful, easy, normal, hard"),
        ("colour", "red", "no setting"),
        ("difficulty/set", "easy", "no setting"),
    ];
    for (name, value, why) in wrong {
        let said = s.set_server_setting("sheriff", name, value).unwrap_err();
        assert!(said.contains(why), "{name}: {said}");
    }
    assert_eq!((s.s.max_players, s.s.difficulty), (33, 3));
}

/// Commands and the management protocol change the same lists: whoever does it, plugins hear of it once.
#[test]
fn plugins_hear_of_bans_and_operators() {
    let (mut s, _players) = world("rights_news");
    console(&mut s, "ban Anna");
    assert!(news(&mut s).is_empty(), "nobody asked for it");
    console(&mut s, "pardon Anna");
    [Ev::Ban, Ev::Allow, Ev::Operator].into_iter().for_each(|ev| s.plugins.want(ev));
    for line in ["ban Anna rude", "ban Anna rude", "pardon Anna", "ban-ip 203.0.113.99", "pardon-ip 203.0.113.99"] {
        console(&mut s, line);
    }
    assert_eq!(news(&mut s), ["Anna banned", "Anna free", "203.0.113.99 banned", "203.0.113.99 free"]);
    for line in ["whitelist add Anna", "whitelist add Anna", "whitelist remove Anna", "op Bodo", "op Bodo", "deop Bodo"] {
        console(&mut s, line);
    }
    assert_eq!(news(&mut s), ["Anna allowed", "Anna not allowed", "Bodo 0 to 4", "Bodo 4 to 0"]);
}

#[test]
fn the_sheriff_keeps_order() {
    let (mut s, [(anna, mut ra), (bodo, mut rb)]) = world("rights_sheriff");
    let Some(rt) = pl::runtime_tests::load("rights_sheriff", &["sheriff"]) else { return };
    s.plugins.replace(Some(rt));
    s.with_plugins(|rt, h| rt.enable_all(h));
    console(&mut s, "op Bodo");
    let said = |s: &mut Sim, rx: &mut Rx| {
        s.plugin_tick();
        let line = |e: Arc<Event>| {
            if let Event::Message { text, .. } = &*e { plugins::strip_codes(&text.to_plain()).strip_prefix("[Sheriff] ").map(String::from) } else { None }
        };
        std::iter::from_fn(|| rx.try_recv().ok()).filter_map(line).collect::<Vec<_>>()
    };
    assert_eq!(said(&mut s, &mut rb), ["Bodo is an operator of level 4 now (was 0)"]);
    for _ in 0..2 {
        s.handle(ToGame::Command { id: bodo, line: "warn Anna too loud".into(), signed: None });
    }
    assert!(sent_away(&mut ra).is_none() && s.bans().is_empty());
    s.handle(ToGame::Command { id: bodo, line: "warn Anna very loud".into(), signed: None });
    let why = sent_away(&mut ra).unwrap();
    assert!(why.contains("Too many warnings: too loud, too loud, very loud"), "{why}");
    let ban = s.get_ban("Anna").unwrap();
    assert_eq!((ban.source.as_str(), ban.until.unwrap() - ban.created), ("Bodo", 86_400));
    assert_eq!(said(&mut s, &mut rb), ["Bodo banned Anna 1 d: Too many warnings: too loud, too loud, very loud"]);
    console(&mut s, "pardon Anna");
    assert_eq!(said(&mut s, &mut rb), ["Anna may come in again"]);
    console(&mut s, "timeout Anna 5s calm down");
    assert_eq!(s.get_ban("Anna").map(|b| b.until.unwrap() - b.created), Some(5));
    console(&mut s, "sheriff guests false");
    assert_eq!(s.server_setting("use_allowlist").as_deref(), Some("true"));
    assert!(s.players.get(&anna).is_some());
}
