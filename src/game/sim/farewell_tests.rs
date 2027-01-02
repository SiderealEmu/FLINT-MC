//! Who is sent away, and what they and the others are told.

use super::redstone_tests::sim;
use super::*;

fn run(s: &mut Sim, c: &str) -> String {
    s.console_command(c, false).join("\n")
}

fn come(s: &mut Sim, uuid: Uuid, name: &str) -> (Result<JoinInfo, Text>, EventRx) {
    let ((tx, rx), (reply, mut told)) = (super::super::post::post(), oneshot::channel());
    s.handle(ToGame::Join { uuid, name: name.into(), edition: Edition::Java, properties: Arc::new([]), bedrock: None, skin: None, ip: None, saved: None, resume: None, tx, reply });
    (told.try_recv().unwrap().map_err(|e| e.text()), rx)
}

fn admit(s: &mut Sim, uuid: Uuid, name: &str) -> Option<String> {
    let (reply, mut told) = oneshot::channel();
    s.handle(ToGame::Admit { uuid, name: name.into(), ip: [127, 0, 0, 1].into(), reply });
    told.try_recv().unwrap().map(|t| t.to_plain())
}

/// The lines of chat, and why the player has to go.
fn heard(rx: &mut EventRx) -> Vec<String> {
    let mut out = vec![];
    while let Ok(e) = rx.try_recv() {
        match &*e {
            Event::Message { text, .. } => out.push(text.to_plain()),
            Event::Kick(why) => out.push(format!("(goes: {})", why.to_plain())),
            _ => {}
        }
    }
    out
}

#[test]
fn a_second_login_sends_the_first_away() {
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _in = threads.enter();
    let mut s = sim("second-login");
    let (ann, bob) = (Uuid::from_u128(5), Uuid::from_u128(6));
    let (first, mut old) = come(&mut s, ann, "Ann");
    let first = first.ok().unwrap().id;
    let (_, mut watcher) = come(&mut s, bob, "Bob");
    s.players.get_mut(&first).unwrap().xp_level = 7;
    (heard(&mut old), heard(&mut watcher));
    assert_eq!(admit(&mut s, ann, "Ann"), None);
    assert_eq!(heard(&mut old), ["(goes: You logged in from another location)"]);
    assert_eq!(heard(&mut watcher), ["Ann left the game"]);
    assert_eq!(s.players.total(), 1);
    // (What they have done is on file at once, too.)
    assert!(s.world.dir.join("players/stats").join(format!("{ann}.json")).exists());
    // Their connection says so too, later: that changes nothing.
    s.handle(ToGame::Leave { id: first });
    let (again, _rx) = come(&mut s, ann, "Ann");
    assert_eq!(heard(&mut watcher), ["Ann joined the game"]);
    assert_eq!(s.players[&again.ok().unwrap().id].xp_level, 7, "as they left it");
    // An account that has another name now.
    let (_, mut other) = come(&mut s, ann, "Anna");
    assert_eq!(heard(&mut watcher), ["Ann left the game", "Anna (formerly known as Ann) joined the game"]);
    assert!(!heard(&mut other).iter().any(|l| l.contains("goes")));
}

#[test]
fn who_may_not_come_in_hears_why() {
    let mut s = sim("refused");
    let ann = Uuid::from_u128(5);
    run(&mut s, "ban-ip 127.0.0.1 no");
    assert_eq!(admit(&mut s, ann, "Ann").unwrap(), "Your IP address is banned from this server.\nReason: no");
    run(&mut s, "pardon-ip 127.0.0.1");
    run(&mut s, "whitelist on");
    assert_eq!(admit(&mut s, ann, "Ann").unwrap(), "You are not white-listed on this server!");
    let (joined, _rx) = come(&mut s, ann, "Ann");
    let Err(why) = joined else { panic!("came in") };
    assert_eq!(why, Text::key("multiplayer.disconnect.not_whitelisted"));
}

/// Who played a Bedrock world alone gets what they had there when they first come in, and it waits
/// for them while they may not.
#[test]
fn what_waits_for_a_player_is_kept_until_they_are_let_in() {
    let mut s = sim("waits");
    let mut had = crate::nbt::Compound::new();
    had.insert("XpLevel", crate::nbt::Tag::Int(9));
    let mut file = crate::nbt::Compound::new();
    file.insert("name", crate::nbt::Tag::String("Ann".into()));
    file.insert("player", crate::nbt::Tag::Compound(had));
    std::fs::create_dir_all(s.world.dir.join("players")).unwrap();
    player::write_file(&s.world.dir.join("players/bedrock_owner.dat"), &file).unwrap();
    let ann = Uuid::from_u128(5);
    run(&mut s, "whitelist on");
    s.handle(ToGame::Speaks { uuid: ann, language: "de_de".into() });
    assert!(come(&mut s, ann, "Ann").0.is_err());
    assert!(s.tongues.is_empty(), "nothing is remembered of who was turned away");
    run(&mut s, "whitelist off");
    let (info, _rx) = come(&mut s, ann, "Ann");
    assert_eq!(s.players[&info.ok().unwrap().id].xp_level, 9);
}

#[test]
fn nobody_hits_items_arrows_or_themselves() {
    let mut s = sim("cheats");
    let (info, mut rx) = come(&mut s, Uuid::from_u128(5), "Ann");
    let id = info.ok().unwrap().id;
    let p = s.players.get_mut(&id).unwrap();
    p.spawn_protection = 0;
    p.snap.pos = Pos { x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: true };
    let mut hit = |s: &mut Sim, target: i32| {
        heard(&mut rx);
        s.handle(ToGame::Attack { id, target });
        heard(&mut rx).iter().any(|l| l.starts_with("(goes"))
    };
    run(&mut s, "summon arrow 1.5 -59.5 0.5 {NoGravity:1b,Tags:[near]}");
    run(&mut s, "summon arrow 30.5 -59.5 0.5 {NoGravity:1b}");
    run(&mut s, "summon snowball 1.5 -59.5 0.5 {NoGravity:1b}");
    let at = |s: &Sim, name: &str, near: bool| s.mobs.list.values().find(|m| m.t.name == name && (m.pos[0] < 10.0) == near).unwrap().id;
    let (near, far, ball) = (at(&s, "arrow", true), at(&s, "arrow", false), at(&s, "snowball", true));
    assert_eq!([near, far, ball, id, 99999].map(|t| hit(&mut s, t)), [true, false, false, true, false]);
    run(&mut s, "summon item 1.5 -59.5 0.5 {NoGravity:1b,PickupDelay:100,Item:{id:stone}}");
    let item = *s.entities.keys().next().unwrap();
    assert!(hit(&mut s, item));
    s.players.get_mut(&id).unwrap().gamemode = 3;
    assert!(!hit(&mut s, item), "spectators hit nothing");
}
