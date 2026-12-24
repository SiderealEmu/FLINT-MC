//! What plugins let players move on the game's own screens, what they have come out of grids and
//! work blocks, and what they let hoppers move (`plugin_screens.rs`): with the example `locks`.

use super::environment_tests::join;
use super::interact_tests::{drain, items_on_ground, survival};
use super::redstone_tests::{TestSim, sim, st};
use super::*;
use crate::game::inventory::{RESULT, ReqSlot, StackAction, mode};
use crate::plugin::{self as pl, Host, runtime_tests::settings_with};

type Rx = tokio::sync::mpsc::UnboundedReceiver<Arc<Event>>;

const CHEST: [i32; 3] = [2, -60, 0];

/// A world with the plugin and two players.
fn world(test: &str) -> Option<(TestSim, [(i32, Rx); 2])> {
    let settings = settings_with(test, &["locks"])?;
    let mut s = sim(test);
    s.rules.set("spawn_mobs", 0);
    s.plugins.replace(Some(Box::new(pl::Runtime::load(&settings).expect("plugins load"))));
    s.with_plugins(|rt, h| rt.enable_all(h));
    let players = [0.5, 1.5].map(|z| {
        let (id, mut rx) = join(&mut s, [0.5, -60.0, z]);
        survival(&mut s, id);
        drain(&mut rx);
        (id, rx)
    });
    Some((s, players))
}

fn stack(name: &str, n: u8) -> ItemStack {
    ItemStack::new(items::item_id(name).unwrap(), n)
}

fn short(s: &ItemStack) -> String {
    if s.is_empty() { "-".into() } else { format!("{} {}", s.info().name, s.count) }
}

/// Put a block down with these things in it.
fn filled(s: &mut Sim, at: [i32; 3], block: &str, props: &[(&str, &str)], things: &[(usize, &str, u8)]) {
    s.set_block(at[0], at[1], at[2], st(block, props), false);
    s.load_container(at);
    for (slot, name, n) in things {
        s.containers.get_mut(&at).unwrap().items[*slot] = stack(name, *n);
    }
}

/// What is in a block, without the empty slots.
fn inside(s: &Sim, at: [i32; 3]) -> Vec<String> {
    s.containers[&at].items.iter().enumerate().filter(|(_, i)| !i.is_empty()).map(|(n, i)| format!("{n}: {}", short(i))).collect()
}

/// What a player carries, the stack on the cursor last.
fn carried(s: &Sim, id: i32) -> Vec<String> {
    let inv = &s.players[&id].inv;
    inv.slots.iter().chain([&inv.cursor]).filter(|i| !i.is_empty()).map(short).collect()
}

fn put(s: &mut Sim, id: i32, slot: usize, item: &str, n: u8) {
    s.players.get_mut(&id).unwrap().inv.set(slot, stack(item, n));
}

fn click(s: &mut Sim, id: i32, slot: i16, button: u8, mode: u8) {
    let (window, state_id) = (s.players[&id].menu.window, s.players[&id].inv.state_id);
    s.handle(ToGame::Click { id, window, state_id, slot, button, mode });
}

/// A Bedrock player's request, and whether it was taken.
fn ask(s: &mut Sim, id: i32, rx: &mut Rx, actions: Vec<StackAction>) -> bool {
    drain(rx);
    s.handle(ToGame::StackRequest { id, req: 1, actions });
    std::iter::from_fn(|| rx.try_recv().ok()).find_map(|e| if let Event::StackResponse { ok, .. } = &*e { Some(*ok) } else { None }).unwrap()
}

/// The lines over the hotbar since the last time.
fn told(rx: &mut Rx) -> Vec<String> {
    let line = |e: Arc<Event>| if let Event::Message { text, overlay: true } = &*e { Some(plugins::strip_codes(&text.to_plain())) } else { None };
    drain(rx).into_iter().filter_map(line).collect()
}

