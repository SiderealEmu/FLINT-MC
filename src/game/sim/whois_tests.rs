//! Whom a typed name means: players who have never been here, those the whitelist turned away, and
//! Bedrock players, whose names may have blanks and be a Java player's too.

use super::commands::admin::offline_uuid;
use super::redstone_tests::{TestSim, sim};
use super::*;
use std::io::{BufRead, BufReader, Write};

/// A stand-in for Mojang's service: it knows Notch and jeb_, counts who asks, and `down` has no
/// time for anybody.
fn mojang(down: bool) -> (String, Arc<parking_lot::Mutex<Vec<String>>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", l.local_addr().unwrap());
    let asked = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let log = asked.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { return };
            let mut r = BufReader::new(c.try_clone().unwrap());
            let mut first = String::new();
            let _ = r.read_line(&mut first);
            let mut line = String::new();
            while r.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let name = first.split(' ').nth(1).unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
            assert!(first.starts_with("GET /minecraft/profile/lookup/name/"), "{first}");
            log.lock().push(name.clone());
            let known = [("notch", "Notch", NOTCH), ("jeb_", "jeb_", "853c80ef3c3749fdaa49938b674adae6")].into_iter().find(|k| k.0 == name);
            let (status, body) = match known {
                _ if down => ("503 Service Unavailable", String::new()),
                Some((_, name, id)) => ("200 OK", format!("{{\"id\":\"{id}\",\"name\":\"{name}\"}}")),
                None => ("404 Not Found", "{\"errorMessage\":\"Couldn't find any profile with that name\"}".to_string()),
            };
            let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    (at, asked)
}

const NOTCH: &str = "069a79f444e94726a5befca90e38aaf5";

fn online(name: &str, down: bool) -> (TestSim, Arc<parking_lot::Mutex<Vec<String>>>) {
    let mut s = sim(name);
    let (at, asked) = mojang(down);
    s.cmd.admin.settings.online_mode = true;
    s.cmd.admin.settings.services_server = at;
    (s, asked)
}

/// Send a command as somebody at RCON does, without waiting for what comes of it.
fn send(s: &mut Sim, line: &str) -> oneshot::Receiver<Vec<String>> {
    let (reply, told) = oneshot::channel();
    s.handle(ToGame::ServerCommand { line: line.into(), rcon: true, reply });
    told
}

