//! Words in texts (`plugin_words.rs`), groups of players as plugins see them, and lines of chat as
//! a plugin wants them. The example plugin `bank` has words of its own, `board` shows them.

use super::environment_tests::join;
use super::interact_tests::Rx;
use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::plugin::perms::Permissions;
use crate::plugin::{self as pl, Host};

/// A flat world with these plugins and two players, Anna on Java and Bodo on Bedrock. (None: the
/// example plugins are not built.)
fn world(name: &str, plugins: &[&str]) -> Option<(TestSim, [(i32, Rx); 2])> {
    let mut s = sim(name);
    let both = [("Anna", Edition::Java, 4.5), ("Bodo", Edition::Bedrock, -3.5)].map(|(name, edition, x)| {
        let (id, rx) = join(&mut s, [x, -60.0, 0.5]);
        let p = s.players.get_mut(&id).unwrap();
        (p.snap.name, p.snap.edition) = (name.into(), edition);
        let uuid = p.snap.uuid;
        s.cmd.admin.remember(uuid, name);
        (id, rx)
    });
    if !plugins.is_empty() {
        s.plugins.replace(Some(pl::runtime_tests::load(name, plugins)?));
        s.plugins.enabled = true;
        s.with_plugins(|rt, h| rt.enable_all(h));
    }
    Some((s, both))
}

fn fill(s: &mut Sim, text: &str, about: Option<i32>) -> String {
    s.words_told(Some(text), about).join("\n")
}

fn heard(rx: &mut Rx) -> Vec<Arc<Event>> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[test]
fn the_games_own_words() {
    let (mut s, [(anna, _ra), (bodo, _rb)]) = world("words_own", &[]).unwrap();
    s.players.get_mut(&anna).unwrap().health = 12.3;
    let uuid = s.players[&anna].snap.uuid;
    for (text, about, says) in [
        ("{player} ({player.edition}): {player.x} {player.y} {player.z} in {player.world}", Some(bodo), "Bodo (Bedrock): -4 -60 0 in overworld"),
        ("{player.health}/{player.max-health} {player.food} {player.level} {player.mode}", Some(anna), "13/20 20 0 survival"),
        ("{player.uuid}", Some(anna), uuid.to_string().as_str()),
        // Nobody in particular, and somebody who is not there.
        ("[{player}] [{player|nobody}] {server.online}", None, "[] [nobody] 2"),
        ("[{player}] [{player|nobody}]", Some(77), "[] [nobody]"),
        ("{player.team}{player.team|no team} {player.score:kills|0} {player.prefix|-}", Some(anna), "no team 0 -"),
        ("{player.group} {player.statistic:custom/jump} {player.statistic:custom} {player.statistic:custom/none|?}", Some(anna), "default 0  ?"),
        ("{server.weather} {server.tps} {server.version}", None, &format!("clear 20.0 {}", crate::java::VERSION_NAME)),
        ("{player.nose} {server} {bank.balance|0} {bank.balance}", Some(anna), "{player.nose} {server} 0 {bank.balance}"),
    ] {
        assert_eq!(fill(&mut s, text, about), says, "{text}");
    }
    Host::set_time_of_day(&mut *s, Some(7750), None).unwrap();
    assert_eq!(fill(&mut s, "{server.time}", None), "13:45");
    s.console_command("scoreboard objectives add kills dummy", false);
    s.console_command("scoreboard players set Anna kills 7", false);
    s.console_command("team add reds", false);
    s.console_command("team join reds Anna", false);
    assert_eq!(fill(&mut s, "{player.score:kills} {player.team}", Some(anna)), "7 reds");
    // Who is hidden is not given away by a number.
    Host::hide_player(&mut *s, bodo, None);
    s.plugin_tick();
    assert_eq!([Some(anna), Some(bodo), None].map(|p| fill(&mut s, "{server.online}", p)), ["1", "2", "1"]);
    // Every word that is listed is one.
    for w in s.known_words() {
        assert_ne!(Host::word(&mut *s, &w.name, "", Some(anna)), pl::fill::Said::Unknown, "{}", w.name);
    }
}