fn lore(s: &ItemStack) -> Vec<String> {
    plugins::api_stack(s).map_or(Vec::new(), |i| i.lore.iter().map(|l| plugins::strip_codes(l)).collect())
}

fn keep(s: &mut Sim, at: [i32; 3], key: &str, value: Option<&str>) {
    s.set_data("locks", pl::DataHolder::Block(plugins::api_pos(at, crate::world::dim::Dim::Overworld)), key, value).unwrap();
}

/// This player locks it, as the command does.
fn lock(s: &mut Sim, id: i32, at: [i32; 3]) {
    let owner = format!("{} {}", s.players[&id].snap.uuid, s.players[&id].snap.name);
    keep(s, at, "owner", Some(&owner));
}

#[test]
fn a_locked_chest_gives_to_its_owner_only() {
    let Some((mut s, [(a, _), (b, mut rx)])) = world("screens-lock") else { return };
    let full = [(0, "diamond", 5), (1, "bread", 3), (2, "diamond", 7)];
    filled(&mut s, CHEST, "chest", &[], &full);
    let before = inside(&s, CHEST);
    lock(&mut s, a, CHEST);
    let name = s.players[&a].snap.name.clone();
    put(&mut s, b, 0, "dirt", 4);
    s.open_screen(b, MenuKind::Chest(3), CHEST);
    told(&mut rx);
    // Every way to get something out: into the inventory, onto the pointer, into the hotbar, out
    // of the screen, half of it.
    for (button, m) in [(0, mode::QUICK_MOVE), (0, mode::PICKUP), (1, mode::PICKUP), (3, mode::SWAP), (0, mode::THROW), (1, mode::THROW)] {
        click(&mut s, b, 0, button, m);
        assert_eq!((inside(&s, CHEST), carried(&s, b)), (before.clone(), vec!["dirt 4".to_string()]), "mode {m}");
        assert_eq!(told(&mut rx), [format!("This is {name}'s. You may leave something, not take it.")], "mode {m}");
    }
    assert!(items_on_ground(&s).is_empty());
    // A Bedrock client asks for the same by name.
    for a in [
        StackAction::Move { count: 1, from: ReqSlot::Menu(0), to: ReqSlot::Slot(5) },
        StackAction::Move { count: 1, from: ReqSlot::Menu(0), to: ReqSlot::Cursor },
        StackAction::Drop { count: 2, from: ReqSlot::Menu(1) },
        StackAction::Swap { a: ReqSlot::Menu(0), b: ReqSlot::Slot(0) },
    ] {
        assert!(!ask(&mut s, b, &mut rx, vec![a.clone()]), "{a:?}");
        assert_eq!((inside(&s, CHEST), carried(&s, b)), (before.clone(), vec!["dirt 4".to_string()]));
    }
    // Things can be put in, by drag too, and moved about in the player's own slots.
    click(&mut s, b, 27 + 27, 0, mode::QUICK_MOVE);
    assert_eq!(inside(&s, CHEST), ["0: diamond 5", "1: bread 3", "2: diamond 7", "3: dirt 4"]);
    put(&mut s, b, 0, "diamond", 9);
    click(&mut s, b, 27 + 27, 0, mode::PICKUP);
    for (slot, button) in [(-999, 0), (4, 1), (5, 1), (6, 1), (-999, 2)] {
        click(&mut s, b, slot, button, mode::QUICK_CRAFT);
    }
    assert_eq!(inside(&s, CHEST)[4..], ["4: diamond 3", "5: diamond 3", "6: diamond 3"]);
    assert!(told(&mut rx).is_empty());
    // A double click would gather what lies there.
    put(&mut s, b, 0, "diamond", 1);
    click(&mut s, b, 27 + 27, 0, mode::PICKUP);
    let before = inside(&s, CHEST);
    click(&mut s, b, 27 + 27, 0, mode::PICKUP_ALL);
    assert_eq!((inside(&s, CHEST), carried(&s, b)), (before, vec!["diamond 1".to_string()]));
    assert_eq!(told(&mut rx).len(), 1);
    // A drag over a stack of theirs only adds to it; the next click is a plain one again.
    for (slot, button) in [(-999, 0), (4, 1), (-999, 2)] {
        click(&mut s, b, slot, button, mode::QUICK_CRAFT);
    }
    assert_eq!(inside(&s, CHEST)[4], "4: diamond 4");
    s.handle(ToGame::CloseScreen { id: b });
    // The owner has it all.
    s.open_screen(a, MenuKind::Chest(3), CHEST);
    click(&mut s, a, 0, 0, mode::QUICK_MOVE);
    click(&mut s, a, 1, 0, mode::THROW);
    assert_eq!((carried(&s, a), inside(&s, CHEST)[0].as_str()), (vec!["diamond 5".to_string()], "1: bread 2"));
    assert_eq!(items_on_ground(&s), [("bread", 1)]);
}

