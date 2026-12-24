//! Recording a game and watching it again (replays.rs), and looking on live (watch.rs).

use super::commands::start_packs::own_process;
use super::redstone_tests::{TestSim, sim_of, st};
use super::watch::What;
use super::*;
use crate::game::mob::types_gen::id;
use crate::nbt::Tag;
use crate::world::dim::Dim;
use crate::world::{GenOptions, World};
use std::path::Path;

const APART: i32 = 1 << 30;

struct Seat {
    id: i32,
    rx: EventRx,
}

fn game(dir: &Path) -> TestSim {
    let mut s = sim_of(World::open_with(&dir.join("world"), 1, 256, &GenOptions::flat()).unwrap(), dir.join("none"));
    s.s.replays.folder = dir.join("replays").to_string_lossy().into();
    s.s.replays.chunks = 2;
    s
}

fn join(s: &mut Sim, name: &str, edition: Edition) -> Seat {
    let uuid = Uuid::from_u128(name.bytes().fold(7, |n, b| n << 8 | b as u128));
    let bedrock = (edition == Edition::Bedrock).then(|| Arc::new(BedrockProfile { xuid: "2535".into(), skin: crate::bedrock::skin::SkinData::new(&[1, 2, 3]), platform: 1, device_id: String::new(), sub: 0 }));
    let ((tx, rx), (reply, mut told)) = (crate::game::post::post(), oneshot::channel());
    let saved = player::read_file(&player::data_path(&s.world.dir, &uuid));
    s.handle(ToGame::Join { uuid, name: name.into(), edition, properties: Arc::new([]), bedrock, skin: None, ip: None, saved, resume: None, tx, reply });
    let id = told.try_recv().unwrap().unwrap().id;
    s.console_command(&format!("op {name}"), false);
    Seat { id, rx }
}

fn heard(p: &mut Seat) -> Vec<Arc<Event>> {
    std::iter::from_fn(|| p.rx.try_recv().ok()).collect()
}

fn lines(l: &[Arc<Event>]) -> String {
    let text = |e: &Arc<Event>| if let Event::Message { text, overlay: false } = &**e { Some(text.to_plain()) } else { None };
    l.iter().filter_map(text).collect::<Vec<_>>().join("\n")
}

fn put(s: &mut Sim, id: i32, x: f64, z: f64, yaw: f32) {
    let y = s.players.get(&id).unwrap().snap.pos.y;
    s.enter_player(id);
    s.teleport_ent(id, [x, y, z], Some([yaw, 0.0]));
}

fn ticks(s: &mut Sim, n: u32) {
    (0..n).for_each(|_| s.run_tick());
}

