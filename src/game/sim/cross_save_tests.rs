//! Linking a Java and a Bedrock account: who may, what becomes of the saves, and back again.

use super::redstone_tests::{TestSim, sim};
use super::*;
use crate::game::links::Links;
use crate::nbt::Compound;

const JAVA: Uuid = Uuid::from_u128(0xa1);
const BEDROCK: Uuid = Uuid::from_u128(0xb2);

struct Seat {
    id: i32,
    rx: EventRx,
}

/// Come in as the connections do: a Bedrock player as whom the links say.
fn try_join(s: &mut Sim, uuid: Uuid, name: &str, edition: Edition) -> Result<Seat, String> {
    let bedrock = edition == Edition::Bedrock;
    let main = s.cmd.control.links.plays_as(uuid).filter(|_| bedrock);
    let (uuid, name) = main.map_or((uuid, name.into()), |a| (a.uuid, a.name));
    let profile = bedrock.then(|| Arc::new(BedrockProfile { xuid: "2535".into(), skin: crate::bedrock::skin::SkinData::new(&[]), platform: 1, device_id: String::new(), sub: 0 }));
    let ((tx, rx), (reply, mut told)) = (crate::game::post::post(), oneshot::channel());
    let saved = player::read_file(&player::data_path(&s.world.dir, &uuid));
    s.handle(ToGame::Join { uuid, name, edition, properties: Arc::new([]), bedrock: profile, skin: None, ip: None, saved, resume: None, tx, reply });
    told.try_recv().unwrap().map(|i| Seat { id: i.id, rx }).map_err(|t| t.text().to_plain())
}

fn join(s: &mut Sim, uuid: Uuid, name: &str, edition: Edition) -> Seat {
    try_join(s, uuid, name, edition).unwrap()
}

fn java(s: &mut Sim) -> Seat {
    join(s, JAVA, "Wil", Edition::Java)
}

fn bedrock(s: &mut Sim) -> Seat {
    join(s, BEDROCK, "Wil of Box", Edition::Bedrock)
}

/// What a player was told since the last time, and why they had to go.
fn heard(p: &mut Seat) -> String {
    let mut out = vec![];
    while let Ok(e) = p.rx.try_recv() {
        match &*e {
            Event::Message { text, .. } => out.push(text.to_plain()),
            Event::Kick(why) => out.push(format!("(goes: {})", why.to_plain())),
            _ => {}
        }
    }
    out.join("\n")
}

fn say(s: &mut Sim, p: &mut Seat, line: &str) -> String {
    heard(p);
    s.player_command(p.id, line);
    s.tick_cross_save();
    heard(p)
}

fn code(s: &mut Sim, p: &mut Seat) -> String {
    let told = say(s, p, "link");
    told.strip_prefix("Your code is ").unwrap_or_else(|| panic!("{told}"))[..6].to_string()
}

/// Both in the game, five levels on Java and nine on Bedrock.
fn both(name: &str) -> (tokio::runtime::Runtime, TestSim, Seat, Seat) {
    let threads = tokio::runtime::Builder::new_multi_thread().worker_threads(1).build().unwrap();
    let _in = threads.enter();
    let mut s = sim(name);
    s.cmd.control.links.load(&s.world.dir, true);
    let (j, b) = (java(&mut s), bedrock(&mut s));
    s.players.get_mut(&j.id).unwrap().xp_level = 5;
    s.players.get_mut(&b.id).unwrap().xp_level = 9;
    s.award_custom(j.id, crate::game::stats::custom::JUMP, 50);
    s.award_custom(b.id, crate::game::stats::custom::JUMP, 90);
    drop(_in);
    (threads, s, j, b)
}

fn level(s: &Sim, p: &Seat) -> i32 {
    s.players[&p.id].xp_level
}

fn jumps(s: &Sim, p: &Seat) -> i32 {
    s.stat_value(p.id, crate::game::stats::Stat { ty: crate::game::stats::CUSTOM, id: crate::game::stats::custom::JUMP })
}

fn own_uuid(s: &Sim, u: Uuid) -> bool {
    let c: Compound = player::read_file(&player::data_path(&s.world.dir, &u)).unwrap();
    c.get("UUID").and_then(crate::game::mob::save::uuid_of) == Some(u)
}