/// Somebody's own inventory is a screen too: nobody forbids anything there, and all goes as it
/// always did, in creative mode as well.
#[test]
fn what_is_allowed_goes_as_ever() {
    let Some((mut s, [(a, _), _])) = world("screens-allowed") else { return };
    put(&mut s, a, 9, "stone", 10);
    click(&mut s, a, 9, 1, mode::PICKUP);
    click(&mut s, a, 10, 0, mode::PICKUP);
    click(&mut s, a, 10, 0, mode::QUICK_MOVE);
    assert_eq!(carried(&s, a), ["stone 5", "stone 5"]);
    click(&mut s, a, 9, 1, mode::THROW);
    assert_eq!((carried(&s, a), items_on_ground(&s)), (vec!["stone 5".to_string()], vec![("stone", 5)]));
    s.players.get_mut(&a).unwrap().gamemode = 1;
    s.handle(ToGame::CreativeSet { id: a, slot: Some(4), item: stack("diamond", 64) });
    s.handle(ToGame::CreativeSet { id: a, slot: None, item: stack("bread", 2) });
    assert!(carried(&s, a).contains(&"diamond 64".to_string()) && items_on_ground(&s).contains(&("bread", 2)));
}

fn turns(s: &mut Sim, n: u32) {
    for _ in 0..n {
        s.run_tick();
    }
}