#[test]
fn owners_say_things_about_groups_and_players() {
    let (mut s, [(anna, _ra), (bodo, _rb)]) = world("words_groups", &[]).unwrap();
    s.plugins.enabled = true;
    s.plugins.perms = Permissions::load(s.cmd.admin.dir());
    let mut perm = |s: &mut Sim, line: &str| s.console_command(&format!("perm {line}"), false).join("\n");
    assert!(perm(&mut s, "group vip set prefix \"&6[VIP] \"").contains("The prefix of group vip is"));
    perm(&mut s, "group default set prefix &7");
    perm(&mut s, "player Anna group add vip");
    assert_eq!([anna, bodo].map(|p| fill(&mut s, "{player.prefix}{player}", Some(p))), ["§6[VIP] Anna", "§7Bodo"]);
    perm(&mut s, "player Anna set prefix [the first & only] ");
    perm(&mut s, "player Anna set title.long Baker of bread");
    assert_eq!(fill(&mut s, "{player.prefix} {player.value:title.long} {player.value} {player.group}", Some(anna)), "[the first & only] Baker of bread  vip");
    assert!(perm(&mut s, "player Anna").contains("title.long \"Baker of bread"));
    assert!(perm(&mut s, "group vip set Prefix x").contains("no name for it"));
    assert!(perm(&mut s, "player Anna unset prefix").contains("any more") && perm(&mut s, "player Anna unset prefix").contains("no prefix"));
    // It is all there after a restart.
    let kept = Permissions::load(s.cmd.admin.dir());
    assert_eq!((&kept.groups, &kept.players), (&s.plugins.perms.groups, &s.plugins.perms.players));
    assert!(perm(&mut s, "group vip delete").contains("is gone") && perm(&mut s, "group vip delete").contains("no group vip"));
    assert_eq!(fill(&mut s, "{player.prefix}{player.group}", Some(anna)), "§7default");
}