#[test]
fn the_java_save_is_kept_and_the_other_comes_back() {
    let (threads, mut s, mut j, mut b) = both("link-java");
    let _in = threads.enter();
    let code = code(&mut s, &mut b);
    let asked = say(&mut s, &mut j, &format!("link {}", code.to_lowercase()));
    assert!(asked.contains("This links you with Wil of Box on Bedrock.") && asked.contains("keeps the Bedrock save"), "{asked}");
    let done = say(&mut s, &mut j, &format!("link {code} java"));
    assert!(done.contains("Your accounts are linked!") && !done.contains("goes"), "{done}");
    assert!(heard(&mut b).contains("(goes: Your accounts are linked!"));
    // The same player on Bedrock, who takes the place of the one on Java.
    let mut b = bedrock(&mut s);
    assert!(heard(&mut j).contains("You logged in from another location"));
    let p = &s.players[&b.id];
    assert_eq!((p.snap.uuid, &*p.snap.name, p.snap.edition), (JAVA, "Wil", Edition::Bedrock));
    assert_eq!((level(&s, &b), jumps(&s, &b)), (5, 50));
    s.players.get_mut(&b.id).unwrap().xp_level = 6;
    let mut j = java(&mut s);
    assert_eq!(level(&s, &j), 6, "what was won on Bedrock is there on Java");
    // Apart again: asked for first.
    assert!(say(&mut s, &mut j, "unlink").contains("/unlink confirm"));
    assert!(s.cmd.control.links.of(JAVA).is_some());
    say(&mut s, &mut j, "unlink confirm");
    b = bedrock(&mut s);
    assert_eq!((s.players[&b.id].snap.uuid, level(&s, &b), jumps(&s, &b)), (BEDROCK, 9, 90));
    assert_eq!((s.players.total(), level(&s, &j)), (2, 6));
}

#[test]
fn the_bedrock_save_is_kept() {
    let (threads, mut s, mut j, mut b) = both("link-bedrock");
    let _in = threads.enter();
    let code = code(&mut s, &mut j);
    say(&mut s, &mut b, &format!("link {code}"));
    say(&mut s, &mut b, &format!("link {code} bedrock"));
    assert!(heard(&mut j).contains("(goes: Your accounts are linked!"));
    assert_eq!(s.players.total(), 0);
    // Each file is of the player it is named after, whatever is in it.
    assert!(own_uuid(&s, JAVA) && own_uuid(&s, BEDROCK));
    let j = java(&mut s);
    assert_eq!((level(&s, &j), jumps(&s, &j)), (9, 90));
    let mut b = bedrock(&mut s);
    assert_eq!((level(&s, &b), s.players.total()), (9, 1));
    // The Java save lies with the Bedrock account now.
    assert!(say(&mut s, &mut b, "unlink confirm").contains("(goes: Your accounts are separate again."));
    let (j, b) = (java(&mut s), bedrock(&mut s));
    assert_eq!((level(&s, &j), level(&s, &b)), (9, 5));
}

#[test]
fn codes_are_for_the_other_edition_and_shown_first() {
    let (threads, mut s, mut j, mut b) = both("link-codes");
    let _in = threads.enter();
    let code = code(&mut s, &mut j);
    // Nobody is talked into linking with one line.
    assert!(say(&mut s, &mut b, &format!("link {code} java")).contains("Go on only if that is you too"));
    assert!(s.cmd.control.links.all().is_empty());
    let mut other = join(&mut s, Uuid::from_u128(0xc3), "Eve", Edition::Java);
    assert!(say(&mut s, &mut other, &format!("link {code} java")).contains("Type it on Bedrock"));
    // Guessing ends soon.
    for _ in 0..5 {
        assert!(say(&mut s, &mut other, "link AAAAAA").contains("There is no code"));
    }
    assert!(say(&mut s, &mut other, "link AAAAAA").contains("Too many wrong codes"));
    say(&mut s, &mut b, &format!("link {code} java"));
    assert_eq!(s.cmd.control.links.all().len(), 1);
    // One code, one link; and one account, one other.
    let mut b2 = join(&mut s, Uuid::from_u128(0xd4), "Box Two", Edition::Bedrock);
    assert!(say(&mut s, &mut b2, &format!("link {code} java")).contains("There is no code"));
    assert!(say(&mut s, &mut j, "link").contains("Your accounts are linked"));
}

#[test]
fn operators_run_the_setting() {
    let (threads, mut s, mut j, mut b) = both("link-ops");
    let _in = threads.enter();
    assert!(say(&mut s, &mut j, "crosssave off").contains("Only operators"));
    let code = code(&mut s, &mut j);
    say(&mut s, &mut b, &format!("link {code}"));
    say(&mut s, &mut b, &format!("link {code} java"));
    s.console_command("op Wil", false);
    assert!(say(&mut s, &mut j, "crosssave list").contains("- Wil (Java) = Wil of Box (Bedrock)"));
    assert!(say(&mut s, &mut j, "crosssave off").contains("Cross-save is now off."));
    assert!(say(&mut s, &mut j, "link").contains("turned off"));
    // The link waits, and Bedrock has its own save meanwhile.
    let b = bedrock(&mut s);
    assert_eq!((s.players[&b.id].snap.uuid, level(&s, &b)), (BEDROCK, 9));
    s.console_command("crosssave on", false);
    let mut b = bedrock(&mut s);
    assert_eq!(s.players[&b.id].snap.uuid, JAVA);
    assert_eq!(s.level_of(b.id), 4, "an operator on both");
    s.console_command("crosssave unlink wil", false);
    s.tick_cross_save();
    assert!(heard(&mut b).contains("goes: Your accounts are separate"));
    // The file says so, too.
    let again = Links::default();
    again.load(&s.world.dir, true);
    assert!(again.all().is_empty());
}