/// What a command says, once it has been run.
fn hear(s: &mut Sim, mut told: oneshot::Receiver<Vec<String>>) -> String {
    for _ in 0..2000 {
        if let Ok(out) = told.try_recv() {
            return out.join("\n");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        s.prof_tick_start();
    }
    panic!("no answer");
}

fn run(s: &mut Sim, line: &str) -> String {
    let told = send(s, line);
    hear(s, told)
}

fn admit(s: &mut Sim, uuid: Uuid, name: &str) -> bool {
    let (reply, mut told) = oneshot::channel();
    s.handle(ToGame::Admit { uuid, name: name.into(), ip: [127, 0, 0, 1].into(), reply });
    told.try_recv().unwrap().is_none()
}

/// The UUID of a Bedrock account (as `bedrock::auth` makes it).
fn xbox(xuid: &str) -> Uuid {
    crate::bedrock::auth::uuid_from_xuid(xuid)
}

#[test]
fn mojang_knows_who_has_never_been_here() {
    let (mut s, asked) = online("whois-java", false);
    let notch = Uuid::parse_str(NOTCH).unwrap();
    assert_eq!(run(&mut s, "whitelist on"), "Whitelist is now turned on");
    assert_eq!(run(&mut s, "whitelist add notch"), "Added Notch to the whitelist");
    assert!(admit(&mut s, notch, "Notch") && !admit(&mut s, Uuid::from_u128(4 << 76), "Other"));
    // Now he is known: nobody is asked again, whatever is done with him.
    assert_eq!(run(&mut s, "op NOTCH"), "Made Notch a server operator");
    assert_eq!(run(&mut s, "whitelist remove Notch"), "Removed Notch from the whitelist");
    assert_eq!(*asked.lock(), ["notch"]);
    // Nobody's name: asked for each time, as vanilla does; no name at all: never.
    assert_eq!(run(&mut s, "op nobody_here"), "That player does not exist");
    assert_eq!(run(&mut s, "op nobody_here"), "That player does not exist");
    assert_eq!(run(&mut s, "op a_name_that_is_far_too_long"), "That player does not exist");
    assert_eq!(*asked.lock(), ["notch", "nobody_here", "nobody_here"]);
    // `/execute` knows them too, and a ban.
    assert_eq!(run(&mut s, "execute in the_nether run ban jeb_ too good"), "Banned jeb_: too good");
    assert!(!admit(&mut s, Uuid::parse_str("853c80ef3c3749fdaa49938b674adae6").unwrap(), "jeb_"));
    // The file has them for a month.
    let file = std::fs::read_to_string(s.cmd.admin.dir().join("usercache.json")).unwrap();
    let days = (super::commands::admin::date_secs(serde_json::from_str::<serde_json::Value>(&file).unwrap()[0]["expiresOn"].as_str().unwrap()).unwrap() - super::commands::admin::now_secs()) / 86400;
    assert!((29..=30).contains(&days), "{days}");
    // Names change: after that time it is asked for again.
    s.cmd.admin.cache.iter_mut().for_each(|k| k.until = 0);
    assert_eq!(run(&mut s, "deop Notch"), "Made Notch no longer a server operator", "(who is on the list is known)");
    assert_eq!(asked.lock().len(), 4);
    assert_eq!(run(&mut s, "op Notch"), "Made Notch a server operator");
    assert_eq!(asked.lock().len(), 5);
}

#[test]
fn commands_wait_their_turn() {
    let (mut s, _) = online("whois-order", false);
    let first = send(&mut s, "whitelist add Notch");
    let mut second = send(&mut s, "whitelist list");
    assert!(second.try_recv().is_err(), "it was typed after the other");
    // The console does not wait for somebody else. (Its answers are in the log already.)
    let (reply, mut told) = oneshot::channel();
    s.handle(ToGame::ServerCommand { line: "whitelist list".into(), rcon: false, reply });
    assert!(told.try_recv().unwrap().is_empty());
    assert_eq!(hear(&mut s, first), "Added Notch to the whitelist");
    assert_eq!(hear(&mut s, second), "There are 1 whitelisted player(s): Notch");
    // The management server's calls wait as well.
    let (reply, mut told) = oneshot::channel();
    s.handle(ToGame::Management { method: "allowlist/add", param: Some(serde_json::json!([{"name": "Jeb_"}, {"name": "nobody_here"}])), conn: 1, reply });
    let list = loop {
        s.prof_tick_start();
        match told.try_recv() {
            Ok(r) => break r.unwrap(),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(5)),
        }
    };
    assert!(list.contains("jeb_") && list.contains("Notch") && !list.contains("nobody_here"), "{list}");
    // A function does not: it hears that somebody is asked, and the next time it is known.
    let now = |s: &mut Sim| s.console_command("op jeb_", false).join("\n");
    s.cmd.admin.cache.clear();
    assert_eq!(now(&mut s), "Mojang is being asked who jeb_ is. Please try again in a moment");
    assert_eq!(run(&mut s, "op jeb_"), "Made jeb_ a server operator");
}

#[test]
fn no_answer_is_told() {
    let (mut s, _) = online("whois-down", true);
    assert_eq!(run(&mut s, "op Notch"), "Mojang did not answer who Notch is. Please try again in a moment");
    // Who has been here is known without.
    s.cmd.admin.remember(Uuid::parse_str(NOTCH).unwrap(), "Notch");
    s.cmd.admin.cache[0].until = 0;
    assert_eq!(run(&mut s, "op Notch"), "Made Notch a server operator");
    // A Bedrock player who knocked may be somebody else than the Java player of that name.
    run(&mut s, "whitelist on");
    assert!(!admit(&mut s, xbox("2535400000000009"), "Jeb_"));
    assert_eq!(run(&mut s, "whitelist add Jeb_"), "Mojang did not answer who Jeb_ is. Please try again in a moment");
    assert!(run(&mut s, "whitelist add bedrock:Jeb_").starts_with("Added Jeb_ to the whitelist"));
}