/// Tick until something is so. (Files are read and written beside the game.)
fn until(s: &mut Sim, what: &str, mut f: impl FnMut(&mut Sim) -> bool) {
    let since = std::time::Instant::now();
    while !f(s) {
        assert!(since.elapsed().as_secs() < 60, "waited in vain: {what}");
        s.run_tick();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn stage_of(s: &Sim, id: i32) -> Arc<World> {
    s.worlds.get(s.players.get(&id).unwrap().snap.dim)
}

/// A game of three seconds: stones are laid, a cow comes and goes, somebody says something.
fn record(s: &mut Sim, a: &Seat, b: &Seat) -> i32 {
    put(s, a.id, 4.5, 4.5, 90.0);
    put(s, b.id, 8.5, 4.5, 0.0);
    let y = s.players.get(&a.id).unwrap().snap.pos.y as i32;
    ticks(s, 5);
    // (There before it begins.)
    s.console_command(&format!("summon pig 6 {y} 9 {{NoAI:1b}}"), false);
    s.console_command(&format!("setblock 2 {y} 2 stone"), false);
    ticks(s, 2);
    assert_eq!(s.console_command("replay start first", false), ["Recording everyone as first. /replay stop ends it."]);
    ticks(s, 20);
    s.console_command(&format!("setblock 2 {y} 2 gold_block"), false);
    s.console_command(&format!("setblock 3 {y} 3 oak_sign{{front_text:{{messages:[\"hello\",\"\",\"\",\"\"]}}}}"), false);
    s.console_command(&format!("summon cow 6 {y} 6 {{NoAI:1b}}"), false);
    s.player_command(a.id, "me waves");
    ticks(s, 10);
    put(s, a.id, 5.5, 4.5, 45.0);
    ticks(s, 10);
    s.console_command("kill @e[type=cow]", false);
    s.console_command(&format!("setblock 3 {y} 3 air"), false);
    ticks(s, 40);
    let told = s.console_command("replay stop", false);
    assert_eq!(told, ["Stopped recording first (0:04)."]);
    y
}

#[test]
fn a_game_is_recorded_and_watched() {
    let Some(dir) = own_process(module_path!(), "a_game_is_recorded_and_watched") else { return };
    let files = tokio::runtime::Runtime::new().unwrap();
    let _files = files.enter();
    let mut s = game(&dir);
    let (mut a, mut b) = (join(&mut s, "Ann", Edition::Java), join(&mut s, "Bob", Edition::Bedrock));
    assert!(s.players.tape.is_none(), "nothing is written down for nobody");
    let y = record(&mut s, &a, &b);
    assert!(s.players.tape.is_none() && s.players.all().all(|p| p.tape.is_none()));
    until(&mut s, "all of it is on the disk", |s| s.console_command("replay list", false).iter().any(|l| l.contains("Ann, Bob")));
    let listed = s.console_command("replay list", false);
    assert!(listed[1].starts_with("- first (0:04, "), "{listed:?}");

    // Ann goes to watch, Bob too. (Both keep standing where they are, as far as files know.)
    let was = s.players.get(&a.id).unwrap().snap.pos;
    heard(&mut a);
    heard(&mut b);
    s.player_command(a.id, "replay play first");
    until(&mut s, "it begins", |s| s.players.get(&a.id).unwrap().at_a_show());
    s.player_command(a.id, "replay pause");
    let told = heard(&mut a);
    let p = s.players.get(&a.id).unwrap();
    assert_eq!((p.gamemode, p.snap.dim.key().starts_with("flint:replay_"), p.snap.dim.type_id()), (3, true, "overworld"));
    let saved = p.to_nbt();
    assert_eq!((saved.get("Dimension"), saved.get("playerGameType")), (Some(&Tag::String("minecraft:overworld".into())), Some(&Tag::Int(0))));
    // Everyone is there, and the pig that was there before: under ids of their own.
    let shown: Vec<(i32, String)> = told.iter().filter_map(|e| if let Event::PlayerShown(p, _) = &**e { Some((p.id, p.name.to_string())) } else { None }).collect();
    assert_eq!(shown, [(a.id + APART, "Ann".into()), (b.id + APART, "Bob".into())]);
    // (The land has animals of its own.)
    let mobs = |l: &[Arc<Event>], ty: u16| -> Vec<i32> { l.iter().filter_map(|e| if let Event::MobsShown(l) = &**e { Some(l.iter().filter(|m| m.ty == ty).map(|m| m.id).collect::<Vec<_>>()) } else { None }).flatten().collect() };
    assert_eq!(mobs(&told, id::PIG).len(), 1);
    assert!(mobs(&told, id::PIG)[0] > APART);
    let listed = |e: &Arc<Event>| matches!(&**e, Event::PlayerJoined(p) if p.id == b.id + APART);
    assert!(told.iter().position(listed) < told.iter().position(|e| matches!(&**e, Event::PlayerShown(..))), "on the list before they are seen");
    let stone = st("stone", &[]);
    let gold = st("gold_block", &[]);
    assert_eq!(stage_of(&s, a.id).get_block(2, y, 2), stone);
    assert_eq!(stage_of(&s, a.id).get_block(2, y - 1, 2), s.worlds.overworld.get_block(2, y - 1, 2));

    // A backup of the world has nothing of it.
    let stage = stage_of(&s, a.id).entities_dir();
    let found = crate::backup::take::find(&dir.join("world")).unwrap();
    assert!(!found.dirs.iter().chain(&found.files).any(|f| f.contains("replay_")), "{found:?}");
    let m = s.this_moment(Vec::new());
    assert_eq!(m.worlds.len(), s.worlds.open().len() - 1);
    assert!(!m.stores.contains_key(&stage));
    drop(m);

    // It goes on: what happened then happens again.
    s.player_command(a.id, "replay resume");
    let mut told = Vec::new();
    until(&mut s, "the gold is there", |s| {
        told.extend(heard(&mut a));
        stage_of(s, a.id).get_block(2, y, 2) == gold
    });
    ticks(&mut s, 5);
    told.extend(heard(&mut a));
    assert_eq!(mobs(&told, id::COW).len(), 1);
    assert!(lines(&told).contains("[Replay] * Ann waves"), "{}", lines(&told));
    let sign = stage_of(&s, a.id).block_entity(3, y, 3).expect("a sign");
    assert!(format!("{sign:?}").contains("hello"));
    assert!(told.iter().any(|e| matches!(&**e, Event::BlockEntityData { x: 3, .. })));
    let cow = mobs(&told, id::COW)[0];

    // Bob joins, on the other edition, and is told the same.
    s.player_command(b.id, "replay join Ann");
    until(&mut s, "Bob is there", |s| s.players.get(&b.id).unwrap().at_a_show());
    let of_bob = heard(&mut b);
    assert!(mobs(&of_bob, id::COW).contains(&cow));
    assert_eq!(s.players.get(&a.id).unwrap().snap.dim, s.players.get(&b.id).unwrap().snap.dim);

    // To the end: the cow is gone, the sign too.
    s.player_command(a.id, "replay speed 8");
    until(&mut s, "the end", |s| lines(&heard(&mut a)).contains("That was all of it."));
    assert_eq!(stage_of(&s, a.id).get_block(3, y, 3), 0);
    let pos = |s: &Sim| s.gaze_in_show(1, a.id + APART).map(|g| (g.feet.x, g.feet.yaw)).unwrap();
    assert_eq!(pos(&s), (5.5, 45.0));

    // And back to the beginning, blocks and all.
    heard(&mut b);
    s.player_command(a.id, "replay jump 0");
    until(&mut s, "wound back", |s| stage_of(s, a.id).get_block(2, y, 2) == stone);
    s.player_command(a.id, "replay pause");
    ticks(&mut s, 2);
    assert_eq!(pos(&s), (4.5, 90.0));
    let of_bob = heard(&mut b);
    assert!(of_bob.iter().any(|e| matches!(&**e, Event::PlayersHidden(l) if l.len() == 2)), "everyone goes, and comes again");
    assert_eq!(mobs(&of_bob, id::PIG).len(), 1);
    // In the middle there is the sign, with what it says.
    s.player_command(a.id, "replay jump 0:01");
    s.player_command(a.id, "replay skip 1");
    until(&mut s, "in the middle", |s| stage_of(s, a.id).get_block(3, y, 3) != 0 || stage_of(s, a.id).get_block(2, y, 2) == gold);

    // Through Bob's eyes, and out of them.
    s.player_command(a.id, "replay follow Bob");
    s.player_command(b.id, "replay follow Ann");
    ticks(&mut s, 2);
    let there = s.players.get(&a.id).unwrap().snap.pos;
    assert_eq!((there.x, there.z), (8.5, 4.5));
    let of_ann = heard(&mut a);
    assert!(of_ann.iter().any(|e| matches!(&**e, Event::Cmd(c) if matches!(**c, command_out::CmdEvent::Camera(id) if id == b.id + APART))));
    assert!(heard(&mut b).iter().any(|e| matches!(&**e, Event::Cmd(c) if matches!(**c, command_out::CmdEvent::Scene(_)))));
    s.handle(ToGame::Sneak { id: a.id, sneaking: true });
    assert!(s.watching(a.id).unwrap().eyes.is_none());

    // Nothing they do does anything there.
    s.handle(ToGame::Dig { id: a.id, action: Dig::Start, x: 2, y, z: 2, face: 1, seq: 9 });
    ticks(&mut s, 3);
    assert_ne!(stage_of(&s, a.id).get_block(2, y, 2), 0);

    // Home again. The world goes when nobody is in it.
    let stage = s.players.get(&a.id).unwrap().snap.dim;
    s.player_command(a.id, "replay leave");
    let p = s.players.get(&a.id).unwrap();
    assert_eq!((p.snap.dim, p.snap.pos.x, p.snap.pos.yaw, p.gamemode), (Dim::Overworld, was.x, was.yaw, 0));
    assert!(heard(&mut a).iter().any(|e| matches!(&**e, Event::PlayerLeft { id, .. } if *id == b.id + APART)));
    s.handle(ToGame::Leave { id: b.id });
    let b = join(&mut s, "Bob", Edition::Bedrock);
    let p = s.players.get(&b.id).unwrap();
    assert_eq!((p.snap.dim, p.snap.pos.x, p.gamemode), (Dim::Overworld, 8.5, 0), "who leaves in the middle of it comes back to where they were");
    until(&mut s, "the show is over", |s| !s.replays_wait() && !stage.there());
    assert!(!dir.join("world/dimensions/flint/replay_1_0").exists());
    assert_eq!(s.console_command("replay delete first", false), ["Deleted first."]);
    assert_eq!(s.console_command("replay list", false), ["There are no recordings."]);
}

/// However far behind the thread is that writes it down, the land is kept as it was in its tick.
#[test]
fn a_slow_disk_changes_nothing() {
    let Some(dir) = own_process(module_path!(), "a_slow_disk_changes_nothing") else { return };
    let files = tokio::runtime::Runtime::new().unwrap();
    let _files = files.enter();
    let mut s = game(&dir);
    let a = join(&mut s, "Ann", Edition::Java);
    put(&mut s, a.id, 4.5, 4.5, 90.0);
    let y = s.players.get(&a.id).unwrap().snap.pos.y as i32;
    s.console_command(&format!("setblock 2 {y} 2 stone"), false);
    ticks(&mut s, 2);
    s.console_command("replay start slow", false);
    let gate = s.recorder_gate();
    let held = gate.lock();
    ticks(&mut s, 30);
    s.console_command(&format!("setblock 2 {y} 2 gold_block"), false);
    s.console_command(&format!("setblock 3 {y} 3 oak_sign"), false);
    ticks(&mut s, 5);
    // Land that comes into view later is as it is then.
    put(&mut s, a.id, 100.5, 4.5, 90.0);
    ticks(&mut s, 5);
    s.console_command(&format!("setblock 100 {y} 2 stone"), false);
    ticks(&mut s, 15);
    drop(held);
    s.console_command("replay stop", false);
    until(&mut s, "all of it is on the disk", |s| s.console_command("replay list", false).iter().any(|l| l.contains("Ann")));
    s.player_command(a.id, "replay play slow");
    until(&mut s, "it begins", |s| s.players.get(&a.id).unwrap().at_a_show());
    s.player_command(a.id, "replay pause");
    let (stone, gold) = (st("stone", &[]), st("gold_block", &[]));
    assert_eq!(stage_of(&s, a.id).get_block(2, y, 2), stone, "not what it became later");
    assert_eq!(stage_of(&s, a.id).get_block(3, y, 3), 0);
    s.player_command(a.id, "replay jump 0:02");
    until(&mut s, "both are there", |s| stage_of(s, a.id).get_block(2, y, 2) == gold && stage_of(s, a.id).get_block(3, y, 3) != 0);
    s.player_command(a.id, "replay resume");
    until(&mut s, "the stone far away", |s| stage_of(s, a.id).get_block(100, y, 2) == stone);
}

#[test]
fn somebody_is_watched_live() {
    let Some(dir) = own_process(module_path!(), "somebody_is_watched_live") else { return };
    let files = tokio::runtime::Runtime::new().unwrap();
    let _files = files.enter();
    let mut s = game(&dir);
    let (mut a, mut b, mut c) = (join(&mut s, "Ann", Edition::Java), join(&mut s, "Bob", Edition::Bedrock), join(&mut s, "Cid", Edition::Java));
    put(&mut s, a.id, 4.5, 4.5, 0.0);
    put(&mut s, b.id, 20.5, 4.5, 30.0);
    put(&mut s, c.id, 40.5, 4.5, 60.0);
    ticks(&mut s, 3);
    s.player_command(a.id, "watch cid");
    s.player_command(b.id, "watch Cid");
    ticks(&mut s, 2);
    for id in [a.id, b.id] {
        let p = s.players.get(&id).unwrap();
        assert_eq!((p.gamemode, p.snap.pos.x), (3, 40.5));
    }
    assert!(heard(&mut a).iter().any(|e| matches!(&**e, Event::Cmd(e) if matches!(**e, command_out::CmdEvent::Camera(id) if id == c.id))));
    assert!(heard(&mut b).iter().any(|e| matches!(&**e, Event::PlayersHidden(l) if l[..] == [c.id])), "their body is not in the way");
    // They go along, also into another dimension.
    let y = s.players.get(&c.id).unwrap().snap.pos.y;
    s.enter_player(c.id);
    s.change_dimension(c.id, Dim::Nether, Pos { x: 1.5, y: 100.0, z: 1.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    ticks(&mut s, 3);
    for id in [a.id, b.id] {
        assert_eq!(s.players.get(&id).unwrap().snap.dim, Dim::Nether);
    }
    // Cid sees neither of them.
    assert!(s.players.get(&c.id).unwrap().sees.is_empty());
    s.player_command(a.id, "watch stop");
    let p = s.players.get(&a.id).unwrap();
    assert_eq!((p.snap.dim, p.gamemode, p.snap.pos.x, p.snap.pos.y), (Dim::Overworld, 0, 4.5, y));
    // Who is watched leaves: whoever watches is home again.
    heard(&mut c);
    s.handle(ToGame::Leave { id: c.id });
    ticks(&mut s, 2);
    let p = s.players.get(&b.id).unwrap();
    assert_eq!((p.snap.dim, p.gamemode, p.snap.pos.x), (Dim::Overworld, 0, 20.5));
    assert!(lines(&heard(&mut b)).contains("has left"));
    assert_eq!(s.replays.watchers, 0);
    assert!(s.watching(b.id).is_none_or(|w| w.what == What::Player(0)));
}