/// Ranks and permissions for a while, from an owner and from a plugin.
#[test]
fn what_is_given_for_a_while_ends() {
    let (mut s, [(anna, mut ra), (bodo, _rb)]) = world("words_for_a_while", &[]).unwrap();
    s.plugins.enabled = true;
    s.plugins.perms = Permissions::load(s.cmd.admin.dir());
    let perm = |s: &mut Sim, line: &str| s.console_command(&format!("perm {line}"), false).join("\n");
    let time = |s: &Sim, id: i32| s.has_permission(id, "minecraft.command.time");
    perm(&mut s, "group vip add minecraft.command.time");
    let said = perm(&mut s, "player Anna group add vip for 30d");
    assert!(said.contains("Anna has group vip for 30 days (until 20") && time(&s, anna), "{said}");
    let said = perm(&mut s, "player Bodo add minecraft.command.time for 1h30m");
    assert!(said.contains("for 90 minutes") && time(&s, bodo), "{said}");
    // So much longer, or anew.
    // (36 full days are left once a second has passed since the first.)
    let said = perm(&mut s, "player Anna group add vip for +1w");
    assert!(["36", "37"].iter().any(|n| said.contains(&format!("now has group vip for {n} days"))), "{said}");
    assert!(perm(&mut s, "player Anna group add vip for 2d").contains("now has group vip for 2 days"));
    let told = perm(&mut s, "player Anna");
    assert!(told.contains("groups vip (for ") && told.contains(" more), default"), "{told}");
    for (line, why) in [
        ("player Anna group add vip for ever", "no time"),
        ("player Anna group add vip for 0d", "no time"),
        ("player Anna group add vip for 40000d", "no time"),
        ("player Anna group add default for 2d", "Every player"),
        ("player Anna add Not!one for 2d", "not a permission"),
    ] {
        assert!(perm(&mut s, line).contains(why), "{line}: {}", perm(&mut s, line));
    }
    // It is all there after a restart.
    let kept = Permissions::load(s.cmd.admin.dir());
    assert_eq!(&kept.players, &s.plugins.perms.players);
    // A plugin sees it, and may have it end now. What else it changes leaves the time alone.
    let uuid = s.players[&anna].snap.uuid.to_string();
    let vip = pl::Grant::Group("vip".into());
    let list = s.endings(&uuid);
    let left = list[0].1 as i64 - now_secs();
    assert!(list.len() == 1 && matches!(&list[0].0, pl::Grant::Group(g) if g == "vip") && (172_790..=172_800).contains(&left), "{list:?}");
    let me = s.member(&uuid).unwrap();
    s.set_member(pl::GroupMember { groups: vec!["friends".into(), "vip".into()], ..me }).unwrap();
    assert_eq!(s.endings(&uuid).len(), 1);
    let ticks = |s: &mut Sim| {
        for _ in 0..20 {
            s.tick += 1;
            s.plugin_tick();
            s.perms_settle();
        }
    };
    ticks(&mut s);
    heard(&mut ra);
    assert!(time(&s, anna));
    s.set_ending(&uuid, vip.clone(), Some(now_secs() as u64)).unwrap();
    ticks(&mut s);
    assert!(!time(&s, anna) && time(&s, bodo) && s.member(&uuid).unwrap().groups == ["friends"]);
    assert!(heard(&mut ra).iter().any(|e| matches!(**e, Event::Commands { .. })), "their list of commands follows");
    assert!(s.endings(&uuid).is_empty() && s.set_ending(&uuid, vip, None).is_err_and(|e| e.contains("does not have group vip")));
    // Given again without a time it is theirs for good, and nothing for a while comes over that.
    perm(&mut s, "player Bodo add minecraft.command.time");
    assert!(perm(&mut s, "player Bodo add minecraft.command.time for 1h").contains("for good"));
    assert!(s.plugins.perms.end(i64::MAX).is_empty() && time(&s, bodo));
}