#[test]
fn bedrock_players_are_let_in_by_name() {
    let (mut s, asked) = online("whois-bedrock", false);
    let (two, steve, notch) = (xbox("2535400000000001"), xbox("2535400000000002"), xbox("2535400000000003"));
    run(&mut s, "whitelist on");
    assert_eq!(run(&mut s, "whitelist add \"Two Words\""), "That player does not exist");
    for (uuid, name) in [(two, "Two Words"), (steve, "Steve1"), (notch, "Notch")] {
        assert!(!admit(&mut s, uuid, name));
    }
    // Whoever knocked is known, with quotes and without.
    assert_eq!(run(&mut s, "whitelist add \"Two Words\""), "Added Two Words to the whitelist");
    assert!(admit(&mut s, two, "Two Words"));
    assert_eq!(run(&mut s, "/whitelist remove two words"), "Removed Two Words from the whitelist");
    assert!(!admit(&mut s, two, "Two Words"));
    assert_eq!(run(&mut s, "whitelist add Two Words"), "Added Two Words to the whitelist");
    assert_eq!(run(&mut s, "op Two Words"), "Made Two Words a server operator");
    assert_eq!(run(&mut s, "ban Two Words was rude"), "Banned Two Words: was rude");
    assert!(!admit(&mut s, two, "Two Words"));
    assert_eq!(run(&mut s, "pardon \"two words\""), "Unbanned Two Words");
    assert_eq!(*asked.lock(), [""; 0], "such names are nobody's at Mojang");
    // A name that could be a Java player's: Mojang is asked first. There is none, so it is this one.
    assert_eq!(run(&mut s, "whitelist add steve1"), "Added Steve1 to the whitelist\n(This is the Bedrock player Steve1. A Java player of that name is java:Steve1.)");
    // There is one: nobody is let in by mistake.
    assert_eq!(run(&mut s, "whitelist add Notch"), "There are two players called Notch. Type java:Notch or bedrock:Notch");
    assert!(!admit(&mut s, notch, "Notch"));
    assert_eq!(s.cmd.admin.typed_name(notch, "Notch"), "bedrock:Notch");
    assert!(run(&mut s, "whitelist add bedrock:Notch").starts_with("Added Notch to the whitelist"));
    assert!(admit(&mut s, notch, "Notch") && !admit(&mut s, Uuid::parse_str(NOTCH).unwrap(), "Notch"));
    // Nobody becomes an operator by having the name of somebody on Java.
    assert_eq!(run(&mut s, "op steve1"), "Steve1 is a Bedrock player here. If you mean them, type bedrock:Steve1. A Java player of that name is java:Steve1");
    assert_eq!(s.cmd.admin.level(steve, "Steve1"), 0);
    assert!(run(&mut s, "op bedrock:Steve1").starts_with("Made Steve1 a server operator"));
    assert_eq!(s.cmd.admin.level(steve, "Steve1"), 4);
    assert_eq!(run(&mut s, "whitelist add java:Notch"), "Added Notch to the whitelist");
    assert!(admit(&mut s, Uuid::parse_str(NOTCH).unwrap(), "Notch"));
    // Both are on the list now.
    assert_eq!(run(&mut s, "whitelist remove notch"), "There are two players called notch. Type java:notch or bedrock:notch");
    assert_eq!(run(&mut s, &format!("whitelist remove {notch}")), "Removed Notch from the whitelist");
    assert!(!admit(&mut s, notch, "Notch") && admit(&mut s, Uuid::parse_str(NOTCH).unwrap(), "Notch"));
    // Names with a blank hold scores and belong to teams.
    run(&mut s, "scoreboard objectives add o dummy");
    assert_eq!(run(&mut s, "scoreboard players set \"Two Words\" o 5"), "Set [o] for Two Words to 5");
    assert_eq!(run(&mut s, "scoreboard players get \"Two Words\" o"), "Two Words has 5 [o]");
}

/// Offline mode: an account is made of its name, and vanilla makes that of a typed one in lower
/// case, which is nobody's. Here it is whoever comes with the name.
#[test]
fn offline_names_work_before_anybody_came() {
    let mut s = sim("whois-offline");
    s.cmd.admin.settings.online_mode = false;
    run(&mut s, "whitelist on");
    assert_eq!(run(&mut s, "whitelist add Steve"), "Added steve to the whitelist");
    assert_eq!(run(&mut s, "op Alex"), "Made alex a server operator");
    let (steve, alex) = (offline_uuid("Steve"), offline_uuid("Alex"));
    assert!(admit(&mut s, steve, "Steve") && admit(&mut s, alex, "Alex"));
    assert_eq!(s.cmd.admin.level(alex, "Alex"), 4);
    assert_eq!(run(&mut s, "ban steve"), "Banned steve: Banned by an operator.");
    assert!(!admit(&mut s, steve, "Steve"));
    // Who was turned away is meant with their own account.
    assert!(!admit(&mut s, offline_uuid("Bob"), "Bob"));
    assert_eq!(run(&mut s, "whitelist add bob"), "Added Bob to the whitelist");
    assert!(admit(&mut s, offline_uuid("Bob"), "Bob"));
    assert_eq!(run(&mut s, "deop Alex"), "Made alex no longer a server operator");
    assert_eq!(s.cmd.admin.level(alex, "Alex"), 0);
}