#[test]
fn hoppers_ask_what_they_may_move() {
    let Some((mut s, [(a, _), _])) = world("screens-hoppers") else { return };
    let down: &[(&str, &str)] = &[("facing", "down")];
    // Out of a locked chest nothing goes, unless the hopper is its owner's too.
    let under = |p: [i32; 3]| [p[0], p[1] - 1, p[2]];
    let chest = [4, -58, 4];
    filled(&mut s, chest, "chest", &[], &[(0, "dirt", 9)]);
    filled(&mut s, under(chest), "hopper", down, &[]);
    lock(&mut s, a, chest);
    turns(&mut s, 20);
    assert_eq!((inside(&s, chest), inside(&s, under(chest))), (vec!["0: dirt 9".to_string()], vec![]));
    // (It pauses as after a move, and does not ask in every tick.)
    let pause = |s: &mut Sim, p: [i32; 3]| {
        s.hopper_settles(&p);
        if let Some(super::super::machine::Machine::Hopper(h)) = &s.containers[&p].machine { h.cooldown } else { 0 }
    };
    let seen: Vec<i32> = (0..8)
        .map(|_| {
            s.run_tick();
            pause(&mut s, under(chest))
        })
        .collect();
    assert!((1..=8).all(|n| seen.contains(&n)), "{seen:?}");
    lock(&mut s, a, under(chest));
    turns(&mut s, 17);
    assert!(matches!(s.containers[&chest].items[0].count, 6 | 7), "{:?}", inside(&s, chest));
    // A filter: past what is not meant for it, in a chest and among what lies on top.
    let (from, sorts, to) = ([8, -58, 4], [8, -59, 4], [8, -60, 4]);
    filled(&mut s, from, "barrel", &[], &[(0, "dirt", 3), (1, "dirt", 3), (2, "gravel", 2)]);
    filled(&mut s, sorts, "hopper", down, &[]);
    filled(&mut s, to, "barrel", &[], &[]);
    keep(&mut s, sorts, "only", Some("minecraft:gravel"));
    turns(&mut s, 40);
    assert_eq!(
        (inside(&s, from), inside(&s, sorts), inside(&s, to)),
        (vec!["0: dirt 3".to_string(), "1: dirt 3".into()], vec![], vec!["0: gravel 2".to_string()])
    );
    s.set_block(from[0], from[1], from[2], 0, false);
    s.entities.clear();
    for name in ["dirt", "gravel"] {
        s.spawn_entity([8.5, -57.9, 4.5], [0.0; 3], Body::Item { stack: stack(name, 5), pickup_delay: 999 });
    }
    turns(&mut s, 60);
    assert_eq!((items_on_ground(&s), inside(&s, to)), (vec![("dirt", 5)], vec!["0: gravel 7".to_string()]));
    // A dropper keeps what the hopper before it is not meant to take.
    let fire = |s: &mut Sim| s.dispense_from(crate::game::kind::Kind::Dropper, s.bs([11, -59, 4]), [11, -59, 4]);
    let dropper = [11, -59, 4];
    filled(&mut s, dropper, "dropper", &[("facing", "west")], &[(0, "dirt", 2)]);
    filled(&mut s, [10, -59, 4], "hopper", down, &[]);
    keep(&mut s, [10, -59, 4], "only", Some("minecraft:gravel"));
    fire(&mut s);
    assert_eq!((inside(&s, dropper), inside(&s, [10, -59, 4])), (vec!["0: dirt 2".to_string()], vec![]));
    keep(&mut s, [10, -59, 4], "only", None);
    fire(&mut s);
    assert_eq!(inside(&s, dropper), ["0: dirt 1"]);
}

#[test]
fn a_cart_under_a_locked_chest_gets_nothing() {
    let Some((mut s, [(a, _), _])) = world("screens-cart") else { return };
    let chest = [4, -59, 4];
    s.set_block(4, -60, 4, st("rail", &[]), false);
    filled(&mut s, chest, "barrel", &[], &[(0, "dirt", 30)]);
    lock(&mut s, a, chest);
    let cart = s.summon("hopper_minecart", [4.5, -60.0 + 0.0625, 4.5]).unwrap();
    let turn = |s: &mut Sim, n: u32| {
        for _ in 0..n {
            s.run_tick();
            s.tick_mobs();
        }
        mob::vehicle::chest(&s.mobs.list[&cart]).unwrap().items[0].count
    };
    assert_eq!(turn(&mut s, 5), 0);
    // It rests for a while, too, before it asks again.
    assert!(s.plugins.cart_rests.contains_key(&cart));
    keep(&mut s, chest, "owner", None);
    let got = turn(&mut s, 12);
    assert!((3..=24).contains(&got), "{got}");
    assert_eq!(s.containers[&chest].items[0].count, 30 - got);
}

fn table(s: &mut Sim, id: i32, station: pl::Workstation) {
    s.open_workstation(id, station).unwrap();
}

/// What lies in the slots a screen has of its own.
fn own(s: &Sim, id: i32) -> Vec<String> {
    s.players[&id].menu.own.iter().map(short).collect()
}

