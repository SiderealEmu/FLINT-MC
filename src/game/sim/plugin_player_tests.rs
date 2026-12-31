//! What plugins do to a single player (`plugin_players.rs`), as the game keeps it and as
//! everyone's clients are told of it.

use super::environment_tests::join;
use super::redstone_tests::sim;
use super::*;
use crate::game::time::{DAY, WeatherUpdate};
use crate::plugin::{self as pl, Host};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

fn drain(rx: &mut Rx) -> Vec<Arc<Event>> {
    let mut v = Vec::new();
    while let Ok(e) = rx.try_recv() {
        v.push(e);
    }
    v
}

/// The comings and goings of other players, in short: on the player list and of their bodies.
fn seen(s: &mut Sim, rx: &mut Rx) -> Vec<String> {
    s.track_players();
    drain(rx)
        .iter()
        .filter_map(|e| match &**e {
            Event::PlayerJoined(p) => Some(format!("+{}", p.id)),
            Event::PlayerLeft { id, .. } => Some(format!("-{id}")),
            Event::PlayerShown(p, _) => Some(format!("body {} in mode {}", p.id, p.gamemode)),
            Event::PlayersHidden(l) => Some(format!("no body {l:?}")),
            Event::PlayerSkin { player, .. } => Some(format!("skin {}", player.id)),
            Event::Cmd(c) if matches!(&**c, command_out::CmdEvent::PlayerGameMode { .. }) => Some("game mode".into()),
            _ => None,
        })
        .collect()
}

fn stack(name: &str, n: u8) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), n)
}

/// Leaving saves the player's files on a runtime's own thread.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().build().unwrap()
}

/// Send a real login through the game loop's door; the new player's id and events.
fn log_in(s: &mut Sim, name: &str) -> (i32, Vec<i32>, Rx) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let (reply, mut got) = oneshot::channel();
    let uuid = Uuid::from_u128(name.bytes().fold(7, |a, b| a * 256 + b as u128));
    s.handle(ToGame::Join { uuid, name: name.into(), edition: Edition::Java, properties: Arc::new([]), bedrock: None, skin: None, ip: None, saved: None, resume: None, tx: tx.into(), reply });
    let info = got.try_recv().unwrap().unwrap();
    (info.id, info.others.iter().map(|o| o.id).collect(), rx)
}