#[test]
fn a_ban_is_for_both_accounts() {
    let (threads, mut s, mut j, mut b) = both("link-ban");
    let _in = threads.enter();
    let code = code(&mut s, &mut j);
    say(&mut s, &mut b, &format!("link {code}"));
    say(&mut s, &mut b, &format!("link {code} java"));
    s.console_command("ban Wil", false);
    s.console_command("crosssave off", false);
    assert!(try_join(&mut s, BEDROCK, "Wil of Box", Edition::Bedrock).is_err());
    s.console_command("pardon Wil", false);
    // By the name on Bedrock, too: known since they played apart.
    let _apart = join(&mut s, BEDROCK, "Boxer", Edition::Bedrock);
    s.console_command("crosssave on", false);
    let mut b = join(&mut s, BEDROCK, "Boxer", Edition::Bedrock);
    s.console_command("op Boxer", false);
    assert!(s.cmd.admin.is_op(JAVA, "Wil") && !s.cmd.admin.is_op(BEDROCK, "Boxer"));
    s.console_command("deop Boxer", false);
    assert!(!s.cmd.admin.is_op(JAVA, "Wil"));
    s.console_command("whitelist add Boxer", false);
    assert!(s.cmd.admin.is_whitelisted(JAVA, "Wil"));
    s.console_command("whitelist remove Boxer", false);
    assert!(!s.cmd.admin.is_whitelisted(JAVA, "Wil"));
    s.console_command("ban Boxer", false);
    assert!(heard(&mut b).contains("goes"));
    assert!(try_join(&mut s, JAVA, "Wil", Edition::Java).is_err());
    s.console_command("pardon Boxer", false);
    assert!(try_join(&mut s, JAVA, "Wil", Edition::Java).is_ok());
}

#[test]
fn a_name_from_the_other_edition_puts_nobody_out() {
    let threads = tokio::runtime::Runtime::new().unwrap();
    let _in = threads.enter();
    let mut s = sim("same-name");
    let mut there = |online: bool| {
        s.cmd.admin.settings.online_mode = online;
        let mut j = java(&mut s);
        let b = join(&mut s, BEDROCK, "Wil", Edition::Bedrock);
        let stays = !heard(&mut j).contains("goes") && s.players.get(&j.id).is_some();
        for id in [j.id, b.id] {
            s.leave(id);
        }
        stays
    };
    assert!(there(true), "two accounts");
    assert!(!there(false), "without accounts the name is all there is");
    // The same account twice is still one player.
    s.cmd.admin.settings.online_mode = true;
    let mut first = java(&mut s);
    let _second = java(&mut s);
    assert!(heard(&mut first).contains("goes"));
}

#[test]
fn pets_come_along() {
    let (threads, mut s, mut j, mut b) = both("link-pets");
    let _in = threads.enter();
    let wolf = |s: &mut Sim| {
        let id = s.summon("wolf", [0.5, -59.0, 0.5]).unwrap();
        s.mobs.list.get_mut(&id).unwrap().set_owner(Some(BEDROCK));
        id
    };
    let (here, far) = (wolf(&mut s), wolf(&mut s));
    let saved = s.mob_nbt(far).unwrap();
    s.mobs.list.remove(&far);
    let code = code(&mut s, &mut j);
    say(&mut s, &mut b, &format!("link {code}"));
    say(&mut s, &mut b, &format!("link {code} java"));
    assert_eq!(s.mobs.list[&here].owner, Some(JAVA));
    let back = s.load_with_passengers(&saved).unwrap();
    assert_eq!(s.mobs.list[&back].owner, Some(JAVA), "one whose land was not there");
}

/// `/source` is there for everybody, on both editions, and names the license and the address.
#[test]
fn everybody_can_ask_for_the_source_code() {
    let (_threads, mut s, mut j, mut b) = both("source");
    for p in [&mut j, &mut b] {
        let told = say(&mut s, p, "source");
        assert!(told.contains("GNU AGPL") && told.ends_with(env!("CARGO_PKG_REPOSITORY")), "{told}");
    }
    let tree = s.with_cross_save(None, Edition::Java).unwrap();
    assert!(tree.command("source").is_some());
}