#[test]
fn what_a_grid_makes_is_what_plugins_say() {
    let Some((mut s, [(a, mut ra), (b, mut rb)])) = world("screens-crafting") else { return };
    let mark = |s: &Sim, id: i32| vec![format!("Made by {}", s.players[&id].snap.name)];
    table(&mut s, a, pl::Workstation::CraftingTable);
    // (Slots of the screen: the result, the grid, the backpack, the hotbar.)
    let lay = |s: &mut Sim, id: i32, what: &[(i16, &str, u8)]| {
        for (slot, name, n) in what {
            s.players.get_mut(&id).unwrap().inv.cursor = stack(name, *n);
            click(s, id, *slot, 0, mode::PICKUP);
        }
    };
    lay(&mut s, a, &[(2, "diamond", 3), (5, "diamond", 3), (8, "stick", 3)]);
    let shown = s.players[&a].menu.own[9].clone();
    assert_eq!((short(&shown), lore(&shown)), ("diamond_sword 1".into(), mark(&s, a)));
    // One by hand, the other two at once.
    click(&mut s, a, 0, 0, mode::PICKUP);
    assert_eq!(lore(&s.players[&a].inv.cursor), mark(&s, a));
    s.players.get_mut(&a).unwrap().inv.cursor = ItemStack::EMPTY;
    click(&mut s, a, 0, 0, mode::QUICK_MOVE);
    let got: Vec<ItemStack> = s.players[&a].inv.slots.iter().filter(|i| !i.is_empty()).cloned().collect();
    assert!(got.len() == 2 && got.iter().all(|i| lore(i) == mark(&s, a)), "{:?}", carried(&s, a));
    assert!(own(&s, a).iter().all(|i| i == "-"), "{:?}", own(&s, a));
    // What nobody touches is as it was: four planks of a log.
    s.players.get_mut(&a).unwrap().inv.slots.iter_mut().for_each(|i| *i = ItemStack::EMPTY);
    lay(&mut s, a, &[(1, "oak_log", 3)]);
    assert_eq!(own(&s, a)[9], "oak_planks 4");
    click(&mut s, a, 0, 0, mode::QUICK_MOVE);
    assert_eq!(carried(&s, a), ["oak_planks 12"]);
    // TNT does not come out at all.
    let sand: Vec<(i16, &str, u8)> = (1..10).map(|i| (i, if i % 2 == 1 { "gunpowder" } else { "sand" }, 1)).collect();
    lay(&mut s, a, &sand);
    assert_eq!(own(&s, a)[9], "-");
    click(&mut s, a, 0, 0, mode::PICKUP);
    assert_eq!((carried(&s, a), own(&s, a)[0].as_str()), (vec!["oak_planks 12".to_string()], "gunpowder 1"));
    drain(&mut ra);

    // The same from a Bedrock client, which works the result out for itself.
    s.players.get_mut(&b).unwrap().snap.edition = Edition::Bedrock;
    table(&mut s, b, pl::Workstation::CraftingTable);
    for (slot, name) in [(1, "diamond"), (4, "diamond"), (7, "stick")] {
        s.players.get_mut(&b).unwrap().menu.own[slot] = stack(name, 2);
    }
    let make = |times: u8, to: ReqSlot| {
        let mut all = vec![StackAction::Craft { recipe: None, times, auto: false }];
        all.extend([2u8, 5, 8].map(|i| StackAction::Consume { count: times, from: ReqSlot::Menu(i) }));
        all.push(StackAction::Move { count: 1, from: ReqSlot::Created, to });
        all
    };
    s.handle(ToGame::StackRequest { id: b, req: 7, actions: make(1, ReqSlot::Slot(3)) });
    let evs = drain(&mut rb);
    assert!(evs.iter().any(|e| matches!(&**e, Event::StackResponse { ok: true, .. })));
    let theirs = &s.players[&b].inv;
    assert_eq!((short(&theirs.slots[3]), lore(&theirs.slots[3])), ("diamond_sword 1".into(), mark(&s, b)));
    let screen = evs.iter().any(|e| matches!(&**e, Event::ScreenContent { .. }));
    let slot = evs.iter().any(|e| matches!(&**e, Event::Inventory { slots, .. } if slots.iter().any(|(i, item)| *i == 3 && *item == theirs.slots[3])));
    assert!(screen && slot, "its guess is put right: {screen}, {slot}");
    assert_eq!(own(&s, b)[..9], ["-", "diamond 1", "-", "-", "diamond 1", "-", "-", "stick 1", "-"]);
    for (i, slot) in s.players.get_mut(&b).unwrap().menu.own[..9].iter_mut().enumerate() {
        *slot = stack(if i % 2 == 0 { "gunpowder" } else { "sand" }, 1);
    }
    let mut tnt = vec![StackAction::Craft { recipe: None, times: 1, auto: false }];
    tnt.extend((1..10).map(|i| StackAction::Consume { count: 1, from: ReqSlot::Menu(i) }));
    tnt.push(StackAction::Move { count: 1, from: ReqSlot::Created, to: ReqSlot::Slot(4) });
    assert!(!ask(&mut s, b, &mut rb, tnt));
    assert!(s.players[&b].inv.slots[4].is_empty() && own(&s, b)[0] == "gunpowder 1");
}

