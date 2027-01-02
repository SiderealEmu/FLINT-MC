//! What goes on over a live update: one game freezes, the next one takes the world and the
//! players from it.

use super::redstone_tests::st;
use super::update::fl;
use super::*;
use crate::game::command_out::CmdEvent;
use crate::nbt::Compound;

/// The game that runs on this world next.
fn open(dir: &std::path::Path, first_tick: u64) -> Sim {
    let world = World::open(dir, 1, 256).unwrap();
    let mut s = Sim::new(world, Arc::new(AtomicUsize::new(0)), Settings { first_tick, ..Settings::default() });
    for (rule, v) in [("random_tick_speed", 0), ("respawn_radius", 0), ("spawn_mobs", 0), ("advance_time", 0)] {
        s.rules.set(rule, v);
    }
    for c in -2..=2 {
        for d in -2..=2 {
            s.world.get_block(c * 16, 0, d * 16);
        }
    }
    s
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("flint-live-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn join(s: &mut Sim, uuid: Uuid, saved: Option<Compound>, resume: Option<crate::game::Resume>) -> (i32, EventRx) {
    join_from(s, Edition::Java, uuid, saved, resume)
}

fn join_from(s: &mut Sim, edition: Edition, uuid: Uuid, saved: Option<Compound>, resume: Option<crate::game::Resume>) -> (i32, EventRx) {
    join_as(s, "Ada", edition, uuid, saved, resume)
}

fn join_as(s: &mut Sim, name: &str, edition: Edition, uuid: Uuid, saved: Option<Compound>, resume: Option<crate::game::Resume>) -> (i32, EventRx) {
    let ((tx, rx), (reply, mut told)) = (super::super::post::post(), tokio::sync::oneshot::channel());
    let saved = saved.or_else(|| player::read_file(&player::data_path(&s.world.dir, &uuid)));
    s.handle(ToGame::Join { uuid, name: name.into(), edition, properties: Arc::new([]), bedrock: None, skin: None, ip: None, saved, resume, tx, reply });
    (told.try_recv().unwrap().expect("in").id, rx)
}

fn told(rx: &mut EventRx) -> Vec<Arc<Event>> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

/// A piston that got its power right before, or whose blocks are on their way: the next game
/// ends the push.
#[test]
fn a_push_goes_on() {
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _here = threads.enter();
    for ticks in 0..=3 {
        let dir = folder(&format!("push-{ticks}"));
        let mut s = open(&dir, 0);
        join(&mut s, Uuid::from_u128(7), None, None);
        for _ in 0..30 {
            s.run_tick();
        }
        s.set_block_flags([4, -60, 4], st("piston", &[("facing", "up")]), fl::ALL);
        s.set_block_flags([4, -59, 4], st("stone", &[]), fl::ALL);
        s.set_block_flags([4, -60, 5], st("redstone_block", &[]), fl::ALL);
        for _ in 0..ticks {
            s.run_tick();
        }
        s.freeze();
        s.world.save_all();
        drop(s);

        let mut s = open(&dir, 0);
        join(&mut s, Uuid::from_u128(7), None, None);
        for _ in 0..30 {
            s.run_tick();
            // (Nothing goes on in a chunk before the entities there have been read.)
            s.mob_store().wait_read();
        }
        let name = |y: i32| registry().block_of(s.world.get_block(4, y, 4)).name;
        assert_eq!([-60, -59, -58].map(name), ["piston", "piston_head", "stone"], "after {ticks} ticks");
        assert!(s.world.tickers().iter().all(|(_, l)| l.is_empty()), "nothing has a turn there any more");
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Who digs or eats goes on with it: a client says only when it is through.
#[test]
fn digging_and_eating_go_on() {
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _here = threads.enter();
    let dir = folder("dig");
    let mut s = open(&dir, 0);
    let uuid = Uuid::from_u128(8);
    let (id, _rx) = join(&mut s, uuid, None, None);
    for _ in 0..30 {
        s.run_tick();
    }
    s.players.get_mut(&id).unwrap().gamemode = 0;
    let at = s.players[&id].snap.pos;
    let [x, y, z] = [at.x.floor() as i32 + 1, at.y.floor() as i32, at.z.floor() as i32];
    s.set_block_flags([x, y, z], st("dirt", &[]), fl::ALL);
    // (Fifteen ticks by hand.)
    s.dig(id, Dig::Start, x, y, z);
    s.players.get_mut(&id).unwrap().inv.set(inventory::OFFHAND, ItemStack::new(items::item_id("golden_apple").unwrap(), 1));
    s.handle(ToGame::UseItem { id, hand: 1, seq: 1 });
    for _ in 0..10 {
        s.run_tick();
    }
    let frozen = s.freeze();
    s.world.save_all();
    let busy = frozen.players[&id].busy;
    assert_eq!(busy.dig.map(|d| (d.at, d.ticks)), Some(([x, y, z], 10)));
    assert_eq!((busy.using, busy.ticks()), (Some((1, 10)), 10));
    // As it goes from one process to the next.
    let busy: crate::game::Busy = serde_json::from_value(serde_json::to_value(busy).unwrap()).unwrap();
    drop(s);

    let mut s = open(&dir, 1200);
    let resume = crate::game::Resume { id, sprinting: false, sneaking: false, from: None, busy, anew: false, mail: Vec::new() };
    let (id, mut rx) = join(&mut s, uuid, None, Some(resume));
    s.players.get_mut(&id).unwrap().gamemode = 0;
    assert!(s.players[&id].using.is_some());
    for _ in 0..4 {
        s.run_tick();
    }
    assert_ne!(s.world.get_block(x, y, z), 0);
    s.dig(id, Dig::Finish, x, y, z);
    assert!(registry().info(s.world.get_block(x, y, z)).has(flag::AIR), "dug through");
    // (Ten ticks before the update and four after it.)
    for _ in 14..30 {
        s.run_tick();
    }
    assert!(!s.players[&id].inv.slots[inventory::OFFHAND].is_empty(), "32 ticks it takes to eat");
    for _ in 30..34 {
        s.run_tick();
    }
    assert!(s.players[&id].inv.slots[inventory::OFFHAND].is_empty() && s.players[&id].using.is_none());
    told(&mut rx);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a Bedrock player has dug is added up tick by tick, and none of it is lost on the way.
#[test]
fn bedrock_players_dig_on() {
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _here = threads.enter();
    let dir = folder("dig-bedrock");
    let mut s = open(&dir, 0);
    let uuid = Uuid::from_u128(10);
    let (id, _rx) = join_from(&mut s, Edition::Bedrock, uuid, None, None);
    for _ in 0..30 {
        s.run_tick();
    }
    s.players.get_mut(&id).unwrap().gamemode = 0;
    let at = s.players[&id].snap.pos;
    let [x, y, z] = [at.x.floor() as i32 + 1, at.y.floor() as i32, at.z.floor() as i32];
    s.set_block_flags([x, y, z], st("dirt", &[]), fl::ALL);
    s.dig(id, Dig::Start, x, y, z);
    for _ in 0..10 {
        s.run_tick();
    }
    let done = s.players[&id].dig.as_ref().unwrap().done;
    let busy = s.freeze().players[&id].busy;
    s.world.save_all();
    let busy: crate::game::Busy = serde_json::from_value(serde_json::to_value(busy).unwrap()).unwrap();
    assert!(done > 0.0 && busy.dig.is_some_and(|d| d.done == done && d.pace > 0));
    drop(s);

    let mut s = open(&dir, 1200);
    let resume = crate::game::Resume { id, sprinting: false, sneaking: false, from: None, busy, anew: false, mail: Vec::new() };
    let (id, _rx) = join_from(&mut s, Edition::Bedrock, uuid, None, Some(resume));
    s.players.get_mut(&id).unwrap().gamemode = 0;
    s.run_tick();
    assert!(s.players[&id].dig.as_ref().is_some_and(|d| d.done > done), "it adds to what was done");
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Who comes back while they are dead reads nothing on the screen of the dead, as in vanilla:
/// nobody knows any more what of. A body that was gone when they left does not lie there again.
#[test]
fn the_dead_come_back_without_a_word() {
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _here = threads.enter();
    let dir = folder("dead");
    let mut s = open(&dir, 0);
    let saved = crate::command::snbt::parse_str("{Health:0.0f,DeathTime:20s}").ok().unwrap();
    let (id, mut rx) = join(&mut s, Uuid::from_u128(9), saved.as_compound().cloned(), None);
    let said = told(&mut rx).iter().find_map(|e| if let Event::YouDied { message, .. } = &**e { Some(message.to_plain()) } else { None });
    assert_eq!(said.as_deref(), Some(""));
    s.run_tick();
    assert!(s.players[&id].body_gone());
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Nobody leaves in a live update: it is not among the games they quit, nobody hears of it, and
/// plugins can tell.
#[test]
fn nobody_leaves() {
    use crate::plugin::Host;
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _here = threads.enter();
    let dir = folder("stay");
    let mut s = open(&dir, 0);
    let uuids = [Uuid::from_u128(11), Uuid::from_u128(12)];
    let (id, _rx) = join(&mut s, uuids[0], None, None);
    let (other, mut rx) = join_as(&mut s, "Bob", Edition::Java, uuids[1], None, None);
    s.run_tick();
    assert!(!s.carried_over(id) && !s.carried_over(other));
    told(&mut rx);
    let busy = s.freeze().players[&id].busy;
    let lines = |rx: &mut EventRx| told(rx).iter().filter_map(|e| if let Event::Message { text, .. } = &**e { Some(text.to_plain()) } else { None }).collect::<Vec<_>>();
    assert_eq!(lines(&mut rx), Vec::<String>::new());
    drop(s);

    let mut s = open(&dir, 1200);
    let quit = |s: &Sim, id: i32| s.players[&id].stats.get(crate::game::stats::Stat::custom(crate::game::stats::custom::LEAVE_GAME));
    let resume = crate::game::Resume { id, sprinting: false, sneaking: false, from: None, busy, anew: false, mail: Vec::new() };
    let (id, _rx) = join(&mut s, uuids[0], None, Some(resume));
    s.run_tick();
    assert!(s.carried_over(id) && quit(&s, id) == 0);
    // Really leaving is another matter.
    let (other, mut rx) = join_as(&mut s, "Bob", Edition::Java, uuids[1], None, None);
    s.handle(ToGame::Leave { id });
    assert!(lines(&mut rx).iter().any(|l| l.contains("left the game")));
    let (id, _rx) = join(&mut s, uuids[0], None, None);
    assert!(!s.carried_over(id) && !s.carried_over(other) && quit(&s, id) == 1);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Lists that a game learns only as it joins are others now: a Java game goes through joining again,
/// a Bedrock game comes back by itself. For everybody else they never left, unless they stay away.
#[test]
fn whoever_joins_anew_never_left() {
    use crate::plugin::Host;
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _here = threads.enter();
    let dir = folder("anew");
    let mut s = open(&dir, 0);
    let uuids = [21, 22, 23, 24].map(Uuid::from_u128);
    let (java, _a) = join_as(&mut s, "Ada", Edition::Java, uuids[0], None, None);
    let (_, _b) = join_as(&mut s, "Bea", Edition::Bedrock, uuids[1], None, None);
    s.handle(ToGame::SelectSlot { id: java, slot: 4 });
    s.run_tick();
    let at = s.players[&java].snap.pos;
    s.freeze();
    s.world.save_all();
    drop(s);

    let mut s = open(&dir, 1200);
    s.s.max_players = 4;
    let lines = |rx: &mut EventRx| told(rx).iter().filter_map(|e| if let Event::Message { text, .. } = &**e { Some(text.to_plain()) } else { None }).collect::<Vec<_>>();
    let expect = |s: &mut Sim, i: usize, name: &str, seconds| s.handle(ToGame::ExpectBack { uuid: uuids[i], name: name.into(), patience: std::time::Duration::from_secs(seconds) });
    let (_, mut watcher) = join_as(&mut s, "Wim", Edition::Java, uuids[2], None, None);
    expect(&mut s, 0, "Ada", 60);
    expect(&mut s, 1, "Bea", 60);
    lines(&mut watcher);
    // Their places are kept: one is left of four.
    assert!(!s.full_for(uuids[3]));
    s.s.max_players = 3;
    assert!(s.full_for(uuids[3]) && !s.full_for(uuids[0]) && !s.full_for(uuids[1]));

    let resume = crate::game::Resume { id: java, sprinting: false, sneaking: false, from: None, busy: Default::default(), anew: true, mail: Vec::new() };
    let id = java;
    // (Wim has the number that Ada had: her client is told of another one.)
    let (java, mut rx) = join_as(&mut s, "Ada", Edition::Java, uuids[0], None, Some(resume));
    assert_eq!((java == id, s.players[&java].snap.pos), (false, at));
    assert!(told(&mut rx).iter().any(|e| matches!(**e, Event::SelectSlot(4))), "a new world begins with the first slot in hand");
    let (id, _rx) = join_as(&mut s, "Bea", Edition::Bedrock, uuids[1], None, None);
    s.run_tick();
    assert!(s.carried_over(java) && s.carried_over(id), "plugins can tell");
    assert_eq!(lines(&mut watcher), Vec::<String>::new());
    let quits = s.players[&java].stats.get(crate::game::stats::Stat::custom(crate::game::stats::custom::LEAVE_GAME));
    assert_eq!(quits, 0);
    // Later they leave and join like everybody else.
    s.handle(ToGame::NotBack { uuid: uuids[0] });
    assert_eq!(lines(&mut watcher), Vec::<String>::new(), "they are here");
    s.handle(ToGame::Leave { id });
    let (_, _rx) = join_as(&mut s, "Bea", Edition::Bedrock, uuids[1], None, None);
    assert_eq!(lines(&mut watcher), ["Bea left the game", "Bea joined the game"]);

    // Who stays away is gone when their connection says so, or when it takes too long.
    expect(&mut s, 3, "Cid", 60);
    s.not_back(None);
    assert_eq!(lines(&mut watcher), Vec::<String>::new());
    s.handle(ToGame::NotBack { uuid: uuids[3] });
    expect(&mut s, 3, "Dan", 0);
    s.not_back(None);
    assert_eq!(lines(&mut watcher), ["Cid left the game", "Dan left the game"]);
    assert!(!s.expects(uuids[3]));
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whoever is sent away while their game joins anew is not let in again, as if they had been here.
#[test]
fn whoever_joins_anew_may_still_be_here() {
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _here = threads.enter();
    let dir = folder("welcome");
    let mut s = open(&dir, 0);
    let uuid = Uuid::from_u128(31);
    let back = |s: &mut Sim| {
        let ((tx, _rx), (reply, mut told)) = (super::super::post::post(), tokio::sync::oneshot::channel());
        let resume = crate::game::Resume { id: 5000, sprinting: false, sneaking: false, from: None, busy: Default::default(), anew: true, mail: Vec::new() };
        s.handle(ToGame::Join { uuid, name: "Ada".into(), edition: Edition::Java, properties: Arc::new([]), bedrock: None, skin: None, ip: Some([192, 0, 2, 7].into()), saved: None, resume: Some(resume), tx, reply });
        let id = told.try_recv().unwrap().map(|j| j.id).ok();
        if let Some(id) = id {
            s.handle(ToGame::Leave { id });
        }
        id.is_some()
    };
    let ban = |target: &str, uuid| super::commands::admin::BanEntry { target: target.into(), uuid, created: String::new(), source: String::new(), expires: None, reason: None };
    assert!(back(&mut s));
    // (Who is online stays when a whitelist that is not enforced is switched on.)
    s.cmd.admin.settings.white_list = true;
    assert!(back(&mut s));
    s.cmd.admin.settings.enforce_whitelist = true;
    assert!(!back(&mut s));
    s.cmd.admin.settings.white_list = false;
    for enforced in [true, false] {
        s.cmd.admin.settings.enforce_whitelist = enforced;
        s.admin_ban_ip(ban("192.0.2.8", None));
        assert!(back(&mut s));
        s.admin_ban_ip(ban("192.0.2.7", None));
        assert!(!back(&mut s));
        s.cmd.admin.ip_bans.clear();
        s.admin_ban(ban("Ada", Some(uuid)));
        assert!(!back(&mut s));
        s.cmd.admin.bans.clear();
        assert!(back(&mut s));
    }
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The server stops: everybody leaves as ever, out of their beds, and what was on a cursor falls down.
#[test]
fn a_stop_is_a_leave() {
    use super::bed_tests::{bed, night, right_click};
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _here = threads.enter();
    let dir = folder("stop");
    let mut s = open(&dir, 0);
    let (ada, mut rx) = join(&mut s, Uuid::from_u128(21), None, None);
    let (bob, _rx) = join_as(&mut s, "Bob", Edition::Java, Uuid::from_u128(22), None, None);
    s.run_tick();
    s.enter(Dim::Overworld);
    let p = &s.players[&ada].snap.pos;
    let foot = [p.x.floor() as i32 + 1, p.y.floor() as i32, p.z.floor() as i32];
    let head = bed(&mut s, "red_bed", foot, "south");
    night(&mut s);
    right_click(&mut s, ada, foot);
    assert!(s.players[&ada].sleep.bed.is_some());
    s.players.get_mut(&bob).unwrap().inv.cursor = ItemStack::new(items::item_id("egg").unwrap(), 3);
    // (What Bob holds falls beside the horse he is on, but he is saved where he sits.)
    let at = [foot[0] as f64 + 6.5, foot[1] as f64, foot[2] as f64 + 0.5];
    let horse = super::riding_tests::mob_at(&mut s, "horse", at);
    assert!(s.start_riding(bob, horse, true));
    s.reseat_riders_of(horse);
    told(&mut rx);
    s.everyone_leaves();
    assert!(matches!(told(&mut rx)[..], [ref e] if matches!(**e, Event::Kick(_))));
    s.save_all_blocking();
    crate::files::settle(true);
    s.enter(Dim::Overworld);
    assert_eq!((s.players.total(), registry().prop(s.world.get_block(head[0], head[1], head[2]), "occupied")), (0, Some("false")));
    let fell: Vec<_> = s.entities.values().filter_map(|e| if let Body::Item { stack, .. } = &e.body { Some((stack.count, e.pos)) } else { None }).collect();
    assert_eq!(fell.len(), 1);
    let (count, to) = fell[0];
    assert!(count == 3 && (to[0] - at[0]).hypot(to[2] - at[2]) > 0.8 && (to[1] - at[1] - 1.32).abs() < 0.01, "{to:?}");
    drop(s);

    let mut s = open(&dir, 1200);
    let (ada, _rx) = join(&mut s, Uuid::from_u128(21), None, None);
    let p = &s.players[&ada];
    let quit = p.stats.get(crate::game::stats::Stat::custom(crate::game::stats::custom::LEAVE_GAME));
    assert_eq!((quit, p.sleep.bed), (1, None));
    let (bob, _rx) = join_as(&mut s, "Bob", Edition::Java, Uuid::from_u128(22), None, None);
    let p = &s.players[&bob];
    assert!(p.vehicle.is_some() && p.snap.pos.x == at[0] && p.snap.pos.y > at[1] + 0.5);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Who has the server's figures on the screen (`/stats`) has them from the next game too, and nobody else.
#[test]
fn stats_come_with_joining_and_stay_where_they_were() {
    let threads = tokio::runtime::Builder::new_current_thread().build().unwrap();
    let _here = threads.enter();
    let dir = folder("stats");
    let sidebar = |rx: &mut EventRx| -> Vec<String> {
        let all = told(rx);
        let of = |e: &Arc<Event>| match &**e {
            Event::Cmd(c) => match &**c {
                CmdEvent::Objective { name, method, .. } => Some(format!("{name} {method}")),
                CmdEvent::DisplayObjective { name, .. } => Some(format!("{name} is up")),
                _ => None,
            },
            _ => None,
        };
        all.iter().filter_map(of).collect()
    };
    let open = |first_tick| {
        let mut s = open(&dir, first_tick);
        s.s.live_stats = crate::config::LiveStatsConfig { who: "everyone".into(), on_join: true };
        s
    };
    let mut s = open(0);
    let (ada, ben) = (Uuid::from_u128(21), Uuid::from_u128(22));
    let (a, mut of_a) = join(&mut s, ada, None, None);
    let (b, mut of_b) = join_as(&mut s, "Ben", Edition::Bedrock, ben, None, None);
    s.run_tick();
    for rx in [&mut of_a, &mut of_b] {
        assert_eq!(sidebar(rx), ["flint.live_stats 0", "flint.live_stats is up"]);
    }
    s.player_command(b, "stats");
    assert_eq!(sidebar(&mut of_b), ["flint.live_stats 1"]);
    let frozen = s.freeze();
    assert_eq!((sidebar(&mut of_a), sidebar(&mut of_b)), (vec!["flint.live_stats 1".to_string()], vec![]));
    assert_eq!([a, b].map(|id| frozen.players[&id].busy.in_another_day().live_stats), [true, false]);
    drop(s);
    let mut s = open(1000);
    let back = |id: i32| Some(crate::game::Resume { id, sprinting: false, sneaking: false, from: None, mail: Vec::new(), busy: frozen.players[&id].busy, anew: false });
    let (_, mut of_a) = join(&mut s, ada, None, back(a));
    let (_, mut of_b) = join_as(&mut s, "Ben", Edition::Bedrock, ben, None, back(b));
    s.run_tick();
    assert_eq!((sidebar(&mut of_a), sidebar(&mut of_b)), (vec!["flint.live_stats 0".to_string(), "flint.live_stats is up".to_string()], vec![]));
}