#[test]
fn plugins_see_and_change_groups() {
    let (mut s, [(anna, mut ra), (bodo, _rb)]) = world("words_group_calls", &[]).unwrap();
    s.plugins.enabled = true;
    s.plugins.perms = Permissions::load(s.cmd.admin.dir());
    let uuid = s.players[&anna].snap.uuid.to_string();
    let group = |name: &str, permissions: &[&str]| pl::PlayerGroup {
        name: name.into(),
        permissions: permissions.iter().map(|p| p.to_string()).collect(),
        parents: vec![],
        values: vec![("prefix".into(), format!("<{name}> "))],
    };
    assert_eq!(s.groups().iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["default"]);
    assert!(!s.has_permission(anna, "minecraft.command.time"));
    s.set_group(group("helpers", &["minecraft.command.time", "minecraft.command.time", "-gems.give"])).unwrap();
    s.set_group(pl::PlayerGroup { parents: vec!["helpers".into()], ..group("judges", &[]) }).unwrap();
    let nobody = s.member(&uuid).unwrap();
    s.set_member(pl::GroupMember { groups: vec!["judges".into(), "default".into()], ..nobody.clone() }).unwrap();
    assert!(s.has_permission(anna, "minecraft.command.time") && !s.has_permission(bodo, "minecraft.command.time"));
    let me = s.member(&uuid).unwrap();
    assert_eq!((me.name.as_str(), &me.groups[..], s.value_of(&uuid, "prefix").as_deref()), ("Anna", &["judges".to_string()][..], Some("<judges> ")));
    assert_eq!(s.groups().iter().find(|g| g.name == "helpers").unwrap().permissions, ["minecraft.command.time", "-gems.give"]);
    // It is saved, and players' lists of commands follow, once the plugins had their turn.
    heard(&mut ra);
    s.perms_settle();
    assert!(heard(&mut ra).iter().any(|e| matches!(**e, Event::Commands { .. })));
    assert!(Permissions::load(s.cmd.admin.dir()).groups.contains_key("judges"));
    s.set_value(&uuid, "prefix", Some("§cBoss ")).unwrap();
    s.perms_settle();
    assert!(!heard(&mut ra).iter().any(|e| matches!(**e, Event::Commands { .. })), "a prefix gives nobody a command");
    assert_eq!(s.value_of(&uuid, "prefix").as_deref(), Some("§cBoss "));
    // (What may change all the time is written down now and then.)
    let kept = |s: &Sim| Permissions::load(s.cmd.admin.dir()).players[&Uuid::parse_str(&uuid).unwrap()].values.len();
    assert_eq!(kept(&s), 0);
    for _ in 0..100 {
        s.tick += 1;
        s.plugin_tick();
    }
    assert_eq!(kept(&s), 1);
    // What cannot be.
    for (wrong, why) in [
        (s.set_group(group("Big Ones", &[])), "no name of a group"),
        (s.set_group(group("a", &["gems give"])), "not a permission"),
        (s.set_group(pl::PlayerGroup { parents: vec!["a".into()], ..group("a", &[]) }), "itself"),
        (s.set_value(&uuid, "prefix", Some("a\nb")), "one line"),
        (s.set_value(&uuid, "Prefix", Some("a")), "no name of a value"),
        (s.set_value("Anna", "prefix", None), "UUID"),
        (s.set_member(pl::GroupMember { uuid: "x".into(), ..nobody }), "UUID"),
    ] {
        assert!(wrong.as_ref().is_err_and(|e| e.contains(why)), "{wrong:?}, not {why}");
    }
    assert!(s.remove_group("helpers") && !s.remove_group("helpers"));
    assert!(!s.has_permission(anna, "minecraft.command.time"));
}

#[test]
fn plugins_have_words_for_one_another() {
    let Some((mut s, [(anna, mut ra), (bodo, _rb)])) = world("words_plugins", &["bank", "board"]) else { return };
    // The bank opens an account when it is asked for one.
    assert_eq!(fill(&mut s, "{player}: {bank.balance}, {bank.balance:x|none}", Some(anna)), "Anna: 100, 100");
    assert_eq!(fill(&mut s, "{bank.richest} {bank.richest:2|nobody} {bank.richest:x|?} {bank.gold}", None), "Anna (100) nobody ? {bank.gold}");
    // By what the plugin offers, and not by what it does not.
    assert_eq!(fill(&mut s, "{economy.balance} {economy.none} {economy} {economybalance}", Some(bodo)), "100 {economy.none} {economy} {economybalance}");
    let told = s.words_told(None, None).join("\n");
    assert!(told.contains("{player}") && told.contains("§e{bank.balance}§r how many coins the player has"), "{told}");

    // The board shows what the bank knows, without having heard of it.
    s.with_plugins(|rt, h| {
        let p = h.player(anna).unwrap();
        rt.on_join(h, &p)
    });
    let shown = &s.plugins.screens.sidebars[&anna];
    assert_eq!((shown.title.as_str(), &shown.lines[..2]), ("§6§lWelcome", &["§7Name: §fAnna".to_string(), "§7Coins: §f100".into()][..]));

    // And a line of chat stands as its owner wants it.
    s.console_command("perm group vip set prefix &6[VIP]&r ", false);
    s.console_command("perm player Bodo group add vip", false);
    heard(&mut ra);
    s.handle(ToGame::Chat { id: bodo, msg: "I like {message} and {player}".into(), signed: None });
    let lines: Vec<String> = heard(&mut ra).iter().filter_map(|e| if let Event::ChatLine(l) = &**e { Some(l.text().to_plain()) } else { None }).collect();
    assert_eq!(lines, ["§6[VIP]§r§fBodo§7: §fI like {message} and {player}"]);
}