#[test]
fn a_player_plays_an_animation_until_it_is_over() {
    let _content = crate::plugin::content::tests::with_test_blocks();
    let mut s = sim("pp_moves");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let mut told = |s: &mut Sim| {
        s.plugin_tick();
        s.tick += 1;
        drain(&mut rx)
            .iter()
            .filter_map(|e| {
                if let Event::PlayerMove { id, play } = &**e {
                    Some((*id, play.is_some()))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    told(&mut s);
    assert!(
        Host::play_animation(&mut *s, id, Some("flint_test:hop"))
            .unwrap_err()
            .contains("no animation")
    );
    Host::play_animation(&mut *s, id, Some("flint_test:bow")).unwrap();
    // It takes a quarter of a second.
    let seen: Vec<_> = (0..8).map(|_| told(&mut s)).collect();
    assert_eq!(
        (seen[0].as_slice(), seen[5].as_slice(), seen.concat().len()),
        (&[(id, true)][..], &[(id, false)][..], 2),
        "{seen:?}"
    );
    // This one goes on until it is stopped.
    Host::play_animation(&mut *s, id, Some("flint_test:guard")).unwrap();
    assert_eq!((0..40).map(|_| told(&mut s).len()).sum::<usize>(), 1);
    Host::play_animation(&mut *s, id, None).unwrap();
    Host::play_animation(&mut *s, id, None).unwrap();
    assert_eq!(told(&mut s), [(id, false)], "said once");
    // Or until there is no plugin any more to stop it.
    Host::play_animation(&mut *s, id, Some("flint_test:guard")).unwrap();
    told(&mut s);
    s.stop_plugins(&[]);
    assert_eq!(told(&mut s), [(id, false)]);
}

#[test]
fn fogs_go_when_the_plugins_do() {
    let mut s = sim("pp_fogs");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let mut laid = |s: &mut Sim, act: &dyn Fn(&mut Sim)| {
        drain(&mut rx);
        act(s);
        drain(&mut rx).iter().filter_map(|e| if let Event::Fogs(f) = &**e { Some(f.to_vec()) } else { None }).collect::<Vec<_>>()
    };
    let deep = vec!["diver:deep".to_string()];
    let storm = vec!["storm:rain".to_string(), "storm:dark".to_string()];
    let both = [deep.clone(), storm.clone()].concat();
    let none = Vec::<String>::new();
    assert_eq!(laid(&mut s, &|s| Host::set_fogs(s, "diver", id, deep.clone())), [deep.clone()]);
    // Another plugin's lie beside them, in the order of the plugins' ids.
    assert_eq!(laid(&mut s, &|s| Host::set_fogs(s, "storm", id, storm.clone())), [both.clone()]);
    assert!(laid(&mut s, &|s| Host::set_fogs(s, "storm", id, storm.clone())).is_empty(), "nothing new");
    assert!(laid(&mut s, &|s| Host::set_fogs(s, "bakery", id, Vec::new())).is_empty(), "it had none");
    assert_eq!(laid(&mut s, &|s| Host::set_fogs(s, "diver", id, Vec::new())), [storm.clone()]);
    assert_eq!(laid(&mut s, &|s| Host::set_fogs(s, "diver", id, deep.clone())), [both.clone()]);
    // One that stops takes only its own along.
    assert_eq!(laid(&mut s, &|s| s.plugin_gone("storm")), [deep.clone()]);
    assert_eq!(laid(&mut s, &|s| s.stop_plugins(&[])), [none]);
}

#[test]
fn flight_lifts_survival_players_and_softens_their_falls() {
    let mut s = sim("pp_flight");
    let (id, mut rx) = join(&mut s, [0.5, -40.0, 0.5]);
    s.handle(ToGame::Flying { id, on: true });
    assert!(!s.players[&id].is_flying(), "no leave to fly in survival");

    s.set_flight(id, pl::Flight { allowed: true, flying: true, speed: 2.0 });
    assert!(drain(&mut rx).iter().any(|e| matches!(&**e, Event::Flight(f) if f.allowed && f.flying && f.speed == 2.0)));
    let f = s.flight(id).unwrap();
    assert!(f.allowed && f.flying);
    // The client lands and takes off by itself.
    s.handle(ToGame::Flying { id, on: false });
    assert!(!s.flight(id).unwrap().flying);
    // A fall does not hurt who may fly.
    let fall = |s: &mut Sim| {
        for y in [-45.0, -52.0, -60.0] {
            s.tick += 1;
            s.handle(ToGame::Move { id, pos: Pos { x: 0.5, y, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: y == -60.0 }, placed: 0, turns: false });
        }
        s.players[&id].health
    };
    assert_eq!(fall(&mut s), 20.0);
    // Survival to creative and back keeps it (off the ground: just above it one lands); taken
    // back, the same fall hurts.
    s.players.get_mut(&id).unwrap().snap.pos.y = -50.0;
    s.handle(ToGame::Flying { id, on: true });
    s.set_gamemode(id, 1);
    s.set_gamemode(id, 0);
    assert!(s.players[&id].is_flying());
    s.set_flight(id, pl::Flight { allowed: false, flying: true, speed: 1.0 });
    assert!(!s.players[&id].is_flying());
    s.players.get_mut(&id).unwrap().snap.pos.y = -40.0;
    assert!(fall(&mut s) < 20.0);
}

/// One who is held still moves at no speed on land, in water and in the air, and their view
/// stays as wide as ever; let go (or once the plugins stop) all is as before.
#[test]
fn players_are_held_still() {
    use crate::game::attribute as at;
    let mut s = sim("pp_still");
    let (id, mut rx) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&id).unwrap().refresh_attrs();
    let speeds = |s: &Sim| [at::MOVEMENT_SPEED, at::JUMP_STRENGTH, at::WATER_MOVEMENT_EFFICIENCY].map(|a| s.players[&id].attr_values[a as usize]);
    let told = |rx: &mut Rx| drain(rx).iter().filter_map(|e| if let Event::Flight(f) = &**e { Some((f.still, f.wire_speed(), f.wire_walk())) } else { None }).collect::<Vec<_>>();
    let free = speeds(&s);
    told(&mut rx);
    s.hold_still("a", id, true);
    assert_eq!((speeds(&s), told(&mut rx)), ([0.0, 0.0, 1.0], vec![(true, 0.0, 0.0)]));
    s.hold_still("a", id, true);
    assert!(told(&mut rx).is_empty(), "they know");
    // Speed potions do not get them going.
    Host::add_effect(&mut *s, id, &pl::Effect { id: "minecraft:speed".into(), amplifier: 4, duration: 100, particles: true });
    assert_eq!(speeds(&s)[0], 0.0);
    s.clear_effects(id);
    s.hold_still("a", id, false);
    assert_eq!((speeds(&s), told(&mut rx)), (free, vec![(false, 0.05, 0.1)]));
    s.hold_still("a", id, true);
    s.plugin_players_clear();
    assert_eq!((speeds(&s), s.players[&id].held_still), (free, false));
    s.hold_still("a", 999_999, true);
}

#[test]
fn hidden_players_are_gone_for_who_may_not_see_them() {
    let mut s = sim("pp_hide");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    assert_eq!(seen(&mut s, &mut rb), [format!("body {a} in mode 0")]);
    let gone = vec![format!("-{a}"), format!("no body [{a}]")];
    s.hide_player(a, None);
    assert_eq!(seen(&mut s, &mut rb), gone);
    assert!(!s.can_see(b, a) && s.can_see(a, b) && s.can_see(a, a));
    // Nothing brings the body back: not a skin, another game mode, a trip to the Nether and home, or a respawn.
    s.skin_ready(a, Some(crate::bedrock::skin::SkinData::new(&[1])), None);
    s.set_gamemode(a, 1);
    s.change_dimension(a, Dim::Nether, Pos { x: 0.5, y: 60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    s.change_dimension(a, Dim::Overworld, Pos { x: 0.5, y: -60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    s.enter(Dim::Overworld);
    s.players.get_mut(&a).unwrap().dead = true;
    s.respawn(a);
    assert!(seen(&mut s, &mut rb).is_empty());
    // The one who arrives where the hidden player is, is not told of them either.
    let (c, others, mut rc) = log_in(&mut s, "carol");
    assert_eq!(others, [b]);
    assert!(!s.can_see(c, a));
    assert_eq!(seen(&mut s, &mut rb), [format!("+{c}"), format!("body {c} in mode 0")]);
    assert_eq!(seen(&mut s, &mut rc), [format!("body {b} in mode 0")]);
    // Shown again, everyone gets them back, once, with the game mode they have by now.
    let back = vec![format!("+{a}"), format!("body {a} in mode 1")];
    s.show_player(a);
    s.show_player(a);
    assert_eq!((seen(&mut s, &mut rb), seen(&mut s, &mut rc)), (back.clone(), back.clone()));

    // Hidden from everyone without a permission: operators see them (it is not declared).
    let (uuid, name) = (s.players[&b].snap.uuid, s.players[&b].snap.name.clone());
    s.hide_player(a, Some(crate::plugin::Viewers::WithPermission("staff.vanish".into())));
    assert_eq!(seen(&mut s, &mut rb), gone);
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid, name: name.to_string(), level: 4, bypasses_limit: false });
    s.tick = 20;
    s.tick_sight();
    assert_eq!(seen(&mut s, &mut rb), back);
    assert_eq!(seen(&mut s, &mut rc), gone);
    // Plugins stopping undoes it all.
    s.plugin_screens_clear();
    assert_eq!(seen(&mut s, &mut rc), back);
}

#[test]
fn a_player_is_kept_out_of_one_others_view() {
    let mut s = sim("pp_view");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    let (c, mut rc) = join(&mut s, [4.5, -60.0, 0.5]);
    seen(&mut s, &mut rb);
    seen(&mut s, &mut rc);
    let uuid = |s: &Sim, id: i32| s.players[&id].snap.uuid.to_string();
    let (ub, uc) = (uuid(&s, b), uuid(&s, c));
    // Only the body goes, and only for that one.
    s.keep_out_of_view(a, vec![ub.clone(), ub.clone()]).unwrap();
    assert_eq!(seen(&mut s, &mut rb), [format!("no body [{a}]")]);
    assert!(seen(&mut s, &mut rc).is_empty());
    assert!(!s.can_see(b, a) && s.can_see(c, a) && s.can_see(a, b) && s.out_of_view_of(a) == [ub.clone()]);
    // Walking about does not bring it back.
    s.players.get_mut(&a).unwrap().snap.pos.x = 1.5;
    assert!(seen(&mut s, &mut rb).is_empty());
    let body = vec![format!("body {a} in mode 0")];
    s.keep_out_of_view(a, vec![uc]).unwrap();
    assert_eq!((seen(&mut s, &mut rb), seen(&mut s, &mut rc)), (body.clone(), vec![format!("no body [{a}]")]));
    // Hidden wholly in between, it stays out of this view.
    s.hide_player(a, None);
    s.show_player(a);
    assert_eq!(seen(&mut s, &mut rc), [format!("-{a}"), format!("+{a}")]);
    // What is no UUID and who is no player are told, and the plugins' end undoes it.
    assert!(s.keep_out_of_view(a, vec!["Steve".into()]).is_err() && s.keep_out_of_view(999_999, Vec::new()).is_err());
    s.plugin_screens_clear();
    assert_eq!(seen(&mut s, &mut rc), body);
}

#[test]
fn the_locator_bar_does_not_give_hidden_players_away() {
    let mut s = sim("pp_locator");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [20.5, -60.0, 0.5]);
    let (c, mut rc) = join(&mut s, [40.5, -60.0, 0.5]);
    for id in [a, b, c] {
        let p = s.players.get_mut(&id).unwrap();
        (p.view, p.age) = (8, 1);
    }
    let uuid = s.players[&a].snap.uuid;
    // What a client is told of the hidden one: 0 track, 1 untrack, 2 update. Nobody moves.
    let bar = |s: &mut Sim, rx: &mut Rx| -> Vec<u8> {
        s.tick_waypoints();
        let mut ops = Vec::new();
        for e in drain(rx) {
            let Event::Cmd(e) = &*e else { continue };
            let command_out::CmdEvent::Waypoints { batch, picks } = &**e else { continue };
            ops.extend(picks.iter().map(|&i| &batch.msgs[i as usize]).filter(|m| m.uuid == uuid).map(|m| m.op));
        }
        ops
    };
    assert_eq!(bar(&mut s, &mut rb), [0]);
    assert_eq!(bar(&mut s, &mut rc), [0]);
    // Hidden from all but the staff, who are told nothing new.
    let (id, name) = (s.players[&c].snap.uuid, s.players[&c].snap.name.clone());
    s.cmd.admin.ops.push(commands::admin::OpEntry { uuid: id, name: name.to_string(), level: 4, bypasses_limit: false });
    s.hide_player(a, Some(crate::plugin::Viewers::WithPermission("staff.vanish".into())));
    assert_eq!(bar(&mut s, &mut rb), [1]);
    assert!(bar(&mut s, &mut rc).is_empty());
    // Walking about does not bring the dot back, not even for a spectator.
    s.players.get_mut(&a).unwrap().snap.pos.x = 3.5;
    s.players.get_mut(&b).unwrap().gamemode = 3;
    s.players.get_mut(&b).unwrap().snap.pos.x = 24.5;
    assert!(bar(&mut s, &mut rb).is_empty());
    s.show_player(a);
    assert_eq!(bar(&mut s, &mut rb), [0]);
}

#[test]
fn joins_and_quits_are_announced_to_the_others() {
    let rt = runtime();
    let _in = rt.enter();
    let mut s = sim("pp_announce");
    let lines = |rx: &mut Rx| {
        drain(rx)
            .iter()
            .filter_map(|e| match &**e {
                Event::Message { text, .. } => Some(text.to_plain()),
                Event::PlayerJoined(p) => Some(format!("+{}", p.name)),
                Event::PlayerLeft { .. } => Some("-".into()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (_, _, mut ra) = log_in(&mut s, "anna");
    let (b, others, mut rb) = log_in(&mut s, "ben");
    assert_eq!(others.len(), 1);
    assert_eq!(lines(&mut ra), ["+ben", "ben joined the game"]);
    assert!(lines(&mut rb).is_empty(), "nobody is told of their own arrival");
    s.handle(ToGame::Leave { id: b });
    assert_eq!(lines(&mut ra), ["-", "ben left the game"]);
}

#[test]
fn a_viewer_moves_things_in_another_players_inventory() {
    let rt = runtime();
    let _in = rt.enter();
    let mut s = sim("pp_peek");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    let owner = s.players.get_mut(&b).unwrap();
    owner.inv.set(9, stack("diamond", 5));
    owner.inv.set(0, stack("stone", 64));
    owner.inv.set(inventory::HEAD, stack("iron_helmet", 1));
    owner.inv.set(inventory::OFFHAND, stack("shield", 1));
    assert!(s.open_inventory(a, a, pl::PlayerItems::Inventory, true).is_err());
    assert!(s.open_inventory(a, 99, pl::PlayerItems::Inventory, true).is_err());

    s.open_inventory(a, b, pl::PlayerItems::Inventory, true).unwrap();
    let content = drain(&mut ra)
        .iter()
        .find_map(|e| match &**e {
            Event::ScreenContent { slots, .. } => Some(slots.clone()),
            _ => None,
        })
        .unwrap();
    let names = |i: usize| content[i].info().name;
    assert_eq!((names(0), names(27), names(36), names(40), names(44)), ("diamond", "stone", "iron_helmet", "shield", "gray_stained_glass_pane"));
    let window = s.players[&a].menu.window;
    let click = |s: &mut Sim, slot: i16, mode: u8| s.handle(ToGame::Click { id: a, window, state_id: 0, slot, button: 0, mode });
    // Pick the diamonds up and put them on the hotbar's second place; the owner is told.
    drain(&mut rb);
    click(&mut s, 0, inventory::mode::PICKUP);
    assert!(s.players[&b].inv.slots[9].is_empty());
    click(&mut s, 28, inventory::mode::PICKUP);
    assert_eq!(s.players[&b].inv.slots[1], stack("diamond", 5));
    s.flush();
    assert!(drain(&mut rb).iter().any(|e| matches!(&**e, Event::Inventory { slots, .. } if slots.iter().any(|(i, st)| *i == 1 && st.count == 5))));
    // A shift-click takes the helmet; the panes stay; stone is no hat.
    click(&mut s, 36, inventory::mode::QUICK_MOVE);
    assert!(s.players[&b].inv.slots[inventory::HEAD].is_empty());
    assert_eq!(s.players[&a].inv.slots.iter().filter(|i| i.info().name == "iron_helmet").count(), 1);
    click(&mut s, 44, inventory::mode::PICKUP);
    assert!(s.players[&a].inv.cursor.is_empty());
    click(&mut s, 27, inventory::mode::PICKUP);
    click(&mut s, 36, inventory::mode::PICKUP);
    assert!(s.players[&b].inv.slots[inventory::HEAD].is_empty());
    assert_eq!(s.players[&a].inv.cursor.count, 64);
    // What the owner does shows on the viewer's screen, from another dimension too.
    s.change_dimension(b, Dim::Nether, Pos { x: 0.5, y: 60.0, z: 0.5, yaw: 0.0, pitch: 0.0, on_ground: false }, false);
    s.enter(Dim::Overworld);
    drain(&mut ra);
    s.players.get_mut(&b).unwrap().inv.set(10, stack("apple", 3));
    s.flush();
    assert!(drain(&mut ra).iter().any(|e| matches!(&**e, Event::ScreenSlots { slots, .. } if slots.len() == 1 && slots[0].0 == 1 && slots[0].1.count == 3)));
    // Nothing was made or lost on the way.
    let count = |s: &Sim, n: &str| [a, b].iter().map(|p| &s.players[p].inv).map(|i| i.slots.iter().chain([&i.cursor]).filter(|x| x.info().name == n).map(|x| x.count as u32).sum::<u32>()).sum::<u32>();
    assert_eq!((count(&s, "diamond"), count(&s, "stone"), count(&s, "iron_helmet")), (5, 64, 1));
    // The owner leaves: the screen closes and the viewer keeps what was in their hand.
    s.handle(ToGame::Leave { id: b });
    assert_eq!(s.players[&a].menu.kind, MenuKind::Inventory);
    assert!(drain(&mut ra).iter().any(|e| matches!(&**e, Event::ScreenClosed { .. })));
    assert!(s.players[&a].inv.slots.iter().any(|i| i.info().name == "stone" && i.count == 64));
}

#[test]
fn looking_only_moves_nothing() {
    let mut s = sim("pp_look");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, _rb) = join(&mut s, [2.5, -60.0, 0.5]);
    s.players.get_mut(&b).unwrap().ender[3] = stack("emerald", 7);
    s.players.get_mut(&a).unwrap().inv.set(0, stack("dirt", 9));
    let play = |s: &mut Sim| {
        let window = s.players[&a].menu.window;
        for (slot, button, mode) in [(3, 0, inventory::mode::PICKUP), (3, 0, inventory::mode::QUICK_MOVE), (54, 0, inventory::mode::QUICK_MOVE), (3, 0, inventory::mode::SWAP), (3, 1, inventory::mode::THROW)] {
            s.handle(ToGame::Click { id: a, window, state_id: 0, slot, button, mode });
        }
        // A Bedrock client asks for the same.
        s.handle(ToGame::StackRequest { id: a, req: 1, actions: vec![inventory::StackAction::Move { count: 7, from: inventory::ReqSlot::Menu(3), to: inventory::ReqSlot::Cursor }] });
    };
    s.open_inventory(a, b, pl::PlayerItems::EnderChest, false).unwrap();
    play(&mut s);
    assert_eq!(s.players[&b].ender[3], stack("emerald", 7));
    assert_eq!(s.players[&b].ender.iter().filter(|i| !i.is_empty()).count(), 1);
    assert_eq!(s.players[&a].inv.slots.iter().map(|i| i.count as u32).sum::<u32>(), 9);
    // With leave to change things, the first click takes the stack.
    s.open_inventory(a, b, pl::PlayerItems::EnderChest, true).unwrap();
    let window = s.players[&a].menu.window;
    s.handle(ToGame::Click { id: a, window, state_id: 0, slot: 3, button: 0, mode: inventory::mode::PICKUP });
    assert!(s.players[&b].ender[3].is_empty());
    assert_eq!(s.players[&a].inv.cursor, stack("emerald", 7));
}

#[test]
fn workstations_and_the_trash_need_no_block() {
    let mut s = sim("pp_bench");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    s.players.get_mut(&a).unwrap().inv.set(0, stack("oak_log", 2));
    s.open_workstation(a, pl::Workstation::CraftingTable).unwrap();
    assert!(drain(&mut ra).iter().any(|e| matches!(&**e, Event::OpenScreen { kind: MenuKind::Crafting, block: None, .. })));
    let click = |s: &mut Sim, slot: i16, mode: u8| {
        let window = s.players[&a].menu.window;
        s.handle(ToGame::Click { id: a, window, state_id: 0, slot, button: 0, mode })
    };
    // The hotbar comes after the ten slots of the table and the 27 of the backpack.
    click(&mut s, 37, inventory::mode::PICKUP);
    click(&mut s, 1, inventory::mode::PICKUP);
    // The screen stays open while time passes, and a closed one hands the logs back.
    for _ in 0..25 {
        s.check_screens();
    }
    click(&mut s, 0, inventory::mode::QUICK_MOVE);
    assert_eq!(s.players[&a].inv.slots.iter().filter(|i| i.info().name == "oak_planks").map(|i| i.count).sum::<u8>(), 8);
    s.handle(ToGame::CloseScreen { id: a });

    // An anvil: a sword renamed for a level, with the sound of it and nothing worn down.
    let p = s.players.get_mut(&a).unwrap();
    p.xp_level = 5;
    p.inv.set(8, stack("iron_sword", 1));
    s.open_workstation(a, pl::Workstation::Anvil).unwrap();
    click(&mut s, 38, inventory::mode::PICKUP);
    click(&mut s, 0, inventory::mode::PICKUP);
    s.handle(ToGame::Rename { id: a, name: "Sting".into() });
    drain(&mut ra);
    click(&mut s, 2, inventory::mode::PICKUP);
    assert_eq!(s.players[&a].inv.cursor.info().name, "iron_sword");
    assert_eq!(s.players[&a].xp_level, 4);
    assert!(drain(&mut ra).iter().any(|e| matches!(&**e, Event::LevelEvent { java: 1030, y: -60, .. })));
    s.handle(ToGame::CloseScreen { id: a });

    // The trash: gone when it closes.
    assert!(s.open_disposal(a, "Trash", 7).is_err());
    s.open_disposal(a, "Trash", 1).unwrap();
    let has = |s: &Sim| s.players[&a].inv.slots.iter().any(|i| i.info().name == "iron_sword");
    assert!(has(&s));
    let at = (0..36).find(|&i| s.players[&a].inv.slots[i].info().name == "iron_sword").unwrap();
    let slot = s.players[&a].menu.slot_of_inv(at).unwrap() as i16;
    click(&mut s, slot, inventory::mode::QUICK_MOVE);
    assert_eq!(s.players[&a].menu.own[0].info().name, "iron_sword");
    s.handle(ToGame::CloseScreen { id: a });
    assert!(!has(&s) && s.players[&a].inv.cursor.is_empty());
    assert!(s.entities.is_empty(), "nothing was dropped");
}

#[test]
fn a_sky_of_ones_own() {
    let mut s = sim("pp_sky");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    s.set_clock(0, 3 * DAY + 1000);
    let clock = |rx: &mut Rx| {
        drain(rx).iter().rev().find_map(|e| match &**e {
            Event::Time(t) => t.overworld().map(|c| (c.total, c.rate)),
            _ => None,
        })
    };
    (clock(&mut ra), clock(&mut rb));
    // Fixed: the same day, the sun standing still, whatever the world's clock does.
    s.set_player_time(a, Some(pl::PlayerTime { ticks: 18000, moving: false }));
    assert_eq!((clock(&mut ra), clock(&mut rb)), (Some((3 * DAY + 18000, 0.0)), None));
    s.set_clock(0, 3 * DAY + 2000);
    assert_eq!((clock(&mut ra), clock(&mut rb)), (Some((3 * DAY + 18000, 0.0)), Some((3 * DAY + 2000, 1.0))));
    // Moving: ahead of the world's.
    s.set_player_time(a, Some(pl::PlayerTime { ticks: 6000, moving: true }));
    s.set_clock(0, 3 * DAY + 2500);
    assert_eq!(clock(&mut ra), Some((3 * DAY + 6500, 1.0)));
    s.set_player_time(a, None);
    assert_eq!(clock(&mut ra), Some((3 * DAY + 2500, 1.0)));
    // Of another day, earlier or later: the moon goes by it.
    s.set_player_time(a, Some(pl::PlayerTime { ticks: (DAY + 18000) as u32, moving: false }));
    assert_eq!(clock(&mut ra), Some((DAY + 18000, 0.0)));
    for day in [1, 7] {
        s.set_player_time(a, Some(pl::PlayerTime { ticks: (day * DAY + 2500) as u32, moving: true }));
        assert_eq!(clock(&mut ra), Some((day * DAY + 2500, 1.0)));
    }
    s.set_clock(0, 3 * DAY + 2600);
    assert_eq!(clock(&mut ra), Some((7 * DAY + 2600, 1.0)), "it goes on as the world's does");
    s.set_player_time(a, None);
    assert_eq!(clock(&mut ra), Some((3 * DAY + 2600, 1.0)));

    let rain = |rx: &mut Rx| {
        drain(rx).iter().rev().find_map(|e| match &**e {
            Event::Weather(w) => Some(*w),
            _ => None,
        })
    };
    s.set_player_weather(a, Some(pl::Weather::Thunder));
    assert_eq!(rain(&mut ra), Some(WeatherUpdate { started: Some(true), rain: Some(1.0), thunder: Some(1.0) }));
    s.set_player_weather(a, Some(pl::Weather::Clear));
    rain(&mut ra);
    // The world's rain falls on the others only, until the player has the world's again.
    s.set_weather(0, 6000, true, false);
    s.tick_time();
    assert!(rain(&mut ra).is_none() && rain(&mut rb).is_some());
    s.set_player_weather(a, None);
    assert_eq!(rain(&mut ra).and_then(|w| w.started), Some(true));
}

/// Rain in one place, for whoever is there and for what it does to the world.
#[test]
fn weather_that_is_not_everywhere() {
    let mut s = sim("pp_skies");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (b, mut rb) = join(&mut s, [60.5, -60.0, 0.5]);
    s.tick_time();
    let told = |rx: &mut Rx| -> Vec<WeatherUpdate> {
        let of = |e: &Arc<Event>| match &**e {
            Event::Weather(w) => Some(*w),
            _ => None,
        };
        drain(rx).iter().filter_map(of).collect()
    };
    (told(&mut ra), told(&mut rb));
    let area = |x: f64| pl::WeatherArea { x, z: 0.0, radius: 40.0, edge: 20.0, rain: 1.0, thunder: 1.0 };
    s.set_weather_areas("storms", pl::Dimension::Overworld, Some(vec![area(0.0)]));
    for _ in 0..120 {
        s.tick_time();
    }
    // It begins slowly, and only for the one below it.
    let w = told(&mut ra);
    // (A hundred steps of a hundredth add up to a hair less than 1.)
    assert_eq!((w.len(), w[0].rain, w[0].started), (101, Some(0.01), None));
    assert_eq!(w.iter().filter_map(|w| w.started).collect::<Vec<_>>(), [true]);
    assert_eq!(w[100], WeatherUpdate { started: None, rain: Some(1.0), thunder: Some(1.0) });
    assert!(told(&mut rb).is_empty());
    assert!(s.is_raining() && s.rains_over(0, 0) && s.thunders_over(0, 0) && !s.rains_over(60, 0));
    let up = |x| [x, -59, 0];
    assert!(s.is_raining_at(up(0)) && !s.is_raining_at(up(60)));
    let half = s.weather_at(pl::Location { dimension: pl::Dimension::Overworld, x: 30.0, y: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0 });
    assert_eq!((half.rain, half.thunder), (0.5, 0.5));
    // The world's own weather does nothing here, and commands change only that.
    s.set_weather(0, 6000, true, true);
    for _ in 0..120 {
        s.tick_time();
    }
    assert!(told(&mut ra).is_empty() && told(&mut rb).is_empty() && !s.rains_over(60, 0));
    // The storm moves on.
    s.set_weather_areas("storms", pl::Dimension::Overworld, Some(vec![area(60.0)]));
    for _ in 0..120 {
        s.tick_time();
    }
    assert_eq!((told(&mut ra).last().unwrap().rain, told(&mut rb).last().unwrap().rain), (Some(0.0), Some(1.0)));
    // A weather of one's own goes before it.
    s.set_player_weather(b, Some(pl::Weather::Clear));
    assert_eq!(told(&mut rb).last().unwrap().rain, Some(0.0));
    s.set_player_weather(b, None);
    assert_eq!(told(&mut rb).last().unwrap().rain, Some(1.0));
    // The plugin stops: the world's weather is everywhere again.
    s.plugin_gone("storms");
    for _ in 0..120 {
        s.tick_time();
    }
    assert_eq!(told(&mut ra).last().unwrap().rain, Some(1.0));
    assert!(s.players[&a].sky.is_none() && s.players[&b].sky.is_none() && s.rains_over(500, 0));
}

/// A clock of a plugin's, which its timelines go by.
#[test]
fn a_clock_of_ones_own() {
    let mut s = sim("pp_clock");
    let (a, mut ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    let end = crate::game::time::THE_END;
    s.set_clock(end, 700);
    let told = |rx: &mut Rx| {
        let of = |e: &Arc<Event>| match &**e {
            Event::Time(t) if !t.clocks.is_empty() => Some(t.clocks.iter().map(|(i, c)| (*i, c.total, c.rate)).collect::<Vec<_>>()),
            _ => None,
        };
        drain(rx).iter().filter_map(of).next_back()
    };
    (told(&mut ra), told(&mut rb));
    s.set_player_clock(a, end, Some(pl::PlayerTime { ticks: 30_000, moving: false }));
    assert_eq!((told(&mut ra), told(&mut rb)), (Some(vec![(end, 30_000, 0.0)]), None));
    // It holds when the world's is set.
    s.set_clock(end, 900);
    assert_eq!((told(&mut ra), told(&mut rb)), (Some(vec![(end, 30_000, 0.0)]), Some(vec![(end, 900, 1.0)])));
    s.set_player_clock(a, end, Some(pl::PlayerTime { ticks: 5, moving: true }));
    s.set_clock(end, 1000);
    assert_eq!(told(&mut ra), Some(vec![(end, 105, 1.0)]));
    s.set_player_clock(a, end, None);
    assert_eq!(told(&mut ra), Some(vec![(end, 1000, 1.0)]));
}

#[test]
fn fire_frost_ping_and_names() {
    let mut s = sim("pp_small");
    let (a, _ra) = join(&mut s, [0.5, -60.0, 0.5]);
    let (_b, mut rb) = join(&mut s, [2.5, -60.0, 0.5]);
    s.set_on_fire(a, 100);
    s.set_frozen_ticks(a, 500);
    assert_eq!((s.players[&a].env.fire, s.players[&a].env.frozen), (100, 500));
    s.set_on_fire(a, 0);
    assert_eq!(s.players[&a].env.fire, 0);
    let cow = s.spawn_mob(crate::game::mob::types_gen::id::COW, [4.5, -60.0, 0.5], crate::game::mob::SpawnReason::Command, None);
    s.set_on_fire(cow, 80);
    s.set_frozen_ticks(cow, 200);
    assert_eq!((s.mobs.list[&cow].fire_ticks, s.mobs.list[&cow].frozen_ticks), (80, 200));
    assert_eq!(s.ping(a), None);
    s.handle(ToGame::Ping { id: a, ms: 37 });
    assert_eq!(s.ping(a), Some(37));
    drain(&mut rb);
    s.set_list_name(a, Some("§6Boss"));
    s.set_list_name(a, Some("§6Boss"));
    let names = drain(&mut rb).iter().filter(|e| matches!(&***e, Event::ListName(p) if p.list_name.as_deref() == Some("§6Boss"))).count();
    assert_eq!(names, 1);
}