/// The small grid of the inventory is asked about too, and a recipe nobody knows makes nothing
/// where the rule says so.
#[test]
fn the_small_grid_and_unknown_recipes() {
    let Some((mut s, [(a, _), _])) = world("screens-small") else { return };
    let lay = |s: &mut Sim| {
        s.players.get_mut(&a).unwrap().inv.cursor = stack("oak_log", 1);
        click(s, a, 1, 0, mode::PICKUP);
        let made = short(&s.players[&a].inv.slots[RESULT]);
        click(s, a, 1, 0, mode::PICKUP);
        s.players.get_mut(&a).unwrap().inv.cursor = ItemStack::EMPTY;
        made
    };
    assert_eq!(lay(&mut s), "oak_planks 4");
    s.players.get_mut(&a).unwrap().book.known.clear();
    s.players.get_mut(&a).unwrap().limited_crafting = true;
    assert_eq!(lay(&mut s), "-");
}

#[test]
fn an_anvil_works_for_half() {
    let Some((mut s, [(a, _), (b, mut rb)])) = world("screens-anvil") else { return };
    let ready = |s: &mut Sim, id: i32| {
        table(s, id, pl::Workstation::Anvil);
        let p = s.players.get_mut(&id).unwrap();
        (p.xp_level, p.inv.cursor) = (10, stack("iron_sword", 1));
        click(s, id, 0, 0, mode::PICKUP);
        s.handle(ToGame::Rename { id, name: "Needle".into() });
        s.players[&id].menu.work.cost
    };
    // A new name costs one level: half of that is one still. With a second sword it is three.
    assert_eq!(ready(&mut s, a), 1);
    let mut worn = stack("iron_sword", 1);
    worn.set_component("damage", crate::nbt::Tag::Int(200));
    s.players.get_mut(&a).unwrap().inv.cursor = worn.clone();
    click(&mut s, a, 0, 0, mode::PICKUP);
    s.players.get_mut(&a).unwrap().inv.cursor = worn.clone();
    click(&mut s, a, 1, 0, mode::PICKUP);
    let cost = s.players[&a].menu.work.cost;
    assert_eq!((cost, own(&s, a)[2].as_str()), (2, "iron_sword 1"), "three levels, and half of that");
    click(&mut s, a, 2, 0, mode::QUICK_MOVE);
    assert_eq!(s.players[&a].xp_level, 8);
    // On Bedrock too, for the levels the plugin says.
    ready(&mut s, b);
    let p = s.players.get_mut(&b).unwrap();
    (p.menu.own[0], p.menu.own[1]) = (worn.clone(), worn.clone());
    let name = Some("Needle".to_string());
    let actions = vec![
        StackAction::Work(menu::WorkReq::Anvil(name)),
        StackAction::Consume { count: 1, from: ReqSlot::Menu(0) },
        StackAction::Consume { count: 1, from: ReqSlot::Menu(1) },
        StackAction::Move { count: 1, from: ReqSlot::Created, to: ReqSlot::Slot(2) },
    ];
    assert!(ask(&mut s, b, &mut rb, actions));
    assert_eq!((s.players[&b].xp_level, short(&s.players[&b].inv.slots[2])), (8, "iron_sword 1".to_string()));
}
